---
description: "Write moving head movements on areas of the room, such as the dance floor or the stage, and recalibrate only the areas in the next venue."
---

# Fit movements to the venue

An *area* is a part of the room a movement should cover: the dance floor, the
stage, the bar. A movement written on an area does not say "pan 40°, tilt
-20°" but "the middle of the dance floor, half of its width". It follows the
lights from one venue to the next: only the calibration changes.

## 1. Create the areas

In **Fixtures**, click a moving head. In its **Areas** section, type a name
and choose **Add area**.

## 2. Calibrate each light for each area

1. Aim the light at an edge of the area, from the Simple Desk or the
   programmer.
2. Press **Left**, **Right**, **Bottom** or **Top**: the light remembers where
   it points.

The button of the edge you aimed at last stays lit. Under each edge, the
degrees it was aimed at are shown (pan for *Left*/*Right*, tilt for
*Bottom*/*Top*), and can be typed.

To calibrate a whole group at once, pick the group in **Calibrate**: one press
per edge sets it for every light of the group. **Copy to group** gives the
other lights of the group the calibration shown here.

## 3. Write the movement on the area

In **FX**, choose the **Area** of the movement. The center is then *Center
X/Y*, from -1 to 1, and the size a fraction of the area. Switching an existing
movement keeps its shape where a calibrated light points.

A light that is not calibrated for the area stays still, and the editor says
which.

## 4. Move the focus live

On the [virtual console](/how-to/live/virtual-console):

- a **Focus pad** moves the rectangle of the area the movements play in;
- a **Knob** bound to the area zooms it;
- buttons **Reset focus** and **Recall focus** go back to the whole room, or
  to a place you stored.

Each has its own *Glide*: at once, in seconds or in beats. The pad has a thin
zoom fader next to it (*Show zoom* in its properties turns it off). While the
focus is the whole area, the pad says *Zoom in to move the focus*.

When the guests move to the bar, zoom on the bar and every movement written on
the room goes there.

::: info Limits
The mapping between the area and the degrees is linear: on a light far from
the area, the edges you aimed at are right but the middle can be a little off.
An area that a movement uses cannot be deleted: KLight lists the movements.
:::
