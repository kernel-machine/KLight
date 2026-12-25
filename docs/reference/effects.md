---
title: "Movement and matrix effect parameters"
description: "Every setting of the movement and matrix effects of KLight, with its values and range."
---

# Effect parameters

Every setting of movement and matrix effects, with its range. How to use them:
[Movement effects](/how-to/programming/movements), [Matrix
effects](/how-to/programming/matrix).

## Movement effects

### Lights

| Setting | Values |
| --- | --- |
| Group | the moving heads that draw the shape |
| Area | none (degrees), or an area of the room: see [Fit movements to the venue](/how-to/programming/areas) |
| Relative to the position of the scenes | off: the shape is in absolute degrees; on: it is added to where the scenes put each head |

### Shape

| Type | Its own setting | Range |
| --- | --- | --- |
| Circle | — | |
| Eight | — | |
| Line | — | |
| Polygon | Sides | 3 to 12 |
| Sine wave | Waves | 1 to 8 |
| Fan | Hold open and closed: the part of the cycle spent still | 0 to 40 |
| Lissajous | X waves, Y waves | 1 to 12 each |

### Position

| Setting | In degrees | On an area |
| --- | --- | --- |
| Center pan, center tilt | degrees | −1 to 1 (the edges of the area) |
| Width, height | degrees | 0 to 2 (2 = the whole area) |
| Rotation | degrees | degrees |

### Heads

| Setting | Values |
| --- | --- |
| Phase between the heads | *Together* (0°), *Wave* (180°), *Even* (360°), or any spread from 0° to 360° |
| Mirrored heads | *None*, *Every second head*, *Second half of the group* |
| Opening (fan only) | how far the outer heads open |

## Matrix effects

| Setting | Values |
| --- | --- |
| Group | the lights, on the grid of the group |
| The pattern controls | *Color* (color and intensity) or *Dimmer* (intensity only) |
| Pattern | Solid, Chase, Stripes, Wave, Gradient, Fill, Rainbow, Twinkle, Text |
| Moves (chase, stripes, wave, gradient, fill) | *Columns*, *Rows*, *From the center* |
| Width (chase) | 1 to 16 cells |
| Tail (chase) | 0 to 32 cells behind it that fade to the background |
| Width, Gap (stripes) | 1 to 16 lines each: lit lines, then dark ones |
| Wavelength (wave) | 1 to 32 cells |
| Gap (wave) | 0 to 32 cells: the dark space between one wave and the next |
| Rainbows (rainbow) | 0.25 to 4: how many fit the grid |
| Density (twinkle) | 0 to 1: the share of cells lit |
| Colors | the colors of the pattern, and the background |

## Timing (both)

| Setting | Values |
| --- | --- |
| Cycle (movement) | the length of one cycle, from 1/2 to 512 beats (or seconds) |
| Step (matrix) | the length of one step, in beats or seconds; a cycle lasts as many steps as the effect has on its grid: one per line (column, row or ring) for chase, wave, gradient and rainbow, one more for fill, width plus gap for stripes, one per column of text and of the grid for text, 8 for twinkle, 1 for solid |
| Mode | *Loop*, *Single shot* (one cycle, then it stops), *Ping-pong* (forward, then back; the first and last step are played once at each turn) |
| Direction | *Forward* or *Backward*; a backward fill fills from the other end (bottom, right or outer ring) |
| Fade in | grows the effect when it starts (a movement from its center) |
| Fade out | shrinks it when it is stopped |

Beat lengths, and the speed a running effect can be played at, are in
[Limits](/reference/limits).
