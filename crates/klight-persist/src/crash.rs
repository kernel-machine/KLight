//! Crash records (SPEC §12.2): small JSON files left by the engine (panics) and
//! the supervisor (error exits, signals, hangs), and the text of a report built
//! from one record plus the tail of the engine log.
//!
//! Nothing here touches the network. Timestamps are Unix milliseconds.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{write_atomic, PersistError};

/// Name prefix of the engine log files (`tracing-appender` daily rolling).
pub const LOG_FILE_PREFIX: &str = "klight-engine.log";
/// How many records are kept; older ones are deleted at engine startup.
pub const KEEP_RECORDS: usize = 20;
/// Lines of log kept in a full report.
pub const REPORT_LOG_LINES: usize = 200;
/// Lines of log put in the body of a GitHub issue.
pub const ISSUE_LOG_LINES: usize = 30;
/// Backtrace frames put in the body of a GitHub issue.
pub const ISSUE_FRAMES: usize = 15;

/// Log files modified later than the crash plus this are not its log.
const LOG_SLACK_MS: u64 = 60_000;
/// At most this many bytes are read from the end of one log file.
const LOG_READ_BYTES: u64 = 2 * 1024 * 1024;
/// At most this size for one record file.
const RECORD_MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    /// A panic in the engine.
    Panic,
    /// The engine exited with an error or a signal.
    Exit,
    /// The engine stopped sending heartbeats and was killed.
    Hang,
}

impl CrashKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CrashKind::Panic => "panic",
            CrashKind::Exit => "exit",
            CrashKind::Hang => "hang",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashRecord {
    /// `<at_ms>-<pid>-<n>`, also the file stem.
    pub id: String,
    pub kind: CrashKind,
    pub at_ms: u64,
    pub version: String,
    /// Engine pid (for `exit` and `hang`: the dead engine's).
    pub pid: u32,
    pub os: String,
    pub arch: String,
    pub thread: Option<String>,
    pub message: Option<String>,
    /// `file:line:col`.
    pub location: Option<String>,
    pub backtrace: Option<String>,
    /// `exit status: 101`, `signal 9 (SIGKILL)`.
    pub exit: Option<String>,
    /// Hang only: how long the heartbeat had been silent.
    pub silent_ms: Option<u64>,
    /// How long the engine had run.
    pub run_ms: Option<u64>,
}

impl CrashRecord {
    /// A record with the system fields filled and everything else empty.
    pub fn new(kind: CrashKind, at_ms: u64, pid: u32, n: u32, version: &str) -> Self {
        CrashRecord {
            id: make_id(at_ms, pid, n),
            kind,
            at_ms,
            version: version.to_owned(),
            pid,
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            thread: None,
            message: None,
            location: None,
            backtrace: None,
            exit: None,
            silent_ms: None,
            run_ms: None,
        }
    }
}

/// Current time in Unix milliseconds (0 if the clock is before 1970).
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub fn make_id(at_ms: u64, pid: u32, n: u32) -> String {
    format!("{at_ms}-{pid}-{n}")
}

/// Ids are `[0-9a-z-]`, so a request cannot reach outside the directory.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'-')
}

fn bad_id(id: &str) -> PersistError {
    PersistError::Json(format!("invalid crash report id {id:?}"))
}

fn record_path(dir: &Path, id: &str) -> std::path::PathBuf {
    dir.join(format!("{id}.json"))
}

pub fn write_record(dir: &Path, r: &CrashRecord) -> Result<(), PersistError> {
    if !valid_id(&r.id) {
        return Err(bad_id(&r.id));
    }
    let mut bytes = serde_json::to_vec_pretty(r).map_err(|e| PersistError::Json(e.to_string()))?;
    bytes.push(b'\n');
    write_atomic(&record_path(dir, &r.id), &bytes)
}

fn read_path(path: &Path) -> Result<CrashRecord, PersistError> {
    let meta = fs::metadata(path).map_err(crate::io_err(path))?;
    if meta.len() > RECORD_MAX_BYTES {
        return Err(PersistError::TooLarge(meta.len()));
    }
    let bytes = fs::read(path).map_err(crate::io_err(path))?;
    serde_json::from_slice(&bytes).map_err(|e| PersistError::Json(e.to_string()))
}

pub fn read_record(dir: &Path, id: &str) -> Result<CrashRecord, PersistError> {
    if !valid_id(id) {
        return Err(bad_id(id));
    }
    read_path(&record_path(dir, id))
}

pub fn remove_record(dir: &Path, id: &str) -> Result<(), PersistError> {
    if !valid_id(id) {
        return Err(bad_id(id));
    }
    let path = record_path(dir, id);
    fs::remove_file(&path).map_err(crate::io_err(&path))
}

/// Every readable record, newest first. A damaged file is skipped with a
/// warning, never an error. A missing directory gives an empty list.
pub fn list_records(dir: &Path) -> Vec<CrashRecord> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        match read_path(&path) {
            Ok(r) => out.push(r),
            Err(e) => tracing::warn!("skipping crash record {}: {e}", path.display()),
        }
    }
    out.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then_with(|| b.id.cmp(&a.id)));
    out
}

/// Deletes every record file, damaged ones included. Returns how many.
pub fn remove_all_records(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        match fs::remove_file(entry.path()) {
            Ok(()) => n += 1,
            Err(e) => tracing::warn!("could not delete crash record {name}: {e}"),
        }
    }
    n
}

/// Number of record files, without reading them (cheap: a directory listing).
pub fn count_records(dir: &Path) -> u32 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let n = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && name.ends_with(".json")
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Keeps the newest `keep` records and deletes the others.
pub fn prune_records(dir: &Path, keep: usize) {
    for r in list_records(dir).into_iter().skip(keep) {
        if let Err(e) = remove_record(dir, &r.id) {
            tracing::warn!("could not prune crash record {}: {e}", r.id);
        }
    }
}

fn modified_ms(path: &Path) -> Option<u64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(d.as_millis()).ok()
}

fn read_tail(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(LOG_READ_BYTES);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(LOG_READ_BYTES).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if start > 0 {
        // The first line is probably cut.
        return Some(
            text.split_once('\n')
                .map(|x| x.1.to_owned())
                .unwrap_or_default(),
        );
    }
    Some(text)
}

/// Unix ms of a leading `YYYY-MM-DDTHH:MM:SS` UTC timestamp (the `tracing`
/// format), if the line starts with one.
fn line_time_ms(line: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| line.get(r)?.parse::<i64>().ok();
    if line.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, sec) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(((days * 24 + h) * 60 + mi) * 60 + sec)
        .ok()?
        .checked_mul(1000)
}

/// The last `max_lines` lines of the engine log up to the crash at `until_ms`
/// (plus a few seconds): the log file of the crash, found as the oldest one
/// modified since then, and the one before it. Lines are cut at the first
/// timestamp after the crash, so a report opened later, when the engine has
/// gone on writing, still ends where the crash did. Best effort: an unreadable
/// log gives no lines.
pub fn log_tail(log_dir: &Path, until_ms: u64, max_lines: usize) -> Vec<String> {
    let Ok(entries) = fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let mut files: Vec<(u64, std::path::PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(LOG_FILE_PREFIX))
        .filter_map(|e| Some((modified_ms(&e.path())?, e.path())))
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let cover = until_ms.saturating_sub(LOG_SLACK_MS);
    let idx = files
        .iter()
        .position(|(m, _)| *m >= cover)
        .unwrap_or(files.len().saturating_sub(1));
    let start = idx.saturating_sub(1);
    let end = (start + 2).min(files.len());
    let mut lines: Vec<String> = Vec::new();
    for (_, path) in files.get(start..end).unwrap_or(&[]) {
        if let Some(text) = read_tail(path) {
            lines.extend(text.lines().map(str::to_owned));
        }
    }
    let limit = until_ms.saturating_add(5_000);
    if let Some(cut) = lines
        .iter()
        .position(|l| line_time_ms(l).is_some_and(|t| t > limit))
    {
        lines.truncate(cut);
    }
    let skip = lines.len().saturating_sub(max_lines);
    lines.split_off(skip)
}

/// Replaces the home directory by `~`.
pub fn redact(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home else {
        return text.to_owned();
    };
    let h = home.to_string_lossy();
    let h = h.trim_end_matches(['/', '\\']);
    if h.is_empty() {
        return text.to_owned();
    }
    // Windows paths show up with either separator.
    let slashed = h.replace('\\', "/");
    text.replace(h, "~").replace(&slashed, "~")
}

fn header(r: &CrashRecord) -> String {
    let mut s = String::new();
    s.push_str(&format!("Kind: {}\n", r.kind.as_str()));
    s.push_str(&format!("Time: {} (Unix ms)\n", r.at_ms));
    s.push_str(&format!("Version: {}\n", r.version));
    s.push_str(&format!("System: {} {}\n", r.os, r.arch));
    s.push_str(&format!("Process: {}\n", r.pid));
    if let Some(t) = &r.thread {
        s.push_str(&format!("Thread: {t}\n"));
    }
    if let Some(m) = &r.message {
        s.push_str(&format!("Message: {m}\n"));
    }
    if let Some(l) = &r.location {
        s.push_str(&format!("Location: {l}\n"));
    }
    if let Some(e) = &r.exit {
        s.push_str(&format!("Exit: {e}\n"));
    }
    if let Some(v) = r.silent_ms {
        s.push_str(&format!("Silent for: {v} ms\n"));
    }
    if let Some(v) = r.run_ms {
        s.push_str(&format!("Ran for: {v} ms\n"));
    }
    s
}

/// The full text of a report: header, backtrace and log tail.
pub fn render_report(r: &CrashRecord, log: &[String], home: Option<&Path>) -> String {
    let mut s = String::from("KLight crash report\n===================\n");
    s.push_str(&header(r));
    if let Some(b) = &r.backtrace {
        s.push_str("\nBacktrace\n---------\n");
        s.push_str(b.trim_end());
        s.push('\n');
    }
    s.push_str(&format!(
        "\nLog (last {} lines)\n-------------------\n",
        log.len()
    ));
    for l in log {
        s.push_str(l);
        s.push('\n');
    }
    redact(&s, home)
}

/// Title of the GitHub issue.
pub fn issue_title(r: &CrashRecord) -> String {
    let what = match r.kind {
        CrashKind::Panic => "panic",
        CrashKind::Exit => "engine stopped",
        CrashKind::Hang => "engine hung",
    };
    let detail = r
        .message
        .as_deref()
        .or(r.exit.as_deref())
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("");
    let detail: String = detail.chars().take(80).collect();
    if detail.is_empty() {
        format!("Crash: {what} (v{})", r.version)
    } else {
        format!("Crash: {what}: {detail}")
    }
}

/// Splits a `std::backtrace` text into frames (a frame starts at `  N: name`).
fn frames(backtrace: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in backtrace.lines() {
        let t = line.trim_start();
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        let starts = digits > 0 && t.as_bytes().get(digits) == Some(&b':');
        match out.last_mut() {
            Some(last) if !starts => {
                last.push('\n');
                last.push_str(line);
            }
            _ => out.push(line.to_owned()),
        }
    }
    out
}

/// The body of the GitHub issue: a summary with the first `max_frames`
/// backtrace frames, the last `max_log_lines` log lines in a closed
/// `<details>` block, and a line about the clipboard.
pub fn issue_body(
    r: &CrashRecord,
    log: &[String],
    home: Option<&Path>,
    max_frames: usize,
    max_log_lines: usize,
) -> String {
    let mut s = String::new();
    s.push_str(&header(r));
    if max_frames > 0 {
        if let Some(b) = &r.backtrace {
            let all = frames(b);
            let n = all.len().min(max_frames);
            s.push_str(&format!("\nBacktrace (first {n} frames):\n```\n"));
            for f in all.iter().take(n) {
                s.push_str(&f.replace("```", "'''"));
                s.push('\n');
            }
            s.push_str("```\n");
        }
    }
    let skip = log.len().saturating_sub(max_log_lines);
    let shown = log.get(skip..).unwrap_or(&[]);
    if !shown.is_empty() {
        s.push_str("\n<details><summary>Log (last lines)</summary>\n\n```\n");
        for l in shown {
            s.push_str(&l.replace("```", "'''"));
            s.push('\n');
        }
        s.push_str("```\n\n</details>\n");
    }
    s.push_str(
        "\nThe full report is on your clipboard: paste it below, or attach the downloaded `.txt` file.\n",
    );
    redact(&s, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: u64, n: u32) -> CrashRecord {
        let mut r = CrashRecord::new(CrashKind::Panic, at, 42, n, "1.2.3");
        r.os = "linux".into();
        r.arch = "x86_64".into();
        r.thread = Some("klight-test".into());
        r.message = Some("boom at /home/ann/show".into());
        r.location = Some("/home/ann/src/main.rs:10:5".into());
        r.backtrace = Some(
            (0..20)
                .map(|i| format!("  {i}: frame_{i}\n             at /home/ann/src/f{i}.rs:1"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        r
    }

    #[test]
    fn round_trip() {
        let d = tempfile::tempdir().unwrap();
        let r = sample(1000, 0);
        write_record(d.path(), &r).unwrap();
        assert_eq!(read_record(d.path(), &r.id).unwrap(), r);
        assert_eq!(list_records(d.path()), vec![r.clone()]);
        assert_eq!(count_records(d.path()), 1);
        remove_record(d.path(), &r.id).unwrap();
        assert!(list_records(d.path()).is_empty());
        assert_eq!(count_records(d.path()), 0);
    }

    #[test]
    fn damaged_file_is_skipped() {
        let d = tempfile::tempdir().unwrap();
        write_record(d.path(), &sample(1, 0)).unwrap();
        fs::write(d.path().join("2-1-0.json"), b"{not json").unwrap();
        assert_eq!(list_records(d.path()).len(), 1);
    }

    #[test]
    fn remove_all_clears_damaged_files_too() {
        let d = tempfile::tempdir().unwrap();
        write_record(d.path(), &sample(1, 0)).unwrap();
        fs::write(d.path().join("2-1-0.json"), b"{not json").unwrap();
        fs::write(d.path().join("notes.txt"), b"keep").unwrap();
        assert_eq!(count_records(d.path()), 2);
        assert_eq!(remove_all_records(d.path()), 2);
        assert_eq!(count_records(d.path()), 0);
        assert!(d.path().join("notes.txt").exists());
    }

    #[test]
    fn missing_dir_is_empty() {
        assert!(list_records(Path::new("/nonexistent/klight-crash")).is_empty());
        assert_eq!(count_records(Path::new("/nonexistent/klight-crash")), 0);
    }

    #[test]
    fn prune_keeps_newest() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..5 {
            write_record(d.path(), &sample(100 + i, 0)).unwrap();
        }
        prune_records(d.path(), 2);
        let left: Vec<u64> = list_records(d.path()).iter().map(|r| r.at_ms).collect();
        assert_eq!(left, vec![104, 103]);
    }

    #[test]
    fn invalid_ids_are_refused() {
        let d = tempfile::tempdir().unwrap();
        for bad in ["../x", "a/b", "", "A1", "a.b", "x\0"] {
            assert!(read_record(d.path(), bad).is_err(), "{bad:?}");
            assert!(remove_record(d.path(), bad).is_err(), "{bad:?}");
        }
        let mut r = sample(1, 0);
        r.id = "../evil".into();
        assert!(write_record(d.path(), &r).is_err());
    }

    #[test]
    fn home_is_redacted() {
        assert_eq!(
            redact("/home/ann/x and /home/ann", Some(Path::new("/home/ann"))),
            "~/x and ~"
        );
        assert_eq!(redact("/home/ann", Some(Path::new("/"))), "/home/ann");
        assert_eq!(redact("/home/ann", None), "/home/ann");
    }

    #[test]
    fn log_tail_reads_two_files() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("klight-engine.log.2026-01-01"), "a\nb\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(d.path().join("klight-engine.log.2026-01-02"), "c\nd\ne\n").unwrap();
        fs::write(d.path().join("other.log"), "zzz\n").unwrap();
        let now = now_ms() + 1000;
        assert_eq!(log_tail(d.path(), now, 100), vec!["a", "b", "c", "d", "e"]);
        assert_eq!(log_tail(d.path(), now, 2), vec!["d", "e"]);
        assert!(log_tail(Path::new("/nonexistent/klight-logs"), now, 5).is_empty());
    }

    #[test]
    fn log_tail_stops_at_the_crash_even_when_read_later() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("klight-engine.log.2026-01-01"),
            "2026-01-01T10:00:00.1Z INFO before\n2026-01-01T10:00:30.0Z INFO crash\n\
             2026-01-01T10:04:00.0Z INFO after the restart\n",
        )
        .unwrap();
        // 2026-01-01T10:00:31Z
        assert_eq!(
            line_time_ms("2026-01-01T10:00:31.5Z x"),
            Some(1_767_261_631_000)
        );
        let log = log_tail(d.path(), 1_767_261_631_000, 100);
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[1].ends_with("crash"));
    }

    #[test]
    fn issue_body_limits_and_redacts() {
        let r = sample(5, 0);
        let log: Vec<String> = (0..50).map(|i| format!("line {i} /home/ann/x")).collect();
        let home = Some(Path::new("/home/ann"));
        let b = issue_body(&r, &log, home, 3, 4);
        assert!(b.contains("frame_2"));
        assert!(!b.contains("frame_3"));
        assert!(b.contains("line 49"));
        assert!(b.contains("line 46"));
        assert!(!b.contains("line 45"));
        assert!(b.contains("<details><summary>Log (last lines)</summary>"));
        assert!(b.contains("</details>"));
        assert!(!b.contains("/home/ann"));
        assert!(b.contains("~/x"));
        assert!(b.trim_end().ends_with(
            "The full report is on your clipboard: paste it below, or attach the downloaded `.txt` file."
        ));
        let none = issue_body(&r, &log, home, 0, 0);
        assert!(!none.contains("frame_0"));
        assert!(!none.contains("<details>"));
    }

    #[test]
    fn render_report_snapshot() {
        let mut r = CrashRecord::new(CrashKind::Exit, 7, 9, 1, "0.1.0");
        r.os = "linux".into();
        r.arch = "x86_64".into();
        r.exit = Some("signal 9 (SIGKILL)".into());
        r.run_ms = Some(1500);
        let text = render_report(
            &r,
            &["hello /home/ann".to_owned()],
            Some(Path::new("/home/ann")),
        );
        assert_eq!(
            text,
            "KLight crash report\n===================\n\
             Kind: exit\nTime: 7 (Unix ms)\nVersion: 0.1.0\nSystem: linux x86_64\n\
             Process: 9\nExit: signal 9 (SIGKILL)\nRan for: 1500 ms\n\
             \nLog (last 1 lines)\n-------------------\nhello ~\n"
        );
    }

    #[test]
    fn title_is_one_short_line() {
        let mut r = sample(1, 0);
        r.message = Some("x".repeat(300) + "\nsecond");
        let t = issue_title(&r);
        assert!(t.len() < 120 && !t.contains('\n'));
    }
}
