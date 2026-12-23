<p align="center">
  <img src="crates/ferron-themes/assets/icons/ferron.png" width="104" alt="Ferron icon">
</p>

<h1 align="center">Ferron</h1>

<p align="center">
  An experimental Rust-based Wayland desktop: scrollable tiling, a custom shell,
  CPUI settings, and compositor-backed effects.
</p>

<p align="center">
  <a href="https://github.com/jeganxthan/Ferron">Source</a> ·
  <a href="https://jeganxthan.github.io/Ferron/">Documentation</a>
</p>

## Overview

Ferron brings a Smithay-based Wayland compositor and its desktop components
together in one actively developed project. It includes a shell bar, an
on-demand launcher, a CPUI settings application, notifications, wallpaper
support, and session services.

**Ferron is not finished and is not a Linux distribution.** Features,
installation, and interfaces are still changing. Use a test machine or a
separate account while trying the session.

## The desktop

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/settings.png" alt="Ferron Settings wallpaper page over the desktop" width="920">
</p>
<p align="center"><sub>Ferron Settings is built with CPUI. The Wallpaper page manages the current background and saved wallpapers.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/launcher.png" alt="Ferron launcher open over the desktop" width="920">
</p>
<p align="center"><sub>The launcher is started on demand and runs only while its window is open.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/launcher.gif" alt="Animated preview of the Ferron launcher opening and being used" width="920">
</p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/notification.png" alt="Ferron desktop notification banner" width="560">
</p>
<p align="center"><sub>Desktop notification rendered by the Ferron notification service.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/sudopopup.png" alt="Graphical fingerprint prompt shown while sudo waits in a terminal" width="920">
</p>
<p align="center"><sub>When fingerprint authentication is requested, a graphical prompt can appear while the original sudo command remains in the terminal.</sub></p>

## Approximate process memory

The following approximate figures are shared as a practical snapshot of
Ferron's desktop processes. They are not controlled benchmark results or
memory limits; actual usage varies with the build, machine, display, and
workload.

| Component | Approximate memory | Notes |
| --- | ---: | --- |
| Wallpaper | 4.9 MB | Wallpaper component process |
| Launcher | 16 MB | Starts when opened; not kept running in the background |
| Notifications | 9.8 MB | Notification component process |
| Shell bar | 16 MB | Persistent desktop bar |

## How it works

- **Compositor:** Rust and Smithay manage windows, inputs, outputs, and Wayland
  surface composition.
- **Shell bar:** Ferron's Rust canvas draws controls into Wayland
  shared-memory buffers. The compositor performs final composition and
  background blur when the relevant protocol is available.
- **Settings:** a separate native application built with CPUI, including
  appearance, wallpaper, Wi-Fi, display, notification, and credential pages.
- **Launcher:** a separate process that starts on demand; close it to end the
  launcher process.
- **Authentication and notifications:** desktop notification banners are
  handled by Ferron's notification component. On supported PAM/fingerprint
  setups, a graphical fingerprint prompt can accompany sudo authentication.
  The terminal remains the place to inspect the command and use password
  authentication.

## Clone and install

The repository's SDDM installer is
[`crates/compositor/install-sddm.sh`](crates/compositor/install-sddm.sh).
There is no root-level `install.sh` in this checkout. Clone the repository,
then run the project's installer from the repository root as your normal
desktop user:

```sh
git clone https://github.com/jeganxthan/Ferron.git
cd Ferron
./crates/compositor/install-sddm.sh --build-only
```

After reviewing the build and the installer's system/user changes, install the
session with:

```sh
./crates/compositor/install-sddm.sh
```

The installer builds Ferron's release applications, installs user services
and binaries, registers the SDDM session, and installs/enables the system
`bustd` memory-pressure service. It requests administrator access only for
system-level files. If fingerprint authentication is configured, Ferron's
graphical prompt may appear while sudo waits; otherwise authenticate using
the normal terminal prompt.

To stage files for inspection instead of installing them into the live
system, provide a new absolute `DESTDIR` other than `/`:

```sh
DESTDIR=/tmp/ferron-stage ./crates/compositor/install-sddm.sh
```

The installer may adjust the Ferron user configuration to avoid starting a
second bar. Save your work and reboot after installation before selecting
Ferron in SDDM. Keep another login session available while testing this
in-development project. See the [installation guide](https://jeganxthan.github.io/Ferron/docs/installation)
for details.

## Development

Ferron's application crates live in the root Cargo workspace; the compositor
is a separate workspace.

```sh
cargo check --workspace
cargo test --workspace
cargo build --workspace
cargo build --manifest-path crates/compositor/Cargo.toml
```

The desktop requires Linux and a Wayland session. Optional integrations
depend on system services and native development libraries; see the installer
and component documentation for details.

## Project layout

| Path | Purpose |
| --- | --- |
| [`crates/compositor`](crates/compositor/) | Smithay-based Wayland compositor and SDDM session |
| [`crates/ferron-shell`](crates/ferron-shell/) | Shell bar, launcher, lock screen, and notifications |
| [`crates/ferron-settings`](crates/ferron-settings/) | CPUI settings application |
| [`crates/ferron-services`](crates/ferron-services/) | Session services and system integrations |
| [`crates/ferron-themes`](crates/ferron-themes/) | Theme, wallpaper, icon, and font assets |
| [`crates/ferron-ui`](crates/ferron-ui/) | Shared shell canvas and UI primitives |
| [`docs/ferron-docs`](docs/ferron-docs/) | Ferron documentation website |

See the [documentation](https://jeganxthan.github.io/Ferron/) and
[`CONTRIBUTING.md`](CONTRIBUTING.md). The root workspace is Apache-2.0;
the standalone compositor has its own GPL-3.0-or-later license.
