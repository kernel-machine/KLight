---
title: "OS2L messages: beat, buttons and commands"
description: "The OS2L messages KLight understands from VirtualDJ and other DJ software, and what each one does on the virtual console."
---

# OS2L messages

What KLight understands from VirtualDJ and other software that speaks
[OS2L](https://os2l.org). How to connect: [Follow VirtualDJ](/how-to/tempo/os2l).

## Beat

The beats of the deck: tempo and place in the bar. Followed when **Tempo
source** is *VirtualDJ (OS2L)*. A single message delayed by the network moves
nothing.

## Buttons

| VirtualDJ action | On a Toggle, Palette or Blackout widget | On other widgets |
| --- | --- | --- |
| `os2l_button "name"` | each press switches it on or off | each press does its action |
| `os2l_button "name" while_pressed` | on while held, off at the release | don't use it: the action would happen twice |

On a *Flash* widget, `os2l_button` is on while the pad is held.

KLight tells VirtualDJ which buttons are on, so its pads follow the console,
frame pages included. Pads for the tempo (*Tap*, a speed dial) are not lit.

## Commands

| VirtualDJ action | What it does |
| --- | --- |
| `os2l_cmd 1 50%` | sets a fader, a knob or the grand master to 50%, at once |
| `os2l_cmd 1 on` | on a *Toggle*, switches it at each press |

Chain actions with `&`: `os2l_button "drop" & os2l_cmd 1 100%`.

VirtualDJ sends nothing when a command pad is released, even with
`while_pressed`. A button of VirtualDJ never moves the grand master.

## Names

Names count exactly, capitals included. Mappings are kept by the name of the
input (*VirtualDJ* unless you changed it).
