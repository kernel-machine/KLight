//! Golden tests: a scenario (show + timed commands + virtual clock) produces
//! DMX frames that are compared with reference files in `tests/golden/`.
//!
//! Set `KLIGHT_UPDATE_GOLDEN=1` to (re)generate the reference files.

use std::collections::BTreeMap;
use std::path::PathBuf;

use klight_engine_core::sandbox::Sandbox;
use klight_engine_core::{Engine, EngineConfig};
use klight_input::{InputEvent, LearnHold, Mapper};
use klight_model::input_map::InputMessage;
use klight_model::{Command, CommandEnvelope, CommandSource, Show, UniverseId};
use serde::{Deserialize, Serialize};

/// Non-zero channels of one universe at one instant (1-based address -> value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoldenFrame {
    pub t_us: u64,
    pub universe: u32,
    pub channels: BTreeMap<u16, u8>,
}

#[derive(Debug, Clone)]
pub struct Scenario {
    pub name: String,
    pub show: Show,
    /// Commands applied at the given times (applied before the tick at that time).
    pub commands: Vec<(u64, Command)>,
    /// Instants at which frames are sampled.
    pub samples: Vec<u64>,
    /// Tick period of the virtual clock.
    pub tick_us: u64,
}

/// Runs a scenario deterministically and returns the sampled frames.
pub fn run(s: &Scenario) -> Result<Vec<GoldenFrame>, String> {
    let mut engine = Engine::new(s.show.clone(), EngineConfig::default());
    let end = s.samples.iter().copied().max().unwrap_or(0);
    let mut commands = s.commands.clone();
    commands.sort_by_key(|(t, _)| *t);
    let mut next_cmd = 0usize;
    let mut samples: Vec<u64> = s.samples.clone();
    samples.sort_unstable();
    let mut next_sample = 0usize;
    let mut out = Vec::new();
    let mut t = 0u64;
    let universes: Vec<UniverseId> = s.show.universes.iter().map(|u| u.id).collect();
    loop {
        while let Some((at, cmd)) = commands.get(next_cmd) {
            if *at > t {
                break;
            }
            let r = engine.apply(
                t,
                CommandEnvelope {
                    id: next_cmd as u64,
                    source: CommandSource::Internal,
                    command: cmd.clone(),
                },
            );
            if let Err(e) = r.result {
                return Err(format!("command {next_cmd} at {at} failed: {e}"));
            }
            next_cmd += 1;
        }
        engine.tick(t);
        while samples.get(next_sample).is_some_and(|&st| st <= t) {
            for u in &universes {
                let frame = engine.frame(*u).ok_or("missing universe")?;
                let channels = frame
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| **v != 0)
                    .map(|(i, v)| (u16::try_from(i + 1).unwrap_or(u16::MAX), *v))
                    .collect();
                out.push(GoldenFrame {
                    t_us: t,
                    universe: u.0,
                    channels,
                });
            }
            next_sample += 1;
        }
        if t >= end {
            break;
        }
        // Land exactly on sample instants as well as on ticks.
        let next_tick = t + s.tick_us.max(1);
        t = samples
            .get(next_sample)
            .map_or(next_tick, |&st| st.min(next_tick));
    }
    Ok(out)
}

/// What happens around the live in a run with a sandbox (SPEC §8.5).
#[derive(Debug, Clone)]
pub enum SandboxStep {
    /// The sandbox opens, on a copy of the live as it is.
    Open,
    /// A command of the sandbox user.
    User(Command),
    /// A learn starts in the sandbox.
    LearnBegin,
    /// The learn catches a control.
    LearnCatch {
        device: String,
        message: InputMessage,
    },
    /// The learn is confirmed or cancelled.
    LearnEnd,
    /// A controller sends an event: it drives the live, unless held back.
    Controller { device: String, event: InputEvent },
}

/// What a run with a sandbox did, for the test to tell it was in use.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SandboxReport {
    /// Edits the sandbox accepted.
    pub logged: usize,
    /// Commands of the sandbox user that were refused.
    pub refused: usize,
    /// Controller events held back from the live by a learn.
    pub held: usize,
    /// Controller events that reached the live.
    pub delivered: usize,
    /// Samples at which the sandbox output differed from the live output.
    pub sandbox_differed: usize,
}

fn dump(engine: &Engine, universes: &[UniverseId], t_us: u64) -> Result<Vec<GoldenFrame>, String> {
    universes
        .iter()
        .map(|u| {
            let frame = engine.frame(*u).ok_or("missing universe")?;
            let channels = frame
                .iter()
                .enumerate()
                .filter(|(_, v)| **v != 0)
                .map(|(i, v)| (u16::try_from(i + 1).unwrap_or(u16::MAX), *v))
                .collect();
            Ok(GoldenFrame {
                t_us,
                universe: u.0,
                channels,
            })
        })
        .collect()
}

/// Runs a scenario like [`run`], with a sandbox that is opened and used on
/// the way. Returns the frames of the live (they must not depend on the
/// sandbox) and what the sandbox did.
pub fn run_with_sandbox(
    s: &Scenario,
    steps: &[(u64, SandboxStep)],
) -> Result<(Vec<GoldenFrame>, SandboxReport), String> {
    let mut engine = Engine::new(s.show.clone(), EngineConfig::default());
    let mut sandbox: Option<Sandbox> = None;
    let mut hold = LearnHold::default();
    let mut mapper = Mapper::new();
    let mut report = SandboxReport::default();
    let end = s.samples.iter().copied().max().unwrap_or(0);
    let mut commands = s.commands.clone();
    commands.sort_by_key(|(t, _)| *t);
    let mut steps = steps.to_vec();
    steps.sort_by_key(|(t, _)| *t);
    let (mut next_cmd, mut next_step) = (0usize, 0usize);
    let mut samples: Vec<u64> = s.samples.clone();
    samples.sort_unstable();
    let mut next_sample = 0usize;
    let mut out = Vec::new();
    let mut next_id = 1_000u64;
    let mut t = 0u64;
    let universes: Vec<UniverseId> = s.show.universes.iter().map(|u| u.id).collect();
    // The live applies a command, and the sandbox that follows it does too.
    let live_apply = |engine: &mut Engine,
                      sandbox: &mut Option<Sandbox>,
                      t: u64,
                      env: CommandEnvelope|
     -> Result<(), String> {
        let r = engine.apply(t, env.clone());
        r.result.map_err(|e| format!("live command failed: {e}"))?;
        if let Some(sb) = sandbox.as_mut() {
            sb.mirror(t, &env)
                .map_err(|e| format!("the sandbox refused what the live accepted: {e}"))?;
        }
        Ok(())
    };
    loop {
        while let Some((at, cmd)) = commands.get(next_cmd) {
            if *at > t {
                break;
            }
            let env = CommandEnvelope {
                id: next_cmd as u64,
                source: CommandSource::Internal,
                command: cmd.clone(),
            };
            live_apply(&mut engine, &mut sandbox, t, env)?;
            next_cmd += 1;
        }
        while let Some((at, step)) = steps.get(next_step) {
            if *at > t {
                break;
            }
            match step {
                SandboxStep::Open => {
                    sandbox = Some(Sandbox::open(&engine, t));
                    let env = CommandEnvelope {
                        id: next_id,
                        source: CommandSource::Internal,
                        command: Command::SetSandboxOpen { open: true },
                    };
                    next_id += 1;
                    engine
                        .apply(t, env)
                        .result
                        .map_err(|e| format!("cannot mark the sandbox open: {e}"))?;
                }
                SandboxStep::User(command) => {
                    let sb = sandbox.as_mut().ok_or("no sandbox is open")?;
                    let active = engine.active_functions();
                    let r = sb.apply(
                        t,
                        &active,
                        CommandEnvelope {
                            id: next_id,
                            source: CommandSource::LocalUi,
                            command: command.clone(),
                        },
                    );
                    next_id += 1;
                    match (r.result, command.is_edit()) {
                        (Ok(_), true) => report.logged += 1,
                        (Ok(_), false) => {}
                        (Err(_), _) => report.refused += 1,
                    }
                }
                SandboxStep::LearnBegin => hold.begin(),
                SandboxStep::LearnCatch { device, message } => hold.caught(device, message, t),
                SandboxStep::LearnEnd => hold.end(),
                SandboxStep::Controller { device, event } => {
                    // What the input manager does with a message (SPEC §10).
                    if let Some((d, m)) = hold.poll(t) {
                        mapper.let_go_control(&d, &m);
                    }
                    let held = event
                        .key_value()
                        .is_some_and(|(m, _)| hold.holds(device, &m, t));
                    if held {
                        report.held += 1;
                    } else {
                        report.delivered += 1;
                        let snapshot = engine.snapshot();
                        let cmds = mapper.translate(engine.show(), &snapshot, device, event);
                        for command in cmds {
                            let env = CommandEnvelope {
                                id: next_id,
                                source: CommandSource::Midi {
                                    device: device.clone(),
                                },
                                command,
                            };
                            next_id += 1;
                            live_apply(&mut engine, &mut sandbox, t, env)?;
                        }
                    }
                }
            }
            next_step += 1;
        }
        engine.tick(t);
        if let Some(sb) = sandbox.as_mut() {
            sb.tick(t);
        }
        while samples.get(next_sample).is_some_and(|&st| st <= t) {
            let live = dump(&engine, &universes, t)?;
            if let Some(sb) = &sandbox {
                if dump(sb.engine(), &universes, t)? != live {
                    report.sandbox_differed += 1;
                }
            }
            out.extend(live);
            next_sample += 1;
        }
        if t >= end {
            break;
        }
        let next_tick = t + s.tick_us.max(1);
        t = samples
            .get(next_sample)
            .map_or(next_tick, |&st| st.min(next_tick));
    }
    Ok((out, report))
}

pub fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

/// Compares the scenario output with its golden file.
pub fn check(s: &Scenario) -> Result<(), String> {
    let frames = run(s)?;
    let path = golden_dir().join(format!("{}.json", s.name));
    let update = std::env::var_os("KLIGHT_UPDATE_GOLDEN").is_some();
    if update || !path.exists() {
        let json = serde_json::to_string_pretty(&frames).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(golden_dir()).map_err(|e| e.to_string())?;
        std::fs::write(&path, json + "\n").map_err(|e| e.to_string())?;
        if !update {
            return Err(format!(
                "golden file {} was missing and has been created; review and commit it",
                path.display()
            ));
        }
        return Ok(());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let expected: Vec<GoldenFrame> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if expected != frames {
        for (e, a) in expected.iter().zip(frames.iter()) {
            if e != a {
                return Err(format!(
                    "{}: first difference at t={} us universe {}:\n expected {:?}\n actual   {:?}",
                    s.name, e.t_us, e.universe, e.channels, a.channels
                ));
            }
        }
        return Err(format!(
            "{}: frame count differs ({} vs {})",
            s.name,
            expected.len(),
            frames.len()
        ));
    }
    Ok(())
}
