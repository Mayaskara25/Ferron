use crate::compositor_config;
use anyhow::{Context, Result, ensure};
use cpui::Ui;
use kdl::KdlDocument;
use std::{fs, path::PathBuf};

#[derive(Clone, Default, PartialEq)]
struct Device {
    speed: i32,
    profile: Option<&'static str>,
    natural: bool,
    left: bool,
    middle: bool,
    tap: bool,
    drag: Option<bool>,
    typing: bool,
    external: bool,
}

impl Device {
    fn read(doc: &KdlDocument) -> Self {
        let flag = |key: &str| doc.get(key).is_some();
        let speed = doc
            .get_arg("accel-speed")
            .and_then(|v| v.as_f64().or_else(|| v.as_i64().map(|i| i as f64)))
            .unwrap_or_default();
        Self {
            speed: (speed * 100.).round() as i32,
            profile: match doc.get_arg("accel-profile").and_then(|v| v.as_string()) {
                Some("adaptive") => Some("adaptive"),
                Some("flat") => Some("flat"),
                _ => None,
            },
            natural: flag("natural-scroll"),
            left: flag("left-handed"),
            middle: flag("middle-emulation"),
            tap: flag("tap"),
            drag: doc.get_arg("drag").and_then(|v| v.as_bool()),
            typing: flag("dwt"),
            external: flag("disabled-on-external-mouse"),
        }
    }

    fn entries(&self) -> [(&'static str, Option<String>); 9] {
        let flag = |on: bool| on.then(String::new);
        [
            (
                "accel-speed",
                Some(format!(" {:.2}", self.speed as f64 / 100.)),
            ),
            ("accel-profile", self.profile.map(|p| format!(" \"{p}\""))),
            ("natural-scroll", flag(self.natural)),
            ("left-handed", flag(self.left)),
            ("middle-emulation", flag(self.middle)),
            ("tap", flag(self.tap)),
            ("drag", self.drag.map(|v| format!(" {v}"))),
            ("dwt", flag(self.typing)),
            ("disabled-on-external-mouse", flag(self.external)),
        ]
    }

    fn controls(&mut self, ui: &mut Ui<'_>, pad: bool) {
        ui.card().w_fill().gap(12).children(|ui| {
            ui.heading(if pad { "Trackpad" } else { "Mouse" })
                .text_size(16);
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.text("Tracking speed");
                ui.slider(&mut self.speed, -100..=100).step(1).w_fill();
                ui.text(format!("{:+}", self.speed)).muted();
            });
            ui.row().w_fill().items_center().children(|ui| {
                ui.text("Pointer acceleration");
                ui.spacer();
                ui.select(
                    &mut self.profile,
                    &[
                        (None, "Device default"),
                        (Some("adaptive"), "Adaptive"),
                        (Some("flat"), "Flat"),
                    ],
                )
                .w(164);
            });
            ui.separator();
            ui.switch(&mut self.natural, "Natural scrolling");
            ui.switch(&mut self.left, "Swap primary and secondary buttons");
            if pad {
                ui.switch(&mut self.tap, "Tap to click");
                if self.tap {
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text("Tap and drag");
                        ui.spacer();
                        ui.select(
                            &mut self.drag,
                            &[
                                (None, "Device default"),
                                (Some(true), "On"),
                                (Some(false), "Off"),
                            ],
                        )
                        .w(164);
                    });
                }
                ui.switch(&mut self.typing, "Disable while typing");
                ui.switch(&mut self.external, "Disable when a mouse is connected");
            } else {
                ui.switch(&mut self.middle, "Press both buttons for middle click");
            }
        });
    }
}

const DEVICES: [&str; 2] = ["mouse", "touchpad"];

// Refuse ambiguous blocks instead of changing a different device section.
fn section<'a>(doc: &'a KdlDocument, name: &str) -> Result<Option<&'a KdlDocument>> {
    let mut nodes = doc.nodes().iter().filter(|n| n.name().value() == name);
    let Some(node) = nodes.next() else {
        return Ok(None);
    };
    ensure!(
        nodes.next().is_none(),
        "Multiple {name} sections in config.kdl"
    );
    Ok(Some(
        node.children().context("Expected a configuration block")?,
    ))
}

fn read(source: &str) -> Result<[Device; 2]> {
    let doc: KdlDocument = source.parse()?;
    let mut devices = [Device::default(), Device::default()];
    if let Some(input) = section(&doc, "input")? {
        for (name, device) in DEVICES.into_iter().zip(&mut devices) {
            if let Some(block) = section(input, name)? {
                *device = Device::read(block);
            }
        }
    }
    Ok(devices)
}

// Patch only changed settings. Preserve comments, keyboard settings, shortcuts,
// and device options that this page does not expose.
fn update(source: &str, before: &[Device; 2], after: &[Device; 2]) -> Result<String> {
    let doc: KdlDocument = source.parse()?;
    let input = section(&doc, "input")?;
    let mut edits = Vec::new();
    let mut missing = String::new();
    for (i, name) in DEVICES.into_iter().enumerate() {
        if before[i] == after[i] {
            continue;
        }
        let block = input.map(|d| section(d, name)).transpose()?.flatten();
        let mut added = String::new();
        for ((key, old), (_, new)) in before[i].entries().into_iter().zip(after[i].entries()) {
            if old == new {
                continue;
            }
            let text = new.map(|value| format!("{key}{value}"));
            if let Some(node) = block.and_then(|d| d.get(key)) {
                let span = node.span();
                let mut end = span.offset() + span.len();
                if text.is_none() && source[end..].starts_with(';') {
                    end += 1;
                }
                edits.push((span.offset()..end, text.unwrap_or_default()));
            } else if let Some(text) = text {
                added.push_str(&format!("\n        {text}"));
            }
        }
        if !added.is_empty() {
            if let Some(block) = block {
                let at = block.span().offset();
                if !source[at..].starts_with('\n') {
                    added.push('\n');
                }
                edits.push((at..at, added));
            } else {
                missing.push_str(&format!("\n    {name} {{{added}\n    }}"));
            }
        }
    }
    if !missing.is_empty() {
        if let Some(input) = input {
            let at = input.span().offset();
            edits.push((at..at, format!("{missing}\n")));
        } else {
            edits.push((
                source.len()..source.len(),
                format!("\ninput {{{missing}\n}}\n"),
            ));
        }
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse((range.start, range.end)));
    let mut updated = source.to_owned();
    for (range, text) in edits {
        updated.replace_range(range, &text);
    }
    ensure!(
        &read(&updated)? == after,
        "Could not verify the new pointer settings"
    );
    Ok(updated)
}

struct Config {
    path: PathBuf,
    source: String,
    saved: [Device; 2],
    draft: [Device; 2],
}

impl Config {
    fn load() -> Result<Self> {
        let path = compositor_config::path()?;
        let source =
            fs::read_to_string(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        let saved = read(&source)?;
        Ok(Self {
            path,
            source,
            draft: saved.clone(),
            saved,
        })
    }
    fn apply(&mut self) -> Result<()> {
        let updated = update(&self.source, &self.saved, &self.draft)?;
        compositor_config::save(&self.path, &self.source, &updated, "config.kdl.pointer.bak")?;
        self.source = updated;
        self.saved = self.draft.clone();
        Ok(())
    }
}

pub struct Pointer {
    config: Result<Config>,
    message: String,
}

impl Pointer {
    pub fn load() -> Self {
        Self {
            config: Config::load(),
            message: String::new(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        match &mut self.config {
            Ok(config) => {
                ui.text("Settings apply to all devices of each type. Some options depend on hardware support.").muted().text_sm();
                let previous = config.draft.clone();
                for (i, device) in config.draft.iter_mut().enumerate() {
                    ui.key(DEVICES[i], |ui| device.controls(ui, i == 1));
                }
                if previous != config.draft {
                    self.message.clear();
                }
                let changed = config.draft != config.saved;
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    if ui.button("Revert").outline().disabled(!changed).clicked() {
                        config.draft = config.saved.clone();
                        self.message.clear();
                    }
                    ui.spacer();
                    if ui.button("Apply").primary().disabled(!changed).clicked() {
                        self.message = match config.apply() {
                            Ok(()) => "Pointer settings saved.".into(),
                            Err(e) => format!("{e:#}"),
                        };
                    }
                });
                if !self.message.is_empty() {
                    ui.text(&self.message);
                }
            }
            Err(e) => {
                ui.text(format!("{e:#}"));
            }
        }
        if ui.button("Reload from disk").outline().clicked() {
            *self = Self::load();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjusts_both_devices_without_rewriting_other_options() {
        let source = r#"input {
    keyboard { repeat-rate 32; }
    mouse { natural-scroll; accel-speed 0.20; }
    touchpad {
        // Keep this comment
        tap
        pinch-sensitivity 1.25
    }
}
binds { Mod+Q { close-window; }; }
"#;
        let saved = read(source).unwrap();
        assert_eq!(saved[0].speed, 20);
        assert!(saved[0].natural && saved[1].tap);
        let mut draft = saved.clone();
        draft[0].natural = false;
        draft[0].speed = -50;
        draft[1].typing = true;
        draft[1].drag = Some(false);
        let result = update(source, &saved, &draft).unwrap();
        assert!(result.contains("accel-speed -0.50"));
        assert!(result.contains("drag false"));
        assert!(result.contains("// Keep this comment"));
        assert!(result.contains("pinch-sensitivity 1.25"));
        assert!(result.contains("keyboard { repeat-rate 32; }"));
        assert!(result.ends_with("binds { Mod+Q { close-window; }; }\n"));
    }

    #[test]
    fn adds_missing_sections_and_restores_device_defaults() {
        for source in ["", "input {}\n", "input { mouse {}; }\n"] {
            let saved = read(source).unwrap();
            let mut draft = saved.clone();
            draft[0].profile = Some("flat");
            draft[1].tap = true;
            let updated = update(source, &saved, &draft).unwrap();
            let restored = update(&updated, &draft, &saved).unwrap();
            assert!(!restored.contains("accel-profile"));
            assert!(!restored.contains("tap\n"));
        }
    }
}
