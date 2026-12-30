use std::collections::HashMap;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};

use calloop::EventLoop;
use calloop::{Interest, Mode, PostAction, generic::Generic};
use calloop_wayland_source::WaylandSource;
use ferron_themes::{ThemeKind, WallpaperConfig};
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader};
use inotify::{Inotify, WatchMask};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_shm, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

struct WallpaperSurface {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    frac_scale: Option<WpFractionalScaleV1>,
    w: i32,
    h: i32,
    scale: f64,
    configured: bool,
    dirty: bool,
}

struct WallpaperApp {
    splash: Option<std::time::Instant>,
    conn: Connection,
    qh: QueueHandle<Self>,
    registry: RegistryState,
    compositor: CompositorState,
    outputs: OutputState,
    shm: Shm,
    layer_shell: LayerShell,
    viewporter: Option<WpViewporter>,
    frac_mgr: Option<WpFractionalScaleManagerV1>,
    surfaces: HashMap<u32, WallpaperSurface>,
    next_id: u32,
    wallpaper_path: Option<PathBuf>,
    theme: ThemeKind,
}

impl WallpaperApp {
    fn remove_surface(&mut self, id: u32) {
        if let Some(surface) = self.surfaces.remove(&id) {
            if let Some(fs) = surface.frac_scale {
                fs.destroy();
            }
            if let Some(vp) = surface.viewport {
                vp.destroy();
            }
        }
    }

    fn sync_outputs(&mut self) {
        let current_outputs: Vec<wl_output::WlOutput> = self.outputs.outputs().collect();

        let to_remove: Vec<u32> = self
            .surfaces
            .iter()
            .filter(|(_, s)| !current_outputs.iter().any(|o| o.id() == s.output.id()))
            .map(|(id, _)| *id)
            .collect();
        for id in to_remove {
            self.remove_surface(id);
        }

        for output in current_outputs {
            if self.surfaces.values().any(|s| s.output.id() == output.id()) {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;

            let wl_surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                wl_surface,
                if self.splash.is_some() {
                    Layer::Overlay
                } else {
                    Layer::Background
                },
                Some(if self.splash.is_some() {
                    "ferron-splash"
                } else {
                    "ferron-wallpaper"
                }),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();

            let surf = layer.wl_surface();
            let viewport = self
                .viewporter
                .as_ref()
                .map(|vp| vp.get_viewport(surf, &self.qh, ()));
            let frac_scale = self
                .frac_mgr
                .as_ref()
                .map(|fm| fm.get_fractional_scale(surf, &self.qh, id));

            self.surfaces.insert(
                id,
                WallpaperSurface {
                    output,
                    layer,
                    viewport,
                    frac_scale,
                    w: 0,
                    h: 0,
                    scale: 1.0,
                    configured: false,
                    dirty: false,
                },
            );
        }
    }

    fn mark_all_dirty(&mut self) {
        for surface in self.surfaces.values_mut() {
            if surface.configured {
                surface.dirty = true;
            }
        }
    }

    fn flush_all(&mut self) {
        let dirty_ids: Vec<u32> = self
            .surfaces
            .iter()
            .filter(|(_, s)| s.dirty && s.configured && s.w > 0 && s.h > 0)
            .map(|(id, _)| *id)
            .collect();

        if !dirty_ids.is_empty() {
            // Decode once per redraw batch and drop immediately so multi-megapixel images aren't retained in RAM.
            let decoded = self
                .wallpaper_path
                .as_deref()
                .filter(|_| self.splash.is_none())
                .and_then(load_wallpaper_image);
            for id in dirty_ids {
                self.draw_surface(id, decoded.as_ref());
            }
        }

        let _ = self.conn.flush();
    }

    fn draw_surface(&mut self, id: u32, image: Option<&DynamicImage>) {
        let Some(mut surface) = self.surfaces.remove(&id) else {
            return;
        };

        let Some((pw, ph, stride, need)) =
            compute_physical_buffer(surface.w, surface.h, surface.scale)
        else {
            self.surfaces.insert(id, surface);
            return;
        };

        // wl_buffer keeps the compositor side alive after commit. A static
        // wallpaper needs no persistent client mapping or reusable back buffer.
        let Ok(mut pool) = SlotPool::new(need, &self.shm) else {
            self.surfaces.insert(id, surface);
            return;
        };

        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, stride, wl_shm::Format::Argb8888)
        else {
            self.surfaces.insert(id, surface);
            return;
        };

        let buf = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr() as *mut u32, bytes.len() / 4)
        };
        if let Some(start) = self.splash {
            draw_splash(
                buf,
                pw as usize,
                ph as usize,
                surface.scale as f32,
                start.elapsed().as_secs_f32(),
            );
        } else {
            render_into_argb(buf, pw, ph, image, self.theme);
        }

        let wl_surface = surface.layer.wl_surface();
        if let Some(vp) = &surface.viewport {
            vp.set_destination(surface.w.max(1), surface.h.max(1));
        } else {
            wl_surface.set_buffer_scale(surface.scale.round().max(1.0) as i32);
        }
        wl_surface.damage_buffer(0, 0, pw, ph);
        match buffer.attach_to(wl_surface) {
            Ok(()) => {
                surface.layer.commit();
                surface.dirty = false;
            }
            Err(err) => {
                eprintln!("Ferron wallpaper: failed to attach buffer: {err}");
            }
        }

        self.surfaces.insert(id, surface);
    }
}

/// Runs the native Wayland `Layer::Background` wallpaper event loop.
pub fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init::<WallpaperApp>(&conn)?;
    let qh = event_queue.handle();

    let registry = RegistryState::new(&globals);
    let compositor = CompositorState::bind(&globals, &qh)?;
    let outputs = OutputState::new(&globals, &qh);
    let shm = Shm::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let frac_mgr = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();

    // Watch the parent before the initial read. Atomic settings saves replace
    // the file inode, so a watch on settings.toml itself would be lost.
    let path = ferron_themes::settings_path()?;
    let parent = path.parent().ok_or("Missing settings directory")?;
    std::fs::create_dir_all(parent)?;
    let mut changes = Inotify::init()?;
    changes.watches().add(
        parent,
        WatchMask::MOVED_TO | WatchMask::CLOSE_WRITE | WatchMask::DELETE | WatchMask::MOVED_FROM,
    )?;
    let fd = changes.as_fd().try_clone_to_owned()?;
    let wallpaper_path = WallpaperConfig::load_saved().ok().and_then(|c| c.current);
    let theme = ThemeKind::load_saved().unwrap_or_default();

    let mut app = WallpaperApp {
        splash: (std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--splash")))
            .then(std::time::Instant::now),
        conn: conn.clone(),
        qh,
        registry,
        compositor,
        outputs,
        shm,
        layer_shell,
        viewporter,
        frac_mgr,
        surfaces: HashMap::new(),
        next_id: 1,
        wallpaper_path,
        theme,
    };

    app.sync_outputs();

    let mut event_loop: EventLoop<WallpaperApp> = EventLoop::try_new()?;
    let loop_handle = event_loop.handle();

    WaylandSource::new(conn, event_queue).insert(loop_handle.clone())?;

    loop_handle
        .insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            move |_, _, app| {
                let mut bytes = [0u8; 4096];
                let changed = changes.read_events(&mut bytes)?.any(|e| {
                    e.name == path.file_name() || e.mask.contains(inotify::EventMask::Q_OVERFLOW)
                });
                if !changed {
                    return Ok(PostAction::Continue);
                }
                if let Ok(config) = WallpaperConfig::load_saved() {
                    if config.current != app.wallpaper_path {
                        app.wallpaper_path = config.current;
                        app.mark_all_dirty();
                    }
                }
                if let Ok(theme) = ThemeKind::load_saved() {
                    if theme != app.theme {
                        app.theme = theme;
                        if app.wallpaper_path.is_none() {
                            app.mark_all_dirty();
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|err| err.error)?;

    if let Some(start) = app.splash {
        use std::time::Duration;
        while start.elapsed() < Duration::from_millis(1800) {
            let frame = std::time::Instant::now();
            app.mark_all_dirty();
            app.flush_all();
            while let Some(wait) = Duration::from_millis(40).checked_sub(frame.elapsed()) {
                event_loop.dispatch(Some(wait), &mut app)?;
            }
        }
        return Ok(());
    }

    loop {
        app.flush_all();
        event_loop.dispatch(None, &mut app)?;
    }
}

/// Computes `(crop_x, crop_y, crop_w, crop_h)` inside `src_w × src_h` to center-crop
/// with `cover` semantics for a target `dst_w × dst_h` viewport.
pub fn cover_crop_rect(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32, u32, u32) {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (0, 0, src_w, src_h);
    }

    let src_ratio = src_w as f64 / src_h as f64;
    let dst_ratio = dst_w as f64 / dst_h as f64;

    if src_ratio > dst_ratio {
        let crop_w = ((src_h as f64 * dst_ratio).round() as u32).clamp(1, src_w);
        let crop_x = (src_w - crop_w) / 2;
        (crop_x, 0, crop_w, src_h)
    } else {
        let crop_h = ((src_w as f64 / dst_ratio).round() as u32).clamp(1, src_h);
        let crop_y = (src_h - crop_h) / 2;
        (0, crop_y, src_w, crop_h)
    }
}

/// Renders `image` (or a subtle theme fallback color when `None`) directly into an opaque
/// ARGB8888 `wl_shm` buffer using bilinear cover sampling without intermediate image copies.
/// A shorter buffer renders just the top rows using the full output crop.
pub fn render_into_argb(
    buf: &mut [u32],
    dst_w: i32,
    dst_h: i32,
    image: Option<&DynamicImage>,
    theme: ThemeKind,
) {
    let w = dst_w.max(0) as u32;
    let h = dst_h.max(0) as u32;
    if w == 0 || h == 0 {
        return;
    }

    let Some(img) = image else {
        buf.fill(fallback_color(theme));
        return;
    };

    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        buf.fill(fallback_color(theme));
        return;
    }

    let (cx, cy, cw, ch) = cover_crop_rect(src_w, src_h, w, h);
    let max_x = src_w.saturating_sub(1);
    let max_y = src_h.saturating_sub(1);
    let sx_scale = cw as f64 / w as f64;
    let sy_scale = ch as f64 / h as f64;

    let h = (buf.len() / w as usize).min(h as usize) as u32;
    if let Some(rgb) = img.as_rgb8() {
        let raw = rgb.as_raw();
        let stride = src_w as usize * 3;
        sample_bilinear(
            buf, w, h, cx, cy, sx_scale, sy_scale, max_x, max_y, raw, stride, 3,
        );
    } else if let Some(rgba) = img.as_rgba8() {
        let raw = rgba.as_raw();
        let stride = src_w as usize * 4;
        sample_bilinear(
            buf, w, h, cx, cy, sx_scale, sy_scale, max_x, max_y, raw, stride, 4,
        );
    } else {
        let rgb = img.to_rgb8();
        let raw = rgb.as_raw();
        let stride = src_w as usize * 3;
        sample_bilinear(
            buf, w, h, cx, cy, sx_scale, sy_scale, max_x, max_y, raw, stride, 3,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_bilinear(
    buf: &mut [u32],
    w: u32,
    h: u32,
    cx: u32,
    cy: u32,
    sx_scale: f64,
    sy_scale: f64,
    max_x: u32,
    max_y: u32,
    raw: &[u8],
    stride: usize,
    bpp: usize,
) {
    for y in 0..h {
        let sy = (cy as f64 + (y as f64 + 0.5) * sy_scale - 0.5).clamp(0.0, max_y as f64);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(max_y);
        let fy = (sy - y0 as f64) as f32;
        let ify = 1.0 - fy;
        let row0 = y0 as usize * stride;
        let row1 = y1 as usize * stride;
        let dst_row = y as usize * w as usize;

        for x in 0..w {
            let sx = (cx as f64 + (x as f64 + 0.5) * sx_scale - 0.5).clamp(0.0, max_x as f64);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(max_x);
            let fx = (sx - x0 as f64) as f32;
            let ifx = 1.0 - fx;

            let i00 = row0 + x0 as usize * bpp;
            let i10 = row0 + x1 as usize * bpp;
            let i01 = row1 + x0 as usize * bpp;
            let i11 = row1 + x1 as usize * bpp;

            let w00 = ifx * ify;
            let w10 = fx * ify;
            let w01 = ifx * fy;
            let w11 = fx * fy;

            let r = (raw[i00] as f32 * w00
                + raw[i10] as f32 * w10
                + raw[i01] as f32 * w01
                + raw[i11] as f32 * w11)
                .round() as u8;
            let g = (raw[i00 + 1] as f32 * w00
                + raw[i10 + 1] as f32 * w10
                + raw[i01 + 1] as f32 * w01
                + raw[i11 + 1] as f32 * w11)
                .round() as u8;
            let b = (raw[i00 + 2] as f32 * w00
                + raw[i10 + 2] as f32 * w10
                + raw[i01 + 2] as f32 * w01
                + raw[i11 + 2] as f32 * w11)
                .round() as u8;

            buf[dst_row + x as usize] = rgba_to_argb_opaque(r, g, b);
        }
    }
}

#[inline]
pub fn rgba_to_argb_opaque(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn fallback_color(theme: ThemeKind) -> u32 {
    match theme {
        ThemeKind::Black => 0xFF18_1A_20,
        ThemeKind::White => 0xFFE5_E9_F0,
    }
}

const MAX_WALLPAPER_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
const MAX_WALLPAPER_DIMENSION: u32 = 16384;

fn wallpaper_image_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_WALLPAPER_ALLOC_BYTES);
    limits.max_image_width = Some(MAX_WALLPAPER_DIMENSION);
    limits.max_image_height = Some(MAX_WALLPAPER_DIMENSION);
    limits
}

fn compute_physical_buffer(w: i32, h: i32, scale: f64) -> Option<(i32, i32, i32, usize)> {
    if w <= 0 || h <= 0 || !scale.is_finite() {
        return None;
    }
    let scale = scale.max(1.0);
    let pw_f = ((w as f64) * scale).round().max(1.0);
    let ph_f = ((h as f64) * scale).round().max(1.0);
    if !pw_f.is_finite() || !ph_f.is_finite() || pw_f > i32::MAX as f64 || ph_f > i32::MAX as f64 {
        return None;
    }
    let pw = pw_f as i32;
    let ph = ph_f as i32;
    let stride = pw.checked_mul(4)?;
    let need = usize::try_from(pw)
        .ok()?
        .checked_mul(usize::try_from(ph).ok()?)?
        .checked_mul(4)?;
    Some((pw, ph, stride, need))
}

pub fn load_wallpaper_image(path: &Path) -> Option<DynamicImage> {
    let result = (|| -> image::ImageResult<DynamicImage> {
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        reader.limits(wallpaper_image_limits());
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut img = DynamicImage::from_decoder(decoder)?;
        img.apply_orientation(orientation);
        Ok(img)
    })();
    match result {
        Ok(img) => Some(img),
        Err(error) => {
            eprintln!(
                "Ferron wallpaper: failed to load {}: {error}",
                path.display()
            );
            None
        }
    }
}

impl CompositorHandler for WallpaperApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        wl_surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let factor = new_factor.max(1);
        let scale = factor as f64;
        if let Some(surface) = self
            .surfaces
            .values_mut()
            .find(|s| s.layer.wl_surface() == wl_surface)
        {
            if surface.frac_scale.is_none() && (surface.scale - scale).abs() > 1e-4 {
                surface.scale = scale;
                if surface.viewport.is_none() {
                    surface.layer.wl_surface().set_buffer_scale(factor);
                }
                surface.dirty = true;
            }
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for WallpaperApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
    }
}

impl LayerShellHandler for WallpaperApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(id) = self
            .surfaces
            .iter()
            .find(|(_, s)| &s.layer == layer)
            .map(|(id, _)| *id)
        {
            self.remove_surface(id);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(surface) = self.surfaces.values_mut().find(|s| &s.layer == layer) {
            let (w, h) = configure.new_size;
            let new_w = if w > 0 { w as i32 } else { surface.w };
            let new_h = if h > 0 { h as i32 } else { surface.h };
            let changed = !surface.configured || new_w != surface.w || new_h != surface.h;
            surface.w = new_w;
            surface.h = new_h;
            surface.configured = true;
            if changed {
                surface.dirty = true;
            }
        }
    }
}

impl ShmHandler for WallpaperApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WallpaperApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

impl Dispatch<WpViewporter, ()> for WallpaperApp {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for WallpaperApp {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for WallpaperApp {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, u32> for WallpaperApp {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let s = (scale as f64) / 120.0;
            if let Some(surface) = app.surfaces.get_mut(id) {
                if (surface.scale - s).abs() > 1e-4 {
                    surface.scale = s;
                    surface.dirty = true;
                }
            }
        }
    }
}

delegate_compositor!(WallpaperApp);
delegate_output!(WallpaperApp);
delegate_layer!(WallpaperApp);
delegate_shm!(WallpaperApp);
delegate_registry!(WallpaperApp);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crop_crops_width_for_wider_source() {
        let (x, y, w, h) = cover_crop_rect(2000, 1000, 1000, 1000);
        assert_eq!((x, y, w, h), (500, 0, 1000, 1000));
    }

    #[test]
    fn cover_crop_crops_height_for_taller_source() {
        let (x, y, w, h) = cover_crop_rect(1000, 2000, 1000, 1000);
        assert_eq!((x, y, w, h), (0, 500, 1000, 1000));
    }

    #[test]
    fn render_into_argb_fills_fallback_or_image_pixels() {
        let mut buf = vec![0u32; 4 * 4];
        render_into_argb(&mut buf, 4, 4, None, ThemeKind::Black);
        assert!(buf.iter().all(|&px| px == fallback_color(ThemeKind::Black)));

        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            2,
            2,
            image::Rgb([0x12, 0x34, 0x56]),
        ));
        render_into_argb(&mut buf, 4, 4, Some(&img), ThemeKind::Black);
        assert!(buf.iter().all(|&px| px == 0xFF12_3456));
    }

    #[test]
    fn compute_physical_buffer_scales_and_rejects_invalid_or_overflow() {
        assert_eq!(
            compute_physical_buffer(1920, 1080, 1.5),
            Some((2880, 1620, 2880 * 4, 2880 * 1620 * 4))
        );
        assert_eq!(compute_physical_buffer(0, 1080, 1.0), None);
        assert_eq!(compute_physical_buffer(1920, -1, 1.0), None);
        assert_eq!(compute_physical_buffer(1920, 1080, f64::NAN), None);
        assert_eq!(compute_physical_buffer(i32::MAX, 2, 2.0), None);
    }

    #[test]
    fn wallpaper_image_limits_are_bounded() {
        let limits = wallpaper_image_limits();
        assert_eq!(limits.max_alloc, Some(MAX_WALLPAPER_ALLOC_BYTES));
        assert_eq!(limits.max_image_width, Some(MAX_WALLPAPER_DIMENSION));
        assert_eq!(limits.max_image_height, Some(MAX_WALLPAPER_DIMENSION));
        assert!(load_wallpaper_image(Path::new("/nonexistent/ferron-wallpaper.png")).is_none());
    }
}

fn draw_splash(buf: &mut [u32], w: usize, h: usize, scale: f32, time: f32) {
    use resvg::{tiny_skia::*, usvg};
    buf.fill(0xff000000);
    let side = ((160.0 * scale) as usize).min(w).min(h);
    if side < 16 {
        return;
    }
    let mut tile = Pixmap::new(side as u32, side as u32).unwrap();
    let unit = side as f32 / 160.0;
    let logo = usvg::Tree::from_data(
        include_bytes!("../../../../ferron-themes/assets/icons/ferron.svg"),
        &Default::default(),
    )
    .unwrap();
    resvg::render(
        &logo,
        Transform::from_scale(3.0 * unit, 3.0 * unit).post_translate(44.0 * unit, 28.0 * unit),
        &mut tile.as_mut(),
    );
    let mut paint = Paint::default();
    for i in 0..12 {
        let angle = time * 5.0 + i as f32 * std::f32::consts::TAU / 12.0;
        paint.set_color_rgba8(255, 255, 255, 36 + i * 19);
        let dot = PathBuilder::from_circle(
            (80.0 + 10.0 * angle.cos()) * unit,
            (132.0 + 10.0 * angle.sin()) * unit,
            1.8 * unit,
        )
        .unwrap();
        tile.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
    }
    let fade = ((1.8 - time) * 4.0).clamp(0.0, 1.0);
    for (y, row) in tile.pixels().chunks_exact(side).enumerate() {
        let start = ((h - side) / 2 + y) * w + (w - side) / 2;
        for (pixel, src) in buf[start..start + side].iter_mut().zip(row) {
            let gray = (src.red() as f32 * fade) as u32;
            *pixel |= gray * 0x010101;
        }
    }
}

#[test]
fn splash_is_centered_on_black_and_animates() {
    let mut frame = vec![0; 320 * 200];
    draw_splash(&mut frame, 320, 200, 1.0, 0.0);
    assert_eq!(frame[0], 0xff000000);
    assert!(frame[40 * 320..120 * 320].contains(&0xffffffff));
    let first = frame.clone();
    draw_splash(&mut frame, 320, 200, 1.0, 0.3);
    assert_ne!(frame, first);
}
