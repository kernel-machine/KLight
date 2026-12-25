---
title: "Patch DMX fixtures from the library"
description: "Patch moving heads, LED pars and bars from a library of about 1800 DMX fixtures, the same definitions as QLC+, then group them."
---

# Add fixtures from the library

KLight uses the same fixture definitions as [QLC+](https://www.qlcplus.org/):
about 1800 lights are ready to use. You patch them in the **Fixtures** screen.

![The Fixtures screen: the universes on the left, Add fixtures on the right](../../images/shots/fixtures-screen.png)

1. **Universes**: every universe and the fixtures patched in it, with their
   addresses and groups.
2. **Add fixtures**: the library, and where the new fixtures go.

## Patch fixtures

![The Add fixtures panel, with numbered fields](../../images/shots/add-fixtures.png)

1. **Search** by manufacturer or model, or pick them in the lists below.
2. **Manufacturer**.
3. **Model**.
4. **Mode**: how many channels the fixture uses. It must match the mode set
   on the light. The table below lists the channels of the mode.
5. **Universe**.
6. **Address**: the first channel. KLight suggests the first free address;
   **First free** finds it again after you typed another one.
7. **Count**: how many fixtures to patch. They go one after the other.
8. **Name**: by default the name of the model. Fixtures are numbered: *Front 1*,
   *Front 2*…
9. **Patch**.

If the address overlaps a fixture that is already patched, KLight says so
before patching.

::: tip More universes
**+ Universe**, at the top of the list, adds a universe. Each universe is
sent to its own output: see [Connect a DMX interface](/how-to/hardware/dmx-interfaces).
Deleting a universe deletes its fixtures too.
:::

## Make a group

A group is a set of fixtures you program together: "the front pars", "the
moving heads". Scenes, effects and the console all work on groups.

1. Tick the fixtures in the list.
2. Choose **Create group** and give it a name.

![Two fixtures ticked and the Create group button](../../images/shots/create-group.png)

The group opens in its editor:

![The editor of a group](../../images/shots/group-editor.png)

1. **Name** of the group.
2. **Grid**: how many columns and rows the heads fill. Matrix effects draw
   on this grid.
3. **Arrange** puts the heads on the grid row by row, in patch order.
4. **The heads**, numbered. Drag one onto another to change the order: the
   order drives chases, fans and the phase of effects.

**Add selected** adds the fixtures ticked in the list. **Delete group** takes
the group out of the scenes and cues, with what was set on it. A group that a
movement, a matrix or a palette button of the console uses cannot be deleted:
the message names them.

## Set up a moving head

Click a fixture in the list to see its settings.

![The settings of a moving head](../../images/shots/fixture-settings.png)

1. **Orientation**: *Invert pan*, *Invert tilt*, *Swap pan/tilt* and *Upside
   down*, for heads that are mounted differently. Positions and effects then
   point the same way on every head.
2. **Position limits**: with *Limit the position*, the head never goes beyond
   the pan and tilt you set, whatever plays. Use it to keep the beams away
   from the audience or the truss. The movement editor shades what is out of
   reach.
3. **Areas**: the parts of the room a movement can cover. See [Fit movements
   to the venue](/how-to/programming/areas).

Name, mode, universe and address can be changed here too.

## Find a light on stage

The bulb on each fixture of the list lights it at full, in white where it
mixes colors, so you can see which one it is. Press it again to turn it off;
several can be lit together. It stores nothing and works only in Design mode.

## See also

- [Rearrange the patch](/how-to/patch/patch-grid)
- [Make a fixture definition](/how-to/patch/fixture-editor), for a light that
  is not in the library
