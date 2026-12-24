#[path = "../../../ferron-shell/src/lock/avatar.rs"]
mod avatar;
use cpui::Bitmap;
use image::{DynamicImage, imageops::FilterType};
use std::path::Path;

pub struct Photo {
    pub preview: Option<Bitmap>,
    pub custom: bool,
}

fn preview(photo: DynamicImage) -> Option<Bitmap> {
    let mut rgba = photo
        .resize_to_fill(160, 160, FilterType::Triangle)
        .to_rgba8();
    for (x, y, pixel) in rgba.enumerate_pixels_mut() {
        let distance = (x as f32 - 79.5).hypot(y as f32 - 79.5);
        pixel[3] = (255. * (80. - distance).clamp(0., 1.)) as u8;
    }
    Bitmap::from_rgba(160, 160, rgba.into_raw())
}

pub fn current(user: &str) -> Photo {
    Photo {
        custom: avatar::photo_path().is_some_and(|p| p.is_file()),
        preview: avatar::load(user).and_then(preview),
    }
}

fn save(source: &Path, destination: &Path) -> anyhow::Result<()> {
    let photo = avatar::decode(source)
        .map_err(|_| anyhow::anyhow!("Choose a readable PNG, JPEG or WebP image."))?;
    let side = photo.width().min(photo.height());
    let square = photo
        .crop_imm(
            (photo.width() - side) / 2,
            (photo.height() - side) / 2,
            side,
            side,
        )
        .resize_exact(384, 384, FilterType::Lanczos3);
    let dir = destination.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    square.write_to(temp.as_file_mut(), image::ImageFormat::Png)?;
    temp.persist(destination)?;
    Ok(())
}

pub fn change(source: Option<&Path>, user: &str) -> anyhow::Result<Photo> {
    let path =
        avatar::photo_path().ok_or_else(|| anyhow::anyhow!("Home directory unavailable."))?;
    if let Some(source) = source {
        save(source, &path)?;
    } else if path.is_file() {
        std::fs::remove_file(path)?;
    }
    Ok(current(user))
}

#[test]
fn lock_reader_opens_saved_crop_and_invalid_input_preserves_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join(".face");
    let dest = dir.path().join("private/profile.png");
    let img = image::RgbImage::from_fn(160, 80, |x, _| image::Rgb([x as u8, 90, 100]));
    img.save_with_format(&source, image::ImageFormat::Png)
        .unwrap();
    save(&source, &dest).unwrap();
    std::fs::write(&source, b"invalid").unwrap();
    assert!(save(&source, &dest).is_err());
    let saved = avatar::decode(&dest).unwrap();
    assert_eq!((saved.width(), saved.height()), (384, 384));
    assert!((39..=41).contains(&saved.to_rgb8().get_pixel(0, 100)[0]));
    assert!(preview(saved).is_some());
}
