---
title: "Control DMX lights with a MIDI controller"
description: "Play your lights from a MIDI controller: connect it, map pads and faders to the virtual console with MIDI learn, and get LED feedback on the pads."
---

# Use a MIDI controller

A MIDI controller plays the virtual console: its pads press buttons, its
faders move faders. KLight can also light its pads to show what each widget is
doing.

## Connect

Plug in the controller: it appears by itself in **Devices** → **Controllers**.

![The Devices screen](../../images/shots/devices.png)

1. **Tempo source**: see [Tap the tempo](/how-to/tempo/tap).
2. **+ Add input**: DJ software over the network. MIDI controllers need no
   adding.
3. **Learn**: map a global control (grand master, blackout, tap tempo, resume
   sync) or bind a key.
4. **Controllers**: each connected controller, with its mappings and **Set
   up** for its LED feedback.
5. **Mappings**: every mapping of the show, with a filter.
6. **Outputs**: see [Connect a DMX interface](/how-to/hardware/dmx-interfaces).

## Map a control to a widget

1. Open the **Virtual Console** in Design mode.
2. Tick **Map**.
3. Click a widget, then move or press the control on the controller.

Or select the widget and choose **MIDI learn** in its properties. Frames have
*Learn next page* and *Learn previous page*.

Mappings are saved in the show. Remove one with the **×** next to it, in the
widget's properties or in **Devices** → **Mappings**. Deleting a widget deletes
its mappings too (*Undo* brings both back).

### Pages

The same control can be mapped to a widget on each page of a frame: it drives
the one of the page showing, and its LED follows.

### Faders that do not jump

A fader or knob mapped to a controller does not take effect until the physical
control reaches or crosses the widget's value. Meanwhile, a see-through cursor
on the widget shows where the physical control is. So nothing jumps, for
instance after a page change.

### Two things at once

If a control already drives something else on screen, KLight warns and says
what and where, for example *Widget "Fader" (in "Solo frame", page 1)*. Remove
that mapping if you do not want both to move.

## LED feedback

To light the pads, KLight needs a **profile** that says which bytes make which
color. In **Devices**, choose **Set up** (⚙) on the controller and pick its
profile:

- **Included with KLight**: the table below. The Launchpads must be in
  *Programmer mode*, a setting of the device.
- **From the QLC+ profiles**: the controllers of the QLC+ project, converted
  by KLight. Many offer a color table or several LED behaviours.
- **Yours**: made with the wizard. See [Write a controller
  profile](/how-to/hardware/controller-profiles).

Each profile says where it comes from and whether it was tested on the real
controller; one that was not may need a correction.

Mappings work without a profile: only the LEDs need it.

### Profiles included with KLight

<!--@include: ../../reference/_generated/controller-profiles.md-->
