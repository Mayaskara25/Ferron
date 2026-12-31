use cpui::{IconName, Style, Ui};
use std::{fs, io};
#[path = "../../ferron-shell/src/bar/preferences.rs"]
mod preferences;
use preferences::{DEFAULT, Item};

#[derive(Default)]
pub struct TopBar {
    items: Option<Vec<Item>>,
    search: String,
    error: Option<String>,
}

fn label(item: Item) -> (&'static str, IconName) {
    match item {
        Item::Tray => ("Application tray", IconName::Monitor),
        Item::Network => ("Wi-Fi & Ethernet", IconName::Globe),
        Item::Battery => ("Battery", IconName::Battery),
        Item::Controls => ("Control Center", IconName::Settings),
        Item::Cpu => ("CPU usage", IconName::Cpu),
        Item::Ram => ("RAM usage", IconName::Layers),
        Item::Claude => ("Claude Code · 5h & weekly resets", IconName::Clock),
        Item::Codex => ("Codex · 5h & weekly resets", IconName::Clock),
    }
}

fn save(items: &[Item]) -> io::Result<()> {
    let path = preferences::path();
    fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec(items)?)?;
    fs::rename(temp, path)
}

impl TopBar {
    pub fn show(&mut self, ui: &mut Ui, market: &mut crate::market::Market) {
        let items = self.items.get_or_insert_with(|| {
            preferences::load().unwrap_or_else(|e| {
                self.error = Some(e.to_string());
                DEFAULT.to_vec()
            })
        });
        let before = items.clone();
        let mut remove = None;
        let mut uninstall = None;
        let muted = ui.theme().muted_foreground;
        let hover = ui.theme().foreground.alpha(0.06);
        ui.card().w_fill().gap(8).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading("Status icons").text_size(14);
                ui.spacer();
                if ui.button("Restore defaults").small().clicked() {
                    *items = DEFAULT.to_vec();
                }
            });
            ui.text("Drag to set the order from left to right.")
                .muted()
                .text_sm();
            ui.separator();
            ui.reorderable(items, |i| *i)
                .w_fill()
                .gap(2)
                .show(|ui, item, response| {
                    let (name, icon) = label(*item);
                    ui.container(
                        Style::row()
                            .items_center()
                            .w_fill()
                            .gap(12)
                            .px(8)
                            .py(5)
                            .rounded(9)
                            .bg(if response.hovered() {
                                hover
                            } else {
                                hover.alpha(0.)
                            }),
                    )
                    .children(|ui| {
                        ui.icon(IconName::GripVertical).size(16).text_color(muted);
                        if *item == Item::Claude {
                            crate::claude::icon(ui);
                        } else {
                            ui.icon(icon).size(18);
                        }
                        ui.text(name).font_medium().w_fill();
                        if let Some(id) = item.extension() {
                            if ui.button("Uninstall").small().ghost().clicked() {
                                uninstall = Some((*item, id));
                            }
                        }
                        if ui
                            .button("Remove")
                            .icon(IconName::Minus)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip("Remove from top bar")
                            .clicked()
                        {
                            remove = Some(*item);
                        }
                    });
                });
            ui.separator();
            ui.row().items_center().w_fill().gap(12).children(|ui| {
                ui.icon(IconName::Lock).size(16).text_color(muted);
                ui.text("Date & Time").font_medium();
                ui.spacer();
                ui.text("Fixed on the right").text_sm().muted();
            });
        });
        if let Some(item) = remove {
            items.retain(|i| *i != item);
        }
        let available =
            DEFAULT
                .into_iter()
                .chain([Item::Cpu, Item::Ram, Item::Codex, Item::Claude]);
        if available.clone().any(|item| !items.contains(&item)) {
            ui.card().w_fill().gap(8).children(|ui| {
                ui.heading("Available add-ons").text_size(14);
                ui.text_input(&mut self.search)
                    .icon(IconName::Search)
                    .placeholder("Search add-ons")
                    .w_fill();
                let query = self.search.trim().to_lowercase();
                for item in available {
                    if items.contains(&item) {
                        continue;
                    }
                    let (label, icon) = label(item);
                    let id = item.extension();
                    let name = id.map_or(label, |id| market.name(id)).to_owned();
                    if !name.to_lowercase().contains(&query)
                        && !label.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let install = id.filter(|id| !market.installed(id));
                    ui.row().items_center().w_fill().gap(12).children(|ui| {
                        if item == Item::Claude {
                            crate::claude::icon(ui);
                        } else {
                            ui.icon(icon).size(18);
                        }
                        ui.text(&name).w_fill();
                        if let Some(id) = id.filter(|id| market.installed(id)) {
                            if ui.key(("uninstall", id), |ui| {
                                ui.button("Uninstall").small().ghost().clicked()
                            }) {
                                uninstall = Some((item, id));
                            }
                        }
                        if ui.key(label, |ui| {
                            ui.button(if install.is_some() { "Install" } else { "Add" })
                                .icon(IconName::Plus)
                                .small()
                                .clicked()
                        }) {
                            if let Some(id) = install {
                                if let Err(e) = market.install(id) {
                                    self.error = Some(e.to_string());
                                    return;
                                }
                            }
                            items.push(item);
                        }
                    });
                }
            });
        }
        if items.contains(&Item::Claude) {
            crate::claude::connection(ui);
        }
        market.additional(ui, "topbar", &self.search.trim().to_lowercase());
        if let Some((item, id)) = uninstall {
            items.retain(|i| *i != item);
            if let Err(error) = save(items) {
                *items = before;
                self.error = Some(error.to_string());
            } else {
                self.error = market.uninstall(id).err().map(|e| e.to_string());
            }
            ui.request_repaint();
        } else if before != *items {
            self.error = save(items).err().map(|e| {
                *items = before;
                e.to_string()
            });
        }
        if let Some(e) = &self.error {
            ui.text(format!("Top bar settings unavailable ({e})"));
        }
    }
}
