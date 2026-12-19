<table align="center" border="0" cellpadding="12" cellspacing="0">
  <tr>
    <td align="center" bgcolor="#111318">
      <img src="crates/aether-themes/assets/icons/aether.png" width="104" alt="Aether icon">
    </td>
  </tr>
</table>

<h1 align="center">Aether</h1>

<p align="center">
  A Rust-based Wayland desktop combining scrollable tiling, a custom shell,
  and compositor-backed glass effects.
</p>

<p align="center">
  Rust · Wayland · Smithay · GPUI · session D-Bus
</p>

## Overview

Aether is an experimental Linux desktop project. It brings together a
scrollable-tiling Wayland compositor and the desktop pieces around it: a shell,
a launcher, settings, shared system services, and a consistent theme.

The shell keeps its controls lightweight: Rust rasterizes UI into Wayland
shared-memory buffers, while the compositor handles final surface composition
and, when supported, background blur. The result is a deliberate CPU/GPU
division rather than a second full-screen renderer inside every panel.

<p align="center">
  <img src="docs/aether-docs/public/screenshots/desktop-screenshot.png" alt="Aether desktop with a terminal window open" width="900">
</p>

> **Project status:** Aether is under active development. Capabilities and
> setup details can change; performance and memory figures below describe
> rendering costs, not measured whole-system benchmarks.

## How the rendering works

The main shell surfaces are not rendered by GPUI. `aether-shell` uses the
shared `aether-ui` CPU canvas to draw the top bar, launcher, menus, and control
panels. The compositor owns the Wayland surfaces and composes them with the
rest of the desktop. On a GPU-backed compositor renderer, that final composition
and the compositor's background effect use the GPU.

```text
input and desktop state
          │
          ▼
Rust shell ── CPU rasterizes text, icons, shapes, and translucent tint
          │
          ▼
Wayland ARGB8888 shared-memory surface + blur-region request
          │
          ▼
Aether compositor ── surface composition + background blur when available
          │
          ▼
       display
```

### Why ask the compositor to blur?

The shell draws a translucent tint and registers the rounded panel's bounds
as a background-effect region. It converts the panel's physical-pixel
coordinates to Wayland's logical coordinates and sends the region through the
Wayland background-effect protocol. The compositor can then blur the scene
behind that surface as part of its own composition.

This avoids copying the desktop background into the shell and avoids
implementing a second blur pipeline in every popup. The canvas approximates
rounded blur regions using narrow rectangular bands because Wayland regions
are rectangular. If the compositor does not expose the background-effect
protocol, Aether still draws its tint and border; the blur itself is simply
unavailable.

### Rasterizing geometry into pixels

The canvas maps geometry to the physical output resolution. For logical
dimensions $L_w \times L_h$ and scale factor $s$:

$$
P_w = \operatorname{round}(L_w s), \qquad
P_h = \operatorname{round}(L_h s)
$$

Each output pixel is a 32-bit premultiplied ARGB value. Rounded rectangles
are rasterized with a signed-distance function. The sample position is the
pixel center, $p=(x+0.5,y+0.5)$. For rectangle center $c$, half-size
$b=(b_x,b_y)$, and corner radius $r$:

$$
q = |p-c|-(b-r)
$$
d = \|\max(q,0)\|_2 + \min(\max(q_x,q_y),0)-r

The distance \(d\) is converted to one-pixel edge coverage:

$$
\alpha_{\text{coverage}} = \operatorname{clamp}(0.5-d,\;0,\;1)
$$

That coverage scales the shape's alpha, smoothing edges without a separate
multisample buffer. The resulting premultiplied source pixel is composited
over the existing destination using source-over blending:

$$
A_o = A_s + A_d(1-A_s), \qquad
C_o = C_s + C_d(1-A_s)
$$

Here \(C_s\) and \(C_d\) are already multiplied by their alpha values. This
keeps transparent icons, antialiased edges, glass tints, and text consistent
when layers overlap.

### The GPUI boundary

GPUI is included in the repository's root package for a separate
GPU-oriented layer-shell UI path. It is not the renderer used by the current
`aether-shell` canvas surfaces. Keeping that distinction clear matters:
GPUI's rendering path and the compositor's background-blur protocol are
different parts of the system. The current shell sends pixels and effect
regions to the compositor; it does not ask GPUI to blur the desktop.

## Keeping memory and work bounded

The shell's optimizations focus on reusing pixel storage and avoiding work
that does not change what is visible:

- **A compact surface format.** A tightly packed ARGB8888 surface uses
  $4P_wP_h$ bytes. For example, one 1920 × 1200 buffer is 9,216,000 bytes
  (about 8.79 MiB); one 3840 × 2160 buffer is about 31.64 MiB. These are
  framebuffer costs only, not Aether's total memory use.
- **Reusable shared-memory pools.** Shell surfaces keep their Wayland
  `SlotPool` and grow it when a larger buffer is needed instead of rebuilding
  the pool on every draw.
- **Dirty-driven drawing.** Input and service events mark surfaces dirty.
  Unchanged UI is not continuously repainted by an animation loop.
- **No-op frame suppression.** The shell hashes the rendered pixels and
  surface dimensions. If both the pixel output and blur-region set are
  unchanged, it skips the buffer attach and commit. Computing the hash still
  reads the buffer; this saves redundant Wayland work rather than the hash
  itself.
- **Raster asset caches.** SVGs and application icons are resolved and
  rasterized on demand, then cached at the sizes the UI uses.
- **Bounded artwork.** Media artwork is limited to 8 MiB and dimensions up to
  4096 × 4096 before being resized to a 128 × 128 premultiplied buffer.
- **Background launcher search.** The application index is loaded once per
  launcher session; Nucleo searches it on a worker pool capped at four threads
  so matching does not block the Wayland event loop.

These are implementation choices, not a claim that the entire desktop uses a
fixed amount of RAM. Total memory depends on output sizes, open applications,
the compositor renderer, and enabled services.

## Desktop features

- **Scrollable-tiling compositor:** navigate windows horizontally without
  shrinking existing columns.
- **Aether shell:** a translucent top bar, application global menus, and
  compact system-control panels.
- **Launcher:** open with <kbd>Super</kbd>+<kbd>Space</kbd>; search applications
  by name, executable, keywords, or categories. Exact and prefix matches are
  combined with Nucleo fuzzy matching and locally persisted usage signals.
  Arrow keys move through results and <kbd>Enter</kbd> launches the selection.
- **Appearance and wallpaper:** theme selection shared across the shell and
  settings application, plus wallpaper controls.
- **System integrations:** application discovery, networking, battery status,
  media controls, audio, and brightness, where the corresponding service and
  hardware are available.

<p align="center">
  <img src="docs/aether-docs/public/screenshots/btop-aether-shell-screenshot.png" alt="Aether shell with btop in a terminal" width="900">
</p>

<p align="center">
  <img src="docs/aether-docs/public/screenshots/launcher.png" alt="Aether launcher showing ranked application results" width="760">
</p>

<p align="center">
  <img src="docs/aether-docs/public/screenshots/global-menu.png" alt="Application global-menu entries in the Aether top bar" width="900">
</p>

<p align="center">
  <img src="docs/aether-docs/public/screenshots/launcherOpened.png" alt="A browser window open under the Aether shell" width="900">
</p>

## Project structure

| Path | Responsibility |
| --- | --- |
| [`crates/compositor`](crates/compositor/) | Standalone Smithay-based Wayland compositor workspace |
| [`crates/aether-shell`](crates/aether-shell/) | Wayland shell surfaces, drawing, menus, controls, and launcher |
| [`crates/aether-settings`](crates/aether-settings/) | Desktop settings application |
| [`crates/aether-services`](crates/aether-services/) | Session D-Bus services and system integrations |
| [`crates/aether-ui`](crates/aether-ui/) | CPU canvas, typography, glass styling, and shared UI primitives |
| [`crates/aether-themes`](crates/aether-themes/) | Theme definitions, icons, wallpaper, and typography assets |
| [`docs/aether-docs`](docs/aether-docs/) | Documentation website and screenshots |

The root Cargo workspace contains the Aether applications and shared crates.
The compositor has its own Cargo workspace and is intentionally excluded from
root-workspace commands.

## Build and run

Requirements include Linux with a Wayland session, Rust with edition 2024
support, and a session D-Bus. Optional integrations require their system
backends; for example, NetworkManager for Wi-Fi, PipeWire/WirePlumber and
`wpctl` for audio, `brightnessctl` for backlight controls, and `qrencode` for
Wi-Fi QR codes. The compositor and GPUI may need additional native development
libraries; consult their project documentation if a build reports missing
system packages.

From the repository root, build and test the application workspace:

```sh
cargo check --workspace
cargo test --workspace
cargo build --workspace
```

Build the compositor separately:

```sh
cargo build --manifest-path crates/compositor/Cargo.toml
```

To run the applications from source inside an Aether Wayland session, start
the services daemon and shell in separate terminals:

```sh
cargo run -p aether-services
cargo run -p aether-shell
```

Run settings separately when needed:

```sh
cargo run -p aether-settings
```

The shell requires the Wayland and compositor IPC environment supplied by the
session. The services daemon uses the session D-Bus and should be running for
features that depend on application discovery or system-service integrations.

## Contributing and license

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for development and pull-request
guidance. The root workspace is licensed under Apache-2.0; see
[`LICENSE`](LICENSE). The standalone compositor retains its own licensing
details in [`crates/compositor`](crates/compositor/).
