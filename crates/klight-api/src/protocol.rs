//! Typed JSON messages between clients and the engine.
//!
//! After `welcome`, every server message carries a per-connection `seq`.
//! Messages may be dropped for slow clients; a gap in `seq` means the client
//! must send `request_snapshot`.

use serde::{Deserialize, Serialize};

use klight_model::input_map::InputMessage;
use klight_model::{
    ClientId, Command, CommandError, FixtureDefinition, RuntimeSnapshot, Show, UniverseId,
};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LibraryMode {
    pub name: String,
    pub channels: u16,
    pub heads: u16,
}

/// Lightweight library entry (`GET /api/library`); the full definition is
/// fetched with `GET /api/library/definition?key=<manufacturer/model>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LibraryEntry {
    pub key: String,
    pub manufacturer: String,
    pub model: String,
    pub kind: klight_model::FixtureKind,
    pub modes: Vec<LibraryMode>,
    /// Where the winning definition of this key comes from (SPEC §7.3).
    pub source: crate::library::LibrarySource,
}

impl LibraryEntry {
    pub fn of(d: &FixtureDefinition, source: crate::library::LibrarySource) -> Self {
        Self {
            key: d.key().0,
            manufacturer: d.manufacturer.clone(),
            model: d.model.clone(),
            kind: d.kind,
            source,
            modes: d
                .modes
                .iter()
                .map(|m| LibraryMode {
                    name: m.name.clone(),
                    channels: m.footprint(),
                    heads: u16::try_from(m.heads.len().max(1)).unwrap_or(u16::MAX),
                })
                .collect(),
        }
    }
}

/// Largest accepted client message.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Everything, including structural edits.
    Full,
    /// Playback commands only.
    PlaybackOnly,
    ReadOnly,
}

impl Permission {
    pub fn allows(self, cmd: &Command) -> bool {
        match self {
            Permission::Full => true,
            Permission::PlaybackOnly => cmd.is_playback(),
            Permission::ReadOnly => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// First message. Remote clients must present a token.
    Hello {
        name: String,
        #[serde(default)]
        token: Option<String>,
    },
    Command {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: u64,
        command: Command,
    },
    RequestSnapshot,
    /// DMX monitor: universes whose frames should be streamed.
    SubscribeDmx {
        universes: Vec<UniverseId>,
        /// At most this many frames per second for this connection (the
        /// latest frame always wins); absent, the rate of the engine. For
        /// viewers that cannot use every frame (3D view, remote monitor).
        #[serde(default)]
        max_rate_hz: Option<f32>,
        /// Show what goes on stage even while this client has a sandbox
        /// open (SPEC §8.5): by default the sandbox is what it sees.
        #[serde(default)]
        live: bool,
    },
    /// A viewer of its own (the monitor window of the desktop app) asks to
    /// see the sandbox of whoever has one open, as that client does (SPEC
    /// §8.5): its snapshots and frames are the sandbox's. It never edits it.
    FollowSandbox {
        follow: bool,
    },
    /// Remote MIDI bridge: raw bytes received by a controller on the client.
    MidiIn {
        device: String,
        bytes: Vec<u8>,
    },
    /// A key of the client's keyboard, pressed or released: the core maps it
    /// to a widget (SPEC §10.4). Key repeat is not sent.
    KeyIn {
        /// The physical key (`KeyboardEvent.code`).
        code: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        down: bool,
    },
    /// MIDI learn: the next input message received by the core is reported back.
    /// In the sandbox the control caught is held back from the live (SPEC §8.5).
    MidiLearn,
    /// Profile wizard: show something on a controller. The engine builds the
    /// bytes and answers `Ack` or `Error` with this `id`. The device's normal
    /// LED feedback pauses until `ProfileProbeEnd`, the client goes away, or a
    /// minute passes without another probe. Needs full permission.
    ProfileProbe {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: u64,
        device: String,
        probe: ProfileProbe,
    },
    /// The wizard is done with the device.
    ProfileProbeEnd {
        device: String,
    },
    /// The sandbox learn was confirmed or cancelled: the control is let go.
    MidiLearnEnd,
    /// Opens the sandbox (SPEC §8.5); the PIN is needed from remote clients
    /// when the show has one.
    SandboxEnter {
        #[serde(default)]
        pin: Option<String>,
        /// Answered with an `ack` or an `error` carrying it.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        id: Option<u64>,
    },
    /// Hands the sandbox over to the live; the answer is the `ack` or the
    /// `error` for `id`.
    SandboxCommit {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: u64,
    },
    /// Closes the sandbox leaving the live as it was.
    SandboxDiscard {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        id: Option<u64>,
    },
    /// Takes over a sandbox whose owner went away (a page that was reloaded,
    /// a tablet that lost the network): the work is not lost.
    SandboxTakeOver {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        id: Option<u64>,
    },
    /// Reopens the sandbox that was open when the engine stopped.
    SandboxRestore {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        id: Option<u64>,
    },
    /// Drops the saved sandbox that is offered for reopening.
    SandboxDismissRestore,
    Ping,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct JitterInfo {
    pub min_us: u32,
    pub avg_us: u32,
    pub max_us: u32,
    pub p99_us: u32,
    pub work_us: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ticks: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub overruns: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OutputInfo {
    pub universe: UniverseId,
    pub kind: String,
    /// "ok", "connecting", "degraded", "disconnected".
    pub state: String,
    pub port: Option<String>,
    pub serial_number: Option<String>,
    /// False for Open DMX: output stops if the engine stops.
    pub hardware_buffer: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames_sent: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub errors: u64,
    pub last_error: Option<String>,
}

/// An LED behaviour a controller profile offers (`GET /api/input-profiles`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LedBehaviorInfo {
    /// MIDI feedback channel (0-based) that selects the behaviour.
    pub channel: u8,
    pub label: String,
}

/// Where a controller profile comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum InputProfileOrigin {
    /// Converted from a QLC+ input profile.
    Qlcplus,
    /// Shipped with KLight.
    Builtin,
    /// Made by the user; the only kind that can be edited or deleted.
    User,
}

/// A controller profile devices can use for LED feedback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputProfileInfo {
    /// What `InputDeviceConfig.profile` stores.
    pub id: String,
    pub name: String,
    /// Behaviours the user can pick per widget state (empty: a single look).
    pub behaviors: Vec<LedBehaviorInfo>,
    /// Channel of the behaviour used for "on" until the user picks another.
    pub default_active: Option<u8>,
    pub origin: InputProfileOrigin,
    /// The document or tool the profile comes from.
    pub source: Option<String>,
    pub tested_on_hardware: bool,
}

/// A color of a palette profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProfileColorDraft {
    /// Value the controller takes (note velocity or controller value), 0..=127.
    pub value: u8,
    /// `#rrggbb`: what the LED shows for `value`.
    pub color: String,
}

/// How a profile sets the color of an LED.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileKindDraft {
    None,
    OnOff { on: u8, off: u8 },
    Palette { colors: Vec<ProfileColorDraft> },
    RgbSysex { template: String, max: u8 },
}

/// A control with a plain on/off LED.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SimpleLedDraft {
    /// `true` for a note, `false` for a controller number.
    pub note: bool,
    pub index: u8,
    pub on: u8,
}

/// A profile as the UI sends it (`PUT /api/input-profiles/user/{id}`). The
/// engine checks it exactly like a profile file (SPEC §10.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputProfileDraft {
    pub name: String,
    pub source: Option<String>,
    pub tested_on_hardware: bool,
    #[serde(flatten)]
    pub kind: ProfileKindDraft,
    pub simple_leds: Vec<SimpleLedDraft>,
    pub inactive_brightness: f32,
}

/// What a preview shows on the LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ProfilePreviewState {
    /// A widget that is on: the color at full brightness.
    Active,
    /// A widget that is off: the color dimmed by `inactive_brightness`.
    Inactive,
    /// Fully off.
    Dark,
}

/// What a profile under construction shows on a control, in a state and color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProfilePreviewRequest {
    pub draft: InputProfileDraft,
    /// The control to light (a note or a controller).
    pub message: klight_model::input_map::InputMessage,
    pub state: ProfilePreviewState,
    /// `#rrggbb`.
    pub color: String,
}

/// What the profile wizard shows on a controller (`profile_probe`). The client
/// never sends bytes: the engine builds them with the code that feeds the
/// controllers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProfileProbe {
    /// `value` (0–127) as the note-on or controller change of `message`: the
    /// palette scan, before there is a profile.
    Value {
        message: klight_model::input_map::InputMessage,
        value: u8,
    },
    /// What a profile under construction sends for a control.
    Preview { request: ProfilePreviewRequest },
}

/// A serial port that may be a DMX interface (`GET /api/ports`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SerialPortInfo {
    pub port: String,
    pub serial_number: Option<String>,
    pub product: Option<String>,
    pub is_ftdi: bool,
}

/// An Art-Net node found on the network (`GET /api/artnet/nodes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ArtNetNodeInfo {
    pub ip: String,
    pub short_name: String,
    pub long_name: String,
    /// Port-addresses (15 bits) the node outputs.
    pub output_universes: Vec<u16>,
    /// Port-addresses the node reads.
    pub input_universes: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputInfo {
    pub name: String,
    pub kind: String,
    pub connected: bool,
    /// Messages received since start (clock pulses excluded): the UI lights
    /// an activity lamp when this grows.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub events: u64,
    /// What the device sent last, clock excluded; with `events` the UI tells
    /// a new press of the same control from no change.
    #[serde(default)]
    pub last_message: Option<klight_model::input_map::InputMessage>,
}

/// A fader or knob widget whose physical control has not caught up with it:
/// the UI draws a ghost cursor at `physical` until it does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TakeoverInfo {
    pub widget: klight_model::WidgetId,
    /// Where the physical control is, 0..1.
    pub physical: f32,
}

/// What a channel fader that is not taken shows: the value the layers below
/// give its channel, 0..1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FaderLevel {
    pub widget: klight_model::WidgetId,
    pub level: f32,
}

/// What is read-only in the sandbox (SPEC §8.5): what plays on the live and
/// everything it uses. Worked out by the core; clients only show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SandboxReadOnly {
    pub functions: Vec<klight_model::FunctionId>,
    pub groups: Vec<klight_model::GroupId>,
    pub palettes: Vec<klight_model::PaletteId>,
    /// Console widgets bound to a function that plays: they work, but
    /// cannot be edited, moved or deleted.
    pub widgets: Vec<klight_model::WidgetId>,
}

/// The sandbox (SPEC §8.5), as the status bar and the visualizers need it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SandboxStatus {
    pub open: bool,
    /// What the live is playing and cannot be edited in the sandbox.
    #[serde(default)]
    pub read_only: SandboxReadOnly,
    /// The client working in it.
    pub owner: Option<ClientId>,
    /// Its owner went away: a client with full permission can discard it.
    pub orphaned: bool,
    /// Edits made so far.
    pub edits: u32,
    /// The commit is on its way to the live.
    pub committing: bool,
    /// Times the sandbox engine started again from a new copy of the live
    /// (it fell behind it, or stopped following it).
    #[serde(default)]
    pub restarts: u32,
    /// A sandbox left open when the engine stopped can be reopened: the
    /// number of edits saved.
    #[serde(default)]
    pub restore: Option<u32>,
    /// Why a saved sandbox was dropped (it no longer fits the live).
    #[serde(default)]
    pub notice: Option<String>,
    /// What the owner played in the sandbox, which no longer follows the
    /// live until *Follow live*.
    #[serde(default)]
    pub detached: Vec<klight_model::SandboxItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SystemStatus {
    pub jitter: JitterInfo,
    pub outputs: Vec<OutputInfo>,
    pub inputs: Vec<InputInfo>,
    /// Controls still travelling to the value of their widget (soft takeover).
    #[serde(default)]
    pub takeovers: Vec<TakeoverInfo>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub last_autosave_ms: Option<u64>,
    pub autosave_error: Option<String>,
    pub clients: u32,
    /// Current musical beat position.
    pub beat: f64,
    pub show_path: Option<String>,
    /// Set when startup recovered the active show from a backup.
    #[serde(default)]
    pub show_recovery: Option<ShowRecovery>,
    /// Ableton Link; `None` when the engine was built without it.
    #[serde(default)]
    pub link: Option<LinkInfo>,
    #[serde(default)]
    pub sandbox: SandboxStatus,
    /// Crash records waiting to be read (SPEC §12.2).
    #[serde(default)]
    pub crash_reports: u32,
    /// Time of the newest crash record (Unix ms): the UI offers a report
    /// newer than the last one the user saw (SPEC §13).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub crash_latest_ms: Option<u64>,
}

/// One crash record in the list (SPEC §12.2); the backtrace is not in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CrashReportInfo {
    pub id: String,
    #[cfg_attr(feature = "ts", ts(type = "'panic' | 'exit' | 'hang'"))]
    pub kind: klight_persist::crash::CrashKind,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub at_ms: u64,
    pub message: Option<String>,
    pub location: Option<String>,
    pub exit: Option<String>,
    /// The same for the same failure: repeats are grouped by it.
    pub signature: String,
}

/// The text of one crash report and the pre-filled GitHub issue for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CrashReportText {
    pub id: String,
    pub text: String,
    pub issue_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShowRecovery {
    pub backup_path: String,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub modified_ms: Option<u64>,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LinkInfo {
    /// Joined to the network: Link is the chosen tempo source.
    pub enabled: bool,
    /// Other participants of the session.
    pub peers: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome {
        client: ClientId,
        permission: Permission,
        protocol: u32,
        server: String,
    },
    /// Full state: sent on connection and on request.
    Snapshot {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        show_seq: u64,
        show: Box<Show>,
        runtime: Box<RuntimeSnapshot>,
        status: SystemStatus,
    },
    ShowChanged {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        show_seq: u64,
        show: Box<Show>,
    },
    Runtime {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        runtime: RuntimeSnapshot,
    },
    Status {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        status: SystemStatus,
    },
    Dmx {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        universe: UniverseId,
        data: Vec<u8>,
    },
    /// The values below the channel faders, sent as they change (at most 20
    /// times a second) and every half second.
    FaderLevels {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        levels: Vec<FaderLevel>,
    },
    Ack {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        id: u64,
        warnings: Vec<String>,
        /// Show version including the command (see `CommandOutcome::show_seq`).
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        show_seq: u64,
    },
    Error {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        id: Option<u64>,
        error: ApiError,
    },
    /// Feedback for a controller attached to this client (remote MIDI bridge).
    MidiOut {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        device: String,
        bytes: Vec<u8>,
    },
    /// Answer to `midi_learn`.
    Learned {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
        device: String,
        message: InputMessage,
    },
    Pong {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seq: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApiError {
    #[error("{error}")]
    Command { error: CommandError },
    #[error("malformed message: {reason}")]
    Malformed { reason: String },
    #[error("authentication required or invalid token")]
    Unauthorized,
    #[error("not permitted for this client")]
    Forbidden,
    #[error("engine is busy, retry")]
    Busy,
    /// A sandbox request that cannot be done (SPEC §8.5).
    #[error("sandbox: {reason}")]
    Sandbox { reason: String },
}

impl ServerMessage {
    /// Sets the per-connection sequence number.
    pub fn set_seq(&mut self, s: u64) {
        match self {
            ServerMessage::Welcome { .. } => {}
            ServerMessage::Snapshot { seq, .. }
            | ServerMessage::ShowChanged { seq, .. }
            | ServerMessage::Runtime { seq, .. }
            | ServerMessage::Status { seq, .. }
            | ServerMessage::Dmx { seq, .. }
            | ServerMessage::FaderLevels { seq, .. }
            | ServerMessage::Ack { seq, .. }
            | ServerMessage::Error { seq, .. }
            | ServerMessage::MidiOut { seq, .. }
            | ServerMessage::Learned { seq, .. }
            | ServerMessage::Pong { seq } => *seq = s,
        }
    }

    /// Messages that may be dropped for slow clients (the client resyncs).
    pub fn droppable(&self) -> bool {
        matches!(
            self,
            ServerMessage::Runtime { .. }
                | ServerMessage::Status { .. }
                | ServerMessage::Dmx { .. }
                | ServerMessage::FaderLevels { .. }
                | ServerMessage::MidiOut { .. }
        )
    }
}

/// Parses a client message. Never panics on any input.
pub fn parse_client_message(text: &str) -> Result<ClientMessage, ApiError> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err(ApiError::Malformed {
            reason: "message too large".into(),
        });
    }
    serde_json::from_str(text).map_err(|e| ApiError::Malformed {
        reason: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_info_without_last_message_still_parses() {
        let i: InputInfo =
            serde_json::from_str(r#"{"name":"A","kind":"midi","connected":true,"events":3}"#)
                .unwrap();
        assert_eq!(i.last_message, None);
    }

    #[test]
    fn parse_command_message() {
        let m = parse_client_message(
            r#"{"type":"command","id":3,"command":{"type":"set_blackout","on":true}}"#,
        );
        assert_eq!(
            m,
            Ok(ClientMessage::Command {
                id: 3,
                command: Command::SetBlackout { on: true }
            })
        );
        assert!(parse_client_message("{").is_err());
        assert!(parse_client_message(r#"{"type":"nope"}"#).is_err());
    }

    #[test]
    fn permissions() {
        let edit = Command::SetShowName { name: "x".into() };
        let play = Command::SetBlackout { on: true };
        assert!(Permission::Full.allows(&edit));
        assert!(!Permission::PlaybackOnly.allows(&edit));
        assert!(Permission::PlaybackOnly.allows(&play));
        assert!(!Permission::ReadOnly.allows(&play));
        assert!(!Permission::PlaybackOnly.allows(&Command::SetMode {
            mode: klight_model::OperatingMode::Design,
            pin: None
        }));
        // Trying values out belongs to editing the show.
        assert!(!Permission::PlaybackOnly.allows(&Command::ClearPreview));
        assert!(Permission::Full.allows(&Command::ClearPreview));
    }
}
