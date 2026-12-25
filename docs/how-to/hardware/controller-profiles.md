---
title: "Write a MIDI controller LED profile"
description: "Teach KLight the pad LEDs of a MIDI controller that is not in its list, with a wizard that takes a few minutes and needs no documentation."
---

# Write a controller profile

If your controller is not in the list of profiles, or its colors are wrong,
teach KLight its LEDs with the wizard. It takes a few minutes and needs no
documentation.

## The wizard

Connect the controller, open its settings (**Set up** in **Devices**), and
choose **Create a profile for this controller…**.

1. **Pick a pad**: press a pad that has a colored LED.
2. **Say what the pads do**: they show colors, they only turn on and off, or
   (advanced) you have the SysEx bytes for an RGB color.
3. **Colors**: KLight sends the values 0, 1, 2… to the pad, one at a time. For
   each, click the color you see, *Same as the one before*, or *Dark*. From the
   keyboard: 1–9 are the colors, S is "same", O is "dark". Choose **Stop here**
   when the colors repeat.
4. **Single-color buttons**: press the round buttons that have a plain LED, if
   any.
5. **Dim level**: how bright a pad is when its widget is off. It shows on the
   pad.
6. **Name and save**. The profile is used at once, and selected for the
   controller.

Your profiles are files in the profiles folder of KLight's data. They are not
part of a show: they stay with the computer.

## Share it

**Export…** in the controller settings shows the profile. Send it to the
project in an [issue](https://github.com/kernel-machine/KLight/issues) or a
pull request, with the model of the controller: it will be included in KLight
for everyone.

## Write one by hand

If you have the manufacturer's programming reference with the bytes for RGB
colors, you can write the profile by hand. The format is described in
[Controller profile format](/reference/controller-profile-format).

## Controllers that need a mode

The Launchpads light their pads by SysEx only in *Programmer mode*. KLight
does not switch it: set it on the device. On a Launchpad Mini MK3, hold
*Session*, then press the bottom *Scene Launch* button.
