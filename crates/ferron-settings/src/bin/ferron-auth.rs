#[path = "../blur.rs"]
mod blur;
use cpui::{App, Bitmap, Color, Options, Style, Ui};
use std::time::{Duration, Instant};

struct Prompt {
    blur: crate::blur::WindowBlur,
    icon: Bitmap,
    start: Instant,
    returning: Option<Instant>,
}
impl App for Prompt {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let remaining = match self.returning {
            Some(at) => Duration::from_secs(3).saturating_sub(at.elapsed()),
            None => Duration::from_secs(35).saturating_sub(self.start.elapsed()),
        };
        if remaining.is_zero() {
            ui.close_window();
            return;
        }
        ui.request_repaint_after(remaining);
        self.blur.install(ui);
        ui.container(
            Style::column()
                .fill()
                .p(20)
                .gap(10)
                .items_center()
                .rounded(20)
                .bg(Color::hex(0).alpha(0.74)),
        )
        .children(|ui| {
            ui.image(&self.icon).size(64, 64).alt("Fingerprint");
            if self.returning.is_some() {
                ui.heading("Return to the original prompt").text_size(18);
                ui.text("Wait for the password field to appear.");
                ui.text("The reader may need to time out first.").muted();
                ui.spacer();
                if ui.button("Close").outline().w_fill().clicked() {
                    ui.close_window();
                }
                return;
            }
            ui.heading("Verify your fingerprint").text_size(19);
            ui.text("Check the command in the original prompt.");
            ui.text("Touch the reader to continue.").muted();
            ui.spacer();
            ui.container(Style::row().w_fill().gap(12)).children(|ui| {
                if ui.button("Dismiss").outline().w_fill().clicked() {
                    ui.close_window();
                }
                if ui.button("Use Password").w_fill().clicked() {
                    // Only the original application owns the PAM conversation.
                    self.returning = Some(Instant::now());
                    ui.request_repaint_after(Duration::ZERO);
                }
            });
        });
    }
}
fn main() -> Result<(), cpui::Error> {
    use resvg::{tiny_skia::*, usvg};
    let tree = usvg::Tree::from_data(
        include_bytes!("../../../ferron-themes/assets/icons/media/fingerprint.svg"),
        &Default::default(),
    )
    .unwrap();
    let mut pixels = Pixmap::new(96, 96).unwrap();
    resvg::render(&tree, Transform::identity(), &mut pixels.as_mut());
    for px in pixels.data_mut().chunks_exact_mut(4) {
        px[..3].copy_from_slice(&[245, 245, 248])
    }
    cpui::run(
        Options::new("Fingerprint")
            .app_id("ferron-auth")
            .appearance(cpui::Appearance::Dark)
            .size(370, 250)
            .centered()
            .always_on_top(true)
            .resizable(false)
            .decorations(false)
            .transparent(true),
        Prompt {
            blur: Default::default(),
            icon: Bitmap::from_rgba(96, 96, pixels.take()).unwrap(),
            start: Instant::now(),
            returning: None,
        },
    )
}
