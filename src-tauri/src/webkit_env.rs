// WebKitGTK workaround for Linux.
//
// With the NVIDIA proprietary driver, WebKitGTK's DMA-BUF renderer cannot
// create its GBM EGL display and the process aborts before the window opens
// ("Could not create GBM EGL display: EGL_NOT_INITIALIZED. Aborting...").
// Turning that renderer off is the known fix; the UI does not need it.

/// The variable WebKitGTK reads to turn off its DMA-BUF renderer.
pub const DISABLE_DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// Whether the launch should set [`DISABLE_DMABUF`]: only when the user has
/// not set it already, so `WEBKIT_DISABLE_DMABUF_RENDERER=0` still turns the
/// renderer back on.
pub fn should_disable_dmabuf(current: Option<&std::ffi::OsStr>) -> bool {
    current.is_none()
}

/// Sets [`DISABLE_DMABUF`] for this process (and the webview it starts)
/// unless the user chose a value. Call it before Tauri starts, while the
/// process has a single thread.
#[cfg(target_os = "linux")]
pub fn apply() {
    if should_disable_dmabuf(std::env::var_os(DISABLE_DMABUF).as_deref()) {
        std::env::set_var(DISABLE_DMABUF, "1");
    }
}

/// Nothing to do outside Linux: WebKitGTK is not used there.
#[cfg(not(target_os = "linux"))]
pub fn apply() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn unset_variable_is_set() {
        assert!(should_disable_dmabuf(None));
    }

    #[test]
    fn user_choice_is_kept() {
        assert!(!should_disable_dmabuf(Some(OsStr::new("0"))));
        assert!(!should_disable_dmabuf(Some(OsStr::new("1"))));
        assert!(!should_disable_dmabuf(Some(OsStr::new(""))));
    }
}
