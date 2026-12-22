use std::collections::HashMap;

use zbus::{OwnedVariant, Variant};

use super::model::Icon;

pub type Hints = HashMap<String, OwnedVariant>;

/// The largest icon we will hold on to.
const MAX_ICON: i32 = 512;

/// Decodes the `image-data` hint, if the client sent a usable one.
pub fn icon_from(hints: &Hints) -> Option<Icon> {
    // `a{sv}` may hand the value back still wrapped in its variant.
    let hint = hints.get("image-data").or_else(|| hints.get("icon_data"))?;
    let mut value: &Variant<'_> = hint;
    while let Variant::Variant(inner) = value {
        value = inner;
    }
    let Variant::Structure(structure) = value else {
        return None;
    };
    let [width, height, stride, _has_alpha, bits, channels, data] = structure.fields() else {
        return None;
    };
    let int = |value: &Variant<'_>| value.downcast_ref::<i32>().ok();
    let (width, height, stride, bits, channels) = (
        int(width)?,
        int(height)?,
        int(stride)?,
        int(bits)?,
        int(channels)?,
    );
    if bits != 8 || !(3..=4).contains(&channels) {
        return None;
    }
    if width <= 0 || height <= 0 || width > MAX_ICON || height > MAX_ICON {
        return None;
    }
    let Variant::Array(data) = data else {
        return None;
    };
    let data: Vec<u8> = data
        .inner()
        .iter()
        .map(|byte| byte.downcast_ref::<u8>().ok())
        .collect::<Option<_>>()?;

    let (width, height, stride, channels) = (
        width as usize,
        height as usize,
        stride as usize,
        channels as usize,
    );
    if stride < width * channels || stride.checked_mul(height)? > data.len() {
        return None;
    }

    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in data.chunks(stride).take(height) {
        for pixel in row[..width * channels].chunks_exact(channels) {
            let alpha = if channels == 4 { pixel[3] } else { u8::MAX };
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], alpha]);
        }
    }
    Some(Icon {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}
