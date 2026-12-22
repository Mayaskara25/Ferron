use cpui::{
    Ui,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
    },
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1 as Manager,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1 as Effect,
};

#[derive(Default)]
pub struct WindowBlur(Option<usize>);
impl WindowBlur {
    pub fn install(&mut self, ui: &Ui<'_>) {
        let (Ok(window), Ok(display)) = (ui.window_handle(), ui.display_handle()) else {
            return;
        };
        let (RawWindowHandle::Wayland(window), RawDisplayHandle::Wayland(display)) =
            (window.as_raw(), display.as_raw())
        else {
            return;
        };
        let key = window.surface.as_ptr() as usize;
        if self.0 == Some(key) {
            return;
        }
        self.0 = Some(key);
        // The native handles are borrowed for this frame only. Drop the guest
        // backend before returning to CPUI, which owns the display and surface.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        // SAFETY: winit supplied the wl_surface for this same live display.
        let Ok(id) =
            (unsafe { ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()) })
        else {
            return;
        };
        let Ok(surface) = WlSurface::from_id(&conn, id) else {
            return;
        };
        let Ok((globals, queue)) = registry_queue_init::<Self>(&conn) else {
            return;
        };
        let qh = queue.handle();
        let Ok(manager) = globals.bind::<Manager, _, _>(&qh, 1..=1, ()) else {
            return;
        };
        let Ok(compositor) = globals.bind::<WlCompositor, _, _>(&qh, 1..=1, ()) else {
            return;
        };
        let region = compositor.create_region(&qh, ());
        // The compositor clips the region on resize. The effect is attached
        // once and applied by CPUI's next surface commit.
        region.add(0, 0, 65535, 65535);
        let effect = manager.get_background_effect(&surface, &qh, ());
        effect.set_blur_region(Some(&region));
        region.destroy();
        manager.destroy();
        let _ = conn.flush();
    }
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WindowBlur {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(WindowBlur: ignore Manager);
delegate_noop!(WindowBlur: ignore Effect);
delegate_noop!(WindowBlur: ignore WlCompositor);
delegate_noop!(WindowBlur: ignore WlRegion);
