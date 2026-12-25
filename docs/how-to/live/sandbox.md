---
title: "Change the show during a show (blind mode)"
description: "Edit and try lighting changes during a live show without the audience seeing them, then apply them all in one step with the KLight sandbox."
---

# Change the show during a show

The **sandbox** lets you edit and try things during a show without touching
what the audience sees. Other consoles call it *blind* mode. When you are
happy, you apply all the changes in one step.

## Open the sandbox

The sandbox opens from **Show mode**: switch to it first.

![The Sandbox button in the bar on the right](../../images/shots/sandbox-enter.png)

Choose **Sandbox**. The bar on the right changes:

![The sandbox controls](../../images/shots/sandbox-bar.png)

1. **SANDBOX** and the number of edits you made.
2. **Commit** hands the edits over to the live show, as one step of *Undo*.
3. **Discard** closes the sandbox and leaves the live show as it was.
4. **Follow live**: what you played in the sandbox takes the state it has on
   the live and follows the live again.

The button at the top switches between **Edit** (like Design mode) and
**Test** (like Show mode), inside the sandbox.

## What happens while it is open

- **The lights keep playing the live show.** Running chasers, effects and
  movements go on. The sandbox is a copy of the show that follows the live,
  in step, with your work on top.
- **You see the sandbox in the visualizers**: the DMX monitor, the 2D and 3D
  views. It never reaches the lights.
- **You can edit almost everything**: functions, widgets, mappings. You
  cannot edit or delete a function that is playing on the live, or what it
  uses: it would change what is on stage. Duplicate it instead.
- **You can play anything** in the sandbox, what the live plays included:
  start, stop, move faders. It reaches only the sandbox and is not part of the
  commit, which carries the edits only.
- **Blackout, grand master, Stop all and the tempo** of the bar on the right
  still act on the live.
- **The MIDI controller stays on the live.**

When the sandbox closes, on commit as on discard, whatever you started or
moved in it is dropped: the lights keep playing what the live was playing.

## If something goes wrong

The sandbox runs apart from the live engine: if it fails, the live is not
touched, and the sandbox restarts with your edits. After a crash, KLight
offers to reopen the sandbox.

## See also

- [The sandbox](/concepts/sandbox): what the audience sees and what you see
