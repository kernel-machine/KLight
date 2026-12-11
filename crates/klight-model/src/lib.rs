//! Pure data types for KLight. No I/O, no global state.
//!
//! Everything the engine runs is described by a [`show::Show`]; everything
//! that changes it is a [`command::Command`].

pub mod artnet;
pub mod attributes;
pub mod command;
pub mod fixture_def;
pub mod function;
pub mod group_grid;
pub mod ids;
pub mod input_map;
pub mod inspect;
pub mod overrides;
pub mod palette;
pub mod patch;
pub mod readdress;
pub mod runtime;
pub mod sandbox;
pub mod show;
pub mod shutter_dimmer;
pub mod stage;
pub mod tree;
pub mod validate;
pub mod vc;

pub use attributes::{AttributeKind, AttributeValue, Color, FanMode, StrobeValue};
pub use command::{
    Command, CommandEnvelope, CommandError, CommandOutcome, CommandResult, CommandSource,
    ControlKey, OperatingMode,
};
pub use fixture_def::{
    Attribute, Capability, CapabilityKind, CapabilityPreset, ChannelByte, ChannelDef,
    DefinitionIssue, FixtureDefinition, FixtureKind, HeadDef, IssueSeverity, ModeDef, Physical,
    Rgb8,
};
pub use function::{
    ChannelRef, Chaser, ChaserAdvance, ChaserStep, Collection, Cue, CueFollow, CueList, Function,
    FunctionCategory, FunctionFolder, FunctionKind, MatrixAlgorithm, MatrixAxis, MatrixControls,
    MatrixEffect, MovementEffect, MovementMirror, Scene, SceneValue, Spread, Target, TimeValue,
    Timing, ValueSource,
};
pub use ids::*;
pub use overrides::{first_color, second_color, AnimationControl, EffectOverride, EffectOverrides};
pub use palette::{Palette, PaletteKind};
pub use patch::{
    Area, AreaCalibration, AreaEdge, FixtureArea, FixtureGroup, GroupLayout, GroupMember,
    Orientation, OutputAssignment, OutputKind, PatchedFixture, PositionLimits, Universe,
    MIN_AREA_HALF, UNIVERSE_SIZE,
};
pub use runtime::{
    beat_flash, clamp_focus, focus_from_pad, knob_from_zoom, pad_from_focus, zoom_from_knob,
    ActiveFunction, AreaFocus, BeatFlash, ChannelFader, ChannelOverride, PatternSelection,
    ProgrammerEntry, RuntimeSnapshot, RuntimeState, ShufflePosition, SyncSource, SyncState,
    TempoSource, TempoStatus, MIN_FOCUS_ZOOM,
};
pub use sandbox::{SandboxItem, SandboxLog};
pub use show::{Show, ShowSettings, SCHEMA_VERSION};
pub use stage::{Mount, StageError, StageLayout, StagePlacement};
