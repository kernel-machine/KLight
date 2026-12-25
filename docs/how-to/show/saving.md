---
description: "KLight saves the show by itself after every change. How to open, copy, import and export shows."
---

# Save and open shows

**There is no Save button.** KLight saves the show by itself after every
change, safely: a power cut never leaves half a file. The status bar says
*All changes saved*.

## The Show… window

Choose **Show…** in the top bar.

![The Show management window](../../images/shots/show-management.png)

- **Current file**: where the show is saved.
- **Open show by full path**: type the path of a show file and choose
  **Open**.
- **New**: an empty show.
- **Save As**: a copy under another name. KLight goes on with the copy.
- **Import file…**: a show file from elsewhere. It is converted to the current
  format and saved as a new copy.
- **Export current show**: downloads the show as a single portable file.
- **Recent shows**: the shows opened or saved here.
- **Restore from backup as a copy**: see [Recover from a
  backup](/how-to/show/backups).

Switching shows asks first if Show mode is on, a function is running, or an
output is live. The console then goes back to Design mode before the new show
loads.

## Show files

Shows are saved as `<name>.klight`. In the desktop app, double-clicking a
`.klight` file opens it in KLight. Shows saved as `<name>.klight.json` by
earlier versions still open: use **Open** with their path.

A show holds the patch, the groups, the functions, the console and the
mappings. It does not hold your controller profiles, your fixture definitions
or the settings of KLight: those stay with the computer.
