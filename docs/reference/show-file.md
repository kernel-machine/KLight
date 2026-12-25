---
title: "Show file format (.klight)"
description: "What a .klight show file holds. It is readable JSON, easy to keep in a version control system."
---

# Show file format

A show is one file, `<name>.klight`. Its content is JSON: readable, and easy to
keep in a version control system.

## What a show holds

| Part | What it is |
| --- | --- |
| `schema_version` | the version of the format |
| `name` | the name of the show |
| `universes` | the universes and the output each one goes to |
| `definitions` | a copy of the definition of every fixture model used, so the show opens on any computer |
| `fixtures` | the patch: each fixture, its model, mode, universe, address, orientation and limits |
| `groups` | the groups, with their order and grid |
| `areas` | the areas of the room, and how each light is calibrated for them |
| `palettes` | the palettes |
| `functions`, `function_folders` | scenes, chasers, cue lists, effects, collections, and their folders |
| `virtual_console` | the widgets of the console |
| `input_devices`, `input_mappings` | the inputs (such as VirtualDJ) and the mappings of controls and keys |
| `stage` | the plan of the stage, and where each fixture is on it |
| `settings` | settings of the show |

## What a show does not hold

These stay with the computer: your controller profiles, your fixture
definitions and folder, the backups, and the [settings of
KLight](/reference/settings).

## Versions

The current version of the format is in [Limits](/reference/limits). A show saved by an earlier version opens in a newer one: it is converted to
the current format when it is loaded. A show saved by a newer version may not
open in an older one.

Edit a show file by hand only if you know what you are doing: KLight refuses a
file it cannot read, and loads the newest valid backup instead (see [Recover
from a backup](/how-to/show/backups)).
