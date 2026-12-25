---
description: "Go back to an earlier version of a KLight show: every save keeps rotating backups, the last 10 versions, that you can restore as a copy."
---

# Recover from a backup

Every save keeps rotating backups of the show: the last 10 versions. KLight
keeps them in its own data folder, not beside the show, so the only file in
your folder is the show itself.

Backups stay with the computer: copying a show to another machine does not
copy them.

## Go back to an earlier version

1. Choose **Show…**.
2. Under **Restore from backup as a copy**, the backups are listed with their
   date and size. **Refresh** reads the list again.
3. Pick one and restore it as a copy, under a new path.

The current file is left untouched.

## A damaged show file

If the show file cannot be read, KLight loads the newest valid backup by
itself, and says so: the date of the backup and why the file could not be
read.

## After a crash

The engine that drives the lights runs on its own, watched by a supervisor.
If it hangs, the supervisor restarts it within a few seconds, with the cues
that were playing, the levels and the mode. See [Built to never go
dark](/concepts/safety).
