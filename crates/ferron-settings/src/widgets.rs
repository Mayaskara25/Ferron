use cpui::{Color, CursorIcon, Font, IconName, Key, Rect, Ui};
#[path = "widget_settings.rs"]
mod preferences;
use preferences::Widgets;

#[derive(Default)]
pub struct Gallery {
    search: String,
    draft: Option<Widgets>,
    error: Option<String>,
}

const PLACEMENT: &str = "calendar-placement";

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

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.text_input(&mut self.search)
            .icon(IconName::Search)
            .placeholder("Search widgets")
            .w_fill();
        if !"calendar month date".contains(&self.search.trim().to_lowercase()) {
            ui.text("No matching widgets").muted();
            return;
        }
        if preview(ui) {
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
                .title("Show Calendar on")
                .children(|ui| {
                    ui.switch(&mut draft.desktop, "Desktop");
                    ui.switch(&mut draft.center, "Notification Center");
                    ui.row().w_fill().items_center().gap(8).children(|ui| {
                        ui.spacer();
                        if ui.button("Cancel").clicked() {
                            ui.close_dialog(PLACEMENT);
                        }
                        if ui.button("Done").primary().clicked() {
                            match draft.save() {
                                Ok(()) => {
                                    self.error = None;
                                    ui.close_dialog(PLACEMENT);
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        }
                    });
                });
        }
        if let Some(error) = &self.error {
            ui.text(format!("Calendar settings unavailable ({error})"));
        }
    }
}
