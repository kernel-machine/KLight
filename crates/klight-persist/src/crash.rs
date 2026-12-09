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
    /// What the engine was doing (counts and kinds only, never names or
    /// addresses); missing when it was not known yet.
    #[serde(default)]
    pub context: Option<CrashContext>,
}

/// The state of the engine that helps to read a crash (SPEC §12.2). It holds
/// no show content: only counts, the kinds of output and on/off flags.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashContext {
    pub fixtures: u32,
    pub universes: u32,
    /// One entry per universe output: `1 ArtNet ok`.
    pub outputs: Vec<String>,
    /// A sandbox was open (SPEC §8.5).
    pub sandbox: bool,
    /// Ableton Link joined; `None` when the engine is built without it.
    pub link: Option<bool>,
}

/// File in the crash directory holding the context of the running engine,
/// for the supervisor's records. Starts with a dot: never listed as a record.
const CONTEXT_FILE: &str = ".context.json";

#[derive(Serialize, Deserialize)]
struct ContextFile {
    pid: u32,
    context: CrashContext,
}

/// Writes the context of the engine `pid` (housekeeping, never the tick).
pub fn write_context(dir: &Path, pid: u32, context: &CrashContext) -> Result<(), PersistError> {
    let file = ContextFile {
        pid,
        context: context.clone(),
    };
    let bytes = serde_json::to_vec(&file).map_err(|e| PersistError::Json(e.to_string()))?;
    write_atomic(&dir.join(CONTEXT_FILE), &bytes)
}

/// The last context written by the engine `pid`, if that engine wrote one.
pub fn read_context(dir: &Path, pid: u32) -> Option<CrashContext> {
    let bytes = fs::read(dir.join(CONTEXT_FILE)).ok()?;
    let file: ContextFile = serde_json::from_slice(&bytes).ok()?;
    (file.pid == pid).then_some(file.context)
}

/// A panic within this long before the engine ended is what ended it.
const PANIC_EXIT_WINDOW_MS: u64 = 10_000;

/// The panic record of the engine `pid` written at most a few seconds before
/// `exit_ms`: an engine ended by a panic gives one report, not two.
pub fn panic_before_exit(dir: &Path, pid: u32, exit_ms: u64) -> Option<CrashRecord> {
    list_records(dir).into_iter().find(|r| {
        r.kind == CrashKind::Panic
            && r.pid == pid
            && r.exit.is_none()
            && r.at_ms <= exit_ms
            && exit_ms - r.at_ms <= PANIC_EXIT_WINDOW_MS
    })
}

/// FNV-1a, 64 bit: stable across versions and platforms, unlike `std`'s hasher.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The source place without the column and the build machine's folders.
fn place(location: &str) -> String {
    let path = location.replace('\\', "/");
    let mut parts = path.rsplitn(3, ':');
    let _col = parts.next();
    let (line, file) = match (parts.next(), parts.next()) {
        (Some(line), Some(file)) => (line, file),
        _ => return path,
    };
    let short: Vec<&str> = file.rsplit('/').take(3).collect();
    let short: Vec<&str> = short.into_iter().rev().collect();
    format!("{}:{line}", short.join("/"))
}

/// Eight hex digits that are the same for the same failure: the kind, the
/// source place and the first line of the message with numbers taken out
/// (indexes and values change, the bug does not). Lets the UI group repeats
/// and GitHub search find an issue already opened.
pub fn signature(r: &CrashRecord) -> String {
    let first = |s: &Option<String>| {
        s.as_deref()
            .and_then(|m| m.lines().next())
            .unwrap_or("")
            .chars()
            .map(|c| if c.is_ascii_digit() { '#' } else { c })
            .collect::<String>()
    };
    let key = match r.kind {
        CrashKind::Panic => format!(
            "panic|{}|{}",
            r.location.as_deref().map(place).unwrap_or_default(),
            first(&r.message)
        ),
        CrashKind::Exit => format!("exit|{}", r.exit.as_deref().unwrap_or("")),
        CrashKind::Hang => "hang".to_owned(),
    };
    format!("{:08x}", fnv1a(&key) >> 32)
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
            context: None,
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
    tally(dir).0
}

/// Number of record files and the time of the newest one, from the file
/// names alone (`<at_ms>-<pid>-<n>.json`): a directory listing, no reads.
pub fn tally(dir: &Path) -> (u32, Option<u64>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, None);
    };
    let mut n = 0u32;
    let mut latest: Option<u64> = None;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        n = n.saturating_add(1);
        let at = name.split('-').next().and_then(|t| t.parse::<u64>().ok());
        latest = latest.max(at);
    }
    (n, latest)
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
    s.push_str(&format!("Signature: {}\n", signature(r)));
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
    if let Some(c) = &r.context {
        s.push_str(&format!(
            "Show: {} fixtures in {} universes\n",
            c.fixtures, c.universes
        ));
        if !c.outputs.is_empty() {
            s.push_str(&format!("Outputs: {}\n", c.outputs.join(", ")));
        }
        s.push_str(&format!(
            "Sandbox: {}\n",
            if c.sandbox { "open" } else { "closed" }
        ));
        if let Some(on) = c.link {
            s.push_str(&format!(
                "Ableton Link: {}\n",
                if on { "on" } else { "off" }
            ));
        }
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
    let sig = signature(r);
    if detail.is_empty() {
        format!("Crash: {what} (v{}) [{sig}]", r.version)
    } else {
        format!("Crash: {what}: {detail} [{sig}]")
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
             Kind: exit\nSignature: a9b4d279\nTime: 7 (Unix ms)\nVersion: 0.1.0\nSystem: linux x86_64\n\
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

    #[test]
    fn the_signature_ignores_numbers_columns_and_build_folders() {
        let mut a = sample(1, 0);
        a.message = Some("index 5 out of range for slice of length 3".into());
        a.location = Some("/home/runner/work/KLight/crates/klight-io/src/artnet.rs:120:9".into());
        let mut b = sample(2, 1);
        b.message = Some("index 7 out of range for slice of length 4\nmore".into());
        b.location = Some("C:\\build\\crates\\klight-io\\src\\artnet.rs:120:17".into());
        assert_eq!(signature(&a), signature(&b));
        assert_eq!(signature(&a).len(), 8);
        // Another line is another bug.
        b.location = Some("/x/crates/klight-io/src/artnet.rs:121:9".into());
        assert_ne!(signature(&a), signature(&b));
        // The same text in another kind is another failure.
        let mut e = sample(3, 0);
        e.kind = CrashKind::Exit;
        e.exit = Some("signal 11 (SIGSEGV)".into());
        let mut e2 = e.clone();
        e2.at_ms = 99;
        assert_eq!(signature(&e), signature(&e2));
        assert_ne!(signature(&e), signature(&a));
        assert!(issue_title(&a).ends_with(&format!("[{}]", signature(&a))));
        assert!(render_report(&a, &[], None).contains(&format!("Signature: {}", signature(&a))));
    }

    #[test]
    fn tally_counts_and_finds_the_newest_from_names() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(tally(d.path()), (0, None));
        write_record(d.path(), &sample(300, 0)).unwrap();
        write_record(d.path(), &sample(1200, 0)).unwrap();
        fs::write(d.path().join("junk.json"), b"{").unwrap();
        fs::write(d.path().join(".context.json"), b"{}").unwrap();
        assert_eq!(tally(d.path()), (3, Some(1200)));
        assert_eq!(tally(Path::new("/nonexistent/klight-crash")), (0, None));
    }

    #[test]
    fn the_context_is_read_back_only_for_its_engine() {
        let d = tempfile::tempdir().unwrap();
        let c = CrashContext {
            fixtures: 12,
            universes: 2,
            outputs: vec!["1 ArtNet ok".into(), "2 EnttecPro degraded".into()],
            sandbox: true,
            link: Some(false),
        };
        write_context(d.path(), 7, &c).unwrap();
        assert_eq!(read_context(d.path(), 7), Some(c.clone()));
        assert_eq!(read_context(d.path(), 8), None);
        // It is not a record.
        assert_eq!(count_records(d.path()), 0);
        assert!(list_records(d.path()).is_empty());
        assert_eq!(remove_all_records(d.path()), 0);
        let mut r = sample(1, 0);
        r.context = Some(c);
        let text = render_report(&r, &[], None);
        assert!(text.contains("Show: 12 fixtures in 2 universes"), "{text}");
        assert!(text.contains("Outputs: 1 ArtNet ok, 2 EnttecPro degraded"));
        assert!(text.contains("Sandbox: open"));
        assert!(text.contains("Ableton Link: off"));
    }

    #[test]
    fn an_old_record_without_context_still_reads() {
        let d = tempfile::tempdir().unwrap();
        let r = sample(1, 0);
        let mut v = serde_json::to_value(&r).unwrap();
        v.as_object_mut().unwrap().remove("context");
        fs::write(d.path().join(format!("{}.json", r.id)), v.to_string()).unwrap();
        assert_eq!(read_record(d.path(), &r.id).unwrap(), r);
    }

    #[test]
    fn the_panic_that_ended_an_engine_is_found_by_pid_and_time() {
        let d = tempfile::tempdir().unwrap();
        let r = sample(100_000, 0); // pid 42
        write_record(d.path(), &r).unwrap();
        assert_eq!(panic_before_exit(d.path(), 42, 103_000), Some(r.clone()));
        assert_eq!(panic_before_exit(d.path(), 43, 103_000), None);
        // A panic caught long before is not what ended the engine.
        assert_eq!(panic_before_exit(d.path(), 42, 200_000), None);
        // Nor one already joined to an exit.
        let mut joined = r;
        joined.exit = Some("signal 6 (SIGABRT)".into());
        write_record(d.path(), &joined).unwrap();
        assert_eq!(panic_before_exit(d.path(), 42, 103_000), None);
    }
}
