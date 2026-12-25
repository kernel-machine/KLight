---
description: "How KLight keeps lights in time with music: tempo, beats and bars from tap, MIDI clock, Ableton Link or VirtualDJ, one source at a time."
---

# Tempo, beats and bars

KLight keeps a musical clock: **tempo** (BPM), **beat**, **bar**, and where in
the beat it is now. Everything timed in beats follows it: chaser steps, fades,
the cycles of effects.

## One source at a time

The clock follows one source, chosen in **Devices** → **Tempo source**: *Tap*,
*MIDI clock*, *Ableton Link* or *VirtualDJ (OS2L)*. The others are ignored.

- **You win.** With an external source, a tap takes the clock over until you
  press **Sync**. There is no timeout: during a song you can hold your tempo
  as long as you need.
- **It never stops.** If the source goes away, the clock keeps running at the
  last tempo, and the status bar says so.
- **No jumps.** When the source changes tempo, the beat follows smoothly;
  small differences are corrected over a few beats, so network jitter does
  not make the lights stutter.

## On the beat grid

A chaser step or an effect cycle in beats starts counting **on the beat**:
when the function starts, when you step it by hand, or when a step in
milliseconds ends. The steps of every chaser and the cycles of every effect in
beats fall on the beats of the clock, and on your taps: a tap is a beat.

So two chasers started half a beat apart still change step together.

## Beats or milliseconds

Times can be in beats (`2 beats`) or in seconds (`2`):

- **Beats** for anything that should follow the music: chasers, effects,
  fades in a club.
- **Seconds** for anything that should not: the fades of a play.

A function played faster or slower (*Speed*) keeps its place: going to ×2 and
back to ×1 leaves it on the beat.
