---
description: "KLight asks what you want from a light, such as a color, a position in degrees or a strobe in Hz, and works out the DMX channel values for each fixture."
---

# Intentions, not channels

Most DMX software asks you for numbers: channel 7 at 255, channel 8 at 40.
KLight asks what you want: *these pars in amber*, *these heads on the drums*,
*the strobe at 6 Hz*. It works out the numbers for each light. This is called
an **intention**.

## Why

The same intention means different numbers on different lights:

| You ask | An RGB par gets | A CMY par gets | A spot with a color wheel gets |
| --- | --- | --- | --- |
| orange | red 255, green 55, blue 0 | the same orange, mixed from cyan, magenta and yellow | the slot nearest to orange |

Ask once for the group, and every light does its best with what it has. A
light that cannot do it (a dimmer asked for a color) ignores that part, and
does the rest.

## What you can ask for

| Intention | In |
| --- | --- |
| Intensity | percent |
| Color | any color; KLight mixes it, or picks the nearest slot of a color wheel |
| Position | pan and tilt in **degrees**, taking each head's range and how it is mounted into account |
| Fan | the heads of a group spread over an angle, in group order |
| Zoom | degrees |
| Strobe | Hz |
| Gobo, prism | by name, when the fixture has it |

Lights with no intensity channel get a virtual one: KLight scales their color.
Some lights share one channel between the dimmer and blackout, strobe and
open: a "Dimmer/Strobe" channel on many LED washes, or the shutter channel of
spots such as the American DJ Auto Spot 150. KLight puts the intensity in the
dimmer part of that channel, so a high level never turns into a strobe. A
strobe, open or closed shutter asked for the same light wins over the
intensity while it is set, because the channel cannot do both; blackout still
closes it.

A light whose shutter only opens, closes and strobes cannot be dimmed: KLight
ignores the intensity and tells you so in the warnings.

## What it gives you

- **Swap a light** for another model and the show still works: the
  intentions are the same, only the numbers change.
- **Mounting does not matter**: a head hung upside down points where you ask,
  once its orientation is set in the patch.
- **Groups stay groups**: add a head to a group and a fan spreads over it
  again.
- **The DMX channels are still there** when you need them: the *DMX
  channels* tab of the scene editor and of the Simple Desk.

## Palettes are intentions too

A palette stores an intention once, for each fixture: a color, a position.
Scenes and cues refer to the palette, they do not copy it: change the palette
and every place that uses it changes. See [Palettes](/how-to/programming/palettes).
