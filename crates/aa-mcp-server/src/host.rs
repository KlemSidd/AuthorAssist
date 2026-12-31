//! One fresh agent host per MCP call. The jail is the open universe.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use aa_agent::{EnqueueFn, JobHost};
use aa_ipc::{BookIndex, JobName, PatchOrigin, Universe};

use crate::caps::{self, McpLimits};

/// Yields the open universe for one MCP call.
///
/// [`crate::McpServer`] sets `job` to [`JobName::Mcp`], clears `explicit_ids`,
/// and wraps `enqueue` so a queued record carries `origin` and stays inside
/// the connection caps. `includeInAi: false` entries stay hidden even when a
/// factory fills those fields. The jail is the open universe.
pub trait HostFactory: Send + Sync {
    fn host(&self) -> Result<JobHost, String>;
    fn universe(&self) -> Result<Universe, String>;
    fn book_index(&self, book_id: &str) -> Result<BookIndex, String>;

    /// Accept one pending proposal. The desktop host takes `write_mu` and
    /// records manuscript attribution. This default refuses.
    fn accept_proposal(&self, id: &str) -> Result<String, String> {
        let _ = id;
        Err("read-only MCP server".into())
    }

    /// Reject one pending proposal without changing live files. The desktop
    /// host takes `write_mu`. This default refuses.
    fn reject_proposal(&self, id: &str) -> Result<String, String> {
        let _ = id;
        Err("read-only MCP server".into())
    }

    /// Process counters. No log lines and no secrets. This default refuses.
    fn diagnostics(&self) -> Result<String, String> {
        Err("diagnostics are not available".into())
    }

    /// Imported chats, the pending inbox, or one proposal preview. `id` is
    /// empty except for `patch_preview`. Preview does not apply the record.
    fn jobs_read(&self, tool: &str, id: &str) -> Result<String, String> {
        let _ = (tool, id);
        Err("that read is not available".into())
    }

    /// The running job, or an idle status. No log lines.
    fn job_status(&self) -> Result<String, String> {
        crate::jobs::idle_status()
    }

    /// Start Extract, Check, Workshop, or Recap with the packaged tools for
    /// that job. This default refuses so a host cannot pretend a job started.
    fn job_start(&self, spec: &aa_ipc::JobSpec) -> Result<String, String> {
        let _ = spec;
        Err("jobs run in the desktop app".into())
    }

    /// Abort the running job. This default refuses.
    fn job_abort(&self) -> Result<String, String> {
        Err("jobs run in the desktop app".into())
    }

    /// Universe settings, attribution policy, or span counts.
    fn metadata_read(&self, tool: &str) -> Result<String, String> {
        let _ = tool;
        Err("that read is not available".into())
    }

    /// Work record, status, release rows, or reading order. `book_id` is empty
    /// for `reading_order`. This default refuses.
    fn work_read(&self, tool: &str, book_id: &str) -> Result<String, String> {
        let _ = (tool, book_id);
        Err("that read is not available".into())
    }

    /// Universe settings or attribution policy. `args` is the tool's JSON. This default refuses.
    fn metadata_write(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that write is not available".into())
    }

    /// A Planning read. `args` is the tool's JSON. This default refuses.
    fn planning_read(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that read is not available".into())
    }

    /// Whether `area` is at Act for this work (SD12). `book_id` is empty for a
    /// Compendium change. Below Act every record waits. This default is below.
    fn acts(&self, area: &str, book_id: &str) -> Result<bool, String> {
        let _ = (area, book_id);
        Ok(false)
    }

    /// Apply this connection's own record at Act, as Accept would, and list it
    /// in Activity with Undo. On an error the record still waits in the Inbox.
    /// This default refuses.
    fn act_apply(&self, id: &str) -> Result<(), String> {
        let _ = id;
        Err("read-only MCP server".into())
    }

    /// A plan-state write that runs immediately, as the writer's command
    /// does. `args` is the tool's JSON. This default refuses.
    fn planning_write(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that write is not available".into())
    }

    /// The reading-copy EPUB. The file is written outside the replica. This
    /// default refuses.
    fn publish(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that write is not available".into())
    }

    /// Interchange, the attribution log, or an import.
    /// Export writes outside the replica. This default refuses.
    fn exchange(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that write is not available".into())
    }

    /// Git, GitHub, S3, or Drive. Status has no key material. This default refuses.
    fn remote(&self, tool: &str, args: &str) -> Result<String, String> {
        let _ = (tool, args);
        Err("that write is not available".into())
    }

    /// One Compendium sheet read. `id` and `book_id` are empty when unused.
    /// `includeInAi: false` stays hidden.
    fn sheet_read(&self, tool: &str, id: &str, book_id: &str) -> Result<String, String> {
        let _ = (tool, id, book_id);
        Err("that read is not available".into())
    }

    /// One library or editing read that uses the open universe. `book_id` and
    /// `handle` are empty when the tool does not take them.
    fn library_read(&self, tool: &str, book_id: &str, handle: &str) -> Result<String, String> {
        let _ = (tool, book_id, handle);
        Err("that read is not available".into())
    }

    /// Recents live in app-data. This default refuses.
    fn list_recents(&self) -> Result<String, String> {
        Err("recents are not available".into())
    }

    /// Spellcheck the supplied text. Prose is not logged. This default refuses.
    fn spell_lint(&self, text: &str, extra: &[String]) -> Result<String, String> {
        let _ = (text, extra);
        Err("spellcheck is not available".into())
    }

    /// Add one personal-dictionary word. This default refuses.
    fn spell_add_word(&self, word: &str) -> Result<String, String> {
        let _ = word;
        Err("spellcheck is not available".into())
    }

    /// Remove one personal-dictionary word. This default refuses.
    fn spell_remove_word(&self, word: &str) -> Result<String, String> {
        let _ = word;
        Err("spellcheck is not available".into())
    }

    /// Application, universe, or book grant for one call. The default allows it.
    /// The desktop host refuses when the winning scope is tighter.
    fn scope_ok(&self, tool: &str, book_id: Option<&str>) -> Result<(), String> {
        let _ = (tool, book_id);
        Ok(())
    }

    /// Open a universe this install already knows. `id` is from recents, not a path.
    /// This default refuses.
    fn open_universe(&self, id: &str) -> Result<String, String> {
        let _ = id;
        Err("opening a universe is not available".into())
    }
}

/// Host factory over the universe the app already has open.
///
/// The desktop process passes that session in. This crate does not open a
/// second replica lock. [`Self::with_patch_queue`] persists through
/// `universe::enqueue_patch`. The default closure refuses every enqueue.
pub struct OpenUniverseHost {
    open: Arc<Mutex<universe::OpenUniverse>>,
    persist: bool,
    /// App-data directory for the attribution store. Absent refuses those tools.
    attr_dir: Option<PathBuf>,
    /// Planning at Act instead of Propose.
    planning_act: bool,
}

impl OpenUniverseHost {
    pub fn new(open: universe::OpenUniverse) -> Self {
        Self {
            open: Arc::new(Mutex::new(open)),
            persist: false,
            attr_dir: None,
            planning_act: false,
        }
    }

    /// Run Planning at Act: state tools immediate, records applied on enqueue.
    pub fn with_planning_act(mut self) -> Self {
        self.planning_act = true;
        self
    }

    /// Read and write attribution policy and spans in this app-data directory.
    pub fn with_attribution(mut self, dir: impl Into<PathBuf>) -> Self {
        self.attr_dir = Some(dir.into());
        self
    }

    /// Queue, accept, and reject patches in this universe. The server still
    /// checks permission, origin, and caps before this runs.
    pub fn with_patch_queue(mut self) -> Self {
        self.persist = true;
        self
    }

    fn lock(&self) -> Result<MutexGuard<'_, universe::OpenUniverse>, String> {
        self.open
            .lock()
            .map_err(|_| "universe lock poisoned".to_string())
    }

    fn attr_store(&self, universe_id: &str) -> Result<attribution::Store, String> {
        let dir = self
            .attr_dir
            .as_ref()
            .ok_or_else(|| "attribution is not available".to_string())?;
        let (device_id, _) = universe::load_or_create_device(dir).map_err(|err| err.to_string())?;
        attribution::Store::open(dir, universe_id, &device_id).map_err(|err| err.to_string())
    }
}

impl HostFactory for OpenUniverseHost {
    fn host(&self) -> Result<JobHost, String> {
        let jail = {
            let open = self.lock()?;
            open.jail.clone()
        };
        let enqueue: EnqueueFn = if self.persist {
            let open = Arc::clone(&self.open);
            Arc::new(move |rec| {
                let guard = open
                    .lock()
                    .map_err(|_| "universe lock poisoned".to_string())?;
                let stored = universe::enqueue_patch(&guard, rec).map_err(|err| err.to_string())?;
                Ok(stored.id.into())
            })
        } else {
            Arc::new(|_| Err("read-only MCP server".into()))
        };
        Ok(JobHost {
            jail,
            explicit_ids: Arc::new(Vec::new()),
            job: JobName::Mcp,
            session_id: "mcp".into(),
            enqueue,
            on_event: Arc::new(|_| {}),
            reads: Default::default(),
        })
    }

    fn universe(&self) -> Result<Universe, String> {
        Ok(self.lock()?.universe.clone())
    }

    fn book_index(&self, book_id: &str) -> Result<BookIndex, String> {
        let open = self.lock()?;
        universe::get_book_index(&open, book_id).map_err(|e| e.to_string())
    }

    fn accept_proposal(&self, id: &str) -> Result<String, String> {
        if !self.persist {
            return Err("read-only MCP server".into());
        }
        let mut open = self.lock()?;
        universe::apply_patch_detailed(&mut open, id, None).map_err(|err| err.to_string())?;
        Ok(format!("Accepted {id}"))
    }

    fn acts(&self, area: &str, book_id: &str) -> Result<bool, String> {
        let _ = book_id;
        Ok(area == "Planning" && self.planning_act)
    }

    fn act_apply(&self, id: &str) -> Result<(), String> {
        if !self.persist || !self.planning_act {
            return Err("Planning is not at act".into());
        }
        let mut open = self.lock()?;
        universe::apply_patch_detailed(&mut open, id, None).map_err(|err| err.to_string())?;
        Ok(())
    }

    fn reject_proposal(&self, id: &str) -> Result<String, String> {
        if !self.persist {
            return Err("read-only MCP server".into());
        }
        let open = self.lock()?;
        universe::reject_patch(&open, id).map_err(|err| err.to_string())?;
        Ok(format!("Rejected {id}"))
    }

    fn library_read(&self, tool: &str, book_id: &str, handle: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::library::read_json(&open, tool, book_id, handle)
    }

    fn sheet_read(&self, tool: &str, id: &str, book_id: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::compendium::read_json(&open, tool, id, book_id)
    }

    fn jobs_read(&self, tool: &str, id: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::jobs::read_json(&open, tool, id)
    }

    fn job_start(&self, spec: &aa_ipc::JobSpec) -> Result<String, String> {
        let _ = spec;
        let id = format!(
            "job_{}",
            universe::new_ulid().map_err(|err| err.to_string())?
        );
        serde_json::to_string(&aa_ipc::JobStartResult {
            id,
            frozen: Vec::new(),
        })
        .map_err(|err| err.to_string())
    }

    fn job_abort(&self) -> Result<String, String> {
        Ok("Aborted".into())
    }

    fn work_read(&self, tool: &str, book_id: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::metadata::work_read_json(&open, tool, book_id)
    }

    fn metadata_read(&self, tool: &str) -> Result<String, String> {
        let open = self.lock()?;
        match tool {
            "universe_settings_get" => crate::metadata::read_json(&open, tool),
            "attribution_policy_get" | "attribution_inspect" => {
                let store = self.attr_store(&open.universe.id)?;
                crate::metadata::attr_read(&store, tool)
            }
            _ => Err(format!("{tool} is not available")),
        }
    }

    fn metadata_write(&self, tool: &str, args: &str) -> Result<String, String> {
        if tool == "attribution_policy_set" {
            let open = self.lock()?;
            let store = self.attr_store(&open.universe.id)?;
            return crate::metadata::attr_write(&store, tool, args);
        }
        let mut open = self.lock()?;
        crate::metadata::write_json(&mut open, tool, args)
    }

    fn planning_read(&self, tool: &str, args: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::planning::read_json(&open, tool, args)
    }

    fn planning_write(&self, tool: &str, args: &str) -> Result<String, String> {
        let mut open = self.lock()?;
        crate::planning::write_json(&mut open, tool, args)
    }

    fn publish(&self, tool: &str, args: &str) -> Result<String, String> {
        match tool {
            "epub_export" => {
                let mut open = self.lock()?;
                crate::publish::epub(&mut open, args)
            }
            _ => Err(format!("{tool} is not available")),
        }
    }

    fn exchange(&self, tool: &str, args: &str) -> Result<String, String> {
        match tool {
            "interchange_preview" => {
                let open = self.lock()?;
                crate::exchange::preview(&open, args)
            }
            "interchange_export" => {
                let open = self.lock()?;
                crate::exchange::export_copy(&open, args)
            }
            "attribution_export" => {
                let open = self.lock()?;
                let store = self.attr_store(&open.universe.id)?;
                crate::exchange::export_attribution(&open, &store, args)
            }
            "interchange_import" => {
                let mut open = self.lock()?;
                let imported = crate::exchange::import(&mut open, args)?;
                serde_json::to_string(&imported).map_err(|err| err.to_string())
            }
            _ => Err(format!("{tool} is not available")),
        }
    }

    fn remote(&self, tool: &str, args: &str) -> Result<String, String> {
        let open = self.lock()?;
        crate::remotes::call(&open, tool, args)
    }

    fn spell_lint(&self, text: &str, extra: &[String]) -> Result<String, String> {
        let open = self.lock()?;
        crate::library::spell_lint(&open, text, extra)
    }

    fn spell_add_word(&self, word: &str) -> Result<String, String> {
        let mut open = self.lock()?;
        crate::library::spell_add(&mut open, word)
    }

    fn spell_remove_word(&self, word: &str) -> Result<String, String> {
        let mut open = self.lock()?;
        crate::library::spell_remove(&mut open, word)
    }
}

pub(crate) fn mcp_host(
    factory: &dyn HostFactory,
    origin: Option<PatchOrigin>,
    limits: &McpLimits,
    reads: &aa_agent::ReadLog,
) -> Result<JobHost, String> {
    let mut host = factory.host()?;
    host.job = JobName::Mcp;
    host.explicit_ids = Arc::new(Vec::new());
    host.reads = Arc::clone(reads);
    let inner = Arc::clone(&host.enqueue);
    let limits = *limits;
    let jail = host.jail.clone();
    host.enqueue = Arc::new(move |mut rec| {
        rec.job = JobName::Mcp;
        let Some(origin) = origin.clone() else {
            return Err("mcp origin is not set".into());
        };
        rec.origin = Some(origin);
        caps::enforce(&jail, &rec, &limits)?;
        inner(rec)
    });
    Ok(host)
}
