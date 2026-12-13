use std::sync::Mutex;

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
};
use smithay::wayland::compositor::with_states;
use smithay::wayland::{Dispatch2, GlobalDispatch2};
use wayland_protocols_plasma::appmenu::server::{
    org_kde_kwin_appmenu::{self, OrgKdeKwinAppmenu},
    org_kde_kwin_appmenu_manager::{self, OrgKdeKwinAppmenuManager},
};

const VERSION: u32 = 2;

#[derive(Default)]
struct SurfaceAppMenuState(Mutex<Option<(String, String)>>);

/// Returns `(service_name, object_path)` registered via `org_kde_kwin_appmenu` for `surface`, if any.
pub fn app_menu_for_surface(surface: &WlSurface) -> Option<(String, String)> {
    with_states(surface, |states| {
        states
            .data_map
            .get::<SurfaceAppMenuState>()
            .and_then(|s| s.0.lock().unwrap().clone())
    })
}

pub struct AppMenuManagerState {}

pub struct AppMenuManagerGlobalData {
    filter: Box<dyn for<'c> Fn(&'c Client) -> bool + Send + Sync>,
}

pub struct AppMenuManagerData;

pub struct AppMenuData {
    surface: WlSurface,
}

pub trait AppMenuHandler {
    fn appmenu_changed(&mut self, surface: &WlSurface);
}

impl AppMenuManagerState {
    pub fn new<D, F>(display: &DisplayHandle, filter: F) -> Self
    where
        D: GlobalDispatch<OrgKdeKwinAppmenuManager, AppMenuManagerGlobalData>,
        D: Dispatch<OrgKdeKwinAppmenuManager, AppMenuManagerData>,
        D: Dispatch<OrgKdeKwinAppmenu, AppMenuData>,
        D: AppMenuHandler,
        D: 'static,
        F: for<'c> Fn(&'c Client) -> bool + Send + Sync + 'static,
    {
        let global_data = AppMenuManagerGlobalData {
            filter: Box::new(filter),
        };
        display.create_global::<D, OrgKdeKwinAppmenuManager, _>(VERSION, global_data);
        Self {}
    }
}

impl<D> GlobalDispatch2<OrgKdeKwinAppmenuManager, D> for AppMenuManagerGlobalData
where
    D: Dispatch<OrgKdeKwinAppmenuManager, AppMenuManagerData>,
    D: Dispatch<OrgKdeKwinAppmenu, AppMenuData>,
    D: AppMenuHandler,
{
    fn bind(
        &self,
        _state: &mut D,
        _handle: &DisplayHandle,
        _client: &Client,
        manager: New<OrgKdeKwinAppmenuManager>,
        data_init: &mut DataInit<'_, D>,
    ) {
        data_init.init(manager, AppMenuManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        (self.filter)(client)
    }
}

impl<D> Dispatch2<OrgKdeKwinAppmenuManager, D> for AppMenuManagerData
where
    D: Dispatch<OrgKdeKwinAppmenu, AppMenuData>,
    D: AppMenuHandler,
{
    fn request(
        &self,
        _state: &mut D,
        _client: &Client,
        _resource: &OrgKdeKwinAppmenuManager,
        request: <OrgKdeKwinAppmenuManager as Resource>::Request,
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, D>,
    ) {
        match request {
            org_kde_kwin_appmenu_manager::Request::Create { id, surface } => {
                data_init.init(id, AppMenuData { surface });
            }
            org_kde_kwin_appmenu_manager::Request::Release => (),
            _ => (),
        }
    }
}

impl<D> Dispatch2<OrgKdeKwinAppmenu, D> for AppMenuData
where
    D: AppMenuHandler,
{
    fn request(
        &self,
        state: &mut D,
        _client: &Client,
        _resource: &OrgKdeKwinAppmenu,
        request: <OrgKdeKwinAppmenu as Resource>::Request,
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, D>,
    ) {
        match request {
            org_kde_kwin_appmenu::Request::SetAddress {
                service_name,
                object_path,
            } => {
                with_states(&self.surface, |states| {
                    let entry = states
                        .data_map
                        .get_or_insert(SurfaceAppMenuState::default);
                    *entry.0.lock().unwrap() = Some((service_name, object_path));
                });
                state.appmenu_changed(&self.surface);
            }
            org_kde_kwin_appmenu::Request::Release => {
                with_states(&self.surface, |states| {
                    if let Some(entry) = states.data_map.get::<SurfaceAppMenuState>() {
                        *entry.0.lock().unwrap() = None;
                    }
                });
                state.appmenu_changed(&self.surface);
            }
            _ => (),
        }
    }
}
