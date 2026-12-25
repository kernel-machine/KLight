---
title: "MIDI controller profile format"
description: "The TOML format of KLight controller profiles: the MIDI bytes that light the pads of a controller in a color."
---

# Controller profile format

A controller profile tells KLight which bytes to send to a MIDI controller to
light a pad in a color. It does **not** map controls to widgets: that is MIDI
learn.

Most profiles are made with the [wizard](/how-to/hardware/controller-profiles).
Write one by hand only when you have the manufacturer's programming reference.

## The file

A profile is a TOML file; its id is the file name without `.toml`.

```toml
name = "Akai APC mini"                 # shown in the interface
source = "Akai APC mini protocol"      # the document the bytes come from
tested_on_hardware = false             # true only after trying it on the controller
kind = "palette"                       # none | on_off | palette | rgb_sysex
inactive_brightness = 0.2              # 0..1, how dim a widget that is off looks
max_messages_per_second = 500          # > 0
```

## Kinds

| Kind | What it sends |
| --- | --- |
| `none` | nothing: no LED feedback |
| `on_off` | `on` (default 127) and `off` (default 0), as the velocity of a note-on or the value of a control change |
| `palette` | the value of the nearest color of `colors` |
| `rgb_sysex` | a SysEx message with the color in it |

### `palette`

```toml
colors = [{ value = 5, color = "#ff0000" }, { value = 0, color = "#000000" }]
```

The value of the nearest color (in OKLab) is sent. Include a black entry, so
"off" can be shown.

### `rgb_sysex`

`template` holds hex bytes from `F0` to `F7`, and `max` the highest value of a
color byte. Placeholders:

| Placeholder | Replaced by |
| --- | --- |
| `{index}` | the note or controller number |
| `{r}` `{g}` `{b}` | the color scaled to `max` (at most 127) |
| `{r_msb}` `{r_lsb}` … `{b_lsb}` | an 8-bit color as two 7-bit bytes (`v >> 7` and `v & 0x7F`), with `max = 255` |

No data byte may exceed `7F`.

## Optional

- `simple_leds = [{ note = true, index = 100, on = 1 }]`: controls with a plain
  on/off LED (round buttons) in a profile that has colors.
- `led_controls = [{ note = true, index = 0 }, …]`: every control with an LED,
  so stale LEDs can be darkened at start. Must include every `simple_leds`
  control.

## Where profiles come from

For the same id, the order is: your profiles, then the ones shipped with
KLight, then the QLC+ ones. Shipped with KLight:

<!--@include: ./_generated/controller-profiles.md-->

To get a profile included in KLight, see the [contributor
guide](https://github.com/kernel-machine/KLight/blob/main/docs/controller-profiles.md).
