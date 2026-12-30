use cpui::Bitmap;
use image::imageops::FilterType;

fn bitmap(image: image::DynamicImage) -> Bitmap {
    Bitmap::from_rgba(image.width(), image.height(), image.into_rgba8().into_raw())
        .expect("valid RGBA artwork")
}

pub fn logo() -> Bitmap {
    let png = include_bytes!("../../../crates/ferron-themes/assets/icons/ferron.png");
    bitmap(image::load_from_memory(png).expect("Ferron logo").resize(
        216,
        216,
        FilterType::Triangle,
    ))
}

// Downsample before blurring. Only this small, immutable bitmap survives startup.
pub fn background() -> Bitmap {
    let jpg = include_bytes!(
        "../../../crates/ferron-themes/assets/wallpaper/The coastal village of Vernazza in Italy under a warm orange sky.jpg"
    );
    bitmap(
        image::load_from_memory(jpg)
            .expect("Vernazza wallpaper")
            .thumbnail(960, 640)
            .fast_blur(7.0),
    )
}
