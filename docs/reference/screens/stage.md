# Stage

The **Monitor** window has two views of the stage besides the DMX channels:
the **2D view** (a plan from above) and the **3D view**. Both show what the
engine is sending, so you can program with no lights connected. Neither
changes the output.

## Place the fixtures

In Design mode, drag a fixture on the plan, or use the tools below it:

- **Place all**, or a group's grid;
- for the selection: the height, **Rotation**, **Pitch** and **Roll** in
  degrees, and the mount (**Hung** or **Standing**). A head hung on the side of
  a truss is *Hung* with a pitch of 90°.

The fields work on several fixtures at once ("all on this truss at 6 m").
Every change is one step of *Undo*.

## The 3D view

Each placed fixture is a simple model with a cone of light, with the color,
intensity, pan and tilt of the real output. A moving head turns with the real
pan and tilt. A fixture hung on a truss has a clamp on its top; a standing one
has none, so you see at a glance whether a head is hung or standing.

- Drag to turn the camera, scroll to zoom. **FOH**, **Top** and **Side** put
  it back in a usual place.
- In Design mode, click a fixture (Shift adds to the selection) and use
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
