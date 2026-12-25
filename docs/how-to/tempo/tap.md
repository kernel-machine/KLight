---
title: "Tap the tempo of the lights"
description: "Set the BPM of chasers and effects by tapping, and choose between tap, MIDI clock, Ableton Link and VirtualDJ as the tempo source."
---

# Tap the tempo

Beats drive chasers, effects, and fades set in beats. The tempo comes from one
source at a time, chosen in **Devices** → **Tempo source**:

| Source | Where the tempo comes from |
| --- | --- |
| **Tap** | the *Tap* button. KLight starts on it. |
| **MIDI clock** | the clock a connected MIDI device sends |
| **Ableton Link** | the Link session of the local network: see [Follow Ableton Link](/how-to/tempo/ableton-link) |
| **VirtualDJ (OS2L)** | the DJ software: see [Follow VirtualDJ](/how-to/tempo/os2l) |

The status bar shows the BPM and the source.

## Tap

Press **Tap**, in the bar on the right, in time with the music. Its label
shows the BPM. You can also tap with a console button set to *Tap tempo*, or a
control of your MIDI controller mapped to *Tap tempo* (**Devices** → **Learn**).

## A tap takes over

With MIDI clock, Link or OS2L chosen, a tap **takes over**: KLight keeps your
tempo, for as long as you like, until you press **Sync**, below *Tap*. A
console button set to *Resume sync* does the same, and blinks meanwhile.
Choosing a source in the menu does the same too.

## If the source goes away

The tempo keeps running at its last value, and the bar says so.

The source is not saved in the show: KLight starts on *Tap*. After a crash,
it restarts with the source you had chosen.
