use gpui::Window;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
    },
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1 as Manager,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1 as Effect,
};

#[derive(Default)]
pub struct WindowBlur(Option<usize>);

impl WindowBlur {
    pub fn install(&mut self, window: &Window) {
        let (Ok(window_handle), Ok(display_handle)) = (
            HasWindowHandle::window_handle(window),
            HasDisplayHandle::display_handle(window),
        ) else {
            return;
        };
        let (RawWindowHandle::Wayland(window_handle), RawDisplayHandle::Wayland(display_handle)) =
            (window_handle.as_raw(), display_handle.as_raw())
        else {
            return;
        };
        let key = window_handle.surface.as_ptr() as usize;
        if self.0 == Some(key) {
            return;
        }
        self.0 = Some(key);
        let backend = unsafe { Backend::from_foreign_display(display_handle.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let Ok(id) = (unsafe {
            ObjectId::from_ptr(WlSurface::interface(), window_handle.surface.as_ptr().cast())
        }) else {
            return;
        };
        let Ok(surface) = WlSurface::from_id(&connection, id) else {
            return;
        };
        let Ok((globals, queue)) = registry_queue_init::<Self>(&connection) else {
            return;
        };
        let handle = queue.handle();
        let Ok(manager) = globals.bind::<Manager, _, _>(&handle, 1..=1, ()) else {
            return;
        };
        let Ok(compositor) = globals.bind::<WlCompositor, _, _>(&handle, 1..=1, ()) else {
            return;
        };
        let region = compositor.create_region(&handle, ());
        region.add(0, 0, 65535, 65535);
        let effect = manager.get_background_effect(&surface, &handle, ());
        effect.set_blur_region(Some(&region));
        region.destroy();
        manager.destroy();
        if let Err(error) = connection.flush() {
            log::debug!("Wayland background blur request could not be flushed: {error}");
            return;
        }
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
