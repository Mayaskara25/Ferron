use cpui::Bitmap;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};

pub fn logo() -> Bitmap {
    let png = include_bytes!("../../../crates/ferron-themes/assets/icons/ferron.png");

    let image = image::load_from_memory(png)
        .expect("Failed to load Ferron logo")
        .resize_exact(240, 240, image::imageops::FilterType::Lanczos3)
        .to_rgba8();

    Bitmap::from_rgba(240, 240, image.into_raw()).expect("Failed to create Ferron logo bitmap")
}

// Cache a single opaque background. The curves stay below the central controls.
pub fn background() -> Bitmap {
    let (w, h) = (1280, 800);
    let mut pixels = vec![0; w * h * 4];
    for x in 0..w {
        let u = x as f32 / w as f32;
        let ridge = 0.82 + 0.082 * (5.8 * u - 0.95).sin() - 0.11 * u;
        let second = 0.81 + 0.11 * (5.1 * u + 0.35).sin() + 0.07 * u;
        for y in 0..h {
            let v = y as f32 / h as f32;
            let glow = (-7. * (u - 0.5).powi(2) - 12. * (v - 0.32).powi(2)).exp();
            let blue = if v < ridge {
                ((v - ridge) * 14.).exp()
            } else {
                0.58 * ((ridge - v) * 10.).exp()
            };
            let violet = if v < second {
                ((v - second) * 19.).exp()
            } else {
                0.38 * ((second - v) * 14.).exp()
            };
            let light = blue * (0.92 - 0.54 * u);
            let rose = violet * (0.18 + 0.74 * u);
            let i = 4 * (y * w + x);
            pixels[i..i + 4].copy_from_slice(&[
                (7. + 17. * glow + 21. * light + 160. * rose) as u8,
                (11. + 32. * glow + 111. * light + 83. * rose) as u8,
                (25. + 61. * glow + 216. * light + 199. * rose) as u8,
                255,
            ]);
        }
    }
    Bitmap::from_rgba(w as u32, h as u32, pixels).unwrap()
}
