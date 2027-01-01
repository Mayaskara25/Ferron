mod center;
mod desktop_files;
mod desktop_widget;
mod dock;
#[path = "dock_settings.rs"]
mod dock_settings;
mod mirror;
mod island;
pub use island::toggle as toggle_island;
mod osd;
mod theme_watch;
mod wallpaper;
mod extensions;
#[path = "../../ferron-settings/src/widget_settings.rs"]
mod widget_settings;
use crate::extension_host::Surface;
use calloop::EventLoop;
use calloop::channel::{self, Event as ChannelEvent, Sender};
use calloop_wayland_source::WaylandSource;
use dock_settings::DockSettings;
use ferron_services::services::audio::volume::{AudioBackend, AudioDevices, AudioState};
use ferron_services::services::battery::model::BatteryInfo;
use ferron_services::services::display::brightness::BrightnessBackend;
use ferron_services::services::media::model::MediaInfo;
use ferron_themes::ThemeKind;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::WaylandSurface,
    shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
        LayerSurfaceConfigure,
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::bar::components::battery;
use crate::bar::components::media::{MediaArtwork, MediaRequest, MediaUpdate};
use crate::bar::components::settings_control::{
    ControlChange, ControlRequest, ControlResult, ControlValue,
};
use crate::bar::components::wifi::{
    WifiActionRequest, WifiActionResult, WifiInfo, WifiToggleRequest, WifiToggleResult,
};
use crate::bar::components::{quick, settings, wifi_menu};
use crate::bar::global_menu::{self, GlobalMenuSnapshot, MenuItem};
use crate::bar::menu_popup::{self, PopupHit};
use crate::bar::topbar::{self, BAR_HEIGHT, HoverTarget};
use crate::bar::tray;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::{Canvas, Color, Rect, SvgCache};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
#[derive(Clone, Copy)]
enum ScaleTarget {
    Bar(u32),
    Dock(u32),
    Popup,
    Island,
}

pub struct BarSurface {
    sampled: Option<wallpaper::Size>,
    black_icons: bool,
    dock: dock::Dock,
    pub output: wl_output::WlOutput,
    pub layer: LayerSurface,
    pub viewport: Option<WpViewport>,
    pub frac_scale: Option<WpFractionalScaleV1>,
    pub fx: Option<ExtBackgroundEffectSurfaceV1>,
    pub pool: Option<SlotPool>,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
    pub configured: bool,
    pub dirty: bool,
    pub drawn_hash: u64,
    pub blur_set: Vec<Rect>,
}

pub struct MenuPopupSurface {
    pub bar_id: u32,
    pub menu_index: usize,
    anchor_x: i32,
    kind: PopupKind,
    pub submenu_path: Vec<usize>,
    pub layer: LayerSurface,
    pub viewport: Option<WpViewport>,
    pub frac_scale: Option<WpFractionalScaleV1>,
    pub fx: Option<ExtBackgroundEffectSurfaceV1>,
    pub pool: Option<SlotPool>,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
    pub density: f32,
    pub configured: bool,
    pub dirty: bool,
    pub drawn_hash: u64,
    pub blur_set: Vec<Rect>,
    pub hovered: Option<PopupHit>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PopupKind {
    System,
    Desktop,
    Center,
    GlobalMenu,
    Tray,
    Wifi,
    Battery,
    Extension(&'static str),
    RemoveExtension(&'static str),
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SliderDrag {
    Brightness,
    Volume,
}

pub struct ShellApp {
    wallpaper: std::sync::mpsc::Sender<wallpaper::Request>,
    bar_icons: SvgCache,
    center: center::Center,
    widgets: widget_settings::Widgets,
    desktop_widgets: HashMap<(u32, &'static str), desktop_widget::DesktopWidget>,
    desktop_entries: Vec<desktop_files::Entry>,
    file_layers: HashMap<u32, desktop_files::Icons>,
    selected_file: Option<(std::path::PathBuf, i32)>,
    pub conn: Connection,
    pub qh: QueueHandle<Self>,
    pub registry: RegistryState,
    pub compositor: CompositorState,
    subsurfaces: smithay_client_toolkit::subcompositor::SubcompositorState,
    pub outputs: OutputState,
    pub seats: SeatState,
    pub shm: Shm,
    pub layer_shell: LayerShell,
    pub viewporter: Option<WpViewporter>,
    pub frac_mgr: Option<WpFractionalScaleManagerV1>,
    pub fx_mgr: Option<ExtBackgroundEffectManagerV1>,
    pub bars: HashMap<u32, BarSurface>,
    pub popup: Option<MenuPopupSurface>,
    osd: Option<osd::Overlay>,
    island: Option<island::Island>,
    island_ai: island::Ai,
    pub next_id: u32,
    pub fonts: Fonts,
    pub svgs: SvgCache,
    pub battery: Option<BatteryInfo>,
    pub wifi: Option<WifiInfo>,
    ethernet: bool,
    wifi_toggle_tx: tokio::sync::mpsc::UnboundedSender<WifiToggleRequest>,
    wifi_action_tx: tokio::sync::mpsc::UnboundedSender<WifiActionRequest>,
    wifi_toggle_generation: u64,
    wifi_enabled_override: Option<bool>,
    wifi_menu: wifi_menu::WifiMenuState,
    quick: quick::Controls,
    pub menu: GlobalMenuSnapshot,
    dock_apps: dock::Apps,
    extensions: crate::extension_host::Host,
    extension_tick: u32,
    status_items: Vec<crate::bar::preferences::Item>,
    show_app_menu: bool,
    ai: crate::dynamic_island::Placement,
    dock_settings: DockSettings,
    tray: Vec<tray::Item>,
    tray_tx: tray::Tx,
    pub theme: ThemeKind,
    pub bar_hovered: HoverTarget,
    pub pointer: Option<wl_pointer::WlPointer>,
    pub keyboard: Option<wl_keyboard::WlKeyboard>,
    brightness_percent: Option<u8>,
    audio_state: Option<AudioState>,
    audio_devices: Option<AudioDevices>,
    audio_picker_open: bool,
    pub media_info: Option<MediaInfo>,
    media_artwork: Option<MediaArtwork>,
    media_control_tx: tokio::sync::mpsc::UnboundedSender<MediaRequest>,
    control_tx: tokio::sync::mpsc::UnboundedSender<ControlRequest>,
    control_generation: u64,
    slider_drag: Option<SliderDrag>,
}

impl ShellApp {
    fn sync_outputs(&mut self) {
        let current_outputs: Vec<wl_output::WlOutput> = self.outputs.outputs().collect();

        // Remove bars for destroyed outputs.
        let to_remove: Vec<u32> = self
            .bars
            .iter()
            .filter(|(_, b)| !current_outputs.iter().any(|o| o.id() == b.output.id()))
            .map(|(id, _)| *id)
            .collect();
        for id in to_remove {
            if self.popup.as_ref().is_some_and(|p| p.bar_id == id) {
                self.close_popup();
            }
            self.desktop_widgets.retain(|(output, _), _| *output != id);
            self.file_layers.remove(&id);
            let _ = self.wallpaper.send(wallpaper::Request::Remove(id));
            if let Some(b) = self.bars.remove(&id) {
                if let Some(fx) = b.fx {
                    fx.destroy();
                }
                if let Some(fs) = b.frac_scale {
                    fs.destroy();
                }
                if let Some(vp) = b.viewport {
                    vp.destroy();
                }
            }
        }

        // Create bars for newly appeared outputs.
        for output in current_outputs {
            if self.bars.values().any(|b| b.output.id() == output.id()) {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;

            let wl_surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                wl_surface,
                Layer::Top,
                Some("ferron-shell"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, BAR_HEIGHT);
            layer.set_exclusive_zone(BAR_HEIGHT as i32);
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
                .map(|fm| fm.get_fractional_scale(surf, &self.qh, ScaleTarget::Bar(id)));
            let fx = self
                .fx_mgr
                .as_ref()
                .map(|mgr| mgr.get_background_effect(surf, &self.qh, ()));
            let initial_output_width = self
                .outputs
                .info(&output)
                .and_then(|info| info.logical_size)
                .map(|(w, _)| w)
                .unwrap_or(0);
            let dock = dock::Dock::new(
                self,
                &output,
                id,
                self.dock_settings.clone(),
                initial_output_width,
                self.dock_apps.entry_count(),
            );

            self.bars.insert(
                id,
                BarSurface {
                    sampled: None,
                    black_icons: false,
                    dock,
                    output,
                    layer,
                    viewport,
                    frac_scale,
                    fx,
                    pool: None,
                    w: 0,
                    h: BAR_HEIGHT as i32,
                    scale: 1.0,
                    configured: false,
                    dirty: false,
                    drawn_hash: 0,
                    blur_set: Vec::new(),
                },
            );
        }
    }

    fn mark_all_dirty(&mut self) {
        for bar in self.bars.values_mut() {
            if bar.configured {
                bar.dirty = true;
            }
        }
        if let Some(popup) = self.popup.as_mut() {
            if popup.configured {
                popup.dirty = true;
            }
        }
    }

    fn flush_all(&mut self) {
        let ids: Vec<u32> = self
            .bars
            .iter()
            .filter(|(_, b)| b.dirty && b.configured && b.w > 0 && b.h > 0)
            .map(|(id, _)| *id)
            .collect();

        for id in ids {
            self.draw_bar(id);
        }
        if self
            .popup
            .as_ref()
            .is_some_and(|p| p.dirty && p.configured && p.w > 0 && p.h > 0)
        {
            self.draw_popup();
        }
        let _ = self.conn.flush();
    }

    fn open_or_switch_popup(&mut self, bar_id: u32, menu_index: usize) {
        let Some(top_menu) = self.menu.menus.get(menu_index) else {
            return;
        };
        let items = top_menu.items.clone();
        let (natural_width, natural_height) =
            menu_popup::logical_size(&mut self.fonts, &items, false, 1.0);

        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let output = bar.output.clone();
        let output_height = bar.h;
        let bar_pw = ((bar.w as f64) * bar.scale).round().max(1.0) as i32;
        let bar_ph = ((bar.h as f64) * bar.scale).round().max(1.0) as i32;
        let density = self
            .outputs
            .info(&output)
            .and_then(|info| info.logical_size)
            .map(|(width, height)| {
                menu_popup::density_to_fit(
                    natural_width,
                    natural_height,
                    (width - 8).max(1),
                    (height - output_height - 8).max(1),
                )
            })
            .unwrap_or(1.0);
        let (lw, lh) = menu_popup::logical_size(&mut self.fonts, &items, false, density);
        let anchor_x = topbar::menu_anchor_logical_x(
            bar_pw,
            bar_ph,
            &mut self.fonts,
            self.battery.as_ref(),
            &self.menu,
            menu_index,
            topbar::Layout {
                items: &self.status_items,
                ai: self.ai,
                tray_count: self.tray.len(),
                extensions: &self.extensions.bar_widths(),
                show_app_menu: self.show_app_menu,
            },
            bar.scale as f32,
        )
        .unwrap_or(12)
        .min((bar.w - lw).max(4));
        self.show_popup(
            bar_id,
            menu_index,
            PopupKind::GlobalMenu,
            (lw, lh),
            anchor_x,
            density,
        );
    }

    fn tray_press(&mut self, bar_id: u32, index: usize, button: u32, x: i32, y: i32) {
        let Some(item) = self.tray.get(index) else {
            return;
        };
        let address = item.address.clone();
        let wants_menu = button == BTN_RIGHT || (button == BTN_LEFT && item.menu_only);
        if wants_menu && !item.items.is_empty() {
            if self.popup.as_ref().is_some_and(|p| {
                p.kind == PopupKind::Tray && p.menu_index == index && p.bar_id == bar_id
            }) {
                self.close_popup();
                return;
            }
            if let Some(path) = item.menu_path.clone() {
                let _ = self
                    .tray_tx
                    .try_send((address, tray::Action::AboutToShow(path, 0)));
            }
            let bar = &self.bars[&bar_id];
            let (w, h) = menu_popup::logical_size(&mut self.fonts, &item.items, false, 1.);
            let density = self
                .outputs
                .info(&bar.output)
                .and_then(|o| o.logical_size)
                .map(|(width, height)| {
                    menu_popup::density_to_fit(w, h, width - 8, height - bar.h - 8)
                })
                .unwrap_or(1.);
            let size = menu_popup::logical_size(&mut self.fonts, &item.items, false, density);
            let anchor = (x - size.0 / 2).clamp(4, (bar.w - size.0 - 4).max(4));
            self.show_popup(bar_id, index, PopupKind::Tray, size, anchor, density);
        } else {
            // StatusNotifier uses desktop coordinates, while layer clicks are output-local.
            let (left, top) = self
                .outputs
                .info(&self.bars[&bar_id].output)
                .map(|output| output.logical_position.unwrap_or(output.location))
                .unwrap_or_default();
            let (x, y) = (x + left, y + top);
            let action = match button {
                BTN_MIDDLE => tray::Action::Secondary(x, y),
                _ if wants_menu => tray::Action::Context(x, y),
                BTN_LEFT => tray::Action::Activate(x, y),
                _ => return,
            };
            self.close_popup();
            let _ = self.tray_tx.try_send((address, action));
        }
    }

    fn open_wifi_popup(&mut self, bar_id: u32) {
        self.wifi_menu.reset();
        let (width, height) = wifi_menu::popup_size(
            self.wifi.as_ref(),
            self.wifi_enabled_override,
            &self.wifi_menu,
        );
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let anchor_x = topbar::wifi_anchor_logical_x(
            bar.w,
            bar.h,
            &mut self.fonts,
            self.battery.as_ref(),
            topbar::Layout {
                items: &self.status_items,
                ai: self.ai,
                tray_count: self.tray.len(),
                extensions: &self.extensions.bar_widths(),
                show_app_menu: self.show_app_menu,
            },
            width,
            bar.scale as f32,
        );
        self.show_popup(bar_id, 0, PopupKind::Wifi, (width, height), anchor_x, 1.0);
    }

    fn resize_wifi_popup(&mut self) {
        let Some(popup) = self.popup.as_ref() else {
            return;
        };
        if popup.kind != PopupKind::Wifi {
            return;
        }
        let bar_id = popup.bar_id;
        let (width, height) = wifi_menu::popup_size(
            self.wifi.as_ref(),
            self.wifi_enabled_override,
            &self.wifi_menu,
        );
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let anchor_x = topbar::wifi_anchor_logical_x(
            bar.w,
            bar.h,
            &mut self.fonts,
            self.battery.as_ref(),
            topbar::Layout {
                items: &self.status_items,
                ai: self.ai,
                tray_count: self.tray.len(),
                extensions: &self.extensions.bar_widths(),
                show_app_menu: self.show_app_menu,
            },
            width,
            bar.scale as f32,
        );
        if let Some(popup) = self.popup.as_mut() {
            if popup.w == width && popup.h == height && popup.anchor_x == anchor_x {
                popup.dirty = true;
                return;
            }
            popup.anchor_x = anchor_x;
            popup.w = width;
            popup.h = height;
            popup.dirty = true;
            popup.drawn_hash = 0;
            popup.layer.set_size(width as u32, height as u32);
            popup
                .layer
                .set_margin(menu_popup::top_margin_for_bar(), 0, 0, anchor_x);
            popup.layer.commit();
        }
    }

    fn toggle_wifi_power(&mut self) {
        let currently_enabled = self
            .wifi_enabled_override
            .or_else(|| self.wifi.as_ref().map(|info| info.enabled))
            .unwrap_or(false);
        let enabled = !currently_enabled;
        self.wifi_toggle_generation = self.wifi_toggle_generation.wrapping_add(1);
        self.wifi_enabled_override = Some(enabled);

        let request = WifiToggleRequest {
            generation: self.wifi_toggle_generation,
            enabled,
        };
        if self.wifi_toggle_tx.send(request).is_err() {
            self.wifi_enabled_override = None;
            eprintln!("Ferron Wi-Fi: toggle service is unavailable");
        }
        self.resize_wifi_popup();
        self.mark_all_dirty();
    }

    fn submit_wifi_password(&mut self) {
        let Some(prompt) = self.wifi_menu.prompt.as_mut() else {
            return;
        };
        if prompt.password.is_empty() {
            prompt.error = Some("Enter a password to connect.".into());
            self.mark_all_dirty();
            return;
        }
        let ssid = prompt.ssid.clone();
        let password = prompt.password.to_string();
        self.wifi_menu.prompt = None;
        self.wifi_menu.busy = Some(format!("Connecting to {ssid}…"));
        self.wifi_menu.status_message = None;
        if self
            .wifi_action_tx
            .send(WifiActionRequest::Connect {
                ssid,
                password: Some(password),
            })
            .is_err()
        {
            self.wifi_menu.busy = None;
            self.wifi_menu.status_message = Some("Wi-Fi service unavailable".into());
        }
        self.resize_wifi_popup();
        self.mark_all_dirty();
    }

    fn toggle_status_popup(&mut self, bar_id: u32, target: HoverTarget, button: u32) {
        let (kind, (width, height)) = match (target, button) {
            (HoverTarget::Extension(id), BTN_RIGHT) => {
                (PopupKind::RemoveExtension(id), extensions::REMOVE_ONLY)
            }
            (HoverTarget::Extension(id), BTN_LEFT) => {
                let size = self.popup_size(bar_id, id).unwrap_or(extensions::LOADING_SIZE);
                (PopupKind::Extension(id), size)
            }
            (HoverTarget::Battery, BTN_LEFT) => (PopupKind::Battery, battery::status_popup_size()),
            _ => return,
        };
        if self.popup.as_ref().is_some_and(|p| p.bar_id == bar_id && p.kind == kind) {
            self.close_popup();
            return;
        }
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let Some(anchor_x) = topbar::status_anchor_logical_x(
            target,
            bar.w,
            bar.h,
            &mut self.fonts,
            self.battery.as_ref(),
            topbar::Layout {
                items: &self.status_items,
                ai: self.ai,
                tray_count: self.tray.len(),
                extensions: &self.extensions.bar_widths(),
                show_app_menu: self.show_app_menu,
            },
            width,
            bar.scale as f32,
        ) else {
            return;
        };
        self.show_popup(
            bar_id,
            0,
            kind,
            (width, height),
            anchor_x,
            1.0,
        );
        if let PopupKind::Extension(id) = kind {
            self.request_popup(bar_id, id);
        }
    }

    fn open_settings_popup(&mut self, bar_id: u32) {
        self.quick.refresh();
        // Recover from a missing sink during login or a device reconnect.
        let _ = self.control_tx.send(ControlRequest {
            generation: self.control_generation,
            change: ControlChange::ReadVolume,
        });
        // Fetch audio devices on demand when the quick settings panel opens.
        let _ = self.control_tx.send(ControlRequest {
            generation: self.control_generation,
            change: ControlChange::ReadAudioDevices,
        });
        let media_available = self
            .media_info
            .as_ref()
            .is_some_and(|info| info.is_active());

        let (width, height) = settings::popup_size_with_audio(
            media_available,
            self.audio_picker_open,
            self.audio_devices.as_ref(),
        );
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let anchor_x = topbar::settings_anchor_logical_x(
            bar.w,
            bar.h,
            &mut self.fonts,
            self.battery.as_ref(),
            topbar::Layout {
                items: &self.status_items,
                ai: self.ai,
                tray_count: self.tray.len(),
                extensions: &self.extensions.bar_widths(),
                show_app_menu: self.show_app_menu,
            },
            width,
            bar.scale as f32,
        );
        self.show_popup(
            bar_id,
            0,
            PopupKind::Settings,
            (width, height),
            anchor_x,
            1.0,
        );
    }

    fn show_popup(
        &mut self,
        bar_id: u32,
        menu_index: usize,
        kind: PopupKind,
        size: (i32, i32),
        anchor_x: i32,
        density: f32,
    ) {
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let top_margin = if kind == PopupKind::Desktop {
            self.selected_file.as_ref().map_or(0, |(_, top)| *top)
        } else if matches!(kind, PopupKind::Battery | PopupKind::Extension(_) | PopupKind::RemoveExtension(_)) {
            battery::status_popup_top_margin()
        } else {
            menu_popup::top_margin_for_bar()
        };
        let bar_output = bar.output.clone();
        let bar_scale = bar.scale;
        let (width, height) = size;

        if self
            .popup
            .as_ref()
            .is_some_and(|p| p.kind == PopupKind::Center)
        {
            self.close_popup();
        }
        if let Some(popup) = self.popup.as_mut() {
            if popup.bar_id == bar_id {
                popup.menu_index = menu_index;
                popup.anchor_x = anchor_x;
                popup.kind = kind;
                popup.submenu_path.clear();
                popup.hovered = None;
                popup.w = width;
                popup.h = height;
                popup.density = density;
                popup.dirty = true;
                popup.drawn_hash = 0;
                popup.layer.set_size(width as u32, height as u32);
                popup.layer.set_margin(top_margin, 0, 0, anchor_x);
                popup.layer.commit();
                self.mark_all_dirty();
                return;
            }
        }

        self.close_popup();

        let wl_surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Top,
            Some("ferron-shell-menu"),
            Some(&bar_output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(width as u32, height as u32);
        layer.set_margin(top_margin, 0, 0, anchor_x);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer.commit();

        let surf = layer.wl_surface();
        let viewport = self
            .viewporter
            .as_ref()
            .map(|vp| vp.get_viewport(surf, &self.qh, ()));
        let frac_scale = self
            .frac_mgr
            .as_ref()
            .map(|fm| fm.get_fractional_scale(surf, &self.qh, ScaleTarget::Popup));
        let fx = self
            .fx_mgr
            .as_ref()
            .map(|mgr| mgr.get_background_effect(surf, &self.qh, ()));

        self.popup = Some(MenuPopupSurface {
            anchor_x,
            bar_id,
            menu_index,
            kind,
            submenu_path: Vec::new(),
            layer,
            viewport,
            frac_scale,
            fx,
            pool: None,
            w: width,
            h: height,
            scale: bar_scale,
            density,
            configured: false,
            dirty: true,
            drawn_hash: 0,
            blur_set: Vec::new(),
            hovered: None,
        });
        self.mark_all_dirty();
    }

    fn resize_popup_for_current_items(&mut self) {
        let Some(popup) = self.popup.as_ref() else {
            return;
        };
        if !matches!(
            popup.kind,
            PopupKind::GlobalMenu | PopupKind::Tray | PopupKind::System | PopupKind::Desktop
        ) {
            return;
        }
        let has_back = !popup.submenu_path.is_empty();
        let items = active_popup_items(&self.menu, &self.tray, popup).to_vec();
        let Some(bar) = self.bars.get(&popup.bar_id) else {
            return;
        };
        let (width, height) = menu_popup::logical_size(&mut self.fonts, &items, has_back, 1.);
        let density = self
            .outputs
            .info(&bar.output)
            .and_then(|o| o.logical_size)
            .map(|(w, h)| menu_popup::density_to_fit(width, height, w - 8, h - bar.h - 8))
            .unwrap_or(popup.density);
        let (lw, lh) = menu_popup::logical_size(&mut self.fonts, &items, has_back, density);
        if let Some(popup) = self.popup.as_mut() {
            let left = popup.anchor_x.min((bar.w - lw - 4).max(4));
            popup
                .layer
                .set_margin(menu_popup::top_margin_for_bar(), 0, 0, left);
            popup.density = density;
            popup.w = lw;
            popup.h = lh;
            popup.hovered = None;
            popup.dirty = true;
            popup.drawn_hash = 0;
            popup.layer.set_size(lw as u32, lh as u32);
            popup.layer.commit();
        }
    }

    fn resize_settings_popup_for_media(&mut self) {
        let Some(popup) = self.popup.as_ref() else {
            return;
        };
        if popup.kind != PopupKind::Settings || self.quick.state.record_options {
            return;
        }

        let media_available = self
            .media_info
            .as_ref()
            .is_some_and(|info| info.is_active());
        let (width, height) = settings::popup_size_with_audio(
            media_available,
            self.audio_picker_open,
            self.audio_devices.as_ref(),
        );
        if popup.w == width && popup.h == height {
            return;
        }

        if let Some(popup) = self.popup.as_mut() {
            popup.w = width;
            popup.h = height;
            popup.dirty = true;
            popup.drawn_hash = 0;
            popup.layer.set_size(width as u32, height as u32);
            popup.layer.commit();
        }
    }

    fn close_popup(&mut self) {
        if let Some(p) = self.popup.take() {
            if p.kind == PopupKind::Center {
                ferron_notifications::set_center_open(false);
                self.center = center::Center::default();
            }
            if p.kind == PopupKind::Settings {
                self.quick.state.record_options = false;
                self.audio_picker_open = false;
            }
            if p.kind == PopupKind::Wifi {
                self.wifi_menu.reset();
            }
            if let Some(fx) = p.fx {
                fx.destroy();
            }
            if let Some(fs) = p.frac_scale {
                fs.destroy();
            }
            if let Some(vp) = p.viewport {
                vp.destroy();
            }
            self.mark_all_dirty();
        }
    }

    fn set_slider_value(&mut self, drag: SliderDrag, percent: u8) {
        let change = match drag {
            SliderDrag::Brightness => {
                if self.brightness_percent == Some(percent) {
                    return;
                }
                self.brightness_percent = Some(percent);
                ControlChange::Brightness(percent)
            }
            SliderDrag::Volume => {
                let Some(state) = self.audio_state.as_mut() else {
                    return;
                };
                if state.volume_percent == percent {
                    return;
                }
                state.volume_percent = percent;
                ControlChange::Volume(percent)
            }
        };

        self.control_generation = self.control_generation.wrapping_add(1);
        if self
            .control_tx
            .send(ControlRequest {
                generation: self.control_generation,
                change,
            })
            .is_err()
        {
            eprintln!("Ferron Settings: slider control service is unavailable");
        }
        self.mark_all_dirty();
    }

    fn draw_bar(&mut self, id: u32) {
        let Some(mut bar) = self.bars.remove(&id) else {
            return;
        };
        bar.dirty = false;

        let scale = bar.scale.max(1.0);
        if let Some(popup) = self
            .popup
            .as_mut()
            .filter(|p| p.bar_id == id && matches!(p.kind, PopupKind::Battery | PopupKind::Extension(_) | PopupKind::RemoveExtension(_)))
        {
            let target = match popup.kind {
                PopupKind::Extension(id) | PopupKind::RemoveExtension(id) => HoverTarget::Extension(id),
                _ => HoverTarget::Battery,
            };
            match topbar::status_anchor_logical_x(
                target,
                bar.w,
                bar.h,
                &mut self.fonts,
                self.battery.as_ref(),
                topbar::Layout {
                    items: &self.status_items,
                    ai: self.ai,
                    tray_count: self.tray.len(),
                    extensions: &self.extensions.bar_widths(),
                    show_app_menu: self.show_app_menu,
                },
                popup.w,
                scale as f32,
            ) {
                Some(x) if x != popup.anchor_x => {
                    popup.anchor_x = x;
                    popup
                        .layer
                        .set_margin(battery::status_popup_top_margin(), 0, 0, x);
                    popup.layer.commit();
                }
                None => self.close_popup(),
                _ => {}
            }
        }
        let pw = ((bar.w as f64) * scale).round().max(1.0) as i32;
        let ph = ((bar.h as f64) * scale).round().max(1.0) as i32;
        if let Some((_, height)) = self.outputs.info(&bar.output).and_then(|o| o.logical_size) {
            let height = (height as f64 * scale).round() as i32;
            let size = wallpaper::Size { width: pw, height, rows: ph };
            if height >= ph && bar.sampled != Some(size) {
                bar.sampled = Some(size);
                let _ = self.wallpaper.send(wallpaper::Request::Resize(id, size));
            }
        }
        let need = (pw * ph * 4) as usize;

        if bar.pool.as_ref().is_none_or(|p| p.len() < need) {
            bar.pool = SlotPool::new(need * 2, &self.shm).ok();
        }
        let Some(pool) = bar.pool.as_mut() else {
            self.bars.insert(id, bar);
            return;
        };

        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
        else {
            self.bars.insert(id, bar);
            return;
        };

        let buf = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr() as *mut u32, bytes.len() / 4)
        };

        let open_menu =
            self.popup
                .as_ref()
                .filter(|p| p.bar_id == id)
                .map_or(HoverTarget::None, |p| match p.kind {
                    PopupKind::System => HoverTarget::Logo,
                    PopupKind::Extension(id) | PopupKind::RemoveExtension(id) => HoverTarget::Extension(id),
                    PopupKind::GlobalMenu => HoverTarget::Menu(p.menu_index),
                    _ => HoverTarget::None,
                });

        let blur_rects = {
            let frames: Vec<_> = self
                .status_items
                .iter()
                .filter_map(|item| {
                    let crate::bar::preferences::Item::Extension(id) = *item else {
                        return None;
                    };
                    let frame = self.extensions.frame(id, Surface::Bar, scale as f32)?;
                    Some((id, &**frame))
                })
                .collect();
            let mut cv = Canvas::with_scale(buf, pw, ph, scale as f32);
            cv.clear(Color::TRANSPARENT);
            topbar::draw(
                &mut cv,
                &mut self.fonts,
                &mut self.bar_icons,
                &mut self.svgs,
                self.wifi.as_ref(),
                self.ethernet,
                self.battery.as_ref(),
                &self.menu,
                &self.tray,
                &self.status_items,
                &frames,
                self.ai,
                self.show_app_menu,
                open_menu,
                scale as f32,
                self.bar_hovered,
                self.quick.state.recording,
                bar.black_icons,
                self.theme,
            );
            std::mem::take(&mut cv.blur_rects)
        };

        let hash = frame_hash(buf, [bar.w, bar.h, pw, ph]);
        if hash != 0 && hash == bar.drawn_hash && blur_rects == bar.blur_set {
            drop(buffer);
            self.bars.insert(id, bar);
            return;
        }
        bar.drawn_hash = hash;

        let surf = bar.layer.wl_surface();
        if let Some(vp) = &bar.viewport {
            vp.set_destination(bar.w.max(1), bar.h.max(1));
        }
        if blur_rects != bar.blur_set {
            if let Some(fx) = &bar.fx {
                if blur_rects.is_empty() {
                    fx.set_blur_region(None);
                } else if let Ok(region) = Region::new(&self.compositor) {
                    for r in &blur_rects {
                        region.add(r.x, r.y, r.w, r.h);
                    }
                    fx.set_blur_region(Some(region.wl_region()));
                }
            }
            bar.blur_set = blur_rects;
        }

        surf.damage_buffer(0, 0, pw, ph);
        if let Err(err) = buffer.attach_to(surf) {
            eprintln!("ferron-shell: failed to attach bar buffer: {err}");
        }
        bar.layer.commit();

        self.bars.insert(id, bar);
    }

    fn popup_backdrop(&self) -> ferron_ui::GlassBackdrop {
        if self.menu.focused_window_id.is_some() || self.dock_apps.has_visible_window() {
            ferron_ui::GlassBackdrop::Window
        } else {
            ferron_ui::GlassBackdrop::Desktop
        }
    }

    fn draw_popup(&mut self) {
        let Some(mut popup) = self.popup.take() else {
            return;
        };
        popup.dirty = false;

        let scale = popup.scale.max(1.0);
        let pw = ((popup.w as f64) * scale).round().max(1.0) as i32;
        let ph = ((popup.h as f64) * scale).round().max(1.0) as i32;
        let need = (pw * ph * 4) as usize;

        if popup.pool.as_ref().is_none_or(|p| p.len() < need) {
            popup.pool = SlotPool::new(need * 2, &self.shm).ok();
        }
        let Some(pool) = popup.pool.as_mut() else {
            self.popup = Some(popup);
            return;
        };

        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
        else {
            self.popup = Some(popup);
            return;
        };

        let buf = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr() as *mut u32, bytes.len() / 4)
        };

        let backdrop = self.popup_backdrop();
        let blur_rects = {
            let mut cv = Canvas::with_scale(buf, pw, ph, scale as f32);
            cv.set_glass_backdrop(backdrop);
            cv.clear(Color::TRANSPARENT);
            match popup.kind {
                PopupKind::Center => self.center.draw(&mut cv, &mut self.fonts, self.theme),
                PopupKind::Wifi => {
                    wifi_menu::draw_popup(
                        &mut cv,
                        &mut self.fonts,
                        &mut self.svgs,
                        self.theme,
                        self.wifi.as_ref(),
                        self.wifi_enabled_override,
                        &mut self.wifi_menu,
                        scale as f32,
                    );
                }
                PopupKind::Extension(id) => {
                    if let Some(frame) = self.extensions.frame(id, Surface::Popup, scale as f32) {
                        frame.draw(&mut cv, 0, 0);
                    }
                }
                PopupKind::RemoveExtension(_) => {
                    extensions::draw_remove(&mut cv, &mut self.fonts, self.theme,
                        scale as f32, popup.hovered.is_some());
                }
                PopupKind::Battery => battery::draw_status(
                    &mut cv,
                    &mut self.fonts,
                    self.battery.as_ref(),
                    scale as f32,
                    self.theme,
                    popup.hovered.is_some(),
                ),
                PopupKind::Settings => {
                    settings::draw_popup_with_audio(
                        &mut cv,
                        &mut self.fonts,
                        &mut self.svgs,
                        self.theme,
                        self.wifi.as_ref(),
                        self.wifi_enabled_override,
                        self.brightness_percent,
                        self.audio_state.as_ref(),
                        self.audio_devices.as_ref(),
                        self.audio_picker_open,
                        self.media_info.as_ref(),
                        self.media_artwork.as_ref(),
                        self.quick.state,
                        scale as f32,
                    );
                }
                PopupKind::GlobalMenu
                | PopupKind::Tray
                | PopupKind::System
                | PopupKind::Desktop => {
                    let has_back = !popup.submenu_path.is_empty();
                    let items = active_popup_items(&self.menu, &self.tray, &popup);
                    menu_popup::draw(
                        &mut cv,
                        &mut self.svgs,
                        &mut self.fonts,
                        items,
                        has_back,
                        popup.hovered,
                        scale as f32,
                        popup.density,
                        self.theme,
                    );
                }
            }
            std::mem::take(&mut cv.blur_rects)
        };

        let hash = frame_hash(buf, [popup.w, popup.h, pw, ph]);
        if hash != 0 && hash == popup.drawn_hash && blur_rects == popup.blur_set {
            drop(buffer);
            self.popup = Some(popup);
            return;
        }
        popup.drawn_hash = hash;

        let surf = popup.layer.wl_surface();
        if popup.kind == PopupKind::Center {
            if let Ok(region) = Region::new(&self.compositor) {
                region.add(
                    0,
                    0,
                    popup.w,
                    if self.center.scrollable() {
                        popup.h
                    } else {
                        50
                    },
                );
                for r in &blur_rects {
                    region.add(r.x, r.y, r.w, r.h);
                }
                surf.set_input_region(Some(region.wl_region()));
            }
        }
        if let Some(vp) = &popup.viewport {
            vp.set_destination(popup.w.max(1), popup.h.max(1));
        }
        if blur_rects != popup.blur_set {
            if let Some(fx) = &popup.fx {
                if blur_rects.is_empty() {
                    fx.set_blur_region(None);
                } else if let Ok(region) = Region::new(&self.compositor) {
                    for r in &blur_rects {
                        region.add(r.x, r.y, r.w, r.h);
                    }
                    fx.set_blur_region(Some(region.wl_region()));
                }
            }
            popup.blur_set = blur_rects;
        }

        surf.damage_buffer(0, 0, pw, ph);
        if let Err(err) = buffer.attach_to(surf) {
            eprintln!("ferron-shell: failed to attach popup buffer: {err}");
        }
        popup.layer.commit();

        self.popup = Some(popup);
    }
}

fn active_popup_items<'a>(
    menu: &'a GlobalMenuSnapshot,
    tray: &'a [tray::Item],
    popup: &MenuPopupSurface,
) -> &'a [MenuItem] {
    let mut cur = match popup.kind {
        PopupKind::System => Some(global_menu::SYSTEM_MENU.as_slice()),
        PopupKind::Desktop => Some(desktop_files::MENU.as_slice()),
        PopupKind::Tray => tray.get(popup.menu_index).map(|i| i.items.as_slice()),
        _ => menu.menus.get(popup.menu_index).map(|m| m.items.as_slice()),
    }
    .unwrap_or_default();
    for &idx in &popup.submenu_path {
        let Some(item) = cur.get(idx) else {
            return &[];
        };
        cur = item.children.as_slice();
    }
    cur
}

fn should_preserve_popup_menu(popup_open: bool, focused_window_id: Option<u64>) -> bool {
    popup_open && focused_window_id.is_none()
}

fn frame_hash(buf: &[u32], dims: [i32; 4]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    dims.hash(&mut h);
    for &px in buf {
        px.hash(&mut h);
    }
    h.finish()
}

pub fn run(
    battery_rx: channel::Channel<Option<BatteryInfo>>,
    menu_rx: channel::Channel<Option<GlobalMenuSnapshot>>,
    windows_rx: channel::Channel<global_menu::Windows>,
    tray_rx: channel::Channel<Vec<tray::Item>>,
    tray_tx: tray::Tx,
    wifi_rx: channel::Channel<Option<WifiInfo>>,
    ethernet_rx: channel::Channel<bool>,
    wifi_toggle_tx: tokio::sync::mpsc::UnboundedSender<WifiToggleRequest>,
    wifi_toggle_result_rx: channel::Channel<WifiToggleResult>,
    wifi_action_tx: tokio::sync::mpsc::UnboundedSender<WifiActionRequest>,
    wifi_action_result_rx: channel::Channel<WifiActionResult>,
    bluetooth_tx: tokio::sync::mpsc::UnboundedSender<quick::BluetoothCommand>,
    bluetooth_result_rx: channel::Channel<quick::BluetoothEvent>,
    control_tx: tokio::sync::mpsc::UnboundedSender<ControlRequest>,
    control_result_rx: channel::Channel<ControlResult>,
    media_rx: channel::Channel<MediaUpdate>,
    media_control_tx: tokio::sync::mpsc::UnboundedSender<MediaRequest>,
) {
    let conn = Connection::connect_to_env().expect("failed to connect to Wayland display");
    let (globals, event_queue) =
        registry_queue_init::<ShellApp>(&conn).expect("failed to initialize Wayland registry");
    let qh = event_queue.handle();

    let registry = RegistryState::new(&globals);
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor is not available");
    let outputs = OutputState::new(&globals, &qh);
    let shm = Shm::bind(&globals, &qh).expect("wl_shm is not available");
    let layer_shell =
        LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1 is not available");
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let frac_mgr = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let fx_mgr = globals
        .bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let seats = SeatState::new(&globals, &qh);
    let brightness_percent = BrightnessBackend::get().ok().map(|state| state.percent);
    let (quick_tx, quick_rx) = channel::channel();
    let dock_settings = DockSettings::load().unwrap_or_else(|error| {
        eprintln!("Ferron dock: failed to load settings: {error}");
        DockSettings::default()
    });
    let (dock_settings_tx, dock_settings_rx) = channel::channel();
    let (catalog_tx, catalog_rx) = channel::channel();
    let (status_tx, status_rx) = channel::channel();
    let (ai_tx, ai_rx) = channel::channel();
    let (reply_tx, reply_rx) = channel::channel();
    let (voice_tx, voice_rx) = channel::channel();
    let (widgets_tx, widgets_rx) = channel::channel();
    let (extension_tx, extension_rx) = channel::channel();
    let (files_tx, files_rx) = channel::channel();
    let (agent_tx, agent_rx) = channel::channel();
    let (contrast_tx, contrast_rx) = channel::channel();
    let wallpaper = wallpaper::start(contrast_tx);
    let (theme_tx, theme_rx) = channel::channel();
    let theme = ThemeKind::load_saved().expect("failed to load saved Ferron theme");
    dock::watch_settings(
        wallpaper.clone(),
        crate::agent::start(agent_tx),
        dock_settings_tx,
        catalog_tx,
        status_tx,
        ai_tx,
        widgets_tx,
        files_tx,
        theme_tx,
        theme,
    );
    let audio_state = AudioBackend::get().ok();
    let topbar_prefs = crate::bar::preferences::load().unwrap_or_default();
    let mut app = ShellApp {
        wallpaper,
        bar_icons: SvgCache::icon_masks(),
        center: center::Center::default(),
        widgets: widget_settings::Widgets::load().unwrap_or_default(),
        desktop_widgets: HashMap::new(),
        desktop_entries: Vec::new(),
        file_layers: HashMap::new(),
        selected_file: None,
        conn: conn.clone(),
        qh: qh.clone(),
        registry,
        subsurfaces: smithay_client_toolkit::subcompositor::SubcompositorState::bind(
            compositor.wl_compositor().clone(),
            &globals,
            &qh,
        )
        .expect("wl_subcompositor is not available"),
        compositor,
        outputs,
        seats,
        shm,
        layer_shell,
        viewporter,
        frac_mgr,
        fx_mgr,
        bars: HashMap::new(),
        popup: None,
        osd: None,
        island: None,
        island_ai: island::Ai::start(reply_tx, voice_tx),
        next_id: 1,
        fonts: Fonts::new(),
        svgs: SvgCache::default(),
        battery: None,
        wifi: None,
        ethernet: false,
        wifi_toggle_tx,
        wifi_action_tx,
        wifi_toggle_generation: 0,
        wifi_enabled_override: None,
        wifi_menu: wifi_menu::WifiMenuState::default(),
        quick: quick::Controls::new(quick_tx).with_bluetooth(bluetooth_tx),
        menu: GlobalMenuSnapshot::default(),
        dock_apps: dock::Apps::load(&dock_settings),
        extensions: crate::extension_host::Host::new(extension_tx),
        extension_tick: 0,
        ai: crate::dynamic_island::Placement::load(),
        status_items: topbar_prefs.items,
        show_app_menu: topbar_prefs.show_app_menu,
        dock_settings,
        tray: Vec::new(),
        tray_tx,
        theme,
        bar_hovered: HoverTarget::None,
        pointer: None,
        keyboard: None,
        media_info: None,
        media_artwork: None,
        media_control_tx,
        brightness_percent,
        audio_state,
        audio_devices: None,
        audio_picker_open: false,
        control_tx,
        control_generation: 0,
        slider_drag: None,
    };

    app.sync_outputs();

    let mut event_loop: EventLoop<ShellApp> =
        EventLoop::try_new().expect("failed to create calloop event loop");
    let loop_handle = event_loop.handle();
    osd::install(loop_handle.clone());
    island::install(&loop_handle, reply_rx, voice_rx);
    loop_handle
        .insert_source(files_rx, |event, _, app| {
            if let ChannelEvent::Msg(entries) = event {
                if app
                    .popup
                    .as_ref()
                    .is_some_and(|p| p.kind == PopupKind::Desktop)
                {
                    app.close_popup();
                }
                app.desktop_entries = entries;
                for icons in app.file_layers.values_mut() {
                    icons.dirty = true;
                }
                app.sync_files();
            }
        })
        .expect("failed to register desktop directory watcher");
    loop_handle
        .insert_source(widgets_rx, |event, _, app| {
            if let ChannelEvent::Msg(widgets) = event {
                app.widgets = widgets;
                app.sync_widget();
                app.request_extensions();
                app.mark_all_dirty();
            }
        })
        .expect("failed to register widget settings");
    use calloop::timer::{TimeoutAction, Timer};
    // Return unused pages after startup icon and application discovery settles.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    loop_handle
        .insert_source(
            Timer::from_duration(std::time::Duration::from_secs(10)),
            |_, _, _| {
                unsafe extern "C" {
                    fn malloc_trim(pad: usize) -> std::ffi::c_int;
                }
                // SAFETY: glibc accepts any pad value and synchronizes its arenas.
                unsafe {
                    malloc_trim(0);
                }
                TimeoutAction::Drop
            },
        )
        .expect("failed to register startup memory cleanup");
    let mut mirror = mirror::Mirror::default();
    let interval = std::time::Duration::from_secs(2);
    loop_handle
        .insert_source(Timer::immediate(), move |_, _, app| {
            mirror.sync(app);
            app.sync_files();
            app.request_extensions();
            TimeoutAction::ToDuration(interval)
        })
        .expect("failed to register extension timer");
    loop_handle
        .insert_source(extension_rx, |event, _, app| {
            if let ChannelEvent::Msg(event) = event {
                app.extension_event(event);
            }
        })
        .expect("failed to insert extension channel");
    loop_handle
        .insert_source(quick_rx, |event, _, app| {
            if let ChannelEvent::Msg(update) = event {
                app.quick
                    .update(update, &mut app.theme, app.menu.focused_window_id);
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert quick controls channel");

    loop_handle
        .insert_source(catalog_rx, |event, _, app| {
            if let ChannelEvent::Msg(applications) = event {
                app.dock_apps.replace_catalog(applications);
                for bar in app.bars.values_mut() {
                    bar.dock.dirty = true;
                }
            }
        })
        .expect("failed to insert application catalog channel");

    loop_handle
        .insert_source(contrast_rx, |event, _, app| {
            if let ChannelEvent::Msg((id, size, black)) = event
                && let Some(bar) = app.bars.get_mut(&id)
                && bar.sampled == Some(size)
                && bar.black_icons != black
            {
                bar.black_icons = black;
                bar.dirty = true;
            }
        })
        .expect("failed to insert wallpaper contrast channel");

    loop_handle
        .insert_source(agent_rx, |event, _, app| {
            if let ChannelEvent::Msg(active) = event {
                topbar::AGENT.store(active, std::sync::atomic::Ordering::Relaxed);
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert agent status channel");

    loop_handle
        .insert_source(ai_rx, |event, _, app| {
            if let ChannelEvent::Msg(placement) = event {
                app.ai = placement;
                app.bar_hovered = HoverTarget::None;
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert Dynamic Island channel");

    loop_handle
        .insert_source(status_rx, |event, _, app| {
            if let ChannelEvent::Msg(prefs) = event {
                app.status_items = prefs.items;
                app.show_app_menu = prefs.show_app_menu;
                app.request_extensions();
                app.bar_hovered = HoverTarget::None;
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert top bar settings channel");

    loop_handle
        .insert_source(dock_settings_rx, |event, _, app| {
            if let ChannelEvent::Msg(settings) = event {
                app.dock_settings = settings.clone();
                app.sync_files();
                app.dock_apps.set_pinned_apps(&settings.pinned_apps);
                for bar in app.bars.values_mut() {
                    bar.dock.set_settings(settings.clone());
                }
            }
        })
        .expect("failed to insert dock settings channel");

    WaylandSource::new(conn, event_queue)
        .insert(loop_handle.clone())
        .expect("failed to insert WaylandSource into calloop");

    loop_handle
        .insert_source(battery_rx, |event, _, app| {
            if let ChannelEvent::Msg(info) = event {
                app.battery = info;
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert battery channel into calloop");

    loop_handle
        .insert_source(wifi_rx, |event, _, app| {
            if let ChannelEvent::Msg(info) = event {
                app.wifi = info;
                if app
                    .wifi
                    .as_ref()
                    .is_some_and(|info| Some(info.enabled) == app.wifi_enabled_override)
                {
                    app.wifi_enabled_override = None;
                }
                app.resize_wifi_popup();
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert wifi channel into calloop");
    loop_handle
        .insert_source(ethernet_rx, |event, _, app| {
            if let ChannelEvent::Msg(ethernet) = event {
                app.ethernet = ethernet;
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert ethernet channel into calloop");
    loop_handle
        .insert_source(wifi_toggle_result_rx, |event, _, app| {
            if let ChannelEvent::Msg(result) = event {
                if result.generation != app.wifi_toggle_generation {
                    return;
                }

                match result.result {
                    Ok(()) => {
                        let info = app.wifi.get_or_insert_with(WifiInfo::default);
                        info.enabled = result.enabled;
                        if !result.enabled {
                            info.connected = None;
                            info.networks.clear();
                        }
                        app.wifi_enabled_override = Some(result.enabled);
                    }
                    Err(error) => {
                        eprintln!("Ferron Wi-Fi: failed to change power state: {error}");
                        app.wifi_enabled_override = None;
                    }
                }
                app.resize_wifi_popup();
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert Wi-Fi toggle result channel into calloop");

    loop_handle
        .insert_source(wifi_action_result_rx, |event, _, app| {
            if let ChannelEvent::Msg(result) = event {
                app.wifi_menu.busy = None;
                match result.result {
                    Ok(()) => {
                        app.wifi_menu.status_message = None;
                        if !result.connected
                            && let Some(info) = app.wifi.as_mut()
                            && info
                                .connected
                                .as_ref()
                                .is_some_and(|c| c.ssid == result.ssid)
                        {
                            info.connected = None;
                        }
                    }
                    Err(error) => {
                        eprintln!("Ferron Wi-Fi: action failed for {}: {error}", result.ssid);
                        app.wifi_menu.status_message = Some(if result.connected {
                            format!("Could not connect to {}", result.ssid)
                        } else {
                            format!("Could not disconnect {}", result.ssid)
                        });
                    }
                }
                app.resize_wifi_popup();
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert Wi-Fi action result channel into calloop");

    loop_handle
        .insert_source(bluetooth_result_rx, |event, _, app| {
            if let ChannelEvent::Msg(event) = event {
                if app.quick.apply_bluetooth_event(event) {
                    app.mark_all_dirty();
                }
            }
        })
        .expect("failed to insert Bluetooth result channel into calloop");

    loop_handle
        .insert_source(control_result_rx, |event, _, app| {
            if let ChannelEvent::Msg(result) = event {
                match result.result {
                    Ok(ControlValue::AudioDevices(devices)) => {
                        app.audio_devices = Some(devices);
                        app.resize_settings_popup_for_media();
                        app.mark_all_dirty();
                        return;
                    }
                    Ok(ControlValue::Brightness(percent)) => {
                        if result.generation != app.control_generation {
                            return;
                        }
                        app.brightness_percent = Some(percent);
                    }
                    Ok(ControlValue::Volume(state)) => {
                        if result.generation != app.control_generation {
                            return;
                        }
                        app.audio_state = Some(state);
                    }
                    Err(error) => {
                        if result.generation != app.control_generation {
                            return;
                        }
                        eprintln!("Ferron Settings: failed to update slider value: {error}");
                    }
                }
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert settings control result channel into calloop");

    loop_handle
        .insert_source(media_rx, |event, _, app| {
            if let ChannelEvent::Msg(update) = event {
                match update {
                    MediaUpdate::Info {
                        info,
                        preserve_artwork,
                    } => {
                        if !preserve_artwork {
                            app.media_artwork = None;
                        }
                        app.media_info = info;
                        app.resize_settings_popup_for_media();
                        app.mark_all_dirty();
                    }
                    MediaUpdate::Artwork {
                        artwork_url,
                        artwork,
                    } => {
                        if app
                            .media_info
                            .as_ref()
                            .is_some_and(|info| info.artwork_url == artwork_url)
                        {
                            app.media_artwork = Some(artwork);
                            app.mark_all_dirty();
                        }
                    }
                }
            }
        })
        .expect("failed to insert media channel into calloop");

    loop_handle
        .insert_source(windows_rx, |event, _, app| {
            if let ChannelEvent::Msg(windows) = event {
                app.dock_apps.update(windows);
                for bar in app.bars.values_mut() {
                    bar.dock.dirty = true;
                }
            }
        })
        .expect("dock window updates");
    loop_handle
        .insert_source(tray_rx, |event, _, app| {
            if let ChannelEvent::Msg(items) = event {
                if app.tray == items {
                    return;
                }
                let mut resize = false;
                if let Some(p) = app.popup.as_ref().filter(|p| p.kind == PopupKind::Tray) {
                    let old = app.tray.get(p.menu_index);
                    let new = items.get(p.menu_index);
                    if old.map(|i| &i.address) != new.map(|i| &i.address)
                        || new.is_none_or(|i| i.items.is_empty())
                    {
                        app.close_popup();
                    } else {
                        resize = old.map(|i| &i.items) != new.map(|i| &i.items);
                    }
                }
                app.tray = items;
                if resize {
                    app.resize_popup_for_current_items();
                }
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert tray channel");
    loop_handle
        .insert_source(menu_rx, |event, _, app| {
            if let ChannelEvent::Msg(Some(snapshot)) = event {
                if should_preserve_popup_menu(app.popup.is_some(), snapshot.focused_window_id) {
                    return;
                }
                let focus_changed = app.menu.focused_window_id != snapshot.focused_window_id;
                app.quick.state.floating = snapshot.focused_window_id.map(|_| snapshot.is_floating);
                app.menu = snapshot;
                if focus_changed {
                    app.close_popup();
                }
                app.mark_all_dirty();
            }
        })
        .expect("failed to insert global menu channel into calloop");

    loop_handle
        .insert_source(theme_rx, |event, _, app| {
            if let ChannelEvent::Msg(theme) = event {
                if app.theme != theme {
                    app.theme = theme;
                    app.mark_all_dirty();
                }
            }
        })
        .expect("failed to insert theme channel into calloop");

    loop {
        let mut timeout = app.paint_osd();
        if let Some(wait) = app.paint_island() {
            timeout = Some(timeout.map_or(wait, |current| current.min(wait)));
        }
        app.tick_center(&mut timeout);
        for bar in app.bars.values_mut() {
            if let Some(wait) = bar.dock.paint(
                &mut app.dock_apps,
                &app.shm,
                &app.compositor,
                &mut app.fonts,
                bar.w,
                bar.scale,
                app.theme,
            ) {
                timeout = Some(timeout.map_or(wait, |current| current.min(wait)));
            }
        }
        app.flush_all();
        event_loop
            .dispatch(timeout, &mut app)
            .expect("calloop dispatch failed");
    }
}

impl CompositorHandler for ShellApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(island) = self.island.as_mut()
            && island.layer.wl_surface() == surface
        {
            island.waiting = false;
        }
    }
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

impl OutputHandler for ShellApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
        self.mark_all_dirty();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.sync_outputs();
    }
}

impl LayerShellHandler for ShellApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some((&id, _)) = self
            .file_layers
            .iter()
            .find(|(_, icons)| &icons.layer == layer)
        {
            self.file_layers.remove(&id);
            return;
        }
        if let Some((&id, _)) = self.desktop_widgets.iter().find(|(_, w)| &w.layer == layer) {
            self.desktop_widgets.remove(&id);
            return;
        }
        if self.osd.as_ref().is_some_and(|o| &o.layer == layer) {
            self.osd = None;
            return;
        }
        if self.island.as_ref().is_some_and(|i| &i.layer == layer) {
            self.island = None;
            return;
        }
        if self.popup.as_ref().is_some_and(|p| &p.layer == layer) {
            self.close_popup();
            return;
        }
        if let Some(bar) = self.bars.values_mut().find(|b| &b.dock.layer == layer) {
            bar.dock.handle_closed();
            return;
        }
        let id = self
            .bars
            .iter()
            .find(|(_, b)| &b.layer == layer)
            .map(|(id, _)| *id);
        if let Some(id) = id {
            self.bars.remove(&id);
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
        if let Some(icons) = self.file_layers.values_mut().find(|i| &i.layer == layer) {
            icons.configured = true;
            self.sync_files();
            return;
        }
        if let Some(widget) = self
            .desktop_widgets
            .values_mut()
            .find(|w| &w.layer == layer)
        {
            widget.configured = true;
            self.sync_widget();
            return;
        }
        if let Some(bar) = self.bars.values_mut().find(|b| &b.dock.layer == layer) {
            bar.dock.handle_configure(configure.new_size);
            return;
        }
        if let Some(osd) = self.osd.as_mut().filter(|o| &o.layer == layer) {
            osd.configured = true;
            osd.dirty = true;
            return;
        }
        if let Some(island) = self.island.as_mut().filter(|i| &i.layer == layer) {
            island.configured = true;
            return;
        }
        if let Some(popup) = self.popup.as_mut() {
            if &popup.layer == layer {
                let (w, h) = configure.new_size;
                if w > 0 {
                    popup.w = w as i32;
                }
                if h > 0 {
                    popup.h = h as i32;
                }
                popup.configured = true;
                popup.dirty = true;
                popup.drawn_hash = 0;
                popup.blur_set.clear();
                return;
            }
        }
        if let Some(bar) = self.bars.values_mut().find(|b| &b.layer == layer) {
            let (w, h) = configure.new_size;
            if w > 0 {
                bar.w = w as i32;
            }
            if h > 0 {
                bar.h = h as i32;
            }
            bar.configured = true;
            bar.dirty = true;
            bar.drawn_hash = 0;
            bar.blur_set.clear();
        }
    }
}

impl ShmHandler for ShellApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for ShellApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for ShellApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for ShellApp {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self
            .popup
            .as_ref()
            .is_some_and(|p| p.layer.wl_surface() == surface)
        {
            self.close_popup();
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if self.island_key(&event) {
            return;
        }
        let in_wifi_prompt = self
            .popup
            .as_ref()
            .is_some_and(|p| p.kind == PopupKind::Wifi)
            && self.wifi_menu.prompt.is_some();
        if in_wifi_prompt {
            match event.keysym {
                Keysym::Escape => {
                    self.wifi_menu.prompt = None;
                    self.resize_wifi_popup();
                    self.mark_all_dirty();
                }
                Keysym::Return | Keysym::KP_Enter => {
                    self.submit_wifi_password();
                }
                Keysym::BackSpace => {
                    if self.wifi_menu.pop_password_char() {
                        self.mark_all_dirty();
                    }
                }
                _ => {
                    if let Some(text) = event.utf8.as_deref()
                        && self.wifi_menu.push_password_char(text)
                    {
                        self.mark_all_dirty();
                    }
                }
            }
            return;
        }
        if event.keysym == Keysym::Escape {
            self.close_popup();
        }
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.island_key_released(&event);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.island_modifiers(modifiers);
    }
}

impl PointerHandler for ShellApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if self.island_pointer(event) || self.file_pointer(event) {
                continue;
            }
            if let Some(widget) = self
                .desktop_widgets
                .values_mut()
                .find(|w| w.layer.wl_surface() == &event.surface)
            {
                widget.pointer(event);
                continue;
            }
            if matches!(
                &event.kind,
                PointerEventKind::Release {
                    button: BTN_LEFT,
                    ..
                }
            ) {
                self.slider_drag = None;
            }

            if let Some(bar) = self
                .bars
                .values_mut()
                .find(|b| b.dock.layer.wl_surface() == &event.surface)
            {
                let clicked = bar.dock.pointer(&self.dock_apps, event);
                if let Some(click) = clicked {
                    self.close_popup();
                    match click {
                        dock::Click::TogglePin(desktop_id) => {
                            if let Err(error) = self
                                .dock_apps
                                .toggle_pin(&desktop_id, &mut self.dock_settings)
                            {
                                eprintln!("Ferron dock: could not update pinned apps: {error}");
                            } else {
                                let settings = self.dock_settings.clone();
                                for bar in self.bars.values_mut() {
                                    bar.dock.set_settings(settings.clone());
                                    bar.dock.dirty = true;
                                }
                            }
                        }
                        click => self.dock_apps.activate(click),
                    }
                }
                continue;
            }
            let bar_id = self
                .bars
                .iter()
                .find(|(_, bar)| bar.layer.wl_surface() == &event.surface)
                .map(|(id, _)| *id);

            if let Some(bar_id) = bar_id {
                if self.quick.state.record_options {
                    if matches!(event.kind, PointerEventKind::Press { .. }) {
                        self.close_popup();
                    }
                    continue;
                }
                let (bar_w, bar_h, bar_scale) = {
                    let bar = &self.bars[&bar_id];
                    (bar.w, bar.h, bar.scale)
                };
                let target = topbar::hover_target(
                    event.position.0 * bar_scale,
                    event.position.1 * bar_scale,
                    (bar_w as f64 * bar_scale).round() as i32,
                    (bar_h as f64 * bar_scale).round() as i32,
                    &mut self.fonts,
                    self.battery.as_ref(),
                    &self.menu,
                    topbar::Layout {
                        items: &self.status_items,
                        ai: self.ai,
                        tray_count: self.tray.len(),
                        extensions: &self.extensions.bar_widths(),
                        show_app_menu: self.show_app_menu,
                    },
                    bar_scale as f32,
                );
                match &event.kind {
                    PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                        let next_hovered = target;
                        if self.bar_hovered != next_hovered {
                            self.bar_hovered = next_hovered;
                            self.mark_all_dirty();
                        }
                        if let HoverTarget::Menu(idx) = next_hovered {
                            if self.popup.as_ref().is_some_and(|p| {
                                p.bar_id == bar_id
                                    && p.kind != PopupKind::System
                                    && (p.kind != PopupKind::GlobalMenu || p.menu_index != idx)
                            }) {
                                self.open_or_switch_popup(bar_id, idx);
                            }
                        }
                    }
                    PointerEventKind::Leave { .. } => {
                        if self.bar_hovered != HoverTarget::None {
                            self.bar_hovered = HoverTarget::None;
                            self.mark_all_dirty();
                        }
                    }
                    PointerEventKind::Axis {
                        vertical,
                        horizontal,
                        ..
                    } => {
                        if let HoverTarget::Tray(index) = target {
                            for (axis, direction) in
                                [(vertical, "vertical"), (horizontal, "horizontal")]
                            {
                                let delta = if axis.value120 != 0 {
                                    axis.value120
                                } else if axis.discrete != 0 {
                                    axis.discrete.saturating_mul(120)
                                } else {
                                    axis.absolute.round() as i32
                                };
                                if delta != 0 {
                                    let _ = self.tray_tx.try_send((
                                        self.tray[index].address.clone(),
                                        tray::Action::Scroll(delta.saturating_neg(), direction),
                                    ));
                                }
                            }
                        }
                    }
                    PointerEventKind::Press { button, .. } => {
                        if let HoverTarget::Tray(index) = target {
                            self.tray_press(
                                bar_id,
                                index,
                                *button,
                                event.position.0 as i32,
                                event.position.1 as i32,
                            );
                            continue;
                        }
                        if matches!(target, HoverTarget::Battery | HoverTarget::Extension(_)) {
                            self.toggle_status_popup(bar_id, target, *button);
                            continue;
                        }
                        if *button != BTN_LEFT {
                            continue;
                        }
                        match target {
                            HoverTarget::Logo => {
                                if self.popup.as_ref().is_some_and(|p| {
                                    p.bar_id == bar_id && p.kind == PopupKind::System
                                }) {
                                    self.close_popup();
                                } else {
                                    let size = menu_popup::logical_size(
                                        &mut self.fonts,
                                        &global_menu::SYSTEM_MENU,
                                        false,
                                        1.,
                                    );
                                    self.show_popup(bar_id, 0, PopupKind::System, size, 4, 1.);
                                    self.resize_popup_for_current_items();
                                }
                            }
                            HoverTarget::Menu(idx) => {
                                if self.popup.as_ref().is_some_and(|p| {
                                    p.bar_id == bar_id
                                        && p.kind == PopupKind::GlobalMenu
                                        && p.menu_index == idx
                                }) {
                                    self.close_popup();
                                } else {
                                    self.open_or_switch_popup(bar_id, idx);
                                }
                            }
                            HoverTarget::Clock => self.toggle_center(bar_id),
                            HoverTarget::Ai | HoverTarget::Island => {
                                let output = self.bars[&bar_id].output.clone();
                                self.toggle_island(Some(&output));
                            }
                            HoverTarget::Wifi => {
                                if self.popup.as_ref().is_some_and(|p| {
                                    p.bar_id == bar_id && p.kind == PopupKind::Wifi
                                }) {
                                    self.close_popup();
                                } else {
                                    self.open_wifi_popup(bar_id);
                                }
                            }
                            HoverTarget::Settings => {
                                if self.popup.as_ref().is_some_and(|p| {
                                    p.bar_id == bar_id && p.kind == PopupKind::Settings
                                }) {
                                    self.close_popup();
                                } else {
                                    self.open_settings_popup(bar_id);
                                }
                            }
                            _ => self.close_popup(),
                        }
                    }
                    _ => {}
                }
                continue;
            }

            let on_popup = self
                .popup
                .as_ref()
                .is_some_and(|p| p.layer.wl_surface() == &event.surface);
            if !on_popup {
                continue;
            }
            match self.popup.as_ref().map(|popup| popup.kind) {
                Some(PopupKind::Center) => {
                    if self.center.handles(event) {
                        self.center.pointer(event);
                        self.popup.as_mut().unwrap().dirty = true;
                    }
                    continue;
                }
                Some(PopupKind::Wifi) => {
                    if matches!(
                        event.kind,
                        PointerEventKind::Press {
                            button: BTN_LEFT,
                            ..
                        }
                    ) && let Some(hit) =
                        self.wifi_menu.hit_at(event.position.0, event.position.1)
                    {
                        match hit {
                            wifi_menu::Hit::ToggleWifi => self.toggle_wifi_power(),
                            wifi_menu::Hit::ToggleOther => {
                                self.wifi_menu.other_expanded = !self.wifi_menu.other_expanded;
                                self.resize_wifi_popup();
                                self.mark_all_dirty();
                            }
                            wifi_menu::Hit::Disconnect { ssid, uuid } => {
                                if let Some(uuid) = uuid {
                                    self.wifi_menu.busy = Some(format!("Disconnecting {ssid}…"));
                                    self.wifi_menu.status_message = None;
                                    if self
                                        .wifi_action_tx
                                        .send(WifiActionRequest::Disconnect { ssid, uuid })
                                        .is_err()
                                    {
                                        self.wifi_menu.busy = None;
                                        self.wifi_menu.status_message =
                                            Some("Wi-Fi service unavailable".into());
                                    }
                                } else {
                                    self.wifi_menu.status_message =
                                        Some("Open Wi-Fi Settings to disconnect".into());
                                }
                                self.resize_wifi_popup();
                                self.mark_all_dirty();
                            }
                            wifi_menu::Hit::Network {
                                ssid,
                                is_saved,
                                requires_password,
                                ..
                            } => {
                                if requires_password && !is_saved {
                                    self.wifi_menu.status_message = None;
                                    self.wifi_menu.prompt =
                                        Some(wifi_menu::PasswordPrompt::new(ssid));
                                    self.resize_wifi_popup();
                                    self.mark_all_dirty();
                                } else {
                                    self.wifi_menu.busy = Some(format!("Connecting to {ssid}…"));
                                    self.wifi_menu.status_message = None;
                                    if self
                                        .wifi_action_tx
                                        .send(WifiActionRequest::Connect {
                                            ssid,
                                            password: None,
                                        })
                                        .is_err()
                                    {
                                        self.wifi_menu.busy = None;
                                        self.wifi_menu.status_message =
                                            Some("Wi-Fi service unavailable".into());
                                    }
                                    self.resize_wifi_popup();
                                    self.mark_all_dirty();
                                }
                            }
                            wifi_menu::Hit::SubmitPassword => self.submit_wifi_password(),
                            wifi_menu::Hit::CancelPassword => {
                                self.wifi_menu.prompt = None;
                                self.resize_wifi_popup();
                                self.mark_all_dirty();
                            }
                            wifi_menu::Hit::OpenSettings => {
                                self.close_popup();
                                std::thread::spawn(|| {
                                    let primary =
                                        std::process::Command::new("ferron-settings-cpui")
                                            .arg("--wifi")
                                            .spawn();
                                    if primary.is_err()
                                        && let Err(error) =
                                            std::process::Command::new("ferron-settings")
                                                .arg("--wifi")
                                                .spawn()
                                    {
                                        eprintln!("Ferron Wi-Fi: failed to open settings: {error}");
                                    }
                                });
                            }
                        }
                    }
                    continue;
                }
                Some(PopupKind::Extension(_)) => continue,
                Some(PopupKind::RemoveExtension(id)) => {
                    let popup = self.popup.as_mut().unwrap();
                    let hit = !matches!(event.kind, PointerEventKind::Leave { .. })
                        && extensions::remove_at(popup.w, popup.h, event.position);
                    if hit && matches!(event.kind, PointerEventKind::Press { button: BTN_LEFT, .. }) {
                        self.remove_topbar_extension(id);
                    } else if popup.hovered.is_some() != hit {
                        popup.hovered = hit.then_some(PopupHit::Item(0));
                        popup.dirty = true;
                    }
                    continue;
                }
                Some(PopupKind::Battery) => {
                    let hit = !matches!(event.kind, PointerEventKind::Leave { .. })
                        && battery::settings_at(event.position.0, event.position.1);
                    if hit
                        && matches!(
                            event.kind,
                            PointerEventKind::Press {
                                button: BTN_LEFT,
                                ..
                            }
                        )
                    {
                        self.close_popup();
                        std::thread::spawn(|| {
                            for command in ["ferron-settings-cpui", "ferron-settings"] {
                                if let Ok(mut child) =
                                    std::process::Command::new(command).arg("--battery").spawn()
                                {
                                    let _ = child.wait();
                                    return;
                                }
                            }
                            eprintln!("Ferron: could not open Battery Settings");
                        });
                    } else if let Some(popup) = self.popup.as_mut() {
                        if popup.hovered.is_some() != hit {
                            popup.hovered = hit.then_some(PopupHit::Item(0));
                            popup.dirty = true;
                        }
                    }
                    continue;
                }
                Some(PopupKind::Settings) => {
                    let scale = self.popup.as_ref().map_or(1.0, |popup| popup.scale as f32);
                    match &event.kind {
                        PointerEventKind::Press {
                            button: BTN_LEFT, ..
                        } => {
                            let (x, y) = event.position;
                            if self.quick.state.record_options {
                                if self.quick.state.recorder.is_none() {
                                    if settings::setup_copy_command_at(x, y) {
                                        self.quick.copy_setup_command();
                                        self.close_popup();
                                    } else if settings::setup_recheck_at(x, y) {
                                        self.quick.refresh_recorder();
                                        if let Some(p) = self.popup.as_mut() {
                                            (p.w, p.h) = settings::picker_size(self.quick.state);
                                            p.layer.set_size(p.w as u32, p.h as u32);
                                            p.layer.commit();
                                        }
                                        self.mark_all_dirty();
                                    } else if settings::cancel_record_at(x, y) {
                                        self.close_popup();
                                    }
                                    continue;
                                }
                                if let Some(quality) = settings::record_quality_at(x, y) {
                                    self.quick.state.record_settings.quality = quality;
                                    self.mark_all_dirty();
                                    continue;
                                }
                                if let Some(fps) = settings::record_fps_at(x, y) {
                                    self.quick.state.record_settings.fps = fps;
                                    self.mark_all_dirty();
                                    continue;
                                }
                                if let Some(resolution) = settings::record_resolution_at(x, y) {
                                    self.quick.state.record_settings.resolution = resolution;
                                    self.mark_all_dirty();
                                    continue;
                                }
                                let target = if settings::full_screen_record_at(x, y) {
                                    let output = self
                                        .popup
                                        .as_ref()
                                        .and_then(|p| self.bars.get(&p.bar_id))
                                        .and_then(|bar| self.outputs.info(&bar.output))
                                        .and_then(|info| info.name);
                                    quick::RecordTarget::FullScreen(output)
                                } else if settings::region_record_at(x, y) {
                                    quick::RecordTarget::Region
                                } else {
                                    if settings::cancel_record_picker_at(x, y) {
                                        self.close_popup();
                                    }
                                    continue;
                                };
                                self.close_popup();
                                let _ = self.conn.flush();
                                self.quick.record(target);
                                self.mark_all_dirty();
                            } else if settings::screen_record_toggle_at(x, y) {
                                if self.quick.state.recording {
                                    self.quick.record(quick::RecordTarget::FullScreen(None));
                                    self.close_popup();
                                } else if let Some(p) = self.popup.as_mut() {
                                    self.quick.toggle_record_options();
                                    (p.w, p.h) = settings::picker_size(self.quick.state);
                                    p.layer.set_anchor(Anchor::empty());
                                    p.layer.set_margin(0, 0, 0, 0);
                                    p.layer.set_size(p.w as u32, p.h as u32);
                                    p.layer.set_keyboard_interactivity(
                                        KeyboardInteractivity::Exclusive,
                                    );
                                    p.layer.commit();
                                }
                                self.mark_all_dirty();
                            } else if settings::theme_toggle_at(x, y) {
                                let next = match self.theme {
                                    ThemeKind::Black => ThemeKind::White,
                                    ThemeKind::White => ThemeKind::Black,
                                };
                                self.quick.action(quick::Action::Theme(next));
                            } else if settings::tiling_toggle_at(x, y) {
                                if let Some(id) = self.menu.focused_window_id {
                                    self.quick.toggle_layout(id);
                                    self.mark_all_dirty();
                                }
                            } else if settings::bluetooth_toggle_at(x, y) {
                                if self.quick.toggle_bluetooth() {
                                    self.mark_all_dirty();
                                }
                            } else if settings::do_not_disturb_toggle_at(x, y) {
                                self.quick
                                    .action(quick::Action::Quiet(!self.quick.state.quiet));
                            } else if settings::wifi_toggle_at(x, y) {
                                self.toggle_wifi_power();
                            } else if let Some(percent) =
                                settings::brightness_at(event.position.0, event.position.1, scale)
                            {
                                self.slider_drag = Some(SliderDrag::Brightness);
                                self.set_slider_value(SliderDrag::Brightness, percent);
                            } else if let Some(percent) =
                                settings::volume_at(event.position.0, event.position.1, scale)
                            {
                                self.slider_drag = Some(SliderDrag::Volume);
                                self.set_slider_value(SliderDrag::Volume, percent);
                            } else if settings::audio_picker_toggle_at(
                                event.position.0,
                                event.position.1,
                            ) {
                                self.audio_picker_open = !self.audio_picker_open;
                                if self.audio_picker_open {
                                    let _ = self.control_tx.send(ControlRequest {
                                        generation: self.control_generation,
                                        change: ControlChange::ReadAudioDevices,
                                    });
                                }
                                self.resize_settings_popup_for_media();
                                self.mark_all_dirty();
                            } else if let Some(device_id) = settings::audio_device_at(
                                event.position.0,
                                event.position.1,
                                self.audio_picker_open,
                                self.audio_devices.as_ref(),
                            ) {
                                let _ = self.control_tx.send(ControlRequest {
                                    generation: self.control_generation,
                                    change: ControlChange::SetDefaultAudioDevice(device_id),
                                });
                                let _ = self.control_tx.send(ControlRequest {
                                    generation: self.control_generation,
                                    change: ControlChange::ReadVolume,
                                });
                            } else if let Some(control) = settings::media_control_at_offset(
                                event.position.0,
                                event.position.1,
                                settings::audio_devices_extra_height(
                                    self.audio_picker_open,
                                    self.audio_devices.as_ref(),
                                ),
                                scale,
                            ) {
                                if self
                                    .media_info
                                    .as_ref()
                                    .is_some_and(|info| info.is_active())
                                    && self
                                        .media_control_tx
                                        .send(MediaRequest { control })
                                        .is_err()
                                {
                                    eprintln!("Ferron media: control service is unavailable");
                                }
                            }
                        }
                        PointerEventKind::Motion { .. } => {
                            if let Some(drag) = self.slider_drag {
                                let percent = match drag {
                                    SliderDrag::Brightness => {
                                        settings::brightness_from_x(event.position.0, scale)
                                    }
                                    SliderDrag::Volume => {
                                        settings::volume_from_x(event.position.0, scale)
                                    }
                                };
                                self.set_slider_value(drag, percent);
                            }
                        }
                        PointerEventKind::Release {
                            button: BTN_LEFT, ..
                        } => {
                            self.slider_drag = None;
                        }
                        _ => {}
                    }
                    continue;
                }
                Some(
                    PopupKind::GlobalMenu
                    | PopupKind::Tray
                    | PopupKind::System
                    | PopupKind::Desktop,
                ) => {}
                None => continue,
            }

            match &event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let popup = self.popup.as_ref().unwrap();
                    let (pw, ph, density) = (popup.w, popup.h, popup.density);
                    let has_back = !popup.submenu_path.is_empty();
                    let items = active_popup_items(&self.menu, &self.tray, popup);
                    let hit = menu_popup::hit_test(
                        event.position.0,
                        event.position.1,
                        pw,
                        ph,
                        items,
                        has_back,
                        density,
                    );
                    if let Some(p) = self.popup.as_mut() {
                        if p.hovered != hit {
                            p.hovered = hit;
                            p.dirty = true;
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(p) = self.popup.as_mut() {
                        if p.hovered.is_some() {
                            p.hovered = None;
                            p.dirty = true;
                        }
                    }
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    let popup = self.popup.as_ref().unwrap();
                    let (pw, ph, density) = (popup.w, popup.h, popup.density);
                    let has_back = !popup.submenu_path.is_empty();
                    let items = active_popup_items(&self.menu, &self.tray, popup);
                    let hit = menu_popup::hit_test(
                        event.position.0,
                        event.position.1,
                        pw,
                        ph,
                        items,
                        has_back,
                        density,
                    );
                    match hit {
                        Some(PopupHit::Back) => {
                            if let Some(p) = self.popup.as_mut() {
                                p.submenu_path.pop();
                            }
                            self.resize_popup_for_current_items();
                        }
                        Some(PopupHit::Item(idx)) => {
                            if popup.kind == PopupKind::Desktop {
                                self.close_popup();
                                if let Some((path, _)) = self.selected_file.take() {
                                    desktop_files::run(path, idx);
                                }
                                continue;
                            }
                            if let Some(item) = items.get(idx).cloned() {
                                if !item.enabled {
                                    continue;
                                }
                                if !item.children.is_empty() {
                                    if popup.kind == PopupKind::Tray {
                                        let entry = &self.tray[popup.menu_index];
                                        if let Some(path) = entry.menu_path.clone() {
                                            let _ = self.tray_tx.try_send((
                                                entry.address.clone(),
                                                tray::Action::AboutToShow(path, item.id),
                                            ));
                                        }
                                    }
                                    if let Some(p) = self.popup.as_mut() {
                                        p.submenu_path.push(idx);
                                    }
                                    self.resize_popup_for_current_items();
                                } else if let Some(action) = item.action {
                                    self.close_popup();
                                    global_menu::trigger_action(action);
                                }
                            }
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WpViewporter, ()> for ShellApp {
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

impl Dispatch<WpViewport, ()> for ShellApp {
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

impl Dispatch<WpFractionalScaleManagerV1, ()> for ShellApp {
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

impl Dispatch<WpFractionalScaleV1, ScaleTarget> for ShellApp {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        target: &ScaleTarget,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let s = (scale as f64) / 120.0;
            match *target {
                ScaleTarget::Popup => {
                    if let Some(popup) = app.popup.as_mut() {
                        if (popup.scale - s).abs() > 1e-4 {
                            popup.scale = s;
                            popup.dirty = true;
                        }
                    }
                }
                ScaleTarget::Island => {
                    if let Some(island) = app.island.as_mut() {
                        island.scale = s;
                    }
                }
                ScaleTarget::Dock(bar_id) => {
                    if let Some(bar) = app.bars.get_mut(&bar_id) {
                        bar.dock.set_preferred_scale(s);
                    }
                }
                ScaleTarget::Bar(bar_id) => {
                    if let Some(bar) = app.bars.get_mut(&bar_id) {
                        if (bar.scale - s).abs() > 1e-4 {
                            bar.scale = s;
                            bar.dirty = true;
                        }
                    }
                }
            }
        }
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for ShellApp {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        _: <ExtBackgroundEffectManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for ShellApp {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: <ExtBackgroundEffectSurfaceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_compositor!(ShellApp);
smithay_client_toolkit::delegate_subcompositor!(ShellApp);
delegate_output!(ShellApp);
delegate_layer!(ShellApp);
delegate_seat!(ShellApp);
delegate_keyboard!(ShellApp);
delegate_pointer!(ShellApp);
delegate_shm!(ShellApp);
delegate_registry!(ShellApp);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_survives_transient_unfocused_menu_snapshot() {
        assert!(should_preserve_popup_menu(true, None));
        assert!(!should_preserve_popup_menu(false, None));
        assert!(!should_preserve_popup_menu(true, Some(42)));
    }
}
