// The engine's startup progress, for the loading screen (`loader/index.html`).
//
// While it reads the fixture library the engine prints
// `PROGRESS fixtures <done> <total>` on its stdout (one line per percent);
// the supervisor passes its stdout on, and the shell reads it here.
//
// Kept free of any Tauri type so that the workspace tests
// (`crates/klight-engine/tests/desktop_progress.rs`) can include and check it
// against the real engine.

/// What the engine is doing, and how far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

impl Progress {
    /// 0 to 100; an empty library is complete.
    pub fn percent(&self) -> u64 {
        (self.done.min(self.total) * 100)
            .checked_div(self.total)
            .unwrap_or(100)
    }
}

/// The progress a line of the engine's stdout reports, if it is one.
pub fn parse(line: &str) -> Option<Progress> {
    let mut words = line.split_whitespace();
    if words.next()? != "PROGRESS" || words.next()? != "fixtures" {
        return None;
    }
    let done = words.next()?.parse().ok()?;
    let total = words.next()?.parse().ok()?;
    words.next().is_none().then_some(Progress { done, total })
}

/// The script that shows `p` on the loading screen; does nothing on a page
/// that does not define the function (the UI, once loaded).
pub fn script(p: Progress) -> String {
    format!(
        "window.__klightProgress && window.__klightProgress({}, {}, {})",
        p.done,
        p.total,
        p.percent()
    )
}
