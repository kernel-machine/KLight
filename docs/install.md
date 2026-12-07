# Install

::: tip The installers will be released soon
Until then, the release page may still be empty.
:::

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
stage view show what would go out.

## From a tablet or a phone

The engine also serves the interface on the network. From a tablet or a phone
on the same network, open `http://<pc-address>:9400/?token=<token>`.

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
