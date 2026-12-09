//! Crash report endpoints (SPEC §12.2). All of them are for the local
//! full-permission client only.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use axum::extract::{ConnectInfo, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use klight_persist::crash::{self, CrashRecord};

use super::{local_only, AppState};
use crate::protocol::{CrashReportInfo, CrashReportText};

/// Where the issue is opened: the project's repository.
const ISSUE_URL: &str = "https://github.com/kernel-machine/KLight/issues/new";
/// The whole URL stays under this many characters (browsers and GitHub refuse
/// much longer ones).
const MAX_URL_CHARS: usize = 7000;

/// Percent-encodes everything but the unreserved characters of RFC 3986.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_with(title: &str, body: &str) -> String {
    format!(
        "{ISSUE_URL}?labels=crash&title={}&body={}",
        encode(title),
        encode(body)
    )
}

/// The pre-filled issue for a record. The body is shrunk until the URL fits:
/// backtrace frames first (down to 5), then the oldest log lines, then the
/// frames down to none; as a last resort the text is cut.
pub(super) fn issue_url(r: &CrashRecord, log: &[String], home: Option<&Path>) -> String {
    let title = crash::issue_title(r);
    let fits = |frames: usize, lines: usize| {
        let url = url_with(&title, &crash::issue_body(r, log, home, frames, lines));
        (url.len() <= MAX_URL_CHARS).then_some(url)
    };
    for frames in (5..=crash::ISSUE_FRAMES).rev() {
        if let Some(u) = fits(frames, crash::ISSUE_LOG_LINES) {
            return u;
        }
    }
    for lines in (0..crash::ISSUE_LOG_LINES).rev() {
        if let Some(u) = fits(5, lines) {
            return u;
        }
    }
    for frames in (0..5).rev() {
        if let Some(u) = fits(frames, 0) {
            return u;
        }
    }
    // Even the header is too long (a huge panic message): cut the text.
    let mut body: Vec<char> = crash::issue_body(r, log, home, 0, 0).chars().collect();
    loop {
        body.truncate(body.len() / 2);
        let text: String = body.iter().collect();
        let url = url_with(&title, &text);
        if url.len() <= MAX_URL_CHARS || body.is_empty() {
            return url;
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from)
}

/// A refusal: the status and what to tell the client.
type Fail = (StatusCode, &'static str);

fn check(addr: SocketAddr, s: &AppState) -> Result<PathBuf, Fail> {
    if !local_only(addr, s.config.local_permission) {
        return Err((
            StatusCode::FORBIDDEN,
            "crash reports are only available to the local full-permission client",
        ));
    }
    s.config
        .crash_dir
        .clone()
        .ok_or((StatusCode::NOT_FOUND, "crash reports are not enabled"))
}

fn refresh_count(s: &AppState, dir: &Path) {
    s.config
        .crash_count
        .store(crash::count_records(dir), Ordering::Relaxed);
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("crash report task failed: {e}"),
        )
            .into_response()
    })
}

/// The record, or the response that says why not (400 bad id, 404 missing).
fn load(dir: &Path, id: &str) -> Result<CrashRecord, Fail> {
    if !crash::valid_id(id) {
        return Err((StatusCode::BAD_REQUEST, "invalid crash report id"));
    }
    crash::read_record(dir, id).map_err(|_| (StatusCode::NOT_FOUND, "no such crash report"))
}

fn report_text(s: &AppState, r: &CrashRecord) -> String {
    let log = s
        .config
        .log_dir
        .as_deref()
        .map(|d| crash::log_tail(d, r.at_ms, crash::REPORT_LOG_LINES))
        .unwrap_or_default();
    crash::render_report(r, &log, home_dir().as_deref())
}

pub(super) async fn list(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
) -> Response {
    let dir = match check(addr, &s) {
        Ok(d) => d,
        Err(f) => return f.into_response(),
    };
    match blocking(move || crash::list_records(&dir)).await {
        Ok(records) => Json(
            records
                .into_iter()
                .map(|r| CrashReportInfo {
                    signature: crash::signature(&r),
                    id: r.id,
                    kind: r.kind,
                    at_ms: r.at_ms,
                    message: r.message,
                    location: r.location,
                    exit: r.exit,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(r) => r,
    }
}

pub(super) async fn get_one(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let dir = match check(addr, &s) {
        Ok(d) => d,
        Err(f) => return f.into_response(),
    };
    let log_dir = s.config.log_dir.clone();
    let built = blocking(move || {
        let r = load(&dir, &id)?;
        let log = log_dir
            .as_deref()
            .map(|d| crash::log_tail(d, r.at_ms, crash::REPORT_LOG_LINES))
            .unwrap_or_default();
        let home = home_dir();
        Ok::<_, Fail>(CrashReportText {
            text: crash::render_report(&r, &log, home.as_deref()),
            issue_url: issue_url(&r, &log, home.as_deref()),
            id: r.id,
        })
    })
    .await;
    match built {
        Ok(Ok(text)) => Json(text).into_response(),
        Ok(Err(f)) => f.into_response(),
        Err(r) => r,
    }
}

pub(super) async fn download(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let dir = match check(addr, &s) {
        Ok(d) => d,
        Err(f) => return f.into_response(),
    };
    let state = s.clone();
    let built = blocking(move || {
        let r = load(&dir, &id)?;
        Ok::<_, Fail>((r.id.clone(), report_text(&state, &r)))
    })
    .await;
    match built {
        Ok(Ok((id, text))) => (
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"klight-crash-{id}.txt\""),
                ),
            ],
            text,
        )
            .into_response(),
        Ok(Err(f)) => f.into_response(),
        Err(r) => r,
    }
}

pub(super) async fn delete_one(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let dir = match check(addr, &s) {
        Ok(d) => d,
        Err(f) => return f.into_response(),
    };
    if !crash::valid_id(&id) {
        return (StatusCode::BAD_REQUEST, "invalid crash report id").into_response();
    }
    let counted = dir.clone();
    let done = blocking(move || crash::remove_record(&dir, &id)).await;
    refresh_count(&s, &counted);
    match done {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(r) => r,
    }
}

pub(super) async fn delete_all(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
) -> Response {
    let dir = match check(addr, &s) {
        Ok(d) => d,
        Err(f) => return f.into_response(),
    };
    let counted = dir.clone();
    let done = blocking(move || crash::remove_all_records(&dir)).await;
    refresh_count(&s, &counted);
    match done {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(r) => r,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use klight_persist::crash::CrashKind;

    fn record() -> CrashRecord {
        let mut r = CrashRecord::new(CrashKind::Panic, 5, 1, 0, "1.0.0");
        r.message = Some("boom & <bad> \"quote\"".into());
        r.backtrace = Some(
            (0..40)
                .map(|i| {
                    format!("  {i}: some::long::function::name_{i}\n             at /x/y/z{i}.rs:1")
                })
                .collect::<Vec<_>>()
                .join("\n"),
        );
        r
    }

    #[test]
    fn encoding_keeps_only_unreserved_characters() {
        assert_eq!(encode("a b&c=d/é~"), "a%20b%26c%3Dd%2F%C3%A9~");
        assert_eq!(encode("AZaz09-_."), "AZaz09-_.");
    }

    #[test]
    fn the_url_points_at_the_repository_and_carries_the_summary() {
        let url = issue_url(&record(), &[], None);
        assert!(url.starts_with(
            "https://github.com/kernel-machine/KLight/issues/new?labels=crash&title=Crash%3A"
        ));
        assert!(url.contains("&body="));
        assert!(url.contains("boom%20%26%20%3Cbad%3E"));
        assert!(!url.contains(' ') && !url.contains('<'));
    }

    #[test]
    fn the_url_is_shrunk_to_fit_and_keeps_the_newest_log_lines() {
        let log: Vec<String> = (0..200)
            .map(|i| format!("2026-01-01T00:00:00Z INFO line number {i} with some padding text"))
            .collect();
        let url = issue_url(&record(), &log, None);
        assert!(url.len() <= MAX_URL_CHARS, "{}", url.len());
        // The newest line survives, the oldest of the 30 does not need to.
        assert!(url.contains("line%20number%20199"));
        assert!(!url.contains("line%20number%20100"));
    }

    #[test]
    fn a_huge_message_still_gives_a_short_url() {
        let mut r = record();
        r.message = Some("x".repeat(50_000));
        let url = issue_url(&r, &[], None);
        assert!(url.len() <= MAX_URL_CHARS);
        assert!(url.starts_with(ISSUE_URL));
    }
}
