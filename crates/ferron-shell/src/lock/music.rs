use super::Locker;
use ferron_shell::{
    bar::components::{
        media::{MediaArtwork, MediaRequest, MediaUpdate, media_service},
        settings::draw_media_artwork,
    },
    clients::media::MediaInfo,
};
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect},
};
use tokio::sync::mpsc::UnboundedSender;

// Playback is optional. Never block lock acquisition or authentication on D-Bus,
// artwork decoding or the availability of the media service.
pub(super) fn listen(
    handle: calloop::LoopHandle<'_, Locker>,
) -> Option<UnboundedSender<MediaRequest>> {
    let (tx, events) = calloop::channel::channel();
    handle
        .insert_source(events, |event, _, locker| {
            locker.dirty |= match event {
                calloop::channel::Event::Msg(update) => locker.view.music.update(update),
                calloop::channel::Event::Closed => locker.view.music.clear(),
            };
        })
        .ok()?;
    let (keep_alive, requests) = tokio::sync::mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("lock-media".into())
        .spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(media_service(tx, requests));
            }
        })
        .ok()?;
    Some(keep_alive)
}

#[derive(Default)]
pub(super) struct NowPlaying {
    track: Option<MediaInfo>,
    artwork: Option<MediaArtwork>,
}

impl NowPlaying {
    fn clear(&mut self) -> bool {
        self.artwork = None;
        self.track.take().is_some()
    }

    fn update(&mut self, update: MediaUpdate) -> bool {
        match update {
            MediaUpdate::Info {
                info,
                preserve_artwork,
            } => {
                // Keep the cover on pause so resuming the same track needs no reload.
                let visible = self.track.as_ref().is_some_and(MediaInfo::is_playing);
                if !preserve_artwork {
                    self.artwork = None;
                }
                self.track = info;
                visible || self.track.as_ref().is_some_and(MediaInfo::is_playing)
            }
            MediaUpdate::Artwork {
                artwork_url,
                artwork,
            } => {
                let Some(track) = self.track.as_ref().filter(|t| t.artwork_url == artwork_url)
                else {
                    return false;
                };
                self.artwork = Some(artwork);
                track.is_playing()
            }
        }
    }

    pub(super) fn draw(&self, cv: &mut Canvas<'_>, fonts: &mut Fonts, scale: f32, y: i32) {
        let Some(track) = self.track.as_ref().filter(|t| t.is_playing()) else {
            return;
        };
        let px = |v: f32| (v * scale).round() as i32;
        let w = px(356.).min(cv.w - px(32.));
        let h = px(88.);
        if y + h > cv.h - px(195.) || w < 200 {
            return;
        }
        let x = (cv.w - w) / 2;
        let card = Rect::new(x, y, w, h);
        let radius = px(24.) as f32;
        cv.fill_rounded_rect(card, radius, Color::rgba(12, 12, 17, 138));
        cv.stroke_rounded_rect(card, radius, scale.max(1.), Color::rgba(255, 255, 255, 50));
        let ax = x + px(12.);
        let ay = y + px(12.);
        let size = px(64.);
        let corner = px(14.) as f32;
        cv.fill_rounded_rect(
            Rect::new(ax, ay, size, size),
            corner,
            Color::rgba(255, 255, 255, 32),
        );
        if let Some(cover) = self.artwork.as_ref().or_else(|| fallback_cover()) {
            draw_media_artwork(cv, cover, ax, ay, size, corner);
        }
        let title = if track.title.trim().is_empty() {
            "Now Playing"
        } else {
            &track.title
        };
        let artist = [&track.artist, &track.album, &track.player]
            .into_iter()
            .find(|s| !s.trim().is_empty())
            .map_or("", String::as_str);
        let left = x + px(90.);
        let width = w - px(145.);
        for (text, bold, size, baseline, opacity) in [
            (
                title,
                true,
                17.,
                if artist.is_empty() { 50. } else { 40. },
                255,
            ),
            (artist, false, 14., 61., 195),
        ] {
            let font = px(size) as u16;
            let label = fit(fonts, text, bold, font, width);
            fonts.draw_styled(
                cv,
                left,
                y + px(baseline),
                bold,
                font,
                Color::rgba(255, 255, 255, opacity),
                &label,
            );
        }
        for (i, height) in [9., 19., 13., 24., 10.].into_iter().enumerate() {
            let bar = px(height);
            cv.fill_rounded_rect(
                Rect::new(
                    x + w - px(40. - 5. * i as f32),
                    y + (h - bar) / 2,
                    px(3.),
                    bar,
                ),
                2. * scale,
                Color::rgba(255, 255, 255, 210),
            );
        }
    }
}

fn fallback_cover() -> Option<&'static MediaArtwork> {
    const NOTE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
      <path fill="white" d="M24 22 Q24 20 26 20 L45 16 Q47 16 47 18 V40
        C47 47 35 49 35 42 C35 38 39 37 44 36 V25 L27 29 V44
        C27 51 15 53 15 46 C15 42 19 41 24 40 Z"/>
    </svg>"#;
    static COVER: std::sync::OnceLock<Option<MediaArtwork>> = std::sync::OnceLock::new();
    COVER
        .get_or_init(|| {
            let pixels = ferron_ui::gfx::render_svg_cover_argb_premul(NOTE, 128, 128)?;
            Some(MediaArtwork {
                size: 128,
                pixels: std::sync::Arc::new(pixels),
            })
        })
        .as_ref()
}

fn fit(fonts: &mut Fonts, text: &str, bold: bool, size: u16, width: i32) -> String {
    let mut label: String = text
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(128)
        .collect();
    if fonts.measure_styled(bold, size, &label).0 > width {
        let room = width - fonts.measure_styled(bold, size, "…").0;
        while !label.is_empty() && fonts.measure_styled(bold, size, &label).0 > room {
            label.pop();
        }
        label.push('…');
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferron_shell::clients::media::PlaybackStatus;

    fn song(status: PlaybackStatus, url: &str, preserve_artwork: bool) -> MediaUpdate {
        MediaUpdate::Info {
            info: Some(MediaInfo {
                title: "Midnight Drive".into(),
                artist: "Northern Lights".into(),
                artwork_url: url.into(),
                playback_status: status,
                ..Default::default()
            }),
            preserve_artwork,
        }
    }

    #[test]
    fn playback_visibility_and_artwork_changes() {
        use PlaybackStatus::*;
        let mut music = NowPlaying::default();
        let mut fonts = Fonts::new();
        let bg = 0xff222222;
        let mut pixels = vec![bg; 960 * 600];
        let changed = |music: &NowPlaying, fonts: &mut Fonts, pixels: &mut [u32]| {
            pixels.fill(bg);
            music.draw(&mut Canvas::new(pixels, 960, 600), fonts, 0.72, 185);
            pixels.iter().any(|p| *p != bg)
        };
        assert!(!changed(&music, &mut fonts, &mut pixels));
        assert!(music.update(song(Playing, "a", false)));
        assert!(changed(&music, &mut fonts, &mut pixels));
        let cover = |url: &str| MediaUpdate::Artwork {
            artwork_url: url.into(),
            artwork: MediaArtwork {
                size: 1,
                pixels: std::sync::Arc::new(vec![0xffff0000]),
            },
        };
        assert!(music.update(cover("a")));
        assert!(changed(&music, &mut fonts, &mut pixels));
        assert!(pixels.contains(&0xffff0000));
        assert!(music.update(song(Paused, "a", true)));
        assert!(!changed(&music, &mut fonts, &mut pixels));
        assert!(music.update(song(Playing, "a", true)));
        assert!(music.artwork.is_some());
        assert!(music.update(song(Playing, "b", false)));
        assert!(!music.update(cover("a")));
        assert!(music.artwork.is_none());
        assert!(music.update(song(Stopped, "b", true)));
        assert!(!changed(&music, &mut fonts, &mut pixels));
    }

    #[test]
    fn music_preview() {
        let mut view = super::super::view::View::new("User".into());
        view.wallpaper = super::super::view::View::load_wallpaper();
        let mut pixels = view.background(960, 600);
        view.music.update(song(PlaybackStatus::Playing, "", false));
        view.draw(
            &mut Canvas::new(&mut pixels, 960, 600),
            0,
            "Touch the sensor or enter your PIN",
        );
        assert!(pixels.iter().all(|p| p >> 24 == 255));
        if let Ok(path) = std::env::var("FERRON_MUSIC_PREVIEW") {
            image::RgbImage::from_fn(960, 600, |x, y| {
                let [_, r, g, b] = pixels[(y * 960 + x) as usize].to_be_bytes();
                image::Rgb([r, g, b])
            })
            .save(path)
            .unwrap();
        }
    }
}
