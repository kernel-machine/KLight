# Controller profiles

A controller profile tells KLight which bytes to send to a MIDI controller to
light a pad in a color (SPEC §10.1). It does **not** map controls to widgets:
that is MIDI learn.

## Which way to add a controller

| You have | Do this |
|---|---|
| The controller, no documentation | The **profile wizard** ([Write a controller profile](https://kernel-machine.github.io/KLight/how-to/hardware/controller-profiles)). Export the result and send it to the project. |
| The manufacturer's programming reference, with an RGB SysEx | A hand-written TOML profile in `profiles/controllers/` (below). |
| A controller QLC+ already supports | Nothing: its `.qxi` is converted at run time (`profiles/qlcplus/`, downloaded by `scripts/update-qlcplus-fixtures.sh`). |

For the same id the order is: your profile, then `profiles/controllers/`, then QLC+.

## The format

A profile is a TOML file; the id is the file name without `.toml`.

```toml
name = "Akai APC mini"                 # shown in the UI
source = "Akai APC mini protocol"      # the document the bytes come from
tested_on_hardware = false             # true only after trying it on the controller
kind = "palette"                       # none | on_off | palette | rgb_sysex
inactive_brightness = 0.2              # 0..1, how dim a widget that is off looks
max_messages_per_second = 500          # > 0
```

Kinds:

- `none`: no LED feedback.
- `on_off`: `on` (default 127) and `off` (default 0), sent as the velocity of a
  note-on, or the value of a controller change, of the control.
- `palette`: `colors = [{ value = 5, color = "#ff0000" }, …]`. The value of the
  nearest color (in OKLab) is sent. Include a black entry so "off" can be shown.
- `rgb_sysex`: `template`, hex bytes from `F0` to `F7`, and `max`.
  Placeholders: `{index}` (note or controller number); `{r}` `{g}` `{b}` (the
  color scaled to `max`, at most 127); `{r_msb}` `{r_lsb}` `{g_msb}` `{g_lsb}`
  `{b_msb}` `{b_lsb}` (an 8-bit color as two 7-bit bytes: `v >> 7` and `v & 0x7F`,
  with `max = 255`). No data byte may exceed `7F`.

Optional:

- `simple_leds = [{ note = true, index = 100, on = 1 }]`: controls with a plain
  on/off LED (round buttons) in a profile that has colors.
- `led_controls = [{ note = true, index = 0 }, …]`: every control with an LED,
  so stale LEDs can be darkened at start. Must include every `simple_leds` control.

`klight-engine --check-profiles <file or dir>` loads profiles like the engine
and rejects what it would reject (duplicates, values above 127, bad templates…).
It prints the bytes each profile sends for red, green, blue and white, active and
inactive, and, with `--qlcplus-profiles <dir>`, how many QLC+ profiles give
colors, only on/off, or nothing.

## Adding a hand-written profile

1. Find the manufacturer's programming reference. Take the bytes from it, not
   from KLight's output. If it is unclear, do not guess: ask in the issue.
2. Write `profiles/controllers/<id>.toml` with `source` naming the document and
   section, and `tested_on_hardware = false`.
3. Add a case to `crates/klight-input/tests/profiles.rs` with bytes copied from
   the document (comment the page or section).
4. `cargo run -p klight-engine -- --check-profiles profiles/controllers`.
5. Regenerate the golden tables, and read the diff:
   `KLIGHT_UPDATE_GOLDEN=1 cargo test -p klight-input --test profile_golden`
   (`tests/golden/profiles/<id>.txt`).
6. In the pull request say which controller you tried it on, if any. Flip
   `tested_on_hardware` to `true` only after someone saw it work.

## Sending a wizard profile to the project

*Export…* in the controller settings shows the TOML. Check `name`, put the
controller's model in the pull request, and add the file as
`profiles/controllers/<id>.toml`; keep `source`. Run steps 4 and 5 above. The
wizard sets `tested_on_hardware = true`: the person who made it saw it work.

## Controllers that need a mode

The Launchpads light pads by SysEx only in *Programmer mode*. KLight does not
switch it: set it on the device (Launchpad Mini MK3: hold Session, then press the
bottom Scene Launch button; for the others see the manual of the device).
