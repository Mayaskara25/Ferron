# Ferron Files Wayland patch

This is the Linux platform crate from [rf-gpui at daa1368](https://github.com/gelenmedya/rf-gpui/tree/daa1368912dd9d7d5db97aeeb258a6f3fcca5f16/crates/gpui_platform_linux).
Its Apache 2.0 license is included. Only the Ferron Files workspace overrides this dependency.

The standalone manifest resolves the upstream workspace dependencies at the same revision.
The upstream test icon lives alongside its test here. Ferron adds a Wayland drag icon in
`src/linux/wayland/drag_icon.rs`, registered in `wayland.rs` and owned by the outgoing drag
in `client.rs`. The icon uses no file contents. URI transfer and drop action negotiation
remain in the upstream backend.

When updating rf-gpui, check whether the upstream client now supplies an icon before
rebasing this patch. Test dragging a local folder, multiple files and a long Unicode
filename into another Wayland app, cancelling with Escape and completing a drop.
