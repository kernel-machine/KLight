// The desktop shell's startup log (`logs/klight-desktop.log`): one line per
// step from the launch to the first frame the UI draws with the show, so a
// slow start says where the time went. The engine has its own log; the
// timestamps use the same UTC format to line the two up.
//
// Kept free of any Tauri type so that the workspace tests
// (`crates/klight-engine/tests/desktop_startup_log.rs`) can include and check it.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Past this size the log starts over at the next launch.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// Longest step name the page may write.
pub const MAX_STAGE_CHARS: usize = 80;

/// `2026-12-06T09:37:17.674Z`, like the engine's log.
pub fn utc_timestamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
        since.subsec_millis()
    )
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian
/// (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// A step name from the page, made safe for one log line: printable
/// characters only, at most `MAX_STAGE_CHARS`.
pub fn clean_stage(stage: &str) -> String {
    stage
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_STAGE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether a line of the supervisor's stderr belongs in this log: its own
/// messages (engine started, killed, restarted) and panics. The engine's
/// stderr comes through the same pipe; its log lines are in its own file.
pub fn keep_supervisor_line(line: &str) -> bool {
    line.starts_with("[klight-supervisor]") || line.contains("panicked")
}

/// The open log, and the moment the app started (every line says how long after).
pub struct StartupLog {
    file: Mutex<Option<File>>,
    started: Instant,
}

impl StartupLog {
    /// Starts counting now; nothing is written until `open`.
    pub fn new() -> Self {
        Self {
            file: Mutex::new(None),
            started: Instant::now(),
        }
    }

    /// Opens (or starts over, past `MAX_BYTES`) the log at `path`. A log that
    /// cannot be opened is reported on stderr and the app goes on without it.
    pub fn open(&self, path: &Path) {
        let too_big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES);
        let opened = OpenOptions::new()
            .create(true)
            .append(!too_big)
            .write(true)
            .truncate(too_big)
            .open(path);
        match opened {
            Ok(file) => {
                if let Ok(mut slot) = self.file.lock() {
                    *slot = Some(file);
                }
            }
            Err(e) => eprintln!("cannot open the startup log {}: {e}", path.display()),
        }
    }

    /// Writes one line: wall time, milliseconds since the launch, the text.
    pub fn line(&self, text: &str) {
        let line = format!(
            "{} +{}ms {text}\n",
            utc_timestamp(SystemTime::now()),
            self.started.elapsed().as_millis()
        );
        if let Ok(mut slot) = self.file.lock() {
            if let Some(file) = slot.as_mut() {
                if let Err(e) = file.write_all(line.as_bytes()) {
                    eprintln!("cannot write the startup log: {e}");
                }
            }
        }
    }
}

impl Default for StartupLog {
    fn default() -> Self {
        Self::new()
    }
}
