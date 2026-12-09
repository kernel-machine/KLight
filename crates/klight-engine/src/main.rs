//! KLight headless engine.
//!
//! Runs a show without any UI attached. Prints `HEARTBEAT <ticks>` on stdout
//! every 250 ms for the supervisor; logs go to stderr and to rotating files.

mod args;
mod crash;
mod host;
mod profiles;
mod sandbox;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use klight_api::{
    ApiConfig, ApiHooks, ClientLink, InputInfo, JitterInfo, LinkInfo, OutputInfo, ServerMessage,
    SystemStatus,
};
use klight_engine_core::{Clock, Engine, EngineConfig, LoopHooks, MonotonicClock, TickLoop};
use klight_io::{DeviceManager, ManagerConfig, SystemFactory};
use klight_model::{CommandEnvelope, CommandResult, Show, Universe, UniverseId};
use klight_persist::{AutosaveConfig, Autosaver};

use crate::args::Args;
use crate::host::EngineHost;

fn main() {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("klight-engine: {e}\n\n{}", args::USAGE);
            std::process::exit(2);
        }
    };
    if let Some(path) = &args.check_profiles {
        // Only reports; never starts the engine.
        let qlcplus = args
            .qlcplus_profiles_dir
            .exists()
            .then_some(args.qlcplus_profiles_dir.as_path());
        let (report, ok) = klight_input::check::check_report(path, qlcplus);
        print!("{report}");
        std::process::exit(if ok { 0 } else { 1 });
    }
    let _log_guard = init_logging(args.log_dir.as_deref());
    if let Some(dir) = &args.crash_dir {
        crash::install(dir.clone());
    }
    if let Err(e) = run(args) {
        tracing::error!("fatal: {e}");
        std::process::exit(1);
    }
}

/// Writes one line for the supervisor (`HEARTBEAT`, `PROGRESS`) on stdout.
/// Unlike `println!` it never panics: with nobody reading stdout any more the
/// show goes on. The first failure is logged, the next ones are not (a
/// heartbeat fails four times a second).
/// What the engine is doing, for the crash records (SPEC §12.2): counts and
/// kinds only, nothing of the show's content.
fn crash_context(
    shared: &klight_engine_core::EngineShared,
    devices: &Mutex<DeviceManager>,
    inputs: &klight_input::InputManager,
    sandbox: &sandbox::SandboxHost,
) -> klight_persist::crash::CrashContext {
    use klight_api::SandboxControl;
    let show = shared.show.load();
    let ids = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut outputs: Vec<_> = devices
        .lock()
        .map(|d| d.statuses())
        .unwrap_or_default()
        .into_iter()
        .map(|o| {
            let state = format!("{:?}", o.driver.state).to_lowercase();
            (
                o.universe.0,
                format!("{} {:?} {state}", o.universe.0, o.kind),
            )
        })
        .collect();
    outputs.sort();
    klight_persist::crash::CrashContext {
        fixtures: ids(show.fixtures.len()),
        universes: ids(show.universes.len()),
        outputs: outputs.into_iter().map(|(_, o)| o).collect(),
        sandbox: sandbox.status().open,
        link: inputs.link_status().map(|l| l.enabled),
    }
}

fn tell_supervisor(line: &str) {
    static FAILED: AtomicBool = AtomicBool::new(false);
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let written = writeln!(out, "{line}").and_then(|()| out.flush());
    match written {
        Ok(()) => FAILED.store(false, Ordering::Relaxed),
        Err(e) => {
            if !FAILED.swap(true, Ordering::Relaxed) {
                tracing::warn!("cannot write to stdout (is the supervisor gone?): {e}");
            }
        }
    }
}

fn init_logging(dir: Option<&Path>) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::prelude::*;
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let stderr = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    match dir {
        Some(d) => {
            let appender = tracing_appender::rolling::daily(d, "klight-engine.log");
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let file = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer);
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(stderr)
                .with(file)
                .try_init();
            Some(guard)
        }
        None => {
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(stderr)
                .try_init();
            None
        }
    }
}

fn initial_show(path: &Path) -> (Show, Option<klight_api::ShowRecovery>) {
    if path.exists() {
        match klight_persist::load_show(path) {
            Ok(loaded) => {
                let recovery = loaded.from_backup.as_ref().map(|backup| {
                    tracing::warn!("show file damaged; loaded backup {}", backup.display());
                    for p in &loaded.problems {
                        tracing::warn!("{p}");
                    }
                    klight_api::ShowRecovery {
                        backup_path: backup.display().to_string(),
                        modified_ms: std::fs::metadata(backup)
                            .and_then(|metadata| metadata.modified())
                            .ok()
                            .and_then(|modified| {
                                modified.duration_since(std::time::UNIX_EPOCH).ok()
                            })
                            .map(|duration| {
                                u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
                            }),
                        reason: loaded
                            .problems
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "the main show file could not be loaded".into()),
                    }
                });
                return (loaded.show, recovery);
            }
            Err(e) => {
                // Never start dark because of a broken file: start empty and say so.
                tracing::error!("cannot load show ({e}); starting with an empty show");
            }
        }
    }
    let mut show = Show::new("New show");
    show.universes.push(Universe {
        id: UniverseId(1),
        name: "Universe 1".into(),
        output: None,
    });
    (show, None)
}

fn run(args: Args) -> Result<(), String> {
    // The first line of every start: how long the steps below take shows in
    // the timestamps of the next ones.
    tracing::info!(
        "klight-engine {} starting (pid {})",
        klight_api::VERSION,
        std::process::id()
    );
    // Before any show is loaded: its backups are looked for there.
    if let Some(dir) = &args.state_dir {
        klight_persist::set_state_dir(dir.clone());
    }
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let startup_show_path = args
        .show_pointer_source
        .as_ref()
        .unwrap_or(&args.show)
        .clone();
    let (show, recovery) = initial_show(&args.show);
    let show_path = Arc::new(std::sync::RwLock::new(args.show.clone()));
    let show_recovery = Arc::new(std::sync::RwLock::new(recovery));
    // After boot the disk cache is cold and this takes many seconds: the
    // desktop app shows the progress on its loading screen (`PROGRESS`
    // lines, read through the supervisor; `src-tauri/src/progress.rs`).
    // The user's fixture folder (a setting, so global to every show) is read
    // after the shipped library, in the same progress: its definitions win
    // over the builtin ones.
    let settings = Arc::new(match &args.settings_file {
        Some(path) => klight_api::SettingsStore::load(path),
        None => klight_api::SettingsStore::in_memory(),
    });
    let folder = settings.get().fixture_folder.map(std::path::PathBuf::from);
    let mut reported = None;
    let library = Arc::new(klight_api::LiveLibrary::load_with_folder(
        &args.fixture_dirs,
        args.user_fixtures_dir.clone(),
        folder.as_deref(),
        |done, total| {
            let percent = (done * 100).checked_div(total).unwrap_or(100);
            if reported != Some(percent) {
                reported = Some(percent);
                tell_supervisor(&format!("PROGRESS fixtures {done} {total}"));
            }
        },
    ));

    let config = EngineConfig {
        link_available: klight_input::LINK_AVAILABLE,
        ..EngineConfig::default()
    };
    let mut engine = Engine::new(show, config);
    if args.restore {
        let rp = klight_persist::runtime_path(&args.show);
        match klight_persist::load_runtime(&rp) {
            Ok(mut state) => {
                // Opening the software starts on Tap (SPEC §8.4).
                if !args.keep_tempo_source {
                    state.tempo.reset_sync();
                }
                for w in engine.restore(clock.now_us(), &state) {
                    tracing::warn!("restore: {w}");
                }
                tracing::info!("runtime state restored from {}", rp.display());
            }
            Err(e) => tracing::warn!("no runtime state restored: {e}"),
        }
    }
    let shared = engine.shared();

    let (cmd_tx, cmd_rx) = crossbeam_channel::bounded::<CommandEnvelope>(4096);
    let (res_tx, res_rx) = crossbeam_channel::bounded::<CommandResult>(4096);
    // A sandbox follows the live through this (SPEC §8.5); idle without one.
    let (tap_tx, tap_rx) = crossbeam_channel::bounded(4);
    let hooks = LoopHooks {
        on_start: Some(Box::new(|| raise_priority("tick"))),
        on_tick: None,
        on_timing: None,
        probe: None,
        tap: Some(tap_rx),
    };
    let sandbox_results = res_tx.clone();
    let tick =
        TickLoop::spawn(engine, clock.clone(), cmd_rx, res_tx, hooks).map_err(|e| e.to_string())?;

    // Outputs.
    // Open DMX makes its timing on the computer: its thread gets a high
    // priority, like the tick (SPEC §9.2).
    let devices = Arc::new(Mutex::new(
        DeviceManager::new(
            Arc::new(SystemFactory::default()),
            shared.clone(),
            ManagerConfig::default(),
        )
        .with_realtime_hook(Arc::new(|u| {
            raise_priority(&format!("Open DMX output (universe {})", u.0));
        })),
    ));
    if let Ok(mut d) = devices.lock() {
        d.sync(&shared.show.load());
    }

    // Art-Net nodes on the network, for the Devices screen: scanned only
    // while the screen asks for them, so port 6454 is free otherwise.
    let artnet_discovery = Arc::new(klight_io::NodeDiscovery::default());

    // Persistence.
    let autosave_config = AutosaveConfig::new(args.show.clone());
    let keep_backups = autosave_config.keep_backups;
    let transaction_lock = Arc::new(Mutex::new(()));
    let autosave = Arc::new(
        Autosaver::spawn_with_path_and_lock(
            shared.clone(),
            autosave_config,
            show_path.clone(),
            transaction_lock.clone(),
        )
        .map_err(|e| e.to_string())?,
    );

    // Inputs.
    let link: Arc<OnceLock<ClientLink>> = Arc::new(OnceLock::new());
    let host = Arc::new(EngineHost {
        shared: shared.clone(),
        commands: cmd_tx.clone(),
        clock: clock.clone(),
        link: link.clone(),
    });
    // QLC+ profiles, then shipped ones, then the user's: the last one wins.
    if let Some(dir) = &args.user_profiles_dir {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let profile_set = klight_input::ProfileSet::load(
        &args.qlcplus_profiles_dir,
        &args.profiles_dir,
        args.user_profiles_dir.as_deref(),
    );
    let inputs = Arc::new(
        klight_input::InputManager::start(host.clone(), profile_set.profiles.clone())
            .map_err(|e| e.to_string())?,
    );
    inputs.set_profile_set(profile_set);

    // The sandbox (SPEC §8.5): a second engine whose output reaches only the
    // visualizers. Learn in it holds the control back from the live.
    let sandbox = sandbox::SandboxHost::new(
        shared.clone(),
        cmd_tx.clone(),
        tap_tx,
        sandbox_results,
        clock.clone(),
        klight_persist::sandbox_path(&args.show),
        sandbox::LearnPort {
            begin: {
                let (inputs, link) = (inputs.clone(), link.clone());
                Box::new(move |client| {
                    let link = link.clone();
                    inputs.learn_held(Box::new(move |learned| {
                        if let Some(l) = link.get() {
                            l.send(
                                client,
                                ServerMessage::Learned {
                                    seq: 0,
                                    device: learned.device,
                                    message: learned.message,
                                },
                            );
                        }
                    }));
                })
            },
            end: {
                let inputs = inputs.clone();
                Box::new(move || inputs.end_learn_hold())
            },
        },
    );

    // Housekeeping: resync outputs when the show changes; heartbeat.
    let stop = Arc::new(AtomicBool::new(false));
    let crash_count = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let housekeeping = {
        let (stop, shared, devices) = (stop.clone(), shared.clone(), devices.clone());
        let (crash_dir, crash_count) = (args.crash_dir.clone(), crash_count.clone());
        let (inputs, sandbox) = (inputs.clone(), sandbox.clone());
        std::thread::Builder::new()
            .name("klight-housekeeping".into())
            .spawn(move || {
                let mut seen = shared.show_seq.load(Ordering::Relaxed);
                let mut last_ticks = 0u64;
                let mut round = 0u32;
                while !stop.load(Ordering::Relaxed) {
                    // Every ~2 s: how many crash records wait (a directory
                    // listing, never on the tick thread).
                    if round.is_multiple_of(8) {
                        if let Some(dir) = &crash_dir {
                            crash_count.store(
                                klight_persist::crash::count_records(dir),
                                Ordering::Relaxed,
                            );
                            crash::set_context(crash_context(&shared, &devices, &inputs, &sandbox));
                        }
                    }
                    round = round.wrapping_add(1);
                    let seq = shared.show_seq.load(Ordering::Relaxed);
                    if seq != seen {
                        seen = seq;
                        if let Ok(mut d) = devices.lock() {
                            d.sync(&shared.show.load());
                        }
                    }
                    // Heartbeat only while the tick loop makes progress:
                    // a hung engine stops beating and gets restarted.
                    let ticks = shared.stats.ticks.load(Ordering::Relaxed);
                    if ticks != last_ticks {
                        last_ticks = ticks;
                        tell_supervisor(&format!("HEARTBEAT {ticks}"));
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            })
            .map_err(|e| e.to_string())?
    };

    // API server (Tokio lives only here, never in the tick loop).
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("klight-api")
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    let status_fn = {
        let (shared, devices, inputs, autosave, show_path, show_recovery) = (
            shared.clone(),
            devices.clone(),
            inputs.clone(),
            autosave.clone(),
            show_path.clone(),
            show_recovery.clone(),
        );
        Arc::new(move || {
            let s = shared.stats.snapshot();
            let outputs = devices
                .lock()
                .map(|d| d.statuses())
                .unwrap_or_default()
                .into_iter()
                .map(|o| OutputInfo {
                    universe: o.universe,
                    kind: format!("{:?}", o.kind),
                    state: format!("{:?}", o.driver.state).to_lowercase(),
                    port: o.driver.port,
                    serial_number: o.driver.serial_number,
                    hardware_buffer: o.driver.hardware_buffer,
                    frames_sent: o.frames_sent,
                    errors: o.errors,
                    last_error: o.last_error,
                })
                .collect();
            let a = autosave.status();
            SystemStatus {
                jitter: JitterInfo {
                    min_us: s.jitter_min_us,
                    avg_us: s.jitter_avg_us,
                    max_us: s.jitter_max_us,
                    p99_us: s.jitter_p99_us,
                    work_us: s.work_us,
                    ticks: s.ticks,
                    overruns: s.overruns,
                },
                outputs,
                inputs: inputs
                    .statuses()
                    .into_iter()
                    .map(|i| InputInfo {
                        name: i.name,
                        kind: i.kind,
                        connected: i.connected,
                        events: i.events,
                        last_message: i.last_message,
                    })
                    .collect(),
                takeovers: Vec::new(),
                last_autosave_ms: a.last_show_save_ms,
                autosave_error: a.last_error,
                clients: 0,
                beat: shared.beat.load(Ordering::Relaxed) as f64
                    / klight_engine_core::music::BEAT as f64,
                show_path: Some(
                    show_path
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .display()
                        .to_string(),
                ),
                show_recovery: show_recovery
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
                link: inputs.link_status().map(|l| LinkInfo {
                    enabled: l.enabled,
                    peers: l.peers,
                }),
                sandbox: Default::default(),
                crash_reports: 0,
            }
        })
    };
    let api_hooks = ApiHooks {
        status: status_fn,
        midi_in: Some({
            let inputs = inputs.clone();
            Arc::new(move |client, device: &str, bytes: &[u8]| {
                inputs.bridge_input(client, device, bytes)
            })
        }),
        key_in: Some({
            let inputs = inputs.clone();
            Arc::new(move |client, code: &str, mods, down| {
                inputs.key_input(client, code, mods, down)
            })
        }),
        learn: Some({
            let (inputs, link) = (inputs.clone(), link.clone());
            Arc::new(move |client| {
                let link = link.clone();
                inputs.learn(Box::new(move |learned| {
                    if let Some(l) = link.get() {
                        l.send(
                            client,
                            ServerMessage::Learned {
                                seq: 0,
                                device: learned.device,
                                message: learned.message,
                            },
                        );
                    }
                }));
            })
        }),
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        sandbox: Some(sandbox.clone()),
        takeovers: Some({
            let inputs = inputs.clone();
            Arc::new(move || {
                inputs
                    .waiting()
                    .into_iter()
                    .map(|w| klight_api::TakeoverInfo {
                        widget: w.widget,
                        physical: w.physical,
                    })
                    .collect()
            })
        }),
    };
    let api_hooks = ApiHooks {
        probe: Some({
            let inputs = inputs.clone();
            Arc::new(move |device: &str, probe| inputs.probe(device, profiles::probe_bytes(probe)?))
        }),
        probe_end: Some({
            let inputs = inputs.clone();
            Arc::new(move |device: &str| inputs.probe_end(device))
        }),
        user_profiles: args.user_profiles_dir.clone().map(|user| {
            profiles::user_profile_hooks(
                profiles::ProfileDirs {
                    qlcplus: args.qlcplus_profiles_dir.clone(),
                    builtin: args.profiles_dir.clone(),
                    user,
                },
                inputs.clone(),
            )
        }),
        input_profiles: Some({
            let inputs = inputs.clone();
            Arc::new(move || {
                inputs
                    .profiles()
                    .into_iter()
                    .map(|(id, p)| {
                        let origin = inputs.profile_origin(&id);
                        profiles::profile_info(id, p, origin)
                    })
                    .collect()
            })
        }),
        ports: Some(Arc::new(|| {
            klight_io::discovery::list_ports()
                .into_iter()
                .map(|p| klight_api::SerialPortInfo {
                    is_ftdi: p.is_ftdi(),
                    port: p.port,
                    serial_number: p.serial_number,
                    product: p.product,
                })
                .collect()
        })),
        artnet_nodes: Some(Arc::new(move || {
            artnet_discovery
                .nodes()
                .into_iter()
                .map(|n| klight_api::ArtNetNodeInfo {
                    ip: n.ip.to_string(),
                    short_name: n.short_name,
                    long_name: n.long_name,
                    output_universes: n.output_universes,
                    input_universes: n.input_universes,
                })
                .collect()
        })),
        ..api_hooks
    };
    match &args.ui_dir {
        None => tracing::warn!(
            "no --ui directory given: the web UI will not be served (HTTP 404 on /). \
             Build it with `cd ui && npm run build` and pass `--ui ui/dist`"
        ),
        Some(dir) if !dir.join("index.html").is_file() => tracing::warn!(
            "--ui {} has no index.html: the web UI will not be served. \
             Build it with `cd ui && npm run build`",
            dir.display()
        ),
        Some(_) => {}
    }
    let api_config = ApiConfig {
        bind: args.bind,
        static_dir: args.ui_dir.clone(),
        tokens: args.tokens.clone(),
        local_permission: klight_api::Permission::Full,
        keep_backups,
        transaction_lock,
        library,
        settings,
        show_path,
        startup_show_path,
        show_recovery,
        crash_dir: args.crash_dir.clone(),
        log_dir: args.log_dir.clone(),
        crash_count: crash_count.clone(),
    };
    let server = runtime
        .block_on(klight_api::serve(
            api_config,
            shared.clone(),
            cmd_tx.clone(),
            res_rx,
            api_hooks,
        ))
        .map_err(|e| format!("cannot start API on {}: {e}", args.bind))?;
    let _ = link.set(server.link());
    tracing::info!("KLight engine running; show {}", args.show.display());
    crash::test_trigger();

    // Supervisor gone (stdin closed) => clean shutdown with final save.
    let stdin_closed = Arc::new(tokio::sync::Notify::new());
    if args.exit_on_stdin_close {
        let n = stdin_closed.clone();
        let _ = std::thread::Builder::new()
            .name("klight-stdin".into())
            .spawn(move || {
                let mut sink = Vec::new();
                let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut sink);
                n.notify_one();
            });
    }

    // Wait for Ctrl-C / SIGTERM / stdin close.
    runtime.block_on(async {
        let closed = stdin_closed.notified();
        tokio::pin!(closed);
        #[cfg(unix)]
        {
            use tokio::signal::unix::{signal, SignalKind};
            match signal(SignalKind::terminate()) {
                Ok(mut term) => {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {},
                        _ = term.recv() => {},
                        _ = &mut closed => {},
                    }
                }
                Err(_) => {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {},
                        _ = &mut closed => {},
                    }
                }
            }
        }
        #[cfg(not(unix))]
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = &mut closed => {},
            }
        }
    });
    tracing::info!("shutting down");
    crash::log_suppressed();

    runtime.block_on(server.shutdown());
    // The sandbox thread stops; its log stays to be offered at the next start.
    drop(sandbox);
    stop.store(true, Ordering::SeqCst);
    let _ = housekeeping.join();
    drop(host);
    if let Ok(inputs) = Arc::try_unwrap(inputs) {
        inputs.stop();
    }
    // Final flush of show and runtime state.
    if let Ok(a) = Arc::try_unwrap(autosave) {
        a.stop();
    }
    if let Ok(mut d) = devices.lock() {
        d.shutdown();
    }
    tick.stop();
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

pub fn raise_priority(what: &str) {
    match thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max) {
        Ok(()) => tracing::info!("{what} thread priority raised"),
        Err(e) => tracing::warn!(
            "cannot raise {what} thread priority ({e:?}); running at normal priority"
        ),
    }
}
