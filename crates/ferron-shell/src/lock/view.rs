use ferron_themes::WallpaperConfig;
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect, clip_premul_rounded},
};
use image::{DynamicImage, imageops::FilterType};

pub struct View {
    pub(super) music: super::music::NowPlaying,
    pub fonts: Fonts,
    pub user: String,
    pub(super) wallpaper: Option<DynamicImage>,
    avatar: Option<DynamicImage>,
}
impl View {
    pub fn load_wallpaper() -> Option<DynamicImage> {
        WallpaperConfig::load_saved()
            .ok()
            .and_then(|w| w.current)
            .and_then(|p| image::open(p).ok())
            .map(|img| img.thumbnail(640, 480).blur(4.5))
    }
    pub fn new(user: String) -> Self {
        let avatar = image::open(format!("/var/lib/AccountsService/icons/{user}"))
            .ok()
            .or_else(|| {
                std::env::var_os("HOME")
                    .and_then(|home| image::open(std::path::PathBuf::from(home).join(".face")).ok())
            });
        Self {
            user,
            fonts: Fonts::new(),
            music: Default::default(),
            wallpaper: None,
            avatar,
        }
    }
    pub fn background(&self, w: u32, h: u32) -> Vec<u32> {
        let Some(img) = &self.wallpaper else {
            return vec![0xff141414; (w * h) as usize];
        };
        img.resize_to_fill(w, h, FilterType::Triangle)
            .to_rgb8()
            .pixels()
            .enumerate()
            .map(|(i, p)| {
                let y = (i / w as usize) as f32 / h as f32;
                let dim = 0.87 - 0.32 * (2. * y - 1.).powi(4);
                let [r, g, b] = p.0.map(|v| (v as f32 * dim) as u8);
                u32::from_be_bytes([255, r, g, b])
            })
            .collect()
    }
    pub fn draw(&mut self, cv: &mut Canvas<'_>, count: usize, status: &str) {
        let h = cv.h;
        let cx = cv.w / 2;
        let scale = (h as f32 / 960.).clamp(0.72, 1.65).min(cv.w as f32 / 300.);
        let px = |v: f32| (v * scale).round() as i32;
        let mut center = |y: i32, size: f32, bold: bool, opacity: u8, text: &str| {
            let font = px(size) as u16;
            let x = cx - self.fonts.measure_styled(bold, font, text).0 / 2;
            self.fonts
                .draw_styled(cv, x, y + 1, bold, font, Color::rgba(0, 0, 0, 50), text);
            self.fonts.draw_styled(
                cv,
                x,
                y,
                bold,
                font,
                Color::rgba(255, 255, 255, opacity),
                text,
            );
        };
        let now = chrono::Local::now();
        let top = (h as f32 * 0.115) as i32;
        center(top, 26., true, 225, &now.format("%a %b %-d").to_string());
        center(
            top + px(112.),
            128.,
            true,
            198,
            &now.format("%-I:%M").to_string(),
        );
        self.music.draw(cv, &mut self.fonts, scale, top + px(158.));
        let y = h - px(98.);
        let size = px(52.);
        let avatar = Rect::new(cx - size / 2, y - px(72.), size, size);
        if let Some(image) = &self.avatar {
            let mut pixels: Vec<u32> = image
                .resize_to_fill(size as u32, size as u32, FilterType::Triangle)
                .to_rgb8()
                .pixels()
                .map(|p| u32::from_be_bytes([255, p[0], p[1], p[2]]))
                .collect();
            clip_premul_rounded(&mut pixels, size as u32, size as u32, size as f32 / 2.);
            cv.blit_premul(avatar.x, avatar.y, size, size, &pixels);
        } else {
            cv.fill_rounded_rect(avatar, size as f32 / 2., Color::rgba(112, 158, 230, 215));
            let initial = self
                .user
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let font = px(26.) as u16;
            let x = cx - self.fonts.measure_styled(true, font, &initial).0 / 2;
            self.fonts.draw_styled(
                cv,
                x,
                avatar.y + px(35.),
                true,
                font,
                Color::WHITE,
                &initial,
            );
        }
        let field = Rect::new(cx - px(105.), y, px(210.), px(34.));
        cv.fill_rounded_rect(field, px(17.) as f32, Color::rgba(255, 255, 255, 68));
        let text = if count == 0 {
            "Enter PIN or password".to_owned()
        } else {
            "•".repeat(count.min(18))
        };
        self.fonts.draw(
            cv,
            field.x + px(14.),
            y + px(22.),
            px(14.) as u16,
            Color::WHITE,
            &text,
        );
        let font = px(13.) as u16;
        let x = cx - self.fonts.measure(font, status).0 / 2;
        self.fonts
            .draw(cv, x, y + px(57.), font, Color::WHITE, status);
    }
}

#[test]
fn preview() {
    let mut view = View::new("User".into());
    view.wallpaper = View::load_wallpaper();
    let mut bg = view.background(960, 600);
    view.draw(
        &mut Canvas::new(&mut bg, 960, 600),
        0,
        "Touch the sensor or enter your PIN",
    );
    assert!(bg.iter().all(|p| p >> 24 == 255));
    if let Ok(path) = std::env::var("FERRON_LOCK_PREVIEW") {
        let image = image::RgbImage::from_fn(960, 600, |x, y| {
            let [_, r, g, b] = bg[(y * 960 + x) as usize].to_be_bytes();
            image::Rgb([r, g, b])
        });
        image.save(path).unwrap();
    }
}
