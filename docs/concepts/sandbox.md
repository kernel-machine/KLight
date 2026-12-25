---
title: "The sandbox: blind editing during a show"
description: "How the KLight sandbox works: a second engine runs a copy of the show, so you edit blind while the audience keeps seeing the live one."
---

# The sandbox

During a show the audience sees the lights, and you may need to change
something: fix a scene, add a button, prepare the next set. The sandbox lets
you do it **without touching what they see**. Other consoles call it *blind*.

## Two shows at once

When you open the sandbox, KLight makes a copy of the show and runs it on a
second engine:

- the **live** engine keeps sending DMX to the lights, in Show mode, as if
  nothing happened;
- the **sandbox** engine runs your copy. It sends nothing to the lights: you
  see it in the DMX monitor and the stage views.

The copy follows the live: what starts and stops on stage starts and stops in
the sandbox, on the same beat. Your work goes on top.

## What can change

You can edit almost anything, and play anything. The exception: a function
that is playing on the live, and what it uses, cannot be edited or deleted,
because committing would change what is on stage. Duplicate it, and edit the
copy.

What you *play* in the sandbox (start, stop, move a fader) stays in the
sandbox. What you *edit* is what the commit carries.

## Commit or discard

- **Commit** applies all your edits to the live show, in one step. One *Undo*
  takes them back.
- **Discard** drops them.

Either way, the lights go on playing what the live was playing.

## Safe by design

The sandbox engine runs apart from the live one, at a lower priority. If it
fails, the live is not touched; the sandbox restarts from your list of edits.

How to use it: [Change the show during a show](/how-to/live/sandbox).
