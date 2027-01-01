<p align="center">
  <img src="crates/ferron-themes/assets/icons/ferron.png" width="104" alt="Ferron icon">
</p>

<h1 align="center">Ferron</h1>

<p align="center">
  A Wayland desktop for Linux and an Arch-based operating system built around it.
</p>

<p align="center">
  <a href="#install-ferron-desktop">Install Ferron Desktop</a> ·
  <a href="#ferron-os">Try Ferron OS</a> ·
  <a href="https://jeganxthan.github.io/Ferron/">Documentation</a>
</p>

[![Ferron OS welcome screen over the blurred Vernazza wallpaper](docs/ferron-docs/public/screenshots/os.png)](os/README.md)

## Choose your starting point

| | Ferron Desktop | Ferron OS |
| --- | --- | --- |
| Goal | Run Ferron on your existing Linux distribution | Boot an Arch-based system built around Ferron |
| Available today | Experimental Wayland session, built from source | Live x86_64 ISO with an installer preview |
| Start here | [Build the desktop](#install-ferron-desktop) | [Try the live preview](#ferron-os) |

**Ferron Desktop** is written in Rust and built on Smithay. Arrange windows in
scrollable columns, launch apps with Super+Space, and customize the dock,
widgets and displays in Ferron Settings. Our goal is to bring the desktop to
all Linux distributions. Packaging and system dependencies still vary.

## Ferron OS

Ferron OS brings Ferron Desktop and Arch Linux together in one distribution.
The live image already connects the boot menu, compositor and graphical setup.
Our next goal is to carry your setup choices into your first desktop session.

> **Live preview · x86_64**
>
> Setup ends with a review of your choices. The preview leaves your disks untouched.

| Screen | What you can try |
| --- | --- |
| Welcome | Boot **Ferron OS** and select **Install Ferron OS** on the Vernazza welcome screen. |
| Keyboard | Compare US, UK, Dvorak and Colemak layouts. The preview leaves the active keyboard layout unchanged. |
| Wi-Fi | Choose **Continue**, scan for networks and connect. A virtual machine normally provides Ethernet. Pass through a USB Wi-Fi adapter to test wireless setup. |
| Disk configuration | Continue with or without Wi-Fi. Review partitions and preview an ext4 or Btrfs layout on an unused drive. Custom layouts let you size `/home` and swap. |
| Create account | Enter a name, edit the suggested username and check a matching test password. No system account is created. |
| Appearance and time zone | Preview Light or Dark, then search for your city or region. |
| Profile and mail | Optionally choose a display name and avatar color, or enter an email address and server names. Skip either step independently. |
| Review | Check your choices, including partition sizes, and edit individual steps. |

### Try the installer

From the repository root, open the installer in a window. Wi-Fi scanning requires the live ISO.

```sh
rtk cargo run --locked --manifest-path os/ferron-installer/Cargo.toml
```

### Boot Ferron OS in a VM

Install the [build dependencies](os/ferron-installer/README.md#create-an-x86_64-iso)
on an x86_64 Arch or Fedora machine. Run the script as a regular user.
Fedora packaging uses a privileged Podman container with host device access,
so use a trusted build machine, image and profile.

```sh
./scripts/build-welcome-iso.sh
```

In virt-manager, open the ISO from `~/Ferron-ISO/`. Assign **2 CPUs** and
**4 GiB RAM**. Add a blank virtual disk to preview partition layouts. Choose UEFI with Secure Boot disabled
for GRUB or BIOS for Syslinux. Enable Virtio 3D and Spice OpenGL to test
the Ferron compositor. Software-only VMs use Cage.

[OS source and troubleshooting](os/README.md) · [Illustrated setup guide](https://jeganxthan.github.io/Ferron/docs/ferron-os)

## The desktop

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/settings.png" alt="Ferron Settings wallpaper page over the desktop" width="920">
</p>
<p align="center"><sub>Ferron Settings is built with CPUI. The Wallpaper page manages the current background and saved wallpapers.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/rustyfiles.png" alt="Ferron Files open beside Ferron Desktop & Dock settings on the Ferron desktop" width="920">
</p>
<p align="center"><sub>Ferron Files alongside Desktop & Dock settings, showing the file manager as part of the Ferron desktop.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/dock.png" alt="Ferron application dock with pinned apps and running-app indicators" width="920">
</p>
<p align="center"><sub>The dock keeps pinned applications available and marks apps with open windows.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/fullpagewithdockandsettings.png" alt="Ferron Desktop & Dock settings open above the dock" width="920">
</p>
<p align="center"><sub>Desktop & Dock settings let you choose pinned apps and adjust dock behavior while the dock remains visible.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/widgets.png" alt="Ferron desktop with Calendar and Weather widgets, the notification center, and the Widgets settings page" width="920">
</p>
<p align="center"><sub>Calendar and Weather widgets can be placed on the desktop or in the notification center. The Widgets settings page previews each widget and lets you choose where it appears.</sub></p>

<p align="center">
  <img src="docs/ferron-docs/public/screenshots/lockscreen.png" alt="Ferron lock screen showing the clock and PIN or password prompt" width="920">
</p>
<p align="center"><sub>The lock screen presents the current time and an authentication prompt, with fingerprint unlock available when configured.</sub></p>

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
| Wallpaper | ~4.5 MB | Wallpaper component process |
| Launcher | 16 MB | Starts when opened; not kept running in the background |
| Top bar, dock, notification center, and widgets | 30 MB combined | Approximate combined footprint of the persistent shell surfaces, notification center, and widgets |

These are approximate process-memory observations from a running session, not
guaranteed limits or the total memory use of a Ferron session. Usage varies
with the build, machine, display, widgets, and runtime state. The optional CPU
and RAM meters are drawn by the shell and read `/proc/stat` and `/proc/meminfo`
directly, so they add no separate process; the top-bar RAM meter reports
system-wide memory use, not Ferron's process footprint. Ferron remains in
active development; interfaces and resource use may change.

## How rendering works

Ferron's shell uses a CPU canvas shared from `ferron-ui` to draw the bar,
launcher, menus, and control panels. It sends those pixels to the Wayland
compositor in shared-memory buffers. The compositor owns the surfaces and
combines them with application windows and the desktop background. On a
GPU-backed renderer, final composition and compositor effects can use the GPU;
the exact rendering backend depends on the system.

```text
input and desktop state
          │
          ▼
Ferron shell ── CPU draws text, icons, shapes, borders, and translucent tint
          │
          ▼
Wayland ARGB8888 shared-memory surface + background-effect region
          │
          ▼
Ferron compositor ── composes surfaces and blurs the requested backdrop
          │
          ▼
       display
```

### Why the compositor does the blur

The shell draws a translucent tint and registers the panel's bounds as a
background-effect region through Wayland's background-effect protocol. Ferron
converts the region from physical canvas pixels to Wayland logical coordinates.
The compositor then applies the blur to the scene behind that surface as part
of its own composition.

Keeping blur in the compositor avoids copying desktop pixels into each shell
process and avoids maintaining a separate blur pipeline for every panel or
popup. Rounded panels are approximated with narrow rectangular bands because
Wayland regions are rectangular; this keeps blur from spilling outside rounded
corners. If the compositor or protocol is unavailable, the shell still draws
its tint and border, but the backdrop blur is omitted.

### From geometry to pixels

For logical output dimensions \(L_w \times L_h\) and display scale \(s\), the
canvas uses physical pixel dimensions:

$$
P_w = \lfloor L_w s + 0.5 \rfloor, \qquad
P_h = \lfloor L_h s + 0.5 \rfloor
$$

The shell rasterizes into 32-bit premultiplied ARGB pixels. Rounded rectangles
use a signed-distance function. At each pixel center
\(p=(x+0.5,y+0.5)\), let \(c\) be the rectangle center, \(b\) its half-size,
and \(r\) its corner radius:

$$
q = |p-c|-(b-r)
$$

$$
d = \|\max(q,0)\|_2 + \min(\max(q_x,q_y),0)-r
$$

The distance gives a one-pixel antialiased edge coverage:

$$
\alpha_{\text{coverage}} = \min(1,\max(0,0.5-d))
$$

Coverage scales the shape's alpha, avoiding a separate multisample buffer.
Premultiplied source-over blending combines each new pixel with the existing
canvas:

$$
A_o = A_s + A_d(1-A_s), \qquad
C_o = C_s + C_d(1-A_s)
$$

Here \(C_s\) and \(C_d\) already include their alpha. This keeps transparent
icons, antialiased edges, glass tints, and text consistent where layers overlap.

### CPU and GPU responsibilities

The current `ferron-shell` surfaces are rasterized on the CPU; they are not
rendered by GPUI. The compositor receives the finished surface buffers and
handles desktop composition and any supported background effects. GPUI is
present in a separate GPU-oriented layer-shell path in the repository, not as
the renderer for these current shell surfaces. Keeping these paths distinct
avoids attributing compositor blur to the shell canvas or GPUI.

### Keeping memory and work bounded

- **Compact pixel buffers:** one ARGB8888 surface needs \(4P_wP_h\) bytes.
  At 1920 × 1200, that is 9,216,000 bytes (about 8.79 MiB); at 3840 × 2160,
  about 31.64 MiB. These are single-buffer costs, not total process or desktop
  memory usage.
- **Reusable Wayland pools:** shell surfaces keep their shared-memory
  `SlotPool` and grow it when a larger buffer is needed instead of rebuilding
  it for every draw.
- **Event-driven redraws:** surface state is marked dirty by changes. When the
  rendered pixels, dimensions, and blur regions are unchanged, Ferron skips
  the Wayland buffer attach and commit. It still draws and hashes the buffer,
  so this avoids redundant surface updates rather than the CPU raster work.
- **Cached raster assets:** SVG assets are rendered on demand and cached by
  asset and output size.
- **Bounded media artwork:** artwork is limited to 8 MiB and 4096 × 4096
  source dimensions, then resized to the small buffer used by the shell.
- **Background launcher search:** applications are indexed for the launcher
  session and matched by Nucleo on a worker pool capped at four threads, so
  matching does not block the Wayland event loop.
- **On-demand weather updates:** the Weather widget fetches its forecast on a
  short-lived worker thread and drops the network runtime after each refresh,
  so there is no resident weather service.
- **Optional top-bar meters:** CPU and RAM readings are sampled directly from
  `/proc` inside the shell process, and their history meters are discarded
  when removed from the top bar.

These are implementation choices, not a claim that the entire desktop uses a
fixed amount of RAM. Total memory also depends on display size, open
applications, compositor backend, and enabled services.

## Other desktop components

- **Compositor:** Rust and Smithay manage windows, inputs, outputs, and Wayland
  surface composition.
- **Settings:** a separate native application built with CPUI, including
  appearance, wallpaper, Wi-Fi, display, notification, and credential pages.
- **Launcher:** a separate process that starts on demand; close it to end the
  launcher process.
- **Widgets:** Calendar and Weather cards can appear on the desktop, in the
  notification center, or both. Desktop widgets can be dragged to a new
  position, and the position is remembered. Weather shows conditions in °C
  from Open-Meteo and sends the configured city only while weather widgets are
  enabled.
- **Top bar add-ons:** optional CPU and RAM usage meters can be added from
  Settings → Top Bar. They are part of the shell process; the RAM meter shows
  system-wide memory use rather than Ferron's own process memory.
- **Authentication and notifications:** desktop notification banners are
  handled by Ferron's notification component. On supported PAM/fingerprint
  setups, a graphical fingerprint prompt can accompany sudo authentication.
  The terminal remains the place to inspect the command and use password
  authentication.

## Install Ferron Desktop

Use a test machine or separate account while the session is in development.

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

Most of Ferron's application crates live in the root Cargo workspace. The
settings application and the compositor are separate Cargo projects, so
`--workspace` commands at the root skip them.

```sh
cargo check --workspace
cargo test --workspace
cargo build --workspace
cargo build --manifest-path crates/ferron-settings/Cargo.toml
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
| [`os/`](os/README.md) | Ferron OS live image and CPUI installer preview |
| [`docs/ferron-docs`](docs/ferron-docs/) | Ferron documentation website |

See the [documentation](https://jeganxthan.github.io/Ferron/) and
[`CONTRIBUTING.md`](CONTRIBUTING.md). The root workspace is Apache-2.0;
the standalone compositor has its own GPL-3.0-or-later license.

## Support Ferron

If you like Ferron, consider supporting its ongoing
development and maintenance.

[![GitHub Sponsors](https://img.shields.io/badge/GitHub-Sponsor-ea4aaa?style=for-the-badge&logo=githubsponsors)](https://github.com/sponsors/jeganxthan)

[![Buy Me a Coffee](https://img.shields.io/badge/Buy_Me_a_Coffee-Support-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/jegan4044x)
