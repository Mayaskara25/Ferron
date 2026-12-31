use cpui::{IconName, Style, Ui};
#[path = "widget_settings.rs"]
mod preferences;
use preferences::Widgets;

#[derive(Clone, Copy, Default, PartialEq)]
enum Widget {
    #[default]
    Calendar,
    Weather,
    Codex,
    Claude,
}

#[derive(Default)]
pub struct Gallery {
    search: String,
    widget: Widget,
    draft: Option<Widgets>,
    error: Option<String>,
}

const PLACEMENT: &str = "widget-placement";

#[path = "../../../../ferron-extension/extensions/crates/calendar-widget/src/preview.rs"]
mod calendar;
#[path = "../../../../ferron-extension/extensions/crates/codex-widget/src/preview.rs"]
mod codex;
#[path = "../../../../ferron-extension/extensions/crates/claude-widget/src/preview.rs"]
mod claude;
#[path = "../../../../ferron-extension/extensions/crates/weather-widget/src/preview.rs"]
mod weather;

fn preview_height() -> i32 {
    52 + calendar::current_month().map_or(5, |month| month.rows()) * 20
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui, market: &mut crate::market::Market) {
        ui.text_input(&mut self.search)
            .icon(IconName::Search)
            .placeholder("Search widgets")
            .w_fill();
        let query = self.search.trim().to_lowercase();
        let calendar = market
            .name("calendar-widget")
            .to_lowercase()
            .contains(&query)
            || "calendar month date".contains(&query);
        let weather = market
            .name("weather-widget")
            .to_lowercase()
            .contains(&query)
            || "weather forecast temperature".contains(&query);
        let codex = market.name("codex-widget").to_lowercase().contains(&query)
            || "codex usage quota limit 5h weekly reset".contains(&query);
        let claude = market.name("claude-widget").to_lowercase().contains(&query)
            || "claude code usage quota limit 5h weekly reset".contains(&query);
        let mut selected = None;
        let mut uninstall = None;
        ui.container(Style::row().w_fill().flex_wrap().gap(16))
            .children(|ui| {
                for (visible, id, widget, width, preview) in [
                    (
                        calendar,
                        "calendar-widget",
                        Widget::Calendar,
                        176,
                        calendar::preview as fn(&mut Ui) -> bool,
                    ),
                    (claude, "claude-widget", Widget::Claude, 176, claude::preview),
                    (codex, "codex-widget", Widget::Codex, 176, codex::preview),
                    (
                        weather,
                        "weather-widget",
                        Widget::Weather,
                        368,
                        weather::preview,
                    ),
                ] {
                    if !visible {
                        continue;
                    }
                    ui.key(id, |ui| {
                        ui.column().w(width).items_center().gap(6).children(|ui| {
                            let clicked = preview(ui);
                            ui.text(market.name(id)).font_medium().text_sm();
                            let installed = market.installed(id);
                            let action = if installed { "Configure" } else { "Install" };
                            ui.row().items_center().gap(4).children(|ui| {
                                if ui.button(action).small().clicked() || (clicked && installed) {
                                    selected = Some((widget, id));
                                }
                                if installed && ui.button("Uninstall").small().ghost().clicked() {
                                    uninstall = Some((widget, id));
                                }
                            });
                        });
                    });
                }
            });
        let more = market.additional(ui, "widget", &query);
        if !more && !calendar && !weather && !codex && !claude {
            ui.text("No matching widgets").muted();
        }
        if let Some((widget, id)) = uninstall {
            self.error = Widgets::load()
                .and_then(|mut settings| {
                    match widget {
                        Widget::Calendar => {
                            settings.center = false;
                            settings.desktop = false;
                        }
                        Widget::Claude => {
                            settings.claude_desktop = false;
                            settings.claude_center = false;
                        }
                        Widget::Codex => {
                            settings.codex_center = false;
                            settings.codex_desktop = false;
                        }
                        Widget::Weather => {
                            settings.weather_center = false;
                            settings.weather_desktop = false;
                            settings.city.clear();
                        }
                    }
                    settings.save()?;
                    market.uninstall(id)
                })
                .err()
                .map(|e| e.to_string());
            self.draft = None;
            ui.request_repaint();
        }
        if let Some((widget, id)) = selected {
            self.widget = widget;
            match Widgets::load().and_then(|current| {
                if !market.installed(id) {
                    current.save()?;
                    market.install(id)?;
                }
                Ok(current)
            }) {
                Ok(current) => {
                    self.draft = Some(current);
                    self.error = None;
                    ui.open_dialog(PLACEMENT);
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(draft) = &mut self.draft {
            ui.dialog(PLACEMENT)
                .title(match self.widget {Widget::Calendar=>"Calendar",Widget::Weather=>"Weather",Widget::Codex=>"Codex usage",Widget::Claude=>"Claude Code usage"})
                .children(|ui| {
                    if self.widget==Widget::Claude {
                        ui.switch(&mut draft.claude_desktop,"Desktop");
                        ui.switch(&mut draft.claude_center,"Notification Center");
                        ui.separator();
                        crate::claude::connection(ui);
                    } else if self.widget==Widget::Codex {
                        ui.text("Shows the percentage left and reset time for each limit from local Codex session logs. Refreshes every minute.").text_sm().muted().w_fill();
                        ui.switch(&mut draft.codex_desktop,"Desktop");
                        ui.switch(&mut draft.codex_center,"Notification Center");
                    } else if self.widget==Widget::Weather {
                        ui.text_input(&mut draft.city).placeholder("City").w_fill();
                        ui.text("Weather in °C via Open-Meteo. Your city is sent when enabled.")
                            .text_sm()
                            .muted()
                            .w_fill();
                        ui.switch(&mut draft.weather_desktop, "Desktop");
                        ui.switch(&mut draft.weather_center, "Notification Center");
                    } else {
                        ui.switch(&mut draft.desktop, "Desktop");
                        ui.switch(&mut draft.center, "Notification Center");
                    }
                    ui.row().w_fill().items_center().gap(8).children(|ui| {
                        ui.spacer();
                        if ui.button("Cancel").clicked() {
                            ui.close_dialog(PLACEMENT);
                        }
                        if ui.button("Done").primary().clicked() {
                            draft.city = draft.city.trim().to_owned();
                            if self.widget==Widget::Weather
                                && (draft.weather_center || draft.weather_desktop)
                                && !(2..=96).contains(&draft.city.chars().count())
                            {
                                self.error = Some("Enter a city name.".into());
                                return;
                            }
                            match draft.save() {
                                Ok(()) => {
                                    self.error = None;
                                    ui.close_dialog(PLACEMENT);
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        }
                    });
                    if let Some(error) = &self.error {
                        ui.text(error).muted();
                    }
                });
        }
        if let Some(error) = &self.error {
            ui.text(format!("Widget settings unavailable ({error})"));
        }
    }
}
