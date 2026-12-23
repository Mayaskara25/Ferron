mod editor;
mod formatter;
mod model;
mod recorder;
mod service;

#[cfg(test)]
mod tests;

use cpui::{Style, Ui};

use editor::{Action, Editor};
use formatter::display_keys;
use model::{Keybind, Trigger};
use service::Service;

#[derive(Default)]
pub struct Keybinds {
    service: Option<Service>,
    bindings: Vec<Keybind>,
    search: String,
    editor: Option<Editor>,
    message: String,
    loaded: bool,
}

impl Keybinds {
    pub fn leave(&mut self) {
        self.editor = None;
    }
    fn reload(&mut self) -> anyhow::Result<()> {
        if self.service.is_none() {
            self.service = Some(Service::new()?);
        }

        let service = self
            .service
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Service unavailable"))?;

        self.bindings = service.reload()?;
        self.editor = None;
        self.message.clear();

        Ok(())
    }

    fn save(&mut self) -> anyhow::Result<()> {
        let editor = self
            .editor
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No shortcut selected"))?;

        let service = self
            .service
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Service unavailable"))?;

        service.update(&editor.binding, &editor.draft, editor.replacing())?;

        self.bindings = service.bindings()?;
        self.editor = None;
        self.message.clear();

        Ok(())
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if !self.loaded {
            self.loaded = true;

            if let Err(error) = self.reload() {
                self.message = error.to_string();
            }
        }

        ui.text("Select a shortcut to record a new key combination.")
            .muted();

        ui.container(Style::row().w_fill().gap(8).items_center())
            .children(|ui| {
                ui.text_input(&mut self.search)
                    .placeholder("Search shortcuts")
                    .disabled(self.editor.is_some())
                    .w_fill();

                if ui
                    .button("Reload")
                    .disabled(self.editor.is_some())
                    .clicked()
                {
                    match self.reload() {
                        Ok(()) => {
                            ui.toast("Shortcuts reloaded").success();
                        }
                        Err(error) => {
                            ui.toast("Unable to reload shortcuts")
                                .description(error.to_string())
                                .danger();
                        }
                    }
                }
            });

        if !self.message.is_empty() {
            ui.text(&self.message).muted().text_sm();
        }

        let query = self.search.trim().to_lowercase();

        let bindings: Vec<&Keybind> = self
            .bindings
            .iter()
            .filter(|binding| visible(binding) && matches_query(binding, &query))
            .collect();

        ui.text(format!("{} shortcuts", bindings.len()))
            .muted()
            .text_sm();

        let mut selected = None;
        let mut action = Action::None;
        if bindings.is_empty() {
            ui.text("No matching shortcuts").muted();
        }
        for group in GROUPS {
            let mut rows = bindings
                .iter()
                .copied()
                .filter(|b| category(b) == group)
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            ui.heading(group).text_size(15);
            ui.card().w_fill().gap(10).children(|ui| {
                for (i, binding) in rows.enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.key(
                        &format!("binding-{}-{}", binding.index, binding.action),
                        |ui| {
                            if let Some(editor) =
                                self.editor.as_mut().filter(|e| e.binding == *binding)
                            {
                                ui.text(&binding.title);
                                action = editor.show(ui, &self.bindings).unwrap_or_else(|err| {
                                    ui.toast(err.to_string());
                                    Action::Cancel
                                });
                            } else if row(ui, binding, self.editor.is_some()) {
                                selected = Some(binding.clone());
                            }
                        },
                    );
                }
            });
        }
        if let Some(binding) = selected {
            match Editor::new(ui, binding) {
                Ok(editor) => self.editor = Some(editor),
                Err(err) => {
                    ui.toast("Cannot record shortcut")
                        .description(err.to_string())
                        .danger();
                }
            }
            ui.request_repaint();
        }
        match action {
            Action::Save => match self.save() {
                Ok(()) => {
                    ui.toast("Shortcut updated")
                        .description("Changes saved to config.kdl.")
                        .success();
                }

                Err(error) => {
                    self.leave();
                    ui.toast("Unable to update shortcut")
                        .description(error.to_string())
                        .danger();
                }
            },

            Action::Cancel => {
                self.editor = None;
            }

            Action::None => {}
        }
    }
}
const GROUPS: [&str; 6] = [
    "Applications",
    "Windows",
    "Workspaces",
    "Displays",
    "Screenshots",
    "System",
];
fn visible(binding: &Keybind) -> bool {
    !binding.keys.split('+').any(|key| key.starts_with("XF86"))
}
fn category(binding: &Keybind) -> &'static str {
    let a = binding.action.as_str();
    if a.contains("screenshot") || binding.title.starts_with("Capture ") {
        GROUPS[4]
    } else if binding.title == "Lock the Screen" {
        GROUPS[5]
    } else if a.starts_with("spawn") {
        GROUPS[0]
    } else if a.contains("workspace") {
        GROUPS[2]
    } else if a.contains("monitor") {
        GROUPS[3]
    } else if a.contains("window") || a.contains("column") || a.starts_with("focus-") {
        GROUPS[1]
    } else {
        GROUPS[5]
    }
}

fn matches_query(binding: &Keybind, query: &str) -> bool {
    query.is_empty()
        || binding.title.to_lowercase().contains(query)
        || display_keys(&binding.keys).to_lowercase().contains(query)
        || binding.keys.to_lowercase().contains(query)
        || binding.action.to_lowercase().contains(query)
        || binding.arguments.join(" ").to_lowercase().contains(query)
}

fn row(ui: &mut Ui<'_>, binding: &Keybind, disabled: bool) -> bool {
    let mut clicked = false;

    let keys = display_keys(&binding.keys);

    ui.container(Style::row().w_fill().gap(12).items_center())
        .children(|ui| {
            ui.container(Style::column().w_fill().gap(4))
                .children(|ui| {
                    ui.text(&binding.title);

                    if binding.trigger == Trigger::Release {
                        ui.text("On key release").muted().text_sm();
                    }
                });

            if ui
                .button(&keys)
                .icon(cpui::IconName::Edit)
                .disabled(disabled)
                .clicked()
            {
                clicked = true;
            }
        });

    clicked
}
