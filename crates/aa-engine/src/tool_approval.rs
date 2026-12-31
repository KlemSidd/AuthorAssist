//! Oneshot waits for Workshop "confirm each call".
//!
//! The agent wrapper registers a call id and waits. Allow and Deny resolve
//! that one wait. Abort denies every wait that is still pending. Dropping a
//! wait forgets it, so a timeout does not leave a stale Allow button.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};

use tokio::sync::oneshot;

#[derive(Default)]
pub struct ToolApprovals {
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl ToolApprovals {
    /// Register `call_id` immediately. The future completes with the writer's
    /// choice. A dropped future, a dropped sender, or Abort resolves as deny.
    /// Android has no outside tools, so only tests construct a wait there.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn wait(self: &Arc<Self>, call_id: String) -> Pin<Box<dyn Future<Output = bool> + Send>> {
        let (tx, rx) = oneshot::channel();
        self.lock().insert(call_id.clone(), tx);
        Box::pin(Wait {
            guard: RemoveOnDrop {
                approvals: Arc::clone(self),
                id: call_id,
            },
            rx,
        })
    }

    /// `true` when a waiter was still registered and received `allow`.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn resolve(&self, call_id: &str, allow: bool) -> bool {
        match self.lock().remove(call_id) {
            Some(tx) => tx.send(allow).is_ok(),
            None => false,
        }
    }

    pub fn deny_all(&self) {
        for (_, tx) in self.lock().drain() {
            let _ = tx.send(false);
        }
    }

    #[cfg(test)]
    pub fn is_waiting(&self, call_id: &str) -> bool {
        self.lock().contains_key(call_id)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<bool>>> {
        self.pending.lock().unwrap_or_else(|err| err.into_inner())
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
struct RemoveOnDrop {
    approvals: Arc<ToolApprovals>,
    id: String,
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        self.approvals.lock().remove(&self.id);
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
struct Wait {
    guard: RemoveOnDrop,
    rx: oneshot::Receiver<bool>,
}

impl Future for Wait {
    type Output = bool;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<bool> {
        let this = self.get_mut();
        let _kept = &this.guard;
        match Pin::new(&mut this.rx).poll(cx) {
            Poll::Ready(Ok(allow)) => Poll::Ready(allow),
            Poll::Ready(Err(_)) => Poll::Ready(false),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(not(target_os = "android"))]
pub fn gate(approvals: Arc<ToolApprovals>) -> aa_agent::CallGate {
    Arc::new(move |call_id| approvals.wait(call_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_wait_forgets_the_call() {
        let approvals = Arc::new(ToolApprovals::default());
        let pending = approvals.wait("call-1".into());
        assert!(approvals.is_waiting("call-1"));
        drop(pending);
        assert!(!approvals.is_waiting("call-1"));
    }

    #[test]
    fn resolve_reaches_the_waiter_and_a_second_answer_misses() {
        let approvals = Arc::new(ToolApprovals::default());
        let pending = approvals.wait("call-1".into());
        assert!(approvals.resolve("call-1", true));
        assert!(!approvals.is_waiting("call-1"));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(runtime.block_on(pending));
        assert!(!approvals.resolve("call-1", false));
    }

    #[test]
    fn deny_all_resolves_every_pending_wait_as_deny() {
        let approvals = Arc::new(ToolApprovals::default());
        let first = approvals.wait("call-1".into());
        let second = approvals.wait("call-2".into());
        approvals.deny_all();
        assert!(!approvals.is_waiting("call-1"));
        assert!(!approvals.is_waiting("call-2"));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(!runtime.block_on(first));
        assert!(!runtime.block_on(second));
    }
}
