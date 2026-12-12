// Core logic in the browser: the engine's own Rust functions compiled to
// WebAssembly (crates/klight-wasm). The UI never re-implements them, so
// previews and patch checks match the engine by construction.
//
// Call `initCore()` once before using anything else.

import init, { initSync, ShowView, resized_group, grid_error, MovementView, MatrixView, StageView, color_level, pad_from_focus, knob_from_zoom, frame_can_step, widgets_never_shown_together, input_message_refusal, is_modifier_key, keyboard_device, key_is_bound, calibration_with_width, calibration_edges, calibration_with_edge, insert_cue_number, linear_to_hex, hex_to_linear, set_scene_channel, max_sequence_colors, color_sequence_json, beat_flash_bits, widget_light_code, sync_state, widget_uses_function, widget_is_position_pad, speed_at_fader, fader_at_speed, chaser_step_types, beat_choices, movement_beat_choices, collection_member_types, artnet_default_universe, artnet_universe_from_text, artnet_universe_for_node, open_dmx_refresh_from_text, open_dmx_max_hz, pose_matrix, pose_angles, layout_line, open_dmx_default_hz, check_definition, parse_qxf_definition, definition_to_qxf, user_definition_id, capability_presets, add_fine_channel, repeat_channels_as_heads, remove_definition_channel, remove_mode_channel, move_mode_channel } from './wasm/klight_wasm.js';
import type {
  AddressMove,
  InputMapping,
  InputMessage,
  AreaCalibration,
  AreaEdge,
  ChannelChoice,
  FaderBankBinding,
  FixtureChannelChoice,
  ChaserTimes,
  Cue,
  CueTime,
  CoveredValue,
  LightLook,
  ActiveFunction,
  Attribute,
  CapabilityPreset,
  DefinitionIssue,
  FixtureDefinition,
  SyncState,
  TempoStatus,
  AnimationControl,
  Command,
  EffectOverrides,
  FunctionCategory,
  SandboxItem,
  Widget,
  WidgetKind,
  ChannelInfo,
  ChannelPreset,
  ChannelRef,
  ColorChoices,
  ValueSupport,
  Color,
  FixtureGroup,
  FixtureInfo,
  InputTarget,
  Scene,
  SceneFixtureChannels,
  SceneLights,
  Target,
  SceneValue,
  GroupLayout,
  MatrixEffect,
  MovementEffect,
  MovementReach,
  PatchedFixture,
  Show,
  VirtualConsole,
} from './protocol';

/** One head drawn on the stage plan (what does not change with the DMX). */
export interface StageHeadInfo {
  fixture: number;
  name: string;
  kind: string;
  head: number;
  heads: number;
  universe: number;
  x_m: number;
  y_m: number;
  height_m: number;
  rotation_deg: number;
  mount: 'Hung' | 'Standing';
  pitch_deg: number;
  roll_deg: number;
  /** Where this head sits from the mounting point of its fixture, in stage axes (cells of a multi-head fixture). */
  cell_offset_space_m: number[];
  /** Has a pan or tilt range: the 3D view draws a yoke and a head that turn. */
  moving: boolean;
  /** The model of a moving head, from the core: its scale, and where the tilt axis and the lens are (metres at scale 1). */
  model: { scale: number; pivot_m: number; lens_m: number };
  /** Mounting point, turn of the body (3×3 by rows) and its size, from the core. */
  pose: { position: number[]; rotation: number[][]; body_m: number[] };
  /** Forward axis seen from above `[x, y]` (where tilt leans the beam at pan 0); shorter as it turns vertical. */
  forward_on_plan: [number, number];
  /** Where this cell is from the mounting point, seen from above, in metres. */
  cell_offset_m: [number, number];
}

export async function initCore(): Promise<void> {
  await init();
}

/** For tests (Node): initialise from the module bytes. */
export function initCoreSync(bytes: BufferSource): void {
  initSync({ module: bytes });
}

// One view of the current show; rebuilt only when the show object changes
// (the client keeps unchanged objects identical).
let cached: {
  show: Show;
  view: ShowView;
  channels: Map<number, Array<ChannelInfo | null>>;
  infos: Map<number, FixtureInfo>;
  sceneChannels: Map<number, SceneFixtureChannels[]>;
  presets: Map<string, ChannelPreset[]>;
} | null = null;

function view(show: Show) {
  if (cached?.show !== show) {
    cached?.view.free();
    cached = { show, view: new ShowView(JSON.stringify(show)), channels: new Map(), infos: new Map(), sceneChannels: new Map(), presets: new Map() };
  }
  return cached;
}

export function fixtureInfo(show: Show, id: number): FixtureInfo | null {
  const c = view(show);
  let info = c.infos.get(id);
  if (!info) {
    const json = c.view.fixture_info(id);
    if (json === undefined) return null;
    info = JSON.parse(json) as FixtureInfo;
    c.infos.set(id, info);
  }
  return info;
}

export const footprint = (show: Show, f: PatchedFixture) => fixtureInfo(show, f.id)?.footprint ?? 0;
export const headCount = (show: Show, f: PatchedFixture) => fixtureInfo(show, f.id)?.heads ?? 1;
export const hasPosition = (show: Show, f: PatchedFixture) => fixtureInfo(show, f.id)?.has_position ?? false;
export const hasColorMixing = (show: Show, f: PatchedFixture) => fixtureInfo(show, f.id)?.has_color_mixing ?? false;

/** First free address for `size` channels in a universe, or null. */
export function nextFreeAddress(show: Show, universe: number, size: number, from = 1): number | null {
  if (size <= 0 || size > 512) return null;
  return view(show).view.next_free_address(universe, size, Math.max(1, Math.min(512, from))) ?? null;
}

/** Fixtures that `size` channels at `address` would overlap. */
export function conflictsWith(show: Show, universe: number, address: number, size: number, exclude?: number): number[] {
  if (size <= 0 || address < 1 || address > 512) return [];
  return Array.from(view(show).view.overlapping(universe, address, Math.min(size, 512), exclude));
}

/** What is patched on each of the 512 addresses of a universe. */
export function channelMap(show: Show, universe: number): Array<ChannelInfo | null> {
  const c = view(show);
  let map = c.channels.get(universe);
  if (!map) {
    map = JSON.parse(c.view.channel_map(universe)) as Array<ChannelInfo | null>;
    c.channels.set(universe, map);
  }
  return map;
}

/**
 * Named ranges of the channel patched at `address` (color wheel slots, gobos,
 * shutter modes...) with the DMX value that selects each, as the engine
 * resolves them. Empty if the channel has none.
 */
export function channelPresets(show: Show, universe: number, address: number): ChannelPreset[] {
  const c = view(show);
  const key = `${universe}:${address}`;
  let p = c.presets.get(key);
  if (!p) {
    p = JSON.parse(c.view.channel_presets(universe, address)) as ChannelPreset[];
    c.presets.set(key, p);
  }
  return p;
}

/** The channels the heads of a group have, to bind channel faders to; from the core. */
export function channelChoices(show: Show, group: number): ChannelChoice[] {
  return JSON.parse(view(show).view.channel_choices(group)) as ChannelChoice[];
}

/** The groups a position pad can drive (lights with pan and tilt); from the core. */
export function positionPadGroups(show: Show): number[] {
  return Array.from(view(show).view.position_pad_groups());
}

/** The channels of a fixture (a 16-bit one once), to bind channel faders to; from the core. */
export function fixtureChannelChoices(show: Show, fixture: number): FixtureChannelChoice[] {
  return JSON.parse(view(show).view.fixture_channel_choices(fixture)) as FixtureChannelChoice[];
}

/** What a mapping drives and where it is on the console, as the engine words it. */
export function describeInputTarget(show: Show, target: InputTarget): string {
  return view(show).view.describe_input_target(JSON.stringify(target));
}

/** A control of an animation widget the effect has, as the engine lists them. */
export interface AnimationControlInfo {
  control: AnimationControl;
  label: string;
  /** A fader, not a button. */
  level: boolean;
}

/** The controls of an animation widget for this effect (empty if it is not a movement or matrix). */
export function animationControls(show: Show, fn: number): AnimationControlInfo[] {
  return JSON.parse(view(show).view.animation_controls(fn)) as AnimationControlInfo[];
}

/** Where the fader of a control sits for the effect as it plays (0..1). */
export function animationPosition(show: Show, fn: number, control: AnimationControl, overrides: EffectOverrides | null, speed: number): number {
  return view(show).view.animation_position(fn, JSON.stringify(control), JSON.stringify(overrides), speed);
}

/** The command a fader at `v` sends for a control, or null for a button. */
export function animationCommand(show: Show, fn: number, control: AnimationControl, v: number): Command | null {
  const json = view(show).view.animation_command(fn, JSON.stringify(control), v);
  return json === '' ? null : (JSON.parse(json) as Command);
}

/** The movement patterns of an animation widget and the one its controls act on (`selected`: from the runtime state; the first one when it is not a pattern). */
export interface AnimationPatterns {
  patterns: Array<{ function: number; name: string }>;
  selected: number | null;
  /** Every function the widget lists: what Reset clears. */
  all: number[];
  /** How many more patterns the widget takes. */
  room: number;
}
export function animationPatterns(show: Show, widget: number, selected: number | null): AnimationPatterns {
  return JSON.parse(view(show).view.animation_patterns(widget, selected ?? undefined)) as AnimationPatterns;
}

/** The movement as it plays: the saved one with the frame and opening the overrides give it (null if it is not a movement). */
export function framedMovement(show: Show, fn: number, overrides: EffectOverrides | null): MovementEffect | null {
  return JSON.parse(view(show).view.framed_movement(fn, JSON.stringify(overrides))) as MovementEffect | null;
}

/** The speed factor a speed fader at `v` (0..1) sets. */
export const speedAtFader = (v: number): number => speed_at_fader(v);

/** Where a speed fader sits for this speed factor (0..1). */
export const faderAtSpeed = (speed: number): number => fader_at_speed(speed);

/** How many faders a bank with this binding can have (0: none), as the engine accepts. */
export function bankCapacity(show: Show, binding: FaderBankBinding): number {
  return view(show).view.bank_capacity(JSON.stringify(binding));
}

/** Which kinds of scene values some fixtures can act on (the engine's own rules). */
export function valueSupport(show: Show, fixtureIds: number[]): ValueSupport {
  return JSON.parse(view(show).view.value_support(Uint32Array.from(fixtureIds))) as ValueSupport;
}

/**
 * Colors that make sense for some fixtures: the wheel colors of the ones
 * without color mixing, and whether any color is meaningful (`free`).
 */
export function colorChoices(show: Show, fixtureIds: number[]): ColorChoices {
  return JSON.parse(view(show).view.color_choices(Uint32Array.from(fixtureIds))) as ColorChoices;
}

/** All the channels of the fixtures a scene drives (engine's own compilation). */
export function sceneChannels(show: Show, functionId: number): SceneFixtureChannels[] {
  const c = view(show);
  let p = c.sceneChannels.get(functionId);
  if (!p) {
    const json = c.view.scene_channels(functionId);
    p = json ? (JSON.parse(json) as SceneFixtureChannels[]) : [];
    c.sceneChannels.set(functionId, p);
  }
  return p;
}

/** The groups and fixtures of a scene, and every fixture they hold. */
export function sceneLights(show: Show, functionId: number): SceneLights {
  const json = view(show).view.scene_lights(functionId);
  return json ? (JSON.parse(json) as SceneLights) : { members: [], fixtures: [] };
}

/** Ids of the functions of a type directly in a folder (`null`: the top level), in FX tree order; from the core. */
export function functionIdsIn(show: Show, category: FunctionCategory, folder: number | null): number[] {
  return Array.from(view(show).view.function_ids_in(JSON.stringify(category), folder ?? undefined));
}

/** Ids of the subfolders of a folder (`null`: the top level of the type), in FX tree order; from the core. */
export function folderIdsIn(show: Show, category: FunctionCategory, parent: number | null): number[] {
  return Array.from(view(show).view.folder_ids_in(JSON.stringify(category), parent ?? undefined));
}

/** Why `candidate` cannot be a step of the chaser `chaser` (itself, or a chaser with chaser steps...), else `null`; from the core. */
export function chaserStepError(show: Show, chaser: number, candidate: number): string | null {
  return view(show).view.chaser_step_error(chaser, candidate) ?? null;
}

/** Hold and fade of every step of a chaser at `bpm`, as the engine plays them; from the core. */
export function chaserTimes(show: Show, functionId: number, bpm: number): ChaserTimes | null {
  const json = view(show).view.chaser_times(functionId, bpm);
  return json ? (JSON.parse(json) as ChaserTimes) : null;
}

/**
 * The heads a movement effect moves (in group order), the pan and tilt they all
 * reach and whether the shape goes beyond: from the engine's own heads and ranges.
 */
export function movementReach(show: Show, effect: MovementEffect, focus: { x: number; y: number; zoom: number } = WHOLE_AREA): MovementReach {
  return JSON.parse(view(show).view.movement_reach(JSON.stringify(effect), focus.x, focus.y, focus.zoom)) as MovementReach;
}

/** The focus that shows a whole area. */
export const WHOLE_AREA = { x: 0, y: 0, zoom: 1 } as const;

/** Convert a movement between degrees and an area (`area` null: to degrees) for a head calibrated as `calibration`; from the core. */
export function convertMovement(effect: MovementEffect, area: number | null, calibration: AreaCalibration): MovementEffect {
  const m = new Movement(effect);
  try {
    return area === null ? m.inDegrees(calibration) : m.onArea(area, calibration);
  } finally {
    m.free();
  }
}

/** The movement written on `area` (null: in degrees), the shape kept where it is; from the core. */
export function switchMovementArea(show: Show, effect: MovementEffect, area: number | null): MovementEffect {
  return JSON.parse(view(show).view.switch_movement_area(JSON.stringify(effect), area ?? undefined)) as MovementEffect;
}

/** Degrees at which a head calibrated as `calibration` points at the Left, Right, Bottom and Top edge of its area; from the core. */
export function calibrationEdges(calibration: AreaCalibration): { Left: number; Right: number; Bottom: number; Top: number } | null {
  const v = calibration_edges(JSON.stringify(calibration));
  return v ? { Left: v[0], Right: v[1], Bottom: v[2], Top: v[3] } : null;
}

/** The calibration once a head is aimed at `edge` at `value` degrees, the opposite edge staying; from the core. */
export function calibrationWithEdge(calibration: AreaCalibration, edge: AreaEdge, value: number): AreaCalibration | null {
  const json = calibration_with_edge(JSON.stringify(calibration), edge, value);
  return json ? (JSON.parse(json) as AreaCalibration) : null;
}

/** Whether a movement written on `area` is playing, so the heads follow its focus; from the core. */
export function areaIsDriven(show: Show, active: ActiveFunction[], area: number): boolean {
  return view(show).view.area_is_driven(JSON.stringify(active), area);
}

/** The calibration with its whole width (pan) or height set, keeping the direction of the axis; null if invalid; from the core. */
export function calibrationWithWidth(calibration: AreaCalibration, pan: boolean, width: number): AreaCalibration | null {
  const json = calibration_with_width(JSON.stringify(calibration), pan, width);
  return json ? (JSON.parse(json) as AreaCalibration) : null;
}

/** The times of every cue of a cue list at `bpm`, as the engine plays them; from the core. */
export function cueListTimes(show: Show, functionId: number, bpm: number): CueTime[] {
  const json = view(show).view.cue_list_times(functionId, bpm);
  return json ? (JSON.parse(json) as CueTime[]) : [];
}

/** The values of a cue updated with `incoming` (the programmer), as values added to a scene; from the core. */
export function updateCueValues(show: Show, values: SceneValue[], incoming: SceneValue[]): SceneValue[] {
  return JSON.parse(view(show).view.update_cue_values(JSON.stringify(values), JSON.stringify(incoming))) as SceneValue[];
}

/** Where an XY pad shows a focus (x across, y up, both 0..1); from the core. */
export const padFromFocus = (x: number, y: number, zoom: number): [number, number] => {
  const [px, py] = pad_from_focus(x, y, zoom);
  return [px ?? 0.5, py ?? 0.5];
};

/** Where a zoom knob shows a zoom (0 the whole area, 1 the smallest focus); from the core. */
export const knobFromZoom = (zoom: number): number => knob_from_zoom(zoom);

/** Art-Net universe a show universe goes to when none is chosen (engine rule). */
export const artnetDefaultUniverse = (universe: number): number => artnet_default_universe(universe);
/** A typed Art-Net universe as the engine takes it: `{ value }` (null for blank, the default), or null when refused (not a whole number in 0..=32767). */
export const artnetUniverseFromText = (text: string): { value: number | null } | null => {
  const n = artnet_universe_from_text(text);
  if (n === -2) return null;
  return { value: n < 0 ? null : n };
};
/** A typed Open DMX refresh rate as the engine takes it: `{ value }` (null for blank, the default rate), or null when refused (not a whole number in 1..=max). */
export const openDmxRefreshFromText = (text: string): { value: number | null } | null => {
  const n = open_dmx_refresh_from_text(text);
  if (n === -2) return null;
  return { value: n < 0 ? null : n };
};
/** Highest Open DMX refresh rate in Hz; from the core. */
export const openDmxMaxHz = (): number => open_dmx_max_hz();
/** Open DMX refresh rate in Hz of an output that does not set one; from the core. */
export const openDmxDefaultHz = (): number => open_dmx_default_hz();
/** Universe to select when a node is picked: the only one it outputs, else the current one. */
export const artnetUniverseForNode = (outputs: number[], current: number | null): number | null => {
  const n = artnet_universe_for_node(Uint16Array.from(outputs), current ?? -1);
  return n < 0 ? null : n;
};
/** Whether a frame on page `current` can go a page forward or back (not at the ends unless circular); from the core. */
export const canStepPage = (pages: number, circular: boolean, current: number, forward: boolean): boolean => frame_can_step(pages, circular, current, forward);

/** Whether two widgets can never be shown together (different pages of a frame holding both); from the core. */
export const widgetsNeverShownTogether = (console: VirtualConsole, a: number, b: number): boolean => widgets_never_shown_together(JSON.stringify(console), a, b);

/** Whether a key code is a modifier on its own, which is never a binding (the core's rule). */
export const isModifierKey = (code: string): boolean => is_modifier_key(code);
/** Why an input message cannot be mapped (a key the browser or system keeps), if it cannot; from the core. */
export const inputMessageRefusal = (m: InputMessage): string | null => input_message_refusal(JSON.stringify(m)) ?? null;
/** The device name of every keyboard binding; the core's. */
export const keyboardDevice = (): string => keyboard_device();
/** Whether a key is bound by one of the mappings, matched as the core matches it. */
export const keyIsBound = (mappings: InputMapping[], key: InputMessage): boolean => key_is_bound(JSON.stringify(mappings), JSON.stringify(key));

/** Brightness (0..1) of a color as a matrix on the dimmer reads it: its brightest component; from the core. */
export const colorLevel = (c: Color): number => color_level(c.r, c.g, c.b);

/** The number for a cue inserted at `at`: the roundest number between its neighbours; from the core. */
export const insertCueNumber = (cues: Cue[], at: number): number => insert_cue_number(JSON.stringify(cues), at);

/** Color and intensity the scene gives each of its fixtures (the last value wins), from the core. */
export function sceneLightLooks(show: Show, functionId: number): LightLook[] {
  const json = view(show).view.scene_light_looks(functionId);
  return json ? (JSON.parse(json) as LightLook[]) : [];
}

/**
 * Scene after adding `incoming`: the lights it names join the scene, values in
 * the same slot are replaced and channels set by hand that it writes are
 * released.
 */
export function addSceneValues(show: Show, scene: Scene, incoming: SceneValue[]): Scene {
  return JSON.parse(view(show).view.add_scene_values(JSON.stringify(scene), JSON.stringify(incoming))) as Scene;
}

/**
 * Values of a scene that later values override (the last value wins on every
 * channel), as the engine resolves them.
 */
export function coveredValues(show: Show, scene: Scene): CoveredValue[] {
  return JSON.parse(view(show).view.covered_values(JSON.stringify(scene))) as CoveredValue[];
}

/** Scene without the values that later values override entirely. */
export function removeCoveredValues(show: Show, scene: Scene): Scene {
  return JSON.parse(view(show).view.remove_covered_values(JSON.stringify(scene))) as Scene;
}

/** Scene with more lights (groups and fixtures). */
export function addSceneMembers(show: Show, scene: Scene, lights: Target[]): Scene {
  return JSON.parse(view(show).view.add_scene_members(JSON.stringify(scene), JSON.stringify(lights))) as Scene;
}

/** Scene without one of its lights and the values that were its own. */
export function removeSceneMember(show: Show, scene: Scene, light: Target): Scene {
  return JSON.parse(view(show).view.remove_scene_member(JSON.stringify(scene), JSON.stringify(light))) as Scene;
}

/** Scene `values` with one channel of a fixture set by hand, or released (`null`). */
export function setSceneChannel(values: SceneValue[], fixture: number, channel: ChannelRef, value: number | null): SceneValue[] {
  return JSON.parse(set_scene_channel(JSON.stringify(values), fixture, JSON.stringify(channel), value)) as SceneValue[];
}

/** Color a function shows (first color its scene sets, palettes resolved as the engine does), or null. */
export function functionColor(show: Show, functionId: number): Color | null {
  return toColor(view(show).view.function_color(functionId));
}

/** Color the `index`-th value of a scene sets (palettes resolved as the engine does), or null. */
export function sceneValueColor(show: Show, functionId: number, index: number): Color | null {
  return toColor(view(show).view.scene_value_color(functionId, index));
}

function toColor(c: Float32Array | undefined): Color | null {
  return c && c.length >= 3 ? { r: c[0]!, g: c[1]!, b: c[2]! } : null;
}

/**
 * The group with its heads row by row in a `width`×`height` grid, in patch order
 * (universe, address, head), or why it cannot be (the grid is too small).
 */
export function arrangeGroup(show: Show, group: FixtureGroup, width: number, height: number): { group: FixtureGroup } | { error: string } {
  try {
    return { group: JSON.parse(view(show).view.arranged_group(JSON.stringify(group), width, height)) as FixtureGroup };
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e) };
  }
}

/**
 * What dropping a fixture with its first channel at `address` does in the patch grid:
 * the moves to send with `readdress_fixtures` (a move, or a swap with the one fixture
 * it lands on; none at its own address), or why it cannot go there.
 */
export function readdressPlan(show: Show, fixture: number, address: number): { moves: AddressMove[] } | { error: string } {
  try {
    return { moves: JSON.parse(view(show).view.readdress_plan(fixture, address)) as AddressMove[] };
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e) };
  }
}

/** Why a `width`×`height` grid cannot hold `heads` heads, or null if it can. */
export function gridError(heads: number, width: number, height: number): string | null {
  return grid_error(heads, width, height) ?? null;
}

/** The group in a `width`×`height` grid: heads keep their cell when still inside, rows are added if needed. */
export function resizeGrid(group: FixtureGroup, width: number, height: number): FixtureGroup {
  return JSON.parse(resized_group(JSON.stringify(group), width, height)) as FixtureGroup;
}

/** Grid of a group as matrix effects use it. */
export function groupLayout(show: Show, group: FixtureGroup | undefined): GroupLayout {
  const json = group ? view(show).view.group_layout(group.id) : undefined;
  return json ? (JSON.parse(json) as GroupLayout) : { width: 1, height: 1, positions: [] };
}

export function colorToHex(c: Color): string {
  return linear_to_hex(c.r, c.g, c.b);
}

export function hexToColor(hex: string): Color {
  const [r = 0, g = 0, b = 0] = hex_to_linear(hex);
  return { r, g, b };
}

export interface NamedColor {
  name: string;
  /** Linear RGB. */
  color: Color;
}

/** Most colors `colorSequence` can return. */
export const maxSequenceColors = (): number => max_sequence_colors();

/** `n` bright, mutually distinct, named colors in color-wheel order. */
export function colorSequence(n: number): NamedColor[] {
  return JSON.parse(color_sequence_json(Math.max(0, Math.floor(n)))) as NamedColor[];
}

/** Beat lamp at a musical position (the engine's own function, also used for controller LEDs). */
export function beatLamp(beat: number, bpm: number, beatsPerBar: number): { on: boolean; down: boolean } {
  const bits = beat_flash_bits(beat, bpm, Math.max(1, Math.min(255, Math.round(beatsPerBar) || 1)));
  return { on: (bits & 1) !== 0, down: (bits & 2) !== 0 };
}

/**
 * Whether a widget is lit (the engine's own rule, also used for controller
 * LEDs): its function runs, or a step of a running chaser plays it.
 */
export function widgetLight(widget: Widget, blackout: boolean, active: ActiveFunction[], palettes: number[], tempo: TempoStatus): 'off' | 'on' | 'paused' {
  const code = widget_light_code(JSON.stringify(widget), blackout, JSON.stringify(active), JSON.stringify(palettes), JSON.stringify(tempo));
  return code === 1 ? 'on' : code === 2 ? 'paused' : 'off';
}

/** What the chosen tempo source is doing (the engine's own rule). */
export const syncState = (tempo: TempoStatus): SyncState => JSON.parse(sync_state(JSON.stringify(tempo))) as SyncState;

/** Whether a widget can be bound to a function (the engine's own rule). */
export const widgetUsesFunction = (kind: WidgetKind, area: number | null): boolean => widget_uses_function(JSON.stringify(kind), area);

/** Whether a widget is a position pad: it sets the pan and tilt of a group by hand (the engine's own rule). */
export const widgetIsPositionPad = (widget: Widget): boolean => widget_is_position_pad(JSON.stringify(widget));

/** Everything playing the widget acts on in a sandbox (SPEC §8.5), each pattern of an animation widget included: what marks it detached and what Follow live gives back. From the core. */
export const widgetSandboxItems = (show: Show, widget: number): SandboxItem[] => JSON.parse(view(show).view.widget_sandbox_items(widget)) as SandboxItem[];

/** Types of function a chaser step can play. */
export const chaserStepTypes = (): FunctionCategory[] => JSON.parse(chaser_step_types()) as FunctionCategory[];

/** Types of function a collection can play. */
export const collectionMemberTypes = (): FunctionCategory[] => JSON.parse(collection_member_types()) as FunctionCategory[];

/** Beat lengths offered for chaser steps and fades and matrix steps. */
export const beatChoices = (): number[] => Array.from(beat_choices());

/** Beat lengths offered for the cycle of a movement effect. */
export const movementBeatChoices = (): number[] => Array.from(movement_beat_choices());

/** Movement effect geometry (degrees), from the engine's own functions. */
export class Movement {
  private v: MovementView;
  constructor(effect: MovementEffect) {
    this.v = new MovementView(JSON.stringify(effect));
  }
  /** The whole shape, or its copy mirrored left to right. */
  path(samples = 180, mirrored = false): Array<[number, number]> {
    return pairs(this.v.path(samples, mirrored));
  }
  /** Where each of `n` heads is, `turns` cycles after the start. */
  heads(turns: number, n: number): Array<[number, number]> {
    return pairs(this.v.heads(turns, Math.max(1, n)));
  }
  /** `points` (area units) as the focus shows them: the focus rectangle fills the view. */
  focused(points: Array<[number, number]>, f: { x: number; y: number; zoom: number }): Array<[number, number]> {
    return pairs(this.v.focused(Float32Array.from(points.flat()), f.x, f.y, f.zoom));
  }
  /** This movement (degrees) written on `area` for a head calibrated as `calibration`. */
  onArea(area: number, calibration: AreaCalibration): MovementEffect {
    return JSON.parse(this.v.on_area(area, JSON.stringify(calibration))) as MovementEffect;
  }
  /** This movement (on an area) written in degrees for a head calibrated as `calibration`. */
  inDegrees(calibration: AreaCalibration): MovementEffect {
    return JSON.parse(this.v.in_degrees(JSON.stringify(calibration))) as MovementEffect;
  }
  free() {
    this.v.free();
  }
}

/** The heads placed on the stage and how each looks now, decoded by the core
 *  from the DMX frames (see `stage.ts` for reading the numbers). */
export class StageDecoder {
  private v: StageView;
  constructor(show: Show) {
    this.v = new StageView(JSON.stringify(show));
  }
  /** One entry per head drawn. */
  heads(): StageHeadInfo[] {
    return JSON.parse(this.v.heads()) as StageHeadInfo[];
  }
  /** The universes whose frames are needed. */
  universes(): number[] {
    return Array.from(this.v.universes());
  }
  /** Names of the floats per head returned by `looks()`. */
  static lookFields(): string[] {
    return StageView.look_fields();
  }
  setFrame(universe: number, data: Uint8Array) {
    this.v.set_frame(universe, data);
  }
  decode() {
    this.v.decode();
  }
  /** `lookFields().length` floats per head, in the order of `heads()`. */
  looks(): Float32Array {
    return this.v.looks();
  }
  /**
   * `[pan, tilt]` (degrees from the center) that make the head at index `head`
   * of `heads()` point at the stage point `[x, y, z]` metres, from where it is
   * now (the last `decode()`); `null` when it cannot be aimed there. Computed
   * by the core (SPEC §17 3D pointing), never by the view.
   */
  aim(head: number, target: readonly [number, number, number]): [number, number] | null {
    const a = this.v.aim(head, target[0], target[1], target[2]);
    return a.length === 2 ? [a[0] ?? 0, a[1] ?? 0] : null;
  }
  free() {
    this.v.free();
  }
}

/** Matrix effect colors (linear RGB per cell), from the engine's own functions. */
export class Matrix {
  private v: MatrixView;
  constructor(effect: MatrixEffect, layout: GroupLayout) {
    this.v = new MatrixView(JSON.stringify(effect), JSON.stringify(layout));
  }
  colors(turns: number): Color[] {
    const a = this.v.colors(turns);
    const out: Color[] = [];
    for (let i = 0; i + 2 < a.length; i += 3) out.push({ r: a[i]!, g: a[i + 1]!, b: a[i + 2]! });
    return out;
  }
  /** Steps in one cycle of the effect on its grid (the cycle is that many times its time per step). */
  steps(): number {
    return this.v.steps();
  }
  free() {
    this.v.free();
  }
}

function pairs(a: Float32Array): Array<[number, number]> {
  const out: Array<[number, number]> = [];
  for (let i = 0; i + 1 < a.length; i += 2) out.push([a[i]!, a[i + 1]!]);
  return out;
}

/** The 3×3 rotation matrix (by rows) of a yaw, pitch and roll in degrees. */
export const poseMatrix = (yaw: number, pitch: number, roll: number): number[] => Array.from(pose_matrix(yaw, pitch, roll));

/** `[yaw, pitch, roll]` of a rotation matrix, the writing closest to `previous`. */
export const poseAngles = (matrix: number[], previous: [number, number, number]): number[] => Array.from(pose_angles(new Float32Array(matrix), new Float32Array(previous)));

/** `count` points `[x, y, z]` from `start` to `end`, evenly spaced (heads along a truss). */
export function layoutLine(count: number, start: [number, number, number], end: [number, number, number]): Array<[number, number, number]> {
  const flat = layout_line(count, new Float32Array(start), new Float32Array(end));
  const out: Array<[number, number, number]> = [];
  for (let i = 0; i + 2 < flat.length; i += 3) out.push([flat[i], flat[i + 1], flat[i + 2]]);
  return out;
}


// ---- Fixture editor (SPEC §7.3, §13.1): the checks and helpers are the core's.

/** Errors (refuse the save) and warnings (allowed) of a definition, with the field each one is about. */
export const checkDefinition = (def: FixtureDefinition): DefinitionIssue[] =>
  JSON.parse(check_definition(JSON.stringify(def))) as DefinitionIssue[];

/** Reads the text of a `.qxf` file; throws the parser's message when it is not a usable definition. */
export const definitionFromQxf = (text: string): FixtureDefinition => JSON.parse(parse_qxf_definition(text)) as FixtureDefinition;

/** The text of a `.qxf` file for a definition. */
export const definitionToQxf = (def: FixtureDefinition): string => definition_to_qxf(JSON.stringify(def));

/** The id a user definition is saved under; null when manufacturer and model leave nothing usable. */
export const userDefinitionId = (manufacturer: string, model: string): string | null => user_definition_id(manufacturer, model) ?? null;

/** Ready-made capabilities for the channels of an attribute. */
export const capabilityPresets = (attribute: Attribute): CapabilityPreset[] =>
  JSON.parse(capability_presets(JSON.stringify(attribute))) as CapabilityPreset[];

/** The definition with the fine channel of `channel` added (right after it in `mode`, if given). */
export function withFineChannel(def: FixtureDefinition, channel: number, mode: number | null): { definition: FixtureDefinition; channel: number } {
  return JSON.parse(add_fine_channel(JSON.stringify(def), channel, mode ?? -1)) as { definition: FixtureDefinition; channel: number };
}

/** The definition with `group` (channel indices) repeated `copies` times as heads of `mode`. */
export const withRepeatedHeads = (def: FixtureDefinition, mode: number, group: number[], copies: number): FixtureDefinition =>
  JSON.parse(repeat_channels_as_heads(JSON.stringify(def), mode, JSON.stringify(group), copies)) as FixtureDefinition;

/** The definition without `channel`: the modes and heads that held it follow. */
export const withoutChannel = (def: FixtureDefinition, channel: number): FixtureDefinition =>
  JSON.parse(remove_definition_channel(JSON.stringify(def), channel)) as FixtureDefinition;

/** The definition with the channel at `pos` taken out of `mode` (it stays in the definition). */
export const withoutModeChannel = (def: FixtureDefinition, mode: number, pos: number): FixtureDefinition =>
  JSON.parse(remove_mode_channel(JSON.stringify(def), mode, pos)) as FixtureDefinition;

/** The definition with the channel at `from` moved to `to` in `mode`; heads keep their channels. */
export const withMovedModeChannel = (def: FixtureDefinition, mode: number, from: number, to: number): FixtureDefinition =>
  JSON.parse(move_mode_channel(JSON.stringify(def), mode, from, to)) as FixtureDefinition;
