# KLight — project specification

DMX lighting control software for live use.

> Product name: **KLight**. In code it is always lowercase: `klight`
> (prefix of crates, binaries, folders, identifiers).
> This document is the source of truth for architecture and development plan.
> Read all of it before writing code. If an implementation choice contradicts
> this document, stop and ask instead of deviating.

---

## 1. Goal

Cross-platform software (Linux, Windows, macOS) for controlling DMX lights,
functionally similar to QLC+, designed for **live shows**.

**Absolute priority: robustness.** During a show the software must never
stop sending DMX. A UI crash, a disconnected remote client, an unplugged USB
interface or a corrupted file must never leave the stage dark or in an
unexpected state.

Order of priorities when they conflict:
1. Continuity of the DMX output
2. Correctness of the output values
3. Integrity of the show data
4. UI responsiveness
5. Features and convenience

## 2. Non-goals (v1)

- sACN output: the architecture must allow for it, but only the Enttec
  interfaces and Art-Net (§9.4) are implemented.
- Show/timeline with audio track, audio triggers.
- A 3D editor of the venue (stage, truss, walls), haze, shadows, reflections,
  gobo projection and imported stage models. The 2D and 3D stage views
  (§7.8, §13) show the output; they never feed back into it.
- Tracking cue lists, hot backup, Ableton Link, automatic music
  synchronisation: see §17 (the architecture must allow for them).
- User scripts (possibly a WASM sandbox in the future, never JS in the engine).
- Import of QLC+ `.qxw` workspaces (after v1). A QLC+ chaser of chasers maps onto a chaser with chaser steps (§7.5); deeper nesting would need a decision first.

---

## 3. Architectural principles

1. **The engine is headless and independent of the UI.** It runs as a
   separate process. The UI is just a client.
2. **Single source of truth: the core.** The show (patch, functions, virtual
   console, input mappings) and its runtime state live in the core. Clients
   draw and send commands; they have no state of their own that affects the output.
3. **Everything enters through a command queue.** UI, remote clients, MIDI,
   OS2L and keyboard produce typed `Command`s, validated before being applied.
   No component modifies the state directly.
4. **The update loop is sacred.** Fixed rate, no allocation in the hot path,
   no blocking I/O, no contended locks.
5. **Fault isolation.** Every input/output driver has its own thread. A
   driver failure does not affect the others or the engine.
6. **Determinism.** With the same show, the same command sequence and the
   same clock, the output is identical bit for bit. It is the basis of the tests.
7. **Controlled degradation.** On error the last valid frame is kept, the
   problem is reported and recovery is attempted; never panic, never silence.

---

## 4. Process architecture

```
┌───────────────┐   ┌───────────────┐   ┌──────────────┐
│ Desktop UI    │   │ Remote client │   │ Supervisor   │
│ (Tauri)       │   │ (browser)     │   │ (watchdog)   │
└──────┬────────┘   └──────┬────────┘   └──────┬───────┘
       │  WebSocket API    │                   │ heartbeat / restart
       ▼                   ▼                   ▼
┌──────────────────────────────────────────────────────┐
│ HEADLESS ENGINE (klight-engine)                      │
│                                                      │
│  API server ──► Command queue ──► Show state         │
│  Input drivers ┘                   │   (immutable    │
│  (MIDI, OS2L)                      │    snapshots)   │
│                                    ▼                 │
│                     44 Hz tick loop ──► Universe     │
│                                    │      merge      │
│  Persistence ◄── autosave          ▼                 │
│                      Output drivers (1 thread each)  │
└──────────────────────────────────────────────────────┘
                                     │
                       Enttec DMX USB Pro / Open DMX
```

- **klight-engine**: headless process. Contains everything needed to run a
  show. Must be able to run without any UI attached.
- **klight-supervisor**: minimal process. Starts the engine, checks a
  heartbeat, restarts it if it dies or hangs, restoring the last saved state
  (including the runtime state: active cues, fader values). Each restart
  caused by an error exit, a signal or a hang also writes a crash record
  (§12.2).
- **Desktop UI**: Tauri app that starts supervisor + engine as child
  processes and connects through the API like any other client.
- **Remote clients**: the same web UI served by the engine, opened from a
  browser (tablet, phone, other PC).

---

## 5. Technology stack

| Area | Choice | Reason |
|---|---|---|
| Core, drivers, supervisor | **Rust** (stable, edition 2021+) | Memory safety, no GC, cross-platform |
| Internal communication | `crossbeam-channel`, `arc-swap` | Lock-free queues, atomic snapshots |
| API server | `tokio` + `axum` (WebSocket) | Only outside the tick loop |
| Serialisation | `serde`, `serde_json` | Show file and protocol |
| `.qxf` parsing | `quick-xml` | QLC+ fixture format |
| Serial / FTDI | `serialport` (break supported); consider `libftdi1`/D2XX only if needed for Open DMX | Enttec |
| MIDI | `midir` | Cross-platform |
| OS2L | TCP + `serde_json`, DNS-SD with `mdns-sd` | DJ software (VirtualDJ), <https://os2l.org> |
| Tests | `proptest`, `insta` (snapshots), `cargo-fuzz` | Property, golden, fuzzing |
| UI | **Tauri 2** + **TypeScript** + **Svelte** | Same UI for desktop and remote |
| Core logic in the UI | `klight-wasm` (`wasm-bindgen`) | The UI calls the engine's own pure functions; no duplicated logic |
| Logging | `tracing` + rotating files | Post-show diagnostics |

Do not add dependencies to the core without justifying it in the PR/commit.

---

## 6. Repository structure

```
klight/
├── SPEC.md                    # this document
├── CLAUDE.md                  # working rules for Claude Code (see §16)
├── Cargo.toml                 # workspace
├── crates/
│   ├── klight-model/         # pure types: show, fixtures, functions, widgets, commands. No I/O.
│   ├── klight-fixtures/      # .qxf parser, fixture library, physical units ↔ DMX conversions
│   ├── klight-engine-core/   # tick loop, layers, merge, function execution. No I/O, injected clock.
│   ├── klight-io/            # driver trait + Enttec Pro, Open DMX, fake driver
│   ├── klight-input/         # MIDI, OS2L, controller profiles, mappings, feedback
│   ├── klight-link/          # Ableton Link: FFI to the official C++ library (vendor/)
│   ├── klight-persist/       # show file, schema versions, migrations, atomic writes, autosave
│   ├── klight-api/           # protocol (message types) + WebSocket server
│   ├── klight-engine/        # binary: assembles everything
│   ├── klight-supervisor/    # binary: watchdog
│   ├── klight-sim/           # deterministic simulator + harness for chaos and soak tests
│   └── klight-wasm/          # pure core functions compiled to WebAssembly for the UI
├── ui/                        # Svelte + TypeScript
├── src-tauri/                 # Tauri shell
├── profiles/controllers/      # MIDI controller profiles (TOML)
├── fixtures/                  # test .qxf files
└── tests/golden/              # reference DMX frames
```

Dependency rule: `model` depends on nothing in the project; `engine-core`
depends only on `model` and `fixtures`; I/O lives only in `io`, `input`,
`link`, `persist`, `api` and the binaries.

**No duplicated logic in the UI.** Anything the UI needs to compute the way
the engine does (effect previews, group layouts, patch checks, color
conversions) comes from `klight-wasm`, which wraps the core's pure functions.
Behaviour that belongs to the show (e.g. fans over a group) is a core
intention, never computed by a client.

---

## 7. Data model (klight-model)

### 7.1 Show
A `Show` contains: universes, patch (instantiated fixtures), fixture groups,
functions, virtual console, configured I/O devices, input mappings, the stage
layout (§7.8), project settings. It has a `schema_version` field.

### 7.2 Universes and patch
- `Universe { id, name, output: Option<OutputAssignment> }` — 512 channels.
- `PatchedFixture { id, name, definition_ref, mode, universe, address, ... }`.
- **Address conflicts** are detected during validation and returned to the
  client as explicit errors; a patch command that creates a conflict is
  rejected (or accepted with a warning if the user explicitly forces it).
- **Orientation** set at patch time for each fixture: inverted pan, inverted
  tilt, swapped pan/tilt, upside-down mounting. From then on "up", "left" and
  degrees mean the same for every head.
- **Position limits**, optional, set at patch time for each fixture with pan
  and tilt: the lowest and highest pan and tilt, in degrees from the center and
  in the same frame as the scenes (the orientation is applied after). Every
  value sent to the lights is held inside them, whatever plays and from
  whatever layer, the raw channels of the Simple Desk included: they keep the
  beams away from the audience or the truss. A limit beyond the range of the
  light never binds; the minimum cannot be above the maximum (the patch
  command is refused).
- **Areas** and their **calibration**. The show lists named areas of the room
  ("Room", "Dance floor", "Stage", "Bar"): only an id and a name. Each
  fixture is calibrated per area: where that area is *for that head*, as a
  center (pan, tilt) and a half width (pan, tilt), in degrees and in the
  frame of the scenes (before the orientation, like the position limits).
  Two heads hung in different places have different numbers for the same
  area. The calibration is made by pointing: the heads are aimed at the left,
  right, bottom and top edge of the area and the matching button stores the
  edge (the core derives center and half width from two opposite edges; an
  axis not aimed at yet is a placeholder around where the head is).
  The half width is **signed**: x = -1 is the Left edge (center - half), so a
  head whose left of the room is at a higher angle has a negative half and the
  area is not mirrored. Editing the width keeps the sign (a core function).
  Switching a movement between degrees and an area for a head with exactly one
  axis backwards mirrors the shape, so its direction and rotation are turned
  the other way to keep the same shape. A calibration has finite numbers and a half width of at
  least 0.1 degrees in either sign; one area has at most one calibration per
  fixture; an area cannot be deleted while a movement effect or a console
  widget uses it (the error lists them), and a console cannot name an area
  that does not exist.
- **Fixture groups** with **order** and **2D grid** (position of each head
  in the grid): the basis for matrices, fans and effect phase. Scenes,
  palettes and effects refer to the group, not to individual channels: a
  fixture added to the group automatically inherits what is applied to the group.
  Grid editing helpers are pure core functions (`group_grid`): resizing keeps
  each head in its cell when still inside; **Arrange** places the heads row
  by row in patch order (universe, address, head). A grid with fewer cells
  than heads is refused with the reason; only adding fixtures to a group adds rows.
  A group cannot be deleted while an effect or a palette button of the
  console uses it (the error lists them). Deleting it takes it out of the
  scenes (§7.5), its values out of the cues and unbinds the channel faders
  bound to it. Deleting a fixture likewise takes its values out of scenes and
  cues. Several fixtures ticked in the Fixtures tree are deleted together
  (`UnpatchFixtures`): one undo step, and nothing changes if one of them is
  not patched.
- **Highlight** (Fixtures screen, a bulb on each fixture in the tree): the same
  as the scene editor's (§8.2): the light goes to full (white where it mixes
  colors) to find it on stage. It is sent as a preview, stores nothing, is not
  undoable and works only in Design mode with full access; several fixtures
  can be lit at once. The bulb on the row of one head of a fixture (in a group)
  lights the whole fixture. Leaving the screen, or no longer being in Design mode,
  gives the lights back. The values come from one UI helper shared with the
  scene editor.
- **Patch grid** (Fixtures screen, *Addresses*): the 512 addresses of a
  universe, as in the DMX monitor, with the fixtures on them. A fixture is
  dragged (or clicked, then a cell clicked) to another address, keeping the
  channel it was grabbed by under the pointer. Dropped on free channels it
  moves; dropped on exactly one fixture the two swap: the later one starts
  where the earlier one started and the earlier one ends where the later one
  ended (same size: they exchange addresses). A drop that would leave the
  universe or overlap other fixtures is refused with the reason, shown in the
  preview before the drop. What a drop does is a pure core function
  (`readdress::plan`, through `klight-wasm`); the UI sends the moves as
  `ReaddressFixtures`, which the engine checks again and applies in one undo
  step. In a sandbox it follows the rule for changing the patch (§8.5).

### 7.3 Fixture definitions
- **QLC+ `.qxf` files** are read.
- A copy of each definition in use is **embedded in the show**: the show must
  open identically on a machine that does not have that `.qxf`.
- The parser is **tolerant**: a malformed file produces a descriptive error
  and is discarded; it must never cause a panic. It must be fuzzed.
- Our own internal model (not the QLC+ format in memory): channels with an
  attribute (intensity, pan, pan fine, tilt, tilt fine, RGB/W/A/UV color,
  color wheel, gobo, shutter/strobe, etc.), modes, multiple heads, physical
  ranges (pan/tilt degrees), named capabilities (color wheel slots with their
  color, gobos, prism, strobe ranges).
- **User definitions** are our own format: the serialized `FixtureDefinition`
  as JSON with a `format_version` field (not `.qxf`, so that what the model
  gains later is not lost). They are files of the **user fixtures directory**
  (`--user-fixtures`; the desktop app uses `fixtures/` in its data directory).
  The id of a file is 1 to 64 characters of `a-z`, `0-9` and `-`, derived from
  manufacturer + model, never a path.
- **User fixture folder** (a global setting, §12.1): a folder of the user's
  own `.qxf` files (subfolders included), chosen in the Settings screen. Its
  definitions are merged into the library as the source `folder`. Changing
  the setting reads the folder at once and replaces what the previous one
  gave; a path that is not a readable folder is refused and nothing changes.
  A relative path is saved absolute. Files that fail to parse are skipped and
  counted; when two files define the same manufacturer/model, the first in
  path order is used and the other is counted as a duplicate; subfolders
  deeper than 8 levels are not read and are counted. At start the folder is
  read with the shipped library (in the same loading progress); if it cannot
  be read it is not used and the Settings screen says why.
- **Sources and precedence** for the same manufacturer/model key:
  **user > folder > builtin (`fixtures/`) > qlcplus** (an Open Fixture Library
  source, if added, goes between builtin and qlcplus). The patch dialog shows the
  source of each definition. Editing a QLC+ definition saves a user copy with
  the same key, which overrides it; the original stays untouched and deleting
  the copy brings it back.
- **Check** (`check_definition`, pure, in `klight-fixtures`, exposed through
  `klight-wasm`): *errors* refuse the save (no modes or channels; empty
  manufacturer or model; duplicate channel names; mode or head indices out of
  range; a channel twice in a mode; a mode over 512 channels; overlapping
  capability ranges; `min > max`; a fine channel in a mode without the coarse
  channel of the same attribute); *warnings* allow it (gaps between capability
  ranges; pan/tilt channels with a range of 0 degrees; a color wheel slot
  without color; strobe ranges without Hz; heads that do not cover the color
  channels of a multi-cell mode). The same check runs when the engine loads a
  user file: a file that fails is rejected with the reason, never half-loaded.
- **Editing helpers**, also pure: repeat a channel group N times as heads, add
  the fine channel of a channel, capability presets per attribute.
- **`.qxf` writer** in `klight-fixtures` for export; parse → write → parse
  gives the same definition (tested over the whole QLC+ library).
- Saving a user definition **never changes an open show**: the show keeps its
  own copy. The editor offers "Update this show's copy"
  (`Command::ImportDefinition`, one undo step), never run on its own; the
  patch checks report what a changed footprint breaks, nothing is moved.

### 7.4 Abstract attributes, intentions and palettes
Principle: the user expresses **intentions** ("this group red", "these heads
on the drums"), not DMX values. The core translates the intention for each
fixture according to its definition. It is the working model of professional
consoles (grandMA, MagicQ), with a simple interface.

**Color**
- Abstract color model (desired color in a linear space, e.g. linear RGB or
  CIE xyY) converted per fixture type:
  - RGB / RGBW / RGBA / RGBWAUV: additive mixing (with extra channels
    computed by explicit rules, e.g. white at zero for saturated colors);
  - CMY: subtractive mixing;
  - color wheel: nearest slot in a perceptual space (e.g. OKLab);
  - white only / no color: attribute ignored, the rest of the command applies.
- **Optional per-fixture calibration** (correction matrix), because the same
  red differs between brands.

**Position (moving heads)**
- Pan/tilt in **degrees**, using the ranges of the definition and the patch orientation.
- **Fans** over a group according to its order: linear or symmetric from the
  center. A fan is an intention on the group resolved by the core, so adding a
  head to the group re-spreads it.
- Conversion functions tested with property tests (round trip
  degrees ↔ 16-bit DMX within the channel resolution).

**Beam and more**
- Gobo and prism **by name** (from the definition's capabilities); if the
  fixture does not have that gobo, the attribute is ignored and reported.
- Zoom in **degrees** and strobe in **Hz** when the definition allows it,
  raw value otherwise.
- **Virtual dimmer** for fixtures without an intensity channel (scales RGB).
  A **shared dimmer** gets a virtual dimmer too: an 8-bit dimmer channel that
  also strobes ("0–7 closed, 8–134 dimmer, 135–239 strobe, 240–255 open";
  "off" or "full" at its ends alone do not make it shared), or, on a head with
  no dimmer and no color channels, a shutter channel with a dimmer range ("0–4
  blackout, 5–131 dimmer 0–100%, 132–252 strobe, 253–255 open"). Intensity
  merges HTP as a level, and only then becomes a value of the range, so it
  never lands in a strobe. A level of zero, and no level at all (nothing
  playing), give the closed value, or the dark end of the range when the
  channel has none, whatever the channel's default. A range may run from 100%
  down to 0%. The colors of such a head are not scaled. A strobe, open or
  closed value on that channel, from any layer, wins over the dimmer while it
  is set, since the channel cannot do both (strobe goes to a shared dimmer
  channel when the head has no shutter); blackout and a grand master at zero
  close it even then, a value set on the Simple Desk included (the grand
  master does not scale a desk value on it: its bytes are not levels). Move in
  black treats the channel as intensity: an open or strobe value lights the
  head, and is never preset. The range is read from the definition: a QLC+
  range of a shutter or dimmer channel is a dimmer when its name says so
  ("dimmer", "dimming", "intensity", "0–100%", "100–0%"), even when the file
  calls it "shutter open"; it can be marked in the fixture editor.
- A head that cannot be dimmed at all (no dimmer, no color channels, a
  shutter that only opens, closes and strobes) ignores intensity, and says
  so: the scene, cue or programmer value is reported as ignored, and a matrix
  effect over it warns that it cannot dim it.
- **Service channels** (lamp on, reset, etc.) cannot be stored in scenes,
  cues or palettes: they are controlled only through dedicated actions.

**Palettes (in v1)**
- `Palette { id, name, kind: Color | Position | Beam | Intensity, values }`.
- Values are stored **per fixture** (e.g. a position palette remembers the
  pan/tilt of each head) with a generic per-group value as fallback.
- Scenes, cues and effects store **references** to palettes, not copies of
  the values: editing a palette updates every place that uses it.
- When a fixture is replaced with a different model, palettes are
  recomputed from the intention; scenes and cues stay valid.

### 7.5 Functions (FX screen)
- `Scene` — a list of **lights** (groups and fixtures) and, for all of them,
  one group or single fixtures: intentions, palette references or explicit
  values; fade in/out, delays and fades **distributed over the group** (e.g.
  heads lighting up one after the other), different times per attribute.
  A group stays linked: fixtures added to it later are in the scene too. A
  value given to **all lights** covers those added later as well, unless the
  scene says otherwise: then, when lights are added, such values stay with the
  lights it had. A fan or a spread over all lights follows their order in the
  list, each head once. Removing a light removes the values that were only its
  own. Lights named by values from elsewhere (the programmer) join the list.
  Only scene values can target all lights, not cues or the programmer.
  Single channels of a fixture can also be **set by hand** (one DMX byte, or a
  virtual dimmer): they are named by attribute, not by address, so they stay
  valid when the fixture model changes (a channel the new model lacks is
  ignored with a warning). Repeated attributes (two color wheels, several gobo
  or generic channels) are told apart by their order in the mode: a model that
  orders them differently receives the value on another one, without a warning.
  Channels merge whole: setting one byte of a 16-bit channel by hand makes the
  scene drive both, the other at the channel default unless another value of
  the scene sets it (the editor marks it as such). Values apply in order: a
  channel set by hand wins over the older values, and applying a new intention
  or palette releases the channels it writes.
- `Chaser` — sequence of steps with times, direction, mode. A step references a
  scene, a movement effect, a matrix effect, a collection or a chaser (see
  below). An effect runs while
  its step is current, from the start of its cycle, in the effects layer (§8.2).
  The step fade is the crossfade of scenes (also those of a collection step):
  effects start and stop at once.
  A step's hold (start to start of the next) and fade (into it, at its start)
  are its own or, if it has none, the chaser's. `ChaserGoTo` jumps a chaser to
  a step (its place in the show's list, as the runtime position), starting it if
  needed: the step fades in with its own fade and lasts its full hold from then
  (a hold in beats counts from the beat grid, §8.4).
  A step that is a chaser plays that chaser inside the step, on its own steps
  and times (its direction, run mode, shuffle and advance): its first step
  fades in with the fade of the outer step, and when the outer chaser leaves
  the step everything fades out as for any step. One level only: a chaser
  cannot be one of its own steps, a chaser that has chaser steps cannot be a
  step, and a chaser that is a step of another cannot get chaser steps
  (`SetFunction` is refused with a typed error; `Show::chaser_step_error` is
  the rule, also used by the editor's picker). A show file that breaks it
  loads with a warning and the step is dropped. A single shot chaser that has
  gone through its steps leaves the step dark until the outer chaser moves on;
  one set to advance by hand stays on its first step. Next, Previous,
  `ChaserGoTo`, pause, speed and level act on the outer chaser. The running
  functions list the chaser inside and its current step (`playing`). A
  restored state starts the inner chaser again from its start. A chaser step
  holds its place for the outer chaser's hold, or until Next if it advances
  by hand (the container of a DJ set).
  `advance` is `timed` (default) or `manual`: a chaser by hand never leaves a
  step on its own (its holds are ignored, its fades still run) and moves only
  with Next, Previous or `ChaserGoTo`.
  `shuffle` plays all the steps once per pass in a new random order, and
  loops: the direction and run mode do not apply. The first step of a pass is
  never the last one of the pass before (so Next never gives the same step
  twice in a row, unless there is only one). The order of a pass is a function
  of a seed (taken when the chaser starts) and the pass number, kept in
  `shuffle` of the `ActiveFunction`, so that a restored state and the sandbox
  go on with the same steps.
  `on_beat` (default off, *Change on the beat* in the editor) makes the
  changes by hand wait: Next, Previous and `ChaserGoTo` on a **running**
  chaser take place on the next beat of the **show** (not of the chaser's
  own clock, which speed and pause move), strictly after the press (§8.4).
  Presses before that beat
  add up (Next, Next is two steps; Previous cancels a Next); a `ChaserGoTo`
  replaces what was waiting, and Next or Previous after it move from the step
  it goes to. A paused chaser changes at the beat and resumes. Starting a
  stopped chaser, with Next or `ChaserGoTo`, is not delayed. Stopping the
  chaser drops the change; a restored state does not have one armed.
- `CueList` — cues with times, Go/Back/Pause, current cue. Cues play in
  list order; their numbers are labels that stay increasing: a cue inserted
  between two takes the roundest number between them (a whole number if there
  is one, else tenths, else hundredths). Updating a cue from the programmer
  follows the rules of adding values to a scene (same slot replaced, channels
  set by hand that it writes released).
- `MovementEffect` (EFX) — pan/tilt generators; size, speed, phase distributed
  over the group, and:
  - **shape**: circle, eight, line, lissajous, and
    - *polygon* with 3 to 12 sides (flat at the bottom, stretched to the whole
      width and height; four sides is the square older shows had, which open
      as a four-sided polygon),
    - *sine wave* with 1 to 8 waves across the width, played across and back
      along the same wave,
    - *fan*: the heads of the group, from the first to the last, open from the
      center to opposite sides, as far as the width for the outer ones (a
      lone head, or the middle one of an odd group, stays put), and close
      again, at a steady speed, holding up to 40% of the cycle open and
      closed. Turn it with the rotation to open it up and down. Mirroring
      does not apply to it. Choosing it sets the phase to together, so that
      the heads open at the same time (a phase spread opens them one after
      the other);
  - **rotation** of the shape around its center (degrees, counterclockwise);
  - **mirrored heads**: none, every second head, or the second half of the
    group (the middle head of an odd group is not) draw the shape mirrored left
    to right around its center;
  - **run mode**: loop, single shot (one cycle, then the effect stops), or
    ping-pong (forward along the shape, then back);
  - **relative mode**: the shape is added to the pan and tilt that the scenes
    below give each head (in its own orientation; the middle of its range where
    none does), and the center becomes an offset from there;
  - **fade in / fade out of the size**: from nothing to full when it starts
    (also as a chaser step or in a collection), and back to its center when the
    movement itself is stopped (also at the end of a single shot); it is no
    longer listed as playing while it shrinks.
  - **area**: the movement is written on an area of the room instead of in
    degrees. The center is then -1..1 on each axis (0 the center of the area,
    -1 its left or bottom edge, 1 its right or top edge) and the width and
    height are a fraction of the area (1 the whole area). Each head converts a
    point of the shape with its own calibration (`pan = center_pan + x *
    half_pan`, the same for the tilt), and then the orientation, the position
    limits and the DMX conversion apply as always, so the same movement keeps
    its shape in any venue once the area is calibrated again. The shape is
    drawn in the units of the area (a rotation turns it there). A fan opens
    over a fraction of the area. A head of the group without a calibration for
    the area does not follow the movement (it keeps what the layers below give
    it) and the show lists it as a warning. An area movement cannot also be
    relative to the scenes. Without an area a movement is in degrees, as
    before.
  - **focus** (live, per area): a sub-rectangle of the area that the operator
    moves and narrows while the show plays, so every movement on that area
    follows the people (the bar, a corner) with no edit to any effect. It has
    a center (x, y, -1..1) and a zoom (0 to 1, 1 the whole area); the center
    is kept so that the rectangle stays inside the area. A point of the shape
    in the area is `focus.center + point * zoom`. The focus is state of the
    running show: not saved, not undoable, allowed in Show mode. A change
    glides towards its target in the time given with it (milliseconds or
    beats; 0 jumps) and a new target while gliding starts from where the
    focus is. Clients are told the target when it is set and the position
    when it is reached (a glide costs no snapshot per tick). Resetting it goes back to the whole area. Commands follow
    source priority like any control. Known limit: the conversion is linear
    in degrees, so for heads far to the side of a small, distant zone the
    center of the focus can land slightly off; exact aiming needs the
    position of the heads in space (§17).
  A head beyond its pan or tilt range stops at its limit. The editor shows
  where the lights of the group reach and warns when the shape goes beyond
  (for a relative effect, as if the scenes left the heads in the middle).
- `MatrixEffect` — algorithms over a group with a 2D grid: solid color,
  chase, stripes (alternating lit and dark lines), waves, gradients, text, fill (the grid fills with the color over the
  cycle), rainbow (every hue along the axis, scrolling with the cycle, 0.25
  to 4 rainbows across the grid; it is offered only with the color controls,
  and once chosen it rules the dimmer out; a file that has both plays it at
  full level),
  twinkle (a share of the cells lit at random, a new draw eight times
  per cycle, the same every time) (in Rust, in the core), and:
  - **axis**: chase, stripes, wave, gradient, fill and rainbow move across the columns, across
    the rows or out from the center of the grid, in rings (the center is the
    first, and backwards it goes inwards); text always scrolls left;
    backwards, a fill still goes from empty to full, from the other end
    (the bottom row, the right column or the outer ring);
  - **chase width**: the chase lights a band of 1 to 16 lines (cells along
    its axis), which goes on from the first line when it passes the last;
  - **chase tail**: `tail` lines (0 to 32, default 0) behind the band fade
    evenly from the color to the background, each by the steps since the band
    left it: the tail is behind the band whichever way it goes, and there is
    none where it has not been yet;
  - **stripes**: `width` lines of the color then `gap` lines of the
    background (1 to 16 each, default 1), repeating along the axis; every step
    moves the pattern one line on, so with one and one the lines swap between
    lit and dark;
  - **wave**: each wave is `wavelength` cells long, from dark to dark, and
    `gap` more dark cells (0 to 32, default 0: a continuous sine) keep it from
    the next; a cycle moves the waves by one wavelength and one gap;
  - **controls**: the color (every cell gets the color of the pattern, at the
    effect's level of intensity; each light is given it as a scene would give
    it, §7.4: white and amber channels, cyan/magenta/yellow, the nearest slot
    of a color wheel, its calibration), or the dimmer only (every cell gets the
    brightness of the pattern, its brightest component, as intensity; the
    color channels are left to the scenes). Intensity merges HTP (§8.3), so a
    scene that also sets it raises the floor of the effect;
  - **time per step**: the effect is timed by the length of one step, not
    of the whole cycle; the cycle lasts as many steps as the algorithm has
    on the grid of the group (core: `MatrixAlgorithm::steps`): one per line
    along the axis for chase, wave, gradient and rainbow, that plus one for
    fill, `width` plus `gap` for stripes, one per column of text plus the grid width for text, 8 for twinkle
    and 1 for solid. The editor shows the count. (Files that name the old
    `period` load it as the time per step, with no migration.);
  - **run mode**: loop, single shot (one cycle, then the effect stops),
    ping-pong (forth and back, turning on the last step and on the first
    without playing either twice: 1 2 3 4 3 2 1 2 ...);
  - **fade in / fade out of the level**: from nothing when it starts, back to
    nothing when the matrix itself is stopped (also at the end of a single
    shot).
- `Collection` — scenes, movement effects and matrix effects played all
  together. It cannot contain functions that contain others (chasers, cue lists,
  collections): such a reference is ignored with a warning, and a function listed
  twice plays once. Its scenes merge **HTP on every channel** (§8.3); effects
  keep their layer and rules. A collection level scales the intensity of all of
  them.
- Effects work in **physical units** (degrees, normalised RGB/HSV) and are
  converted to DMX only at the end, using the fixture definition (16-bit
  fine channels included).
- All times (chaser steps, effect duration and speed, fades) can be
  expressed **in milliseconds or in beats**, locked to the musical clock (§8.4).
- In the UI, chaser step and fade times and matrix steps are **picked in
  beats**, from 1/32 to 32, doubling (the fade also 0); the cycle of a movement
  effect from 1/2 to 512 beats, doubling (a head never completes a movement
  faster, and a slow sweep can take minutes): in the FX screen and in
  the settings of a virtual console widget bound to the function, which edit the
  function itself. A time in milliseconds already in a show is kept until
  another one is picked.
- **Move in black**: if a head has zero intensity in a cue, the engine moves
  it in advance to the position, color and beam of the next cue in which it
  lights up (can be enabled per cue list and per cue).
- In the FX screen functions are listed by type, each type with its own
  nestable folders; a folder holds one type only. Several functions can be
  **picked together** (Ctrl/⌘-click or Space adds one, Shift-click or
  Shift+Space a range of the rows shown; rows hidden in a collapsed folder
  are left out) and deleted (`RemoveFunctions`) or moved into a folder of their type
  or to the top level (`MoveFunctions`) at once: one undo step, and nothing
  changes if one of them cannot go. In a sandbox the functions playing on the
  live are read-only here too (§8.5).

### 7.6 Virtual console
A tree of widgets. Each widget has: `id`, `kind`, properties (position,
size, label, **color**), bindings (function, input, feedback) and **runtime
state** managed by the core.

Types for v1 (parity with QLC+):
- Containers: `Frame` and `SoloFrame` (only one active child), both with pages
  (see *Frame pages* below).
- Controls: `Button`, `Slider` (playback / submaster / grand master / channel,
  see *Channel faders* below / speed, see *Function speed* below), `Knob`,
  `XYPad`, `SpeedDial` (tap tempo, multipliers). The UI does not offer new
  speed dials: tempo is tapped from the global control. Shows that already
  contain one keep working.
- A `Button` with the action *Resume sync* gives the clock back to the
  suspended tempo source (§8.4): lit while the source drives the clock,
  blinking like a paused one while it is suspended, off with Tap chosen. A
  control can be mapped to the same action.
- Area focus: an `XYPad` bound to an area draws the area and its focus and
  moves the focus center; its `WidgetSetValue` (the zoom fader beside the pad,
  `show_zoom` in the widget properties, default on) sets the zoom with the
  same mapping as the knob; the client hints when the zoom is 1 (the focus
  cannot move) or no movement on the area plays (`area_is_driven`, core); a `Knob` bound to an area sets its zoom; a button
  resets the focus or recalls a saved one (center and zoom stored in the
  widget), lit while the focus is there. Their glide is set in the widget. They hold the focus of their area for the operator, like the direct commands, so automation cannot take it back.
- Playback: `CueListWidget`, `AnimationWidget` (live control of a movement
  or matrix effect, see *Animation widget* below).
- Informational: `Label`, `Clock`.

**Behaviours** (e.g. SoloFrame exclusivity, cue advance) are core rules, not UI rules.

Only these widgets act on a function: buttons that act on one (`Toggle`,
`Flash`, `Restart`, `Pause`, `Speed`), playback,
submaster and speed sliders, knobs without an area, `CueListWidget` and
`AnimationWidget` (`uses_function`, core). Design mode offers the function only
there. Any other widget keeps the function it had, which does nothing until a
change of action, mode or area uses it again.

**Button actions on a function.** Besides `Toggle` and `Flash`, a button can
be bound to a function with these actions (all core rules, mappable to MIDI
like any button, allowed in Show mode, not undoable, not saved):
- **Restart**: starts the function from the beginning. A running one is
  stopped and started again with the same level (a chaser goes back to its first
  step, an effect restarts its cycle, a single shot plays again); a stopped one
  just starts. In a `SoloFrame` it stops the other children like `Toggle`.
- **Pause**: toggles the pause of the running function, frozen where it is: an
  effect keeps its phase (beat-locked ones too: the cycle resumes where it
  stopped, not on the beat grid of the moment), a chaser keeps its step, its
  fade and the time left in its hold, a cue list keeps its auto-follow time. A
  change of tempo while it is paused (BPM, tap, MIDI clock) neither moves it
  nor counts in the beats it waits. Stopping or restarting a paused function
  fades it out from where it is frozen. A function that is not running is an
  error. The button is lit as **paused**
  (`WidgetLight::Paused`) while the function is paused and off otherwise.
- **Next / Previous** (`StepFunction`, sent by the cue list widget, there is
  no button action for them): the next or previous step of a chaser, or cue of a
  cue list. A chaser steps through its list in
  order and wraps only when it loops (a single shot or a ping-pong chaser stays
  on the first and the last step); a shuffled chaser follows its random order
  and always wraps, Previous going back in the order of the current pass
  (past its first step, to the last of that pass); the step fades in with its own fade and
  lasts its full hold (a hold in beats counts from the beat grid, §8.4). On a
  paused chaser it resumes: from the step it goes to,
  or from where it was on the first or last step it stays on; the step it
  leaves fades out from where it was frozen. A cue list does what its Go and
  Back do (Next on a stopped one starts it; Previous on the first cue stays
  there). Any other kind
  of function, or Previous on a function that is not running, is an error.
- **Speed**: sets the speed of the running function to the button's factor
  (`speed` in the widget properties, default 1; the UI offers ¼, ½, 1, 2, 4).
  Lit while the function runs at that speed. A function that is not running
  is an error.
- **Release all** (see *Channel faders*) only releases the channel faders of
  the console, never the channels set in the Simple Desk, which has its own
  clear.

**Palette buttons.** A button can apply a palette to a group live, without
a scene: action `Palette` (press applies, press again removes) or
`PaletteFlash` (applied while held). The button names the palette, the group
and a fade (`palette`, `group`, `fade` in the widget properties, milliseconds
or beats, default 0). All core rules, mappable to MIDI, allowed in Show mode,
not undoable, not part of the show.
- The values are those of the palette for each member of the group (its own
  entry, otherwise the generic one, fans spread over the group order),
  converted as scene values are (calibration, orientation, physical to DMX).
  They go into the **live palettes** layer (§8.2), above effects and below the
  programmer: a color palette button overrides a running color effect and the
  scenes, while the programmer, the preview and the raw channels stay above it.
- Inside the layer intensity is HTP and every other attribute is LTP: the
  button pressed last wins on the channels it writes. Removing one gives each
  of its channels back to the latest other applied button that writes it, or
  to the layers below.
- The fade applies both ways: intensity fades from 0 in and to 0 out, other
  fadeable channels from what was there to the palette and back to what is
  below; channels that cannot fade (wheels, gobos) switch when the button is
  pressed and stay until the end of the fade out. Pressing again during the
  fade out applies it again from where it is.
- The button is **lit** while it is applied (not during its fade out). Which
  buttons are applied is runtime state, published to clients and restored
  after a restart without fade. A `Palette` press without a palette or group,
  or naming unknown ones, is an error.
- In a `SoloFrame`, pressing any child removes the palettes of the other
  children and a palette button stops their functions. `StopAll` removes the
  applied palettes too, with their fades. Editing the palette or the group
  updates an applied button at once; changing or deleting the button removes
  it at once.
- For a color palette the button takes the palette color on screen unless it
  has its own color.

**Function speed.** Every running function has a speed, a runtime factor
(`speed` in its `ActiveFunction`, default 1; the core accepts 1/16..=16,
finite, anything else is an error), set with `SetFunctionSpeed { id,
speed }`, a `Speed` button or a `Slider` in **Speed** mode (bound to the
function; its value 0..1 maps to ¼..4 on a log scale, ½ is 1). All core
rules, allowed in Show mode, not undoable, not saved; it is part of the
runtime state, restored after a restart, and goes back to 1 when the
function stops.
- It scales everything the function plays in time: effect cycles, chaser
  holds and fades, cue fades and auto-follow times, and what a chaser step or
  collection plays (they inherit it). ×2 plays twice as fast; for times in
  beats twice per beat period, still locked to the global tempo (§8.4).
- A change of speed never makes the function jump: each running function
  has its own clock, which runs at its speed from where it is. A pause is
  that clock stopped. At speed 1 the clock is the show clock. Speeds that
  are powers of two are exact: an effect in beats that goes 1 → 2 → 1 with
  the changes on beats is back on the beat grid.

**Cue list widget.** A `CueList` widget is bound to a cue list **or a chaser**
(the picker offers both). It shows the function's name and where it is (`Cue
3`, or `Step 2/5 · name of the step's function`; a shuffled chaser counts
its place in the current pass) and has four buttons: **Previous**, **Next**,
**Pause** and **Stop**; Previous, Pause and Stop are disabled while the
function is stopped. Previous and Next send
`StepFunction { id, forward }` (see *Next / Previous* above: a cue list
does Back or Go; a chaser steps through its list, waits for the beat if it
has `on_beat`, and Next on a stopped function starts it); Pause sends
`CuePause` (it pauses or resumes any function) and Stop `StopFunction`. `StepFunction` is a runtime command: allowed in Show mode,
not undoable, not saved, mirrored in the sandbox like `CueGo`. Next blinks
(paused light) while a change waits for its beat. The body of the widget does
nothing when clicked. Each control is mappable to MIDI/OS2L/keyboard
(`InputTarget::StepList { widget, control }`, `control` being `previous`,
`next`, `pause` or `stop`; edge triggered like the page buttons, ignored when the
widget is not visible); a mapping of the whole widget (`InputTarget::Widget`)
keeps meaning Next. On a controller, Next is lit as paused (blinking) while a
change waits for its beat, Pause while the function is paused and Stop while
it runs (§10.1).

**Animation widget.** An `AnimationWidget` bound to a movement or matrix
effect controls it live: Start/Stop, its speed (as above) and, for a
movement, **size** (scale of width and height, 0..2) and **opening** (the
width of a fan, 0..2); for a matrix, **color 1** and **color 2** (the two
colors of the pattern, in the order the matrix editor carries them:
color/background, from/to), **chase width** (1..16), **spread** of a
rainbow (0.25..4) and **level** (0..1, scales its output). The widget shows
only the controls the effect has (no colors in dimmer mode or for a
rainbow, chase width only for a chase, spread only for a rainbow, opening
only for a fan) and a **Reset**.
- These are **live overrides**, not edits: runtime state kept per function
  (`effect_overrides` in the runtime state, published to clients, also for a
  stopped function), set with
  `SetEffectOverride { id, value }` (value: the control and its value) and cleared with
  `ResetEffectOverrides { id }`. Values are clamped to the ranges
  above. They are not saved and not undoable; the saved effect never
  changes, so the FX editor shows the saved values. Reset goes back to them.
- Overrides are kept while the show runs, also while the function is
  stopped and when it starts again (a tweak survives re-triggering), until
  Reset or a show load. They are restored after a restart. They apply
  wherever the function plays (alone, as a chaser step or in a collection).
- Each control is mappable to MIDI/OS2L (`InputTarget::Animation { widget,
  control }`), the continuous ones with soft takeover like faders (§10.1);
  colors are not continuous: they are set from palette color presets.

**Movement patterns and frame.** An Animation widget bound to a movement can
carry more movements, its **patterns** (`props.patterns`, at most 16, the
bound function first and in the list once; an Animation widget on a matrix has
none). The widget's panel has one list, **Animations**, of movements only: the
first is the bound function and the rest are the patterns, so choosing one or
several is the same gesture (removing the first promotes the next). A widget
already bound to a matrix in a saved show keeps working, but the panel no
longer binds a matrix. It is the operator's live control of "what the heads draw, and where":
- **Pattern buttons**, one per pattern (named after the function), are
  exclusive like a solo frame: pressing one starts it and stops the other
  patterns of the widget; pressing the one that plays stops it. The
  **selected** pattern is the one pressed last (runtime state per widget, not
  saved, the first pattern after a show load); Start/Stop, speed, size and
  opening act on it. A pattern button is lit while its function runs, also
  from a chaser step or a collection.
- The **pad** draws the selected pattern as the movement editor previews it
  (core, through `klight-wasm`) with the same handles: dragging the center
  moves it, the right and top handles set its **width** and **height**. These
  are four new live overrides of a movement, **center** (pan, tilt),
  **width** and **height**, in the units of the movement: degrees for a movement in degrees,
  the offset from the scenes for a relative one, -1..1 and a fraction of the
  area for one on an area; clamped to the ranges of the movement editor.
  **Size** still scales width and height on top of them. Rotation and phase
  are not on the pad.
- The **frame** (center, width, height) belongs to the widget, not to one
  pattern: set from the pad, the core writes it to every
  pattern of the widget at once (`SetAnimationFrame { widget, value }`), so a
  new pattern starts where the previous one was drawn. The patterns of one
  widget must therefore share their units: all in degrees, all relative, or
  all on the same area; the command is refused with a typed error listing the
  patterns that differ from the first one. A pattern whose function is gone
  or is not a movement is skipped, as a widget bound to a missing function
  does nothing. **Reset** on the widget clears the overrides of every
  pattern (`ResetEffectOverrides` for each).
- They are ordinary live overrides (see above): not saved, not undoable,
  allowed in Show mode, kept per function and restored after a restart. The
  pad follows the finger with no glide.
- In a sandbox (§8.5) each pattern is detached on its own. A pattern press of
  the live is followed even when the pressed pattern is detached: that pattern
  keeps what the user left, the others stop as on the live. The widget is
  marked detached when any of its patterns is, and its **Follow live** gives
  all of them back.
- On a controller, the existing controls of the widget (Start/Stop and its
  light, Reset, speed, size, opening) act on the selected pattern, and Reset
  clears every pattern. Start/Stop starts or stops only that pattern: the
  exclusivity is that of the pattern buttons, so a pattern started from
  elsewhere (a chaser, a collection) can play with it. The selection is the command
  `SelectAnimationPattern { widget, function }` (a function that is not one
  of the patterns is a typed error), sent by the pattern buttons. Mapping the
  center, width, height and the pattern buttons themselves to a controller is
  not part of this version.

A button is **lit** while its function runs (`Restart` is momentary and never
lit; `Pause` is described above). It is also lit while a running
chaser step or collection plays its function (paused state if that one is
paused), both on screen and on controller LEDs; pressing it still starts or
stops the function itself.

**Frame pages.** A `Frame` or `SoloFrame` has N pages (default 1), optional
page names and a *circular* flag. Its header shows ◀ ▶ and "2/4" (or the page
name); not circular, the buttons stop at the ends, circular they wrap. The
**current page of every frame is core runtime state**, shared by all clients,
not saved, not undoable and allowed in Show mode (commands `FramePageNext`,
`FramePagePrevious`, `FrameSetPage`; a page out of range is a typed error).
Every frame starts on page 0 when the show loads.
- A widget belongs to a page of its parent (`props.page`). Only the widgets of
  the current page are **visible and active**; a frame on a hidden page hides
  all its children, recursively. The core refuses to press or move a widget
  that is not visible (releasing is always allowed, so a flash button held
  while the page changes lets go). A solo frame is exclusive among **all** its
  children, on every page: pressing a button stops the functions of the other
  children even when their page is not showing. A show file with a widget on a
  page its frame does not have loads with a warning (such a widget can never be
  shown).
- Functions started from a page keep running when the page changes; buttons on
  the new page light for what is already running.
- A fader that is brought back by a page change takes over softly (§10).
- Design mode: setting `pages` below the current page clamps it; the edit is
  refused, listing the widgets, while widgets still sit on a page that would
  go away. New widgets go on the current page of the frame they are added to.

**Channel faders.** A `Slider` in **Channel** mode sets DMX channels directly.
It writes the same **raw channel layer** as the Simple Desk (§8.2), with the
same rules: it overrides scenes, effects, programmer and preview, grand master
and blackout still apply to intensity channels, position limits to pan and tilt.
- **Binding** (widget property `channel`): a **fixture channel** (fixture and
  channel index in its mode, so it follows a fixture that is re-addressed), the
  **same channel of a group** (attribute, with its occurrence when a mode has
  several, as scenes name channels set by hand: one fader drives it on every
  member; a member without it is left out, with a warning), or a **raw DMX**
  address (universe and address: that byte only). The core turns bindings into
  addresses when the show compiles. A bound coarse channel with a fine one
  drives both (0..1 → 0..65535). A console edit is refused if a binding it adds
  or changes names an unknown fixture, channel, group or universe; removing a
  fixture, group or universe unbinds the faders that named it (undo restores
  them).
- **Taken on first move.** A channel fader does nothing until it is moved; then
  it holds its channels and is shown **taken** (lit). Loading a show or creating
  a fader takes nothing. Changing what a taken fader drives (binding, mode,
  patch, group members) releases it; deleting it does too.
- **Release** returns the channels to what the layers below give. A fader has an
  optional **release fade** (`release_fade`, milliseconds or beats picked as
  other console times, default 0): the output moves from the held value to the
  value below, then the channel is free. The fader is not taken as soon as the
  release starts. One fader or every channel fader inside a frame is released by
  `ReleaseWidgetChannels`, all of them by `ReleaseAllWidgetChannels`; buttons do
  the same with the actions **Release bank** (the faders of the button's frame)
  and **Release all**. Both leave the channels set in the Simple Desk alone. A
  controller can press those buttons, and the release button of each fader
  (§10).
- **Shared with the Simple Desk.** The last one to touch a channel wins. The
  desk shows which fader holds a channel; releasing it there (one channel, the
  universe or the whole programmer) frees it at once. A fader that holds no
  channel any more is not taken.
- Which faders are taken is runtime state: published to clients, restored after
  a restart (a release that was fading stays released), not part of the show,
  not undoable, allowed in Show mode.

**Position pad.** An `XYPad` with a `group` and no `area` sets the pan and tilt
of the members of the group by hand. It is a channel fader for two channels
(§7.6, same raw channel layer, same rules):
- Across (`x`, 0..1) is the **pan** channel, up (`y`, 0..1) the **tilt**
  channel of every member, over their whole DMX range (0..1 → 0..65535 for a
  16-bit channel). Orientation is not applied, as for any raw channel; the
  position limits still apply (§8.2). Pointing in a direction is the focus of
  an area, not this.
- It is taken on the first `WidgetSetPosition`, and released like a channel
  fader: its ↺ button, `ReleaseWidgetChannels`, *Release bank*, *Release all*,
  with its `release_fade`. A release moves each channel from its value to what
  the layers below give. A controller key mapped to its release releases it,
  and its LED shows it taken. It appears among the faders of the runtime state:
  `taken`, `level` (where pan was put) and `tilt` (where tilt was put), so
  every client draws it where it is; restored after a restart and followed by
  a sandbox like a fader (§8.5), both axes.
- A member without pan or tilt is left out with a warning; a group without
  either, or none, leaves the pad driving nothing: a move is refused. Removing
  the group unbinds the pad and frees its channels. The core says which groups
  can drive a pad (lights with both pan and tilt); the UI offers only those.
- An `XYPad` with an `area` is a focus pad (above) and ignores `group`.

**Fader names.** A slider says what it moves. When a console edit changes that
(its channel binding, its function, or its mode) the core gives it the name of
what it moves now, in the same undo step: "fixture · channel" for a channel of a
fixture (with its place in the mode when two have the same name, "(fine)" for a
fine byte alone), "group · channel" for a channel of a group, "DMX
universe.address" for a raw address, the name of the function for a playback or
submaster fader, and "Fader" when it moves nothing that has a name. It only
replaces a label the operator has not chosen: an empty one, "Fader", "Fader N",
or a name this rule or a bank gives for what the slider moved before. A label
changed by the same edit is kept. Renaming a fixture, group or function later
renames no fader.

**Fader bank.** `AddFaderBank` creates, in one undo step, a plain `Frame` with N
(1 to 64) sliders in the chosen mode and size, laid out in rows of up to eight.
There is no new widget kind: afterwards they are ordinary widgets. The sliders
can be bound at once to: the same channel of each member of a group (fader *i*
on member *i*), consecutive channels of a fixture (a 16-bit channel counts
once), or a list of functions (fader *i* on function *i*, in Playback or
Submaster mode). More faders than there are members, channels or functions are
refused.
- **Pages.** The frame has 1 to N pages (never an empty one). The faders are
  spread over them in order, as evenly as they go, the first pages taking one
  more when it does not divide. A channel bank has a **Release bank** button on
  every page (it releases the faders of all of them). So 32 faders on 4 pages
  put 32 channels on an 8-fader controller.
- **Names**, given by the core so that the operator knows what each fader
  moves. Channel of a group: the frame takes the name of the channel and each
  fader the name of its fixture (with the number of the head, "Bar · 2", when a
  fixture has more than one fader). Channels of a fixture: the frame takes the
  name of the fixture and each fader the name of its channel (with its place in
  the mode when two have the same). Functions: each fader takes the name of its
  function. Unbound faders are "Fader 1…N" and, like a bank of functions, their
  frame is "Fader bank". The names are ordinary labels: renaming the fixture or
  function later does not change them.

**Map mode.** A toggle of the design toolbar (Design mode only, with full
permission). While on, each widget shows how many mappings it has, and
clicking a widget selects it and starts MIDI learn for it at once; clicking
another cancels that learn and starts a new one. Release buttons, page buttons
and animation controls are still mapped from the property panel. The mode is
local, not saved, and ends with Design mode or when leaving the screen. The
Devices screen opens the console with it on.

**Design mode editing.** Widgets, inside frames too, are resized by dragging
their bottom right corner, always in steps of 10 px; moving snaps to 10 px while
the **grid** is on (a toggle of the design toolbar, on by default; off, a move
is 1 px). The operator can **select several widgets** (click, Shift-click, a
rubber band) and move them together. The selection and the clipboard belong to
the client; every change they cause is one core command and one undo step,
and every rule below is computed by the core (§3).
- **Paste** (`AddWidgets`): copies of widgets with their children, with new ids,
  the same bindings and settings, their top left at the given place of a frame
  (a page of it) or of the console. **Input mappings are never copied**: they
  belong to the widget they were made for. A paste whose copy names a function,
  area, fixture, channel, group or universe that no longer exists is refused.
- **Move** (`MoveWidgets`): widgets move by the same offset, keeping the shape
  of the selection (the offset is limited so that none goes above or left of
  its frame). A widget selected together with its frame moves with the frame.
- **Align and distribute** (`ArrangeWidgets`): left, right, top, bottom, center
  (horizontal or vertical) of widgets that share a frame and a page; with three
  or more, they can be spread at equal gaps between the first and the last.
- **Duplicate** (`DuplicateWidgets`): *count* copies (1 to 64) of the widgets,
  copy *i* shifted by *i* times an offset, in the same frame and page; a row is
  an offset to the right, a column an offset down. Each copy may also take the
  **next binding**, *i* steps on, for the widgets selected (never their
  children): the next **function** of the same folder, in the order of the FX
  tree (functions and folders are listed by name in natural order, case
  ignored, "Scene 2" before "Scene 10", ties by id); the next **channel** of
  the fixture (a 16-bit channel counts once) or the next address of a raw
  binding; the same channel of the next **member** of a group. A fader or
  button whose label was the name of its old function takes the name of the new
  one. More copies than there are functions, channels, addresses or members
  are refused, and nothing is created.

**Design / Show** mode at core level: in Show mode commands that modify the
structure are rejected. Switching to Design from remote clients requires a PIN.
The **sandbox** (§8.5) edits like Design mode while the live stays in Show mode.

### 7.7 Commands
Exhaustive, serialisable `enum Command`, with a `CommandSource` (local UI,
remote client with id, MIDI device X, time source, automation,
internal). Every command is validated before being applied; an invalid
command produces a typed error, never a panic. Show editing commands support
undo/redo.

**Source priority**: every `CommandSource` has a priority. The operator (UI,
controller) always takes precedence over automation: a manual action on
a control overrides what automation is doing on that control until the
operator releases it.

### 7.8 Stage layout
A plan of the venue seen from above, used only to draw the output (§13
*Stage*): it never changes what is sent to the lights.
- `StageLayout { width_m, depth_m, fixtures: Vec<StagePlacement> }`: the size
  of the plan in metres (finite, greater than zero).
- `StagePlacement { fixture, x_m, y_m, height_m, rotation_deg, mount,
  pitch_deg, roll_deg }`: where a patched fixture is in space and how it is
  turned. `x_m, y_m, height_m` is the mounting point (where the yoke or the
  bracket attaches); `mount` (hung or standing) is the base orientation and
  the three angles are relative to it. Finite numbers; at most one placement
  per fixture, and only for patched fixtures. Show files before schema 8 have
  no pitch and roll: they read as 0 and the beam does not change.
- Orientation: Euler angles in degrees, order yaw (`rotation_deg`) → pitch →
  roll, each about the axis the previous one left (`R = Rz(yaw) · Rx(pitch) ·
  Ry(roll)`; `x` right, `y` towards the audience, `z` up). A head hung on the
  side of a truss is `Hung` with a pitch of 90°. Writings that mean the same
  pose (`Hung` with a roll of 180° and `Standing`) give the same pose matrix.
  The core is the only place where angles and matrices are converted
  (`klight-fixtures::pose`, exposed by `klight-wasm`); going back from a
  matrix returns the writing closest to the previous angles, so values do not
  jump at pitch ±90° (gimbal lock). The size of the body comes from the
  `.qxf` `Physical/Dimensions`. The core also spreads heads evenly along a
  line (`layout_line`).
- It is show data: saved with the show, edited only in Design mode, undoable.
  Deleting a fixture removes its placement in the same undo step. A fixture
  with no placement is not drawn.
- What a light looks like is decoded from the DMX output by a pure core
  function, the inverse of the intention → DMX conversion (§7.4): color,
  intensity, pan and tilt in degrees, beam angle, strobe rate. The client
  calls it through `klight-wasm` on the frames it receives, so the
  visualizer shows exactly what the engine sends and adds nothing to the tick
  loop.
- The beam of a moving head is computed by the core in space (origin,
  direction, cone angle), the same for every view; each view projects it (the
  top view: direction on the plan, how much of it is seen from above, and the
  pool of light where the cone meets the floor, an ellipse in metres). At the
  center of pan and tilt the beam leaves along the mount axis: straight down
  for a hung head, straight up for a standing one; tilt leans it towards the
  heading `rotation + pan` for a standing head and `rotation − pan` for a
  hung one (it is the standing head turned over, so seen from above its pan
  turns the other way, as on a real fixture). The beam is the direction in
  the frame of the head turned by the pose matrix, so the body and the beam
  of a 3D view always agree, and equivalent writings of a pose give the same
  beam. A height below the floor is treated as the floor. The marks of the
  plan that show how a body is turned (where tilt leans the beam at pan 0,
  where the cells of a multi-head fixture are) also come from the pose. The
  row of cells is laid flat on the plan at its full length, in the direction it
  has seen from above, so the cells of an upright bar are not drawn one over
  the other; an upright row runs up the plan, its highest cell at the top.
  Each pool stays where its cell in space lights the floor: the beam is
  drawn from the cell laid flat to that pool. How long a beam that does not light the floor is
  drawn, and how small or faint a pool may get, are choices of the view.
  Pitch and roll turn the whole beam; with both at 0 the result is the one of
  a level fixture.
- The placement stores what §17 *3D pointing* needs (position, height, the
  three angles, mounting), but v1 computes no output from it.
- **3D view.** A second client view of the same data: the heads as simple
  models with a cone of light, in space, free camera. The models are
  primitives drawn by the view (no model files): a hung fixture has a clamp
  on the truss side, so that hung and standing can be told apart at a glance;
  a moving head has a flat base, a yoke and a head with a light lens that turn
  with pan and tilt, taken from the core (`head_frames`: the rotations of the
  yoke and of the head, in the look buffer); any other fixture keeps its box.
  The beam of a moving head leaves from its lens (the origin in the look
  buffer, from `lens_offset`), not from the mounting point; the 2D plan keeps
  the mounting point. It is a client like the 2D
  plan: it reads the DMX frames and the show, and edits only by sending
  `PlaceFixtures`; it lives in the UI, never in the engine, and adds nothing
  to the tick loop. Position, orientation, body size, beam origin and
  direction, cone angle, colour and intensity all come from the core through
  `klight-wasm` (the beam in space of any lit head, a fixed one included: it
  points along its mount axis); the view only chooses how long a beam is
  drawn and how a strobe looks. Three.js (MIT) is loaded on demand, only when
  the view is opened.
- **Cost of the 3D view.** `SubscribeDmx` carries an optional `max_rate_hz`:
  the API server skips frames in between for that connection (the latest
  frame always wins; other connections are unaffected), outside the tick
  loop. The view is a per-client setting, never show data: *off*, *low*
  (15 fps) or *high* (30 fps), kept in the browser; it is **off by default
  on a remote client** (any client not on the machine of the engine). The
  budget is at most 4 ms of CPU per rendered frame with 200 fixtures on a
  desktop; it renders on demand (when nothing changes, nothing is drawn). A
  client with no WebGL, or that loses the context, gets a notice and the 2D
  plan.
- **3D placement editor.** In Design mode with full permission, a fixture is
  selected by clicking its body or just next to it (shift adds) and moved or turned with a
  gizmo, snapped to the grid and to 15°. A drag is a preview on the client
  only; the release sends **one** `PlaceFixtures` (one undo step). A turn is
  composed as a matrix and the core gives back yaw, pitch and roll (closest
  to the previous ones). In Show mode, or without permission, the view is
  read-only. On a touch screen there is no gizmo: the numeric inspector of
  the Stage panel edits height, yaw, pitch and roll of the selection.

- **3D pointing.** A pure core function `solve_pan_tilt(placement, pivot,
  ranges, target, previous)` is the inverse of the beam computation: the pan
  and tilt (degrees from the center, in the frame of the show) that make a
  head point at a point in space. It aims from `pivot`, where the beam turns
  (the tilt axis of the head's cell): the beam drawn from the lens lies on a
  line through it, so it goes through the target. A direction has two writings (`(pan, tilt)` and
  `(pan ± 180°, -tilt)`, more with a wide pan): it gives the one inside the
  travel of both channels and closest to the angles the head has now, and
  nothing when there is none or the head cannot move. The decoder exposes it
  per head (`StageDecoder::aim`) and `klight-wasm` to the UI. In the 3D view
  the **Point** tool (any client that may operate) aims the selected heads at
  a click on the floor, with one `ProgrammerSet` of a `Position` per head: it
  is an ordinary programmer value, so it is never part of the show, follows
  the programmer's rules, and a head that cannot reach the point is reported.
  The areas and their focus (§7.5) keep their own, linear model.

---

## 8. Engine (klight-engine-core)

### 8.1 Tick loop
- Fixed rate **44 Hz** (configurable), on a dedicated high-priority thread.
- **Injected clock** (`trait Clock`): real in production, virtual in tests.
- On every tick:
  1. Drain the command queue (with a per-tick limit to avoid starvation).
  2. Apply the commands and publish a new snapshot if the state changed.
  3. Advance the active functions (fades, chasers, EFX, matrices).
  4. Compute levels and merge.
  5. Publish the frame of each universe to the output drivers (atomically
     replaceable buffer: the driver always takes the latest frame).
  6. Publish state events to the API and input feedback (non-blocking; if a
     consumer is slow, intermediate updates are dropped).
- **No allocation** in the hot path after warm-up (preallocated buffers).
  To be verified by a test using a counting allocator.
- Measure and expose the tick **jitter** (min/avg/max/p99).

### 8.2 Layers (bottom to top)
1. Base cues / scenes / chasers
2. Effects (EFX, matrices)
3. Live palettes: palettes applied by console buttons (§7.6)
4. Programmer (Simple Desk, manual changes)
5. Preview: scene values an editor is trying out (`SetPreview`), replacing what
   the layers below give those channels. It is not part of the show or of the
   saved state, only exists in Design mode, and ends by itself unless sent again
   within 3 s, so that an editor that goes away leaves nothing on the lights.
   In the sandbox (§8.5) it reaches only the sandbox engine.
6. Grand master and blackout

Raw channels, set in the Simple Desk or held by console channel faders (§7.6),
stay above the preview. A raw channel being released with a fade moves from its
value to what the layers below give (a 16-bit channel as one value).

### 8.3 Merge
- Intensity: **HTP**. Other attributes: **LTP** with per-layer priority.
- A scene started after others stops those it **covers entirely**: it writes
  every channel they write and wins on each (LTP: it is the last; HTP: its
  value is not lower), so they would show as running with nothing left in the
  output. They fade out under it with their own times, and the buttons, rows
  and controller LEDs of them go off. Stopping the new one does not bring them
  back. A scene that leaves a channel of the older one free, or is lower on an
  HTP channel, stops nothing. Only scenes started on their own are compared,
  not chasers, cue lists, collections or effects. A restarted scene is
  compared at the level it keeps. Exceptions: a *Flash* button stops nothing
  (released, it gives back what it covered), nor does restoring a saved
  state, and in a sandbox the scenes the user detached are left alone (§8.5).
- Exception: among the scenes of one collection **every channel is HTP**, the
  highest value wins (pan, tilt and wheels included). The result then merges
  with the other functions by the rules above.
- **Position at rest**: pan and tilt that nothing sets any more stay where they
  last were, instead of going to the default of the fixture: after a movement,
  a scene, a palette, the programmer or a raw channel (Simple Desk, channel
  fader, position pad) ends or is released, and after *Stop all*. A fade of a
  scene or of a palette starts from there. As soon as a layer sets them, it
  commands. A preview (§8.2) leaves nothing behind: after it they go back to
  where they were. An edit of the show keeps the place of the fixtures that
  remain, and a sandbox opens with that of the live. It is not saved: a start
  of the engine begins from the defaults. Every other channel that nothing
  sets goes to its default.
- Properties to guarantee with property-based tests, for example:
  - HTP never produces a value lower than any of its inputs.
  - Blackout → all intensity channels at 0, always.
  - Pan and tilt are never outside the position limits of their fixture,
    whatever the layers and the raw channels ask.
  - Grand master at 0 → no intensity > 0; it does not touch pan/tilt.
  - Fade: value always between start and end, monotonic, reaches the
    target exactly at the end of the time (release fades of raw channels
    included).

### 8.4 Musical clock
- First-class concept in the core: **BPM, beat, bar, phase**.
- **Tempo source**, chosen by the operator in a menu, one at a time: **Tap**
  (the default), **MIDI clock**, **Ableton Link** or **OS2L** (the beats of DJ
  software, §10.3). Only the chosen source drives the clock: reports of any other
  one are ignored. The choice is runtime state, not part of the show: opening
  the software starts on Tap; a restart by the supervisor after a crash keeps
  the choice.
- **MIDI clock is filtered.** The tempo is fitted over the last two beats of
  pulses (least squares), smoothed, and changes smaller than 0.05 BPM are
  ignored, so the jitter of the pulses (a few ms on a loaded USB host) does not
  make the tempo or the phase wander; a real change of tempo is followed within
  a few beats.
- **The operator wins.** With an external source chosen, a tap or a BPM set by
  hand takes the clock over and **suspends** the source, with no timeout, until
  the operator **resumes** it (the Sync button, a virtual console button or a
  mapped control) or chooses a source in the menu. Automation can neither take
  over nor change the source.
- **Ableton Link** is receive only: KLight follows the tempo and the beat phase
  of the session (its quantum is the bar) and never proposes a tempo of its
  own. No start/stop sync. Tempo changes and small phase errors (up to a
  quarter of a beat) are followed without the beat ever jumping; larger ones
  are aligned at once, always forward. With no other peer, nothing is reported.
  KLight joins the Link session only while Link is the chosen source; whoever
  starts a session sets its first tempo.
- **OS2L** sends one message per beat, with the tempo and the number of the beat
  (its remainder by the bar is its place in the bar). The tempo is followed
  without the beat ever jumping. A phase error up to a quarter of a beat is
  corrected by halves over the following beats, so that the jitter of the network
  barely moves the phase. A larger one is aligned at once, always forward, when
  the clock is locking, when the message says the beat changed, or when two
  messages in a row agree on it; a single message that is late moves nothing.
  The source is lost after two and a half beats without a message (at least
  one second).
- If the chosen source is lost, the clock **keeps running at the last known
  BPM** (freewheel) and reports it in the status bar; it never stops.
- Chasers and effects with times in beats stay locked to the phase.
- **Changes by hand on the beat.** A chaser with `on_beat` takes Next,
  Previous and `ChaserGoTo` on the next beat of the show's beat count, the
  same count the bars come from (§7.5).
- **On the beat grid.** A chaser step or an effect cycle timed in beats starts
  counting on the grid: when the function starts or restarts, when a step is
  entered by hand (Next, Previous, `ChaserGoTo`) and when it follows a step in
  milliseconds, its count begins on the nearest beat (the nearest multiple of
  its time, if that is shorter than a beat). The first step or cycle so lasts
  between half and one and a half of its time, and the steps and cycles fall
  on the beats of the clock. A tap is a beat (the clock is aligned so that it
  falls on one), so the steps of every chaser and the cycles of every effect in
  beats that is running fall on the taps, and on the beats of an external
  source. A step in milliseconds lasts its full time from when it starts; an
  effect played as a chaser step counts from the start of its step. A
  function running at a speed other than 1, or resumed from a pause, counts on
  its own clock and is not realigned until it restarts.
- Test: with a virtual clock, a chaser at 1 step per beat at 120 BPM changes
  step exactly every 500 ms; a BPM change causes no phase jump.

### 8.5 Sandbox
Editing during a live show without touching the lights (what other consoles
call *blind*). The output stays the show's: running chasers, effects and
movements go on; meanwhile the user creates and edits functions, widgets and
mappings as in Design mode, and sees the result only in the visualizers.

- **One sandbox**, global. Entering it needs the same permission as Design mode
  (full permission; PIN from remote clients). While it is open the live engine
  stays in **Show mode** (its structure is frozen, §7.6), Design mode cannot be
  entered, and only the client that opened it works in it; the other clients
  stay on the live and see in the status bar that a sandbox is open. A client
  with full permission can take over or discard a sandbox whose owner went
  away (a reloaded page does not lose the work).
- **A second engine.** The sandbox is another instance of `engine-core` on a
  copy of the show and of the runtime state, taken on entering. It runs on its
  own thread at a lower priority than the live tick, with its own panic
  handler; its output goes only to the visualizers and the channel monitor,
  **never to the output drivers**. It may skip ticks when late. A failure of
  the sandbox engine never reaches the live engine: the supervisor restarts it
  from a new copy of the live plus the sandbox command log. The live code path
  does not change while a sandbox is open.
- **Mirror of the live.** After entering, every command applied by the live
  engine is applied to the sandbox engine too, with the same musical clock, so
  what runs on stage runs in the sandbox, in step. The user's work goes on top,
  and what the user has *detached* (below) no longer follows.
- **The user can do everything, except change what plays on the live.** In
  the sandbox the user edits and runs anything, as in Design and Show mode. The
  only thing refused is to edit or delete a function active on the live, or
  what it uses (steps, scenes, palettes, groups, fixtures), since the commit
  would change what is on stage; such a function can be duplicated. Fixtures
  have their own rule (*Fixtures in the sandbox*, below). Console
  widgets bound to a function active on the live cannot be edited, moved or
  deleted, but they work. If the live starts a function the sandbox has
  changed, the commit is refused while it runs, naming it.
- **Running what the live plays.** Runtime commands (start, stop, toggle,
  level, speed, effect overrides, cue and chaser steps, the buttons and faders
  of the console, palette buttons, channel faders, *Stop all*) are allowed in
  the sandbox on everything, what is active on the live included: they reach
  only the sandbox engine and are not part of the commit, which carries edits
  only. So the operator can test in the sandbox how a fader of the live show
  behaves, e.g. pull down a dimmer the live holds at full, without touching the
  stage.
- **When the sandbox closes the stage goes on as it was.** Whatever the
  sandbox started, stopped or moved is dropped with the sandbox engine, on
  commit as on discard: the lights keep playing what the live was playing, and
  the commit only adds the edits.
- **Detached.** A function, channel fader or palette button the sandbox user
  sends a runtime command to is **detached** (*Stop all* in the sandbox
  detaches every function and palette button it stops): from then on the
  commands of the live that act on it (its start, stop, level, speed,
  overrides, steps, the widgets bound to it, the moves of that channel fader,
  whatever source sent them, controllers included, and *Stop all* of the live)
  are no longer applied to it in the sandbox, so what the user is testing is
  not moved from the stage. Everything else keeps following the live, and the
  global controls (blackout, grand master, tempo) are always followed. A
  detached item goes back to following the live only through **Follow live**,
  offered for each detached item and for all of them: it takes at once the
  state it has on the live (running or not, level, speed, overrides, step or
  cue; a channel fader its held channels, or none; a palette button applied or
  not) and is followed again from then on. Stopping a detached function in the
  sandbox does not attach it again. The visualizers and the console of the
  sandbox mark what is detached, and the status bar shows how many items are.
- **Fixtures in the sandbox.** New fixtures can be patched (importing their
  definition if needed) on free addresses of the existing universes, with the
  normal validation. An existing fixture can be unpatched only if nothing
  related to it runs on the live: no function active on the live uses it (a
  group it belongs to included), no applied palette button on the live writes
  it, the programmer of the live has no value for it, and no raw channel
  (Simple Desk or channel fader) is held on the live on its addresses. What the sandbox runs does not count. Of several
  fixtures unpatched together (`UnpatchFixtures`), the free ones go in one
  undo step and each one in use stays, reported with the error it gives
  when unpatched alone. The commit checks the
  same again, and is refused, naming the fixture and what uses it, if the live
  has started using it in the meantime; it is also refused if the live now
  holds raw channels on the addresses of a new fixture. Unpatching unbinds the
  faders and drops the members as in Design mode (§7.6), and that is replayed
  at the commit. Changing the patch of an existing fixture (universe, address,
  mode) follows the same rule as unpatching it: allowed only while nothing
  related to it runs on the live, at its old addresses, and no raw channel is
  held on the live on its new ones; the commit checks it again.
- **Not in the sandbox**: the universes, the show settings, areas and their
  calibrations and loading another show are refused, since the commit would
  change the lights the live is using; the musical clock (tempo
  source, tap, BPM) belongs to the live and the sandbox follows it, so that it
  stays in time with the stage. The sandbox has its own Design/Show switch:
  Design to edit, Show to test (the live is not touched either way).
- **Master controls.** *Blackout*, *grand master* and the tempo controls (tap,
  BPM, source) sent by the owner of a sandbox always reach the live, never the
  sandbox (§13: they are always reachable); the sandbox follows them like any
  other command of the live, so the master bar shows what is on stage. *Stop
  all* sent by the owner of a sandbox acts on the sandbox only (see
  *Detached*); the live is stopped from another client or a controller.
- **Preview and highlight** (§8.2, §13) reach only the sandbox engine, never the
  stage.
- **Virtual console on screen** acts on the sandbox: its buttons and faders
  test the new functions there, and those of the live show too (see
  *Detached*).
- **Controllers stay on the live.** MIDI, OS2L and keys keep driving the live
  engine through the live show's mappings; mappings learned in the sandbox act
  only after the commit (soft takeover applies, §10). **Learn** in the sandbox
  holds back every message of the control being learned from the live until
  the learn is confirmed or cancelled **and the control has been still for
  about a second**, so moving a mapped fader to learn it does not move the
  live; once let go, the control has to catch the live value (soft takeover)
  before it moves anything. A learn that is never ended releases its control
  after a minute without messages. Learning a control already mapped on the live warns
  as usual.
- **Undo** inside the sandbox has its own history.
- **Commit** replays the sandbox commands on the live engine as **one undo
  step**, all or nothing, through the normal validation: no other path writes
  into the live show. Since the live structure was frozen, the replay is
  deterministic. The replay applies every command to one copy of the show,
  with no recompile in between, and the live engine takes the result once, in
  a single step, only if all of them passed: a refused commit leaves the
  runtime (held channels, applied palettes, overrides) untouched, and its cost
  on the live tick does not grow with the number of commands. The commit is
  also refused, naming them, while a console widget holds channels or an
  applied palette on the live, or is bound to a function that plays, and the
  commit would change or remove it. After the commit the sandbox closes and the live returns to
  Show mode. **Discard** (with confirmation) closes it leaving the live as it
  was.
- **Visualizers** (2D, 3D, channel monitor) show the sandbox by default, with
  a per-client switch to **Live** to see what goes on stage. The status bar
  shows *Sandbox* in place of Design/Show.
  The monitor as a window of its own (desktop app) is a client of its own,
  so it **follows** the sandbox of whoever has one open (`follow_sandbox`):
  it is given that sandbox's snapshots and frames, shows the same
  Sandbox/Live switch, and never edits it.
- **Persistence**: the sandbox command log is saved in its own file (atomic
  writes, §12), never in the show file. After a crash or a restart the live is
  restored as usual, in Show mode, and the UI offers to reopen the sandbox by
  replaying the log on a copy of the live; a log that no longer applies is
  dropped with a message. The log holds edits only: a reopened sandbox runs as
  the live does, with nothing detached. The same holds when the supervisor
  restarts a failed sandbox engine.
- **Tests**: a golden test with a sandbox open and in use (new functions
  started, functions of the live stopped and their faders moved there, learn,
  preview, highlight) gives DMX frames identical to the same run without it;
  the allocation test also covers a tick with a sandbox open; the soak runs
  with a sandbox open. A detached function ignores the commands of the live
  (a controller included) and *Stop all*, while one that is not detached
  follows them; *Stop all* in the sandbox stops nothing on the live;
  *Follow live* brings an item back to the live state at once; editing or
  deleting a function active on the live is refused, everything else is
  allowed; a new fixture can be patched and committed; a fixture is
  unpatched or repatched only while nothing related to it runs on the live (a
  function, a group member, an applied palette button, the programmer, a held
  raw channel), and a commit that unpatches one the live has started using
  since is refused, naming it; after runtime commands on what the live plays,
  both a commit and a discard leave the live runtime as it was.

---

## 9. Output drivers (klight-io)

```rust
trait OutputDriver: Send {
    fn open(&mut self) -> Result<(), DriverError>;
    fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError>;
    fn close(&mut self);
    fn status(&self) -> DriverStatus;
}
```

- Every driver runs in **its own thread**, managed by a `DeviceManager`.
- On error: `Degraded` state, report, **reconnection with exponential
  backoff** (capped), no impact on the other universes. An assignment that
  cannot work (invalid settings, e.g. from a hand-edited show file, or a
  driver missing from the build) is reported and not retried until the
  assignment changes.
- **Hot-plug**: devices are identified by **USB serial number**, not by
  port. If the interface is plugged into another port, its universe returns
  to it automatically.

### 9.1 Enttec DMX USB Pro
- Has a microcontroller: repeats the last frame by itself → preferred for live use.
- Packet protocol: `0x7E`, label, length LSB/MSB, data, `0xE7`.
  Label 6 = *Output Only Send DMX Packet*; data starts with start code `0x00`.
- Send only when the frame changes + a periodic refresh.
- **DMX USB Pro Mk2** (`EnttecProMk2`): two DMX outputs on one USB device, one
  universe each (`device_port` 1 or 2 in the assignment). The two drivers share
  one serial connection; opening it sends the "set API key" (label 13) and the
  "port assignment" (label 0xCB) requests that enable the second output, which
  is then written with label 0xA9. The constants come from a community
  implementation, not from Enttec's documentation: check them on real hardware.

### 9.2 Enttec Open DMX
- FTDI chip without intelligence: the PC generates break, MAB and frame.
- 250000 baud, 8N2. Break ≥ 88 µs, MAB ≥ 8 µs, then start code + 512 channels.
- Dedicated high-priority thread; timing measured and exposed.
- A frame is on the wire for 513 × 44 µs after its data starts; the driver
  never starts the next break before that time (plus a margin for the USB
  latency) has passed. The end of a write or a flush does not tell: the FTDI
  chip may still be sending bytes from its buffer, and a break over them
  shifts the next frame by one or more slots (a fixture then reads one
  channel's value in the next: e.g. a dimmer value in a strobe channel).
- If the engine stops, the output stops: show it in the UI
  ("no hardware buffer" badge).
- Refresh rate: `refresh_hz` in the assignment, 1..=43 frames per second (a frame
  takes ~23 ms, so 43 Hz is the fastest). Left out, it is **30 Hz** (as in
  QLC+). A value outside the range is refused, never clamped. A lower rate
  spends less CPU and leaves the break and MAB timing less exposed to the
  scheduler.

### 9.3 Fake driver
`FakeOutput` that records all frames with timestamps and can simulate errors
(disconnection, latency, partial write). Used in all tests.

### 9.4 Art-Net
- One `ArtNetOutput` per universe, on the same `OutputDriver` trait: `ArtDmx`
  (opcode 0x5000, protocol 14) over UDP, port 6454, sequence numbers 1..=255.
  The target is the IP of a node (`address`, optionally `ip:port`) or, with none,
  the broadcast address. A broadcast goes to the directed broadcast of every
  IPv4 interface that may reach a rig: not the loopback, point-to-point links
  or virtual interfaces of containers, virtual machines and VPNs.
- `ArtDmx` leaves from an ephemeral source port, so that it never competes
  with the scanner or other Art-Net software for port 6454.
- The 15-bit port-address of the frames is `artnet_universe`; when the show names
  none it is the universe id minus one (universe 1 is Art-Net universe 0).
  A typed value outside `0..=32767` is refused, never clamped.
- No hardware buffer is assumed: frames are repeated at the DMX rate, so a lost
  packet is corrected by the next one.
- **Node discovery** runs on demand: the first request for the nodes starts a
  `NodeScanner`, which stops 30 s after the last one, so port 6454 is held
  only while the Devices screen is open. While it runs the scanner binds port
  6454 exclusively (sharing it would take unicast traffic meant for other
  Art-Net software on the machine; if the port is taken it falls back to an
  ephemeral one) and broadcasts an `ArtPoll` every 3 s. `ArtPollReply`
  packets are parsed by a pure function; a node that stays silent for 10 s
  is forgotten. The Devices screen lists the nodes
  (`GET /api/artnet/nodes`) and offers them as targets of an Art-Net output.
- sACN is not implemented (same trait).

---

## 10. Input (klight-input)

- **Global** inputs, not tied to universes (intentional difference from QLC+).
- Every device (MIDI, OS2L) has its own thread, translates messages into
  `Command`s through the **mappings stored in the show**, and queues them.
- An input mapped to a widget that is **not visible** (its page, or the page of
  any of its ancestors, is not the current one) is ignored. So the same
  controller key or fader drives different widgets on different pages. The set
  of visible widgets is rebuilt when the pages or the console change, not per
  message. Learning a control already mapped to a widget (or to the release
  button of a fader) on another page of the same frame is not a conflict
  (`VirtualConsole::never_shown_together`,
  exposed to the UI through the wasm crate); anything else still warns. A
  warning names what the control already drives and where it is
  (`VirtualConsole::describe_target`, exposed the same way): the frames holding
  the widget, from the closest, and the page of each paged one, so that widgets
  with the same label can be told apart.
  Page next/previous are mappable (`FramePageNext`,
  `FramePagePrevious` targets); a mapping to a frame that is not visible is
  ignored like any other.
  A press of a control acts on everything visible it is mapped to.
- **Mappings of widgets** live as long as the widget. Deleting a widget removes,
  in the same undo step, every mapping that drives it (its release button and
  page buttons included, and those of the widgets inside a deleted frame). A
  newly created widget starts with none, even if the show holds a mapping for
  its id.
- **Release button of a channel fader** (§7.6): mappable on its own
  (`FaderRelease` target). A press does what the button under the fader does;
  it is ignored while the fader is not visible. Its LED is on while the fader
  is taken, so there is something to release, and off otherwise.
- **MIDI learn**: the client asks the core for learn mode; the core answers
  with the first message received. In the sandbox (§8.5) the learned control
  is held back from the live until the learn ends.
- **Last message**: each input device reports the last message it received
  (clock excluded) in `SystemStatus.inputs`, pushed as soon as it changes, so
  clients can show which control was just moved, mapped or not.
- **Hot-plug** with recognition by name/ID and restoration of the mapping.
- **Soft takeover** for faders and knobs: a physical control takes effect
  only after it has "caught" the current value. While it has not, the mapper
  reports where the control is (`Mapper::waiting`, per visible fader or knob
  widget) and the API publishes it in `SystemStatus.takeovers`, pushed as
  soon as it changes; clients draw a see-through cursor at that position on
  the widget until the control catches the value, and then remove it. A
  control mapped to several things on screen at once (§10 *MIDI learn* warns
  about it) takes each of them over on its own: what it is doing on one says
  nothing about the others.
- **Channel faders** (§7.6) take over softly too. The value to catch is the
  fader's own while it is taken, and otherwise what its (first) channel is given
  by the layers below, which the core publishes as it changes. After a release
  the physical control takes the channel again only when it reaches or crosses
  that value. Once caught, the control keeps driving the fader at any speed:
  the state the core publishes trails behind its movement, and seeing there a
  value the control has sent is not a change made elsewhere.
- **Time sources** (feeding the musical clock §8.4): tap tempo from any
  mapped input, incoming MIDI clock, Ableton Link, an input driver thread
  of the engine process (`klight-link` wraps the official library), and the
  beats of OS2L (§10.3). Other sources (track position, audio analysis) will
  arrive as external processes through the API (§17).

### 10.1 Feedback and colors
- The widget color is reproduced on the controller when supported.
- **Controller profiles** in `profiles/controllers/*.toml`, loaded at runtime:
  - `none` / `on_off`: LED on/off.
  - `palette`: color chosen through velocity or value → the nearest palette
    color in a perceptual space (e.g. OKLab).
  - `rgb_sysex`: SysEx template with exact RGB: hex bytes from `F0` to `F7`
    with the placeholders `{index}` (note or controller number), `{r}` `{g}`
    `{b}` (the color scaled to `max`, at most 127) and, for controllers that
    take an 8-bit color as two 7-bit bytes, `{r_msb}` `{r_lsb}` `{g_msb}`
    `{g_lsb}` `{b_msb}` `{b_lsb}` (the value shifted right by 7, and its low 7
    bits; `max` up to 255). No byte between `F0` and `F7` may exceed `7F`.
  - Common fields: `name`; `source` (the document or tool the bytes come
    from; free text, shown in the UI); `tested_on_hardware` (default `false`:
    `true` only once someone saw the profile work on the real controller);
    `simple_leds` (controls with a plain on/off LED); `led_controls` (every
    control with an LED); `inactive_brightness` (0..=1, default 0.2);
    `max_messages_per_second` (> 0, default 500).
  - A profile is checked when it is loaded, whether it comes from a file or
    from the UI: colors, values and indices are at most 127, palette values
    and listed controls are unique, every `simple_leds` control is also in
    `led_controls` when that list is given, the SysEx template parses.
    A profile that fails is rejected with the reason, never half-loaded.
- **QLC+ input profiles** (`.qxi`, Apache 2.0, downloaded by
  `scripts/update-qlcplus-fixtures.sh` into `profiles/qlcplus`, not stored in
  the repository) are read at runtime like `.qxf` fixtures and offered as
  controller profiles. The color table becomes a `palette` profile (nearest
  color) and the MIDI channel table becomes the **LED behaviours** the
  controller can show (brightness levels, pulsing, blinking), selected through
  the MIDI channel of the feedback message. Controllers without a color table
  get on/off from the feedback range; without any feedback they are not listed.
  A TOML profile with the same id takes precedence.
- **User profiles**: TOML files of the same format in the **user profiles
  directory** (`--user-profiles`; the desktop app uses `profiles/` in its data
  directory). They belong to the hardware, not to a show, so they are not in the
  show file. For the same id the order is user > shipped TOML > QLC+. The
  engine can replace its profiles while it runs: a device whose profile changed
  is told everything again, and one whose profile is gone has the LEDs the
  profile lit switched off. `GET /api/input-profiles` tells where each profile
  comes from (`qlcplus`, `builtin`, `user`), its `source` and
  `tested_on_hardware`.
- **Editing user profiles** (the UI's profile wizard): `PUT
  /api/input-profiles/user/{id}` with a structured profile (the fields of a
  profile file), `DELETE` on the same path, and `GET
  /api/input-profiles/{id}/toml` for the text of any profile (export). A save
  is checked like a file, written atomically, and takes effect at once; a
  refused profile is a 400 with the reason and nothing is written. The id is
  1 to 64 characters of `a-z`, `0-9` and `-`, never a path. Only the local
  full-permission client may save or delete (the profiles are files of the
  machine, like show management); every client may read.
- **Probing** (the wizard needs to see what a value does on the real LED): the
  WebSocket messages `profile_probe { id, device, probe }` and
  `profile_probe_end { device }` (full permission). The client never sends
  bytes: `probe` is either `value { message, value }` (a note-on or controller
  change of that control, for the palette scan) or `preview { request }` (what
  a profile under construction sends for a control, state `active`,
  `inactive` or `dark`, and color). The engine builds the bytes with the same
  code that feeds the controllers, so the UI never makes a MIDI message,
  parses a SysEx template or scales a color itself, and answers `ack` or
  `error` with the `id` (a refused draft gives its reason). The bytes go to
  the device through the same path as feedback (so a controller on a remote
  client works too); as a last check, only one note-on, one controller change
  or one SysEx of at most 64 bytes with 7-bit data is sent. While a device is
  probed its normal feedback pauses, so the test is not overwritten; it
  resumes, with a full resync, on `profile_probe_end`, when the client
  disconnects, or after 60 s without a probe.
- **Profile wizard** (Devices, settings of a connected controller): the user
  presses a pad, says whether the pads show colors, turn on and off, or take a
  SysEx template, then sees values sent to the pad one by one and answers what
  it shows (a color, "same as before", "dark"; a scan stops where the user
  says). A palette keeps the lowest value of each color, and a dark LED becomes
  a black entry (so "off" can be found). Controls with a plain LED can be added,
  and the dim level is chosen on the live pad. The UI only collects the answers;
  the engine builds, checks and saves the profile.
- Per configured controller the user picks the LED behaviour for **widget on**
  (it is lit, §7.6; default: the profile's own "on" channel) and for
  **widget off** (default: LED off). A third state (armed / next) with its own
  behaviour is future work: for now it blinks between the two.
- **Pages and LEDs**: only the mappings of visible widgets are fed back. When
  the page changes, a control used by the old page and not by the new one is
  sent its **off** state, a control of the new page its current state and
  color, and a control used by both is just overwritten (no flicker to off).
  The messages go out together, within the per-device rate limit of the
  profile. A page button lights while it can move (always when circular).
- Widget **states** → color variants: inactive (dim), active (full),
  next/armed (blinking). A channel fader is the exception: its LED shows the
  active color while it is taken and is **off** while it is not.
- Send **only differences**, with a per-device rate limit.
- **Full resync** when the device connects and when the engine restarts.

### 10.2 Controllers on a remote client
The remote client acts as a **bridge**: it forwards raw MIDI messages to the
core (labelled with client id + device id) and writes the received feedback
to the device. All mapping logic stays in the core. If the connection drops,
the client shows it locally ("disconnected" LED pattern).
Note: Web MIDI is not available on Safari/iOS.

### 10.3 OS2L (DJ software)
Open Sound to Light (<https://os2l.org>) lets DJ software such as VirtualDJ
drive the lights. KLight is the server side.
- An **OS2L input** of the show (name and TCP port, 8010 when added by the UI)
  listens for connections and advertises the DNS-SD service `_os2l._tcp`. If the
  advertisement fails, the software can still be pointed at the address and port
  by hand. Up to four clients. The protocol has no authentication: it is for a
  trusted network.
- The stream is a sequence of JSON objects with nothing between them; the
  decoder splits it, ignores what it does not know and never panics. An object
  over 4 KiB is discarded up to its end (a new message that starts inside it, or
  64 KiB more, ends it too), so that its rest takes no other message with it.
- **VirtualDJ does not send keys.** A button it was told nothing about sends
  `on` when pressed and `off` when released; once told its light it is a
  **switch**: a press sends the opposite of the last feedback and the release
  nothing, or with `while_pressed` the opposite of the press. It applies the
  feedback late, so a pad pressed fast may send the state its target already
  has. A command (`os2l_cmd 1 on`, also with `while_pressed`) is sent at the
  press only.
- **`btn`** (`os2l_button "name"`) is a control named by its name and page, both
  as received. **Every message of a switch is a press, whatever its state**: it
  switches a Toggle, Palette or Blackout button (or the global blackout, an
  animation's Start/Stop) and does the action of any other. So a VirtualDJ pad is
  a toggle, and the same with `while_pressed` acts while held and never works
  backwards. A switch is a button that was sent a light since the software
  connected; of **any other button only `on` is a press**, so that one hit acts
  once. On a *momentary* target (Flash and Palette flash buttons) the state
  counts: `on` presses and `off` releases. What switches is switched by the
  engine (`ToggleBlackout`, `ToggleFunction`, a widget press), so that two
  messages close together never act on the same state. It does not drive levels:
  mapped to the grand master it does nothing. When a button that is not a switch
  yet is learned, the `off` that releases that press does nothing.
- **`cmd`** (`os2l_cmd id value`) is a control named by its id; `param` 0..100 is
  the value 0..1. It **sets** faders, knobs and speed dials at once, with **no
  soft takeover** (it is often sent from a point of the track). On anything else
  it presses when the value rises to 50 or more, or repeats itself, and each
  press switches or does the action as a `btn` message does; a momentary target
  is released by a value below 50 or, if none comes, by the next press.
- Mappings, learn, pages and priority (operator) are those of every input.
- **Feedback**: each mapped `btn` of a visible target that is neither momentary
  nor on the beat is sent `{"evt":"feedback","name":…,"state":"on"|"off"}` (with
  `page` when it has one) when its light changes, all of them when a client
  connects, and again shortly after the client presses it. A paused function
  counts as on, without blinking. A button with a momentary target among its
  visible ones is **told nothing**, whatever else it drives, so that the software
  keeps sending its release; so is a target that flashes on the beat (tap tempo,
  speed dial), which would switch the pad under the operator.
  A button that loses its light is told `off`; if that cannot be sent, or no
  client is connected, it is told later. `cmd` has no feedback.
- When a client disconnects, what it was holding on momentary targets is
  **released**, so that a flash never stays lit; so is all that is held if the
  OS2L thread restarts. Nothing is switched.
- **`beat`** feeds the musical clock (§8.4); `strength` is ignored.

### 10.4 Keyboard
The computer keyboard is an input like a controller: the same mappings, the
same press and release.
- A key binding is a mapping (§10) whose message is `Key { code, ctrl, shift,
  alt }` and whose device is `keyboard`. `code` is the physical key
  (`KeyboardEvent.code`), so a binding does not depend on the layout. Modifiers
  are part of the binding: `A` and `Shift+A` are two keys.
- It can drive what a MIDI key can: a widget (buttons, cue list GO and the
  rest), the release button of a fader, the page buttons of a frame, the
  controls of an animation widget, and the global actions. The core knows
  nothing of physical keys: the mapping is saved with the show and resolved
  here, in the input layer.
- A client **forwards** its key events (`key_in`: the key, the modifiers it
  went down with, down or up) when a mapping of that key exists. The command
  source is `Remote { client }`, so permissions and priority are those of any
  client: read-only clients cannot play keys (§11). Key repeat is not sent and,
  if it were, is not a new press: the mapper acts on the edge of the control.
- Keys act **only in Show mode** and never while a text field has the focus;
  Design mode keeps its own shortcuts. A key held when the focus is lost or
  the mode changes is released.
- Visibility is the same as for MIDI (§10): a key bound to a widget on a page
  that is not showing does nothing, and a key held while the page changes is
  released with the widget it pressed.
- **Learn** a key from the Virtual Console: *Learn key*, then press it. The
  clash warning of §10 applies. Keys the browser or the system keeps (modifiers
  alone, `Esc`, `Tab`, `F1`, `F5`, `F11`, `F12`, Ctrl with a letter or a digit,
  `Alt+F4`…) are refused by the core (`InputMessage::refusal`, exposed through
  `klight-wasm`) when learning and when the mappings are set.

---

## 11. API (klight-api)

- WebSocket with typed JSON messages (shared types; generate the TypeScript
  types from the Rust types, e.g. `ts-rs` or `specta`).
- Messages: `Command` → `Ack | Error`; subscriptions to state/events; full
  initial snapshot on connection, then incremental updates with a sequence
  number (the client detects gaps and requests a snapshot).
- **Authentication** for non-local clients (PIN/token) and per-client
  **permissions**: full, playback only, read only.
- The API server must never block the tick loop: it communicates only
  through queues and snapshots.
- The engine also serves the static files of the web UI for remote clients.
- **Fixture library** over HTTP: `GET /api/library` (every client; each entry
  carries its source `user | builtin | qlcplus`), `GET /api/library/definition`,
  `GET /api/library/qxf?key=` (export of any source), `PUT /api/library/user/{id}`
  (a structured definition, checked like a file, written atomically, the
  library updated at once; a refused definition is a 400 with the issues and
  nothing is written), `DELETE /api/library/user/{id}`. Only the local
  full-permission client may save or delete (the files belong to the machine,
  like show management); every client may read.
- **Crash reports** (§12.2): `GET /api/crash-reports`,
  `GET /api/crash-reports/{id}` (the text and the pre-filled issue URL),
  `GET /api/crash-reports/{id}/download` (plain text attachment),
  `DELETE /api/crash-reports/{id}` and `DELETE /api/crash-reports`. All of
  them are for the local full-permission client only; `SystemStatus` carries
  only the number of reports.

---

## 12. Persistence (klight-persist)

- **JSON** show file with `schema_version` and explicit **migrations**
  between versions (tested with example files of every version).
- **Atomic write**: temporary file → `fsync` → rename → `fsync` of the
  directory. Never overwrite in place.
- Periodic **autosave** and after changes (with debounce), plus rotating
  backups of the last N saves. Backups, runtime state and the sandbox log
  are kept in the application's data folder (one folder per show), so only
  the show file itself is left in the folder the user chose.
- Separate **runtime state** file (active cues, fader values, mode) saved
  frequently, used by the supervisor to restore after a restart.
- Tolerant loading: a damaged file must not cause a panic; the last valid
  backup is offered.
- **Sandbox command log** (§8.5) in its own file, never in the show file.

### 12.1 Application settings

- Settings of the application, not of a show: global, the same whichever
  show is open, kept between runs in one JSON file in the application's data
  folder (`--settings <file>`; atomic write; a missing or damaged file gives
  the defaults, a field it does not know is ignored).
- `GET /api/settings` (every client) and `PUT /api/settings` (only the local
  full-permission client, like show management: the paths are of this
  machine). A change is applied before the answer, which says what it gave:
  the new values are checked (a folder is read), then saved, then applied, so
  a failed save changes nothing; changes are made one at a time.
- Screen **Settings** (top bar, after Devices). Today: the user fixture folder
  (§7.3), none by default, chosen only with the operating system's folder
  dialog in the desktop app, never typed (in a browser it can only be
  reloaded or cleared); a popup says the folder is being read, and the result (fixtures found, files skipped) stays under the
  setting. **Reload** reads the same folder again (after adding files).

### 12.2 Crash reports

When KLight fails, the user has what is needed to report it in one click, and
nothing leaves the computer unless the user chooses to send it. There is no
network, no server and no telemetry.

- **Records, not dumps.** A crash record is one small JSON file
  (`<crash-dir>/<id>.json`, `--crash-dir`, `<data>/crashes` in the desktop
  app). The engine writes a `panic` record from a panic hook (caught or not);
  the supervisor writes an `exit` record (error exit or signal) or a `hang`
  record (killed because the heartbeat stopped). A clean exit writes nothing.
  Native crashes appear only as an `exit` record with the signal. When a
  panic ended the engine (a panic record of the same process at most 10 s
  before the exit), the supervisor adds the exit to that record instead of
  writing a second one: one failure is one report.
- **No I/O on the tick thread.** On the thread `klight-tick` the hook builds
  the record and hands it to a writer thread through a bounded channel; on any
  other thread it writes at once. At most 5 panic records are written per
  engine process; the engine keeps the newest 20 records.
- **The report is built when it is read:** the record plus the tail of the
  engine log files (`--log-dir`) around the time of the crash. The user's
  home directory is shown as `~`. It never holds the show file, any show
  content or IP addresses; it holds the version, the system, the panic message
  and place, the backtrace, the context and the log tail.
- **Context.** The engine's housekeeping keeps what it is doing: the number of
  fixtures and universes, one line per output (universe, kind, state), whether
  a sandbox is open and whether Ableton Link is joined. The panic hook reads it
  without waiting; for the supervisor's records the engine writes it, when it
  changes, to `<crash-dir>/.context.json` with its pid, and only the record of
  that pid takes it.
- **Signature.** Each report has eight hex digits that are the same for the
  same failure: a hash of the kind, the source file and line (without the
  column and the build folders) and the first line of the message with its
  digits taken out; for `exit` the exit text. It is in the report and at the
  end of the issue title, so a search on GitHub finds an issue already opened.
  The UI lists one row per signature with the number of repeats; dismissing
  the row deletes them all.
- **Access.** The endpoints of §11 are for the local full-permission client
  only. Dismissing a report deletes its record.
- **Sending.** The UI can copy the report, download it as a text file, or open
  a GitHub issue pre-filled with a summary (version, system, error, first
  frames) and the last 30 log lines, at most 7000 characters of URL. The full
  report is copied to the clipboard first. The user reads everything on GitHub
  before submitting. In the desktop app only an issue URL of the project
  repository can be opened.

---

## 13. User interface

Main screens:
1. **Fixtures** — universes, fixture patch from `.qxf`, channels and modes,
   head orientation, groups with order and 2D grid, conflict reporting.
2. **FX** — scenes, chasers, cue lists, movement effects, matrix effects,
   palettes (color, position, beam, intensity).
3. **Virtual Console** — design and use of the widget console.
4. **Simple Desk** — **selection**-based programmer: tap a group (or single
   fixtures), then an intention or a palette ("Red", "Drums", 60° fan). Save
   into a scene or update a palette.
5. **Devices** — global inputs on the left (tempo source, controllers,
   mappings, MIDI learn) and outputs on the right (interface for each
   universe). The main view holds only what is used while playing; settings
   that are touched once live in dialogs.
   - The header of the inputs has **Add input** (DJ software over OS2L, in a
     dialog) and **Learn**, a menu of the global targets (grand master,
     blackout, tap tempo, resume sync) and the way to the widgets. While a
     learn runs a **banner** at the top names what is being learned and has
     Cancel; one learn at a time.
   - The **tempo source** menu (§8.4) opens the inputs, with the state of the
     chosen source.
   - **One line per controller**, detected and/or configured (and also one
     only named by mappings, so an unplugged controller stays visible): name,
     kind, state (connected, not connected, not configured), number of
     mappings, the last message and an **activity lamp**. A configured
     controller has a settings button opening a dialog with the feedback
     profile, the LED looks (§10.1) and the removal of its settings (its
     mappings stay); one not configured has **Set up**.
   - **Mappings are grouped per controller**, sorted by control (notes, CCs;
     numerically), collapsible, with a **search box** that filters on the
     control, what it drives and the device. A control that drives several
     things at once is marked, listing what else it drives (the rule is the
     core's, §10).
   - **Re-learn** per row (the mapping keeps its target). Widgets are mapped
     from the Virtual Console (**Map mode**, §7.6).
   - The row of the control just moved lights up (§10, last message).
   - Outputs are **one card per universe**: status, interface, serial number
     and the frame and error counts.

6. **Stage** — a floating, movable panel opened from any screen (like the
   DMX monitor), also available full-window for a second screen. A top view
   of the stage layout (§7.8): each placed fixture drawn with the color and
   intensity of its output, moving heads with their beam in the direction of
   pan, strobe flashing at its rate. In Design mode the fixtures are placed
   by dragging (a group can be placed at once from its 2D grid); every drop
   is one undo step. It lets a show be programmed with no lights connected.
   The same panel has a **3D view** of the same stage (§7.8): fixtures with
   their beams in space, camera presets (FOH, top, side), a placement gizmo in
   Design mode, and a switch (off / low / high) that is per client.

Always visible:
- **Status bar**: output interface status, connected controllers, tick
  jitter, last autosave, connected remote clients, Design/Show/Sandbox mode, BPM and
  the state of the chosen tempo source (§8.4: waiting, following, lost,
  suspended; Link peers).
- **Blackout** and **grand master** always reachable.
- **Sync** (§8.4), below *Tap* in the same bar: shown while an external tempo
  source is chosen, enabled while it is suspended.
- **DMX monitor** (channels per universe) that can be opened from any screen.
  In the desktop app it opens in a window of its own (to move to a second
  screen), with an **Always on top** switch that keeps it above every other
  window; in a browser it is the floating panel. The shell gives the UI
  nothing else: two commands (open the monitor window, keep it on top),
  reachable only from the local engine's address.

The scene editor is laid out in the order of the work: a header (name; a
**test** group with Start/Stop and the live preview; the rarely used actions —
duplicate, programmer values, removing values with no effect, delete — in a ⋯
menu), then the **lights** and the panel that **sets** a value side by side, then
the scene as **values** or as **DMX channels** (one view at a time), and the
**times** folded into a line of summary at the bottom. The lights column takes
the height of the panel next to it and scrolls: more fixtures never make it
longer than the panel.

A control of the panel goes **straight into the scene** when it is let go (a
slider released, a field left, a color or a quick level picked): one undo step
each, no "add" button. While it moves, the live preview shows it. Choosing lights
and an attribute shows the value the scene already gives them, so a change
starts from it. Each light shows the color and intensity the scene gives it
(core `scene_light_looks`: its values in order, the last one wins).

The scene editor can preview the scene on the lights (off until asked for),
following the controls and channel faders as they move. Starting the scene
pauses the preview, so that the scene's own times show; moving a control again
goes on with it. A **highlight** (a bulb on each light) puts that light at full
(white where it mixes colors) to find it on stage: it is sent as a preview,
after the scene values so that it wins, and stores nothing.
Undo and redo of show changes are always at hand in Design mode.

The chaser editor follows the same layout: a header with a **test** group
(previous step, Start/Stop, next step, live preview of the step picked while
stopped) and a ⋯ menu (duplicate, delete); the chaser's hold, fade, mode and
direction with their real duration at the current tempo and one pass (core
`chaser_times`); a **timeline**, one block per step as wide as its hold, its
fade shaded; the list of steps, each with its own hold and fade ("= 1 beat"
while it follows the chaser), duplicate and remove, reordered by dragging its
handle or with ↑/↓ on it. While the chaser runs, the current step is marked on
both, with its progress, and clicking a step jumps to it (`ChaserGoTo`). Edits
named by a step's position are dropped if the steps moved meanwhile (not if
only times changed). Renames go through the same queue as the other edits of
an editor, so that a rename right after a change never drops it.

The scene editor sets the scene times: fade in, fade out, delay, the delay spread
over the order of the lights (one after the other or from the center out) and
own times per attribute kind (intensity, color, position, beam).
Pan and tilt are also picked on an XY pad (with a fine mode ten times slower);
a fan has a pan and a tilt spread.

Values apply in order and the last one wins on every channel byte, whatever its
target (fixture, group or all lights). The editor marks the values later ones
override (core `covered_values`): partly, or entirely, when the value has no
effect left; those can be removed at once (core `remove_covered_values`), which
leaves the output unchanged.

In the scene editor the lights are added from a dialog that lists them as the
patch screen does. A new value goes to all lights, or to one chosen group or
chosen fixtures.

Pan, tilt and strobe are given in degrees and hertz where the definitions
tell the range or the frequencies, and as plain DMX values (0–255) where they
do not; with lights of both kinds the operator chooses.

The scene editor offers only the values the selected fixtures can take, and
for fixtures that only have a color wheel its slots instead of a free color
(core `value_support` and `color_choices`, which follow the engine's rules).
The Simple Desk channel faders open the named ranges of a channel (color wheel
slots, gobos, shutter modes) and jump to the value the engine uses for them.
Known limit: the editor decides per fixture while the engine decides per head
(a fixture with an RGB head and a wheel head counts as mixing), and it ignores
color calibration (only offered for fixtures that mix colors).
Below the values, one horizontally scrolling row of faders shows every channel
of the fixtures of the scene (core `scene_channels`), as in the Simple Desk;
moving one sets that channel by hand when the fader is let go (one undo step
per move), and × releases it.

A channel fader of the console shows its value while taken and, while not, the
value its channel is given by the layers below (sent by the core); it is lit
while taken and has a **Release** button under it. *Fader bank* in the design
toolbar creates a bank (§7.6); its sizes and choices come from the core.

On the engine's own computer a **Crash report** badge appears in the status
bar when there are crash records (§12.2); it opens a dialog to read, copy,
download, report on GitHub or dismiss them. When the UI loads and there is a
report newer than the last one the user saw (listed in the dialog) or put
off, a banner at the top offers it (**View report**, **Later**). It is decided
once per load, from the first status (`crash_latest_ms`): a crash while the
UI is in use, during a show, only lights the badge, and no dialog ever opens
by itself. The last time seen is a local preference of that browser.

Purely local preferences (zoom, theme, the grid of the console, which
controller groups of the Devices screen are open) stay in the
client, and so do the selection and the clipboard of the console. The current page of
a frame is not one: it belongs to the core (§7.6).

### 13.1 Fixture editor
Opened from the patch dialog ("New fixture…", "Edit a copy…") and from
Settings. The core owns the model and the checks (§7.3); the UI only edits.
Steps: **identity** (manufacturer, model, kind; start from blank, a library
copy or an imported `.qxf`); **channels** (name, attribute, coarse/fine,
default; capabilities as a 0–255 range bar with typed ranges and presets);
**modes** (channel order, heads with "repeat as N heads", optional physical
override, live footprint); **physical** (pan/tilt and zoom range, body size,
with the hint of the check); **save** (errors block the button and point to
the field, warnings are listed but allowed). Export as `.qxf` with a note on
contributing it to QLC+. "Update this show's copy" appears when the open show
uses the same key.

---

## 14. Test strategy

Every feature is complete only with its tests. Levels:

1. **Unit tests** for every module.
2. **Property-based** (`proptest`) on merge, fades, units↔DMX conversions,
   16-bit fine channels, patch validation, abstract color conversion (e.g. a
   color reachable by an RGB fixture comes back identical within the
   quantisation error), orientation and fans, musical clock.
3. **Golden tests**: example show + command sequence + virtual clock → DMX
   frames compared with the reference ones in `tests/golden/`.
4. **Fuzzing** (`cargo-fuzz`) on the `.qxf` parser, show file, API messages,
   the OS2L stream, incoming MIDI SysEx. No input must cause a panic.
5. **Chaos tests** (`klight-sim`): fake drivers that disconnect, slow down
   or return random errors; clients that disconnect in the middle of a
   command; killing the engine and checking the restore by the supervisor,
   and that the kill leaves a crash report that the API lists, reads and
   deletes (§12.2).
6. **Soak tests**: realistic show for 24–48 h with the real clock; check
   stable memory, no lost ticks or frames and the tick timing. Nightly in CI
   (short 30-minute version on PRs).
   The engine is judged on what the machine cannot change, read on the tick
   thread at the start and the end of every tick's work (the soak passes a
   thread probe to the tick loop; OS calls stay out of the core): its **CPU
   time** (limit per tick, and p99.9 over the run) and its **voluntary context
   switches**, which must be zero (a lock, a sleep or I/O in the tick). Wall
   time also counts what the host does (other programs, hypervisor steal, a
   paused VM): it only tells whether the machine is fit for the soak (wake-up
   jitter p99 over the whole run; a witness thread sees pauses of the whole
   process). A self-check run injects a sleeping and a computing tick and must
   fail on both, so the soak cannot go blind.
7. **Allocation tests**: the tick loop does not allocate after warm-up.
8. **MIDI feedback tests**: virtual device; for each profile, "green active
   widget" → exact expected bytes.
9. Optional **hardware tests** (feature flag) with real Enttec Pro/Open DMX.

CI on Linux, Windows and macOS: `cargo fmt --check`, `cargo clippy -D warnings`,
tests, UI build, UI tests (Vitest + Playwright for the main flows).

---

## 15. Development plan (milestones)

Proceed in order. Every milestone ends with green tests on all platforms.

- **M0 — Skeleton**: Cargo workspace, empty crates with respected
  boundaries, CI on the three platforms, lint, `CLAUDE.md`,
  `rust-toolchain.toml` with a pinned version, README with the system
  dependencies for Linux, Windows and macOS (no devcontainer).
- **M1 — Model and pure engine**: `klight-model`, `.qxf` parser + fuzzing,
  patch with orientation and validation, groups, **abstract attributes and
  conversions** (color, position, beam), **palettes by reference**, tick
  loop with virtual clock, **musical clock** with tap tempo, layers, merge,
  scenes with fades, `FakeOutput`, golden tests and property tests.
- **M2 — Hardware and reliability**: Enttec Pro and Open DMX drivers,
  `DeviceManager` with hot-plug and backoff, persistence with atomic writes
  and autosave, supervisor with state restore, first chaos tests.
- **M3 — API and basic UI**: WebSocket server, protocol and generated TS
  types, Tauri app, Fixtures and Devices screens (outputs only), status bar,
  DMX monitor, blackout/grand master.
- **M4 — Functions**: chasers, cue lists with move in black, times
  distributed over the group, selection-based Simple Desk, palette editor,
  FX screen (scenes, chasers, cue lists), undo/redo, incoming MIDI clock.
- **M5 — Virtual console and input**: widget tree and behaviours in the
  core, VC editor, Design/Show mode, MIDI with learn, mappings, soft
  takeover, controller profiles and color feedback.
- **M6 — Effects**: movement effects with distributed phase, fans, matrix
  effects, effects with times in beats, AnimationWidget, XYPad.
- **M7 — Remote and hardening**: remote clients with authentication and
  permissions, remote MIDI bridge, long soak tests, jitter profiling, polish.

---

## 16. Code rules (to be copied into CLAUDE.md)

- In the core (`model`, `engine-core`, `fixtures`): `unwrap`, `expect`,
  `panic!`, unchecked indexing and `unsafe` are **forbidden**. Enable the
  corresponding clippy lints (`unwrap_used`, `expect_used`, `panic`,
  `indexing_slicing`) at `deny` level.
- `unsafe` allowed only in drivers, isolated, commented and justified.
- Errors with explicit types (`thiserror`); no error silently ignored.
- All long-running threads are wrapped by a handler that catches any panic,
  logs it and restarts the component: last line of defence, it does not
  replace the rules above.
- No I/O, `sleep` or blocking lock in the tick loop.
- Every bug found first produces a test that reproduces it, then the fix.
- Small commits, one milestone at a time; do not start the next one without green CI.
- English is the language of the whole project: code, identifiers, comments
  and documentation (including user documentation).

---

## 17. Future developments (after v1)

Not to be implemented now, but the v1 choices must not make them hard.

- **Tracking cue lists**: each cue stores only the differences from the
  previous one; a change "tracks" forward until the cue that changes the same
  attribute. The v1 cue model must be able to evolve in this direction.
- **Hot backup**: a second engine, on another machine, receives the same
  command stream and the same state; if the primary stops responding, it
  takes over the output. Made possible by the core as the single source of
  truth and by determinism.
- **Automatic music synchronisation** (SoundSwitch style):
  1. track position sources (DJ software/console, audio analysis from line
     input) as external input sources;
  2. offline track analysis (beat grid, sections such as intro, build-up,
     drop, breakdown, energy) in a **separate process**, never in the engine;
  3. automation: "section type → scenes/effects" rules and per-track
     timelines, as a command source with **lower priority than the operator**.
  Check the licenses of audio analysis libraries (some are GPL/AGPL).
- **3D pointing** (done for the 3D view, §7.8: *Point*): what is left is to
  use it for the areas and their focus (§7.5): only the conversion from the
  area to pan and tilt would change, from linear in degrees to exact.
- Show/timeline with audio, Art-Net/sACN output, `.qxw` import.
- 3D pointing builds on the pose of §7.8 (`solve_pan_tilt`). A 3D editor of the venue, haze, shadows and gobo projection
  stay out of scope until decided otherwise.

---

## 18. Open decisions

To be confirmed with the project owner before the indicated milestone:
- ~~License~~ — decided: GPL-3.0-or-later (`LICENSE`). Dependencies must be
  GPLv3-compatible (permissive licenses and MPL-2.0; not GPL-2.0-only).
  Open point: a CLA for outside contributors, needed before accepting
  contributions if commercial licenses or a later change of license are to
  stay possible.
- ~~Ableton Link~~ — decided: the official C++ library, linked into the engine
  (never into the core). It is GPLv2-or-later, used under GPLv3; a future
  proprietary license of KLight would need Ableton's commercial license. Its
  sources and Asio (BSL-1.0) are git submodules (`THIRD-PARTY.md`); the cargo
  feature `link`, on by default, builds them.
- ~~UI framework~~ — decided: Svelte + TypeScript, with the core's pure
  functions shared through WebAssembly (`klight-wasm`) instead of a Rust UI.
- ~~Fixture editor~~ — decided: user definitions are the JSON of
  `FixtureDefinition` (not `.qxf`); Open Fixture Library JSON export and the
  "test on the lights" step (preview layer, §8.2) are follow-ups.
- JSON vs SQLite show file: JSON proposed (before M2).
- ~~Initial list of MIDI controllers~~ — decided: Akai APC mini mk2 (RGB),
  Novation Launchpad X, Launchpad Mini MK3 and Launchpad Pro MK3 ship with
  hand-written profiles; every other controller comes through the QLC+ input
  profiles (`.qxi`, converted at run time and shipped with the desktop app,
  §10.1) or through a profile the user makes with the profile wizard. The
  Launchpads need Programmer mode, which KLight does not set yet (open:
  an `init` field of the profile that is sent when the device connects).
