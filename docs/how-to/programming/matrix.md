---
title: "Matrix effects on LED bars and pixels"
description: "Play chases, waves, rainbows and scrolling text over pixel bars and walls of LED pars, with matrix effects that can follow the beat."
---

# Matrix effects

A matrix effect draws patterns of color or intensity on a grid of lights: a
pixel bar, a wall of pars. The grid is the one of the group (see [Make a
group](/how-to/patch/add-fixtures#make-a-group)).

## Create a matrix effect

1. In the **FX** screen, choose **New › Matrix**.
2. Choose the **Group**.
3. Pick a pattern and its colors.

![The matrix editor](../../images/shots/matrix-editor.png)

1. **Group**: the preview shows one cell per head, numbered in group order.
2. **The pattern controls** the *Color* of the lights, or only their *Dimmer*.
3. **Pattern**:

   | Pattern | What it does |
   | --- | --- |
   | Solid | one color everywhere |
   | Chase | a line runs across the grid; it can be wider than one cell (*Width*) and leave a fading trail behind it (*Tail*) |
   | Stripes | lit and dark lines alternate (*Width* and *Gap*); every step moves them one line, so with one and one they swap |
   | Wave | smooth waves of color, *Wavelength* cells long; *Gap* adds dark cells between them |
   | Gradient | colors blend across the grid |
   | Fill | fills the grid one line at a time |
   | Rainbow | runs through every hue; *Rainbows* is how many fit the grid |
   | Twinkle | lights a share of the cells at random |
   | Text | writes text on the grid |

   Chase, stripes, wave, gradient and fill move across the **Columns**, the **Rows** or
   **From the center**, in rings.

   A fill goes from the top (or the left, or the center). To fill from the
   bottom up, choose **Rows** and set the direction to **Backward** in *Timing*:
   it then starts from the bottom (or the right, or the outer ring).

**Colors** has the colors of the pattern; they stay when you change pattern.
Each light gets the color as a scene would give it: its white or amber,
cyan/magenta/yellow or the nearest slot of its color wheel.

**Timing** has the length of one **step** (one beat for a new effect; in beats or
seconds; the editor says
how many steps make a cycle on this grid), the **Mode** (loop, single
shot or ping-pong), and **Fade in** / **Fade out**, which bring the level up
when it starts and down when it is stopped.

## On the dimmer

With *Dimmer*, the colors become levels (the brightness of the pattern) and
the lights keep the colors of the scenes. For example: a scene gives the bar
its colors without intensity, and a wave on the dimmer runs over them.

Intensity adds up, the highest wins: a scene that also sets the intensity
keeps the lights at least that bright. *Rainbow* has no colors to pick, so it
is not offered on the dimmer.

Lights whose dimmer shares a channel with the strobe follow the pattern too. If
a scene sets a strobe or an open shutter on one of them, that light stays on
the strobe and the pattern does not dim it. A light that cannot be dimmed at
all is named in a warning when you save the effect.
