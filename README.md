<h1 align="center">KLight</h1>
<img src="https://github.com/kernel-machine/KLight/raw/refs/heads/main/logo/logo-black.svg"></img>

<p align="center">
  <b>DMX lighting control for live shows, built to never go dark.</b><br>
  Free software · Windows, macOS and Linux
</p>

<p align="center">
  <a href="https://github.com/kernel-machine/KLight/releases/latest"><img alt="Download" src="https://img.shields.io/github/v/release/kernel-machine/KLight?label=download"></a>
  <a href="https://github.com/kernel-machine/KLight/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/kernel-machine/KLight/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
  <img alt="Status: work in progress" src="https://img.shields.io/badge/status-work%20in%20progress-orange">
</p>

> [!WARNING]
> **KLight is in its very first steps.** It may still have bugs and has not
> been proven in real shows yet. Use it with care at live events: try your
> show well in advance and keep a backup plan for the lights.

---

## What is KLight

KLight is a software lighting console for the computer, made first of all for
**live shows**. Connect a DMX interface, patch your lights, build scenes,
chasers and effects, lay out your own console and play the show with the
mouse, a touch screen, the keyboard or a MIDI controller.

Two ideas guide it:

- **The lights never go dark.** The engine that drives the lights runs on its
  own, watched over by a supervisor that restarts it if it ever hangs. The
  interface or an unplugged USB interface can fail without stopping
  the show, and every change is saved as you make it.
- **Say what you want, not which channel.** Ask for "the front wash in amber"
  or "the moving heads on the stage, fanned out", and KLight works out the
  values for each light. Colors, positions in degrees and strobes in Hz replace
  raw numbers, and the DMX channels are still there when you need them.

It uses the same fixture definitions as [QLC+](https://www.qlcplus.org/), so
about 1800 lights are ready to use from the start.

## Features

### Virtual console

Build the console you play the show with: buttons, faders, knobs, cue list
players, a tempo dial and a position pad for the moving heads, grouped in
frames and pages. Arrange it in Design mode, then switch to Show mode and it
is locked, so nothing moves by mistake during the show. Any control can be
linked to a MIDI controller or a key of the keyboard.

<p align="center">
  <img src="docs/images/virtual-console.png" alt="The virtual console in Show mode: color buttons, effects, a cue list player, faders, the tempo and a position pad">
</p>

### Scenes made of intentions

Pick the lights, then set what they should do: intensity, color, position,
gobo, zoom. A scene keeps "Moving heads: fan of 60° from the center", not a
list of channel values, and KLight turns it into the right DMX values for
each model. Fades and delays can run one light after the other.

<p align="center">
  <img src="docs/images/scene-editor.png" alt="The scene editor: the lights of the scene, the panel that sets a value, and the values">
</p>

### Chasers in time with the music

A chaser plays scenes one after the other, with its own hold and fade times,
in seconds or in beats. The tempo comes from tap tempo, MIDI clock, Ableton
Link or VirtualDJ, so the lights follow the music.

<p align="center">
  <img src="docs/images/chaser-editor.png" alt="The chaser editor while running: the timeline of the steps and their times">
</p>

### Cue lists for theatre and concerts

Cues with GO, Back and Pause, fade times and automatic follow. With
*move in black*, the moving heads get into position while they are dark, so
the audience never sees them move.

<p align="center">
  <img src="docs/images/cue-list.png" alt="A cue list while playing: the current and next cue, and the cues with their times">
</p>

### Movement effects

Circles, eights, lines and fans for the moving heads, drawn on a plan in
degrees, with the phase spread over the group so the heads move one after the
other. The cycle can be set in beats, so the movement follows the music.

<p align="center">
  <img src="docs/images/movement-editor.png" alt="The movement editor: a circle drawn by four moving heads, with its size and phase">
</p>

### Matrix effects

Turn LED bars, pixel strips and PARs into a grid and play patterns across it:
solid colors, chases, waves, gradients, fills, rainbows, twinkles and scrolling
text, by columns, by rows or from the center. The preview shows the grid live,
and the cycle can be set in beats.

<p align="center">
  <img src="docs/images/matrix-editor.png" alt="The matrix effect editor: a rainbow from the center on a 6 by 4 grid of LED pixels">
</p>

### 2D and 3D stage view

Place the lights on a plan of the venue and see what they do, in 2D or in 3D:
colors, beams and movements, as they go out. You can prepare a whole show
with no lights connected.

<p align="center">
  <img src="docs/images/stage-3d.png" alt="The 3D view of the stage: a blue front wash, moving heads in a fan and two pixel bars">
</p>

### And also

- **Sandbox**: prepare and try out changes during a show without touching what
  the audience sees, then apply them in one step.
- **Simple Desk** for quick hands-on control, and palettes of colors and
  positions to reuse.
- **Fixture editor** for the lights that are not in the library.
- **MIDI controllers** with learn and LED feedback, and profiles for many
  common controllers.
- **Ableton Link and OS2L**: follow the tempo and the bar of Ableton Live and
  the other Link apps on the network, or of DJ software such as VirtualDJ,
  whose pads can also drive the virtual console.
- **Undo and redo** for every edit to the show.

## Download

> [!NOTE]
> **The installers will be released soon.** Until then, the release page may
> still be empty.

Get the installer for your system from the
[latest release](https://github.com/kernel-machine/KLight/releases/latest):

| System | File |
| --- | --- |
| Windows (64-bit) | `KLight_<version>_x64-setup.exe` |
| macOS (Apple Silicon) | `KLight_<version>_aarch64.dmg` |
| Linux (Debian, Ubuntu and derivatives) | `KLight_<version>_amd64.deb` |

The installers are not signed yet, so the system may warn you the first time:

- **Windows**: if SmartScreen says the publisher is unknown, choose
  *More info* → *Run anyway*.
- **macOS**: if the app is blocked at the first launch, open *System Settings*
  → *Privacy & Security* and choose *Open Anyway*.
- **Linux**: install it with `sudo apt install ./KLight_<version>_amd64.deb`.

No DMX interface at hand? KLight works all the same: the DMX monitor and the
stage view show what would go out. The [user guide](docs/user-guide.md) walks
you through the screens.

## Limitations

KLight is young. Before you use it, know what it does not do yet:

- **Not proven in real shows.** It is tested automatically, but it has not run
  a real event yet: don't rely on it for one that matters. The show file
  format may still change between versions.
- **DMX outputs**: only the Enttec DMX USB Pro, DMX USB Pro Mk2 and Open DMX
  interfaces, and Art-Net. Other USB interfaces and sACN are not supported, and
  KLight cannot receive DMX.
- **Fixtures**: definitions come from the QLC+ library (`.qxf`) or from the
  built-in editor. QLC+ workspaces (`.qxw`) cannot be imported, so a show made
  in QLC+ must be built again.
- **MIDI controllers**: LED feedback was tested only on the Akai APC mini mk2.
  Many QLC+ controller profiles have no LED data, so those controllers get no
  lights, and faders and knobs are not sent back (no motor faders). The
  Novation Launchpads must be put in *Programmer mode* by hand.
- **Music**: the tempo comes from tap, MIDI clock, Ableton Link or OS2L
  (VirtualDJ). There is no audio analysis, no automatic sync to the music and
  no timeline with an audio track.
- **Cue lists** store every value in every cue: tracking cue lists are not
  there yet.
- **Tablets and phones**: not supported yet. They need an interface of their
  own, which will come in a later version.
- **Stage view**: it shows the output; it is not a venue designer (no truss,
  haze, shadows or gobo projection).
- **No backup machine**: a second computer cannot take over if the first one
  fails.
- **Installers**: not signed; macOS only on Apple Silicon (no Intel Macs);
  Linux only as a `.deb` package.
- The interface is in English only.

## Contributing

**Every help is welcome, and you don't need to write code.** The most useful
thing right now is simply to **try KLight** with your lights, your
interfaces and your controllers, and tell us what happens:

- what works, what doesn't and what is confusing;
- fixtures that behave strangely, controllers whose buttons or LEDs don't
  respond;
- what you miss to use it in your shows.

Open an [issue](https://github.com/kernel-machine/KLight/issues): a short
description, the fixture or device, and a screenshot are often enough.

If you want to work on the code, [DEVELOPMENT.md](DEVELOPMENT.md) explains how
the project is built and tested, and the [specification](SPEC.md) how it is
designed.

## License

KLight is free software under the [GNU General Public License, version 3 or
later](LICENSE). The QLC+ fixture definitions and controller profiles keep
their own license (Apache License 2.0) and are not part of this repository.
Ableton Link and Asio are included under their own licenses
([third-party code](THIRD-PARTY.md)).
