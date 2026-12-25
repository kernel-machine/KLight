---
title: "Rearrange the DMX patch"
description: "See a DMX universe as a grid of 512 channels, and drag fixtures to move them to other addresses or swap them."
---

# Rearrange the patch

The **Addresses** tab of the **Fixtures** screen shows a universe as a grid of
its 512 channels. Each fixture is a colored block with its name and the name
of each channel.

![The Addresses tab: the patch as a grid of channels](../../images/shots/patch-grid.png)

Choose the universe at the top, then drag a fixture by its first channel:

- **on free channels**, it moves there;
- **onto another fixture**, the two swap addresses.

The move is refused if the fixture would overlap two fixtures, or go past
channel 512. Every move is one step of *Undo*.

Scenes, effects and the console follow the fixture: they refer to the
fixture, not to its address. Only the light itself must be set to the new
address.

## See also

- [Add fixtures from the library](/how-to/patch/add-fixtures)
