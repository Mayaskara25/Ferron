use super::{formatter::display_keys, model::Keybind, recorder::Recorder, service::canonical};
use cpui::{Style, Ui};

pub struct Editor {
    pub binding: Keybind,
    pub draft: String,
    recorder: Option<Recorder>,
    conflict: Option<String>,
}
pub enum Action {
    None,
    Save,
    Cancel,
}

impl Editor {
    pub fn new(ui: &mut Ui<'_>, binding: Keybind) -> anyhow::Result<Self> {
        ui.clear_focus();
        Ok(Self {
            binding,
            draft: String::new(),
            recorder: Some(Recorder::start(ui)?),
            conflict: None,
        })
    }
    pub fn show(&mut self, ui: &mut Ui<'_>, bindings: &[Keybind]) -> anyhow::Result<Action> {
        let mut action = Action::None;
        if let Some(recorder) = &mut self.recorder {
            ui.clear_focus();
            if let Some(keys) = recorder.poll()? {
                self.recorder = None;
                let wanted = canonical(&keys);
                if wanted == canonical(&self.binding.keys) {
                    return Ok(Action::Cancel);
                }
                self.draft = keys;
                self.conflict = bindings
                    .iter()
                    .find(|b| b.index != self.binding.index && canonical(&b.keys) == wanted)
                    .map(|b| b.title.clone());
                if self.conflict.is_none() {
                    return Ok(Action::Save);
                }
                ui.request_repaint();
                return Ok(Action::None);
            }
            let preview = recorder.preview();
            ui.heading("Recording shortcut").text_size(15);
            ui.text(if preview.is_empty() {
                "Press a key combination".into()
            } else {
                display_keys(&preview)
            })
            .text_size(18);
            ui.text("Release the key to save. Press Esc to cancel.")
                .muted()
                .text_sm();
            ui.request_repaint_after(std::time::Duration::from_millis(24));
        }
        if let Some(other) = &self.conflict {
            ui.heading("Shortcut already assigned").text_size(15);
            ui.text(format!(
                "{} is assigned to {}. Move it here and leave the previous action unassigned?",
                display_keys(&self.draft),
                other
            ));
        }
        ui.container(Style::row().w_fill().gap(8)).children(|ui| {
            if ui.button("Cancel").clicked() {
                action = Action::Cancel;
            }
            if self.conflict.is_some() && ui.button("Reassign").clicked() {
                action = Action::Save;
            }
        });
        Ok(action)
    }
    pub fn replacing(&self) -> bool {
        self.conflict.is_some()
    }
}
