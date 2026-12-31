//! Recursive universe watcher. Ignores our atomic writes and git/cache noise.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::host::Engine;
use aa_ipc::FsChanged;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE: Duration = Duration::from_millis(200);
const OWN_TTL: Duration = Duration::from_secs(2);

/// Rust rewrote these documents for the writer (Accept, Undo, an MCP accept).
/// The watcher ignores them as our own writes, so open editors hear it here.
pub const DOC_REPLACED: &str = "doc:replaced";

/// Normalized, de-duplicated, sorted replica paths for a `doc:replaced` event.
pub fn replaced_paths<I, S>(rels: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out: Vec<String> = rels
        .into_iter()
        .map(|r| r.as_ref().replace('\\', "/"))
        .filter(|r| !r.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Emit `doc:replaced` with `FsChanged { paths }`. Nothing when empty.
pub fn emit_replaced<I, S>(app: &Engine, rels: I)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let paths = replaced_paths(rels);
    if !paths.is_empty() {
        let _ = app.emit(DOC_REPLACED, FsChanged { paths });
    }
}

/// Remember paths that a `doc:replaced` event will name. The flush drops them
/// even when notify already queued the write.
pub fn note_paths<I, S>(own: &OwnWrites, rels: I)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for rel in rels {
        let rel = rel.as_ref();
        if !rel.is_empty() {
            own.note(rel);
        }
    }
}

/// `fs:changed` paths. A path noted after it entered `pending` is still our
/// write: notify can queue it before `note`, and the flush is the second look.
fn paths_to_emit(pending: &mut HashSet<String>, own: &OwnWrites) -> Vec<String> {
    pending.retain(|rel| !own.contains(rel));
    let mut paths: Vec<String> = pending.drain().collect();
    paths.sort();
    paths
}

#[derive(Clone, Default)]
pub struct OwnWrites {
    inner: Arc<Mutex<HashMap<String, Instant>>>,
}

impl OwnWrites {
    pub fn note(&self, rel: &str) {
        let rel = rel.replace('\\', "/");
        if let Ok(mut g) = self.inner.lock() {
            g.insert(rel, Instant::now());
        }
    }

    pub fn contains(&self, rel: &str) -> bool {
        let rel = rel.replace('\\', "/");
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        g.retain(|_, t| t.elapsed() < OWN_TTL);
        g.contains_key(&rel)
    }
}

pub struct FsWatch {
    stop: Arc<AtomicBool>,
    _watcher: RecommendedWatcher,
    thread: Option<JoinHandle<()>>,
}

impl Drop for FsWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Never join on this thread: window teardown drops the watcher on the UI
        // thread, and the debounce loop may still be reading the filesystem.
        if let Some(t) = self.thread.take() {
            thread::spawn(move || {
                let _ = t.join();
            });
        }
    }
}

pub fn skip_rel(rel: &str) -> bool {
    let r = rel.replace('\\', "/");
    let r = r.trim_start_matches("./");
    if r.is_empty() {
        return true;
    }
    if r == ".git" || r.starts_with(".git/") {
        return true;
    }
    if r.starts_with(".authorassist/") || r.starts_with(".pi/") {
        return true;
    }
    if r.contains(".tmp.") {
        return true;
    }
    if r.ends_with("nwProject.lock") || r.ends_with(".bak") {
        return true;
    }
    false
}

fn rel_under(root: &Path, abs: &Path) -> Option<String> {
    let rel = abs.strip_prefix(root).ok()?;
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn start(app: Engine, root: PathBuf, own: OwnWrites) -> Result<FsWatch, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            for p in ev.paths {
                let _ = tx.send(p);
            }
        }
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;

    let stop_t = Arc::clone(&stop);
    let thread = thread::spawn(move || {
        let mut pending: HashSet<String> = HashSet::new();
        let mut last = Instant::now();
        loop {
            if stop_t.load(Ordering::Relaxed) {
                break;
            }
            match rx.recv_timeout(DEBOUNCE) {
                Ok(path) => {
                    if let Some(rel) = rel_under(&root, &path) {
                        if !skip_rel(&rel) && !own.contains(&rel) {
                            pending.insert(rel);
                            last = Instant::now();
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if stop_t.load(Ordering::Relaxed) {
                        break;
                    }
                    if !pending.is_empty() && last.elapsed() >= DEBOUNCE {
                        let paths = paths_to_emit(&mut pending, &own);
                        if !paths.is_empty() {
                            let _ = app.emit("fs:changed", FsChanged { paths });
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(FsWatch {
        stop,
        _watcher: watcher,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_git_cache_tmp_and_locks() {
        assert!(skip_rel(".git/HEAD"));
        assert!(skip_rel(".authorassist/index/x.json"));
        assert!(skip_rel(".pi/settings.json"));
        assert!(skip_rel("books/wake/content/foo.nwd.tmp.12"));
        assert!(skip_rel("books/wake/nwProject.lock"));
        assert!(!skip_rel("books/wake/content/aaaaaaaaaaaaa.nwd"));
        assert!(!skip_rel("compendium/characters/mara.json"));
    }

    #[test]
    fn replaced_paths_normalize_and_dedupe() {
        let got = replaced_paths([
            "books\\w\\content\\b.nwd",
            "books/w/content/a.nwd",
            "books/w/content/b.nwd",
            "",
        ]);
        assert_eq!(
            got,
            vec![
                "books/w/content/a.nwd".to_string(),
                "books/w/content/b.nwd".to_string(),
            ]
        );
    }

    #[test]
    fn own_writes_expire() {
        let own = OwnWrites::default();
        own.note("books/wake/content/aaaaaaaaaaaaa.nwd");
        assert!(own.contains("books/wake/content/aaaaaaaaaaaaa.nwd"));
        assert!(!own.contains("books/wake/content/bbbbbbbbbbbbb.nwd"));
    }

    #[test]
    fn flush_drops_a_path_noted_after_it_was_queued() {
        let own = OwnWrites::default();
        let mut pending = HashSet::new();
        pending.insert("books/wake/content/a.nwd".to_string());
        pending.insert("compendium/characters/mara.json".to_string());
        own.note("books\\wake\\content\\a.nwd");
        let emit = paths_to_emit(&mut pending, &own);
        assert_eq!(emit, vec!["compendium/characters/mara.json".to_string()]);
        assert!(pending.is_empty());
    }
}
