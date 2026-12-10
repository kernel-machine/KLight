//! Fixture definitions: QLC+ `.qxf` parsing, resolved profiles and unit
//! conversions. Pure code: reading files from disk is up to the caller.

pub mod beam;
pub mod check;
pub mod color_sequence;
pub mod convert;
pub mod decode;
pub mod edit;
pub mod pose;
pub mod profile;
pub mod qxf;
pub mod qxf_write;
pub mod qxi;
pub mod shutter_dimmer;
pub mod stage;
pub mod user_file;
mod xml;

use std::collections::BTreeMap;

use klight_model::{DefinitionKey, FixtureDefinition};

pub use beam::{beam_in_space, solve_pan_tilt, Beam, FloorPool, PlanBeam};
pub use check::{check_definition, has_errors};
pub use convert::{
    apply_calibration, limits_to_dmx, nearest_wheel_value, orient_pan_tilt, unorient_pan_tilt,
    Converter, Ignored, Resolved,
};
pub use decode::{decode_head, HeadLook};
pub use edit::{
    add_fine_channel, capability_presets, move_mode_channel, remove_channel, remove_mode_channel,
    repeat_channels_as_heads, EditError,
};
pub use pose::{
    angles_to_matrix, fixture_pose, head_frames, layout_line, lens_offset, matrix_to_angles,
    model_scale, Mat3, Pose, CELL_SPACING_M, HEAD_LENS_M, HEAD_PIVOT_M, MODEL_HEIGHT_M,
};
pub use profile::{FixtureProfile, HeadProfile, Slot};
pub use qxf::parse_qxf;
pub use qxf_write::write_qxf;
pub use qxi::{parse_qxi, InputProfileDef};
pub use shutter_dimmer::ShutterDimmer;
pub use stage::{StageDecoder, StageHead};
pub use user_file::{
    definition_from_json, definition_to_json, is_valid_user_id, user_definition_id, UserFileError,
    USER_FORMAT_VERSION,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QxfError {
    #[error("malformed XML: {0}")]
    Xml(String),
    #[error("invalid fixture definition: {0}")]
    Invalid(String),
    #[error("input too large")]
    TooLarge,
}

/// In-memory library of fixture definitions, keyed by manufacturer/model.
#[derive(Debug, Default, Clone)]
pub struct FixtureLibrary {
    definitions: BTreeMap<DefinitionKey, FixtureDefinition>,
}

/// A file that could not be loaded into the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub source: String,
    pub error: QxfError,
}

impl FixtureLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses and adds a definition. Malformed files are rejected with a
    /// descriptive error and leave the library unchanged.
    pub fn add_qxf(&mut self, source: &str, text: &str) -> Result<DefinitionKey, Rejected> {
        let def = parse_qxf(text).map_err(|error| Rejected {
            source: source.to_owned(),
            error,
        })?;
        let key = def.key();
        self.definitions.insert(key.clone(), def);
        Ok(key)
    }

    pub fn insert(&mut self, def: FixtureDefinition) -> DefinitionKey {
        let key = def.key();
        self.definitions.insert(key.clone(), def);
        key
    }

    pub fn get(&self, key: &DefinitionKey) -> Option<&FixtureDefinition> {
        self.definitions.get(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &FixtureDefinition> {
        self.definitions.values()
    }

    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
}
