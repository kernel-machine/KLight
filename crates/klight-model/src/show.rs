//! The show: everything needed to run a performance.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::fixture_def::{FixtureDefinition, ModeDef};
use crate::function::{Chaser, Function, FunctionFolder, FunctionKind};
use crate::ids::{
    AreaId, DefinitionKey, FixtureId, FolderId, FunctionId, GroupId, PaletteId, UniverseId,
    WidgetId,
};
use crate::input_map::{InputDeviceConfig, InputMapping};
use crate::palette::Palette;
use crate::patch::{Area, FixtureGroup, PatchedFixture, Universe};
use crate::stage::StageLayout;
use crate::vc::VirtualConsole;

/// Current show file schema version. Bump together with a migration in
/// `klight-persist`.
pub const SCHEMA_VERSION: u32 = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShowSettings {
    /// Tick frequency of the engine.
    pub tick_hz: u16,
    /// PIN required to switch to Design mode from remote clients.
    #[serde(default)]
    pub design_pin: Option<String>,
    /// Refresh period of outputs when nothing changes (ms).
    pub output_refresh_ms: u32,
}

impl Default for ShowSettings {
    fn default() -> Self {
        Self {
            tick_hz: 44,
            design_pin: None,
            output_refresh_ms: 1000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Show {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub universes: Vec<Universe>,
    /// Embedded copies of every definition used: the show opens identically
    /// on machines without the `.qxf` files.
    #[serde(default)]
    pub definitions: Vec<FixtureDefinition>,
    #[serde(default)]
    pub fixtures: Vec<PatchedFixture>,
    #[serde(default)]
    pub groups: Vec<FixtureGroup>,
    /// Named places of the room that movements are written on.
    #[serde(default)]
    pub areas: Vec<Area>,
    #[serde(default)]
    pub palettes: Vec<Palette>,
    #[serde(default)]
    pub functions: Vec<Function>,
    /// Folders organising functions, per function type.
    #[serde(default)]
    pub function_folders: Vec<FunctionFolder>,
    #[serde(default)]
    pub virtual_console: VirtualConsole,
    #[serde(default)]
    pub input_devices: Vec<InputDeviceConfig>,
    #[serde(default)]
    pub input_mappings: Vec<InputMapping>,
    /// Plan of the venue, used only to draw the output (SPEC §7.8).
    #[serde(default)]
    pub stage: StageLayout,
    #[serde(default)]
    pub settings: ShowSettings,
}

impl Default for Show {
    fn default() -> Self {
        Self::new("Untitled")
    }
}

impl Show {
    /// Why `candidate` cannot be a step of the chaser `chaser`, if it cannot
    /// (SPEC §7.5): a chaser cannot be one of its own steps; a chaser played
    /// as a step cannot contain chasers (one level only), so a chaser that has
    /// chaser steps cannot be a step, and a chaser that is a step of another
    /// cannot get chaser steps. Candidates that are not chasers are never
    /// refused here. The editor's step picker and the engine both ask this.
    pub fn chaser_step_error(
        &self,
        chaser: FunctionId,
        candidate: FunctionId,
    ) -> Option<&'static str> {
        if candidate == chaser {
            return Some("a chaser cannot be one of its own steps");
        }
        let Some(FunctionKind::Chaser(inner)) = self.function(candidate).map(|f| &f.kind) else {
            return None;
        };
        let has_chasers = |c: &Chaser| {
            c.steps.iter().any(|s| {
                matches!(
                    self.function(s.scene).map(|f| &f.kind),
                    Some(FunctionKind::Chaser(_))
                )
            })
        };
        if has_chasers(inner) {
            return Some("a chaser played as a step cannot contain chasers");
        }
        let is_a_step = self.functions.iter().any(|f| {
            f.id != chaser
                && matches!(&f.kind, FunctionKind::Chaser(c) if c.steps.iter().any(|s| s.scene == chaser))
        });
        is_a_step.then_some("a chaser that is a step of another chaser cannot contain chasers")
    }

    /// The first reason a step of `chaser` (a chaser being edited, with the
    /// id it has or will have) cannot be played, by [`Show::chaser_step_error`].
    pub fn chaser_steps_error(&self, id: FunctionId, chaser: &Chaser) -> Option<&'static str> {
        chaser
            .steps
            .iter()
            .find_map(|s| self.chaser_step_error(id, s.scene))
    }

    /// A mapping lives as long as its widget. After a change of the console,
    /// `before` being the widgets it had, removes the mappings of the widgets
    /// that are gone, and those found waiting for a widget that is new: ids are
    /// used again, and it is not the widget they were made for.
    pub fn drop_stale_mappings(&mut self, before: &BTreeSet<WidgetId>) {
        let after = self.virtual_console.ids();
        self.input_mappings.retain(|m| {
            m.target
                .widget()
                .is_none_or(|id| before.contains(&id) == after.contains(&id))
        });
    }

    /// Removes the mappings whose message cannot be mapped (a key the browser
    /// or the system keeps, SPEC §10.4) and says why for each. Such a mapping
    /// would make every later `SetInputMappings` fail, as that command refuses
    /// the whole list; so every way a show comes in goes through here.
    pub fn drop_refused_mappings(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        self.input_mappings.retain(|m| match m.message.refusal() {
            Some(why) => {
                warnings.push(format!("input mapping {} dropped: {why}", m.id.0));
                false
            }
            None => true,
        });
        warnings
    }

    pub fn new(name: &str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            name: name.to_owned(),
            universes: Vec::new(),
            definitions: Vec::new(),
            fixtures: Vec::new(),
            groups: Vec::new(),
            areas: Vec::new(),
            palettes: Vec::new(),
            functions: Vec::new(),
            function_folders: Vec::new(),
            virtual_console: VirtualConsole::default(),
            input_devices: Vec::new(),
            input_mappings: Vec::new(),
            stage: StageLayout::default(),
            settings: ShowSettings::default(),
        }
    }

    pub fn universe(&self, id: UniverseId) -> Option<&Universe> {
        self.universes.iter().find(|u| u.id == id)
    }
    pub fn fixture(&self, id: FixtureId) -> Option<&PatchedFixture> {
        self.fixtures.iter().find(|f| f.id == id)
    }
    pub fn group(&self, id: GroupId) -> Option<&FixtureGroup> {
        self.groups.iter().find(|g| g.id == id)
    }
    pub fn area(&self, id: AreaId) -> Option<&Area> {
        self.areas.iter().find(|a| a.id == id)
    }
    pub fn palette(&self, id: PaletteId) -> Option<&Palette> {
        self.palettes.iter().find(|p| p.id == id)
    }
    pub fn function(&self, id: FunctionId) -> Option<&Function> {
        self.functions.iter().find(|f| f.id == id)
    }

    /// The movement patterns of the animation widget `widget`, in its order:
    /// those of [`crate::vc::Widget::patterns`] that are movements of the
    /// show (a missing function or one that is not a movement is skipped).
    /// None for a widget bound to a matrix effect, or for any other widget
    /// (SPEC §7.6, *Movement patterns and frame*).
    pub fn animation_patterns(&self, widget: WidgetId) -> Vec<FunctionId> {
        let Some(w) = self.virtual_console.find(widget) else {
            return Vec::new();
        };
        let bound_to_matrix = w
            .bound_function()
            .and_then(|f| self.function(f))
            .is_some_and(|f| matches!(f.kind, FunctionKind::MatrixEffect(_)));
        if bound_to_matrix {
            return Vec::new();
        }
        w.patterns()
            .into_iter()
            .filter(|f| {
                self.function(*f)
                    .is_some_and(|f| matches!(f.kind, FunctionKind::MovementEffect(_)))
            })
            .collect()
    }

    /// The function the controls of the animation widget `widget` act on:
    /// the pattern in `selection` while it is still one of its movement
    /// patterns, else the first of them, else the function it is bound to.
    pub fn animation_target(
        &self,
        widget: WidgetId,
        selection: &[crate::runtime::PatternSelection],
    ) -> Option<FunctionId> {
        let w = self
            .virtual_console
            .find(widget)
            .filter(|w| matches!(w.kind, crate::vc::WidgetKind::Animation))?;
        let patterns = self.animation_patterns(widget);
        selection
            .iter()
            .find(|s| s.widget == widget)
            .map(|s| s.function)
            .filter(|f| patterns.contains(f))
            .or_else(|| patterns.first().copied())
            .or_else(|| w.bound_function())
    }
    pub fn folder(&self, id: FolderId) -> Option<&FunctionFolder> {
        self.function_folders.iter().find(|f| f.id == id)
    }

    pub fn next_folder_id(&self) -> FolderId {
        FolderId(
            self.function_folders
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }

    pub fn definition(&self, key: &DefinitionKey) -> Option<&FixtureDefinition> {
        self.definitions.iter().find(|d| &d.key() == key)
    }

    /// Definition and mode of a patched fixture.
    pub fn definition_and_mode(
        &self,
        fixture: &PatchedFixture,
    ) -> Option<(&FixtureDefinition, &ModeDef)> {
        let def = self.definition(&fixture.definition)?;
        let mode = def.mode(&fixture.mode)?;
        Some((def, mode))
    }

    pub fn next_fixture_id(&self) -> FixtureId {
        FixtureId(
            self.fixtures
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
    pub fn next_function_id(&self) -> FunctionId {
        FunctionId(
            self.functions
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
    pub fn next_group_id(&self) -> GroupId {
        GroupId(
            self.groups
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
    pub fn next_area_id(&self) -> AreaId {
        AreaId(
            self.areas
                .iter()
                .map(|a| a.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
    pub fn next_palette_id(&self) -> PaletteId {
        PaletteId(
            self.palettes
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
    pub fn next_universe_id(&self) -> UniverseId {
        UniverseId(
            self.universes
                .iter()
                .map(|f| f.id.0)
                .max()
                .map_or(1, |m| m.saturating_add(1)),
        )
    }
}
