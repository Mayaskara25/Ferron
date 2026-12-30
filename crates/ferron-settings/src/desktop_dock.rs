use cpui::{Bitmap, IconName, Style, Ui};
use std::collections::HashMap;
use std::process::Command;
use std::time::{Duration, Instant};
#[path = "../../ferron-shell/src/dock_settings.rs"]
mod preferences;
use preferences::{DockSettings, MAX_SIZE_PERCENT, MIN_SIZE_PERCENT};

#[derive(serde::Deserialize)]
struct DesktopApplication {
    id: String,
    name: String,
}

#[derive(Default)]
pub struct DesktopDock {
    settings: DockSettings,
    applications: Vec<DesktopApplication>,
    search: String,
    icons: HashMap<String, Option<Bitmap>>,
    last_check: Option<Instant>,
    catalog_error: Option<String>,
    load_error: Option<String>,
    error: Option<String>,
}

struct PinApp(String);

fn app_icon(ui: &mut Ui<'_>, icons: &mut HashMap<String, Option<Bitmap>>, id: &str, name: &str) {
    if !icons.contains_key(id) {
        icons.insert(
            id.to_string(),
            crate::app_icons::load(id.trim_end_matches(".desktop")),
        );
    }
    if let Some(Some(bitmap)) = icons.get(id) {
        ui.image(bitmap).size(30, 30).alt(name);
    } else {
        let muted = ui.theme().muted_foreground;
        ui.icon(IconName::Package).size(30).text_color(muted);
    }
}

impl DesktopDock {
    // Pins can also change from the shell's context menu.
    fn sync_settings(&mut self) {
        self.last_check = Some(Instant::now());
        match DockSettings::load() {
            Ok(settings) => {
                self.settings = settings;
                self.load_error = None;
            }
            Err(error) => self.load_error = Some(error.to_string()),
        }
    }

    fn refresh(&mut self) {
        self.sync_settings();
        match load_applications() {
            Ok(apps) => {
                self.applications = apps;
                self.catalog_error = None;
                self.icons.clear();
            }
            Err(err) => self.catalog_error = Some(err),
        }
    }

    fn save(&mut self, settings: DockSettings) {
        match settings.save() {
            Ok(()) => {
                self.settings = settings;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not save dock settings: {error}")),
        }
    }

    fn reset(&mut self) {
        match DockSettings::default().save() {
            Ok(()) => {
                self.settings = DockSettings::default();
                self.load_error = None;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("Could not reset dock settings: {error}")),
        }
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        match self.last_check {
            None => self.refresh(),
            Some(last) if last.elapsed() >= Duration::from_secs(1) => self.sync_settings(),
            _ => {}
        }
        let danger = ui.theme().danger;
        if let Some(error) = self.load_error.clone() {
            ui.card().w_fill().gap(12).children(|ui| {
                ui.text(format!("Could not read dock settings: {error}"))
                    .text_color(danger);
                if ui.button("Reset to defaults").outline().clicked() {
                    self.reset();
                }
            });
            if let Some(error) = &self.error {
                ui.text(error).text_color(danger);
            }
            return;
        }

        let previous = self.settings.clone();
        ui.card().w_fill().gap(6).children(|ui| {
            ui.switch(&mut self.settings.show_desktop_files, "Show files and folders on the desktop");
            ui.text("Drag icons to rearrange them. Hiding them keeps your files and layout.")
                .text_sm()
                .muted();
        });

        ui.card().w_fill().gap(10).children(|ui| {
            ui.switch(&mut self.settings.enabled, "Show dock");
            ui.separator();
            ui.switch(&mut self.settings.auto_hide, "Automatically hide the dock");
            ui.text("Move the pointer to the bottom edge to reveal it.")
                .text_sm()
                .muted();
            ui.separator();
            ui.container(Style::row().w_fill().items_center())
                .children(|ui| {
                    ui.text("Dock size").w_fill();
                    ui.text(format!("{}%", self.settings.size_percent)).muted();
                });
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.icon(IconName::Minus).size(14);
                ui.slider(
                    &mut self.settings.size_percent,
                    MIN_SIZE_PERCENT..=MAX_SIZE_PERCENT,
                )
                .step(5)
                .w_fill();
                ui.icon(IconName::Plus).size(18);
            });
        });
        let mut remove = None;
        let mut add = None;
        let mut insert_at = None;
        let muted = ui.theme().muted_foreground;
        let hover = ui.theme().foreground.alpha(0.06);
        let accent = ui.theme().accent;
        let dragging = ui.drag_payload::<PinApp>().is_some();
        let apps = &self.applications;
        let icons = &mut self.icons;
        let pins = &mut self.settings.pinned_apps;
        let (_, target) = ui.card().w_fill().gap(8).children_with_response(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.icon(IconName::Pin).size(16).text_color(accent);
                ui.heading("Pinned applications").text_size(14);
                ui.spacer();
                ui.text(pins.len().to_string()).muted().text_sm();
            });
            if dragging {
                ui.text("Drop here to pin to the dock")
                    .text_color(accent)
                    .text_sm();
            } else {
                ui.text("Drag to reorder or use Alt + ↑ / ↓.")
                    .text_sm()
                    .muted();
            }
            ui.separator();
            if pins.is_empty() {
                ui.text("Drag an application here or choose Pin below.")
                    .muted();
            }
            ui.reorderable(pins, |id| id.clone())
                .w_fill()
                .gap(2)
                .show(|ui, id, response| {
                    let mut target = ui.drop_target::<PinApp>(response);
                    let position = target.pointer_relative();
                    if let Some(PinApp(app)) = target.drop() {
                        add = Some(app);
                        insert_at = Some((id.clone(), position.is_some_and(|(_, y)| y >= 0.5)));
                    }
                    let name = apps
                        .iter()
                        .find(|a| a.id == *id)
                        .map_or(id.trim_end_matches(".desktop"), |a| a.name.as_str());
                    ui.container(
                        Style::row()
                            .items_center()
                            .w_fill()
                            .gap(12)
                            .px(8)
                            .py(5)
                            .rounded(9)
                            .bg(if position.is_some() {
                                accent.alpha(0.15)
                            } else if response.hovered() {
                                hover
                            } else {
                                hover.alpha(0.)
                            }),
                    )
                    .children(|ui| {
                        ui.icon(IconName::GripVertical).size(16).text_color(muted);
                        app_icon(ui, icons, id, name);
                        ui.text(name).font_medium().w_fill().truncate();
                        if ui
                            .button("Unpin")
                            .icon(IconName::Minus)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip("Unpin from dock")
                            .clicked()
                        {
                            remove = Some(id.clone());
                        }
                    });
                });
        });
        if let Some(PinApp(id)) = ui.drop_target::<PinApp>(&target).drop() {
            add = Some(id);
        }
        let query = &mut self.search;
        let mut refresh = false;
        ui.card().w_fill().gap(10).children(|ui| {
            ui.row().items_center().w_fill().gap(8).children(|ui| {
                ui.heading("Available applications").text_size(14);
                ui.spacer();
                refresh = ui
                    .button("Refresh")
                    .icon(IconName::Refresh)
                    .icon_only()
                    .small()
                    .ghost()
                    .tooltip("Refresh applications")
                    .clicked();
            });
            ui.text_input(query)
                .placeholder("Search applications")
                .w_fill();
            if let Some(error) = &self.catalog_error {
                ui.text(format!("Could not load applications: {error}"))
                    .text_color(danger);
            }
            let needle = query.trim().to_lowercase();
            let available: Vec<_> = apps
                .iter()
                .filter(|a| {
                    !pins.contains(&a.id)
                        && (needle.is_empty()
                            || a.name.to_lowercase().contains(&needle)
                            || a.id.to_lowercase().contains(&needle))
                })
                .collect();
            if available.is_empty() && self.catalog_error.is_none() {
                ui.text(if needle.is_empty() {
                    "All applications are pinned."
                } else {
                    "No matching applications."
                })
                .muted();
            }
            if !available.is_empty() {
                ui.key(&needle, |ui| {
                    ui.list(available.len())
                        .row_height(46)
                        .h((available.len().min(6) * 46) as i32)
                        .show(|ui, i| {
                            let app = available[i];
                            ui.key(&app.id, |ui| {
                                let (_, row) = ui
                                    .container(
                                        Style::row()
                                            .w_fill()
                                            .items_center()
                                            .gap(12)
                                            .px(8)
                                            .py(6)
                                            .rounded(9),
                                    )
                                    .hover(|s| s.bg(hover))
                                    .children_with_response(|ui| {
                                        app_icon(ui, icons, &app.id, &app.name);
                                        ui.text(&app.name).w_fill().truncate();
                                        if ui
                                            .button("Pin")
                                            .icon(IconName::Plus)
                                            .small()
                                            .outline()
                                            .clicked()
                                        {
                                            add = Some(app.id.clone());
                                        }
                                    });
                                ui.drag_source(&row, || PinApp(app.id.clone()));
                            });
                        })
                });
            }
        });
        if let Some(PinApp(id)) = ui.drag_payload::<PinApp>() {
            if let Some(app) = apps.iter().find(|a| a.id == *id) {
                ui.drag_preview(|ui| {
                    ui.row().items_center().gap(8).children(|ui| {
                        app_icon(ui, icons, &app.id, &app.name);
                        ui.text(&app.name).truncate().w(160);
                    });
                });
            }
        }
        if refresh {
            self.refresh();
            return;
        }
        if let Some(id) = remove {
            self.settings.unpin(&id);
        }
        if let Some(id) = add.filter(|id| !self.settings.is_pinned(id)) {
            if let Err(error) = self.settings.pin(&id) {
                self.error = Some(format!("Could not pin application: {error}"));
            } else if let Some((anchor, after)) = insert_at {
                let pins = &mut self.settings.pinned_apps;
                if let Some(index) = pins.iter().position(|x| *x == anchor) {
                    // pin() appends, so shift the new item up to the drop position.
                    pins[index + usize::from(after)..].rotate_right(1);
                }
            }
        }
        if self.settings != previous {
            let next = std::mem::replace(&mut self.settings, previous);
            self.save(next);
        }

        if let Some(error) = &self.error {
            ui.text(error).text_color(danger);
        }
    }
}

fn load_applications() -> Result<Vec<DesktopApplication>, String> {
    let output = Command::new("ferron-apps")
        .arg("--list-applications")
        .output()
        .map_err(|error| format!("could not run ferron-apps: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ferron-apps exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("could not read installed applications: {error}"))
}
