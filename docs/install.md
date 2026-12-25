---
title: "Download and install on Windows, macOS and Linux"
description: "Download KLight, the free DMX lighting control software, for Windows, macOS (Apple Silicon) and Debian or Ubuntu Linux, and see what it does not do yet."
---

# Install

::: tip Release candidate
The current version is a release candidate (marked *Pre-release* on GitHub):
it may still have bugs and has not been proven in real shows yet.
:::

Get the installer for your system from the newest release on the
[releases page](https://github.com/kernel-machine/KLight/releases):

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
stage view show what would go out.

## Limitations

KLight is young. Before you use it, know what it does not do yet:

- **DMX outputs**: only the Enttec DMX USB Pro, DMX USB Pro Mk2 and Open DMX
  interfaces, and Art-Net. Other USB interfaces and sACN are not supported, and
  KLight cannot receive DMX.
- **Fixtures**: definitions come from the QLC+ library (`.qxf`) or from the
  built-in editor. QLC+ workspaces (`.qxw`) cannot be imported, so a show made
  in QLC+ must be built again.
- **MIDI controllers**: LED feedback was tested only on the Akai APC mini mk2.
  Other controllers should work, but they are not tested.
- **Installers**: not signed; macOS only on Apple Silicon (no Intel Macs);
  Linux only as a `.deb` package.
- The interface is in English only.
