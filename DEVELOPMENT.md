# Developing KLight

Everything needed to build, run, test and change KLight. The design of the
system is in [`SPEC.md`](SPEC.md), which is the source of truth: read it before
writing code, and if an implementation choice contradicts it, open an issue
instead of deviating. The screens are described in the
[user documentation](https://kernel-machine.github.io/KLight/).

> KLight is a work in progress: interfaces, the protocol and the show file
> format can still change between commits.

## Architecture in short

- **`klight-engine`**: a headless Rust process that owns the show and sends DMX
  from a fixed-rate tick loop (44 Hz). It is the only part that touches the
  hardware.
- **`klight-supervisor`**: a watchdog that starts the engine, restarts it if it
  dies and restores its state.
- **The UI** (Svelte + TypeScript, in `ui/`): served by the engine to any
  browser, and wrapped by the Tauri desktop app in `src-tauri/`. It talks to the
  engine over a WebSocket and never drives the output itself.

The engine core is pure and deterministic: no I/O, no allocation in the steady
tick, explicit errors, and every long-running thread restarted if it panics.
The same pure functions are compiled to WebAssembly for the UI (see
[UI and core logic](#ui-and-core-logic)).

## Repository layout

| Path | Content |
|---|---|
| `crates/klight-model` | Pure data types: show, fixtures, functions, widgets, commands |
| `crates/klight-fixtures` | `.qxf` parser, fixture profiles, units ↔ DMX conversions |
| `crates/klight-engine-core` | Tick loop, layers, HTP/LTP merge, fades, chasers, cue lists, effects, musical clock |
| `crates/klight-io` | Output drivers (Enttec Pro, Open DMX, fake) and device manager |
| `crates/klight-input` | MIDI/OS2L, mappings, soft takeover, controller profiles, feedback, Ableton Link driver |
| `crates/klight-link` | Ableton Link: safe wrapper of the official C++ library (`vendor/link`, a git submodule) |
| `crates/klight-persist` | Show files, migrations, atomic writes, backups, autosave |
| `crates/klight-api` | WebSocket protocol and server |
| `crates/klight-engine` | Engine binary |
| `crates/klight-supervisor` | Watchdog binary |
| `crates/klight-sim` | Scenarios, golden, chaos, allocation and soak tests |
| `crates/klight-wasm` | Pure core functions compiled to WebAssembly for the UI |
| `ui/` | Svelte + TypeScript UI (protocol types generated from Rust) |
| `src-tauri/` | Desktop shell (built separately) |
| `fixtures/qlcplus/`, `profiles/qlcplus/` | QLC+ fixture library and controller (`.qxi`) profiles, downloaded by `scripts/update-qlcplus-fixtures.sh` (not versioned) |
| `fixtures/`, `profiles/controllers/`, `tests/golden/` | Test fixtures, controller profiles, golden frames |
| `fuzz/` | `cargo-fuzz` targets |
| `docs/` | The user documentation site (VitePress, see [User documentation](#user-documentation)) |

Dependency rule: `klight-model` depends on nothing in the project;
`klight-engine-core` only on `klight-model` and `klight-fixtures`. I/O lives
only in `io`, `input`, `link`, `persist`, `api` and the binaries.

## System dependencies

The Rust toolchain is pinned in `rust-toolchain.toml` (rustup installs it,
including the `wasm32-unknown-unknown` target). Node.js ≥ 20 is needed for the UI,
plus the WebAssembly bindings generator, same version as the crate:

```
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

A **C++17 compiler** and the **git submodules** are needed for Ableton Link:

```
git submodule update --init --recursive   # after cloning without --recursive
```

To build without Link, and so without C++ and submodules:
`cargo build -p klight-engine --no-default-features` (cargo feature `link`, on
by default). Build from a git clone: the source archives GitHub generates do not
contain the submodules. To move to another Link release, check out its tag in
`crates/klight-link/vendor/link`, run the submodule update again, and compare
the declarations in `crates/klight-link/src/ffi.rs` with `abl_link.h`.

**Linux (Debian/Ubuntu)**

```
sudo apt install build-essential pkg-config libudev-dev libasound2-dev
# Desktop app only (Tauri):
sudo apt install libwebkit2gtk-4.1-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev
# Access to USB-serial interfaces without root:
sudo usermod -aG dialout $USER   # then log out and back in
```

For the Enttec Open DMX the `ftdi_sio` kernel driver must be loaded (default).

**Windows**: Visual Studio Build Tools (C++ workload) and the FTDI VCP driver
(usually installed automatically by Windows Update). WebView2 is preinstalled on
Windows 10/11.

**macOS**: Xcode Command Line Tools (`xcode-select --install`). Recent macOS
versions include the FTDI driver.

## Build and run

```
cargo build --release -p klight-engine -p klight-supervisor
cd ui && npm ci && npm run build && cd ..
./target/release/klight-supervisor -- --show my-show.klight.json --ui ui/dist
```

Open `http://<this-machine>:9400/` in a browser. Clients on localhost have full
access; remote clients need a token: `--token secret123:playback`
(`full`, `playback`, `readonly`), then open `http://host:9400/?token=secret123`.

UI development: run the engine, then `cd ui && npm run dev` (Vite proxies the API).

## Desktop app (Tauri)

The desktop app is one program that starts the UI, the supervisor and the
engine together. It lives in `src-tauri/` and is built separately from the
workspace.

Requirements: the toolchain and system libraries above (on Windows, Visual
Studio Build Tools and WebView2), Node.js, a POSIX `sh` (Git Bash on Windows)
and the Tauri CLI:

```
cargo install tauri-cli --version "^2" --locked
```

Build (from the repository root or from `src-tauri/`):

```
cd src-tauri && cargo tauri build
```

`beforeBuildCommand` in `tauri.conf.json` does the rest: it downloads the QLC+
fixture library if missing, builds the UI, builds `klight-engine` and
`klight-supervisor` in release mode and copies them to `src-tauri/binaries/`
with the target-triple suffix Tauri expects. Tauri runs it from the repository
root, so the paths in it are relative to the root, not to `src-tauri/`.

Output, in `src-tauri/target/release/`:

| Platform | Files |
|---|---|
| Windows | `bundle/msi/KLight_<version>_x64_en-US.msi`, `bundle/nsis/KLight_<version>_x64-setup.exe` |
| macOS | `bundle/dmg/`, `bundle/macos/KLight.app` |
| Linux | `bundle/deb/`, `bundle/appimage/`, `bundle/rpm/` |

`klight-desktop.exe` (or `klight-desktop`) in the same folder is the bare app;
it needs the bundled sidecars and resources, so run the installer instead.
The first Windows build downloads WiX and NSIS.

The app icons come from `logo/icon.svg`. To regenerate them (Windows needs
`icons/icon.ico`, or the build fails with "Couldn't find a .ico icon"):

```
cd src-tauri && cargo tauri icon ../logo/icon.svg -o /tmp/icons
```

The command also generates Android and iOS icons, which the project does not use:
output to a temporary folder and copy only `32x32.png`, `128x128.png`, `icon.png`
and `icon.ico` to `src-tauri/icons/`.

The build contains the code of the checked-out branch: switch to the branch or
commit you want to ship before building.

## Releases

Releases are built by the `Desktop app` workflow (`.github/workflows/tauri.yml`).
A merge to `main` makes a release only when it changes the version:

1. In a pull request, raise `version` in `src-tauri/tauri.conf.json`
   (e.g. `0.1.0` → `0.2.0`), alone or with other changes, and merge it.
2. The workflow sees that `v0.2.0` has no release yet, builds the installers
   and creates a **draft** release `v0.2.0` with them attached and release
   notes generated from the merged pull requests.
3. Under Releases on GitHub, check the draft, edit the notes if needed and
   press **Publish release**. Publishing creates the `v0.2.0` tag.

The draft is created only if the `CI` workflow of the same commit is green:
the release job waits for it, and fails if it fails. After fixing a flaky CI
run, re-run its failed jobs and then the `release` job of the Desktop app run.

Until the release is published, every green run on `main` replaces the draft
with one built from the latest `main` (edits made to the draft's notes are
lost). Once it is published, merges only build until the next version change.
If the build of a new version fails, fix it in a new pull request, or for a
transient failure run the workflow by hand on `main` (Actions → Desktop app →
Run workflow).

Attached files: `KLight_<version>_x64-setup.exe` (Windows),
`KLight_<version>_aarch64.dmg` (macOS, Apple Silicon only) and
`KLight_<version>_amd64.deb` (Linux). They are not signed.

A version with a suffix is a pre-release: write it with a dotted number,
`1.0.0-rc.1`, `1.0.0-rc.2`, because semver compares `rc10` as text and it would
sort before `rc2`. Inside the `.deb` the workflow writes it the Debian way,
`1.0.0~rc.1`, so that `1.0.0` installs over it as an upgrade. On Windows a
local `cargo tauri build` of a pre-release fails at the MSI step (WiX accepts
only numeric suffixes): build with `cargo tauri build --bundles nsis`.

## Fixture library

The QLC+ fixture definitions (about 1800 `.qxf` files) and controller profiles
(`.qxi`, used for LED feedback; Apache License 2.0) are not stored in this
repository. Download them once after cloning, and again whenever you want to
update them:

```
scripts/update-qlcplus-fixtures.sh
```

They go to `fixtures/qlcplus/` (one folder per manufacturer, with the QLC+
license and the upstream commit); the controller profiles go to
`profiles/qlcplus/` (`--qlcplus-profiles`). In Devices, pick the profile of a
controller and choose what its LEDs do when a widget is on or off. The engine
loads every `.qxf` under `--fixtures` recursively and the UI lists them by
manufacturer. Without them KLight still works with the few test definitions in
`fixtures/` and with the definitions embedded in each show. CI and the desktop
build download them automatically (`--if-missing`). On Windows run the script
from Git Bash.

## UI and core logic

The UI never re-implements core logic. Movement and matrix previews, group
layouts, patch checks (first free address, conflicts, channel map), color
conversions, the values a scene gives each light and the times of a chaser are
the engine's own Rust functions compiled to WebAssembly (`crates/klight-wasm`),
so a preview matches the output by construction. When the UI needs something
the engine computes, add a pure function to the core and expose it there.
`npm run build`, `test`, `check` and `dev` rebuild the module automatically.

The TypeScript types of the protocol and the model are generated from the Rust
types: after changing them, run `cd ui && npm run bindings` (CI checks that the
generated files are up to date).

## Tests

```
cargo test --workspace                                   # unit, property, golden, chaos, alloc
cargo run -p klight-sim --release --bin klight-soak -- --minutes 30
cargo run -p klight-sim --release --bin klight-soak -- --minutes 1 --inject-slow-tick-ms 1  # must fail
cd ui && npm test && npm run check                       # Vitest + type check
cd ui && npm run build && PW_CHANNEL=chrome npm run e2e  # Playwright (engine must be built)
cd fuzz && cargo +nightly fuzz run qxf                   # also: show_file, api_message, midi
cargo test -p klight-io --features hardware-tests        # with real Enttec interfaces
cargo test -p klight-link -- --ignored                   # two Link peers (needs multicast)
```

What they cover:

- **Golden tests** (`klight-sim`): reference shows simulated frame by frame
  with a virtual clock, compared with the frames in `tests/golden/`. After an
  intended output change: `KLIGHT_UPDATE_GOLDEN=1 cargo test -p klight-sim --test golden`,
  then review the diff.
- **Allocation test**: the tick loop does not allocate after warm-up
  (`crates/klight-sim/tests/allocation.rs`).
- **Chaos tests**: drivers that disconnect, slow down or fail must never stop
  the tick loop or the other universes.
- **Soak test**: a realistic show with the real clock for 30 minutes (24 hours
  nightly). The engine is judged on what the machine cannot change: the CPU
  time of every tick and any blocking inside it (a lock, a sleep, I/O). Wall
  time only says whether the machine is fit for the test. A self-check run
  injects faults first and must fail, so the soak can never go blind.
- **Fuzzing**: the `.qxf` parser, show files, API messages, OS2L and MIDI.
- **End-to-end tests** (Playwright): the main flows of the UI against a real
  engine.

### OS2L, by hand

The automated tests play the part of the DJ software over TCP. With VirtualDJ,
after adding the OS2L input in *Devices* (see [Follow VirtualDJ](https://kernel-machine.github.io/KLight/how-to/tempo/os2l)):

1. The card of the input shows *connected* (check `dns-sd -B _os2l._tcp` if it
   does not: the engine advertises the service; `os2lDirectIp` bypasses it).
2. Choose *VirtualDJ (OS2L)* as tempo source and play a track: the BPM follows
   the deck, also while pitching, and a beat chaser changes on the beat. Check
   the bar after a hot cue jump.
3. Learn `os2l_button` and `os2l_cmd` actions: each press of a pad switches a
   *Toggle* widget and the pad lights with the console; a *Flash* widget on a
   button name never used before is held while the pad is; a command pad
   (`os2l_cmd 1 on`) switches a *Toggle* at each press; `os2l_cmd 1 50%` puts a
   fader in the middle. `RUST_LOG=info,klight_input=debug` logs what VirtualDJ
   sends and is told.
4. Quit VirtualDJ while holding a flash: it is released.

### Ableton Link, by hand

With Live, or `LinkHut` from the Link repository
(`cmake -S crates/klight-link/vendor/link -B target/linkhut && cmake --build target/linkhut --target LinkHut`),
on the same network:

1. Choose *Ableton Link* in *Devices*: the status bar shows the peers and KLight
   takes the session's tempo.
2. Change the tempo in Live: KLight follows it, with no visible jump in a
   running effect.
3. A chaser in beats changes step on Live's beat and starts bars with it.
4. Press *Tap*: KLight keeps its own tempo for as long as you like; *Sync*
   brings it back to the session.
5. Unplug the network: the status bar reports the source lost and the tempo
   keeps running (freewheel); plug it back and KLight locks again.

## User documentation

The user documentation is a VitePress site in `docs/`, published on GitHub
Pages at <https://kernel-machine.github.io/KLight/> by
`.github/workflows/docs.yml` on every push to `main`. It is for users only;
developer documentation stays here and in `SPEC.md`.

Its sections follow [Diátaxis](https://diataxis.fr/): **tutorials** (a whole
path for a first-time user), **how-to guides** (one task per page),
**reference** (exact descriptions of screens and formats) and **concepts**
(the why). The sidebar is in `docs/.vitepress/config.mts`.

The screenshots under `docs/images/shots/` are not versioned: they are taken
from the real app by the Playwright suite in `ui/docs-shots/`, which runs the
engine on the demo show `docs/demo/show.klight.json`. Its helpers draw
arrows, numbered badges, rings and a spotlight over the real elements before
each shot, so they follow the layout when it changes.

```
cargo build -p klight-engine && (cd ui && npm run build)
cd ui && npm run docs:shots     # docs/images/shots/*.png
cd ../docs && npm ci && npm run dev   # http://localhost:5173/KLight/
```

Some reference tables are read from the code: the keys that cannot be
bound, the limits of the model and the controller profiles shipped with
KLight. `crates/klight-sim/tests/docs_reference.rs` writes them to
`docs/reference/_generated/`, and fails when the committed files are out of
date: `KLIGHT_UPDATE_GOLDEN=1 cargo test -p klight-sim --test docs_reference`,
then review the diff.

`npm run docs:demo` (in `ui/`) builds the demo show again from an empty one,
through the UI. A page's shots live in `ui/docs-shots/<page>.shots.ts`; when
a change to the UI breaks one, the `Docs` workflow fails on the pull request.

## Code rules

The full list is in [`CLAUDE.md`](CLAUDE.md) and [SPEC §16](SPEC.md#16-code-rules-to-be-copied-into-claudemd). In short:

- In the core (`klight-model`, `klight-engine-core`, `klight-fixtures`):
  no `unwrap`, `expect`, `panic!`, unchecked indexing or `unsafe` (enforced by
  clippy lints). `unsafe` only in drivers, isolated and justified.
- Errors use explicit types; none is silently ignored.
- No I/O, `sleep` or blocking lock inside the tick loop, and no allocation in the
  steady-state tick.
- Every bug first gets a test that reproduces it, then the fix.
- English everywhere: code, identifiers, comments, documentation.
- New dependencies in the core must be justified, and every dependency must be
  compatible with GPL-3.0-or-later (`cargo deny check licenses`, see `deny.toml`).

## Before every commit

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd ui && npm run check && npm test && npm run build   # also rebuilds klight-wasm
```

Keep commits small, one milestone at a time; don't start the next one without
green CI.

## Continuous integration

GitHub Actions (`.github/workflows/ci.yml`) runs on every pull request and
nightly:

| Job | What |
|---|---|
| `rust` | fmt, clippy and tests on Linux, Windows and macOS |
| `without-link` | clippy and tests of the engine without Ableton Link (no C++) |
| `ui` | generated bindings up to date, type check, unit tests, build, end-to-end tests |
| `licenses` | `cargo deny check licenses` |
| `soak` | soak self-check, then 30 minutes (24 hours nightly) |
| `fuzz` | nightly only, every fuzz target for 10 minutes |

The documentation site has its own workflow, `docs.yml`: on a pull request it
takes the screenshots and builds the site, on `main` it also deploys it.

## Releases

There are no releases yet. Version numbers and a changelog will come with the
first one.
