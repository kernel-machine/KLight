---
title: "Stage: 2D and 3D light show visualizer"
description: "See the light show in 2D or 3D as the DMX goes out: colors, beams and movements. Program a whole show with no lights connected."
---

# Stage

The **Monitor** window has two views of the stage besides the DMX channels:
the **2D view** (a plan from above) and the **3D view**. Both show what the
engine is sending, so you can program with no lights connected. Neither
changes the output.

![The 3D view: front pars, moving heads drawing a circle and a pixel bar chasing](../../images/shots/stage-3d-angle.png)

Open it with **Monitor** in the top bar. Drag the top-left corner of the
window to make it as big as you like: KLight remembers the size.

## Place the fixtures

The **2D view** is the plan of the stage from above, with the audience at the
bottom. Each fixture shows its color and intensity; a moving head also shows
where its beam lands. A fixture with many heads, such as a pixel bar, shows
each of them; a bar hung upright is laid flat on the plan, with its highest
head at the top.

![The 2D view with a moving head selected](../../images/shots/stage-2d.png)

In Design mode, drag a fixture on the plan, or click it and use the tools
below:

1. **Height** in metres.
2. **Rotation**, and *Pitch* and *Roll*, in degrees.
3. **Mount**: *Hung* or *Standing*.

To place many fixtures at once:

- **Place all**, or a group's grid;
- for the selection: the height, **Rotation**, **Pitch** and **Roll** in
  degrees, and the mount (**Hung** or **Standing**). A head hung on the side of
  a truss is *Hung* with a pitch of 90°.

The fields work on several fixtures at once ("all on this truss at 6 m").
Every change is one step of *Undo*.

## The 3D view

![The 3D view from the front of house, with its tools](../../images/shots/stage-3d-tools.png)

1. **Quality**: *Off*, *Low* (15 fps) or *High* (30 fps).
2. **FOH**, **Top** and **Side** put the camera back in a usual place.
3. **Point**: aim the heads at a spot, see below.
4. **Move** and **Rotate**: place the selected fixtures in 3D.

Each placed fixture is a simple model with a cone of light, with the color,
intensity, pan and tilt of the real output. A moving head turns with the real
pan and tilt. A fixture hung on a truss has a clamp on its top; a standing one
has none, so you see at a glance whether a head is hung or standing.
When the camera is inside a cone of light, that cone is drawn faint, so its
color does not cover the other fixtures.

- Drag to turn the camera, scroll to zoom. **FOH**, **Top** and **Side** put
  it back in a usual place.
- In Design mode, click any part of a fixture (Shift adds to the selection) and use
  **Move** or **Rotate**. The gizmo snaps to the grid and to 15°.
- In Show mode the view is read-only.

The 3D switch (**Off**, **Low** 15 fps, **High** 30 fps) is remembered by each
browser. Nothing is drawn while nothing changes.

## Point the heads at a spot

Turn on **Point**, click the heads to select them (Shift adds), then click on
the floor: each head that can reach the spot turns its pan and tilt to it, the
shortest way. It is a programmer value like any other: clear it with the
programmer. A head that cannot reach the spot is reported and left as it is.
It works in Show mode too.
