---
title: "Build a virtual console for your lights"
description: "Lay out your own lighting console on screen: buttons, faders, knobs, cue list players and position pads, in frames and pages, locked in Show mode."
---

# Build a virtual console

The virtual console is the surface you play the show with: buttons, faders,
knobs, cue list players, grouped in frames and pages. You build it in
**Design mode**, then switch to **Show mode**: the widgets are live and the
layout is locked, so nothing moves by mistake.

![The Virtual Console in Design mode](../../images/shots/vc-design.png)

1. **The toolbar** adds a widget, in three groups: **Play** (*Button*,
   *Slider*, *Knob*, *Cue list*, *Fader bank…*), **Move** (*Animation*,
   *Position pad*, *Focus pad*) and **Layout** (*Frame*, *Solo frame*, *Frame
   from functions…*, *Label*, *Clock*).
2. **Frame from functions…** makes a frame with one button per function, in
   one step.
3. **Fader bank…** makes a frame of faders, bound in one go. See [Faders and
   fader banks](/how-to/live/faders).
4. **Map**: click a widget, then move a control of your MIDI controller. See
   [Use a MIDI controller](/how-to/hardware/midi-controllers).
5. **Design mode / SHOW mode**, at the top of the bar on the right, switches
   between the two.

## Start quickly: a frame from functions

1. Choose **Frame from functions…**.
2. Tick the functions; they become buttons in the order you tick them.
3. Choose **Frame**, or **Solo frame** for one at a time, and a name.
4. Choose **Create N buttons**.

![A solo frame of looks and a frame of effects, in Show mode](../../images/shots/vc-show.png)

1. A **solo frame**: starting one of its buttons stops the others. Use it for
   looks that replace each other.
2. A **frame**: its buttons play together.

## Set up a widget

Click a widget in Design mode to see its properties on the right.

![The properties of a button](../../images/shots/vc-properties.png)

A button has a *Label*, a size, a *Color*, an **Action** and a **Function**.
The actions:

| Action | What a press does |
| --- | --- |
| Toggle | starts the function, or stops it |
| Flash | plays the function while held |
| Restart | plays it again from the start (a chaser from its first step); starts it if stopped |
| Pause | freezes it where it is; the next press goes on from the same point |
| Speed | plays the function at ×¼, ½, 1, 2 or 4 the tempo, without losing its place |
| Blackout | switches the blackout on or off |
| Stop all | stops everything that plays |
| Tap tempo / Resume sync | taps the tempo, or follows the tempo source again, see [Tap the tempo](/how-to/tempo/tap) |
| Reset focus / Recall focus | moves the focus of an area, see [Fit movements to the venue](/how-to/programming/areas) |
| Palette (toggle) / Palette (flash) | applies a palette to a group, see below |
| Release bank / Release all faders | gives channel faders back, see [Faders](/how-to/live/faders) |

*Speed* lights while the function runs at that factor; to go back, use a
second *Speed* button set to ×1.

### Cue list widget

A **cue list** widget plays a cue list or a chaser. It shows where it is and has
**◀** previous, **▶** next, **❚❚** pause and **■** stop buttons; each one can be
mapped to a controller key (select the widget, then *Learn next*, *Key:
next*…). A cue list does Back and Go; a chaser moves one step, and wraps at
its ends if it loops (one that does not stays on the first or last step). Next
on a stopped function starts it. See
[Switch between chasers](/how-to/live/switch-chasers).

### Palette buttons

A button set to *Palette (toggle)* or *Palette (flash)* applies a palette to a
group, with its own fade, without a function: the first press applies it, the
next removes it (a flash one is applied while held).

An applied palette wins over scenes and effects, but the programmer and the
Simple Desk stay above it. Intensity takes the highest level; for color,
position and beam the last palette button pressed wins, and removing it gives
back the one pressed before. With no color of its own, the button shows the
palette's color. *Stop all* removes the palettes too.

### Animation widget

The *Animation* widget controls movements (a widget saved with a matrix effect
keeps working) while it plays,
without changing the saved effect: *Start*/*Stop*, *Reset*, *Speed*, and for
a movement *Size* and *Opening*, for a matrix *Chase width*, *Spread* and
*Level*. What you move lasts until *Reset*, another show, or the effect is
deleted; it is not saved and cannot be undone.

#### Move and resize a movement live

On a movement, the widget draws the shape. Drag its center to move it; drag the
handle on its right edge for the width and the one on its top edge for the
height (or focus a handle and use the arrow keys, Shift for bigger steps). The
lights follow at once. It works in degrees; on a movement
[written on an area](/how-to/programming/areas) the center goes from -1 to 1
and the size is a fraction of the area. *Size* still scales the shape on top of
what you drew. Make the widget tall enough to see the drawing.

#### Switch between movements

In the widget's panel, **Choose animations…** picks the movements of the widget,
one or up to 16, in the order you want. With more than one, each gets a button: pressing it starts that movement and stops the others
of the widget, and pressing the one that plays stops it. *Start*/*Stop*,
*Speed*, *Size* and *Opening* act on the last one you pressed (so do a MIDI
controller's Start/Stop, speed and size mappings). *Start* only starts that
one: it does not stop the others, only the pattern buttons do.

The position and size you drew belong to the widget: when you change pattern,
the new one draws where the last one was. For that, all the patterns of a
widget must be in degrees, or all relative to the scenes, or all on the same
area; otherwise moving the drawing says which pattern differs. *Reset* gives
every pattern back its saved values.

::: tip
For an eight in a part of the floor, with heads hanging above it, set the
movement in degrees (not on an area), point the heads there once with the
[3D view](/reference/screens/stage#point-the-heads-at-a-spot), and drag the
drawing to fine-tune it.
:::

## Frames with pages

Set **Pages** in a frame's panel (and optionally *Page names*, comma
separated, and *Circular*, so the last page goes on to the first). The header
shows ◀ and ▶ with the page. Only the widgets of the page showing are visible
and active; what the others started keeps running. New widgets go on the page
the selected frame is showing. A page cannot be removed while widgets sit on
it. Every frame starts on its first page when the show loads.

## Edit the console

- **Select**: click a widget; Shift-click adds or removes one; drag a
  rectangle on an empty place to select every widget it fully contains.
- **Move**: drag any selected widget and all of them move. **Grid** snaps
  moves to 10 px; off, they move by 1 px.
- **Copy, paste, duplicate, delete**: Ctrl+C, Ctrl+V into the selected frame
  (or onto the console), Ctrl+D, Delete. A copy has the same functions and
  settings, but **not the MIDI mappings**.
- **Move into or out of a frame**: Ctrl+X, then Ctrl+V into the selected frame.
  The widgets keep their MIDI mappings.
- **Duplicate row…** makes several copies in a row or column. Each copy can
  take the next function of the same folder, the next channel, or the same
  channel of the next member of a group.
- **Align and distribute**: with several widgets of the same frame selected,
  line them up or spread them at equal gaps.

Each of these is one step of *Undo*.

## Play it from the keyboard

A key of the computer keyboard can play a widget in Show mode: useful when a
MIDI controller is missing or dead during an event.

1. In Design mode, select the widget and choose **Learn key**, then press the
   key. Frames have *Key: next page* and *Key: previous page*; a channel
   fader has *Key: release*.
2. In Show mode, press the key. It does what a click does: a *Flash* is on
   while the key is held, a *Toggle* switches at each press.

`Shift`, `Ctrl` and `Alt` are part of the key: `G` and `Shift+G` are two keys.
Keys the browser or the system keeps (`Esc`, `Tab`, `F5`, `Ctrl+W`…) cannot be
used. A key does nothing while you type in a field, in Design mode, or if its
widget is on a page that is not showing.

## See also

- [Change the show during a show](/how-to/live/sandbox): edit without
  touching the lights
