use std::{fs, io::Cursor, path::Path, sync::Arc, time::Duration};

use ferron_services::services::media::model::MediaInfo;
use calloop::channel::Sender;
use image::{ImageReader, imageops::FilterType};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{bar::components::settings::MediaControl, clients::media::MediaClient};

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);
const ARTWORK_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;
const ARTWORK_SIZE: u32 = 128;

#[derive(Debug, Clone)]
pub struct MediaArtwork {
    pub size: u32,
    pub pixels: Arc<Vec<u32>>,
}

#[derive(Debug, Clone)]
pub enum MediaUpdate {
    Info {
        info: Option<MediaInfo>,
        preserve_artwork: bool,
    },
    Artwork {
        artwork_url: String,
        artwork: MediaArtwork,
    },
}

#[derive(Debug)]
pub struct MediaRequest {
    pub control: MediaControl,
}

pub async fn media_service(tx: Sender<MediaUpdate>, mut requests: UnboundedReceiver<MediaRequest>) {
    let mut last_info: Option<MediaInfo> = None;
    let mut last_error: Option<String> = None;
    let artwork_client = std::sync::Arc::new(std::sync::OnceLock::new());

    loop {
        let client = match MediaClient::connect().await {
            Ok(client) => client,
            Err(error) => {
                log_media_error(&mut last_error, error);
                clear_media_info(&tx, &mut last_info);
                tokio::time::sleep(RECONNECT_INTERVAL).await;
                continue;
            }
        };

        let mut refresh = tokio::time::interval(REFRESH_INTERVAL);
        refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                request = requests.recv() => {
                    let Some(request) = request else {
                        return;
                    };
                    let result = match request.control {
                        MediaControl::Previous => client.previous().await,
                        MediaControl::PlayPause => client.play_pause().await,
                        MediaControl::Next => client.next().await,
                    };
                    if let Err(error) = result {
                        log_media_error(&mut last_error, error);
                    }
                }
                _ = refresh.tick() => {}
            }

            match client.get_media_info().await {
                Ok(info) => {
                    last_error = None;
                    if !same_visible_media(&last_info, &info) {
                        let preserve_artwork = last_info.as_ref().is_some_and(|previous| {
                            info.as_ref().is_some_and(|current| {
                                !current.artwork_url.is_empty()
                                    && previous.artwork_url == current.artwork_url
                            })
                        });
                        if tx
                            .send(MediaUpdate::Info {
                                info: info.clone(),
                                preserve_artwork,
                            })
                            .is_err()
                        {
                            return;
                        }
                        if !preserve_artwork {
                            if let Some(info) =
                                info.as_ref().filter(|info| !info.artwork_url.is_empty())
                            {
                                let client = artwork_client.clone();
                                let tx = tx.clone();
                                let artwork_url = info.artwork_url.clone();
                                tokio::spawn(async move {
                                    match load_artwork(&client, &artwork_url).await {
                                        Ok(Some(artwork)) => {
                                            if tx
                                                .send(MediaUpdate::Artwork {
                                                    artwork_url,
                                                    artwork,
                                                })
                                                .is_err()
                                            {
                                                eprintln!(
                                                    "Ferron media: shell stopped receiving artwork"
                                                );
                                            }
                                        }
                                        Ok(None) => {}
                                        Err(error) => {
                                            eprintln!("Ferron media: {error}");
                                        }
                                    }
                                });
                            }
                        }
                        last_info = info;
                    }
                }
                Err(error) => {
                    log_media_error(&mut last_error, error);
                    clear_media_info(&tx, &mut last_info);
                    break;
                }
            }
        }

        tokio::time::sleep(RECONNECT_INTERVAL).await;
    }
}

fn same_visible_media(left: &Option<MediaInfo>, right: &Option<MediaInfo>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.player == right.player
                && left.title == right.title
                && left.artist == right.artist
                && left.album == right.album
                && left.artwork_url == right.artwork_url
                && left.playback_status == right.playback_status
        }
        _ => false,
    }
}

fn clear_media_info(tx: &Sender<MediaUpdate>, last_info: &mut Option<MediaInfo>) {
    if last_info.take().is_some()
        && tx
            .send(MediaUpdate::Info {
                info: None,
                preserve_artwork: false,
            })
            .is_err()
    {
        eprintln!("Ferron media: shell stopped receiving media updates");
    }
}

async fn load_artwork(
    client: &std::sync::OnceLock<reqwest::Client>,
    artwork_url: &str,
) -> Result<Option<MediaArtwork>, String> {
    if artwork_url.is_empty() {
        return Ok(None);
    }

    let bytes = match reqwest::Url::parse(artwork_url) {
        Ok(url) if url.scheme() == "file" => {
            let path = url
                .to_file_path()
                .map_err(|()| "invalid file URI for media artwork".to_string())?;
            let artwork = tokio::task::spawn_blocking(move || {
                read_artwork_file(&path).and_then(decode_artwork)
            })
            .await
            .map_err(|error| format!("media artwork loader task failed: {error}"))??;
            return Ok(Some(artwork));
        }
        Ok(url) if matches!(url.scheme(), "http" | "https") => {
            let mut response = client
                .get_or_init(reqwest::Client::new)
                .get(url)
                .timeout(ARTWORK_REQUEST_TIMEOUT)
                .send()
                .await
                .map_err(|error| format!("media artwork request failed: {error}"))?
                .error_for_status()
                .map_err(|error| format!("media artwork response failed: {error}"))?;

            if response
                .content_length()
                .is_some_and(|length| length > MAX_ARTWORK_BYTES as u64)
            {
                return Err("media artwork exceeds the 8 MiB limit".to_string());
            }

            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| format!("failed to read media artwork response: {error}"))?
            {
                if bytes.len().saturating_add(chunk.len()) > MAX_ARTWORK_BYTES {
                    return Err("media artwork exceeds the 8 MiB limit".to_string());
                }
                bytes.extend_from_slice(&chunk);
            }
            bytes
        }
        Ok(url) => {
            return Err(format!(
                "unsupported media artwork URL scheme: {}",
                url.scheme()
            ));
        }
        Err(_) => {
            let path = Path::new(artwork_url).to_path_buf();
            let artwork = tokio::task::spawn_blocking(move || {
                read_artwork_file(&path).and_then(decode_artwork)
            })
            .await
            .map_err(|error| format!("media artwork loader task failed: {error}"))??;
            return Ok(Some(artwork));
        }
    };

    tokio::task::spawn_blocking(move || decode_artwork(bytes))
        .await
        .map_err(|error| format!("media artwork decoder task failed: {error}"))?
        .map(Some)
}

fn read_artwork_file(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("failed to read media artwork metadata: {error}"))?;
    if metadata.len() > MAX_ARTWORK_BYTES as u64 {
        return Err("media artwork exceeds the 8 MiB limit".to_string());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("failed to read media artwork file: {error}"))?;
    if bytes.len() > MAX_ARTWORK_BYTES {
        return Err("media artwork exceeds the 8 MiB limit".to_string());
    }
    Ok(bytes)
}

fn decode_artwork(bytes: Vec<u8>) -> Result<MediaArtwork, String> {
    let reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|error| format!("failed to identify media artwork format: {error}"))?;
    let format = reader
        .format()
        .ok_or_else(|| "media artwork format is unknown".to_string())?;
    let (width, height) = reader
        .into_dimensions()
        .map_err(|error| format!("failed to read media artwork dimensions: {error}"))?;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("media artwork dimensions exceed the 4096-pixel limit".to_string());
    }

    let image = ImageReader::with_format(Cursor::new(bytes), format)
        .decode()
        .map_err(|error| format!("failed to decode media artwork: {error}"))?
        .resize_to_fill(ARTWORK_SIZE, ARTWORK_SIZE, FilterType::Triangle)
        .to_rgba8();

    let pixels = image
        .pixels()
        .map(|pixel| {
            let [red, green, blue, alpha] = pixel.0;
            let alpha = alpha as u32;
            let premultiply = |channel: u8| (channel as u32 * alpha + 127) / 255;
            (alpha << 24) | (premultiply(red) << 16) | (premultiply(green) << 8) | premultiply(blue)
        })
        .collect();

    Ok(MediaArtwork {
        size: ARTWORK_SIZE,
        pixels: Arc::new(pixels),
    })
}

fn log_media_error(last_error: &mut Option<String>, error: impl std::fmt::Display) {
    let message = error.to_string();
    if last_error.as_deref() != Some(message.as_str()) {
        eprintln!("Ferron media: {message}");
        *last_error = Some(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

    #[test]
    fn decodes_and_resizes_artwork_to_premultiplied_pixels() {
        let image = RgbaImage::from_pixel(8, 8, Rgba([200, 80, 40, 128]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();

        let artwork = decode_artwork(bytes.into_inner()).unwrap();

        assert_eq!(artwork.size, ARTWORK_SIZE);
        assert_eq!(artwork.pixels.len(), (ARTWORK_SIZE * ARTWORK_SIZE) as usize);
        assert_eq!(artwork.pixels[64 * ARTWORK_SIZE as usize + 64], 0x8064_2814);
    }

    #[test]
    fn rejects_artwork_with_unknown_bytes() {
        assert!(decode_artwork(vec![0, 1, 2, 3]).is_err());
    }
}
