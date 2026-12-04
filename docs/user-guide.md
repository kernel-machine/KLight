# KLight — user guide

## Starting

Start the KLight desktop app (or `klight-supervisor` from a terminal). The
engine runs in a separate process: if the interface closes or freezes, the
lights keep going. If the engine itself hangs, the supervisor restarts it
within a few seconds, restoring active cues, levels and mode.

From a tablet or phone open `http://<pc-address>:9400/?token=<token>`.

## Screens

- **Fixtures**: universes, patch from `.qxf` definitions (the same ones used by
  QLC+), automatic next free address, conflict warnings, head orientation
  (inverted or swapped pan/tilt, upside-down mounting), position limits for
  moving heads (*Limit the position*: the lights never point beyond the pan
  and tilt you set, whatever plays, so the beams stay away from the audience
  or the truss; the movement editor shades what is out of reach), groups with
  order and grid. *Delete group* takes the group out of the scenes and cues
  with what was set on it; while a movement, a matrix or a palette button of
  the console uses the group it cannot be deleted, and the message names them.
- **FX**: scenes (fades, delays, delays spread over the group, own times per
  attribute), chasers (times in ms or beats), cue lists with GO/Back/Pause and
  *move in black*, movement effects and matrix effects, palettes.
  In the list, Ctrl-click (⌘-click on a Mac) picks more functions and
  Shift-click picks every row between (from the keyboard: Space and
  Shift+Space; rows of a closed folder are left out): the bar above the list then moves them
  all into a folder (*Move to…*, or *Top level*) or deletes them after asking
  once. Dragging one of them takes the others along. A folder holds one type
  of function, so only functions of one type can go into a folder together.
  Esc goes back to the function being edited. One *Undo* brings everything back.
  The scene editor follows the work: *Lights* on the left (the × next to a
  group or a fixture takes it out; each light shows its color and intensity in
  the scene; its bulb lights it at full to find it on stage), *Set* on the right:
  choose an attribute and move its control — the value goes into the scene as
  soon as you let go (Undo takes it back). Below, the scene as *Values* or as
  *DMX channels*; at the bottom the *Timing*, folded into one line. Values
  apply in order: on every channel the last one wins, whoever it goes to; one
  that later ones override entirely is greyed out as "no effect". *Start* runs
  the scene with its own times and pauses the live preview; Duplicate, the
  programmer and Delete are in the ⋯ menu. Pan and tilt can be dragged on an XY
  pad (*Fine*, or Shift, moves ten times slower).
  The chaser editor has the same header: ◀ / ▶ step back and on, Start/Stop,
  and a live preview of the step you pick while it is stopped. The timeline
  shows every step as long as it lasts; while the chaser runs, the current one
  is marked and a click on any step jumps there. Each step can have its own
  *Hold* and *Fade* ("= 1 beat" means it follows the chaser); ⧉ duplicates a
  step; drag the ⠿ handle, or focus it and use ↑/↓, to reorder.
  The movement editor has Start/Stop and the ⋯ menu too. Draw the shape on the
  preview: drag its center to move it and the handles on its right and top
  edges to resize it (or focus them and use the arrow keys, Shift for 10°).
  The shaded area is out of reach of the group's lights; if part of the shape
  goes there, a warning says so, because there the heads stop at their limit.
  The *Type* menu picks the shape: circle, eight, line, polygon (3 to 12
  sides), sine wave (1 to 8 waves), fan (the heads of the group open to opposite
  sides from the center, the outer ones as far as the opening, and close
  again; choosing it sets *Together*, so that they open at the same time,
  and *Mirrored* is not offered) or Lissajous, each with its own setting under
  the menu. The cards are *Shape* (the type and its setting) and *Position*
  (center, size and rotation, also set by dragging the drawing).
  The heads are numbered in group order, as in the list below the preview;
  *Together*, *Wave* and *Even* share the cycle among them (phase spread 0°,
  180° and 360°). *Rotation* turns the shape; *Mirrored* makes every second
  head, or the second half of the group, draw it mirrored left to right (⇄ in
  the list, dashed on the preview). *Mode*: loop, single shot (one cycle, then
  it stops) or ping-pong (forward, then back). *Fade in* grows the shape from
  its center when it starts, *Fade out* shrinks it back when it is stopped.
  *Relative to the position of the scenes* adds the shape to where the scenes
  put each head: the center becomes an offset from there.
  The cue list editor runs the show from its header: GO, Back, Pause and
  Stop; above the cues it shows the cue playing, how far its fade is, and the
  next one (with the time left when it follows by itself). Set the lights in
  the Simple Desk, then *Record cue*: the new cue goes after the one playing
  (or at the end), numbered between its neighbours (1.1 between 1 and 2).
  Every cue's number, name, fade in, fade out and delay are edited in its row
  (a bare number is in seconds; "2 beats" follows the tempo), as are *Follow*
  (wait for GO, or go on after a time) and *Move in black* (as the list, on or
  off). Its values are shown on demand; *Update* adds the programmer to a cue
  (the same values are replaced). ⧉ duplicates a cue, ↑/↓ move it, ▶ jumps to
  it; *Renumber* in the ⋯ menu numbers them 1, 2, 3 again.
  The matrix editor has Start/Stop and the ⋯ menu too. Its heads are numbered
  in group order on the grid. Besides solid, chase, wave, gradient and text,
  *Fill* fills the grid one line at a time, *Rainbow* runs through every hue (*Rainbows*: how many fit the grid; it has no colors to pick, so *Dimmer* is not offered with it, nor it with *Dimmer*) and *Twinkle* lights a share of the
  cells at random. Chase, wave, gradient and fill move across the columns,
  across the rows or *From the center*, in rings; a chase can be wider than
  one line (*Width*). The colors chosen stay when you change the pattern, and
  the *Colors* card has them (levels on the dimmer). Each light is given the
  color as a scene would: its white or amber, cyan/magenta/yellow or the
  nearest slot of its color wheel, and its calibration. *Mode* is loop, single shot or ping-pong, and *Fade in* /
  *Fade out* bring the level up when it starts and down when it is stopped.
  *Controls* chooses what the pattern drives: the *Color* of the lights, or
  only their *Dimmer*. On the dimmer the colors become levels (the brightness
  of the pattern) and the lights keep the colors of the scenes: for example a
  scene that gives the bar its colors, without intensity, and a wave on the
  dimmer running over them. Intensity adds up (the highest wins), so a scene
  that also sets it keeps the lights at least that bright.
- **Virtual Console**: in Design mode add and move widgets; in Show mode the
  widgets are live and the structure is locked.
  A *Frame* (or *Solo frame*) can have **pages**: set *Pages* in its panel
  (and optionally *Page names*, comma separated, and *Circular* so the last
  page goes on to the first). Its header then shows ◀ and ▶ with the page
  ("2/4" or its name). Only the widgets of the page showing are visible and
  active; the others are hidden, and what they started keeps running. New
  widgets are added on the page the selected frame is showing. The page is
  shared by every client and changes in Show mode too, but it is not saved:
  every frame starts on its first page when the show loads. A page cannot be
  removed while widgets still sit on it. On a MIDI controller, the same key
  can be mapped to a widget of each page (it drives the one of the page
  showing, and its LED follows; learning it for the second page does not
  warn that it is already mapped to the first), and *Next page* / *Previous
  page* can be mapped to a frame's keys; their LEDs light while the frame can
  move. A control that also drives something else on screen at the same time
  does warn, saying what and where, for example *Widget "Fader" (in "Solo
  frame", page 1)*: remove that mapping if you do not want both to move.
  A fader or knob mapped to a controller does not take effect until the
  physical control reaches or crosses the widget's value, at any speed (so
  nothing jumps, for instance after a page change). Meanwhile a see-through cursor on the widget shows
  where the physical control is and follows it; it goes away once the control
  catches the value and takes over.
  Deleting a widget deletes its mappings too (*Undo* brings both back).
- **Simple Desk**: tap a group or some fixtures, then an intention (intensity,
  color, position in degrees, fan, gobo, strobe in Hz). Save as a scene or
  update a palette. A DMX channel held by a channel fader of the console shows
  its name ("VC: …"); the ↺ badge releases it there too.
- **Devices**: choose the tempo source (see *Tempo*), assign each universe its
  interface (recognised by USB serial number), configure MIDI controllers
  and DJ software (see *VirtualDJ*) and use *MIDI learn*.

Blackout and grand master are always at the top; the DMX monitor can be opened
from any screen. The bottom bar shows output status, controllers, jitter, last
save, connected clients, mode, BPM and the tempo source.

## Controllers and LED feedback

KLight can light the pads of a MIDI controller to show what a widget is doing.
It needs a **profile** that says which bytes make which color. In
*Devices*, open the settings (⚙) of a controller and choose its profile:

- **Included with KLight**: Akai APC mini, APC mini mk2 (RGB), Novation
  Launchpad X, Launchpad Mini MK3 and Pro MK3, and a generic on/off one. The
  Launchpads must be in *Programmer mode* (a setting of the device).
- **From the QLC+ profiles**: the controllers of the QLC+ project, converted by
  KLight. Many offer a color table or several LED behaviours (pulsing, blinking).
- **Yours**: made with the wizard, below.

Each profile says where it comes from and whether it was tested on the real
controller; one that was not may need a correction.

### Make a profile for your controller

If your controller is not in the list, or its colors are wrong, connect it and
choose *Create a profile for this controller…* in its settings.

1. **Pick a pad**: press a pad that has a colored LED.
2. **Say what the pads do**: they show colors, they only turn on and off, or
   (advanced) you have the SysEx bytes for an RGB color.
3. **Colors**: KLight sends the values 0, 1, 2… to the pad, one at a time. For
   each, click the color you see, *Same as the one before*, or *Dark*. Keys:
   1–9 are the colors, S is "same", O is "dark". Choose *Stop here* when the
   colors repeat.
4. **Single-color buttons**: press the round buttons that have a plain LED, if any.
5. **Dim level**: how bright a pad is when its widget is off; it shows on the pad.
6. **Name and save**. The profile is used at once, and selected for the controller.

Your profiles are files in the profiles folder of KLight's data (`profiles/`
next to the show in the desktop app). They are not part of a show: they stay
with the computer. *Export…* shows the file; to have your profile included in
KLight, send it to the project (see `docs/controller-profiles.md`). Only the
local, full-permission client can make or delete profiles.

## Shows and recovery

Open **Show…** to create a new show, open one by its full file path, save a
copy under another name, or import a JSON show file. Imported shows are
migrated to the current schema and saved as a new copy; **Export current
show** downloads a portable JSON file. The recent list is local to this
browser. The status bar shows the active show name and file path.

Switching shows asks for confirmation if Show mode is active, a function is
running, or an output is live. A confirmed switch returns the console to
Design mode before loading the new show. File and permission errors are
reported in the interface.

Shows are saved as `<name>.klight` (the content is JSON). In the desktop app
the installer registers that extension: double-clicking a `.klight` file opens
it in KLight (in the running app if there is one), and the file shows KLight's
icon. Shows saved as `<name>.klight.json` by earlier versions still open: use
**Show… → Open** with their path.

Each save keeps rotating backups of the show. KLight keeps them, with the
state it restores after a restart, in its own data folder (`state` inside
KLight's application data), so the only file it leaves in your folder is the
show itself. Backups stay with the computer: copying a show to another machine
does not copy them. The Show… window lists their dates and sizes. **Restore as copy** writes the
selected version to a new path and leaves the current file untouched. If a
show file is damaged, KLight loads the newest valid backup and displays a
recovery notice with the backup date and the reason the main file could not be
read.

## Stage: the plan and the 3D view

The Monitor window has two views of the stage besides the DMX channels: the
**2D view** (a plan from above) and the **3D view**. Both show what the engine
is sending, so you can program with no lights connected, and neither changes
the output.

**Placing fixtures.** In Design mode, drag a fixture on the plan, or use the
tools below it: *Place all*, a group's grid, and for the selection the height,
*Rotation* (yaw), *Pitch* and *Roll* in degrees and the mount (hung or
standing). A head hung on the side of a truss is *Hung* with a pitch of 90°.
The fields work on a multi-selection ("all on this truss at 6 m"), and every
change is one undo step.

**The 3D view.** Each placed fixture is a simple model with a cone of light,
with the colour, intensity, pan and tilt of the real output. A moving head has
a base, a yoke and a head with a light lens at the end the beam leaves from:
the head turns with the real pan and tilt. A fixture hung on a truss has a
clamp on its top (the truss side), a standing one has none, so you can see at
a glance whether a head is hung or standing, and upside down or not. Drag to turn the camera,
scroll to zoom; *FOH*, *Top* and *Side* put it back in a usual place. The camera stays where you left it when you go to another screen and come back. In
Design mode click a fixture (shift adds to the selection) and use *Move* or
*Rotate*: the gizmo snaps to the grid and to 15°, and the release is one undo
step. In Show mode the view is read-only. On a touch screen there is no
gizmo; use the fields above.

**Point the heads at a spot.** Turn on *Point*, click the heads to select
them (shift adds), then click on the floor: each head that can reach the spot
turns its pan and tilt to it, taking the shortest way from where it is. It is
a programmer value like any other (clear it with the programmer), not part of
the show. A head that cannot reach the spot, or that cannot move, is
reported and left as it is. It works in Show mode too.

**Keeping it light.** The 3D switch (*Off*, *Low* 15 fps, *High* 30 fps) is
saved in the browser of each device. On a tablet, a phone or any other
computer than the one running the engine it starts *Off*: turn it on if the
device copes. Low also asks the engine for fewer frames, so a slow Wi-Fi does
not carry more than it needs. Nothing is drawn while nothing changes. If the
browser has no WebGL, the view says so and you can go back to the 2D one.

*Frame budget:* at most 4 ms of CPU per rendered frame with 200 fixtures on a
desktop. Writing the beams of 200 fixtures takes about 0.04 ms on the
development machine (measured by the test suite); drawing is done by the GPU
in two draw calls, whatever the number of fixtures.

## Tempo

Beats drive chasers, effects and fades set in beats. The *Tempo source* menu, at
the top of the inputs in *Devices*, chooses where the tempo comes from, one
source at a time:

- **Tap** (how KLight starts): the *Tap* button, a tap button of the console or
  a mapped control.
- **MIDI clock**: the clock any connected MIDI device sends. It is followed only
  when chosen here.
- **Ableton Link**: KLight joins the Link session of the local network and
  follows its tempo and bar; it never changes the tempo of the others. The bar
  shows the number of peers. If KLight is the first to join, the session starts
  at the tempo KLight shows then.
- **VirtualDJ (OS2L)**: the beats of the DJ software connected to an OS2L input
  (see *VirtualDJ*): tempo and place in the bar.

With MIDI clock, Link or OS2L chosen, a **tap takes over**: KLight keeps your tempo
until you press **Sync**, below *Tap* in the bar on the right (or a console
button set to *Resume sync*, which blinks meanwhile, or a control mapped to
*Resume sync* in *Devices*). Choosing a source in the menu does the same. There
is no timeout.

If the source disappears, the tempo keeps running at its last value and the bar
says so. The choice is not saved in the show: KLight starts on *Tap* (after a
crash, the supervisor restarts it with the source you had chosen).

**Network.** Link uses UDP multicast (224.76.78.75, port 20808) on the local
network: allow it in the firewall, and use a network that lets devices see each
other (guest Wi-Fi often does not).

## VirtualDJ (OS2L)

VirtualDJ, and any software that speaks [OS2L](https://os2l.org), can give
KLight the beat and drive the virtual console.

**Connecting.**

1. In *Devices*, open *Add VirtualDJ or other DJ software (OS2L)* and press
   *Add* (port 8010). The input is saved in the show.
2. In VirtualDJ, keep the setting `os2l` on *auto*: it finds KLight on the
   network by itself (on Windows this uses Bonjour). If it does not, set
   `os2lDirectIp` to the address of the KLight computer and the port, for example
   `127.0.0.1:8010` on the same computer, and restart VirtualDJ.
3. VirtualDJ may connect only when it first has something to send: if the card
   of the input stays *not connected*, press a button with an `os2l_button`
   action.

**Tempo.** Choose *VirtualDJ (OS2L)* in *Tempo source*: KLight follows the tempo
and the bar of the deck VirtualDJ sends. A single message delayed by the network
moves nothing. When the music stops, the tempo keeps running at its last value.
A tap takes over until *Sync*, as with the other sources.

**Buttons.** Give a pad or a button of VirtualDJ the action
`os2l_button "strobe"` (any name). Then map it like a controller key: *Map mode*
in the Virtual Console, click the widget, press the button in VirtualDJ. Each
press switches a *Toggle*, *Palette* or *Blackout* widget on or off, and does the
action of the others (*Tap*, *Next step*, a cue list's GO…). VirtualDJ is told
which of these buttons are on, so its pads follow the console, frame pages
included; pads for the tempo (*Tap*, a speed dial) are not lit. The global actions (*Blackout*, *Tap tempo*, *Resume sync*) are learned
in *Devices*.

**Toggle or hold, chosen in VirtualDJ.** With a *Toggle* widget (or *Palette*,
*Blackout*):

- `os2l_button 'strobe'`: press to turn it on, press again to turn it off;
- `os2l_button 'fog' while_pressed`: on while the pad is held, off at the
  release.

Don't use `while_pressed` with a widget that does something at each press (*Next
step*, a cue list's GO…): VirtualDJ is told its light, so it would do it twice.

**Flash.** A *Flash* (or *Palette flash*) widget is on while the pad is held:
KLight tells VirtualDJ nothing about its button, which then reports the release.
VirtualDJ remembers a button it was once told about and makes it an on/off
switch: if you used the same name for another widget before, restart VirtualDJ
or pick a new name.

**Commands.** `os2l_cmd 1 50%` sends a value with a number. Map it to a fader,
knob or the grand master: the value is set **at once**, with no soft takeover, so
it works from a point of a track (POI) too. Chain actions with `&`:
`os2l_button "drop" & os2l_cmd 1 100%`. A command also works on buttons:
`os2l_cmd 1 on` switches a *Toggle* at each press. VirtualDJ sends nothing when a
command pad is released, even with `while_pressed`, so on a *Flash* one press
turns it on and the next one off: **for a real flash use `os2l_button`**. A
button of VirtualDJ never moves the grand master.

**Names** count exactly, capitals included. Mappings are kept by the name of the
input (*VirtualDJ* unless you changed it).

**If the software goes away**, the flashes it was holding are released; what is
switched on stays on.

**Network.** OS2L has no password: anyone on the network can press your buttons,
so use a network you trust. Allow TCP port 8010 and mDNS (UDP 5353) in the
firewall.

## Keyboard keys

A key of the computer keyboard can play a widget in *Show mode*, which is what
you need when a MIDI controller is missing or dead during an event.

1. In *Design mode*, select the widget in the Virtual Console and press
   **Learn key** (frames have **Key: next page** and **Key: previous page**; a
   channel fader has **Key: release**), then press the key. `Shift`, `Ctrl` and
   `Alt` are part of the key: `G` and `Shift+G` are two keys.
2. Switch to *Show mode* and press the key. It does what a click does: a
   *Flash* button is on while the key is held, a *Toggle* switches at each press,
   and holding the key down does not press again.

Keys the browser or the system keeps (`Esc`, `Tab`, `F5`, `Ctrl+W`…) cannot be
used. A key does nothing while you type in a field, in *Design mode*, or if its
widget is on a page of a frame that is not showing. If the key is already used,
KLight asks before it drives both. Remove a key like any other mapping (the ×
next to it). It works from a remote client too, if that client may play (not
read-only).

## Channel faders and fader banks

A channel fader sets DMX channels directly and **wins over everything**:
scenes, effects, the programmer and the preview. Grand master and blackout still
dim the intensity channels it holds, and the position limits of a moving head
still apply.

**One fader.** Add a *Slider*, choose *Mode* → *Channel* and what it *Drives*:

- *Channel of a fixture* (it follows the fixture if you re-address it);
- *Channel of a group*: one fader for the same channel of every light, for
  example all the strobes;
- *DMX address*: one address of a universe.

A 16-bit channel (such as pan with its fine channel) is driven as a whole.

The slider **takes the name of what it moves** when you bind it: "Spot 1 · Pan",
"Pars · Strobe", "DMX 1.300", or, for a *Playback* or *Submaster* slider, the
name of its function. Change the binding and the name follows; unbind it and it
is "Fader" again. A name you typed yourself is never replaced.

**Taking and releasing.** A fader does nothing until you move it: then it takes
its channels and lights up. The ↺ badge on the fader gives the channels back to
what plays below, at once or in the fader's *Release fade* (in beats). A *Button*
can do the same with the actions *Release bank* (every channel fader in the
button's frame) and *Release all faders*. Neither touches the channels you set
in the Simple Desk. The Simple Desk and the faders write the same channels: the
last one you touch wins, and releasing a channel in the desk (or *Release
universe*, or clearing the programmer) frees the fader at once. Loading a show
takes nothing, and changing what a fader drives releases it.

**Buttons that act on a function.** Besides *Toggle* and *Flash*, a button with
a function can be set to *Restart* (plays it again from the start: a chaser from
its first step, an effect from the beginning of its cycle; it starts the function
if it is stopped), *Pause* (freezes it where it is and the next press goes on
from the same point, even if the tempo changed meanwhile; the button lights as
paused while it is) and *Next step* / *Previous step* (a chaser moves one step,
a cue list does Go or Back; a paused chaser runs again). A chaser that loops
wraps at its ends; one that does not stays on the first or last step.
These buttons can be mapped to a controller like any other.

**Function speed.** Every running function can be played faster or slower than
the tempo, from 1/16 to 16 times, without losing its place: going to ×2 and back
to ×1 leaves it on the beat. A button set to *Speed* sets the function to the
factor chosen in its properties (×¼, ½, 1, 2, 4) and is lit while the function
runs at that factor (to go back, use a second *Speed* button set to ×1). A slider in *Speed* mode
shows and sets the speed of its function: ×1 is in the middle, ×¼ at the bottom
and ×4 at the top. Speed only applies to a running function, and stopping it
puts it back to ×1.

**Animation widget.** The *Animation* widget (Design mode, toolbar) controls a
movement or matrix effect while it plays, without changing the saved effect. It
shows only the controls its effect has: *Start*/*Stop*, *Reset*, *Speed*, and,
for a movement, *Size* and *Opening*; for a matrix, *Chase width*, *Spread* and
*Level*. What you move lasts until you press *Reset*, load another show or
delete the effect; it is not saved with the show and cannot be undone, and the
FX editor keeps showing the saved values. Each control can be mapped to a fader,
knob or key with *Learn* in the widget's properties; a fader catches the
effect's current value before it moves it.

**Palette buttons.** A button set to *Palette (toggle)* or *Palette (flash)*
applies a palette to a group, with its own fade, without a function: the first
press applies it, the next removes it (a flash one is applied while held). An
applied palette wins over scenes and effects, but the programmer and the
Simple Desk stay above it. Intensity takes the highest level; for color,
position and beam the last palette button pressed wins, and removing it gives
back the one pressed before, or what plays below. The button is lit while its
palette is applied and, with no color of its own, shows the palette's color.
*Stop all* removes the palettes too, and in a solo frame a palette button takes
the place of its siblings like any other button. Palettes are made in the
Simple Desk: select some fixtures, set the value, pick the palette kind under
*Update palette* and press *New palette*. A palette button can apply it to any
group, not only the one it was stored from.

While a fader is not taken it shows what its channel is getting from below (for
a group, from its first light).

**Fader bank.** In Design mode, *Fader bank…* creates a frame of faders in one
step (one Undo takes it away). Choose how many (up to 64), on how many *Pages*,
their size and mode, and optionally bind them in order: a channel of each light
of a group ("the dimmer of each par"), consecutive channels of a fixture, or,
for *Playback* and *Submaster* faders, a list of functions.

The faders are spread over the pages in order, as evenly as they go (10 on 2
pages: 5 and 5), and a channel bank has its *Release bank* button on every page
(it releases all of them). With 32 faders on 4 pages, an 8-fader controller
reaches 32 channels.

The bank is named after what it moves. On a group, the frame takes the name of
the channel and each fader the name of its light (with the head number, "Bar ·
2", when a light has several faders). On a fixture, the frame takes its name and
the faders the names of the channels. With functions, each fader takes the name
of its function. You can rename them afterwards: they are ordinary widgets.
Select a frame and add the bank into it to put it on the page the frame is
showing.

**On a MIDI controller.** In Design mode select a fader, press *MIDI learn* and
move the physical fader. On a bank with pages you can give the faders of each
page the same physical faders: the controller drives whichever page is showing.
A physical fader takes a channel only when it reaches or crosses the value the
channel has (the see-through cursor shows where it is), so after a release it
does not grab the channel back by being nudged. The LED of a channel fader is on
while it holds its channels and off otherwise.

**Release from the controller.** With a channel fader selected, *Learn release*
maps a key to the ↺ release badge on it; its LED is on while there is
something to release. A *Release bank* or *Release all faders* button is mapped
with its own *MIDI learn*, like any button. One key can be mapped to several of
them, to release them together.

## Editing the console

In Design mode the console is edited in bulk.

- **Select**: click a widget; Shift-click adds or removes one; drag a
  rectangle on an empty place of the console (or of a frame) to select every
  widget of that level and page it fully contains.
- **Move**: drag any selected widget and all of them move together. The
  **Grid** box in the toolbar makes moves snap to 10 px (on by default); off,
  they move by 1 px. Resizing always snaps to 10 px.
- **Copy, paste, duplicate, delete**: Ctrl+C copies the selection (a frame
  comes with its children), Ctrl+V pastes it into the selected frame, or onto
  the console; Ctrl+D makes one copy next to the original; Delete removes the
  selection. Each is one step of Undo. A copy has the same functions and
  settings, but **not the MIDI mappings** of the original: a mapping belongs to
  the widget it was made for.
- **Move into or out of a frame**: Ctrl+X, then Ctrl+V into the selected frame
  (or, with no frame selected, back where it was cut from). Unlike a copy, this
  moves the same widgets: they keep their **MIDI mappings**. A frame cannot be
  moved into itself.
- **Duplicate row…** makes several copies in a row or column, with a gap.
  Each copy can take **the next function** (the next one in the same folder of
  the FX tree, by name: "Scene 2" comes before "Scene 10"), **the next
  channel** of the fixture (a 16-bit channel counts once) or the next DMX
  address, or **the same channel of the next member of a group**. Buttons and
  faders still named after the old function take the name of the new one. If
  there are not enough functions, channels or members, nothing is created.
- **Align and distribute**: with several widgets of the same frame and page
  selected, line them up on the left, right, top or bottom, center them, or
  spread three or more at equal gaps.

## Areas: make movements fit the venue

An *area* is a part of the room a movement should cover: the dance floor, the
stage, the bar. A movement written on an area does not say "pan 40°, tilt -20°"
but "the middle of the dance floor, half of its width", so it follows the
lights from one venue to the next: only the calibration changes.

1. **Create the areas** in *Fixtures*, in the *Areas* section of a moving head.
2. **Calibrate each light for each area.** Aim the light (Simple Desk or the
   programmer) at an edge of the area and press *Left*, *Right*, *Bottom* or
   *Top*: the light remembers where it points. The button of the edge you
   aimed at last stays lit, and under each edge the degrees it was aimed at are
   shown (pan for *Left*/*Right*, tilt for *Bottom*/*Top*) and can be typed.
   To calibrate a whole group at once, pick the group in *Calibrate*: one
   press per edge sets it for every light of the group. *Copy to group* gives
   the other lights of the group the calibration shown here.
3. **Write the movement on the area.** In *FX*, choose the *Area* of the
   movement: the center is then *Center X/Y* from -1 to 1 and the size a
   fraction of the area. Switching an existing movement keeps its shape where a
   calibrated light points. A light that is not calibrated for the area stays
   still, and the editor says which.
4. **Move the focus live.** In the Virtual Console, a *Focus pad* moves the
   rectangle of the area the movements play in, a *Knob* bound to the area
   zooms it, and buttons *Reset focus* and *Recall focus* (which keeps the
   focus you stored) go back to the whole room or to a place you liked. Each
   has its own *Glide* (at once, seconds or beats). The pad has a thin zoom
   fader next to it (turn it off with *Show zoom* in the widget's properties);
   while the focus is the whole area the pad says *Zoom in to move the focus*,
   and when no movement on the area is playing it says so. When the guests move to the
   bar, zoom on the bar and every movement written on the room goes there.

The mapping between the area and the degrees is linear, so on a light that is
far from the area the edges you aim at are right but the middle can be a little
off. A movement cannot be deleted from under its area: deleting an area that a
movement uses is refused and lists them.

## DMX interfaces

- **Enttec DMX USB Pro**: recommended for live use, it repeats the last frame by itself.
- **Enttec DMX USB Pro Mk2**: the same, with two DMX outputs. Patch one universe
  to each output: choose this interface for both, the same serial number, and
  output 1 for one universe and output 2 for the other. A plain Pro has one
  output only: use *Enttec DMX USB Pro* for it.
- **Enttec Open DMX**: the PC generates the signal; if the engine stops, the
  output stops too ("no hardware buffer" badge). Its refresh rate can be set
  (1 to 43 Hz, default 30 Hz, as in QLC+) in the Devices screen. Rates near 43 Hz
  leave little room on a busy computer.
- **Art-Net**: over the network. Choose Art-Net for a universe, then a node from
  the list or "Broadcast". The Devices screen lists the Art-Net nodes that answer
  on the network (refreshed every few seconds). The Art-Net universe the frames go
  to is the universe number minus one unless you set another; picking a node that
  outputs a single universe fills it in. If no node shows up, check that the
  computer and the nodes are on the same subnet and that the firewall lets UDP
  port 6454 through.

## Saving

The show saves itself after every change, atomically, keeping the last 10
backups in KLight's data folder, not beside the show. If the file is damaged, the newest
valid backup is loaded.
