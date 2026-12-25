---
title: "How looks combine: layers and priorities"
description: "What happens when scenes, chasers, effects, palettes and the Simple Desk set the same light: the layers of KLight, from functions to grand master."
---

# How looks combine

Scenes, chasers, effects, palettes, the Simple Desk: many things can set the
same light at once. KLight combines them in layers, from bottom to top:

| Layer | What is in it |
| --- | --- |
| 1. Functions | scenes, chasers, cue lists, collections |
| 2. Effects | movements and matrix effects |
| 3. Live palettes | palettes applied by console buttons |
| 4. Programmer | the Simple Desk |
| 5. Preview | what an editor is trying out on the lights |
| 6. Masters | grand master and blackout |

Channels set one by one (the *DMX channels* of the Simple Desk, or a [channel
fader](/how-to/live/faders)) sit above the preview: they win over everything,
except the masters.

## Highest or latest

Inside the layers, two rules decide which value a channel gets:

- **Intensity: the highest wins** (called *HTP*, highest takes precedence).
  Two scenes at 40% and 70% give 70%. A light never goes darker because
  something else started.
- **Everything else: the latest wins** (called *LTP*, latest takes
  precedence). Color, position, gobo: the last scene started decides, and a
  higher layer wins over a lower one.

Inside a [collection](/reference/screens/fx), the highest wins on every
channel, position and wheels included.

## A scene that covers another stops it

When a scene you start sets every channel another one sets, and wins on each
of them, the older scene would have nothing left to show. KLight stops it: it
fades out with its own times, and its buttons go off. Stopping the new scene
does not bring it back.

A scene that leaves some channel of the older one free, or is lower on an
intensity, stops nothing. A *Flash* button stops nothing either: released, it
gives back what it covered.

## What always holds

- **Blackout** puts every intensity at zero, always.
- **Grand master** at zero means no light is on; it never moves pan or tilt.
- **Position limits** of a moving head are respected, whatever any layer asks.
- A **fade** always moves steadily from start to end and arrives exactly on
  time.
