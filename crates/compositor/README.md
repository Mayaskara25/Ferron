<p align="center">
  <img src="../ferron-themes/assets/icons/ferron.png" width="112" alt="Ferron icon">
</p>

<h1 align="center">Ferron compositor</h1>

<p align="center">
  A scrollable-tiling Wayland compositor and the compositor component of Ferron.
</p>

<p align="center">
  <a href="https://github.com/jeganxthan/Ferron">Repository</a> ·
  <a href="https://github.com/jeganxthan/Ferron/discussions">Discussions</a> ·
  <a href="../../README.md">Ferron overview</a>
</p>

Ferron organizes windows in horizontal columns and workspaces vertically.
Columns can be navigated without resizing neighboring windows, and each
monitor maintains its own layout. The compositor is developed alongside the
Ferron shell, settings application, and shared services; see the repository
README for the broader desktop architecture and screenshots.

The compositor is maintained in a separate Cargo workspace. It uses Smithay
and retains upstream attribution and source-history references in the code.
Its license is GPL-3.0-or-later; see this workspace's `Cargo.toml` and license
headers for details.

## Build

From the repository root:

```sh
cargo build --release --manifest-path crates/compositor/Cargo.toml
cargo test --manifest-path crates/compositor/Cargo.toml
```

Or, from this directory:

```sh
cargo build --release
cargo test
```

The build requires the native development libraries used by Smithay and its
enabled Wayland, DRM, input, and rendering backends. If Cargo reports a missing
system library, install the corresponding development package for your Linux
distribution.

The compositor reads its configuration from
`$XDG_CONFIG_HOME/ferron/config.kdl` (or `~/.config/ferron/config.kdl` when
`XDG_CONFIG_HOME` is unset). The repository includes a starter configuration
at [`resources/default-config.kdl`](resources/default-config.kdl).

## Contributing

See the repository's [contribution guide](../../CONTRIBUTING.md). Please keep
compositor changes within this workspace and run the relevant checks from the
compositor directory.
