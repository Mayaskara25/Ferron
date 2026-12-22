use std::{error::Error, path::PathBuf, rc::Rc, time::Duration};

use crate::{
    components::sidebar::SettingsSidebar,
    pages,
    services::appearance::AppearanceClient,
    services::wifi::{
        WifiClient,
        client::{ConnectedNetwork, WifiNetwork},
    },
};
use ferron_themes::{ThemeKind, ThemeService, WallpaperConfig, typography};
use gpui_kit::assets::IconName as AssetIconName;
use gpui_kit::base::Disableable;
use gpui_kit::base::{
    Dialog, DialogBackdrop, DialogClose, DialogDescription, DialogHandle, DialogPopup, DialogTitle,
};
use gpui_kit::component::{Icon, IconName, Theme, button::Button, input::InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
type ServiceResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsPage {
    Appearance,
    Display,
    Wifi,
    Ethernet,
    Battery,
}

pub struct SettingsAppConfig {
    pub search_input: Entity<InputState>,
    pub wifi_search_input: Entity<InputState>,
    pub wifi_password_input: Entity<InputState>,
    pub niri_blur: bool,
}

pub struct WifiConfig {
    wifi_client: Option<WifiClient>,
    wifi_enabled: Option<bool>,
    wifi_pending: bool,
    wifi_error: Option<String>,

    wifi_networks: Vec<WifiNetwork>,
    connected_networks: Option<ConnectedNetwork>,
    selected_network: Option<ConnectedNetwork>,
    show_password: bool,

    selected_ssid: Option<String>,
    connecting_ssid: Option<String>,
    connection_error: Option<String>,

    networks_pending: bool,
    networks_error: Option<String>,
    wifi_toggle_generation: u64,
}

pub struct SettingsApp {
    sidebar_collapsed: bool,
    config: SettingsAppConfig,
    current_page: SettingsPage,
    theme: SharedString,
    appearance_error: Option<String>,
    appearance_changed: bool,
    wallpaper: WallpaperConfig,
    wallpaper_error: Option<String>,
    wifi: WifiConfig,
    network_dialog: DialogHandle,
    _theme_subscription: Subscription,
}
fn wifi_connection_error_message(error: &str) -> String {
    let message = error.to_lowercase();

    let authentication_failed = [
        "secrets were required",
        "no-secrets",
        "802-11-wireless-security",
        "supplicant",
        "authentication",
        "wrong password",
        "invalid key",
    ]
    .iter()
    .any(|pattern| message.contains(pattern));

    if authentication_failed {
        "Incorrect Wi-Fi password. Check the password and try again.".into()
    } else {
        format!("Failed to connect: {error}")
    }
}
impl SettingsApp {
    pub fn new(config: SettingsAppConfig, cx: &mut Context<Self>) -> Self {
        let theme = ThemeService::current_name(cx);
        let network_dialog = DialogHandle::new(false);
        let theme_subscription = cx.observe_global::<Theme>(|this, cx| {
            this.theme = ThemeService::current_name(cx);
            cx.notify();
        });

        cx.spawn(async move |entity, cx| {
            let result = async {
                let client = AppearanceClient::connect().await?;
                client.current_theme().await
            }
            .await;

            if entity
                .update(cx, |this, cx| {
                    if !this.appearance_changed {
                        match result {
                            Ok(name) => {
                                let selected = ThemeService::available(cx)
                                    .into_iter()
                                    .find(|theme| theme.name.eq_ignore_ascii_case(&name));
                                if let Some(selected) = selected {
                                    ThemeService::apply_config(cx, selected);
                                    this.appearance_error = None;
                                } else {
                                    this.appearance_error = Some(format!(
                                        "The system returned an unknown theme: {name}"
                                    ));
                                }
                            }
                            Err(error) => this.appearance_error = Some(error.to_string()),
                        }
                        cx.notify();
                    }
                })
                .is_err()
            {
                eprintln!("Settings window closed before the system theme was loaded");
            }
        })
        .detach();

        cx.spawn(async move |entity, cx| {
            let mut last_error = None;
            loop {
                futures_timer::Delay::new(Duration::from_millis(500)).await;

                match ThemeKind::load_saved() {
                    Ok(saved_theme) => {
                        last_error = None;
                        let updated = entity.update(cx, |this, cx| {
                            if this.appearance_changed
                                && ThemeKind::from_name(ThemeService::current_name(cx).as_ref())
                                    != Some(saved_theme)
                            {
                                return;
                            }

                            this.appearance_changed = false;
                            if ThemeKind::from_name(ThemeService::current_name(cx).as_ref())
                                != Some(saved_theme)
                            {
                                let selected =
                                    ThemeService::available(cx).into_iter().find(|theme| {
                                        theme.name.eq_ignore_ascii_case(saved_theme.name())
                                    });
                                if let Some(selected) = selected {
                                    ThemeService::apply_config(cx, selected);
                                    cx.notify();
                                }
                            }
                        });

                        if updated.is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let error = error.to_string();
                        if last_error.as_deref() != Some(error.as_str()) {
                            eprintln!("Failed to reload the saved Ferron theme: {error}");
                            last_error = Some(error);
                        }
                    }
                }
            }
        })
        .detach();

        cx.spawn(async move |entity, cx| {
            let result: ServiceResult<(
                WifiClient,
                bool,
                ServiceResult<(Vec<WifiNetwork>, Option<ConnectedNetwork>)>,
            )> = async {
                let client = WifiClient::connect().await?;
                let enabled = client.is_enabled().await?;

                let networks_result = if enabled {
                    async {
                        let networks = client.scan_and_list_networks().await?;
                        let connected = client.connected_wifi().await?.into_iter().next();

                        Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
                    }
                    .await
                } else {
                    Ok((Vec::new(), None))
                };

                Ok((client, enabled, networks_result))
            }
            .await;

            if entity
                .update(cx, |this, cx| {
                    this.wifi.wifi_pending = false;
                    this.wifi.networks_pending = false;

                    match result {
                        Ok((client, enabled, networks_result)) => {
                            this.wifi.wifi_client = Some(client);
                            this.wifi.wifi_enabled = Some(enabled);

                            match networks_result {
                                Ok((networks, connected)) => {
                                    this.wifi.wifi_networks = networks;
                                    this.wifi.connected_networks = connected;
                                    this.wifi.networks_error = None;
                                }
                                Err(error) => {
                                    this.wifi.wifi_networks.clear();
                                    this.wifi.connected_networks.take();
                                    this.wifi.networks_error = Some(error.to_string());
                                }
                            }
                        }
                        Err(error) => {
                            this.wifi.wifi_error = Some(error.to_string());
                            this.wifi.networks_error = Some(error.to_string());
                        }
                    }

                    cx.notify();
                })
                .is_err()
            {
                eprintln!("Settings window closed before Wi-Fi status was loaded");
            }
        })
        .detach();
        Self {
            sidebar_collapsed: false,
            config,
            current_page: SettingsPage::Appearance,
            theme,
            appearance_error: None,
            appearance_changed: false,
            wallpaper: WallpaperConfig::load_saved().unwrap_or_default(),
            wallpaper_error: None,

            wifi: WifiConfig {
                wifi_client: None,
                wifi_enabled: None,
                wifi_pending: true,
                wifi_error: None,
                wifi_networks: Vec::new(),
                connected_networks: None,
                selected_network: None,
                show_password: false,
                selected_ssid: None,
                connecting_ssid: None,
                connection_error: None,
                networks_pending: true,
                networks_error: None,
                wifi_toggle_generation: 0,
            },
            network_dialog,
            _theme_subscription: theme_subscription,
        }
    }

    fn add_wallpaper(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Wallpaper".into()),
        });

        cx.spawn(async move |entity, cx| {
            let result = rx.await;
            let _ = entity.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.apply_wallpaper(path, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => {
                        this.wallpaper_error = Some(error.to_string());
                        cx.notify();
                    }
                    Err(error) => {
                        this.wallpaper_error = Some(error.to_string());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn apply_wallpaper(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match self.wallpaper.add_and_apply(path) {
            Ok(()) => self.wallpaper_error = None,
            Err(error) => self.wallpaper_error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn remove_wallpaper(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match self.wallpaper.remove(&path) {
            Ok(()) => self.wallpaper_error = None,
            Err(error) => self.wallpaper_error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn set_theme(&mut self, theme: Rc<gpui_kit::component::ThemeConfig>, cx: &mut Context<Self>) {
        let name = theme.name.to_string();
        let selected = ThemeKind::from_name(&name);
        self.appearance_changed =
            ThemeKind::from_name(ThemeService::current_name(cx).as_ref()) != selected;
        ThemeService::apply_config(cx, theme);
        self.appearance_error = None;
        cx.notify();

        cx.spawn(async move |entity, cx| {
            let result = async {
                let client = AppearanceClient::connect().await?;
                client.set_theme(&name).await
            }
            .await;

            if entity
                .update(cx, |this, cx| {
                    this.appearance_error = result.err().map(|error| error.to_string());
                    if this.appearance_error.is_some() {
                        this.appearance_changed = false;
                    }
                    cx.notify();
                })
                .is_err()
            {
                eprintln!("Settings window closed before the system theme was updated");
            }
        })
        .detach();
    }

    fn connect_to_wifi(
        &mut self,
        ssid: String,
        password: String,
        needs_password: bool,
        cx: &mut Context<Self>,
    ) {
        if self.wifi.connecting_ssid.is_some() {
            return;
        }

        // Do not attempt a secured connection with an empty password.
        if needs_password && password.trim().is_empty() {
            self.wifi.connection_error = Some("Password is required.".into());
            cx.notify();
            return;
        }

        let Some(client) = self.wifi.wifi_client.clone() else {
            self.wifi.connection_error = Some("Wi-Fi service is unavailable".into());
            cx.notify();
            return;
        };

        self.wifi.connecting_ssid = Some(ssid.clone());
        self.wifi.connection_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let connection_result = client.connect_network(&ssid, Some(&password), None).await;

            let refresh_result = if connection_result.is_ok() {
                futures_timer::Delay::new(Duration::from_secs(2)).await;

                Some(
                    async {
                        let networks = client.scan_and_list_networks().await?;
                        let connected = client.connected_wifi().await?;

                        Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
                    }
                    .await,
                )
            } else {
                None
            };

            let _ = this.update(cx, |this, cx| {
                this.wifi.connecting_ssid = None;

                match connection_result {
                    Ok(()) => match refresh_result {
                        Some(Ok((networks, connected))) => {
                            this.wifi.wifi_networks = networks;
                            this.wifi.connected_networks = connected;
                            this.wifi.networks_error = None;
                            this.wifi.connection_error = None;
                            this.wifi.selected_ssid = None;
                        }
                        Some(Err(error)) => {
                            this.wifi.connection_error = Some(format!(
                                "Connected, but failed to refresh networks: {error}"
                            ));
                        }
                        None => unreachable!(),
                    },

                    Err(error) => {
                        this.wifi.connection_error =
                            Some(wifi_connection_error_message(&error.to_string()));
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_wifi(&mut self, cx: &mut Context<Self>) {
        if self.wifi.wifi_pending
            || self.wifi.networks_pending
            || self.wifi.wifi_enabled != Some(true)
        {
            return;
        }

        let Some(client) = self.wifi.wifi_client.clone() else {
            return;
        };

        self.wifi.networks_pending = true;
        self.wifi.networks_error = None;

        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = async {
                let networks = client.scan_and_list_networks().await?;
                let connected = client.connected_wifi().await?.into_iter().next();

                Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
            }
            .await;

            let _ = this.update(cx, |this, cx| {
                this.wifi.networks_pending = false;

                match result {
                    Ok((networks, connected)) => {
                        this.wifi.wifi_networks = networks;
                        this.wifi.connected_networks = connected;
                        this.wifi.networks_error = None;
                    }
                    Err(error) => {
                        this.wifi.networks_error = Some(error.to_string());
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    fn forget_wifi_network(&mut self, uuid: String, cx: &mut Context<Self>) {
        if self.wifi.connecting_ssid.is_some() || self.wifi.networks_pending {
            return;
        }

        let Some(client) = self.wifi.wifi_client.clone() else {
            self.wifi.connection_error = Some("Wi-Fi service is unavailable".into());
            cx.notify();
            return;
        };

        self.wifi.networks_pending = true;
        self.wifi.connection_error = None;
        self.wifi.networks_error = None;

        cx.notify();

        cx.spawn(async move |this, cx| {
            let forget_result = client.forget_wifi(&uuid).await;

            let refresh_result = if forget_result.is_ok() {
                Some(
                    async {
                        let networks = client.scan_and_list_networks().await?;
                        let connected = client.connected_wifi().await?.into_iter().next();

                        Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
                    }
                    .await,
                )
            } else {
                None
            };

            let _ = this.update(cx, |this, cx| {
                this.wifi.networks_pending = false;

                match forget_result {
                    Ok(()) => {
                        this.wifi.selected_ssid = None;
                        this.wifi.connection_error = None;

                        if let Some(result) = refresh_result {
                            match result {
                                Ok((networks, connected)) => {
                                    this.wifi.wifi_networks = networks;
                                    this.wifi.connected_networks = connected;
                                    this.wifi.networks_error = None;
                                }
                                Err(error) => {
                                    this.wifi.networks_error = Some(error.to_string());
                                }
                            }
                        }
                    }
                    Err(error) => {
                        this.wifi.connection_error =
                            Some(format!("Failed to forget network: {error}"));
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SettingsApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let collapsed = self.sidebar_collapsed;
        let niri_blur = self.config.niri_blur;
        let theme = self.theme.clone();
        let palette = ThemeService::palette(cx);
        let available_themes = ThemeService::available(cx);
        let password_input = self.config.wifi_password_input.clone();
        let app = cx.entity();

        let toggle_app = app.clone();
        let navigate_app = app.clone();
        let wifi_app = app.clone();
        let refresh_app = app.clone();
        let network_settings_app = app.clone();
        let connect_app = app.clone();
        let select_network_app = app.clone();
        let cancel_network_app = app.clone();
        let forget_network_app = app.clone();

        let content = match self.current_page {
            SettingsPage::Appearance => {
                let appearance_error = self.appearance_error.clone();
                let appearance_app = app.clone();
                let add_app = app.clone();
                let apply_app = app.clone();
                let remove_app = app.clone();
                let wallpaper = pages::wallpaper::render_section(
                    self.wallpaper.clone(),
                    self.wallpaper_error.clone(),
                    palette,
                    move |_, cx| {
                        add_app.update(cx, |this, cx| this.add_wallpaper(cx));
                    },
                    move |path, _, cx| {
                        apply_app.update(cx, |this, cx| this.apply_wallpaper(path, cx));
                    },
                    move |path, _, cx| {
                        remove_app.update(cx, |this, cx| this.remove_wallpaper(path, cx));
                    },
                );
                pages::appearance::render(
                    theme,
                    available_themes,
                    appearance_error,
                    palette,
                    wallpaper,
                    move |next, _, cx| {
                        appearance_app.update(cx, |this, cx| this.set_theme(next, cx));
                    },
                )
            }

            SettingsPage::Display => pages::display::render(),
            SettingsPage::Battery => pages::battery::render(),

            SettingsPage::Wifi => pages::wifi::render(
                self.config.wifi_search_input.clone(),
                palette,
                self.wifi.wifi_enabled,
                self.wifi.wifi_pending,
                self.wifi.wifi_error.clone(),
                self.wifi.wifi_networks.clone(),
                self.wifi.connected_networks.clone(),
                self.wifi.selected_ssid.clone(),
                self.wifi.connecting_ssid.clone(),
                self.wifi.connection_error.clone(),
                password_input.clone(),
                self.wifi.networks_pending,
                self.wifi.networks_error.clone(),
                // Wi-Fi enable / disable
                move |enabled, cx| {
                    wifi_app.update(cx, |this, cx| {
                        if this.wifi.wifi_pending || this.wifi.wifi_enabled == Some(enabled) {
                            return;
                        }

                        let Some(client) = this.wifi.wifi_client.clone() else {
                            return;
                        };

                        let previous_enabled = this.wifi.wifi_enabled;
                        this.wifi.wifi_enabled = Some(enabled);
                        this.wifi.wifi_pending = true;
                        this.wifi.networks_pending = enabled;
                        this.wifi.wifi_error = None;
                        this.wifi.networks_error = None;
                        this.wifi.wifi_toggle_generation =
                            this.wifi.wifi_toggle_generation.wrapping_add(1);
                        let generation = this.wifi.wifi_toggle_generation;

                        cx.notify();

                        cx.spawn(async move |this, cx| {
                            let result = client.set_enabled(enabled).await;

                            let update_result = this.update(cx, |this, cx| {
                                if this.wifi.wifi_toggle_generation != generation {
                                    return false;
                                }

                                this.wifi.wifi_pending = false;
                                match &result {
                                    Ok(()) => {
                                        this.wifi.wifi_enabled = Some(enabled);
                                        this.wifi.wifi_error = None;
                                        if !enabled {
                                            this.wifi.wifi_networks.clear();
                                            this.wifi.connected_networks = None;
                                            this.wifi.networks_pending = false;
                                            this.wifi.networks_error = None;
                                        }
                                    }
                                    Err(error) => {
                                        this.wifi.wifi_enabled = previous_enabled;
                                        this.wifi.networks_pending = false;
                                        this.wifi.wifi_error = Some(error.to_string());
                                    }
                                }
                                cx.notify();
                                true
                            });

                            match update_result {
                                Ok(true) => {}
                                Ok(false) => return,
                                Err(_) => {
                                    eprintln!(
                                        "Settings window closed before Wi-Fi state was updated"
                                    );
                                    return;
                                }
                            }

                            if result.is_err() || !enabled {
                                return;
                            }

                            futures_timer::Delay::new(std::time::Duration::from_millis(750)).await;
                            let networks_result = async {
                                let networks = client.scan_and_list_networks().await?;
                                let connected = client.connected_wifi().await?.into_iter().next();
                                Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
                            }
                            .await;

                            if this
                                .update(cx, |this, cx| {
                                    if this.wifi.wifi_toggle_generation != generation {
                                        return;
                                    }
                                    this.wifi.networks_pending = false;
                                    match networks_result {
                                        Ok((networks, connected)) => {
                                            this.wifi.wifi_networks = networks;
                                            this.wifi.connected_networks = connected;
                                            this.wifi.networks_error = None;
                                        }
                                        Err(error) => {
                                            this.wifi.networks_error = Some(error.to_string());
                                        }
                                    }
                                    cx.notify();
                                })
                                .is_err()
                            {
                                eprintln!("Settings window closed during Wi-Fi scan");
                            }
                        })
                        .detach();
                    });
                },
                // Refresh available networks
                move |cx| {
                    refresh_app.update(cx, |this, cx| {
                        if this.wifi.wifi_pending
                            || this.wifi.networks_pending
                            || this.wifi.wifi_enabled != Some(true)
                        {
                            return;
                        }

                        let Some(client) = this.wifi.wifi_client.clone() else {
                            return;
                        };

                        this.wifi.networks_pending = true;
                        this.wifi.networks_error = None;
                        let generation = this.wifi.wifi_toggle_generation;

                        cx.notify();

                        cx.spawn(async move |this, cx| {
                            let result = async {
                                let networks = client.scan_and_list_networks().await?;
                                let connected = client.connected_wifi().await?.into_iter().next();

                                Ok::<_, Box<dyn Error + Send + Sync>>((networks, connected))
                            }
                            .await;

                            if this
                                .update(cx, |this, cx| {
                                    if this.wifi.wifi_toggle_generation != generation {
                                        return;
                                    }
                                    this.wifi.networks_pending = false;

                                    match result {
                                        Ok((networks, connected)) => {
                                            this.wifi.wifi_networks = networks;
                                            this.wifi.connected_networks = connected;
                                            this.wifi.networks_error = None;
                                        }
                                        Err(error) => {
                                            this.wifi.networks_error = Some(error.to_string());
                                        }
                                    }

                                    cx.notify();
                                })
                                .is_err()
                            {
                                eprintln!("Settings window closed during Wi-Fi scan");
                            }
                        })
                        .detach();
                    });
                },
                // Open connected network settings
                move |network, window, cx| {
                    network_settings_app.update(cx, |this, cx| {
                        let ssid = network.ssid.clone();
                        this.wifi.selected_network = Some(network);
                        this.wifi.show_password = false;
                        this.network_dialog.open(window, cx);
                        cx.notify();

                        let Some(client) = this.wifi.wifi_client.clone() else {
                            return;
                        };

                        cx.spawn(async move |this, cx| {
                            let result = client.connected_wifi_qr().await;

                            if let Err(error) = this.update(cx, |this, cx| {
                                if let Some(network) = this
                                    .wifi
                                    .selected_network
                                    .as_mut()
                                    .filter(|network| network.ssid == ssid)
                                {
                                    match result {
                                        Ok((password, qr_payload)) => {
                                            network.password = password;
                                            network.qr_payload = qr_payload;
                                        }
                                        Err(error) => {
                                            eprintln!(
                                                "Ferron Wi-Fi: failed to load connected network QR details: {error}"
                                            );
                                        }
                                    }
                                    cx.notify();
                                }
                            }) {
                                eprintln!(
                                    "Settings window closed before Wi-Fi QR details were updated: {error}"
                                );
                            }
                        })
                        .detach();
                    });
                },
                // Select / expand a network
                move |ssid, cx| {
                    select_network_app.update(cx, |this, cx| {
                        if this.wifi.connecting_ssid.is_some() {
                            return;
                        }

                        if this.wifi.selected_ssid.as_deref() == Some(ssid.as_str()) {
                            this.wifi.selected_ssid = None;
                        } else {
                            this.wifi.selected_ssid = Some(ssid);
                        }

                        this.wifi.connection_error = None;

                        cx.notify();
                    });
                },
                // Cancel connection
                move |cx| {
                    cancel_network_app.update(cx, |this, cx| {
                        this.wifi.selected_ssid = None;
                        this.wifi.connection_error = None;

                        cx.notify();
                    });
                },
                move |ssid, password, needs_password, cx| {
                    connect_app.update(cx, |this, cx| {
                        this.connect_to_wifi(ssid, password, needs_password, cx);
                    });
                },
            ),

            SettingsPage::Ethernet => pages::ethernet::render(),
        };
        let selected_network = self.wifi.selected_network.clone();
        let show_password = self.wifi.show_password;

        let password_app = app.clone();
        let dialog_state_app = app.clone();
        let qr_element = selected_network
            .as_ref()
            .and_then(|network| qr_code_element(&network.qr_payload));
        let qr_is_unavailable = qr_element.is_none();

        let dialog = Dialog::new(cx)
            .handle(self.network_dialog.clone())
            .on_open_change(move |open, _, _, cx| {
                if !open {
                    dialog_state_app.update(cx, |this, cx| {
                        this.wifi.selected_network = None;
                        this.wifi.show_password = false;
                        cx.notify();
                    });
                }
            })
            .backdrop(DialogBackdrop::new().bg(rgba(0x000000b3)))
            .popup(
                DialogPopup::new()
                    .w(px(560.))
                    .p(px(24.))
                    .bg(rgb(palette.content_background))
                    .text_color(rgb(palette.foreground))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                DialogTitle::new()
                                                    .text_size(px(18.))
                                                    .font_family(typography::HEADING)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child("Wi-Fi network details"),
                                            )
                                            .child(
                                                DialogDescription::new()
                                                    .text_size(px(12.))
                                                    .font_family(typography::LABEL)
                                                    .text_color(rgb(palette.foreground))
                                                    .child(
                                                        "View your connected network information and QR code.",
                                                    ),
                                            ),
                                    )
                                    .child(DialogClose::new().trigger(|button| {
                                        button.child(
                                            div()
                                                .size(px(32.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded_md()
                                                .bg(rgb(palette.surface_background))
                                                .text_color(rgb(palette.foreground))
                                                .child(Icon::new(IconName::Close)),
                                        )
                                    })),
                            )
                            .when_some(selected_network, |popup, network| {
                                let password = if show_password {
                                    network.password.clone()
                                } else {
                                    "••••••••".to_string()
                                };
                                let network_uuid = self
                                            .wifi
                                            .wifi_networks
                                            .iter()
                                            .find(|wifi| wifi.ssid == network.ssid)
                                            .and_then(|wifi| wifi.uuid.clone());
                                popup
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w_full()
                                            .child(
                                                div()
                                                    .p(px(12.))
                                                    .bg(rgb(0xffffff))
                                                    .rounded_md()
                                                    .when_some(qr_element, |this, qr| {
                                                        this.child(qr)
                                                    })
                                                    .when(qr_is_unavailable, |this| {
                                                        this.child(
                                                            div()
                                                                .size(px(180.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child("QR unavailable"),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_3()
                                            .child(network_detail_row(
                                                "SSID",
                                                network.ssid.clone(),
                                                palette.muted_foreground,
                                            ))
                                            .child(network_detail_row(
                                                "Interface",
                                                network.interface.clone(),
                                                palette.muted_foreground,
                                            ))
                                            .child(network_detail_row(
                                                "BSSID",
                                                network.bssid.clone(),
                                                palette.muted_foreground,
                                            ))
                                            .child(network_detail_row(
                                                "Signal strength",
                                                format!("{}%", network.strength),
                                                palette.muted_foreground,
                                            ))
                                            .child(network_detail_row(
                                                "IPv4",
                                                network.ip4_address.clone(),
                                                palette.muted_foreground,
                                            ))
                                            .child(network_detail_row(
                                                "IPv6",
                                                network.ip6_address.clone(),
                                                palette.muted_foreground,
                                            ))
                                            // Password row
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .text_color(rgb(palette.foreground))
                                                                .child("Password"),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .child(password),
                                                                )
                                                                .child(
                                                                    Button::new("toggle-wifi-password")
                                                                        .icon(Icon::new(if show_password {
                                                                            AssetIconName::EyeOff
                                                                        } else {
                                                                            AssetIconName::Eye
                                                                        }))
                                                                        .accessibility_label(
                                                                            if show_password {
                                                                                "Hide password"
                                                                            } else {
                                                                                "Show password"
                                                                            },
                                                                        )
                                                                        .on_click(move |_, _, cx| {
                                                                            password_app.update(cx, |this, cx| {
                                                                                this.wifi.show_password =
                                                                                    !this.wifi.show_password;
                                                                                cx.notify();
                                                                            });
                                                                        }),
                                                                ),
                                                        ),
                                                )

                                                // Forget button - separate child below the password row
                                                .child(
                                                    div()
                                                        .flex()
                                                        .justify_end()
                                                        .pt_3()
                                                        .border_t_1()
                                                        .border_color(rgb(palette.border))
                                                        .child(
                                                            Button::new("forget-wifi-network")
                                                                .label("Forget network")
                                                                .disabled(
                                                                    network_uuid.is_none()
                                                                        || self.wifi.networks_pending,
                                                                )
                                                                .on_click({
                                                                    let forget_app = forget_network_app.clone();

                                                                    move |_, _, cx| {
                                                                        if let Some(uuid) = network_uuid.clone() {
                                                                            forget_app.update(cx, |this, cx| {
                                                                                this.forget_wifi_network(uuid, cx);
                                                                            });
                                                                        }
                                                                    }
                                                                }),
                                                        ),
                                                )
                                    )
                            }),
                    ),
            );
        let sidebar = SettingsSidebar::render(
            collapsed,
            self.config.search_input.clone(),
            niri_blur,
            palette,
            self.current_page,
            // Sidebar toggle
            move |_, _, cx| {
                toggle_app.update(cx, |this, cx| {
                    this.sidebar_collapsed = !this.sidebar_collapsed;
                    cx.notify();
                });
            },
            // Page navigation
            move |page, _, cx| {
                navigate_app.update(cx, |this, cx| {
                    this.current_page = page;

                    if page == SettingsPage::Wifi {
                        this.refresh_wifi(cx);
                    }

                    cx.notify();
                });
            },
        );

        let root = div()
            .font_family(typography::UI)
            .flex()
            .flex_col()
            .size_full();

        let root = if niri_blur {
            root
        } else {
            root.bg(rgb(palette.background))
        };

        root.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .size_full()
                .child(sidebar)
                .child(
                    div()
                        .flex_1()
                        .size_full()
                        .bg(rgb(palette.content_background))
                        .text_color(rgb(palette.foreground))
                        .child(content),
                )
                .child(dialog),
        )
    }
}

fn qr_code_element(payload: &str) -> Option<AnyElement> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let width = code.width();
    let quiet_zone = 4;
    let total_width = width + quiet_zone * 2;
    let module_size = px(180.0 / total_width as f32);
    let colors = code.to_colors();

    Some(
        div()
            .flex()
            .flex_col()
            .w(px(180.))
            .h(px(180.))
            .bg(rgb(0xffffff))
            .children((0..total_width).map(|y| {
                div()
                    .flex()
                    .flex_row()
                    .h(module_size)
                    .children((0..total_width).map(|x| {
                        let color = if x < quiet_zone
                            || y < quiet_zone
                            || x >= quiet_zone + width
                            || y >= quiet_zone + width
                        {
                            0xffffff
                        } else {
                            match colors[(y - quiet_zone) * width + (x - quiet_zone)] {
                                qrcode::types::Color::Dark => 0x000000,
                                qrcode::types::Color::Light => 0xffffff,
                            }
                        };

                        div().size(module_size).flex_shrink_0().bg(rgb(color))
                    }))
            }))
            .into_any_element(),
    )
}

fn network_detail_row(
    label: &'static str,
    value: String,
    muted_foreground: u32,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .child(
            div()
                .text_size(px(13.))
                .font_family(typography::LABEL)
                .text_color(rgb(muted_foreground))
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_family(typography::LABEL)
                .child(value),
        )
}
