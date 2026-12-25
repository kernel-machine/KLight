---
title: "Lighting scenes"
description: "Create a lighting scene in KLight: pick the lights, give them intensity, color and position, and let KLight work out the DMX values."
---

# Scenes

A scene is a look: which lights, and what they do. You say what you want
(an intensity, a color, a position in degrees) and KLight works out the DMX
values for each light.

## Create a scene

In the **FX** screen, choose **New › Scene**. The new scene opens in the editor.
Type its name at the top.

::: tip From the Simple Desk
Set the lights in the [Simple Desk](/how-to/live/simple-desk) and choose
**Save as scene**: the scene keeps what the desk was setting.
:::

## The editor

![The scene editor](../../images/shots/scene-editor.png)

The editor follows the work, in order:

1. **Lights**: *Add lights…* picks the groups and fixtures of the scene. The
   × next to one takes it out. Each light shows its color and intensity in
   the scene; its bulb lights it at full, to find it on stage.
2. **Set**: choose what the next values go to (*All lights*, a group, a
   fixture), then an attribute (*Intensity*, *Color*, *Position*, *Palette*…)
   and move its control. The value goes into the scene as soon as you let go.
   Only what the lights can do is offered: a dimmer has no color.
3. **Values** or **DMX channels**: the scene as a list of values, or as
   faders, one per channel.
4. **Timing**, folded into one line: fade in, fade out, delay, and a delay
   spread over the lights of a group. Each attribute can have its own times.
5. **Start** runs the scene with its own times. **Live preview on the lights**
   shows the scene on stage while you edit it, without starting it.

Pan and tilt can also be dragged on an XY pad: *Fine*, or Shift, moves ten
times slower.

### How values combine

Values apply in order: on every channel the last one wins, whatever it goes
to. A value that later ones override entirely is greyed out as "no effect".

## Other actions

The **⋯** menu has *Duplicate*, the programmer and *Delete*. Every change can
be undone with **Undo**.

## Organize the functions

The list on the left holds every function of the show, by type: scenes,
chasers, cue lists, movements, matrix effects.

- **New folder…** makes a folder. A folder holds one type of function.
- **Ctrl-click** (⌘-click on a Mac) picks several functions; **Shift-click**
  picks every row between. From the keyboard: Space and Shift+Space.
- The bar above the list then moves them into a folder (*Move to…*, or *Top
  level*) or deletes them after asking once. Dragging one of them takes the
  others along. One *Undo* brings everything back.
- **Esc** goes back to the function being edited.

## See also

- [Intentions, not channels](/concepts/intentions)
- [Palettes](/how-to/programming/palettes): colors and positions stored once
