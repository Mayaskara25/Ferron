use image::{DynamicImage, ImageReader};
use std::path::{Path, PathBuf};

pub fn photo_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|p| !p.is_empty())
        .map(|home| PathBuf::from(home).join(".local/share/ferron/profile.png"))
}

pub fn decode(path: &Path) -> image::ImageResult<DynamicImage> {
    use image::ImageDecoder;
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut photo = DynamicImage::from_decoder(decoder)?;
    photo.apply_orientation(orientation);
    Ok(photo)
}

pub fn load(user: &str) -> Option<DynamicImage> {
    photo_path()
        .and_then(|p| decode(&p).ok())
        .or_else(|| decode(&Path::new("/var/lib/AccountsService/icons").join(user)).ok())
        .or_else(|| decode(&PathBuf::from(std::env::var_os("HOME")?).join(".face")).ok())
}
