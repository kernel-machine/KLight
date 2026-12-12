//! Commands: the only way to change the show or its runtime state.

use serde::{Deserialize, Serialize};

use crate::attributes::AttributeValue;
use crate::fixture_def::FixtureDefinition;
use crate::function::{Function, FunctionFolder, SceneValue, Target, TimeValue};
use crate::ids::{
    AreaId, ClientId, FixtureId, FolderId, FunctionId, GroupId, PaletteId, UniverseId, WidgetId,
};
use crate::input_map::{InputDeviceConfig, InputMapping};
use crate::palette::{Palette, PaletteKind};
use crate::patch::{
    AreaCalibration, AreaEdge, FixtureGroup, OutputAssignment, PatchedFixture, Universe,
};
use crate::runtime::SyncSource;
use crate::show::{Show, ShowSettings};
use crate::stage::StagePlacement;
use crate::validate::{AddressConflict, PatchError};
use crate::vc::{Arrangement, DuplicateStep, FaderBankBinding, SliderMode, VirtualConsole, Widget};

/// Where a command comes from. Determines its priority.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CommandSource {
    LocalUi,
    Remote {
        client: ClientId,
    },
    Midi {
        device: String,
    },
    /// A button or a command of DJ software (OS2L): an operator.
    Os2l {
        device: String,
    },
    /// External tempo source (MIDI clock, Ableton Link, OS2L beats, ...).
    TimeSource {
        name: String,
    },
    /// Automatic programming (future music sync); lowest priority.
    Automation {
        name: String,
    },
    Internal,
}

impl CommandSource {
    /// Higher wins. Operators always beat automation.
    pub fn priority(&self) -> u8 {
        match self {
            CommandSource::Internal => 255,
            CommandSource::LocalUi
            | CommandSource::Remote { .. }
            | CommandSource::Midi { .. }
            | CommandSource::Os2l { .. } => 200,
            CommandSource::TimeSource { .. } => 100,
            CommandSource::Automation { .. } => 10,
        }
    }

    pub fn is_operator(&self) -> bool {
        self.priority() == 200
    }

    pub fn is_remote(&self) -> bool {
        matches!(self, CommandSource::Remote { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OperatingMode {
    /// Structure can be edited.
    #[default]
    Design,
    /// Structural edits are rejected.
    Show,
}

fn one_page() -> u16 {
    1
}

/// Controls that operators and automation may compete for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "id", rename_all = "snake_case")]
pub enum ControlKey {
    GrandMaster,
    Blackout,
    Function(FunctionId),
    Widget(WidgetId),
    /// The focus of an area.
    AreaFocus(AreaId),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    // ---- Show structure (undoable, rejected in Show mode) ----
    LoadShow {
        show: Box<Show>,
    },
    SetShowName {
        name: String,
    },
    SetShowSettings {
        settings: ShowSettings,
    },
    AddUniverse {
        universe: Universe,
    },
    RenameUniverse {
        id: UniverseId,
        name: String,
    },
    /// Removes the universe and every fixture patched in it.
    RemoveUniverse {
        id: UniverseId,
    },
    SetUniverseOutput {
        id: UniverseId,
        output: Option<OutputAssignment>,
    },
    ImportDefinition {
        definition: Box<FixtureDefinition>,
    },
    /// Adds or replaces a fixture. Address conflicts are rejected unless `force`.
    PatchFixture {
        fixture: PatchedFixture,
        #[serde(default)]
        force: bool,
    },
    UnpatchFixture {
        id: FixtureId,
    },
    /// Moves fixtures to other addresses of their universe (the patch grid:
    /// a drop moves one, or swaps two, see `readdress::plan`). One undo step;
    /// refused, with the reason, if a moved fixture would leave its universe
    /// or overlap another one.
    ReaddressFixtures {
        moves: Vec<crate::readdress::AddressMove>,
    },
    /// Unpatches several fixtures at once (ticked together in the Fixtures
    /// tree): one undo step; nothing is unpatched if one of them does not exist.
    /// In a sandbox the ones the live uses stay, each reported (as a warning)
    /// with the error it gives when removed alone; the others go.
    UnpatchFixtures {
        ids: Vec<FixtureId>,
    },
    SetGroup {
        group: FixtureGroup,
    },
    RemoveGroup {
        id: GroupId,
    },
    /// Adds an area of the room (the next free id).
    AddArea {
        name: String,
    },
    RenameArea {
        area: AreaId,
        name: String,
    },
    /// Refused while a movement effect is written on the area; the error
    /// lists them. Its calibrations go with it.
    DeleteArea {
        area: AreaId,
    },
    /// Sets (or with `None` removes) where an area is for one fixture.
    SetAreaCalibration {
        fixture: FixtureId,
        area: AreaId,
        calibration: Option<AreaCalibration>,
    },
    /// The fixtures are aimed at an edge of the area: stores where each one
    /// points now (pan and tilt of its first moving head, in the frame of
    /// the scenes) as that edge.
    CalibrateAreaEdge {
        fixtures: Vec<FixtureId>,
        area: AreaId,
        edge: AreaEdge,
    },
    /// Size of the stage plan, in metres (SPEC §7.8).
    SetStageSize {
        width_m: f32,
        depth_m: f32,
    },
    /// Adds or replaces where fixtures are on the stage plan: all or none,
    /// one undo step (a drag of several fixtures is one command).
    PlaceFixtures {
        placements: Vec<StagePlacement>,
    },
    /// Takes fixtures off the stage plan (those not on it are ignored).
    UnplaceFixtures {
        fixtures: Vec<FixtureId>,
    },
    SetPalette {
        palette: Palette,
    },
    RemovePalette {
        id: PaletteId,
    },
    SetFunction {
        function: Function,
    },
    /// Creates, renames or moves a folder of functions.
    SetFunctionFolder {
        folder: FunctionFolder,
    },
    /// Deletes a folder; its functions and subfolders move to its parent.
    RemoveFunctionFolder {
        id: FolderId,
    },
    RemoveFunction {
        id: FunctionId,
    },
    /// Deletes several functions at once (picked together in the FX tree):
    /// one undo step; nothing is deleted if one of them does not exist.
    RemoveFunctions {
        ids: Vec<FunctionId>,
    },
    /// Moves several functions into `folder` (`None`: the top level of their
    /// type): one undo step. A folder takes only functions of its type;
    /// nothing moves if one of them cannot.
    MoveFunctions {
        ids: Vec<FunctionId>,
        folder: Option<FolderId>,
    },
    SetVirtualConsole {
        console: VirtualConsole,
    },
    SetInputDevices {
        devices: Vec<InputDeviceConfig>,
    },
    SetInputMappings {
        mappings: Vec<InputMapping>,
    },
    /// Creates a frame of `count` sliders (and, for channel faders, a button
    /// that releases them), bound in order as `binding` says: one undo step.
    AddFaderBank {
        /// Frame the bank goes into (`None`: the console itself).
        parent: Option<WidgetId>,
        /// Page of the parent.
        page: u16,
        x: i32,
        y: i32,
        /// Pages of the new frame, over which the faders are spread.
        #[serde(default = "one_page")]
        pages: u16,
        count: u16,
        /// Size of each fader.
        width: u32,
        height: u32,
        mode: SliderMode,
        #[serde(default)]
        binding: FaderBankBinding,
    },
    /// Pastes copies of widgets (with their children): new ids, same bindings,
    /// no input mappings. The block keeps its layout, its top left at (x, y).
    AddWidgets {
        /// Frame the copies go into (`None`: the console itself).
        parent: Option<WidgetId>,
        /// Page of the parent.
        page: u16,
        x: i32,
        y: i32,
        /// As copied; their ids are ignored.
        widgets: Vec<Widget>,
    },
    /// Moves widgets together by (dx, dy).
    MoveWidgets {
        ids: Vec<WidgetId>,
        dx: i32,
        dy: i32,
    },
    /// Moves widgets (with their children) into `parent` and `page`, keeping
    /// their ids, bindings and input mappings: the block keeps its layout, its
    /// top left at (x, y). A frame cannot go into itself or into what it holds.
    ReparentWidgets {
        ids: Vec<WidgetId>,
        /// Frame the widgets go into (`None`: the console itself).
        parent: Option<WidgetId>,
        /// Page of the parent.
        page: u16,
        x: i32,
        y: i32,
    },
    /// Aligns or spreads widgets that share a frame and a page.
    ArrangeWidgets {
        ids: Vec<WidgetId>,
        arrangement: Arrangement,
    },
    /// `count` copies (1 to 64) of the widgets, copy *i* shifted by *i* times
    /// (dx, dy), each binding moved on by *i* steps as `step` says.
    DuplicateWidgets {
        ids: Vec<WidgetId>,
        count: u16,
        dx: i32,
        dy: i32,
        #[serde(default)]
        step: DuplicateStep,
    },
    /// Saves the programmer contents into a scene (new or replacing `id`).
    StoreProgrammerAsScene {
        id: Option<FunctionId>,
        name: String,
    },
    /// Updates (or creates) a palette from the programmer values of that kind.
    StoreProgrammerInPalette {
        id: Option<PaletteId>,
        name: String,
        kind: PaletteKind,
    },
    Undo,
    Redo,

    // ---- Runtime (allowed in Show mode) ----
    StartFunction {
        id: FunctionId,
    },
    StopFunction {
        id: FunctionId,
    },
    /// Starts the function, or stops it if it runs: decided by the engine, so
    /// that two in a row never see the same state.
    ToggleFunction {
        id: FunctionId,
    },
    StopAll,
    /// Playback level of a function (scales its intensity), `0..=1`.
    SetFunctionLevel {
        id: FunctionId,
        level: f32,
    },
    /// Changes one control of a movement or matrix effect, live
    /// (SPEC §7.6, *Animation widget*).
    SetEffectOverride {
        id: FunctionId,
        value: crate::overrides::EffectOverride,
    },
    /// Starts a pattern of an animation widget and stops the others (stops it
    /// when it plays), and makes it the one the widget acts on (SPEC §7.6,
    /// *Movement patterns and frame*).
    SelectAnimationPattern {
        widget: WidgetId,
        function: FunctionId,
    },
    /// Sets the center, width or height of every pattern of an animation widget.
    SetAnimationFrame {
        widget: WidgetId,
        value: crate::overrides::EffectOverride,
    },
    /// Back to the saved effect.
    ResetEffectOverrides {
        id: FunctionId,
    },
    /// Speed of a running function, `1/16..=16` (SPEC §7.6, *Function speed*).
    SetFunctionSpeed {
        id: FunctionId,
        speed: f32,
    },
    CueGo {
        id: FunctionId,
    },
    CueBack {
        id: FunctionId,
    },
    CuePause {
        id: FunctionId,
    },
    CueGoTo {
        id: FunctionId,
        index: u32,
    },
    /// Jumps a chaser to one of its steps (its place in the show's list),
    /// starting it if it is not running. The step fades in with its own fade
    /// and lasts its full hold from now.
    ChaserGoTo {
        id: FunctionId,
        index: u32,
    },
    /// One step on or back of a chaser or a cue list, as the Next and
    /// Previous buttons do (a chaser that changes on the beat waits for it;
    /// Next on a stopped function starts it). The step buttons of the cue
    /// list widget send it.
    StepFunction {
        id: FunctionId,
        forward: bool,
    },
    ProgrammerSet {
        target: Target,
        value: AttributeValue,
    },
    /// Clears the programmer: intentions and raw channels.
    ProgrammerClear,
    /// Shows scene values on the lights, on top of everything but grand master,
    /// blackout and the raw desk channels, without touching the show: an editor
    /// trying them out. `members` are the lights of the scene. It ends by itself
    /// unless sent again (see `PREVIEW_HOLD_US` in the engine).
    SetPreview {
        values: Vec<SceneValue>,
        members: Vec<Target>,
    },
    ClearPreview,
    /// Simple Desk: sets one DMX channel directly (`None` releases it).
    /// Intensity channels stay subject to grand master and blackout.
    SetChannel {
        universe: UniverseId,
        /// 1-based DMX address.
        address: u16,
        value: Option<u8>,
    },
    /// Releases the raw channels of one universe (or all with `None`).
    ClearChannels {
        universe: Option<UniverseId>,
    },
    /// Moves and narrows the focus of an area (clamped to stay inside it),
    /// gliding there in `glide`.
    SetAreaFocus {
        area: AreaId,
        x: f32,
        y: f32,
        zoom: f32,
        #[serde(default)]
        glide: TimeValue,
    },
    /// Back to the whole area, gliding in `glide`.
    ResetAreaFocus {
        area: AreaId,
        #[serde(default)]
        glide: TimeValue,
    },
    SetGrandMaster {
        level: f32,
    },
    SetBlackout {
        on: bool,
    },
    /// Switches the blackout (like [`Command::ToggleFunction`]).
    ToggleBlackout,
    /// Operator releases a control: automation may drive it again.
    ReleaseControl {
        control: ControlKey,
    },
    /// A tap: with an external tempo source chosen it takes the tempo over.
    TapTempo,
    /// Sets the tempo by hand: takes it over like a tap.
    SetBpm {
        bpm: f64,
    },
    /// Chooses the tempo source (SPEC §8.4); also resumes a suspended one.
    SetTempoSource {
        source: SyncSource,
    },
    /// Gives the tempo back to the chosen source after a tap or a manual BPM.
    ResumeSync,
    /// MIDI clock pulse (24 per beat) at the given engine time.
    ClockPulse {
        at_us: u64,
    },
    /// Ableton Link report: the session's tempo and the beat position it was
    /// at, at the given engine time. Only the place of the beat within the bar
    /// matters.
    LinkTempo {
        bpm: f64,
        beat: f64,
        at_us: u64,
    },
    /// OS2L beat: a beat of the song fell at the given engine time. `pos` is
    /// its number (negative before the first beat of the grid); only its place
    /// within the bar matters. `change` says that the tempo or the phase
    /// changed since the previous one.
    Os2lBeat {
        bpm: f64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        pos: i64,
        #[serde(default)]
        change: bool,
        at_us: u64,
    },
    WidgetPress {
        id: WidgetId,
    },
    WidgetRelease {
        id: WidgetId,
    },
    WidgetSetValue {
        id: WidgetId,
        value: f32,
    },
    /// Releases the channels a channel fader holds, or every channel fader
    /// inside a frame, each in its release fade (runtime).
    ReleaseWidgetChannels {
        widget: WidgetId,
    },
    /// Releases every channel fader of the console; the channels set in the
    /// Simple Desk stay.
    ReleaseAllWidgetChannels,
    /// A frame shows its next page (runtime; allowed in Show mode).
    FramePageNext {
        frame: WidgetId,
    },
    FramePagePrevious {
        frame: WidgetId,
    },
    /// A frame shows page `page` (0-based; out of range is an error).
    FrameSetPage {
        frame: WidgetId,
        page: u16,
    },
    /// An XY pad moved: `x` (left to right) and `y` (bottom to top), both
    /// 0..=1, where the pad covers every place the focus can be.
    WidgetSetPosition {
        id: WidgetId,
        x: f32,
        y: f32,
    },
    /// Switching to Design from a remote client requires the PIN.
    SetMode {
        mode: OperatingMode,
        #[serde(default)]
        pin: Option<String>,
    },
    /// The host tells the live engine that a sandbox is open (SPEC §8.5):
    /// Design mode cannot be entered until it closes. Internal source only.
    SetSandboxOpen {
        open: bool,
    },
    /// Replays the edits made in a sandbox on the live show as one undo
    /// step, all or nothing, through the normal validation (SPEC §8.5).
    /// Allowed in Show mode; internal source only.
    CommitSandbox {
        commands: Vec<Command>,
    },
    /// In a sandbox: a detached item (all of them with `None`) takes at once
    /// the state it has on the live and follows the live again (SPEC §8.5).
    /// Refused by the live engine.
    SandboxFollowLive {
        item: Option<crate::sandbox::SandboxItem>,
    },
}

impl Command {
    /// Structural edits change the show and are undoable.
    pub fn is_edit(&self) -> bool {
        matches!(
            self,
            Command::LoadShow { .. }
                | Command::SetShowName { .. }
                | Command::SetShowSettings { .. }
                | Command::AddUniverse { .. }
                | Command::RemoveUniverse { .. }
                | Command::RenameUniverse { .. }
                | Command::SetUniverseOutput { .. }
                | Command::ImportDefinition { .. }
                | Command::PatchFixture { .. }
                | Command::UnpatchFixture { .. }
                | Command::ReaddressFixtures { .. }
                | Command::UnpatchFixtures { .. }
                | Command::SetGroup { .. }
                | Command::RemoveGroup { .. }
                | Command::AddArea { .. }
                | Command::RenameArea { .. }
                | Command::DeleteArea { .. }
                | Command::SetAreaCalibration { .. }
                | Command::CalibrateAreaEdge { .. }
                | Command::SetStageSize { .. }
                | Command::PlaceFixtures { .. }
                | Command::UnplaceFixtures { .. }
                | Command::SetPalette { .. }
                | Command::RemovePalette { .. }
                | Command::SetFunction { .. }
                | Command::RemoveFunction { .. }
                | Command::RemoveFunctions { .. }
                | Command::MoveFunctions { .. }
                | Command::SetFunctionFolder { .. }
                | Command::RemoveFunctionFolder { .. }
                | Command::SetVirtualConsole { .. }
                | Command::SetInputDevices { .. }
                | Command::SetInputMappings { .. }
                | Command::AddFaderBank { .. }
                | Command::AddWidgets { .. }
                | Command::MoveWidgets { .. }
                | Command::ReparentWidgets { .. }
                | Command::ArrangeWidgets { .. }
                | Command::DuplicateWidgets { .. }
                | Command::StoreProgrammerAsScene { .. }
                | Command::StoreProgrammerInPalette { .. }
                | Command::Undo
                | Command::Redo
        )
    }

    /// Commands that only affect playback (allowed for "playback only" clients).
    pub fn is_playback(&self) -> bool {
        !self.is_edit()
            && !matches!(
                self,
                Command::SetMode { .. }
                    | Command::SetPreview { .. }
                    | Command::ClearPreview
                    | Command::SetSandboxOpen { .. }
                    | Command::CommitSandbox { .. }
                    | Command::SandboxFollowLive { .. }
            )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CommandEnvelope {
    /// Client-chosen id echoed in the result.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: u64,
    pub source: CommandSource,
    pub command: Command,
}

/// Typed command failure. Never a panic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CommandError {
    #[error("structural edits are not allowed in Show mode")]
    ShowModeLocked,
    #[error("wrong or missing PIN")]
    BadPin,
    #[error("not permitted for this client")]
    NotPermitted,
    #[error("{what} not found")]
    NotFound { what: String },
    #[error("invalid value: {reason}")]
    InvalidValue { reason: String },
    #[error("patch error: {error}")]
    Patch { error: PatchError },
    #[error("address conflicts")]
    AddressConflicts { conflicts: Vec<AddressConflict> },
    #[error("control is held by a higher priority source")]
    Overridden,
    #[error("nothing to undo/redo")]
    NothingToUndo,
    #[error("command queue is full")]
    QueueFull,
    /// A sandbox is open: the live show stays in Show mode (SPEC §8.5).
    #[error("a sandbox is open: Design mode is not available")]
    SandboxOpen,
    /// What is playing on stage cannot be edited in the sandbox.
    #[error("{what} is playing on the lights: it is read-only in the sandbox")]
    SandboxReadOnly { what: String },
    /// A command that has no place in the sandbox (patch, clock, mode...).
    #[error("not available in the sandbox: {what}")]
    SandboxUnavailable { what: String },
    /// The commit would change what is playing on stage now.
    #[error("the sandbox changes what is playing on stage: {}", functions.join(", "))]
    SandboxBlocked { functions: Vec<String> },
}

impl CommandError {
    pub fn not_found(what: impl std::fmt::Display) -> Self {
        CommandError::NotFound {
            what: what.to_string(),
        }
    }
    pub fn invalid(reason: impl Into<String>) -> Self {
        CommandError::InvalidValue {
            reason: reason.into(),
        }
    }
}

/// Non-fatal notice attached to an accepted command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CommandOutcome {
    pub warnings: Vec<String>,
    /// Show version that includes this command. Clients wait until they have
    /// seen it before acting on the show again (no stale ids or addresses).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub show_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CommandResult {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: u64,
    pub source: CommandSource,
    pub result: Result<CommandOutcome, CommandError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_beats_automation() {
        let op = CommandSource::LocalUi;
        let auto = CommandSource::Automation {
            name: "sync".into(),
        };
        assert!(op.priority() > auto.priority());
        assert!(op.is_operator());
        assert!(!auto.is_operator());
    }

    #[test]
    fn command_json_roundtrip() {
        let c = Command::SetGrandMaster { level: 0.5 };
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(s, r#"{"type":"set_grand_master","level":0.5}"#);
        assert_eq!(serde_json::from_str::<Command>(&s).unwrap(), c);
    }

    #[test]
    fn console_edit_commands_roundtrip_and_step_defaults_to_none() {
        use crate::vc::{Arrangement, DuplicateStep};
        let ids = vec![WidgetId(1), WidgetId(2)];
        let commands = [
            (
                Command::MoveWidgets {
                    ids: ids.clone(),
                    dx: 10,
                    dy: -10,
                },
                r#"{"type":"move_widgets","ids":[1,2],"dx":10,"dy":-10}"#,
            ),
            (
                Command::ArrangeWidgets {
                    ids: ids.clone(),
                    arrangement: Arrangement::DistributeHorizontal,
                },
                r#"{"type":"arrange_widgets","ids":[1,2],"arrangement":"distribute_horizontal"}"#,
            ),
            (
                Command::DuplicateWidgets {
                    ids,
                    count: 3,
                    dx: 110,
                    dy: 0,
                    step: DuplicateStep::NextMember { group: GroupId(4) },
                },
                r#"{"type":"duplicate_widgets","ids":[1,2],"count":3,"dx":110,"dy":0,"step":{"type":"next_member","group":4}}"#,
            ),
        ];
        for (command, json) in commands {
            assert_eq!(serde_json::to_string(&command).unwrap(), json);
            assert_eq!(serde_json::from_str::<Command>(json).unwrap(), command);
        }
        let bare: Command = serde_json::from_str(
            r#"{"type":"duplicate_widgets","ids":[1],"count":1,"dx":1,"dy":2}"#,
        )
        .unwrap();
        assert!(matches!(
            bare,
            Command::DuplicateWidgets {
                step: DuplicateStep::None,
                ..
            }
        ));
    }
}
