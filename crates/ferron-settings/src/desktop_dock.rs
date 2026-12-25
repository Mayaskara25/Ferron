use cpui::{IconName, Style, Ui};
#[path = "../../ferron-shell/src/dock_settings.rs"]
mod preferences;
use preferences::{DockSettings, MAX_SIZE_PERCENT, MIN_SIZE_PERCENT};

pub struct DesktopDock {
    settings: DockSettings,
    load_error: Option<String>,
    error: Option<String>,
}

impl Default for DesktopDock {
    fn default() -> Self {
        match DockSettings::load() {
            Ok(settings) => Self {
                settings,
                load_error: None,
                error: None,
            },
            Err(error) => Self {
                settings: DockSettings::default(),
                load_error: Some(error.to_string()),
                error: None,
            },
        }
    }
}

impl DesktopDock {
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
        let danger = ui.theme().danger;
        ui.heading("Desktop & Dock").text_size(16);
        ui.text("Choose how the bottom dock appears on your displays.")
            .muted();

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

        let previous = self.settings;
        ui.card().w_fill().gap(14).children(|ui| {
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
            ui.slider(
                &mut self.settings.size_percent,
                MIN_SIZE_PERCENT..=MAX_SIZE_PERCENT,
            )
            .step(5);
            ui.container(Style::row().w_fill().items_center().gap(8))
                .children(|ui| {
                    ui.icon(IconName::Minus);
                    ui.text("Smaller").muted().text_sm();
                    ui.spacer();
                    ui.text("Larger").muted().text_sm();
                    ui.icon(IconName::Plus);
                });
        });

        if self.settings != previous {
            let next = self.settings;
            self.settings = previous;
            self.save(next);
        }

        if let Some(error) = &self.error {
            ui.text(error).text_color(danger);
        }
    }
}
