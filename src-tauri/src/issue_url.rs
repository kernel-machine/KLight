// The only address the desktop shell opens in the system browser: the "new
// issue" page of the project, which the crash report dialog pre-fills (SPEC
// §12.2). Kept free of any Tauri type so that the workspace tests can include
// and check it (`crates/klight-engine/tests/desktop_bundle.rs`).

/// Everything an issue URL has to start with.
pub const ISSUE_URL_PREFIX: &str = "https://github.com/kernel-machine/KLight/issues/new?";

/// True for a URL the shell may open: the project's new-issue page, with no
/// whitespace or control characters (the page encodes them).
pub fn allowed(url: &str) -> bool {
    url.starts_with(ISSUE_URL_PREFIX) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}
