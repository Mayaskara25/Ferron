
use cpui::{IconName, Style, Ui};

use crate::{
    extension,
    extension_settings::{self, Configure},
};

#[path = "../../ferron-shell/src/bar/preferences.rs"]
mod preferences;

use preferences::{DEFAULT, Item, Preferences, save};

#[derive(Default)]
pub struct TopBar {
    prefs: Option<Preferences>,
    search: String,
    configure: Configure,
    error: Option<String>,
}

fn label(item: Item, market: &crate::market::Market) -> (String, IconName) {
    let (name, icon) = match item {
        Item::Tray => ("Application tray", IconName::Monitor),
        Item::Network => ("Wi-Fi & Ethernet", IconName::Globe),
        Item::Battery => ("Battery", IconName::Battery),
        Item::Controls => ("Control Center", IconName::Settings),
        Item::Extension(id) => (
            market.manifest(id).map_or(id, |m| m.name.as_str()),
            IconName::Layers,
        ),
    };

    (name.to_owned(), icon)
}

/// Shows the picture of an extension, or an icon for everything else.
fn picture(
    ui: &mut Ui,
    item: Item,
    icon: IconName,
    market: &mut crate::market::Market,
) {
    let dark = ui.theme().is_dark();

    if let Item::Extension(id) = item
        && let Some(bitmap) = market.preview(id, dark)
    {
        let (w, h) = bitmap.size();
        ui.image(bitmap).size(w as f32 / 2., h as f32 / 2.);
    } else {
        ui.icon(icon).size(18);
    }
}

impl TopBar {
    pub fn show(&mut self, ui: &mut Ui, market: &mut crate::market::Market) {
        let prefs = self.prefs.get_or_insert_with(|| {
            preferences::load().unwrap_or_else(|e| {
                self.error = Some(e.to_string());
                Preferences::default()
            })
        });

        let before = prefs.clone();

        ui.card().w_fill().gap(8).children(|ui| {
            ui.switch(
                &mut prefs.show_app_menu,
                "Show active app and menu",
            );
        });

        let items = &mut prefs.items;
        let mut remove = None;
        let mut uninstall = None;
        let mut configure = None;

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
                    let (name, icon) = label(*item, market);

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
                        ui.icon(IconName::GripVertical)
                            .size(16)
                            .text_color(muted);

                        picture(ui, *item, icon, market);

                        ui.text(&name).font_medium().w_fill();

                        if let Item::Extension(id) = *item {
                            if market.installing(id) {
                                ui.text("Installing…")
                                    .muted()
                                    .text_sm();
                            } else if !market.installed(id) {
                                if ui.button("Install").small().clicked() {
                                    market.install(id);
                                }
                            } else {
                                if market.update_available(id)
                                    && ui.button("Update")
                                        .small()
                                        .primary()
                                        .clicked()
                                {
                                    market.install(id);
                                }

                                if market
                                    .manifest(id)
                                    .is_some_and(|m| {
                                        !m.settings.is_empty()
                                            || !m.actions.is_empty()
                                    })
                                    && ui.button("Configure")
                                        .small()
                                        .ghost()
                                        .clicked()
                                {
                                    configure = Some(id);
                                }

                                if ui.button("Uninstall")
                                    .small()
                                    .ghost()
                                    .clicked()
                                {
                                    uninstall = Some((*item, id));
                                }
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
                ui.icon(IconName::Lock)
                    .size(16)
                    .text_color(muted);

                ui.text("Date & Time").font_medium();

                ui.spacer();

                ui.text("Fixed on the right")
                    .text_sm()
                    .muted();
            });
        });

        if let Some(item) = remove {
            items.retain(|i| *i != item);
        }

        let extensions = market.list("topbar", "");

        let available: Vec<Item> = DEFAULT
            .into_iter()
            .chain(
                extensions
                    .iter()
                    .filter_map(|m| {
                        Some(Item::Extension(extension::intern(&m.id)?))
                    }),
            )
            .filter(|item| !items.contains(item))
            .collect();

        if !available.is_empty() {
            ui.card().w_fill().gap(8).children(|ui| {
                ui.heading("Available add-ons").text_size(14);

                ui.text_input(&mut self.search)
                    .icon(IconName::Search)
                    .placeholder("Search add-ons")
                    .w_fill();

                let query = self.search.trim().to_lowercase();
                let matches = market.list("topbar", &query);

                for item in available {
                    let (name, icon) = label(item, market);

                    let found = matches
                        .iter()
                        .any(|m| m.id == item.name());

                    if !found && !name.to_lowercase().contains(&query) {
                        continue;
                    }

                    let id = match item {
                        Item::Extension(id) => Some(id),
                        _ => None,
                    };

                    let install = id.filter(|id| !market.installed(id));

                    ui.key(item.name(), |ui| {
                        ui.row()
                            .items_center()
                            .w_fill()
                            .gap(12)
                            .children(|ui| {
                                picture(ui, item, icon, market);

                                ui.text(&name).w_fill();

                                if let Some(id) =
                                    id.filter(|id| market.installed(id))
                                    && ui.button("Uninstall")
                                        .small()
                                        .ghost()
                                        .clicked()
                                {
                                    uninstall = Some((item, id));
                                }

                                if ui
                                    .button(if install.is_some() {
                                        "Install"
                                    } else {
                                        "Add"
                                    })
                                    .icon(IconName::Plus)
                                    .small()
                                    .clicked()
                                {
                                    if let Some(id) = install {
                                        market.install(id);
                                    }

                                    items.push(item);
                                }
                            });
                    });
                }
            });
        }

        for item in items.iter() {
            if let Some(error) = market.error(item.name()) {
                ui.text(format!(
                    "{}: {error}",
                    label(*item, market).0
                ))
                .muted()
                .text_sm();
            }
        }

        market.status(ui);

        if let Some(id) = configure {
            self.error = self.configure.open(ui, id).err();
        }

        self.configure.show(ui, market);

        if let Some((item, id)) = uninstall {
            prefs.items.retain(|i| *i != item);

            if let Err(error) = save(prefs) {
                *prefs = before;
                self.error = Some(error.to_string());
            } else {
                self.error = extension_settings::uninstall(market, id).err();
            }

            ui.request_repaint();
        } else if before != *prefs {
            self.error = save(prefs).err().map(|e| {
                *prefs = before;
                e.to_string()
            });
        }

        if let Some(e) = &self.error {
            ui.text(format!("Top bar settings unavailable ({e})"));
        }
    }
}
