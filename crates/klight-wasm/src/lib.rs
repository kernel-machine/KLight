//! The core's pure functions for the browser.
//!
//! The UI must never re-implement core logic: movement and matrix previews,
//! group layouts, patch checks and color conversions come from here, so a
//! preview is identical to what the engine outputs by construction.
//!
//! Each function has a plain Rust version (tested natively) and a thin
//! `wasm_bindgen` wrapper. Structured data crosses the boundary as JSON;
//! numeric series as typed arrays.

use klight_engine_core::compile::CompiledShow;
use klight_engine_core::effects::{
    head_mirrored, head_phase, head_spread, matrix_cell_look, movement_in_degrees,
    movement_on_area, movement_path_point, movement_point, Focus, MatrixMoment,
};
use klight_engine_core::preview::{movement_reach, scene_channels};
use klight_engine_core::{faders, scene_edit};
use klight_fixtures::color_sequence;
use klight_model::inspect::{self, SceneFixtureChannels, SceneLights};
use klight_model::vc::{
    fader_from_speed, speed_from_fader, widget_light, Widget, WidgetKind, WidgetLight,
};
use klight_model::{group_grid, readdress};
use klight_model::{
    ActiveFunction, AnimationControl, AreaId, ChannelRef, Color, Command, EffectOverrides,
    FixtureGroup, FixtureId, FolderId, FunctionCategory, FunctionId, FunctionKind, GroupId,
    GroupLayout, MatrixEffect, MovementEffect, Rgb8, Scene, SceneValue, Show, Target, TempoStatus,
    TimeValue, UniverseId, WidgetId,
};
use wasm_bindgen::prelude::*;

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T, String> {
    serde_json::from_str(json).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

// ---------------------------------------------------------------- show

/// Read-only view of a show (create one per show version).
#[wasm_bindgen]
pub struct ShowView {
    show: Show,
    /// Compiled once, on first use (same compilation the engine runs).
    compiled: std::cell::OnceCell<CompiledShow>,
}

impl ShowView {
    pub fn from_json(json: &str) -> Result<Self, String> {
        Ok(Self {
            show: parse(json, "show")?,
            compiled: std::cell::OnceCell::new(),
        })
    }

    fn compiled(&self) -> &CompiledShow {
        self.compiled
            .get_or_init(|| CompiledShow::build(&self.show))
    }

    pub fn scene_channels_of(&self, id: u32) -> Option<Vec<SceneFixtureChannels>> {
        scene_channels(&self.show, self.compiled(), FunctionId(id))
    }

    pub fn add_scene_values_of(&self, scene: &str, incoming: &str) -> Result<String, String> {
        let scene: Scene = parse(scene, "scene")?;
        let incoming: Vec<SceneValue> = parse(incoming, "scene values")?;
        Ok(to_json(&scene_edit::add_scene_values(
            &self.show,
            self.compiled(),
            &scene,
            &incoming,
        )))
    }

    pub fn covered_values_of(&self, scene: &str) -> Result<Vec<inspect::CoveredValue>, String> {
        let scene: Scene = parse(scene, "scene")?;
        Ok(scene_edit::covered_values(
            &self.show,
            self.compiled(),
            &scene,
        ))
    }

    pub fn remove_covered_values_of(&self, scene: &str) -> Result<String, String> {
        let scene: Scene = parse(scene, "scene")?;
        Ok(to_json(&scene_edit::remove_covered_values(
            &self.show,
            self.compiled(),
            &scene,
        )))
    }

    pub fn add_scene_members_of(&self, scene: &str, lights: &str) -> Result<String, String> {
        let scene: Scene = parse(scene, "scene")?;
        let lights: Vec<Target> = parse(lights, "lights")?;
        Ok(to_json(&scene_edit::add_scene_members(
            &self.show, &scene, &lights,
        )))
    }

    pub fn remove_scene_member_of(&self, scene: &str, light: &str) -> Result<String, String> {
        let scene: Scene = parse(scene, "scene")?;
        let light: Target = parse(light, "light")?;
        Ok(to_json(&scene_edit::remove_scene_member(
            &self.show, &scene, light,
        )))
    }

    pub fn scene_lights_of(&self, id: u32) -> Option<SceneLights> {
        let klight_model::FunctionKind::Scene(scene) = &self.show.function(FunctionId(id))?.kind
        else {
            return None;
        };
        Some(inspect::scene_lights(&self.show, scene))
    }

    pub fn chaser_times_of(&self, id: u32, bpm: f64) -> Option<inspect::ChaserTimes> {
        let klight_model::FunctionKind::Chaser(chaser) = &self.show.function(FunctionId(id))?.kind
        else {
            return None;
        };
        Some(inspect::chaser_times(chaser, bpm))
    }

    /// Ids of the functions of a type (JSON `FunctionCategory`) directly in a
    /// folder (none: the top level), in the order the FX tree lists them.
    pub fn function_ids_in_of(
        &self,
        category: &str,
        folder: Option<u32>,
    ) -> Result<Vec<u32>, String> {
        let category: FunctionCategory = parse(category, "function type")?;
        Ok(
            klight_model::tree::functions_in(&self.show, category, folder.map(FolderId))
                .into_iter()
                .map(|f| f.0)
                .collect(),
        )
    }

    /// Ids of the subfolders of a folder (none: the top level of the type), in
    /// the order the FX tree lists them.
    pub fn folder_ids_in_of(
        &self,
        category: &str,
        parent: Option<u32>,
    ) -> Result<Vec<u32>, String> {
        let category: FunctionCategory = parse(category, "function type")?;
        Ok(
            klight_model::tree::folders_in(&self.show, category, parent.map(FolderId))
                .into_iter()
                .map(|f| f.0)
                .collect(),
        )
    }

    pub fn scene_light_looks_of(&self, id: u32) -> Option<Vec<inspect::LightLook>> {
        let klight_model::FunctionKind::Scene(scene) = &self.show.function(FunctionId(id))?.kind
        else {
            return None;
        };
        Some(inspect::scene_light_looks(&self.show, scene))
    }

    pub fn cue_list_times_of(&self, id: u32, bpm: f64) -> Option<Vec<inspect::CueTime>> {
        let klight_model::FunctionKind::CueList(list) = &self.show.function(FunctionId(id))?.kind
        else {
            return None;
        };
        Some(inspect::cue_list_times(list, bpm))
    }

    pub fn update_cue_values_of(&self, values: &str, incoming: &str) -> Result<String, String> {
        let values: Vec<SceneValue> = parse(values, "cue values")?;
        let incoming: Vec<SceneValue> = parse(incoming, "values")?;
        Ok(to_json(&scene_edit::update_cue_values(
            &self.show,
            self.compiled(),
            &values,
            &incoming,
        )))
    }

    pub fn movement_reach_of(
        &self,
        effect: &str,
        focus: Focus,
    ) -> Result<inspect::MovementReach, String> {
        let effect: MovementEffect = parse(effect, "movement effect")?;
        Ok(movement_reach(&self.show, self.compiled(), &effect, focus))
    }

    pub fn switch_movement_area_of(
        &self,
        effect: &str,
        area: Option<u32>,
    ) -> Result<MovementEffect, String> {
        let effect: MovementEffect = parse(effect, "movement effect")?;
        Ok(klight_engine_core::effects::switch_movement_area(
            &self.show,
            &effect,
            area.map(AreaId),
        ))
    }

    pub fn area_is_driven_of(&self, active: &str, area: u32) -> Result<bool, String> {
        let active: Vec<ActiveFunction> = parse(active, "active functions")?;
        Ok(klight_engine_core::effects::area_is_driven(
            &self.show,
            &active,
            AreaId(area),
        ))
    }

    pub fn function_color_of(&self, id: u32) -> Option<Color> {
        inspect::function_color(&self.show, FunctionId(id))
    }

    pub fn scene_value_color_of(&self, id: u32, index: usize) -> Option<Color> {
        let f = self.show.function(FunctionId(id))?;
        let klight_model::FunctionKind::Scene(scene) = &f.kind else {
            return None;
        };
        inspect::scene_value_color(&self.show, &scene.members, scene.values.get(index)?)
    }

    pub fn group_layout_of(&self, group: u32) -> Option<GroupLayout> {
        self.show.group(GroupId(group)).map(|g| g.layout())
    }

    pub fn arranged_group_of(
        &self,
        group: &str,
        width: u16,
        height: u16,
    ) -> Result<String, String> {
        let group: FixtureGroup = parse(group, "group")?;
        group_grid::arranged(&self.show, &group, width, height)
            .map(|g| to_json(&g))
            .map_err(|e| e.to_string())
    }

    pub fn readdress_plan_of(&self, fixture: u32, address: i32) -> Result<String, String> {
        readdress::plan(&self.show, FixtureId(fixture), address)
            .map(|m| to_json(&m))
            .map_err(|e| e.to_string())
    }
}

#[wasm_bindgen]
impl ShowView {
    #[wasm_bindgen(constructor)]
    pub fn new(show_json: &str) -> Result<ShowView, JsError> {
        Self::from_json(show_json).map_err(|e| JsError::new(&e))
    }

    /// First free address (1-based) for `size` channels, or undefined.
    pub fn next_free_address(&self, universe: u32, size: u16, from: u16) -> Option<u16> {
        inspect::next_free_address(&self.show, UniverseId(universe), size, from)
    }

    /// Ids of the fixtures a span would overlap.
    pub fn overlapping(
        &self,
        universe: u32,
        address: u16,
        size: u16,
        exclude: Option<u32>,
    ) -> Vec<u32> {
        inspect::overlapping(
            &self.show,
            UniverseId(universe),
            address,
            size,
            exclude.map(FixtureId),
        )
        .into_iter()
        .map(|f| f.0)
        .collect()
    }

    /// JSON array of 512 `ChannelInfo | null`.
    pub fn channel_map(&self, universe: u32) -> String {
        to_json(&inspect::channel_map(&self.show, UniverseId(universe)))
    }

    /// JSON `FixtureInfo`, or undefined for an unknown fixture.
    pub fn fixture_info(&self, id: u32) -> Option<String> {
        let f = self.show.fixture(FixtureId(id))?;
        Some(to_json(&inspect::fixture_info(&self.show, f)))
    }

    /// JSON `ValueSupport`: which kinds of scene values some fixtures can
    /// act on (intensity, color, position, gobo, prism, zoom, strobe).
    pub fn value_support(&self, fixtures: Vec<u32>) -> String {
        let ids: Vec<FixtureId> = fixtures.into_iter().map(FixtureId).collect();
        to_json(&inspect::value_support(&self.show, &ids))
    }

    /// JSON `ColorChoices` for some fixtures: wheel colors to pick from and
    /// whether any color makes sense.
    pub fn color_choices(&self, fixtures: Vec<u32>) -> String {
        let ids: Vec<FixtureId> = fixtures.into_iter().map(FixtureId).collect();
        to_json(&inspect::color_choices(&self.show, &ids))
    }

    /// JSON `ChannelPreset[]`: the named ranges of the channel at `address`
    /// (color wheel slots, gobos, shutter modes...), empty if it has none.
    pub fn channel_presets(&self, universe: u32, address: u16) -> String {
        to_json(&inspect::channel_presets(
            &self.show,
            UniverseId(universe),
            address,
        ))
    }

    /// JSON `ChannelChoice[]`: the channels the heads of a group have, to
    /// bind channel faders to.
    pub fn channel_choices(&self, group: u32) -> String {
        to_json(&faders::channel_choices(
            &self.show,
            self.compiled(),
            GroupId(group),
        ))
    }

    /// Ids of the groups a position pad can drive (lights with pan and tilt).
    pub fn position_pad_groups(&self) -> Vec<u32> {
        faders::position_pad_groups(&self.show, self.compiled())
            .into_iter()
            .map(|g| g.0)
            .collect()
    }

    /// JSON `FixtureChannelChoice[]`: the channels of a fixture (a 16-bit
    /// channel once), to bind channel faders to.
    pub fn fixture_channel_choices(&self, fixture: u32) -> String {
        to_json(&faders::fixture_channels(
            &self.show,
            self.compiled(),
            FixtureId(fixture),
        ))
    }

    /// How many faders a bank with the JSON `FaderBankBinding` can have (0:
    /// none), as the engine will accept.
    pub fn bank_capacity(&self, binding: &str) -> u16 {
        serde_json::from_str(binding).map_or(0, |b| {
            faders::bank_capacity(&self.show, self.compiled(), &b)
        })
    }

    /// What the JSON `InputTarget` of a mapping drives and where it is on the
    /// console, in the words of the engine's warnings; empty if invalid.
    pub fn describe_input_target(&self, target: &str) -> String {
        serde_json::from_str(target).map_or_else(
            |_| String::new(),
            |t| self.show.virtual_console.describe_target(&t),
        )
    }

    /// JSON `[{control, label, level}]`: the controls of an animation widget
    /// the effect `function` has, in the order they are shown (`level`: a
    /// fader, not a button). Empty if it is not a movement or matrix effect.
    pub fn animation_controls(&self, function: u32) -> String {
        let Some(f) = self.show.function(FunctionId(function)) else {
            return "[]".into();
        };
        let list: Vec<_> = AnimationControl::ALL
            .iter()
            .filter(|c| c.applies_to(&f.kind))
            .map(|c| {
                serde_json::json!({
                    "control": c,
                    "label": c.label(),
                    "level": c.is_level(),
                })
            })
            .collect();
        to_json(&list)
    }

    /// Where the fader of an animation `control` (JSON `AnimationControl`)
    /// sits for `function` as it plays: `overrides` is the JSON
    /// `EffectOverrides` it has, if any (else `null`), `speed` its speed.
    pub fn animation_position(
        &self,
        function: u32,
        control: &str,
        overrides: &str,
        speed: f32,
    ) -> f32 {
        let Ok(control) = serde_json::from_str::<AnimationControl>(control) else {
            return 0.0;
        };
        if control == AnimationControl::Speed {
            return fader_from_speed(speed);
        }
        let o: Option<EffectOverrides> = serde_json::from_str(overrides).unwrap_or(None);
        self.show
            .function(FunctionId(function))
            .map_or(0.0, |f| control.position(&f.kind, o.as_ref()))
    }

    /// JSON `Command` that sets the animation `control` (JSON
    /// `AnimationControl`) of `function` from a fader at `v` (0..1), or
    /// the empty string for a button.
    pub fn animation_command(&self, function: u32, control: &str, v: f32) -> String {
        let id = FunctionId(function);
        let Ok(control) = serde_json::from_str::<AnimationControl>(control) else {
            return String::new();
        };
        if control == AnimationControl::Speed {
            return to_json(&Command::SetFunctionSpeed {
                id,
                speed: speed_from_fader(v),
            });
        }
        control.override_at(v).map_or_else(String::new, |value| {
            to_json(&Command::SetEffectOverride { id, value })
        })
    }

    /// JSON `{patterns: [{function, name}], selected, all, room}`: the movement patterns
    /// of the animation widget `widget`, in order, and the one its controls act
    /// on: `selected` (a function id, from the runtime state) if it is one of
    /// them, else the first, else the function the widget is bound to (as
    /// the controllers do: `Show::animation_target`). `all` is the movement
    /// patterns (what Reset clears; a pattern that is gone or not a movement
    /// is skipped) and `room` how many more patterns it takes. Empty, `null`
    /// and `0` for any other widget.
    pub fn animation_patterns(&self, widget: u32, selected: Option<u32>) -> String {
        let id = WidgetId(widget);
        let Some(w) = self.show.virtual_console.find(id) else {
            return r#"{"patterns":[],"selected":null,"all":[],"room":0}"#.into();
        };
        let all = self.show.animation_patterns(id);
        let patterns: Vec<_> = all
            .iter()
            .filter_map(|f| {
                let func = self.show.function(*f)?;
                Some(serde_json::json!({ "function": f, "name": func.name }))
            })
            .collect();
        let selection: Vec<klight_model::PatternSelection> = selected
            .map(|f| klight_model::PatternSelection {
                widget: id,
                function: FunctionId(f),
            })
            .into_iter()
            .collect();
        let chosen = self.show.animation_target(id, &selection);
        let room = if matches!(w.kind, WidgetKind::Animation) {
            klight_model::vc::MAX_PATTERNS.saturating_sub(w.patterns().len())
        } else {
            0
        };
        to_json(&serde_json::json!({
            "patterns": patterns,
            "selected": chosen,
            "all": all,
            "room": room,
        }))
    }

    /// JSON `SandboxItem[]`: everything playing the console widget `widget`
    /// acts on in a sandbox (SPEC §8.5), each movement pattern of an
    /// animation widget included. The widget is marked detached when one of
    /// them is, and *Follow live* gives them all back.
    pub fn widget_sandbox_items(&self, widget: u32) -> String {
        self.show
            .virtual_console
            .find(WidgetId(widget))
            .map_or_else(
                || "[]".into(),
                |w| to_json(&klight_engine_core::sandbox::widget_items(&self.show, w)),
            )
    }

    /// JSON `MovementEffect`: the movement `function` as it plays, with the
    /// frame of `overrides` (JSON `EffectOverrides`, or `null`), without the
    /// opening of a fan (the pad edits the width the opening multiplies);
    /// `null` if it is not a movement.
    pub fn framed_movement(&self, function: u32, overrides: &str) -> String {
        let Some(FunctionKind::MovementEffect(m)) =
            self.show.function(FunctionId(function)).map(|f| &f.kind)
        else {
            return "null".into();
        };
        let o: Option<EffectOverrides> = serde_json::from_str(overrides).unwrap_or(None);
        to_json(
            &o.and_then(|o| o.framed_frame(m))
                .unwrap_or_else(|| m.clone()),
        )
    }

    /// JSON `SceneFixtureChannels[]`: all the channels of the fixtures a
    /// scene drives, with their values; undefined if the function is not a
    /// scene.
    pub fn scene_channels(&self, id: u32) -> Option<String> {
        self.scene_channels_of(id).map(|p| to_json(&p))
    }

    /// JSON `Scene`: `scene` after adding `incoming` (JSON `SceneValue[]`).
    pub fn add_scene_values(&self, scene: &str, incoming: &str) -> Result<String, JsError> {
        self.add_scene_values_of(scene, incoming)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `CoveredValue[]`: the values of `scene` (JSON `Scene`) that later
    /// values override, as the engine resolves them.
    pub fn covered_values(&self, scene: &str) -> Result<String, JsError> {
        self.covered_values_of(scene)
            .map(|c| to_json(&c))
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `Scene`: `scene` without the values later ones override entirely.
    pub fn remove_covered_values(&self, scene: &str) -> Result<String, JsError> {
        self.remove_covered_values_of(scene)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `Scene`: `scene` with more `lights` (JSON `Target[]`).
    pub fn add_scene_members(&self, scene: &str, lights: &str) -> Result<String, JsError> {
        self.add_scene_members_of(scene, lights)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `Scene`: `scene` without one of its lights (JSON `Target`).
    pub fn remove_scene_member(&self, scene: &str, light: &str) -> Result<String, JsError> {
        self.remove_scene_member_of(scene, light)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `SceneLights`, or undefined if the function is not a scene.
    pub fn scene_lights(&self, id: u32) -> Option<String> {
        self.scene_lights_of(id).map(|l| to_json(&l))
    }

    /// JSON `ChaserTimes`: hold and fade of every step at `bpm`, as the
    /// engine plays them; undefined if the function is not a chaser.
    pub fn chaser_times(&self, id: u32, bpm: f64) -> Option<String> {
        self.chaser_times_of(id, bpm).map(|t| to_json(&t))
    }

    /// Why function `candidate` cannot be a step of the chaser `chaser` (a
    /// chaser cannot include itself, nor one that has chaser steps...), or
    /// undefined if it can (SPEC §7.5).
    pub fn chaser_step_error(&self, chaser: u32, candidate: u32) -> Option<String> {
        self.show
            .chaser_step_error(FunctionId(chaser), FunctionId(candidate))
            .map(str::to_string)
    }

    /// Ids of the functions of a type (JSON `FunctionCategory`) directly in a
    /// folder (undefined: the top level), in FX tree order.
    pub fn function_ids_in(
        &self,
        category: &str,
        folder: Option<u32>,
    ) -> Result<Vec<u32>, JsError> {
        self.function_ids_in_of(category, folder)
            .map_err(|e| JsError::new(&e))
    }

    /// Ids of the subfolders of a folder (undefined: the top level of the
    /// type), in FX tree order.
    pub fn folder_ids_in(&self, category: &str, parent: Option<u32>) -> Result<Vec<u32>, JsError> {
        self.folder_ids_in_of(category, parent)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `LightLook[]`: color and intensity the scene gives each of its
    /// fixtures; undefined if the function is not a scene.
    pub fn scene_light_looks(&self, id: u32) -> Option<String> {
        self.scene_light_looks_of(id).map(|l| to_json(&l))
    }

    /// JSON `CueTime[]`: the times of every cue at `bpm`; undefined if the
    /// function is not a cue list.
    pub fn cue_list_times(&self, id: u32, bpm: f64) -> Option<String> {
        self.cue_list_times_of(id, bpm).map(|t| to_json(&t))
    }

    /// JSON `SceneValue[]`: the values of a cue updated with `incoming`
    /// (both JSON `SceneValue[]`), as values added to a scene.
    pub fn update_cue_values(&self, values: &str, incoming: &str) -> Result<String, JsError> {
        self.update_cue_values_of(values, incoming)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `MovementReach`: the heads a movement effect (JSON
    /// `MovementEffect`, possibly not saved yet) moves, how far they go and
    /// whether its shape goes beyond. For a movement on an area, as the
    /// heads see it through the focus (0, 0, 1 is the whole area).
    pub fn movement_reach(
        &self,
        effect: &str,
        focus_x: f32,
        focus_y: f32,
        focus_zoom: f32,
    ) -> Result<String, JsError> {
        let focus = Focus {
            x: focus_x,
            y: focus_y,
            zoom: focus_zoom,
        };
        self.movement_reach_of(effect, focus)
            .map(|r| to_json(&r))
            .map_err(|e| JsError::new(&e))
    }

    /// Whether a movement written on `area` is playing, given the JSON
    /// `ActiveFunction[]` of the runtime: only then do the heads follow the
    /// focus.
    pub fn area_is_driven(&self, active: &str, area: u32) -> Result<bool, JsError> {
        self.area_is_driven_of(active, area)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `MovementEffect`: the movement (JSON) written on `area` (undefined:
    /// in degrees), keeping the shape in the same place; the policy is the
    /// core's.
    pub fn switch_movement_area(&self, effect: &str, area: Option<u32>) -> Result<String, JsError> {
        self.switch_movement_area_of(effect, area)
            .map(|m| to_json(&m))
            .map_err(|e| JsError::new(&e))
    }

    /// Linear RGB `[r, g, b]` of the color a function shows (first color its
    /// scene sets), or undefined.
    pub fn function_color(&self, id: u32) -> Option<Vec<f32>> {
        self.function_color_of(id).map(|c| vec![c.r, c.g, c.b])
    }

    /// Linear RGB of the color the `index`-th value of a scene sets, or
    /// undefined.
    pub fn scene_value_color(&self, id: u32, index: u32) -> Option<Vec<f32>> {
        self.scene_value_color_of(id, index as usize)
            .map(|c| vec![c.r, c.g, c.b])
    }

    /// JSON `GroupLayout` (the grid matrix effects use), or undefined.
    pub fn group_layout(&self, group: u32) -> Option<String> {
        self.group_layout_of(group).map(|l| to_json(&l))
    }

    /// JSON `FixtureGroup`: `group` (JSON) with its heads row by row in a
    /// `width`×`height` grid, in patch order; throws when the grid is too small.
    pub fn arranged_group(&self, group: &str, width: u16, height: u16) -> Result<String, JsError> {
        self.arranged_group_of(group, width, height)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `AddressMove[]`: what dropping a fixture with its first channel
    /// at `address` does in the patch grid (a move, or a swap with the one
    /// fixture it lands on; empty at its own address), or why it cannot.
    pub fn readdress_plan(&self, fixture: u32, address: i32) -> Result<String, JsError> {
        self.readdress_plan_of(fixture, address)
            .map_err(|e| JsError::new(&e))
    }
}

// ---------------------------------------------------------------- scene edits

fn set_scene_channel_json(
    values: &str,
    fixture: u32,
    channel: &str,
    value: Option<u8>,
) -> Result<String, String> {
    let values: Vec<SceneValue> = parse(values, "scene values")?;
    let channel: ChannelRef = parse(channel, "channel")?;
    Ok(to_json(&scene_edit::set_scene_channel(
        &values,
        FixtureId(fixture),
        channel,
        value,
    )))
}

/// JSON `SceneValue[]`: scene `values` with one channel of a fixture set by
/// hand to `value`, or released when `value` is undefined.
#[wasm_bindgen]
pub fn set_scene_channel(
    values: &str,
    fixture: u32,
    channel: &str,
    value: Option<u8>,
) -> Result<String, JsError> {
    set_scene_channel_json(values, fixture, channel, value).map_err(|e| JsError::new(&e))
}

fn resized_group_json(group: &str, width: u16, height: u16) -> Result<String, String> {
    let group: FixtureGroup = parse(group, "group")?;
    Ok(to_json(&group_grid::resized(&group, width, height)))
}

/// Why a `width`×`height` grid cannot hold `heads` heads, or undefined if it can.
#[wasm_bindgen]
pub fn grid_error(heads: u32, width: u16, height: u16) -> Option<String> {
    let heads = usize::try_from(heads).unwrap_or(usize::MAX);
    group_grid::check_grid(heads, width, height)
        .err()
        .map(|e| e.to_string())
}

/// JSON `FixtureGroup`: `group` (JSON) in a `width`×`height` grid, heads
/// keeping their cell when still inside (rows are added if it is too small).
#[wasm_bindgen]
pub fn resized_group(group: &str, width: u16, height: u16) -> Result<String, JsError> {
    resized_group_json(group, width, height).map_err(|e| JsError::new(&e))
}

// ---------------------------------------------------------------- matrix

/// The Art-Net port-address a universe is sent to when the show names none.
#[wasm_bindgen]
pub fn artnet_default_universe(universe: u32) -> u16 {
    klight_model::artnet::default_port_address(universe)
}

/// A typed Art-Net universe as the engine accepts it: the value, `-1` for
/// blank (the universe's default) or `-2` for text that is refused (not a
/// whole number in the 15-bit port-address range).
#[wasm_bindgen]
pub fn artnet_universe_from_text(text: &str) -> i32 {
    match klight_model::artnet::parse_port_address(text) {
        Ok(Some(v)) => i32::from(v),
        Ok(None) => -1,
        Err(_) => -2,
    }
}

/// A typed Open DMX refresh rate as the engine accepts it: the rate, `-1` for
/// blank (the default rate) or `-2` for text that is refused.
#[wasm_bindgen]
pub fn open_dmx_refresh_from_text(text: &str) -> i32 {
    match klight_model::patch::parse_refresh_hz(text) {
        Ok(Some(v)) => i32::from(v),
        Ok(None) => -1,
        Err(_) => -2,
    }
}

/// Highest Open DMX refresh rate in Hz.
#[wasm_bindgen]
pub fn open_dmx_max_hz() -> u16 {
    klight_model::patch::OPEN_DMX_MAX_HZ
}

/// Open DMX refresh rate in Hz of an output that does not set one.
#[wasm_bindgen]
pub fn open_dmx_default_hz() -> u16 {
    klight_model::patch::OPEN_DMX_DEFAULT_HZ
}

/// The Art-Net universe to select when a node is picked: the only one it
/// outputs, or `current` when it has several. `current` and the result are
/// `-1` for "none".
#[wasm_bindgen]
pub fn artnet_universe_for_node(node_outputs: &[u16], current: i32) -> i32 {
    let current = u16::try_from(current).ok();
    klight_model::artnet::universe_for_node(node_outputs, current).map_or(-1, i32::from)
}

/// The 3×3 rotation matrix (9 floats, by rows) of a yaw, pitch and roll in
/// degrees (SPEC §7.8). The only place the Euler angles are turned into a pose.
#[wasm_bindgen]
pub fn pose_matrix(yaw_deg: f32, pitch_deg: f32, roll_deg: f32) -> Vec<f32> {
    klight_fixtures::angles_to_matrix(yaw_deg, pitch_deg, roll_deg)
        .iter()
        .flatten()
        .copied()
        .collect()
}

/// `[yaw, pitch, roll]` in degrees of a rotation matrix (9 floats, by rows),
/// the writing closest to `previous` (three angles). Empty when the input
/// does not have the right size.
#[wasm_bindgen]
pub fn pose_angles(matrix: &[f32], previous: &[f32]) -> Vec<f32> {
    let (&[m00, m01, m02, m10, m11, m12, m20, m21, m22], &[yaw, pitch, roll]) = (matrix, previous)
    else {
        return Vec::new();
    };
    let rows = [[m00, m01, m02], [m10, m11, m12], [m20, m21, m22]];
    klight_fixtures::matrix_to_angles(&rows, [yaw, pitch, roll]).to_vec()
}

/// `count` points `[x, y, z, …]` evenly spaced from `start` to `end`
/// (3 floats each, both included): heads spread along a truss.
#[wasm_bindgen]
pub fn layout_line(count: u32, start: &[f32], end: &[f32]) -> Vec<f32> {
    let point = |v: &[f32]| {
        [
            v.first().copied().unwrap_or(0.0),
            v.get(1).copied().unwrap_or(0.0),
            v.get(2).copied().unwrap_or(0.0),
        ]
    };
    klight_fixtures::layout_line(count.min(10_000) as usize, point(start), point(end))
        .into_iter()
        .flatten()
        .collect()
}

/// Brightness (0..=1) of a linear RGB color, as a matrix that drives the
/// dimmer reads it: its brightest component.
#[wasm_bindgen]
pub fn color_level(r: f32, g: f32, b: f32) -> f32 {
    klight_engine_core::effects::color_level(klight_model::Color { r, g, b })
}

/// Where an XY pad shows a focus: `[x, y]` in 0..=1 (y bottom to top).
#[wasm_bindgen]
pub fn pad_from_focus(x: f32, y: f32, zoom: f32) -> Vec<f32> {
    let (px, py) = klight_model::pad_from_focus(x, y, zoom);
    vec![px, py]
}

/// Where a zoom knob shows a zoom (0 the whole area, 1 the smallest focus).
#[wasm_bindgen]
pub fn knob_from_zoom(zoom: f32) -> f32 {
    klight_model::knob_from_zoom(zoom)
}

/// Whether a frame on page `current` can step forward or back (the header
/// buttons are disabled when not); the rule is the engine's.
#[wasm_bindgen]
pub fn frame_can_step(pages: u16, circular: bool, current: u16, forward: bool) -> bool {
    klight_model::vc::step_page(
        current,
        klight_model::vc::PageLayout { pages, circular },
        forward,
    )
    .is_some()
}

/// Whether widgets `a` and `b` of the JSON `VirtualConsole` can never be shown
/// together (different pages of a frame that holds them both); the rule is the
/// core's.
#[wasm_bindgen]
pub fn widgets_never_shown_together(console: &str, a: u32, b: u32) -> bool {
    serde_json::from_str::<klight_model::vc::VirtualConsole>(console)
        .is_ok_and(|c| c.never_shown_together(WidgetId(a), WidgetId(b)))
}

/// Whether a key code is a modifier on its own, which is never a binding; the
/// rule is the core's.
#[wasm_bindgen]
pub fn is_modifier_key(code: &str) -> bool {
    klight_model::input_map::is_modifier_key(code)
}

/// Why the JSON `InputMessage` cannot be mapped (a key the browser or the
/// system keeps for itself), if it cannot; the rule is the core's.
#[wasm_bindgen]
pub fn input_message_refusal(message: &str) -> Option<String> {
    serde_json::from_str::<klight_model::input_map::InputMessage>(message)
        .map_or_else(|e| Some(e.to_string()), |m| m.refusal())
}

/// The device name of every keyboard binding; the core's.
#[wasm_bindgen]
pub fn keyboard_device() -> String {
    klight_model::input_map::KEYBOARD_DEVICE.to_owned()
}

/// Whether the JSON `InputMessage` (a key) is bound by one of the JSON
/// `InputMapping[]`, matched as the core matches it; false if either does not
/// parse.
#[wasm_bindgen]
pub fn key_is_bound(mappings: &str, message: &str) -> bool {
    let Ok(mappings) = serde_json::from_str::<Vec<klight_model::input_map::InputMapping>>(mappings)
    else {
        return false;
    };
    serde_json::from_str::<klight_model::input_map::InputMessage>(message)
        .is_ok_and(|m| klight_model::input_map::key_is_bound(&mappings, &m))
}

/// `[left, right, bottom, top]`: the degrees at which a head calibrated as the
/// JSON `AreaCalibration` points at each edge of its area.
#[wasm_bindgen]
pub fn calibration_edges(calibration: &str) -> Option<Vec<f32>> {
    use klight_model::AreaEdge::{Bottom, Left, Right, Top};
    let cal: klight_model::AreaCalibration = serde_json::from_str(calibration).ok()?;
    Some(
        [Left, Right, Bottom, Top]
            .iter()
            .map(|e| cal.edge_value(*e))
            .collect(),
    )
}

/// JSON `AreaCalibration` once a head is aimed at `edge` (`Left`, `Right`,
/// `Bottom`, `Top`) at `value` degrees, the opposite edge staying where it
/// was; undefined if the edge is unknown.
#[wasm_bindgen]
pub fn calibration_with_edge(calibration: &str, edge: &str, value: f32) -> Option<String> {
    let cal: klight_model::AreaCalibration = serde_json::from_str(calibration).ok()?;
    let edge: klight_model::AreaEdge = serde_json::from_str(&format!("\"{edge}\"")).ok()?;
    Some(to_json(&klight_model::AreaCalibration::with_edge(
        Some(cal),
        edge,
        value,
        None,
    )))
}

/// JSON `AreaCalibration` with its whole width (`pan`) or height set to
/// `width` degrees, keeping the direction of the axis; undefined if the width
/// is not valid. The rule is the core's.
#[wasm_bindgen]
pub fn calibration_with_width(calibration: &str, pan: bool, width: f32) -> Option<String> {
    let cal: klight_model::AreaCalibration = serde_json::from_str(calibration).ok()?;
    cal.with_width(pan, width).map(|c| to_json(&c))
}

// ---------------------------------------------------------------- cue lists

/// As a JavaScript number with the same digits as the cue number (an `f32`
/// widened as it is would read 1.100000023841858 instead of 1.1).
fn insert_cue_number_json(cues: &str, at: u32) -> Result<f64, String> {
    let cues: Vec<klight_model::Cue> = parse(cues, "cues")?;
    let n = inspect::insert_cue_number(&cues, at as usize);
    n.to_string()
        .parse::<f64>()
        .map_err(|e| format!("cue number {n}: {e}"))
}

/// The number for a cue inserted at `at` in `cues` (JSON `Cue[]`): the
/// roundest number between its neighbours.
#[wasm_bindgen]
pub fn insert_cue_number(cues: &str, at: u32) -> Result<f64, JsError> {
    insert_cue_number_json(cues, at).map_err(|e| JsError::new(&e))
}

// ---------------------------------------------------------------- movement

#[wasm_bindgen]
pub struct MovementView {
    effect: MovementEffect,
}

impl MovementView {
    pub fn from_json(json: &str) -> Result<Self, String> {
        Ok(Self {
            effect: parse(json, "movement effect")?,
        })
    }

    /// `samples + 1` points of the whole shape, mirrored left to right or
    /// not: [pan0, tilt0, pan1, tilt1, ...].
    pub fn path_points(&self, samples: u32, mirrored: bool) -> Vec<f32> {
        let n = samples.max(1);
        (0..=n)
            .flat_map(|k| {
                let (p, t) = movement_path_point(&self.effect, k as f32 / n as f32, mirrored);
                [p, t]
            })
            .collect()
    }

    /// The points `[x0, y0, x1, y1, ...]` of an area (-1..1) as the focus
    /// at `(x, y)` with `zoom` sees them.
    pub fn focus_points(points: &[f32], x: f32, y: f32, zoom: f32) -> Vec<f32> {
        let focus = Focus { x, y, zoom };
        points
            .chunks_exact(2)
            .flat_map(|p| match p {
                [px, py] => {
                    let (fx, fy) = focus.apply((*px, *py));
                    [fx, fy]
                }
                _ => [0.0, 0.0],
            })
            .collect()
    }

    /// JSON `MovementEffect` of this movement (in degrees) written on `area`
    /// as seen by a head calibrated as `calibration` (JSON
    /// `AreaCalibration`): the same shape in the same place.
    pub fn on_area_json(&self, area: u32, calibration: &str) -> Result<String, String> {
        let cal: klight_model::AreaCalibration = parse(calibration, "calibration")?;
        Ok(to_json(&movement_on_area(
            &self.effect,
            klight_model::AreaId(area),
            &cal,
        )))
    }

    /// JSON `MovementEffect` of this movement (on an area) written in
    /// degrees for a head calibrated as `calibration`.
    pub fn in_degrees_json(&self, calibration: &str) -> Result<String, String> {
        let cal: klight_model::AreaCalibration = parse(calibration, "calibration")?;
        Ok(to_json(&movement_in_degrees(&self.effect, &cal)))
    }

    /// Position of each of `heads` heads (the group's members, in order) at
    /// cycle position `turns`, counted from the start (a single shot stops
    /// at the end of its first cycle, as it does on the lights).
    pub fn head_points(&self, turns: f64, heads: u32) -> Vec<f32> {
        let e = &self.effect;
        let n = heads.max(1) as usize;
        (0..n)
            .flat_map(|i| {
                let (p, t) = movement_point(
                    e,
                    turns,
                    head_phase(e.phase_spread, i, n),
                    head_mirrored(e, i, n),
                    head_spread(i, n),
                );
                [p, t]
            })
            .collect()
    }
}

#[wasm_bindgen]
impl MovementView {
    #[wasm_bindgen(constructor)]
    pub fn new(effect_json: &str) -> Result<MovementView, JsError> {
        Self::from_json(effect_json).map_err(|e| JsError::new(&e))
    }

    pub fn path(&self, samples: u32, mirrored: bool) -> Vec<f32> {
        self.path_points(samples, mirrored)
    }

    pub fn heads(&self, turns: f64, heads: u32) -> Vec<f32> {
        self.head_points(turns, heads)
    }

    /// The points of an area as the focus sees them (see `focus_points`).
    pub fn focused(&self, points: Vec<f32>, x: f32, y: f32, zoom: f32) -> Vec<f32> {
        Self::focus_points(&points, x, y, zoom)
    }

    /// JSON `MovementEffect` written on `area` for a head calibrated as the
    /// JSON `AreaCalibration`.
    pub fn on_area(&self, area: u32, calibration: &str) -> Result<String, JsError> {
        self.on_area_json(area, calibration)
            .map_err(|e| JsError::new(&e))
    }

    /// JSON `MovementEffect` in degrees for a head calibrated as the JSON
    /// `AreaCalibration`.
    pub fn in_degrees(&self, calibration: &str) -> Result<String, JsError> {
        self.in_degrees_json(calibration)
            .map_err(|e| JsError::new(&e))
    }
}

// ---------------------------------------------------------------- matrix

#[wasm_bindgen]
pub struct MatrixView {
    effect: MatrixEffect,
    layout: GroupLayout,
}

impl MatrixView {
    pub fn from_json(effect_json: &str, layout_json: &str) -> Result<Self, String> {
        Ok(Self {
            effect: parse(effect_json, "matrix effect")?,
            layout: parse(layout_json, "group layout")?,
        })
    }

    /// Linear RGB of each cell (layout order) at cycle position `turns`,
    /// counted from the start: [r0, g0, b0, r1, ...] (a single shot stops at
    /// the end of its first cycle, as it does on the lights).
    pub fn cell_colors(&self, turns: f64) -> Vec<f32> {
        let e = &self.effect;
        let at = MatrixMoment::new(e, turns, self.layout.width, self.layout.height);
        self.layout
            .positions
            .iter()
            .flat_map(|p| {
                let c = matrix_cell_look(e, self.layout.width, self.layout.height, p.x, p.y, at);
                [c.r, c.g, c.b]
            })
            .collect()
    }
}

#[wasm_bindgen]
impl MatrixView {
    #[wasm_bindgen(constructor)]
    pub fn new(effect_json: &str, layout_json: &str) -> Result<MatrixView, JsError> {
        Self::from_json(effect_json, layout_json).map_err(|e| JsError::new(&e))
    }

    pub fn colors(&self, turns: f64) -> Vec<f32> {
        self.cell_colors(turns)
    }

    /// Steps in one cycle of the effect on this grid (the cycle lasts that
    /// many times its time per step).
    pub fn steps(&self) -> u32 {
        let e = &self.effect;
        e.algorithm
            .steps(e.axis, self.layout.width, self.layout.height)
    }
}

// ---------------------------------------------------------------- stage

/// What the stage panel draws (SPEC §7.8): the heads placed on the plan and,
/// from the DMX frames, how each one looks now. Create one per show version;
/// call `set_frame` for each frame that arrives, then `decode`.
#[wasm_bindgen]
pub struct StageView {
    decoder: klight_fixtures::StageDecoder,
    looks: Vec<f32>,
}

impl StageView {
    pub fn from_json(show_json: &str) -> Result<Self, String> {
        let show: Show = parse(show_json, "show")?;
        Ok(Self {
            decoder: klight_fixtures::StageDecoder::build(&show),
            looks: Vec::new(),
        })
    }

    fn heads_json(&self) -> String {
        let heads: Vec<serde_json::Value> = self
            .decoder
            .heads()
            .iter()
            .map(|h| {
                serde_json::json!({
                    "fixture": h.fixture.0,
                    "name": h.name,
                    "kind": h.kind,
                    "head": h.head,
                    "heads": h.heads,
                    "universe": h.universe.0,
                    "x_m": h.x_m,
                    "y_m": h.y_m,
                    "height_m": h.height_m,
                    "rotation_deg": h.rotation_deg,
                    "mount": h.mount,
                    "pitch_deg": h.pitch_deg,
                    "roll_deg": h.roll_deg,
                    "cell_offset_space_m": h.cell_offset_m,
                    "moving": h.moving,
                    "model": {
                        "scale": h.model_scale,
                        "pivot_m": klight_fixtures::HEAD_PIVOT_M,
                        "lens_m": klight_fixtures::HEAD_LENS_M,
                    },
                    "pose": {
                        "position": h.pose.position,
                        "rotation": h.pose.rotation,
                        "body_m": h.pose.body_m,
                    },
                    "forward_on_plan": h.pose.forward_on_plan(),
                    "cell_offset_m": h.pose.cell_offset_on_plan(h.head, h.heads),
                })
            })
            .collect();
        to_json(&heads)
    }
}

#[wasm_bindgen]
impl StageView {
    #[wasm_bindgen(constructor)]
    pub fn new(show_json: &str) -> Result<StageView, JsError> {
        Self::from_json(show_json).map_err(|e| JsError::new(&e))
    }

    /// JSON array, one entry per head drawn (see `StageHead`).
    pub fn heads(&self) -> String {
        self.heads_json()
    }

    /// The universes whose frames are needed.
    pub fn universes(&self) -> Vec<u32> {
        self.decoder.universes().iter().map(|u| u.0).collect()
    }

    /// Names of the floats per head returned by `looks`, in order.
    pub fn look_fields() -> Vec<String> {
        klight_fixtures::stage::LOOK_FIELDS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    pub fn set_frame(&mut self, universe: u32, data: &[u8]) {
        self.decoder.set_frame(UniverseId(universe), data);
    }

    pub fn decode(&mut self) {
        self.decoder.decode();
    }

    /// `[pan, tilt]` in degrees from the center that make head `head` (its
    /// index in `heads()`) point at `[x, y, z]` metres, from where it is now.
    /// Empty when it cannot be aimed there. The only place this is computed.
    pub fn aim(&self, head: u32, x: f32, y: f32, z: f32) -> Vec<f32> {
        usize::try_from(head)
            .ok()
            .and_then(|h| self.decoder.aim(h, [x, y, z]))
            .map_or_else(Vec::new, |(pan, tilt)| vec![pan, tilt])
    }

    /// One flat run of `look_fields().len()` floats per head, in the order of
    /// `heads()`. Absent angles are NaN.
    pub fn looks(&mut self) -> Vec<f32> {
        self.decoder.write_looks(&mut self.looks);
        self.looks.clone()
    }
}

// ---------------------------------------------------------------- colors

/// Linear RGB → `#rrggbb` (sRGB).
#[wasm_bindgen]
pub fn linear_to_hex(r: f32, g: f32, b: f32) -> String {
    let c = Color::new(r, g, b).to_srgb8();
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// `#rrggbb` (sRGB) → linear RGB `[r, g, b]` (black if malformed).
#[wasm_bindgen]
pub fn hex_to_linear(hex: &str) -> Vec<f32> {
    let c = Color::from_srgb8(Rgb8::parse_hex(hex).unwrap_or_default());
    vec![c.r, c.g, c.b]
}

/// Beat lamp at musical position `beat`: bit 0 = lit, bit 1 = first beat of a
/// bar. The engine uses the same function for controller LEDs.
#[wasm_bindgen]
pub fn beat_flash_bits(beat: f64, bpm: f64, beats_per_bar: u8) -> u8 {
    let f = klight_model::beat_flash(beat, bpm, beats_per_bar);
    u8::from(f.on) | (u8::from(f.down) << 1)
}

fn widget_light_json(
    widget: &str,
    blackout: bool,
    active: &str,
    palettes: &str,
    tempo: &str,
) -> Result<WidgetLight, String> {
    let widget: Widget = parse(widget, "widget")?;
    let active: Vec<ActiveFunction> = parse(active, "active functions")?;
    let palettes: Vec<WidgetId> = parse(palettes, "applied palettes")?;
    let tempo: TempoStatus = parse(tempo, "tempo")?;
    Ok(widget_light(&widget, blackout, &active, &palettes, &tempo))
}

/// The speed factor a speed fader at `v` (0..1) sets, as the engine reads it.
#[wasm_bindgen]
pub fn speed_at_fader(v: f32) -> f32 {
    speed_from_fader(v)
}

/// Where a speed fader sits for a function running at `speed`.
#[wasm_bindgen]
pub fn fader_at_speed(speed: f32) -> f32 {
    fader_from_speed(speed)
}

/// Whether a widget is lit: 0 = off, 1 = on, 2 = paused. `widget` is a JSON
/// `Widget`, `active` a JSON `ActiveFunction[]`, `palettes` the JSON ids of
/// the applied palette buttons, `tempo` a JSON `TempoStatus`. The engine uses the same function for
/// controller LEDs.
#[wasm_bindgen]
pub fn widget_light_code(
    widget: &str,
    blackout: bool,
    active: &str,
    palettes: &str,
    tempo: &str,
) -> Result<u8, JsError> {
    let light = widget_light_json(widget, blackout, active, palettes, tempo)
        .map_err(|e| JsError::new(&e))?;
    Ok(match light {
        WidgetLight::Off => 0,
        WidgetLight::On => 1,
        WidgetLight::Paused => 2,
    })
}

fn sync_state_json(tempo: &str) -> Result<String, String> {
    let tempo: TempoStatus = parse(tempo, "tempo")?;
    Ok(to_json(&tempo.sync_state()))
}

/// JSON `SyncState`: what the chosen tempo source of a JSON `TempoStatus` is
/// doing.
#[wasm_bindgen]
pub fn sync_state(tempo: &str) -> Result<String, JsError> {
    sync_state_json(tempo).map_err(|e| JsError::new(&e))
}

fn widget_uses_function_json(kind: &str, area: Option<u32>) -> Result<bool, String> {
    let kind: WidgetKind = parse(kind, "widget kind")?;
    Ok(kind.uses_function(area.map(AreaId)))
}

/// Whether a widget of `kind` (JSON `WidgetKind`), moving `area` or not, uses
/// a function, and so is offered one.
#[wasm_bindgen]
pub fn widget_uses_function(kind: &str, area: Option<u32>) -> Result<bool, JsError> {
    widget_uses_function_json(kind, area).map_err(|e| JsError::new(&e))
}

fn widget_is_position_pad_json(widget: &str) -> Result<bool, String> {
    let widget: klight_model::vc::Widget = parse(widget, "widget")?;
    Ok(widget.is_position_pad())
}

/// Whether the widget (JSON `Widget`) is a position pad: an XY pad that sets
/// the pan and tilt of a group by hand, holding them like a channel fader.
#[wasm_bindgen]
pub fn widget_is_position_pad(widget: &str) -> Result<bool, JsError> {
    widget_is_position_pad_json(widget).map_err(|e| JsError::new(&e))
}

/// JSON `FunctionCategory[]`: the types of function a chaser step can play.
#[wasm_bindgen]
pub fn chaser_step_types() -> String {
    to_json(&FunctionCategory::CHASER_STEPS)
}

/// JSON `FunctionCategory[]`: the types of function a collection can play.
#[wasm_bindgen]
pub fn collection_member_types() -> String {
    to_json(&FunctionCategory::COLLECTION_MEMBERS)
}

/// The beat lengths offered for chaser steps and fades and matrix steps.
#[wasm_bindgen]
pub fn beat_choices() -> Vec<f32> {
    TimeValue::BEAT_CHOICES.to_vec()
}

/// The beat lengths offered for the cycle of a movement effect.
#[wasm_bindgen]
pub fn movement_beat_choices() -> Vec<f32> {
    TimeValue::MOVEMENT_BEAT_CHOICES.to_vec()
}

/// Most colors `color_sequence` can return.
#[wasm_bindgen]
pub fn max_sequence_colors() -> u32 {
    u32::try_from(color_sequence::MAX_SEQUENCE_COLORS).unwrap_or(u32::MAX)
}

/// JSON `{ name, color }[]`: `n` bright, mutually distinct, named colors
/// (linear RGB), in color-wheel order from red.
#[wasm_bindgen]
pub fn color_sequence_json(n: u32) -> String {
    #[derive(serde::Serialize)]
    struct Named {
        name: &'static str,
        color: Color,
    }
    let colors: Vec<Named> = color_sequence::color_sequence(n as usize)
        .into_iter()
        .map(|c| Named {
            name: c.name,
            color: c.color,
        })
        .collect();
    to_json(&colors)
}

// ------------------------------------------------------- fixture editor

/// Issues of a definition (JSON `FixtureDefinition` → JSON `DefinitionIssue[]`).
pub fn check_definition_json(definition: &str) -> Result<String, String> {
    let def: klight_model::FixtureDefinition = parse(definition, "fixture definition")?;
    Ok(to_json(&klight_fixtures::check_definition(&def)))
}

/// JSON `DefinitionIssue[]` of a JSON `FixtureDefinition`: errors refuse the
/// save, warnings allow it (SPEC §7.3).
#[wasm_bindgen]
pub fn check_definition(definition: &str) -> Result<String, JsError> {
    check_definition_json(definition).map_err(|e| JsError::new(&e))
}

/// Reads the text of a `.qxf` file into a JSON `FixtureDefinition`.
#[wasm_bindgen]
pub fn parse_qxf_definition(text: &str) -> Result<String, JsError> {
    klight_fixtures::parse_qxf(text)
        .map(|d| to_json(&d))
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Writes a JSON `FixtureDefinition` as the text of a `.qxf` file.
#[wasm_bindgen]
pub fn definition_to_qxf(definition: &str) -> Result<String, JsError> {
    let def: klight_model::FixtureDefinition =
        parse(definition, "fixture definition").map_err(|e| JsError::new(&e))?;
    Ok(klight_fixtures::write_qxf(&def))
}

/// The id a user definition is saved under, or `undefined` when the
/// manufacturer and model leave nothing usable.
#[wasm_bindgen]
pub fn user_definition_id(manufacturer: &str, model: &str) -> Option<String> {
    klight_fixtures::user_definition_id(manufacturer, model)
}

/// JSON `CapabilityPreset[]` for a JSON `Attribute`.
#[wasm_bindgen]
pub fn capability_presets(attribute: &str) -> Result<String, JsError> {
    let attribute: klight_model::Attribute =
        parse(attribute, "attribute").map_err(|e| JsError::new(&e))?;
    Ok(to_json(&klight_fixtures::capability_presets(attribute)))
}

/// Result of an editing helper: the new definition and, when it adds a
/// channel, the index of the first new one.
#[derive(serde::Serialize)]
struct Edited {
    definition: klight_model::FixtureDefinition,
    channel: u16,
}

/// Adds the fine channel of `channel` (`mode` < 0: to no mode).
pub fn add_fine_channel_json(definition: &str, channel: u16, mode: i32) -> Result<String, String> {
    let mut def: klight_model::FixtureDefinition = parse(definition, "fixture definition")?;
    let mode = usize::try_from(mode).ok();
    let index =
        klight_fixtures::add_fine_channel(&mut def, channel, mode).map_err(|e| e.to_string())?;
    Ok(to_json(&Edited {
        definition: def,
        channel: index,
    }))
}

/// JSON `{ definition, channel }`: the definition with the fine channel of
/// `channel` added (to `mode`, right after it; `mode` < 0 adds it to none).
#[wasm_bindgen]
pub fn add_fine_channel(definition: &str, channel: u16, mode: i32) -> Result<String, JsError> {
    add_fine_channel_json(definition, channel, mode).map_err(|e| JsError::new(&e))
}

pub fn repeat_channels_as_heads_json(
    definition: &str,
    mode: u32,
    group: &str,
    copies: u16,
) -> Result<String, String> {
    let mut def: klight_model::FixtureDefinition = parse(definition, "fixture definition")?;
    let group: Vec<u16> = parse(group, "channel group")?;
    klight_fixtures::repeat_channels_as_heads(
        &mut def,
        usize::try_from(mode).unwrap_or(usize::MAX),
        &group,
        copies,
    )
    .map_err(|e| e.to_string())?;
    Ok(to_json(&def))
}

/// JSON `FixtureDefinition` with `group` (JSON `number[]` of channel indices)
/// repeated `copies` times as heads of `mode` (pixel bars).
#[wasm_bindgen]
pub fn repeat_channels_as_heads(
    definition: &str,
    mode: u32,
    group: &str,
    copies: u16,
) -> Result<String, JsError> {
    repeat_channels_as_heads_json(definition, mode, group, copies).map_err(|e| JsError::new(&e))
}

pub fn edit_json(
    definition: &str,
    edit: impl FnOnce(&mut klight_model::FixtureDefinition) -> Result<(), klight_fixtures::EditError>,
) -> Result<String, String> {
    let mut def: klight_model::FixtureDefinition = parse(definition, "fixture definition")?;
    edit(&mut def).map_err(|e| e.to_string())?;
    Ok(to_json(&def))
}

/// The definition without `channel` (modes and heads follow).
#[wasm_bindgen]
pub fn remove_definition_channel(definition: &str, channel: u16) -> Result<String, JsError> {
    edit_json(definition, |d| klight_fixtures::remove_channel(d, channel))
        .map_err(|e| JsError::new(&e))
}

/// The definition with the channel at `pos` taken out of `mode`.
#[wasm_bindgen]
pub fn remove_mode_channel(definition: &str, mode: u32, pos: u32) -> Result<String, JsError> {
    edit_json(definition, |d| {
        klight_fixtures::remove_mode_channel(d, mode as usize, pos as usize)
    })
    .map_err(|e| JsError::new(&e))
}

/// The definition with the channel at `from` moved to `to` in `mode`.
#[wasm_bindgen]
pub fn move_mode_channel(
    definition: &str,
    mode: u32,
    from: u32,
    to: u32,
) -> Result<String, JsError> {
    edit_json(definition, |d| {
        klight_fixtures::move_mode_channel(d, mode as usize, from as usize, to as usize)
    })
    .map_err(|e| JsError::new(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_grid_helpers_cross_the_boundary_as_json() {
        let view = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        let group = r#"{"id":1,"name":"g","grid_width":3,"grid_height":1,"members":[
            {"fixture":1,"head":0,"grid":{"x":0,"y":0}},
            {"fixture":2,"head":0,"grid":{"x":1,"y":0}},
            {"fixture":3,"head":0,"grid":{"x":2,"y":0}}]}"#;
        let err = view.arranged_group_of(group, 1, 2).unwrap_err();
        assert!(err.contains("1×2"), "{err}");
        let arranged: FixtureGroup =
            serde_json::from_str(&view.arranged_group_of(group, 3, 1).unwrap()).unwrap();
        assert_eq!(arranged.grid_width, 3);
        let resized: FixtureGroup =
            serde_json::from_str(&resized_group_json(group, 2, 1).unwrap()).unwrap();
        assert_eq!((resized.grid_width, resized.grid_height), (2, 2));
        assert!(view.arranged_group_of("nope", 1, 1).is_err());
        assert!(grid_error(3, 1, 2).is_some_and(|e| e.contains("1×2")));
        assert_eq!(grid_error(3, 3, 1), None);
    }

    #[test]
    fn the_stage_view_lists_placed_heads_and_decodes_their_frames() {
        let show = Show::new("t");
        let json = serde_json::to_string(&show).unwrap();
        let mut view = StageView::from_json(&json).unwrap();
        assert_eq!(view.heads(), "[]");
        assert!(view.universes().is_empty());
        view.set_frame(1, &[255; 512]);
        view.decode();
        assert!(view.looks().is_empty());
        assert_eq!(
            StageView::look_fields().len(),
            klight_fixtures::stage::LOOK_FIELDS.len()
        );
        assert!(StageView::from_json("nope").is_err());
    }

    #[test]
    fn pose_angles_refuses_inputs_of_the_wrong_size() {
        let m = pose_matrix(30.0, 20.0, -10.0);
        let back = pose_angles(&m, &[0.0; 3]);
        assert_eq!(back.len(), 3);
        assert!((back[0] - 30.0).abs() < 1e-3 && (back[1] - 20.0).abs() < 1e-3);
        // A 4×4 matrix, or too many previous angles, give nothing.
        assert!(pose_angles(&[0.0; 16], &[0.0; 3]).is_empty());
        assert!(pose_angles(&m, &[0.0; 4]).is_empty());
        assert!(pose_angles(&m[..8], &[0.0; 3]).is_empty());
    }

    #[test]
    fn beat_flash_bits_match_the_core() {
        assert_eq!(beat_flash_bits(8.0, 120.0, 4), 0b11);
        assert_eq!(beat_flash_bits(9.0, 120.0, 4), 0b01);
        assert_eq!(beat_flash_bits(9.5, 120.0, 4), 0);
    }

    #[test]
    fn widget_light_json_shape() {
        let button = |function: u32| {
            format!(
                r#"{{"id":1,"kind":{{"type":"button","action":"Toggle"}},"props":{{"x":0,"y":0,"width":100,"height":70,"label":"B","color":null}},"function":{function}}}"#
            )
        };
        let tempo = r#"{"bpm":120,"source":"Internal","freewheel":false,"beats_per_bar":4}"#;
        let active = r#"[{"id":10,"level":1,"position":0,"paused":false,"playing":[1]}]"#;
        assert_eq!(
            widget_light_json(&button(1), false, active, "[]", tempo),
            Ok(WidgetLight::On)
        );
        assert_eq!(
            widget_light_json(&button(2), false, active, "[]", tempo),
            Ok(WidgetLight::Off)
        );
        let palette = r#"{"id":5,"kind":{"type":"button","action":"Palette"},"props":{"x":0,"y":0,"width":100,"height":70,"label":"P","color":null},"function":null}"#;
        assert_eq!(
            widget_light_json(palette, false, "[]", "[5]", tempo),
            Ok(WidgetLight::On)
        );
        assert!(widget_light_json("{", false, "[]", "[]", tempo).is_err());
        assert!(widget_light_json(palette, false, "[]", "{", tempo).is_err());
        assert!(widget_light_json(palette, false, "[]", "[]", "{").is_err());
    }

    #[test]
    fn sync_state_matches_the_core() {
        let held = r#"{"bpm":120,"source":"Tap","freewheel":false,"beats_per_bar":4,"sync":"Link","held":true}"#;
        assert_eq!(sync_state_json(held), Ok(r#""Suspended""#.to_owned()));
        assert!(sync_state_json("{").is_err());
    }

    #[test]
    fn widget_sandbox_items_shape() {
        use klight_model::vc::{ButtonAction, SliderMode, VirtualConsole, Widget, WidgetProps};
        let widget = |id: u32, kind: WidgetKind, function: Option<u32>| Widget {
            id: WidgetId(id),
            kind,
            props: WidgetProps::default(),
            function: function.map(FunctionId),
            children: Vec::new(),
        };
        let mut show = Show::new("t");
        show.virtual_console = VirtualConsole {
            widgets: vec![
                widget(
                    4,
                    WidgetKind::Slider {
                        mode: SliderMode::Channel,
                    },
                    None,
                ),
                widget(
                    5,
                    WidgetKind::Button {
                        action: ButtonAction::Toggle,
                    },
                    Some(7),
                ),
                widget(
                    6,
                    WidgetKind::Button {
                        action: ButtonAction::Blackout,
                    },
                    None,
                ),
            ],
        };
        let view = ShowView::from_json(&to_json(&show)).unwrap();
        assert_eq!(
            view.widget_sandbox_items(4),
            r#"[{"type":"fader","widget":4}]"#
        );
        assert_eq!(
            view.widget_sandbox_items(5),
            r#"[{"type":"function","id":7}]"#
        );
        assert_eq!(view.widget_sandbox_items(6), "[]");
        assert_eq!(view.widget_sandbox_items(99), "[]");
    }

    #[test]
    fn widget_is_position_pad_json_shape() {
        use klight_model::vc::{Widget, WidgetProps};
        let pad = |group: Option<u32>, area: Option<u32>| {
            to_json(&Widget {
                id: WidgetId(1),
                kind: WidgetKind::XyPad,
                props: WidgetProps {
                    group: group.map(GroupId),
                    area: area.map(AreaId),
                    ..WidgetProps::default()
                },
                function: None,
                children: Vec::new(),
            })
        };
        assert_eq!(widget_is_position_pad_json(&pad(Some(2), None)), Ok(true));
        assert_eq!(widget_is_position_pad_json(&pad(None, Some(1))), Ok(false));
        assert_eq!(widget_is_position_pad_json(&pad(None, None)), Ok(false));
        assert!(widget_is_position_pad_json("{").is_err());
        let view = ShowView::from_json(&to_json(&Show::new("t"))).unwrap();
        assert!(view.position_pad_groups().is_empty());
    }

    #[test]
    fn widget_uses_function_json_shape() {
        let knob = r#"{"type":"knob"}"#;
        assert_eq!(widget_uses_function_json(knob, None), Ok(true));
        assert_eq!(widget_uses_function_json(knob, Some(1)), Ok(false));
        let blackout = r#"{"type":"button","action":"Blackout"}"#;
        assert_eq!(widget_uses_function_json(blackout, None), Ok(false));
        assert!(widget_uses_function_json("{", None).is_err());
    }

    #[test]
    fn tree_order_comes_from_the_core() {
        let show = r#"{"schema_version":5,"name":"t","functions":[
            {"id":1,"name":"Scene 10","kind":{"type":"scene","values":[]}},
            {"id":2,"name":"Scene 2","kind":{"type":"scene","values":[]}}],
            "function_folders":[{"id":4,"category":"scene","name":"B"},
            {"id":3,"category":"scene","name":"a"}]}"#;
        let v = ShowView::from_json(show).unwrap();
        assert_eq!(v.function_ids_in_of("\"scene\"", None).unwrap(), vec![2, 1]);
        assert_eq!(v.folder_ids_in_of("\"scene\"", None).unwrap(), vec![3, 4]);
        assert!(v.function_ids_in_of("\"chaser\"", None).unwrap().is_empty());
        assert!(v.function_ids_in_of("nope", None).is_err());
    }

    #[test]
    fn chaser_step_types_json_shape() {
        assert_eq!(
            chaser_step_types(),
            r#"["scene","movement_effect","matrix_effect","collection","chaser"]"#
        );
    }

    #[test]
    fn collection_member_types_json_shape() {
        assert_eq!(
            collection_member_types(),
            r#"["scene","movement_effect","matrix_effect"]"#
        );
    }

    #[test]
    fn color_sequence_json_shape() {
        let v: serde_json::Value = serde_json::from_str(&color_sequence_json(3)).unwrap();
        let names: Vec<&str> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Red", "Green", "Blue"]);
        assert!(max_sequence_colors() >= 3);
    }

    #[test]
    fn fader_bank_choices_come_from_the_core() {
        let show = serde_json::to_string(&Show::new("t")).unwrap();
        let view = ShowView::from_json(&show).unwrap();
        assert_eq!(view.channel_choices(1), "[]");
        assert_eq!(view.fixture_channel_choices(1), "[]");
        assert_eq!(view.bank_capacity(r#"{"type":"none"}"#), 64);
        assert_eq!(view.bank_capacity("{"), 0);
    }

    #[test]
    fn animation_controls_follow_the_effect() {
        use klight_model::function::{Direction, RunMode};
        use klight_model::*;
        let mut show = Show::new("t");
        show.functions.push(Function {
            id: FunctionId(7),
            folder: None,
            name: "chase".into(),
            kind: FunctionKind::MatrixEffect(MatrixEffect {
                group: GroupId(1),
                algorithm: MatrixAlgorithm::Chase {
                    color: Color::RED,
                    background: Color::BLACK,
                    width: 4,
                    tail: 0,
                },
                step: TimeValue::Ms(1000),
                direction: Direction::Forward,
                axis: MatrixAxis::Horizontal,
                controls: MatrixControls::Color,
                run_mode: RunMode::Loop,
                fade_in: TimeValue::ZERO,
                fade_out: TimeValue::ZERO,
            }),
        });
        let view = ShowView::from_json(&serde_json::to_string(&show).unwrap()).unwrap();
        let controls: Vec<serde_json::Value> =
            serde_json::from_str(&view.animation_controls(7)).unwrap();
        let names: Vec<_> = controls
            .iter()
            .map(|c| c["control"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            ["start_stop", "reset", "speed", "chase_width", "level"]
        );
        assert_eq!(view.animation_controls(99), "[]");
        // The saved width of 4 is at 3/15; speed 1 is in the middle.
        let at = |c: &str, o: &str, speed| view.animation_position(7, c, o, speed);
        assert!((at("\"chase_width\"", "null", 1.0) - 0.2).abs() < 1e-6);
        assert!((at("\"speed\"", "null", 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(at("\"level\"", r#"{"function":7,"level":0.25}"#, 1.0), 0.25);
        let cmd = view.animation_command(7, "\"level\"", 0.5);
        assert_eq!(
            cmd,
            r#"{"type":"set_effect_override","id":7,"value":{"field":"level","value":0.5}}"#
        );
        assert!(view.animation_command(7, "\"reset\"", 0.5).is_empty());
        assert!(view.animation_command(7, "nonsense", 0.5).is_empty());
    }

    #[test]
    fn colors_roundtrip() {
        for hex in ["#ff0000", "#123456", "#808080", "#ffffff", "#000000"] {
            let c = hex_to_linear(hex);
            assert_eq!(linear_to_hex(c[0], c[1], c[2]), hex);
        }
    }

    #[test]
    fn movement_matches_engine_shape() {
        let v = MovementView::from_json(
            r#"{"group":1,"shape":{"type":"circle"},"center_pan":10,"center_tilt":-5,"width":60,"height":20,"period":{"ms":1000},"phase_spread":180,"direction":"Forward"}"#,
        )
        .unwrap();
        let heads = v.head_points(0.0, 2);
        assert_eq!(&heads[..2], &[40.0, -5.0]);
        assert!((heads[2] - 10.0).abs() < 1e-4 && (heads[3] - 5.0).abs() < 1e-4);
        assert_eq!(v.path_points(4, false).len(), 10);
    }

    #[test]
    fn movement_mirrors_heads_and_holds_a_single_shot() {
        let v = MovementView::from_json(
            r#"{"group":1,"shape":{"type":"circle"},"center_pan":10,"center_tilt":0,"width":60,"height":20,"period":{"ms":1000},"mirror":"alternate","run_mode":"SingleShot"}"#,
        )
        .unwrap();
        // Same phase: the second head is on the other side of the center.
        let heads = v.head_points(0.0, 2);
        assert_eq!(&heads[..], &[40.0, 0.0, -20.0, 0.0]);
        // A single shot stops at the end of its first cycle.
        assert_eq!(v.head_points(1.25, 1), v.head_points(1.0, 1));
        assert_eq!(v.head_points(7.0, 1), v.head_points(1.0, 1));
        assert_ne!(v.head_points(0.25, 1), v.head_points(1.25, 1));
        let mirrored = v.path_points(4, true);
        assert_eq!(&mirrored[..2], &[-20.0, 0.0]);
    }

    #[test]
    fn matrix_chase() {
        let m = MatrixView::from_json(
            r#"{"group":1,"algorithm":{"type":"chase","color":{"r":1,"g":0,"b":0},"background":{"r":0,"g":0,"b":0}},"period":{"ms":400},"direction":"Forward"}"#,
            r#"{"width":4,"height":1,"positions":[{"x":0,"y":0},{"x":1,"y":0},{"x":2,"y":0},{"x":3,"y":0}]}"#,
        )
        .unwrap();
        let reds: Vec<f32> = m.cell_colors(0.25).chunks(3).map(|c| c[0]).collect();
        assert_eq!(reds, vec![0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn scene_channel_edit_json_shape() {
        let channel = r#"{"type":"dmx","attribute":"Pan","index":0,"fine":false}"#;
        let set = set_scene_channel_json("[]", 3, channel, Some(7)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&set).unwrap();
        assert_eq!(v[0]["target"]["id"], 3);
        assert_eq!(v[0]["value"]["value"], 7);
        assert_eq!(
            set_scene_channel_json(&set, 3, channel, None).unwrap(),
            "[]"
        );
        assert!(set_scene_channel_json("{", 3, channel, None).is_err());
    }

    #[test]
    fn chaser_times_only_for_chasers() {
        let show = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        assert!(show.chaser_times_of(1, 120.0).is_none());
    }

    #[test]
    fn movement_reach_rejects_a_bad_effect_and_needs_no_group() {
        let show = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        assert!(show
            .movement_reach_of("{", klight_engine_core::effects::Focus::WHOLE)
            .is_err());
        let effect = r#"{"group":1,"shape":{"type":"circle"},"center_pan":0,"center_tilt":0,"width":60,"height":30,"period":{"beats":4}}"#;
        let r = show
            .movement_reach_of(effect, klight_engine_core::effects::Focus::WHOLE)
            .unwrap();
        assert!(r.heads.is_empty() && r.pan_limit.is_none() && !r.clipped);
    }

    #[test]
    fn cue_helpers() {
        let show = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        assert!(show.cue_list_times_of(1, 120.0).is_none());
        assert_eq!(show.update_cue_values_of("[]", "[]").unwrap(), "[]");
        assert!(show.update_cue_values_of("{", "[]").is_err());
        let cues = r#"[{"number":1,"name":"a","values":[]},{"number":2,"name":"b","values":[]}]"#;
        // The digits of the cue number, not those of an f32 widened to f64.
        assert_eq!(insert_cue_number_json(cues, 1).unwrap(), 1.1_f64);
        assert_eq!(insert_cue_number_json(cues, 2).unwrap(), 3.0);
        assert!(insert_cue_number_json("x", 0).is_err());
    }

    #[test]
    fn light_looks_only_for_scenes() {
        let show = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        assert!(show.scene_light_looks_of(1).is_none());
    }

    #[test]
    fn covered_values_json_shape() {
        let show = ShowView::from_json(&serde_json::to_string(&Show::new("t")).unwrap()).unwrap();
        // With no fixtures nothing is written, so nothing is covered.
        let scene = r#"{"values":[{"target":{"type":"scene"},"value":{"type":"explicit","value":{"type":"intensity","level":1}}}]}"#;
        assert_eq!(show.covered_values_of(scene).unwrap(), vec![]);
        let kept: Scene =
            serde_json::from_str(&show.remove_covered_values_of(scene).unwrap()).unwrap();
        assert_eq!(kept.values.len(), 1);
        assert!(show.covered_values_of("{").is_err());
    }

    #[test]
    fn fixture_editor_helpers() {
        let def = klight_fixtures::parse_qxf(include_str!("../../../fixtures/Generic-RGB-Par.qxf"))
            .unwrap();
        let json = to_json(&def);
        assert_eq!(check_definition_json(&json).unwrap(), "[]");
        assert!(check_definition_json("{").is_err());
        let edited = add_fine_channel_json(&json, 0, 0).unwrap();
        let v: serde_json::Value = serde_json::from_str(&edited).unwrap();
        assert_eq!(v["channel"], def.channels.len());
        assert!(add_fine_channel_json(&json, 99, -1).is_err());
        let heads = repeat_channels_as_heads_json(&json, 0, "[0]", 3).unwrap();
        let back: klight_model::FixtureDefinition = serde_json::from_str(&heads).unwrap();
        assert_eq!(back.modes[0].heads.len(), 3);
        assert!(repeat_channels_as_heads_json(&json, 9, "[0]", 3).is_err());
        assert_eq!(
            user_definition_id("Chauvet", "Par 64").as_deref(),
            Some("chauvet-par-64")
        );
    }

    #[test]
    fn bad_json_is_an_error_not_a_panic() {
        assert!(ShowView::from_json("{").is_err());
        assert!(MovementView::from_json("[]").is_err());
        assert!(MatrixView::from_json("{}", "{}").is_err());
    }
}
