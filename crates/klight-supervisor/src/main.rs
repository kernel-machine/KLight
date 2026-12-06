//! KLight supervisor: starts the engine, watches its heartbeat and restarts
//! it (with `--restore`, so cues and faders come back) if it dies or hangs.
//!
//! Deliberately tiny and dependency-free: it must be the most reliable
//! process of the system.
//!
//! Usage: `klight-supervisor [--engine <path>] [--timeout-ms <n>]
//! [--startup-grace-ms <n>] -- <engine args>`

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Config {
    engine: PathBuf,
    heartbeat_timeout: Duration,
    startup_grace: Duration,
    engine_args: Vec<String>,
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
            "--" => {
                c.engine_args = it.collect();
                break;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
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
fn overdue(cfg: &Config, running_for: Duration, since_beat: Option<Duration>) -> Option<Duration> {
    let (silent, limit) = match since_beat {
        None => (running_for, cfg.startup_grace),
        Some(since) => (since, cfg.heartbeat_timeout),
    };
    (silent > limit).then_some(silent)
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
        let reason = loop {
            std::thread::sleep(Duration::from_millis(100));
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        log("engine exited normally");
                        return;
                    }
                    break format!("engine exited with {status}");
                }
                Ok(None) => {}
                Err(e) => break format!("cannot query engine: {e}"),
            }
            if let Some(silent) = overdue(&cfg, started.elapsed(), beats.since_last()) {
                let _ = child.kill();
                let _ = child.wait();
                break format!("no heartbeat for {} ms: engine killed", silent.as_millis());
            }
        };
        log(&format!("{reason}; restarting with state restore"));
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

    #[test]
    fn a_start_without_beats_has_the_grace_not_the_timeout() {
        let cfg = config();
        assert_eq!(overdue(&cfg, Duration::from_secs(20), None), None);
        assert_eq!(
            overdue(&cfg, Duration::from_secs(61), None),
            Some(Duration::from_secs(61))
        );
    }

    #[test]
    fn after_the_first_beat_the_heartbeat_timeout_applies() {
        let cfg = config();
        let beat = Some(Duration::from_secs(4));
        assert_eq!(overdue(&cfg, Duration::from_secs(5), beat), beat);
        assert_eq!(
            overdue(&cfg, Duration::from_secs(5), Some(Duration::from_secs(1))),
            None
        );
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
