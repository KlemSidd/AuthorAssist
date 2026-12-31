//! Who sent a command: the window, or an MCP connection.
//!
//! The window's writes are refused while it lags behind a universe switch an MCP client made
//! (`AppState::lock_window_write`). A command an MCP connection runs through the registry is
//! not the window's: its writes pass that connection's own check instead (the connection is
//! still live, Sync is not running), taken under the same `write_mu` hold. The same command
//! body runs for both callers.

use std::cell::RefCell;

use crate::error::InvokeError;

type Check = Box<dyn Fn() -> Result<(), String>>;

thread_local! {
    static CONNECTION_CHECK: RefCell<Option<Check>> = const { RefCell::new(None) };
}

/// Runs `f` on this thread as an MCP connection whose writes pass `check`.
///
/// A registry command runs on the calling thread (`Registry::invoke`), so a command `f`
/// invokes sees the check. Nested calls restore the outer check. Android has no MCP
/// listener, so nothing calls it there.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn as_connection<T>(
    check: impl Fn() -> Result<(), String> + 'static,
    f: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Check>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            CONNECTION_CHECK.with(|slot| *slot.borrow_mut() = outer);
        }
    }
    let outer = CONNECTION_CHECK.with(|slot| slot.borrow_mut().replace(Box::new(check)));
    let _restore = Restore(outer);
    f()
}

/// `None` when the window sent the command. Otherwise the connection's check, run now.
pub(crate) fn connection_check() -> Option<Result<(), InvokeError>> {
    CONNECTION_CHECK.with(|slot| {
        slot.borrow().as_ref().map(|check| {
            check().map_err(|message| InvokeError {
                code: "mcp-refused".into(),
                message,
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_no_check_and_a_connection_restores_the_outer_one() {
        assert!(connection_check().is_none());
        as_connection(
            || Err("outer".into()),
            || {
                as_connection(
                    || Ok(()),
                    || assert!(matches!(connection_check(), Some(Ok(())))),
                );
                let err = connection_check().unwrap().unwrap_err();
                assert_eq!(err.message, "outer");
            },
        );
        assert!(connection_check().is_none());
    }
}
