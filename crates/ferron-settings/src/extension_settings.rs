//! Placement, settings and actions of one extension.
#[path = "widget_settings.rs"]
mod preferences;
use crate::market::Market;
use cpui::Ui;
pub use preferences::Widgets;

const DIALOG: &str = "extension-settings";

#[derive(Default)]
pub struct Configure {
    open: Option<(String, Widgets)>,
    error: Option<String>,
}

impl Configure {
    pub fn open(&mut self, ui: &mut Ui, id: &str) -> Result<(), String> {
        let widgets = Widgets::load().map_err(|e| e.to_string())?;
        self.open = Some((id.into(), widgets));
        self.error = None;
        ui.open_dialog(DIALOG);
        Ok(())
    }

    pub fn show(&mut self, ui: &mut Ui, market: &mut Market) {
        let Some((id, widgets)) = &mut self.open else {
            return;
        };
        let Some(manifest) = market.manifest(id).cloned() else {
            return;
        };
        let error = &mut self.error;
        ui.dialog(DIALOG).title(&manifest.name).children(|ui| {
            ui.text(&manifest.description).text_sm().muted().w_fill();
            let placement = widgets.0.entry(id.clone()).or_default();
            for setting in &manifest.settings {
                let value = placement.settings.entry(setting.key.clone()).or_default();
                ui.key(&setting.key, |ui| {
                    ui.text_input(value).placeholder(&setting.label).w_fill();
                });
            }
            if manifest.kind == "widget" {
                ui.switch(&mut placement.desktop, "Desktop");
                ui.switch(&mut placement.center, "Notification Center");
            }
            if market.installing(id) {
                ui.text("Installing…").text_sm().muted();
            } else if let Some(error) = market.error(id) {
                ui.text(error).text_sm();
            } else if market.installed(id) && !manifest.actions.is_empty() {
                ui.separator();
                ui.row().gap(8).children(|ui| {
                    for action in &manifest.actions {
                        let clicked = ui.key(&action.id, |ui| {
                            ui.button(&action.label).small().outline().clicked()
                        });
                        if clicked {
                            market.action(id, &action.id);
                        }
                    }
                });
            }
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.spacer();
                if ui.button("Cancel").clicked() {
                    ui.close_dialog(DIALOG);
                }
                if ui.button("Done").primary().clicked() {
                    let placement = widgets.0.entry(id.clone()).or_default();
                    for value in placement.settings.values_mut() {
                        *value = value.trim().to_owned();
                    }
                    let shown = manifest.kind == "topbar" || placement.desktop || placement.center;
                    let missing = manifest.settings.iter().find(|s| {
                        let value = &placement.settings[&s.key];
                        shown && (s.required && value.is_empty() || value.len() > 256)
                    });
                    if let Some(setting) = missing {
                        *error = Some(format!("Check the value for {}.", setting.label));
                        return;
                    }
                    match widgets.save() {
                        Ok(()) => {
                            *error = None;
                            ui.close_dialog(DIALOG);
                        }
                        Err(e) => *error = Some(e.to_string()),
                    }
                }
            });
            if let Some(error) = error {
                ui.text(&*error).muted();
            }
        });
    }
}

/// Hides an extension everywhere and removes its files.
pub fn uninstall(market: &mut Market, id: &str) -> Result<(), String> {
    Widgets::load()
        .and_then(|mut widgets| {
            if widgets.0.remove(id).is_some() {
                widgets.save()?;
            }
            market.uninstall(id)
        })
        .map_err(|e| e.to_string())
}
