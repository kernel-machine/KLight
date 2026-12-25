---
title: "Connect a DMX interface: Enttec USB and Art-Net"
description: "Set up an Enttec DMX USB Pro, Pro Mk2, Open DMX or an Art-Net node in KLight, assign universes to outputs and fix nodes that do not show up."
---

# Connect a DMX interface

Each universe of the show is sent to one output. You assign them in
**Devices** → **Outputs**.

1. Plug in the interface.
2. In **Devices**, under the universe, choose the kind of interface and the
   device. **Rescan USB** looks for interfaces again.

Interfaces are matched by their USB serial number: plugging them into another
port keeps the universe. The status bar shows the state of each output.

## Supported interfaces

| Interface | Notes |
| --- | --- |
| **Enttec DMX USB Pro** | recommended for live use: it repeats the last frame by itself |
| **Enttec DMX USB Pro Mk2** | the same, with two DMX outputs |
| **Enttec Open DMX** | the computer generates the signal: if the engine stops, the output stops too ("no hardware buffer") |
| **Art-Net** | over the network |

### Pro Mk2: two universes

Patch one universe to each output: choose *Enttec DMX USB Pro Mk2* for both,
the same serial number, and output 1 for one universe and output 2 for the
other. A plain Pro has one output only: use *Enttec DMX USB Pro* for it.

### Open DMX refresh rate

The refresh rate of an Open DMX can be set from 1 to 43 Hz (default 30 Hz, as
in QLC+). Rates near 43 Hz leave little room on a busy computer.

### Art-Net

Choose *Art-Net* for a universe, then a node from the list or *Broadcast
(every node)*. **Art-Net nodes on the network** lists the nodes that answer,
refreshed every few seconds.

The Art-Net universe the frames go to is the universe number minus one, unless
you set another. Picking a node that outputs a single universe fills it in.

If no node shows up, check that the computer and the nodes are on the same
subnet, and that the firewall lets UDP port 6454 through.

## No interface?

KLight works all the same: the DMX monitor and the stage views show what would
go out. Open them with **Monitor**.
