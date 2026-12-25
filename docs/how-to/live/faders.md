---
description: "Use faders on the virtual console to play functions, set speeds or drive DMX channels directly, and create a whole fader bank at once."
---

# Faders and fader banks

A slider of the [virtual console](/how-to/live/virtual-console) can play a
function (*Playback*, *Submaster*), set its speed (*Speed*), or set DMX
channels directly (*Channel*).

## A channel fader

A channel fader sets DMX channels directly and **wins over everything**:
scenes, effects, the programmer and the preview. Grand master and blackout
still dim the intensity channels it holds, and the position limits of a
moving head still apply.

Add a **Slider**, choose *Mode* → *Channel* and what it *Drives*:

- **Channel of a fixture**: it follows the fixture if you re-address it;
- **Channel of a group**: one fader for the same channel of every light, for
  example all the strobes;
- **DMX address**: one address of a universe.

A 16-bit channel, such as pan with its fine channel, is driven as a whole.

The slider **takes the name of what it moves**: "Spot 1 · Pan", "Pars ·
Strobe", "DMX 1.300". For a *Playback* or *Submaster* slider, the name of its
function. A name you typed yourself is never replaced.

### Take and release

A fader does nothing until you move it: then it takes its channels and lights
up. While it is not taken, it shows what its channel is getting from below.

The **↺** badge on the fader gives the channels back to what plays below, at
once or in the fader's *Release fade* (in beats). A button with the action
*Release bank* (every channel fader in its frame) or *Release all faders* does
the same. Pan and tilt that nothing below sets stay where they are.

The Simple Desk and the faders write the same channels: the last one you
touch wins. Releasing a channel in the desk, or clearing the programmer, frees
the fader at once.

## A speed fader

A slider in *Speed* mode shows and sets the speed of its function: ×1 is in
the middle, ×¼ at the bottom and ×4 at the top. Speed applies only to a
running function, and stopping it puts it back to ×1. Going to ×2 and back to
×1 leaves the function on the beat.

## A fader bank

In Design mode, **Fader bank…** creates a frame of faders in one step (one
*Undo* takes it away):

- how many faders (up to 64), on how many *Pages*;
- their size and mode;
- optionally, what they drive, in order: a channel of each light of a group
  ("the dimmer of each par"), consecutive channels of a fixture, or, for
  *Playback* and *Submaster* faders, a list of functions.

The faders are spread over the pages as evenly as they go (10 on 2 pages: 5
and 5). A channel bank has a *Release bank* button on every page. With 32
faders on 4 pages, an 8-fader controller reaches 32 channels.

The bank is named after what it moves, and each fader after its light,
channel or function. They are ordinary widgets: rename them as you like.
Select a frame first to put the bank inside it, on the page it is showing.

## Move a group of moving heads by hand

A **Position pad** sets the pan and tilt of every light of a group with one
gesture.

1. In Design mode, press **Position pad** in the toolbar. It needs a group of
   lights with pan and tilt, and starts on the first one.
2. Choose its **Group** in the properties: only groups with pan and tilt are
   offered. Lights of the group without a pan and a tilt channel are left out
   with a warning.
3. Leave Design mode and drag on the pad: across is pan, up is tilt.

It works like a channel fader: it does nothing until you move it, then it
*takes* the pan and tilt channels (the pad lights up) and they stay where you
put them over scenes, effects and the programmer. Press **↺** to give them
back, or use *Release bank* / *Release all*, or a controller key mapped to its
release. A **Release fade** makes them glide back. Every screen shows the pad
where it was put, and a restart keeps it there.

The pad covers the whole range of each channel, so the position does not follow
the orientation of the lights: for a pad that points in a direction, use a
focus pad on an area.

## On a MIDI controller

Select a fader in Design mode, choose **MIDI learn** and move the physical
fader. On a bank with pages, give the faders of each page the same physical
faders: the controller drives whichever page is showing.

A physical fader takes over only when it reaches or crosses the value of the
widget: a see-through cursor on the widget shows where the physical fader is
until then. So nothing jumps, for instance after a page change.

**Learn release** maps a key to the ↺ badge of a channel fader; its LED is on
while there is something to release.
