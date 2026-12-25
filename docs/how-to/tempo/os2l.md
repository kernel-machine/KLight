---
title: "Sync DMX lights with VirtualDJ (OS2L)"
description: "Connect VirtualDJ to your DMX lights over OS2L: KLight follows the beat of the deck, and the DJ pads play the virtual console."
---

# Follow VirtualDJ (OS2L)

VirtualDJ, and any software that speaks [OS2L](https://os2l.org), can give
KLight the beat and play the virtual console from its pads.

## Connect

1. In **Devices**, choose **+ Add input**. Keep the name and the port (8010)
   and choose **Add**. The input is saved in the show.
2. In VirtualDJ, keep the setting `os2l` on *auto*: it finds KLight on the
   network by itself (on Windows this uses Bonjour). If it does not, set
   `os2lDirectIp` to the address of the KLight computer and the port, for
   example `127.0.0.1:8010` on the same computer, and restart VirtualDJ.
3. VirtualDJ may connect only when it first has something to send: if the
   input stays *not connected*, press a button with an `os2l_button` action.

## Follow the tempo

In **Tempo source**, choose **VirtualDJ (OS2L)**: KLight follows the tempo and
the bar of the deck VirtualDJ sends. A single message delayed by the network
moves nothing. When the music stops, the tempo keeps running at its last
value. A tap takes over until *Sync*, as with the other sources.

## Play the console from VirtualDJ

Give a pad of VirtualDJ the action `os2l_button "strobe"` (any name). Then map
it like a controller key: **Map** in the Virtual Console, click the widget,
press the pad in VirtualDJ.

Each press switches a *Toggle*, *Palette* or *Blackout* widget on or off, and
does the action of the others (*Tap*, a cue list's GO…).
VirtualDJ is told which of these buttons are on, so its pads follow the
console, frame pages included.

The global actions (*Blackout*, *Tap tempo*, *Resume sync*) are learned in
**Devices** → **Learn**.

### Toggle or hold

With a *Toggle* widget (or *Palette*, *Blackout*):

- `os2l_button 'strobe'`: press to turn it on, press again to turn it off;
- `os2l_button 'fog' while_pressed`: on while the pad is held, off at the
  release.

Don't use `while_pressed` with a widget that does something at each press
(a cue list's GO…): it would do it twice.

### Flash

A *Flash* widget is on while the pad is held. VirtualDJ remembers a button it
was once told about and makes it an on/off switch: if you used the same name
for another widget before, restart VirtualDJ or pick a new name.

### Values

`os2l_cmd 1 50%` sends a value with a number. Map it to a fader, a knob or the
grand master: the value is set **at once**, so it works from a point of a
track (POI) too. Chain actions with `&`: `os2l_button "drop" & os2l_cmd 1 100%`.

VirtualDJ sends nothing when a command pad is released: **for a real flash
use `os2l_button`**.

Names count exactly, capitals included. See [OS2L messages](/reference/os2l)
for the full list.

## If the software goes away

The flashes it was holding are released; what is switched on stays on.

## Network

OS2L has no password: anyone on the network can press your buttons, so use a
network you trust. Allow TCP port 8010 and mDNS (UDP 5353) in the firewall.
