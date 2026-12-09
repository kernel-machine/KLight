//! KLight supervisor: starts the engine, watches its heartbeat and restarts
//! it (with `--restore`, so cues and faders come back) if it dies or hangs.
//!
//! Deliberately tiny and dependency-free: it must be the most reliable
//! process of the system.
//!
//! Usage: `klight-supervisor [--engine <path>] [--timeout-ms <n>]
//! [--startup-grace-ms <n>] [--crash-dir <dir>] -- <engine args>`

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Config {
    engine: PathBuf,
    heartbeat_timeout: Duration,
    startup_grace: Duration,
    engine_args: Vec<String>,
    /// Where crash records go (SPEC §12.2); also handed to the engine.
    crash_dir: Option<PathBuf>,
}

fn default_engine() -> PathBuf {
    let name = if cfg!(windows) {
        "klight-engine.exe"
    } else {
        "klight-engine"
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

fn parse_args() -> Result<Config, String> {
    let mut c = Config {
        engine: default_engine(),
        heartbeat_timeout: Duration::from_secs(3),
        // A first start after boot reads the fixture library from a cold
        // disk (with the antivirus looking at each file): be patient.
        startup_grace: Duration::from_secs(60),
        engine_args: Vec::new(),
        crash_dir: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--engine" => c.engine = PathBuf::from(it.next().ok_or("--engine needs a value")?),
            "--timeout-ms" => {
                let v: u64 = it
                    .next()
                    .ok_or("--timeout-ms needs a value")?
                    .parse()
                    .map_err(|e| format!("{e}"))?;
                c.heartbeat_timeout = Duration::from_millis(v.max(500));
            }
            "--startup-grace-ms" => {
                let v: u64 = it
                    .next()
                    .ok_or("--startup-grace-ms needs a value")?
                    .parse()
                    .map_err(|e| format!("{e}"))?;
                c.startup_grace = Duration::from_millis(v.max(500));
            }
            "--crash-dir" => {
                c.crash_dir = Some(PathBuf::from(it.next().ok_or("--crash-dir needs a value")?))
            }
            "--" => {
                c.engine_args = it.collect();
                break;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    // Only given to the engine, after `--`: the same folder serves both.
    if c.crash_dir.is_none() {
        c.crash_dir = c
            .engine_args
            .iter()
            .position(|a| a == "--crash-dir")
            .and_then(|i| c.engine_args.get(i + 1))
            .map(PathBuf::from);
    }
    Ok(c)
}

/// Writes a message on stderr. Unlike `eprintln!` it never panics: with
/// nobody reading stderr any more (the desktop app gone, an SSH session
/// closed) the supervisor must go on watching the engine. The error is not
/// reported: stderr is where it would go.
fn log(msg: &str) {
    let _ = writeln!(std::io::stderr(), "[klight-supervisor] {msg}");
}

/// Reads the engine's stdout: heartbeats are counted, the other lines passed
/// on to our stdout. Reads to the end whatever happens to our stdout (closed,
/// not UTF-8), so that the heartbeats keep being counted and the engine never
/// blocks on a full pipe.
///
/// A panic while reading is caught, logged and the reading goes on from where
/// it was (last line of defence): ended, it would stop the heartbeats from
/// being counted, and a healthy engine would be restarted over and over.
fn read_engine_output(out: impl std::io::Read, beats: &Beats) {
    let mut reader = BufReader::new(out);
    let mut passing_on = true;
    loop {
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pass_engine_output(&mut reader, beats, &mut passing_on);
        }));
        match read {
            Ok(()) => return,
            Err(_) => {
                log("panic while reading the engine output caught; reading on");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// [`read_engine_output`] up to the end of the output.
fn pass_engine_output(reader: &mut impl BufRead, beats: &Beats, passing_on: &mut bool) {
    let mut stdout = std::io::stdout();
    for line in reader.split(b'\n') {
        let Ok(line) = line else { break };
        if line.starts_with(b"HEARTBEAT") {
            beats.beat();
        } else if *passing_on {
            let written = stdout
                .write_all(&line)
                .and_then(|()| stdout.write_all(b"\n"))
                .and_then(|()| stdout.flush());
            if let Err(e) = written {
                *passing_on = false;
                log(&format!("cannot pass the engine output on any more: {e}"));
            }
        }
    }
}

/// The heartbeats of one engine process: each process gets its own, so a
/// late line from the one before never counts for the next.
#[derive(Clone)]
struct Beats {
    origin: Instant,
    /// Milliseconds after `origin` of the last beat, plus one; 0: none yet.
    last: Arc<AtomicU64>,
}

impl Beats {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
            last: Arc::new(AtomicU64::new(0)),
        }
    }

    fn beat(&self) {
        let ms = u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last.store(ms.saturating_add(1), Ordering::SeqCst);
    }

    /// How long ago the last beat was; `None` before the first one.
    fn since_last(&self) -> Option<Duration> {
        match self.last.load(Ordering::SeqCst) {
            0 => None,
            at => Some(
                self.origin
                    .elapsed()
                    .saturating_sub(Duration::from_millis(at - 1)),
            ),
        }
    }
}

/// How long the engine has been silent, if that is too long: before its
/// first heartbeat it has the startup grace (loading the show and the
/// fixture library from a cold disk after boot takes a while), after it only
/// the heartbeat timeout.
///
/// Only the silence since the supervisor last woke up counts (`awake_for`):
/// a system sleep stops the engine and the supervisor together, and on
/// Windows the monotonic clock goes on counting while asleep, so without
/// this a healthy engine would look hung on every wake-up.
fn overdue(
    cfg: &Config,
    running_for: Duration,
    since_beat: Option<Duration>,
    awake_for: Duration,
) -> Option<Duration> {
    let (silent, limit) = match since_beat {
        None => (running_for, cfg.startup_grace),
        Some(since) => (since, cfg.heartbeat_timeout),
    };
    (silent.min(awake_for) > limit).then_some(silent)
}

/// Whether the supervisor itself was stopped (a system sleep, the computer
/// frozen under load) between two checks: a pause longer than the heartbeat
/// timeout is not the engine's fault.
fn was_stopped(cfg: &Config, between_checks: Duration) -> bool {
    between_checks > cfg.heartbeat_timeout
}

fn restart_args(args: &[String]) -> (Vec<String>, Option<PathBuf>) {
    restart_args_with_default(args, &PathBuf::from("show.klight.json"))
}

fn restart_args_with_default(
    args: &[String],
    default_show: &std::path::Path,
) -> (Vec<String>, Option<PathBuf>) {
    let mut args = args.to_vec();
    let show_arg = args.iter().position(|arg| arg == "--show");
    let original = match show_arg {
        Some(index) => match args.get(index + 1).map(PathBuf::from) {
            Some(path) => path,
            None => return (args, None),
        },
        None => default_show.to_owned(),
    };
    match klight_persist::load_active_show_path(&original) {
        Ok(Some(active)) => {
            if let Some(index) = show_arg {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = active.to_string_lossy().into_owned();
                }
            } else {
                args.extend(["--show".into(), active.to_string_lossy().into_owned()]);
            }
        }
        Ok(None) => {}
        Err(error) => log(&format!("cannot read active show pointer: {error}")),
    }
    (args, Some(original))
}

fn spawn(cfg: &Config, restore: bool, after_crash: bool, beats: &Beats) -> std::io::Result<Child> {
    let mut cmd = Command::new(&cfg.engine);
    let (engine_args, pointer_source) = restart_args(&cfg.engine_args);
    cmd.args(&engine_args);
    cmd.arg("--exit-on-stdin-close");
    if let Some(path) = pointer_source {
        cmd.arg("--show-pointer-source")
            .arg(path.to_string_lossy().as_ref());
    }
    if let Some(dir) = &cfg.crash_dir {
        if !cfg.engine_args.iter().any(|a| a == "--crash-dir") {
            cmd.arg("--crash-dir").arg(dir);
        }
    }
    if restore && !cfg.engine_args.iter().any(|a| a == "--restore") {
        cmd.arg("--restore");
    }
    if after_crash {
        // Back to the show as it was, the chosen tempo source included.
        cmd.arg("--keep-tempo-source");
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let mut child = cmd.spawn()?;
    if let Some(out) = child.stdout.take() {
        let beats = beats.clone();
        std::thread::spawn(move || read_engine_output(out, &beats));
    }
    log(&format!("engine started, ENGINE_PID={}", child.id()));
    Ok(child)
}

/// Why an engine process ended without being asked to.
enum Reason {
    Exited(ExitStatus),
    QueryFailed(String),
    Hung(Duration),
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reason::Exited(status) => write!(f, "engine exited with {status}"),
            Reason::QueryFailed(e) => write!(f, "cannot query engine: {e}"),
            Reason::Hung(silent) => {
                write!(
                    f,
                    "no heartbeat for {} ms: engine killed",
                    silent.as_millis()
                )
            }
        }
    }
}

/// `signal 9 (SIGKILL)` for a process ended by a signal (Unix), otherwise the
/// status as the system words it.
fn exit_text(status: &ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return match signal_name(sig) {
                Some(name) => format!("signal {sig} ({name})"),
                None => format!("signal {sig}"),
            };
        }
    }
    status.to_string()
}

#[cfg(unix)]
fn signal_name(sig: i32) -> Option<&'static str> {
    // The numbers common to Linux and macOS, plus the ones that differ.
    match sig {
        4 => Some("SIGILL"),
        6 => Some("SIGABRT"),
        9 => Some("SIGKILL"),
        11 => Some("SIGSEGV"),
        7 if cfg!(target_os = "linux") => Some("SIGBUS"),
        10 if cfg!(target_os = "macos") => Some("SIGBUS"),
        _ => None,
    }
}

/// Leaves a crash record for an engine that died or was killed (SPEC §12.2).
/// A failure is logged; the restart goes on anyway.
fn record_crash(dir: &Path, reason: &Reason, pid: u32, run: Duration, n: u32) {
    use klight_persist::crash::{
        now_ms, panic_before_exit, read_context, write_record, CrashKind, CrashRecord,
    };
    let at = now_ms();
    // An engine ended by a panic already left its record: the exit is added
    // to it, so one failure is one report.
    let joined = match reason {
        Reason::Hung(_) => None,
        _ => panic_before_exit(dir, pid, at),
    };
    let mut r = joined.unwrap_or_else(|| {
        let kind = match reason {
            Reason::Hung(_) => CrashKind::Hang,
            _ => CrashKind::Exit,
        };
        CrashRecord::new(kind, at, pid, n, env!("CARGO_PKG_VERSION"))
    });
    if r.context.is_none() {
        r.context = read_context(dir, pid);
    }
    let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
    r.run_ms = Some(ms(run));
    match reason {
        Reason::Exited(status) => r.exit = Some(exit_text(status)),
        Reason::QueryFailed(e) => r.exit = Some(format!("cannot query engine: {e}")),
        Reason::Hung(silent) => r.silent_ms = Some(ms(*silent)),
    }
    if let Err(e) = write_record(dir, &r) {
        log(&format!("cannot write the crash record: {e}"));
    }
}

fn main() {
    let cfg = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            log(&e);
            std::process::exit(2);
        }
    };
    let mut restore = cfg.engine_args.iter().any(|a| a == "--restore");
    let mut backoff = Duration::from_millis(200);
    // An engine has run and died: the next one continues where it was.
    let mut after_crash = false;
    // Supervisor records use ids from 100 up; the engine's panic records use
    // 0 to 4 with the same pid, so the two never collide.
    let mut crashes = 100u32;

    loop {
        let started = Instant::now();
        let beats = Beats::new();
        let mut child = match spawn(&cfg, restore, after_crash, &beats) {
            Ok(c) => c,
            Err(e) => {
                log(&format!(
                    "cannot start engine {}: {e}",
                    cfg.engine.display()
                ));
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(5));
                continue;
            }
        };
        let mut awake_since = started;
        let mut last_check = Instant::now();
        let reason = loop {
            std::thread::sleep(Duration::from_millis(100));
            let now = Instant::now();
            let between_checks = now.saturating_duration_since(last_check);
            last_check = now;
            if was_stopped(&cfg, between_checks) {
                awake_since = now;
                log(&format!(
                    "supervisor stopped for {} ms (system sleep?): heartbeat wait restarted",
                    between_checks.as_millis()
                ));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        log("engine exited normally");
                        return;
                    }
                    break Reason::Exited(status);
                }
                Ok(None) => {}
                Err(e) => break Reason::QueryFailed(e.to_string()),
            }
            if let Some(silent) = overdue(
                &cfg,
                started.elapsed(),
                beats.since_last(),
                awake_since.elapsed(),
            ) {
                let _ = child.kill();
                let _ = child.wait();
                break Reason::Hung(silent);
            }
        };
        log(&format!("{reason}; restarting with state restore"));
        if let Some(dir) = &cfg.crash_dir {
            record_crash(dir, &reason, child.id(), started.elapsed(), crashes);
            crashes = crashes.wrapping_add(1);
        }
        // Quick crash loops back off; a long healthy run resets the backoff.
        if started.elapsed() > Duration::from_secs(30) {
            backoff = Duration::from_millis(200);
        } else {
            std::thread::sleep(backoff);
            backoff = (backoff * 2).min(Duration::from_secs(5));
        }
        restore = true;
        after_crash = true;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn config() -> Config {
        Config {
            engine: PathBuf::from("engine"),
            heartbeat_timeout: Duration::from_secs(3),
            startup_grace: Duration::from_secs(60),
            engine_args: Vec::new(),
            crash_dir: None,
        }
    }

    /// The output of an engine that makes the reader panic once, then beats.
    struct PanicsOnce {
        panicked: bool,
        rest: std::io::Cursor<&'static [u8]>,
    }

    impl std::io::Read for PanicsOnce {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if !self.panicked {
                self.panicked = true;
                panic!("a fault in the reader");
            }
            self.rest.read(buf)
        }
    }

    /// A panic in the reader of the engine output must not end it: the
    /// heartbeats would stop being counted and a healthy engine be restarted
    /// over and over.
    #[test]
    fn the_engine_output_is_still_read_after_a_panic() {
        let beats = Beats::new();
        let out = PanicsOnce {
            panicked: false,
            rest: std::io::Cursor::new(b"HEARTBEAT\n"),
        };
        read_engine_output(out, &beats);
        assert!(
            beats.since_last().is_some(),
            "the beat after the panic was lost"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_is_named() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(exit_text(&ExitStatus::from_raw(9)), "signal 9 (SIGKILL)");
        assert_eq!(exit_text(&ExitStatus::from_raw(11)), "signal 11 (SIGSEGV)");
        assert_eq!(exit_text(&ExitStatus::from_raw(6)), "signal 6 (SIGABRT)");
        assert_eq!(exit_text(&ExitStatus::from_raw(15)), "signal 15");
        // Exit code 101 is the raw status 101 << 8.
        assert_eq!(
            exit_text(&ExitStatus::from_raw(101 << 8)),
            "exit status: 101"
        );
    }

    #[test]
    fn the_restart_message_for_a_hang_is_unchanged() {
        let r = Reason::Hung(Duration::from_millis(3500));
        assert_eq!(r.to_string(), "no heartbeat for 3500 ms: engine killed");
    }

    #[test]
    fn a_start_without_beats_has_the_grace_not_the_timeout() {
        let cfg = config();
        let awake = Duration::from_secs(100);
        assert_eq!(overdue(&cfg, Duration::from_secs(20), None, awake), None);
        assert_eq!(
            overdue(&cfg, Duration::from_secs(61), None, awake),
            Some(Duration::from_secs(61))
        );
    }

    #[test]
    fn after_the_first_beat_the_heartbeat_timeout_applies() {
        let cfg = config();
        let awake = Duration::from_secs(100);
        let beat = Some(Duration::from_secs(4));
        assert_eq!(overdue(&cfg, Duration::from_secs(5), beat, awake), beat);
        assert_eq!(
            overdue(
                &cfg,
                Duration::from_secs(5),
                Some(Duration::from_secs(1)),
                awake
            ),
            None
        );
    }

    /// The log of the field report: 169 s without a beat, all of it asleep.
    #[test]
    fn the_silence_before_a_wake_up_is_not_counted() {
        let cfg = config();
        let beat = Some(Duration::from_millis(169_271));
        let run = Duration::from_secs(335);
        assert_eq!(overdue(&cfg, run, beat, Duration::from_millis(100)), None);
        // An engine that stays silent once awake is still caught.
        assert_eq!(overdue(&cfg, run, beat, Duration::from_millis(3100)), beat);
        // The same while starting: the grace counts from the wake-up.
        assert_eq!(overdue(&cfg, run, None, Duration::from_secs(10)), None);
    }

    #[test]
    fn only_a_pause_longer_than_the_timeout_is_a_stop() {
        let cfg = config();
        assert!(!was_stopped(&cfg, Duration::from_millis(150)));
        assert!(!was_stopped(&cfg, Duration::from_secs(3)));
        assert!(was_stopped(&cfg, Duration::from_millis(3001)));
    }

    #[test]
    fn no_beat_is_counted_until_the_engine_sends_one() {
        let beats = Beats::new();
        assert_eq!(beats.since_last(), None);
        beats.beat();
        assert!(beats
            .since_last()
            .is_some_and(|d| d < Duration::from_secs(1)));
    }

    #[test]
    fn restart_uses_the_most_recently_activated_show() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("default.json");
        let active = dir.path().join("other-event.json");
        klight_persist::save_active_show_path(&base, &active).unwrap();

        let (args, pointer_source) = restart_args(&[
            "--show".into(),
            base.display().to_string(),
            "--restore".into(),
        ]);
        assert_eq!(args[1], active.display().to_string());
        assert_eq!(pointer_source, Some(base));
    }

    #[test]
    fn restart_uses_the_active_show_when_default_path_is_implicit() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("show.klight.json");
        let active = dir.path().join("other-event.klight.json");
        klight_persist::save_active_show_path(&base, &active).unwrap();

        let (args, pointer_source) = restart_args_with_default(&[], &base);
        let expected = active.to_string_lossy();
        assert_eq!(args.first().map(String::as_str), Some("--show"));
        assert_eq!(args.get(1).map(String::as_str), Some(expected.as_ref()));
        assert_eq!(pointer_source, Some(base));
    }
}
