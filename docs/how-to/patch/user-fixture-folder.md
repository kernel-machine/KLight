---
title: "Use your own QLC+ fixture files (.qxf)"
description: "Point KLight at a folder of your own QLC+ .qxf fixture files: they join the library and can be patched like any other light."
---

# Use your own fixture folder

If you keep QLC+ fixture files (`.qxf`) of your own, KLight can read them from
a folder. They join the library and can be patched like the others.

1. Open **Settings**.
2. Under **Fixture folder**, choose **Choose…** and pick the folder.

![The Settings screen with the fixture folder](../../images/shots/settings.png)

KLight reads the folder at once, subfolders included, and says how many
fixtures it found. Files that cannot be read are skipped and counted. When two
files describe the same manufacturer and model, the first one is used.

- **Reload** reads the folder again, after you added files.
- **Clear** stops using the folder.

The folder is a setting of KLight, not of the show: it stays the same
whichever show you open.

For the same manufacturer and model, the order is: your definitions from the
[fixture editor](/how-to/patch/fixture-editor), then this folder, then the
fixtures that come with KLight, then the QLC+ library.

::: info Desktop app only
The folder is chosen with the system's folder dialog, which only the desktop
app has.
:::
