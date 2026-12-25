---
title: "Cue lists for theatre and concerts"
description: "Record lighting cues, set their fades and delays, and run them with GO: how to build a cue list for theatre or a concert in KLight."
---

# Cue lists

A cue list runs a show one look at a time: each **GO** fades to the next cue.
Use it for theatre, concerts with a set list, or anything that follows a
script.

You record each cue from the [Simple Desk](/how-to/live/simple-desk): set the
lights there, then record. The cue keeps what you set, and the list plays the
cues in order.

## Create a cue list

In the **FX** screen, choose **New › Cue list**. The new list opens in the editor,
on the right. Type its name at the top.

![The New Cue list button in the Functions panel of the FX screen](../../images/shots/cue-list-new.png)

## Record cues

1. Open the **Simple Desk**, pick the lights and set them: intensity, color,
   position.
2. Go back to the cue list in **FX** and choose **Record cue**.

![The Record cue button in the cue list editor](../../images/shots/cue-list-record.png)

The new cue goes after the one playing, or at the end of the list when the
list is stopped. It is numbered between its neighbours: a cue recorded
between 1 and 2 becomes 1.1.

Repeat for every look of the show. Clear the Simple Desk between cues if the
next look should not keep what you set for the last one.

::: tip Change a cue later
Set the lights in the Simple Desk and choose **Update** on the cue's row: the
values are added to the cue, and the ones it already had for the same lights
are replaced.
:::

## The editor

![The cue list editor, with four numbered areas](../../images/shots/cue-list-editor.png)

1. **Transport**: **GO** plays the next cue, **Back** goes to the one before,
   **Pause** holds the fade where it is, **Stop** ends the list.
2. **Status**: the cue playing, how far its fade is, and the next one. When the
   next cue follows by itself, the time left is shown.
3. **Record cue**: a new cue from what the Simple Desk is setting.
4. **The cues**, one row each, edited in place.

## Edit a cue

Everything about a cue is edited in its row:

![The row of a cue, with numbered fields](../../images/shots/cue-list-row.png)

1. **Number**: the order of the list.
2. **Name**.
3. **Follow**: *Wait for GO*, or go on by itself after a time.
4. **Move in black**: *List* (as the list), *On* or *Off* for this cue.

Between the name and *Follow* are **Fade in**, **Fade out** and **Delay**. A
bare number is in seconds; `2 beats` follows the tempo.

On the right of the row:

| Button | What it does |
| --- | --- |
| **Update** | adds what the Simple Desk is setting to the cue |
| **⋯** | *Duplicate*, *Move up*, *Move down* and *Remove* the cue |

The play button at the start of a row jumps straight to that cue.
**Renumber**, in the **⋯** menu at the top of the editor, numbers the cues 1,
2, 3 again.

## Run the list

Choose **GO**. The first cue fades in; the header shows it as playing and
names the next one.

![The cue list playing its first cue](../../images/shots/cue-list-running.png)

1. **GO** plays the next cue.
2. The cue playing, with the progress of its fade.
3. The next cue.

::: info Move in black
With **Move in black** on, a moving head that is dark in a cue moves in
advance to where it lights up in the next cue, so the audience does not see it
travel. Set it for the whole list in the header, or per cue in its row.
:::

## See also

- [A theatre show](/tutorials/theatre-cue-list): a whole theatre
  show, step by step.
- [Tempo, beats and bars](/concepts/tempo): fades in beats.
