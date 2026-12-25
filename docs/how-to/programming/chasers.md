---
title: "Chasers: light sequences in time with music"
description: "Make a chaser that plays scenes one after the other, in a loop, once or back and forth, with hold and fade times in milliseconds or beats."
---

# Chasers

A chaser plays scenes one after the other: in a loop, once, or back and forth. Its times can be
in milliseconds or in beats, so it follows the music.

## Create a chaser

1. In the **FX** screen, choose **New › Chaser**.
2. In the dialog, tick the scenes to use as steps, in the order you want them.
   Ticking a folder adds all of it, in order.
3. Choose **Add steps**.

**Add steps…** in the editor adds more later. The same scene can be a step
more than once. A step can also be another chaser (see [Switch between
chasers](/how-to/live/switch-chasers)), but not the chaser itself, nor one that
has chasers as steps. Cue lists cannot be steps.

## The editor

![The chaser editor](../../images/shots/chaser-editor.png)

1. **Settings** of the whole chaser: *Hold* (how long each step stays) and
   *Fade*, as beat lengths from 1/32 to 32 beats; *Mode* (loop, single shot
   or ping-pong) and *Direction* (forward or backward). *Advance* chooses whether
   the chaser changes step after each hold (*timed*) or only when you press
   **▶**, **◀** or click a step (*by hand*); by hand, the holds do not apply.
   *Shuffle* plays all the steps once per pass in a new random order and
   loops (mode and direction then do not apply); the first step of a pass is
   never the one that ended the pass before. *Change on the beat* makes **▶**,
   **◀** and clicks on a step wait for the next beat of the show: the button
   blinks while the change is waiting, and several presses add up. Off, they
   change right away. Starting a stopped chaser is never delayed. The time of
   one pass at the current tempo is shown.
2. **Timeline**: every step as long as it lasts. While the chaser runs, the
   current step is marked and a click on any step jumps there. While it is
   stopped, a click picks a step and previews it.
3. **Steps**: each step can have its own *Hold* and *Fade*; "= 1 beat" means
   it follows the chaser. **⧉** duplicates a step, **×** removes it. Drag the
   ⠿ handle to reorder, or focus it and use ↑/↓.
4. **Add steps…**

The header has **◀** and **▶** to step back and on, **Start**/**Stop**, and
**Live preview on the lights**.

## See also

- [Tempo, beats and bars](/concepts/tempo)
- [Tap the tempo](/how-to/tempo/tap)
