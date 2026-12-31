//! WebKitGTK's DMA-BUF renderer shows a blank window, or fails with
//! "Failed to create GBM buffer", on NVIDIA's proprietary driver. Packaged
//! builds turn that renderer off when the NVIDIA kernel driver is loaded.
//! WebKit then draws through shared memory, which is fast enough for an editor.
//!
//! A writer who sets either variable keeps their own value.

const DISABLE_DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
const DISABLE_GBM: &str = "WEBKIT_DMABUF_RENDERER_DISABLE_GBM";
const NVIDIA_DRIVER: &str = "/proc/driver/nvidia/version";

/// Call before Tauri or GTK starts any thread.
pub(crate) fn apply_webkit_workaround() {
    let user_set =
        std::env::var_os(DISABLE_DMABUF).is_some() || std::env::var_os(DISABLE_GBM).is_some();
    let nvidia = std::path::Path::new(NVIDIA_DRIVER).exists();
    if needs_workaround(nvidia, user_set) {
        // Edition 2021: `set_var` is safe. No other thread exists yet.
        std::env::set_var(DISABLE_DMABUF, "1");
    }
}

fn needs_workaround(nvidia: bool, user_set: bool) -> bool {
    nvidia && !user_set
}

#[cfg(test)]
mod tests {
    use super::needs_workaround;

    #[test]
    fn only_nvidia_without_a_user_value() {
        assert!(needs_workaround(true, false));
        assert!(!needs_workaround(true, true));
        assert!(!needs_workaround(false, false));
        assert!(!needs_workaround(false, true));
    }
}
