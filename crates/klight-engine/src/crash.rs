//! Panic hook that leaves a crash record (SPEC §12.2).
//!
//! The hook runs on the panicking thread. On the tick thread it does no I/O: it
//! builds the record and hands it to the `klight-crash-writer` thread. On any
//! other thread it writes at once, because the process may be about to end.

use std::panic::{self, PanicHookInfo};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use crossbeam_channel::{bounded, Sender};
use klight_persist::crash::{self, CrashKind, CrashRecord};

/// Panic records written per engine process; later panics are only counted.
const MAX_RECORDS_PER_RUN: u32 = 5;
/// Name of the tick thread (`klight-engine-core/src/runner.rs`).
const TICK_THREAD: &str = "klight-tick";

static PANICS: AtomicU32 = AtomicU32::new(0);
static DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITER: OnceLock<Sender<CrashRecord>> = OnceLock::new();

/// Installs the hook, starts the writer thread and prunes old records.
pub fn install(dir: PathBuf) {
    crash::prune_records(&dir, crash::KEEP_RECORDS);
    let (tx, rx) = bounded::<CrashRecord>(8);
    let writer_dir = dir.clone();
    let spawned = std::thread::Builder::new()
        .name("klight-crash-writer".into())
        .spawn(move || {
            while let Ok(record) = rx.recv() {
                let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
                    crash::write_record(&writer_dir, &record)
                }));
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => tracing::error!("cannot write crash record: {e}"),
                    Err(_) => tracing::error!("the crash writer panicked"),
                }
            }
        });
    if let Err(e) = spawned {
        tracing::error!("cannot start the crash writer thread: {e}");
    } else {
        let _ = WRITER.set(tx);
    }
    let _ = DIR.set(dir);
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        // The message still reaches stderr and the log.
        previous(info);
        on_panic(info);
    }));
}

/// Panics beyond the cap, for the log at shutdown.
pub fn log_suppressed() {
    let n = PANICS.load(Ordering::Relaxed);
    if n > MAX_RECORDS_PER_RUN {
        tracing::warn!(
            "{} panics beyond the {MAX_RECORDS_PER_RUN} recorded were not written",
            n - MAX_RECORDS_PER_RUN
        );
    }
}

fn message_of(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_owned()
    }
}

fn on_panic(info: &PanicHookInfo<'_>) {
    let n = PANICS.fetch_add(1, Ordering::Relaxed);
    if n >= MAX_RECORDS_PER_RUN {
        return;
    }
    let Some(dir) = DIR.get() else { return };
    let thread = std::thread::current();
    let mut r = CrashRecord::new(
        CrashKind::Panic,
        crash::now_ms(),
        std::process::id(),
        n,
        klight_api::VERSION,
    );
    r.thread = thread.name().map(str::to_owned);
    r.message = Some(message_of(info));
    r.location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
    r.backtrace = Some(std::backtrace::Backtrace::force_capture().to_string());
    if thread.name() == Some(TICK_THREAD) {
        match WRITER.get() {
            Some(tx) => {
                if tx.try_send(r).is_err() {
                    tracing::error!("crash record dropped: the writer queue is full");
                }
            }
            None => tracing::error!("crash record dropped: no writer thread"),
        }
    } else if let Err(e) = crash::write_record(dir, &r) {
        tracing::error!("cannot write crash record: {e}");
    }
}

/// Debug builds only, for the tests of the hook: `KLIGHT_TEST_PANIC=thread`
/// panics once in a spawned thread, `main` panics in the calling thread.
#[cfg(debug_assertions)]
#[allow(clippy::panic)]
pub fn test_trigger() {
    match std::env::var("KLIGHT_TEST_PANIC").as_deref() {
        Ok("thread") => {
            let _ = std::thread::Builder::new()
                .name("klight-test".into())
                .spawn(|| panic!("test panic in a thread"));
        }
        Ok("main") => panic!("test panic in the main thread"),
        _ => {}
    }
}

#[cfg(not(debug_assertions))]
pub fn test_trigger() {}
