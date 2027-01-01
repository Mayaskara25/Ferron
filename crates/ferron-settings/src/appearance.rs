use cpui::{Appearance, Color, CursorIcon, Font, IconName, Key, Rect, Ui, Waker};
use futures::StreamExt;
use std::{
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
};

use crate::appearance_config::{
    BlurStrength, CenterColumn, CompositorAppearance, DefaultWindowWidth, MAX_CORNER_RADIUS,
    MAX_FOCUS_RING_WIDTH, MAX_GAPS, MAX_INACTIVE_OPACITY, MIN_CORNER_RADIUS, MIN_FOCUS_RING_WIDTH,
    MIN_GAPS, MIN_INACTIVE_OPACITY, StylePreset, TerminalBackdrop,
};

#[derive(Default)]
pub struct AppearanceSettings {
    choice: Appearance,
    system: Appearance,
    changes: Option<Receiver<Appearance>>,
    requests: Option<Sender<Appearance>>,
    results: Option<Receiver<Result<(), String>>>,
    error: Option<String>,
    compositor: Option<CompositorAppearance>,
    compositor_error: Option<String>,
}

impl AppearanceSettings {
    pub fn reload(&mut self) {
        self.compositor = None;
    }

    pub fn sync(&mut self, ui: &mut Ui<'_>) {
        let changes = self.changes.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let waker = ui.waker();
            std::thread::spawn(move || {
                let _ = futures::executor::block_on(watch(tx, waker));
            });
            rx
        });
        if let Some(next) = changes.try_iter().last() {
            self.system = next;
            if self.choice == Appearance::System {
                ui.set_appearance(next);
            }
        }
        if let Some(result) = self.results.as_ref().and_then(|rx| rx.try_iter().last()) {
            self.error = result.err();
        }
    }

    fn apply_theme(&mut self, ui: &mut Ui<'_>) {
        self.error = None;
        if self.choice == Appearance::System {
            ui.set_appearance(self.system);
            return;
        }
        ui.set_appearance(self.choice);
        // Serialize writes so rapidly changing the setting cannot leave the
        // shell and the desktop portal on different preferences.
        let requests = self.requests.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (done, results) = mpsc::channel();
            self.results = Some(results);
            let wake = ui.waker();
            std::thread::spawn(move || {
                while let Ok(choice) = rx.recv() {
                    let latest = rx.try_iter().last().unwrap_or(choice);
                    if done
                        .send(futures::executor::block_on(set_desktop(latest)))
                        .is_err()
                    {
                        break;
                    }
                    wake.wake();
                }
            });
            tx
        });
        if requests.send(self.choice).is_err() {
            self.error = Some("Could not start the desktop theme update.".into());
        }
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        let danger = ui.theme().danger;

        // 1. Color scheme
        ui.card().w_fill().gap(8).children(|ui| {
            ui.heading("Color scheme").text_size(14);
            if ui
                .segmented(&mut self.choice)
                .aria_label("Color scheme")
                .children(|choices| {
                    choices
                        .item(Appearance::System, "System")
                        .icon(IconName::Monitor);
                    choices.item(Appearance::Light, "Light").icon(IconName::Sun);
                    choices.item(Appearance::Dark, "Dark").icon(IconName::Moon);
                })
            {
                self.apply_theme(ui);
            }
            if let Some(error) = &self.error {
                ui.text(error).text_color(danger);
            }
        });

        let cfg = self.compositor.get_or_insert_with(|| {
            match CompositorAppearance::load() {
                Ok(loaded) => {
                    self.compositor_error = None;
                    loaded
                }
                Err(err) => {
                    self.compositor_error = Some(err);
                    CompositorAppearance::default()
                }
            }
        });
        let previous = cfg.clone();

        // 2. Style presets
        let active_preset = cfg.active_preset();
        let mut chosen_preset = None;
        let mut reset_clicked = false;
        ui.card().w_fill().gap(10).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading("Desktop style").text_size(14);
                ui.spacer();
                if active_preset == StylePreset::Custom {
                    ui.text("Custom").text_sm().muted();
                }
                if ui.button("Reset to defaults").small().outline().clicked() {
                    reset_clicked = true;
                }
            });

            ui.row().w_fill().gap(12).children(|ui| {
                for (preset, title) in [
                    (StylePreset::Balanced, "Balanced"),
                    (StylePreset::Translucent, "Translucent"),
                    (StylePreset::Minimal, "Minimal"),
                ] {
                    if preset_tile(ui, preset, title, active_preset == preset) {
                        chosen_preset = Some(preset);
                    }
                }
            });
        });

        if reset_clicked {
            *cfg = CompositorAppearance::default();
        } else if let Some(preset) = chosen_preset {
            *cfg = CompositorAppearance::preset(preset);
        }

        // 3. Window layout
        ui.card().w_fill().gap(10).children(|ui| {
            ui.heading("Window layout").text_size(14);
            ui.switch(&mut cfg.center_single_window, "Center a single window");

            ui.separator();

            ui.text("Center focused column").font_medium();
            ui.segmented(&mut cfg.center_focused_column)
                .aria_label("Center focused column")
                .children(|choices| {
                    choices.item(CenterColumn::Never, "Never");
                    choices.item(CenterColumn::OnOverflow, "On overflow");
                    choices.item(CenterColumn::Always, "Always");
                });

            ui.separator();

            ui.text("Default window width").font_medium();
            ui.segmented(&mut cfg.default_window_width)
                .aria_label("Default window width")
                .children(|choices| {
                    choices.item(DefaultWindowWidth::Half, "Half (50%)");
                    choices.item(DefaultWindowWidth::TwoThirds, "Two-thirds");
                    choices.item(DefaultWindowWidth::Full, "Full");
                    choices.item(DefaultWindowWidth::AppChoice, "App default");
                });

            ui.separator();

            ui.row().w_fill().items_center().children(|ui| {
                ui.text("Window gaps").w_fill();
                ui.text(format!("{} px", cfg.gaps)).muted();
            });
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.icon(IconName::Minus).size(14);
                ui.slider(&mut cfg.gaps, MIN_GAPS..=MAX_GAPS)
                    .step(2)
                    .w_fill();
                ui.icon(IconName::Plus).size(16);
            });
        });

        // 4. Corners & framing
        ui.card().w_fill().gap(10).children(|ui| {
            ui.heading("Corners & framing").text_size(14);
            ui.row().w_fill().items_center().children(|ui| {
                ui.text("Corner roundness").w_fill();
                let label = if cfg.corner_radius == 0 {
                    "Sharp (0 px)".to_string()
                } else {
                    format!("{} px", cfg.corner_radius)
                };
                ui.text(label).muted();
            });
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.icon(IconName::Minus).size(14);
                ui.slider(
                    &mut cfg.corner_radius,
                    MIN_CORNER_RADIUS..=MAX_CORNER_RADIUS,
                )
                .step(2)
                .w_fill();
                ui.icon(IconName::Plus).size(16);
            });

            ui.separator();

            ui.switch(&mut cfg.focus_ring, "Focus ring");
            if cfg.focus_ring {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("Focus ring width").w_fill();
                    ui.text(format!("{} px", cfg.focus_ring_width)).muted();
                });
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    ui.icon(IconName::Minus).size(14);
                    ui.slider(
                        &mut cfg.focus_ring_width,
                        MIN_FOCUS_RING_WIDTH..=MAX_FOCUS_RING_WIDTH,
                    )
                    .step(1)
                    .w_fill();
                    ui.icon(IconName::Plus).size(16);
                });
            }
            ui.switch(&mut cfg.window_shadows, "Window drop shadows");
            ui.switch(&mut cfg.animations, "Smooth window animations");
        });

        // 5. Transparency & blur
        ui.card().w_fill().gap(10).children(|ui| {
            ui.heading("Transparency & blur").text_size(14);
            ui.switch(
                &mut cfg.transparent_backdrop,
                "Show wallpaper behind translucent windows",
            );

            ui.separator();

            ui.switch(&mut cfg.blur_enabled, "Background blur");
            if cfg.blur_enabled {
                ui.segmented(&mut cfg.blur_strength)
                    .aria_label("Blur strength")
                    .children(|choices| {
                        choices.item(BlurStrength::Light, "Light");
                        choices.item(BlurStrength::Medium, "Medium");
                        choices.item(BlurStrength::Heavy, "Heavy");
                    });
            }

            ui.separator();

            ui.switch(&mut cfg.dim_inactive_windows, "Make unfocused windows translucent");
            if cfg.dim_inactive_windows {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("Unfocused window opacity").w_fill();
                    ui.text(format!("{}%", cfg.inactive_opacity_percent))
                        .muted();
                });
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    ui.icon(IconName::Minus).size(14);
                    ui.slider(
                        &mut cfg.inactive_opacity_percent,
                        MIN_INACTIVE_OPACITY..=MAX_INACTIVE_OPACITY,
                    )
                    .step(5)
                    .w_fill();
                    ui.icon(IconName::Plus).size(16);
                });
            }

            ui.separator();

            ui.text("Terminal transparency").font_medium();
            ui.segmented(&mut cfg.terminal_backdrop)
                .aria_label("Terminal transparency")
                .children(|choices| {
                    choices.item(TerminalBackdrop::Solid, "Solid");
                    choices.item(TerminalBackdrop::Clear, "Clear see-through");
                    choices.item(TerminalBackdrop::FrostedBlur, "Frosted blur");
                });
        });

        if *cfg != previous {
            let updated = cfg.normalized();
            match updated.save() {
                Ok(()) => {
                    *cfg = updated;
                    self.compositor_error = None;
                }
                Err(err) => {
                    *cfg = previous;
                    self.compositor_error = Some(err);
                }
            }
        }

        if let Some(error) = &self.compositor_error {
            ui.text(error).text_color(danger);
        }
    }
}

fn preset_tile(ui: &mut Ui<'_>, preset: StylePreset, title: &str, selected: bool) -> bool {
    const W: i32 = 176;
    const H: i32 = 114;
    let theme = ui.theme();
    let accent = theme.accent;
    let mut clicked = false;

    ui.key(title, |ui| {
        let response = ui
            .canvas(W, H)
            .focusable()
            .keys(&[Key::Enter, Key::Space])
            .aria_label(title)
            .paint(|p| {
                let state = p.response();
                let hovered = state.hovered() || state.focused();
                let border_w = if selected { 2.0 } else { 1.0 };
                let border_color = if selected {
                    accent
                } else if hovered {
                    theme.foreground.alpha(0.32)
                } else {
                    theme.border
                };
                let surface = if theme.is_dark() {
                    Color::hex(0x16181f)
                } else {
                    Color::hex(0xf4f6fa)
                };
                let card_bg = if selected {
                    accent.alpha(0.16)
                } else if hovered {
                    theme.foreground.alpha(0.08)
                } else {
                    theme.foreground.alpha(0.03)
                };

                // Outer border + inner card fill so the entire rectangle is clickable
                p.rounded(Rect::new(0., 0., W as f32, H as f32), 10., border_color);
                p.rounded(
                    Rect::new(
                        border_w,
                        border_w,
                        W as f32 - border_w * 2.,
                        H as f32 - border_w * 2.,
                    ),
                    10. - border_w,
                    surface,
                );
                p.rounded(
                    Rect::new(
                        border_w,
                        border_w,
                        W as f32 - border_w * 2.,
                        H as f32 - border_w * 2.,
                    ),
                    10. - border_w,
                    card_bg,
                );

                // Mini desktop thumbnail
                let px = 10.;
                let py = 10.;
                let pw = W as f32 - 20.;
                let ph = 72.;
                let wallpaper = match preset {
                    StylePreset::Minimal => Color::hex(0x282c34),
                    StylePreset::Balanced => Color::hex(0x1f3558),
                    StylePreset::Translucent | StylePreset::Custom => Color::hex(0x2b4b7c),
                };
                p.rounded(Rect::new(px, py, pw, ph), 7., wallpaper);
                p.rounded(
                    Rect::new(px + 4., py + 4., pw - 8., 7.),
                    3.,
                    Color::hex(0xffffff).alpha(0.18),
                );

                match preset {
                    StylePreset::Balanced | StylePreset::Custom => {
                        p.rounded(
                            Rect::new(px + 10., py + 16., pw - 20., 48.),
                            8.,
                            accent.alpha(0.85),
                        );
                        p.rounded(
                            Rect::new(px + 12., py + 18., pw - 24., 44.),
                            7.,
                            Color::hex(0x181b22).alpha(0.95),
                        );
                    }
                    StylePreset::Translucent => {
                        p.rounded(
                            Rect::new(px + 10., py + 19., 48., 42.),
                            8.,
                            Color::hex(0x10141c).alpha(0.55),
                        );
                        p.rounded(
                            Rect::new(px + 41., py + 16., 84., 48.),
                            9.,
                            accent.alpha(0.85),
                        );
                        p.rounded(
                            Rect::new(px + 43., py + 18., 80., 44.),
                            8.,
                            Color::hex(0x141a26).alpha(0.68),
                        );
                    }
                    StylePreset::Minimal => {
                        p.rounded(
                            Rect::new(px + 6., py + 15., pw - 12., 51.),
                            3.,
                            accent.alpha(0.85),
                        );
                        p.rounded(
                            Rect::new(px + 8., py + 17., pw - 16., 47.),
                            2.,
                            Color::hex(0x1a1d24),
                        );
                    }
                }

                // Title inside the same clickable card
                p.text(Font::ui(14.), (12., 90.), title, theme.foreground);
            });

        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if response.clicked()
            || ui.key_pressed_on(&response, Key::Enter)
            || ui.key_pressed_on(&response, Key::Space)
        {
            clicked = true;
        }
    });

    clicked
}

async fn proxy() -> zbus::Result<zbus::Proxy<'static>> {
    let conn = zbus::Connection::session().await?;
    zbus::Proxy::new(
        &conn,
        "org.ferron.Service",
        "/org/ferron/Appearance",
        "org.ferron.Appearance",
    )
    .await
}

async fn set_desktop(choice: Appearance) -> Result<(), String> {
    let (name, scheme, gtk) = match choice {
        Appearance::Dark => ("Black", "prefer-dark", "Adwaita-dark"),
        Appearance::Light => ("White", "prefer-light", "Adwaita"),
        Appearance::System => return Ok(()),
    };
    let shell = async { proxy().await?.call::<_, _, ()>("SetTheme", &(name,)).await }.await;
    // The GTK portal publishes color-scheme to browser and sandboxed clients.
    // Keep third-party GTK themes intact.
    let schema = "org.gnome.desktop.interface";
    let set = |key: &str, value: &str| {
        Command::new("gsettings")
            .args(["set", schema, key, value])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let desktop = set("color-scheme", scheme);
    let gtk_ok = match Command::new("gsettings")
        .args(["get", schema, "gtk-theme"])
        .output()
    {
        Ok(output)
            if matches!(
                String::from_utf8_lossy(&output.stdout).trim(),
                "'Adwaita'" | "'Adwaita-dark'"
            ) =>
        {
            set("gtk-theme", gtk)
        }
        _ => true,
    };
    if !desktop || !gtk_ok {
        return Err("Could not update the desktop color scheme. Check GSettings.".into());
    }
    shell.map_err(|err| format!("Could not update Ferron. {err}"))
}

async fn watch(tx: Sender<Appearance>, waker: Waker) -> zbus::Result<()> {
    let proxy = proxy().await?;
    let mut changes = proxy.receive_signal("ThemeChanged").await?;
    let mut name: String = proxy.call("GetTheme", &()).await?;
    loop {
        let appearance = match name.to_ascii_lowercase().as_str() {
            "black" => Appearance::Dark,
            "white" => Appearance::Light,
            _ => Appearance::System,
        };
        if tx.send(appearance).is_err() {
            break;
        }
        waker.wake();
        let Some(msg) = changes.next().await else {
            break;
        };
        name = msg.body().deserialize()?;
    }
    Ok(())
}

#[cfg(test)]
mod integration {
    use super::*;
    fn portal() -> String {
        let output = Command::new("busctl")
            .args([
                "--user",
                "call",
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
                "Read",
                "ss",
                "org.freedesktop.appearance",
                "color-scheme",
            ])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().into()
    }
    #[test]
    #[ignore = "changes the live desktop color scheme and restores Dark"]
    fn desktop_roundtrip() {
        futures::executor::block_on(async {
            let service = proxy().await.unwrap();
            assert_eq!(
                service.call::<_, _, String>("GetTheme", &()).await.unwrap(),
                "Black"
            );
            assert_eq!(portal(), "v v u 1");
            let light = set_desktop(Appearance::Light).await;
            std::thread::sleep(std::time::Duration::from_millis(650));
            let white = service.call::<_, _, String>("GetTheme", &()).await;
            let light_portal = portal();
            let dark = set_desktop(Appearance::Dark).await;
            std::thread::sleep(std::time::Duration::from_millis(650));
            let black = service.call::<_, _, String>("GetTheme", &()).await;
            let dark_portal = portal();
            light.unwrap();
            dark.unwrap();
            assert_eq!(white.unwrap(), "White");
            assert_eq!(black.unwrap(), "Black");
            assert_eq!(dark_portal, "v v u 1");
            assert_eq!(light_portal, "v v u 2");
        });
    }
}
