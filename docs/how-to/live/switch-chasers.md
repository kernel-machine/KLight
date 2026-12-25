---
description: "Go to the next chaser on the beat with a single key during a DJ set, in order or at random, using a chaser made of chasers."
---

# Switch between chasers with one key

In a DJ set you want one key, **Next**, that goes to the next look: the next
chaser, on the beat of the music, round and round, and not always in the same
order. This is done with a **container chaser**: a chaser whose steps are
other chasers.

## 1. Make the chasers

Make one [chaser](/how-to/programming/chasers) for each look, as usual: their
own steps, holds, fades and mode. They keep playing on their own times while
the container is on them.

## 2. Make the container

1. In the **FX** screen, choose **New › Chaser** and tick the chasers you made,
   in the order you want them.
2. In the editor, set:
   - **Advance** → *By hand*: the container changes only when you press Next.
   - **Shuffle** on, if you want a new random order at every pass. Every pass
     plays all the chasers once, and the first of a pass is never the one
     that closed the pass before, so you never get the same look twice in a
     row. At the end the list starts again by itself.
   - **Change on the beat** on, so that a press changes on the next beat of
     the music. Off, a press changes right away.

The **Fade** of the container is the crossfade between two chasers: the first
step of the new chaser fades in while the old one fades out.

A chaser can be a step only if it has no chasers among its own steps, and a
chaser cannot include itself: the picker does not offer them.

## 3. Put it on the console

1. In the [virtual console](/how-to/live/virtual-console), add a **Cue
   list** and choose your container as its function.
2. The widget shows where you are (*Step 2/5 · name of the chaser*) and has
   four buttons: **◀** previous, **▶** next, **❚❚** pause, **■** stop. A
   shuffled container counts where it is in the current pass.
3. Select the widget and use **Learn next**, **Learn previous**, **Learn
   pause** and **Learn stop** to map them to pads of your controller, or
   **Key: next** and the others to bind keys of the keyboard. Next on a
   stopped container starts it.

## 4. Play

Press Next: **▶** blinks (and so does the pad, if your controller shows it)
while the change waits for the beat, and the new chaser comes in exactly on
the next beat. Pressing it more than once before that skips more chasers;
**◀** goes back one. To change on a bar, press just before it.

The beats are those of the show: take the tempo from your DJ software with
[Ableton Link](/how-to/tempo/ableton-link) or [OS2L](/how-to/tempo/os2l) and
the changes fall on the beats of the music. With a manual tempo or a tap they
fall on its beats.

## Good to know

- A chaser inside the container set to *Single shot* plays once and leaves the
  lights dark until you go on; one set to *By hand* stays on its first step.
- Pause, speed and level of the container act on the chaser inside too.
- After a restart of KLight the container is on the same chaser, which plays
  again from its first step.

## See also

- [Chasers](/how-to/programming/chasers)
- [Build a virtual console](/how-to/live/virtual-console)
- [Tempo, beats and bars](/concepts/tempo)
