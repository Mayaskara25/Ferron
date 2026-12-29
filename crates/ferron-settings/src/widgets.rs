use cpui::{Color, Font, IconName, Rect, Ui};
#[path = "widget_settings.rs"]
mod preferences;
use preferences::Widgets;

#[derive(Default)]
pub struct Gallery {
    placements: Option<Widgets>,
    error: Option<String>,
}

struct Calendar;

fn preview(ui: &mut Ui) {
    // The preview uses the local calendar without a second time library or helper process.
    let mut date = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r initializes the caller-owned tm on success.
    let date = unsafe {
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, date.as_mut_ptr()).is_null() {
            return;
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
        .aria_label("Drag Calendar")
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
    ui.drag_source(&response, || Calendar);
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui) {
        if self.placements.is_none() {
            match Widgets::load() {
                Ok(w) => self.placements = Some(w),
                Err(e) => {
                    ui.text(format!("Cannot load widget settings ({e})"));
                    return;
                }
            }
        }
        let mut next = self.placements.unwrap();
        ui.card().w_fill().children(|ui| {
            ui.row().w_fill().items_center().gap(18).children(|ui| {
                preview(ui);
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.heading("Calendar").text_size(17);
                    ui.text("Drag to a location below.").text_sm().muted();
                    ui.text("Drop outside Settings to add it to the desktop.")
                        .w_fill()
                        .text_sm()
                        .muted();
                });
            });
        });
        ui.heading("Locations").text_size(14);
        if ui.drag_payload::<Calendar>().is_some() {
            ui.drag_preview(|ui| {
                ui.row().items_center().gap(8).children(|ui| {
                    ui.icon(IconName::Calendar).size(20);
                    ui.text("Calendar");
                });
            });
        }
        if ui.take_dropped_outside::<Calendar>().is_some() {
            next.desktop = true;
        }
        let dragging = ui.drag_payload::<Calendar>().is_some();
        let accent = ui.theme().accent;
        for (name, icon, enabled) in [
            ("Desktop", IconName::Monitor, &mut next.desktop),
            ("Notification Center", IconName::Bell, &mut next.center),
        ] {
            ui.key(name, |ui| {
                let (_, target) = ui.card().w_fill().gap(8).children_with_response(|ui| {
                    ui.row().items_center().w_fill().gap(10).children(|ui| {
                        if dragging {
                            ui.icon(icon).size(18).text_color(accent);
                        } else {
                            ui.icon(icon).size(18);
                        }
                        ui.heading(name).text_size(14);
                        ui.spacer();
                        if ui
                            .button(if *enabled { "Remove" } else { "Add" })
                            .small()
                            .clicked()
                        {
                            *enabled = !*enabled;
                        }
                    });
                    ui.text(if *enabled {
                        "Calendar added"
                    } else {
                        "Drop Calendar here"
                    })
                    .muted()
                    .text_sm();
                });
                if ui.drop_target::<Calendar>(&target).drop().is_some() {
                    *enabled = true;
                }
            });
        }
        if Some(next) != self.placements {
            match next.save() {
                Ok(()) => {
                    self.placements = Some(next);
                    self.error = None;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if let Some(error) = &self.error {
            ui.text(format!("Could not save widgets ({error})"));
        }
    }
}
