//! Serial release state and release order (design § Serials, FD5).
//!
//! AuthorAssist records release state. It never posts anywhere. Every
//! change here is a user command that writes `work.json`; the outline,
//! `sceneOrder`, and the index are never touched.

use std::collections::BTreeMap;

use aa_ipc::{
    NodeMeta, NodeRole, Publication, PublishedEdit, ReadingOrderRow, Release, ReleaseChange,
    ReleaseLink, ReleaseRow, ReleaseState, WorkInfo, WorkLevelKind, WorkMeta,
};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;
use crate::work::{
    book_outline, chrono_like, find_book, release_numbers, release_order_units, OutlineNode,
};

/// Documents of one unit: the unit and everything under it, in outline order.
fn unit_docs<'a>(nodes: &'a [OutlineNode], unit: &str) -> Vec<&'a OutlineNode> {
    let mut inside: std::collections::HashSet<&str> = std::collections::HashSet::new();
    inside.insert(unit);
    let mut out = Vec::new();
    for node in nodes {
        let mine =
            node.handle == unit || node.parent.as_deref().is_some_and(|p| inside.contains(p));
        if mine {
            inside.insert(node.handle.as_str());
            if node.is_file {
                out.push(node);
            }
        }
    }
    out
}

/// Hash of what readers saw. A unit with no child documents uses the same
/// body hash as `expected_hash`; a unit with scene documents hashes those
/// documents' body hashes in outline order.
pub(crate) fn unit_hash(
    open: &OpenUniverse,
    book_path: &str,
    nodes: &[OutlineNode],
    unit: &str,
) -> Result<String> {
    let docs = unit_docs(nodes, unit);
    let mut hashes = Vec::new();
    for doc in &docs {
        let rel = format!("{book_path}/content/{}.nwd", doc.handle);
        hashes.push(crate::nwd::read_nwd(open, &rel)?.hash);
    }
    let hex = match hashes.as_slice() {
        [one] => one.clone(),
        many => {
            let digest = Sha256::digest(many.join("\n").as_bytes());
            digest.iter().map(|b| format!("{b:02x}")).collect()
        }
    };
    Ok(format!("sha256:{hex}"))
}

fn require_unit(work: &WorkMeta, nodes: &[OutlineNode], handle: &str) -> Result<()> {
    let node = nodes
        .iter()
        .find(|n| n.handle == handle)
        .ok_or_else(|| Error::InvalidWork(format!("{handle} is not in the outline")))?;
    if node.level != Some(WorkLevelKind::Unit) {
        return Err(Error::InvalidWork(format!(
            "{} is not a {}",
            node.name, work.levels.unit.label
        )));
    }
    if matches!(
        work.role(handle),
        Some(NodeRole::Recap | NodeRole::AuthorNote)
    ) {
        return Err(Error::InvalidWork(format!(
            "{} is not an episode",
            node.name
        )));
    }
    Ok(())
}

fn check_links(links: &[ReleaseLink]) -> Result<()> {
    for link in links {
        let url = link.url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(Error::InvalidWork(format!("link {url} must be http(s)")));
        }
    }
    Ok(())
}

/// Validated transition: draft → scheduled → published, published → draft
/// (Unpublish), scheduled → draft. A published episode cannot be scheduled.
pub fn apply_change(
    current: Option<&Release>,
    change: &ReleaseChange,
    published_hash: Option<String>,
) -> Result<Release> {
    let mut next = current.cloned().unwrap_or_default();
    let state = next.state;
    let bad = |what: &str| Err(Error::InvalidWork(format!("cannot {what} from {state:?}")));
    match change {
        ReleaseChange::Draft => {
            if state != ReleaseState::Scheduled {
                return bad("move to draft");
            }
            next.state = ReleaseState::Draft;
            next.scheduled_at = None;
        }
        ReleaseChange::Schedule { at } => {
            if state == ReleaseState::Published {
                return bad("schedule");
            }
            chrono_like(at).ok_or_else(|| Error::InvalidWork(format!("{at} is not RFC 3339")))?;
            next.state = ReleaseState::Scheduled;
            next.scheduled_at = Some(at.clone());
        }
        ReleaseChange::Publish { at, links } => {
            if state == ReleaseState::Published {
                return bad("publish");
            }
            chrono_like(at).ok_or_else(|| Error::InvalidWork(format!("{at} is not RFC 3339")))?;
            check_links(links)?;
            next.state = ReleaseState::Published;
            next.published_at = Some(at.clone());
            next.published_hash = published_hash;
            if !links.is_empty() {
                next.links = Some(links.clone());
            }
        }
        ReleaseChange::Unpublish => {
            if state != ReleaseState::Published {
                return bad("unpublish");
            }
            next.state = ReleaseState::Draft;
            next.published_at = None;
            next.published_hash = None;
            next.scheduled_at = None;
        }
        ReleaseChange::Links { links } => {
            check_links(links)?;
            next.links = if links.is_empty() {
                None
            } else {
                Some(links.clone())
            };
        }
    }
    Ok(next)
}

fn save(open: &mut OpenUniverse, book_id: &str, work: WorkMeta) -> Result<WorkInfo> {
    crate::work::save(open, book_id, work)
}

/// Apply one release transition to an episode.
pub fn set_release(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    change: &ReleaseChange,
) -> Result<WorkInfo> {
    let book = find_book(&open.universe, book_id)?.clone();
    let mut work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    require_unit(&work, &nodes, handle)?;
    let hash = match change {
        ReleaseChange::Publish { .. } => Some(unit_hash(open, &book.path, &nodes, handle)?),
        _ => None,
    };
    let numbers = release_numbers(&work, &nodes);
    let node = work
        .nodes
        .entry(handle.to_string())
        .or_insert_with(NodeMeta::default);
    let mut next = apply_change(node.release.as_ref(), change, hash)?;
    if next.index.is_none() {
        // Keep today's position as an explicit index so later reorders are stable.
        next.index = numbers.get(handle).copied();
    }
    node.release = Some(next);
    save(open, &book.id, work)
}

/// Rewrite release indexes in the given order (1..n). The outline (story
/// order) is untouched, so a flashback keeps its place and takes a later
/// release number. Units not listed keep their place after the listed ones.
pub fn reorder(open: &mut OpenUniverse, book_id: &str, order: &[String]) -> Result<WorkInfo> {
    let book = find_book(&open.universe, book_id)?.clone();
    let mut work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    for handle in order {
        require_unit(&work, &nodes, handle)?;
    }
    let mut full: Vec<String> = order.to_vec();
    for h in release_order_units(&work, &nodes) {
        if !full.contains(&h) {
            full.push(h);
        }
    }
    for (i, handle) in full.iter().enumerate() {
        let node = work
            .nodes
            .entry(handle.clone())
            .or_insert_with(NodeMeta::default);
        let release = node.release.get_or_insert_with(Release::default);
        release.index = Some(i as u32 + 1);
    }
    save(open, &book.id, work)
}

/// Set the work-level release position (`publication`).
pub fn set_publication(
    open: &mut OpenUniverse,
    book_id: &str,
    publication: Option<Publication>,
) -> Result<WorkInfo> {
    let book = find_book(&open.universe, book_id)?.clone();
    let mut work = crate::work::load(open, &book.id)?;
    if let Some(p) = &publication {
        if let Some(at) = &p.published_at {
            chrono_like(at).ok_or_else(|| Error::InvalidWork(format!("{at} is not RFC 3339")))?;
        }
    }
    work.publication =
        publication.filter(|p| p.release_index.is_some() || p.published_at.is_some());
    save(open, &book.id, work)
}

/// Episodes in release order with state and the edit warning.
pub fn rows(open: &OpenUniverse, book_id: &str) -> Result<Vec<ReleaseRow>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    let story: BTreeMap<String, u32> = nodes
        .iter()
        .filter(|n| n.level == Some(WorkLevelKind::Unit))
        .enumerate()
        .map(|(i, n)| (n.handle.clone(), i as u32))
        .collect();
    let mut out = Vec::new();
    for (i, handle) in release_order_units(&work, &nodes).into_iter().enumerate() {
        let name = nodes
            .iter()
            .find(|n| n.handle == handle)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let release = work.release(&handle).cloned().unwrap_or_default();
        let edited = edited_since_publish(open, &book.path, &nodes, &handle, &release)?;
        out.push(ReleaseRow {
            story_position: story.get(&handle).copied().unwrap_or(0),
            handle,
            name,
            number: i as u32 + 1,
            release,
            edited_since_publish: edited,
        });
    }
    Ok(out)
}

fn edited_since_publish(
    open: &OpenUniverse,
    book_path: &str,
    nodes: &[OutlineNode],
    handle: &str,
    release: &Release,
) -> Result<bool> {
    if release.state != ReleaseState::Published {
        return Ok(false);
    }
    let Some(stored) = release.published_hash.as_deref() else {
        return Ok(false);
    };
    Ok(unit_hash(open, book_path, nodes, handle)? != stored)
}

/// Published episodes whose text changed after Mark published.
pub fn published_edits(
    open: &OpenUniverse,
    book_id: &str,
    work: &WorkMeta,
    nodes: &[OutlineNode],
) -> Result<Vec<PublishedEdit>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let mut out = Vec::new();
    for (handle, node) in &work.nodes {
        let Some(release) = node.release.as_ref() else {
            continue;
        };
        if !nodes.iter().any(|n| &n.handle == handle) {
            continue;
        }
        if edited_since_publish(open, &book.path, nodes, handle, release)? {
            out.push(PublishedEdit {
                unit: handle.clone(),
                name: nodes
                    .iter()
                    .find(|n| &n.handle == handle)
                    .map(|n| n.name.clone())
                    .unwrap_or_default(),
                handles: unit_docs(nodes, handle)
                    .into_iter()
                    .map(|n| n.handle.clone())
                    .collect(),
            });
        }
    }
    Ok(out)
}

/// Works in story order with their release position, for the reading-order view.
pub fn reading_order(open: &OpenUniverse) -> Result<Vec<ReadingOrderRow>> {
    let works = crate::work::load_all(open);
    let by_release = crate::work::release_order_works(&open.universe, &works);
    let mut books = open.universe.books.clone();
    books.sort_by_key(|b| b.order);
    let mut out = Vec::new();
    for book in books {
        let status = crate::work::status(open, &book.id)?;
        out.push(ReadingOrderRow {
            release_position: by_release
                .iter()
                .position(|id| id == &book.id)
                .map(|p| p as u32 + 1)
                .unwrap_or(0),
            book_id: book.id.clone(),
            title: book.title.clone(),
            form: status.form,
            story_order: book.order,
            publication: works.get(&book.id).and_then(|w| w.publication.clone()),
            published_through: status.published_through,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// "As published" (#163). Release order selects the set; story order resolves.

/// The published set across works. `at_release` = `(bookId, episode)` gives
/// the set as of that episode's release: in its own work, every episode
/// released before it (the Recap job's spoiler guard).
pub fn published_set_from(
    universe: &aa_ipc::Universe,
    works: &BTreeMap<String, WorkMeta>,
    outlines: &BTreeMap<String, Vec<OutlineNode>>,
    at_release: Option<(&str, &str)>,
) -> crate::index::PublishedSet {
    let mut set = crate::index::PublishedSet::default();
    for book in &universe.books {
        let Some(work) = works.get(&book.id) else {
            continue;
        };
        let in_target = at_release.is_some_and(|(b, _)| b == book.id || b == book.slug);
        // A work with per-episode release data follows its episodes. Only a
        // work without them counts as wholly published by its publishedAt.
        let episodic = work.nodes.values().any(|n| n.release.is_some());
        let whole = !episodic
            && work
                .publication
                .as_ref()
                .is_some_and(|p| p.published_at.is_some());
        if whole && !in_target {
            set.books.insert(book.id.clone());
            continue;
        }
        let Some(nodes) = outlines.get(&book.id) else {
            continue;
        };
        let order = release_order_units(work, nodes);
        let units: Vec<&String> = match at_release {
            Some((_, episode)) if in_target => {
                let stop = order.iter().position(|h| h == episode).unwrap_or(0);
                order.iter().take(stop).collect()
            }
            _ => order
                .iter()
                .filter(|h| {
                    work.release(h)
                        .is_some_and(|r| r.state == ReleaseState::Published)
                })
                .collect(),
        };
        for unit in units {
            for doc in unit_docs(nodes, unit) {
                set.handles.insert((book.id.clone(), doc.handle.clone()));
            }
            set.started.insert(book.id.clone());
        }
    }
    set
}

/// [`published_set_from`] for the open universe.
pub fn published_set(
    open: &OpenUniverse,
    at_release: Option<(&str, &str)>,
) -> Result<crate::index::PublishedSet> {
    let works = crate::work::load_all(open);
    let mut outlines = BTreeMap::new();
    for id in works.keys() {
        outlines.insert(id.clone(), book_outline(open, id)?);
    }
    Ok(published_set_from(
        &open.universe,
        &works,
        &outlines,
        at_release,
    ))
}

/// Places a progression can apply from, in story order (#163).
pub fn story_points(open: &OpenUniverse, book_id: &str) -> Result<Vec<aa_ipc::StoryPoint>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    let index = crate::index::get_book_index(open, &book.id)?;
    let mut first: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, slot) in index.scenes.iter().enumerate() {
        first.entry(slot.scene_handle.as_str()).or_insert(i);
    }
    let mut out = Vec::new();
    let mut path: Vec<String> = Vec::new();
    for (pos, node) in nodes.iter().enumerate() {
        path.truncate(node.depth);
        let Some(level) = node.level else {
            continue;
        };
        let label = work.levels.get(level).label.clone();
        path.push(node.name.clone());
        if !matches!(
            level,
            WorkLevelKind::Group | WorkLevelKind::Unit | WorkLevelKind::Scene
        ) {
            continue;
        }
        // First slot at or under this node, in story order.
        let mut best: Option<usize> = first.get(node.handle.as_str()).copied();
        for later in nodes.iter().skip(pos + 1) {
            if later.depth <= node.depth {
                break;
            }
            if let Some(i) = first.get(later.handle.as_str()) {
                best = Some(best.map_or(*i, |b| b.min(*i)));
            }
        }
        let Some(slot) = best.and_then(|i| index.scenes.get(i)) else {
            continue;
        };
        out.push(aa_ipc::StoryPoint {
            node: node.handle.clone(),
            scene_handle: slot.scene_handle.clone(),
            level,
            label: format!("{label}: {}", path.join(" › ")),
            depth: node.depth as u32,
        });
    }
    Ok(out)
}

/// Episodes a recap may retell, by release order (#167). `explicit` wins,
/// then the recap's `recapOf`, then the 1–3 episodes released immediately
/// before `for_episode`. Every source must be released before
/// `for_episode`; otherwise the job is refused (spoiler guard).
pub fn recap_sources(
    work: &WorkMeta,
    nodes: &[OutlineNode],
    recap: &str,
    for_episode: &str,
    explicit: Option<&[String]>,
) -> Result<Vec<String>> {
    let order = release_order_units(work, nodes);
    let stop = order.iter().position(|h| h == for_episode).ok_or_else(|| {
        Error::InvalidWork(format!("{for_episode} is not an episode of this work"))
    })?;
    let picked: Vec<String> = match explicit.filter(|e| !e.is_empty()) {
        Some(list) => list.to_vec(),
        None => match work
            .nodes
            .get(recap)
            .and_then(|n| n.recap_of.clone())
            .filter(|v| !v.is_empty())
        {
            Some(of) => of,
            None => order
                .iter()
                .take(stop)
                .rev()
                .take(3)
                .rev()
                .cloned()
                .collect(),
        },
    };
    if picked.is_empty() {
        return Err(Error::InvalidWork(
            "no episode was released before this one, so there is nothing to recap".into(),
        ));
    }
    for source in &picked {
        let at = order.iter().position(|h| h == source).ok_or_else(|| {
            Error::InvalidWork(format!("{source} is not an episode of this work"))
        })?;
        if at >= stop {
            let name = nodes
                .iter()
                .find(|n| &n.handle == source)
                .map(|n| n.name.clone())
                .unwrap_or_else(|| source.clone());
            return Err(Error::InvalidWork(format!(
                "{name} is released at or after the episode this recap opens; a recap retells only earlier episodes"
            )));
        }
    }
    Ok(picked)
}

/// Create the recap document for an episode (#167): a "Previously" scene
/// document as the episode's first child, marked `role: recap`. The writer
/// creates it; the Recap job only drafts its body. Returns its `.nwd` path.
pub fn create_recap(open: &mut OpenUniverse, book_id: &str, episode: &str) -> Result<String> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    require_unit(&work, &nodes, episode)?;
    let item = crate::items::create_item(
        open,
        &book.id,
        aa_ipc::ItemCreate {
            parent: Some(episode.to_string()),
            item_type: "FILE".into(),
            class: "NOVEL".into(),
            layout: Some("DOCUMENT".into()),
            name: "Previously".into(),
            heading: Some("H3".into()),
        },
        false,
    )?;
    crate::items::move_item(open, &book.id, &item.handle, episode, 0, false)?;
    let mut work = crate::work::load(open, &book.id)?;
    work.nodes
        .insert(item.handle.clone(), crate::work::role_node(NodeRole::Recap));
    crate::work::save(open, &book.id, work)?;
    Ok(format!("{}/content/{}.nwd", book.path, item.handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> String {
        "2026-11-01T14:00:00Z".into()
    }

    #[test]
    fn transitions_are_validated() {
        let draft = Release::default();
        let sched =
            apply_change(Some(&draft), &ReleaseChange::Schedule { at: at() }, None).unwrap();
        assert_eq!(sched.state, ReleaseState::Scheduled);
        let back = apply_change(Some(&sched), &ReleaseChange::Draft, None).unwrap();
        assert_eq!(back.state, ReleaseState::Draft);
        assert!(back.scheduled_at.is_none());
        let publish = ReleaseChange::Publish {
            at: at(),
            links: vec![],
        };
        let pubd = apply_change(Some(&sched), &publish, Some("sha256:ab".into())).unwrap();
        assert_eq!(pubd.state, ReleaseState::Published);
        assert_eq!(pubd.published_hash.as_deref(), Some("sha256:ab"));
        assert!(apply_change(Some(&pubd), &ReleaseChange::Schedule { at: at() }, None).is_err());
        assert!(apply_change(Some(&pubd), &publish, None).is_err());
        assert!(apply_change(Some(&draft), &ReleaseChange::Unpublish, None).is_err());
        assert!(apply_change(Some(&draft), &ReleaseChange::Draft, None).is_err());
        let un = apply_change(Some(&pubd), &ReleaseChange::Unpublish, None).unwrap();
        assert_eq!(un.state, ReleaseState::Draft);
        assert!(un.published_hash.is_none());
        assert!(apply_change(
            Some(&draft),
            &ReleaseChange::Schedule { at: "soon".into() },
            None
        )
        .is_err());
        let bad = ReleaseChange::Publish {
            at: at(),
            links: vec![ReleaseLink {
                label: "x".into(),
                url: "javascript:alert(1)".into(),
                extra: Default::default(),
            }],
        };
        assert!(apply_change(Some(&draft), &bad, None).is_err());
    }
}
