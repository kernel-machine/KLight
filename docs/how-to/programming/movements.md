---
title: "Moving head effects: circles, eights and fans"
description: "Make moving heads draw circles, eights, lines and fans: draw the shape in degrees of pan and tilt and spread it over the group."
---

# Movement effects

A movement makes the moving heads of a group draw a shape: a circle, an
eight, a fan… You draw it on a preview, in degrees of pan and tilt.

## Create a movement

1. In the **FX** screen, choose **New › Movement**.
2. Choose the **Group** of moving heads.
3. Pick the shape and draw it.

![The movement editor](../../images/shots/movement-editor.png)

1. **The preview**: drag the center to move the shape, and the handles on its
   right and top edges to resize it. Or focus them and use the arrow keys,
   Shift for 10°. The shaded area is out of reach of the group's lights: if
   part of the shape goes there, a warning says so, because there the heads
   stop at their limit.
2. **Group**: the lights that move.
3. **Type** of shape, each with its own setting below the menu:

   | Shape | Setting |
   | --- | --- |
   | Circle, eight, line | — |
   | Polygon | 3 to 12 sides |
   | Sine wave | 1 to 8 waves |
   | Fan | how long it holds open and closed |
   | Lissajous | the waves on X and on Y |

4. **Phase between the heads**: *Together*, *Wave* or *Even* share the cycle
   among the heads (0°, 180° and 360°). The heads are numbered in group
   order, as in the list below the preview.

**Position** has the center, size and rotation, also set by dragging the
drawing.

## More settings

- **Mirrored**: every second head, or the second half of the group, draws the
  shape mirrored left to right (⇄ in the list, dashed on the preview).
- **Fan**: the heads open to opposite sides from the center, the outer ones as
  far as the opening, and close again. Choosing it sets *Together*; *Mirrored*
  is not offered.
- **Mode**: loop, single shot (one cycle, then it stops) or ping-pong
  (forward, then back).
- **Fade in** grows the shape from its center when it starts; **Fade out**
  shrinks it back when it is stopped.
- When it stops, the heads stay where they are, unless a scene or a fader sets
  their position. To send them to a rest position, start a scene with that pan
  and tilt.
- **Relative to the position of the scenes** adds the shape to where the
  scenes put each head: the center becomes an offset from there.
- **Area**: write the movement on a part of the room instead of in degrees.
  See [Fit movements to the venue](/how-to/programming/areas).

The header has **Start**/**Stop** and the **⋯** menu.

## See also

- [Set up a moving head](/how-to/patch/add-fixtures#set-up-a-moving-head):
  orientation and position limits
