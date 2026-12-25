---
description: "How KLight keeps the DMX output going when something fails: a separate engine, a supervisor that restarts it, and shows saved after every change."
---

# Built to never go dark

During a show the lights must never stop. KLight is built around that: when
something fails, the output goes on.

The priorities, in order:

1. the DMX output never stops;
2. the values it sends are right;
3. the show is never lost;
4. the interface is responsive;
5. features and convenience.

## The engine runs on its own

KLight is two programs:

- the **engine** owns the show and sends DMX, 44 times a second, on a thread
  of its own;
- the **interface** is just a window onto it.

If the interface freezes or is closed, the engine goes on: the lights keep
playing. Open the interface again and it finds the show as it is.

## A supervisor watches the engine

A third, tiny program checks that the engine is alive. If the engine hangs,
the supervisor restarts it within a few seconds, with what was playing: the
cues, the levels, the mode, the tempo source.

## Each device on its own

Every DMX interface, controller and network input has its own thread. An
unplugged USB interface or a controller that stops answering does not touch
the others, nor the engine. When the device comes back, it picks up again.

An *Enttec DMX USB Pro* repeats the last frame by itself, so even a stopped
computer leaves the lights where they were.

## The show is always saved

Every change is saved at once, safely: a power cut never leaves half a file.
The last ten versions are kept as backups, and a damaged file is replaced by
the newest good one. See [Recover from a backup](/how-to/show/backups).

## On error, keep going

When something unexpected happens, KLight keeps the last good output, tells
you what happened, and tries again. It never goes silent.

::: warning Still young
KLight has not been proven in real shows yet. Try your show well in advance,
and keep a backup plan for the lights.
:::
