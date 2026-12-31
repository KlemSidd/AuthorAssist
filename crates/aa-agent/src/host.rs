use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aa_ipc::{JobName, PatchRecord};
use serde_json::Value;
use universe::PathJail;

/// A record in the patch queue, and whether it was also applied at Act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub id: String,
    pub state: QueuedState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuedState {
    /// It waits for the writer.
    Waiting,
    Applied,
    /// The level is Act, and it waits anyway, for this reason.
    Held(String),
}

impl<T: Into<String>> From<T> for Queued {
    fn from(id: T) -> Self {
        Self {
            id: id.into(),
            state: QueuedState::Waiting,
        }
    }
}

impl Queued {
    /// What the agent reads.
    pub fn reply(&self) -> String {
        let id = &self.id;
        match &self.state {
            QueuedState::Waiting => format!("Enqueued {id}"),
            QueuedState::Applied => format!("Applied {id}"),
            QueuedState::Held(why) => {
                format!("Enqueued {id} (not applied; it waits in the writer's Inbox: {why})")
            }
        }
    }
}

pub type EnqueueFn = Arc<dyn Fn(PatchRecord) -> std::result::Result<Queued, String> + Send + Sync>;
pub type EventFn = Arc<dyn Fn(Value) + Send + Sync>;

/// Hash of each file's full text when a jailed `read` returned it, keyed by
/// replica-relative POSIX path. Shared so an MCP connection keeps it across calls.
pub type ReadLog = Arc<Mutex<HashMap<String, String>>>;

#[derive(Clone)]
pub struct JobHost {
    pub jail: PathJail,
    pub explicit_ids: Arc<Vec<String>>,
    pub job: JobName,
    pub session_id: String,
    pub enqueue: EnqueueFn,
    pub on_event: EventFn,
    pub reads: ReadLog,
}

impl JobHost {
    pub fn emit(&self, event: Value) {
        (self.on_event)(event);
    }

    pub fn enqueue(&self, rec: PatchRecord) -> std::result::Result<Queued, String> {
        (self.enqueue)(rec)
    }

    pub fn explicit_set(&self) -> std::collections::HashSet<String> {
        self.explicit_ids.iter().cloned().collect()
    }

    pub fn note_read(&self, rel: &str, hash: String) {
        if let Ok(mut g) = self.reads.lock() {
            g.insert(rel.replace('\\', "/"), hash);
        }
    }

    pub fn read_hash(&self, rel: &str) -> Option<String> {
        self.reads
            .lock()
            .ok()?
            .get(&rel.replace('\\', "/"))
            .cloned()
    }
}
