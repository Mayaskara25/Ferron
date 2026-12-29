use cpui::{Color, CursorIcon, Font, IconName, Key, Rect, Ui};
#[path = "widget_settings.rs"]
mod preferences;
use preferences::Widgets;

#[derive(Default)]
pub struct Gallery {
    search: String,
    weather: bool,
    draft: Option<Widgets>,
    error: Option<String>,
}

const PLACEMENT: &str = "widget-placement";

fn preview(ui: &mut Ui) -> bool {
    // The preview uses the local calendar without a second time library or helper process.
    let mut date = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r initializes the caller-owned tm on success.
    let date = unsafe {
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, date.as_mut_ptr()).is_null() {
            return false;
        }
        date.assume_init()
    };
    let month = preferences::Month::new(
        date.tm_year + 1900,
        date.tm_mon as u32 + 1,
        date.tm_mday as u32,
        (date.tm_wday as u32 + 6) % 7,
    );
    let dark = ui.theme().is_dark();
    let fg = ui.theme().foreground;
    let muted = ui.theme().muted_foreground;
    let accent = Color::hex(0xf63741);
    let height = 52 + month.rows() * 20;
    let response = ui
        .canvas(176, height)
        .focusable()
        .keys(&[Key::Enter, Key::Space])
        .aria_label("Choose where to show Calendar")
        .paint(|p| {
            p.rounded(
                Rect::new(0., 0., 176., height as f32),
                18.,
                Color::hex(if dark { 0x29292c } else { 0xf1f2f6 }),
            );
            p.text(Font::ui(11.), (15., 9.), month.title, accent);
            month.cells(|col, row, text, active| {
                let x = 22. + 22. * col as f32;
                let y = 35. + 20. * row as f32;
                if active {
                    p.rounded(Rect::new(x - 9., y - 9., 18., 18.), 9., accent);
                }
                let color = if active {
                    Color::hex(0xffffff)
                } else if col >= 5 {
                    muted
                } else {
                    fg
                };
                let w = p.measure(Font::ui(11.), text);
                p.text(Font::ui(11.), (x - w * 0.5, y - 6.5), text, color);
            });
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
        || ui.key_pressed_on(&response, Key::Enter)
        || ui.key_pressed_on(&response, Key::Space)
}

fn weather_preview(ui: &mut Ui) -> bool {
    let r = ui
        .canvas(352, 140)
        .focusable()
        .keys(&[Key::Enter, Key::Space])
        .aria_label("Choose where to show Weather")
        .paint(|p| {
            let white = Color::hex(0xffffff);
            p.rounded(Rect::new(0., 0., 352., 140.), 18., Color::hex(0x265783));
            p.rounded(Rect::new(274., 21., 49., 49.), 25., Color::hex(0xffd474));
            p.rounded(Rect::new(245., 49., 62., 25.), 13., white);
            p.rounded(Rect::new(258., 35., 37., 36.), 18., white);
            p.text(Font::ui(14.), (17., 13.), "Weather preview", white);
            p.text(Font::ui(36.), (16., 36.), "24°C", white);
            p.text(Font::ui(13.), (17., 92.), "Partly cloudy", white);
            p.text(Font::ui(12.), (17., 112.), "High 27°   Low 18°", white);
            p.text(Font::ui(12.), (236., 112.), "Humidity  62%", white);
        });
    if r.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    r.clicked() || ui.key_pressed_on(&r, Key::Enter) || ui.key_pressed_on(&r, Key::Space)
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.text_input(&mut self.search)
            .icon(IconName::Search)
            .placeholder("Search widgets")
            .w_fill();
        let query = self.search.trim().to_lowercase();
        let calendar = "calendar month date".contains(&query);
        let weather = "weather forecast temperature".contains(&query);
        let mut selected = None;
        if calendar {
            ui.column().w(176).items_center().gap(6).children(|ui| {
                if preview(ui) {
                    selected = Some(false);
                }
                ui.text("Calendar").font_medium().text_sm();
            });
        }
        if weather {
            ui.column().w(352).items_center().gap(6).children(|ui| {
                if weather_preview(ui) {
                    selected = Some(true);
                }
                ui.text("Weather").font_medium().text_sm();
            });
        }
        if !calendar && !weather {
            ui.text("No matching widgets").muted();
        }
        if let Some(is_weather) = selected {
            self.weather = is_weather;
            match Widgets::load() {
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
                .title(if self.weather { "Weather" } else { "Calendar" })
                .children(|ui| {
                    if self.weather {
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
                            if self.weather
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
