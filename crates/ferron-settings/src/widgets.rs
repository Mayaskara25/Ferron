use crate::{
    extension_settings::{self, Configure},
    market::Market,
};
use cpui::{IconName, Style, Ui};

#[derive(Default)]
pub struct Gallery {
    search: String,
    configure: Configure,
    error: Option<String>,
}

/// Previews are drawn at two pixels per logical pixel. Show them a bit smaller.
const PREVIEW: f32 = 0.83 / 2.;

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui, market: &mut Market) {
        ui.text_input(&mut self.search)
            .icon(IconName::Search)
            .placeholder("Search widgets")
            .w_fill();
        let query = self.search.trim().to_lowercase();
        let dark = ui.theme().is_dark();
        let empty = ui.theme().foreground.alpha(0.06);
        let items = market.list("widget", &query);
        let mut configure = None;
        let mut uninstall = None;
        ui.container(Style::row().w_fill().flex_wrap().gap(16))
            .children(|ui| {
                for m in &items {
                    let size = market.preview(&m.id, dark).map(|b| {
                        let (w, h) = b.size();
                        (w as f32 * PREVIEW, h as f32 * PREVIEW)
                    });
                    let (width, height) = size.unwrap_or((176., 151.));
                    ui.key(&m.id, |ui| {
                        ui.column().w(width).items_center().gap(6).children(|ui| {
                            if let Some(bitmap) = market.preview(&m.id, dark) {
                                ui.image(bitmap).size(width, height).alt(&m.name);
                            } else {
                                ui.container(
                                    Style::column().w(width).h(height).rounded(18).bg(empty),
                                );
                            }
                            ui.text(&m.name).font_medium().text_sm();
                            ui.row().items_center().gap(4).children(|ui| {
                                if market.installing(&m.id) {
                                    ui.text("Installing…").muted().text_sm();
                                } else if market.installed(&m.id) {
                                    if market.update_available(&m.id)
                                        && ui.button("Update").small().primary().clicked()
                                    {
                                        market.install(&m.id);
                                    }
                                    if ui.button("Configure").small().clicked() {
                                        configure = Some(m.id.clone());
                                    }
                                    if ui.button("Uninstall").small().ghost().clicked() {
                                        uninstall = Some(m.id.clone());
                                    }
                                } else if ui.button("Install").small().clicked() {
                                    market.install(&m.id);
                                    configure = Some(m.id.clone());
                                }
                            });
                            if let Some(error) = market.error(&m.id) {
                                ui.text(error).muted().text_sm().w_fill();
                            }
                        });
                    });
                }
            });
        if items.is_empty() && !query.is_empty() {
            ui.text("No matching widgets").muted();
        }
        market.status(ui);
        if let Some(id) = uninstall {
            self.error = extension_settings::uninstall(market, &id).err();
            ui.request_repaint();
        }
        if let Some(id) = configure {
            self.error = self.configure.open(ui, &id).err();
        }
        self.configure.show(ui, market);
        if let Some(error) = &self.error {
            ui.text(format!("Widget settings unavailable ({error})"));
        }
    }
}
