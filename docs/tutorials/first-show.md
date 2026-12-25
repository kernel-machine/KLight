---
title: "Your first DMX light show, step by step"
description: "A ten-minute DMX lighting tutorial: patch four RGB pars, group them, build a scene and see the DMX values that go out. No lights or interface needed."
---

# Your first show

In this tutorial you go from an empty show to four lights you control: you
patch them, group them, build a look, and see what goes out. It takes about
ten minutes, and you need no lights: the DMX monitor shows what KLight sends.

You will:

1. patch four RGB pars;
2. put them in a group;
3. make a scene, a warm orange wash;
4. try it and see the DMX values.

## Before you start

Install KLight ([Install](/install)) and start it. The first time, it opens an
empty show. The name of the show is in the status bar, at the bottom.

## 1. Patch four pars

Open **Fixtures**. On the right, **Add fixtures** holds the library.

![Patching four RGB pars](../images/shots/tutorial-patch.png)

1. Type **RGB Par** in the search field, and pick **Generic** in the
   manufacturers.
2. Pick **RGB Par** in the models.
3. Leave the **Address** at 1.
4. Set **Count** to 4.
5. Name them **Wash**.
6. Choose **Patch**.

Four fixtures appear on the left, *Wash 1* to *Wash 4*, at addresses 1–3,
4–6, 7–9 and 10–12. Each RGB par uses three channels: red, green, blue.

## 2. Group them

You will program the four pars together, so put them in a group.

1. Tick the four pars on the left.
2. Choose **Create group**.
3. Name the group **Wash** and confirm.

![Naming the group](../images/shots/tutorial-group.png)

The group is now a folder of the list, holding its four pars:

![The Wash group in the list](../images/shots/tutorial-grouped.png)

## 3. Make a scene

A scene is a look: some lights, and what they do. Open **FX** and choose
**New › Scene**.

![The New Scene button](../images/shots/tutorial-new-scene.png)

1. Name the scene **Warm**: type it in the field at the top and press Enter.
2. Choose **Add lights…**, tick the group **Wash** and choose **Add**.

   ![Adding the Wash group to the scene](../images/shots/tutorial-add-lights.png)

3. Choose **All lights**: the next values go to every light of the scene.
4. Choose **Intensity**, then **100%**.
5. Choose **Color**, and pick an orange.

![The Warm scene, orange at full](../images/shots/tutorial-scene.png)

1. The color goes into the scene as soon as you pick it.
2. **Values** lists what the scene holds: intensity 100% and the orange.

You did not set any DMX value: you said "full, orange", and KLight works out
the red, green and blue of each par. See [Intentions, not
channels](/concepts/intentions).

## 4. Try it

Choose **Start** at the top of the editor: the scene plays. Then choose
**Monitor** in the top bar and tick **Patched only**.

![The DMX monitor: red 255, green 55, blue 0 on every par](../images/shots/tutorial-monitor.png)

Every par gets red 255, green 55 and blue 0: that is the orange. With a DMX
interface connected, the lights would show it. Close the monitor and choose
**Stop all**, in the bar on the right.

## 5. Save

There is nothing to do: KLight saves the show after every change.

![All changes saved, in the status bar](../images/shots/tutorial-saved.png)

## What you learned

- **Fixtures** patches lights from the library; a **group** puts them
  together.
- A **scene** says what lights do, not which DMX values to send.
- The **DMX monitor** shows what goes out, with or without lights.

## Next

[A theatre show](/tutorials/theatre-cue-list): turn looks into a cue list and
run it with GO.
