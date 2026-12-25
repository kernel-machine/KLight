---
title: "Make a DMX fixture definition"
description: "Your light is not in the library? Describe its DMX channels and modes with the KLight fixture editor, or start from a QLC+ .qxf file."
---

# Make a fixture definition

When a light is not in the library, describe it with the fixture editor. Open
it from **Add fixtures** in the **Fixtures** screen:

- **New fixture…** starts from a blank definition;
- **Edit a copy…** starts from the model selected in the library.

You can also import a QLC+ `.qxf` file and start from it.

The editor goes through these steps:

1. **Identity**: manufacturer, model and kind of fixture.
2. **Channels**: for each channel, its name, what it does (*Attribute*),
   whether it is the coarse or fine byte, and its default value. A channel
   with ranges (a color wheel, a gobo wheel, a strobe) gets its
   **capabilities**: typed ranges of 0–255, or a *Preset…*.
3. **Modes**: the channels of each mode, in order. *Repeat as heads* turns the
   ticked channels into N heads, for pixel bars.
4. **Physical**: pan and tilt range, zoom range, body size.
5. **Save**. Errors block the button and point to the field to fix; warnings
   are listed but allowed.

Your definitions are saved on this computer, not in the show, and appear in
the library like the others. Yours win over the library for the same
manufacturer and model.

::: tip Share it
**Export .qxf** saves the definition in the QLC+ format. Send it to the
[QLC+ project](https://github.com/mcallegari/qlcplus) so every user of KLight
and QLC+ gets it.
:::

When the open show already uses the same model, **Update this show's copy**
applies your changes to it.

## See also

- [Use your own fixture folder](/how-to/patch/user-fixture-folder), for `.qxf`
  files you already have
