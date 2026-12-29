use super::*;
use serde_json::Value;
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

pub const WIDTH: i32 = 424;
pub const HEIGHT: i32 = 168;

#[derive(Default)]
pub(super) struct Weather {
    city: String,
    pub card: Option<Arc<Card>>,
    pending: Option<mpsc::Receiver<Option<Card>>>,
    next: Option<Instant>,
    pub revision: u64,
}

pub(super) struct Card {
    city: String,
    data: Option<Reading>,
    status: &'static str,
}
struct Reading {
    temperature: f64,
    low: f64,
    high: f64,
    humidity: f64,
    code: u64,
    day: bool,
}

impl Weather {
    pub fn update(&mut self, widgets: &widget_settings::Widgets) -> bool {
        let city = if widgets.weather_center || widgets.weather_desktop {
            widgets.city.trim()
        } else {
            ""
        };
        let mut changed = false;
        if city != self.city {
            self.city = city.into();
            self.card = None;
            self.pending = None;
            self.next = None;
            changed = true;
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(data) => data,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.pending = None;
            let wait = if result.is_some() { 900 } else { 300 };
            self.next = Some(Instant::now() + Duration::from_secs(wait));
            self.card = Some(Arc::new(result.unwrap_or_else(|| Card {
                city: self.city.clone(),
                data: None,
                status: "Weather unavailable",
            })));
            changed = true;
        }
        if !city.is_empty() && self.next.is_none_or(|time| Instant::now() >= time) {
            if self.card.is_none() {
                self.card = Some(Arc::new(Card {
                    city: self.city.clone(),
                    data: None,
                    status: "Updating…",
                }));
            }
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let name = self.city.clone();
            // No resident weather service. Drop the network runtime after each refresh.
            let _ = std::thread::Builder::new()
                .name("weather".into())
                .spawn(move || {
                    let data = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()
                        .and_then(|rt| rt.block_on(fetch(&name)));
                    let _ = tx.send(data);
                });
        }
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }
}

async fn json(request: reqwest::RequestBuilder) -> Option<Value> {
    let response = request.send().await.ok()?.error_for_status().ok()?;
    serde_json::from_slice(&response.bytes().await.ok()?).ok()
}

async fn fetch(city: &str) -> Option<Card> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .ok()?;
    let places = json(
        client
            .get("https://geocoding-api.open-meteo.com/v1/search")
            .query(&[("name", city), ("count", "1")]),
    )
    .await?;
    let place = places.get("results")?.get(0)?;
    let lat = place["latitude"].as_f64()?;
    let lon = place["longitude"].as_f64()?;
    let weather=json(client.get(format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,relative_humidity_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1"))).await?;
    let now = &weather["current"];
    Some(Card {
        city: place["name"].as_str()?.into(),
        status: "",
        data: Some(Reading {
            temperature: now["temperature_2m"].as_f64()?,
            humidity: now["relative_humidity_2m"].as_f64()?,
            code: now["weather_code"].as_u64()?,
            day: now["is_day"].as_u64()? == 1,
            high: weather["daily"]["temperature_2m_max"][0].as_f64()?,
            low: weather["daily"]["temperature_2m_min"][0].as_f64()?,
        }),
    })
}

fn condition(code: u64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Thunderstorms",
        _ => "Unknown conditions",
    }
}

impl Card {
    pub fn draw(&self, cv: &mut Canvas<'_>, fonts: &mut Fonts, x: i32, y: i32, width: i32) {
        let s = cv.scale;
        let px = |n: i32| (n as f32 * s).round() as i32;
        let rect = |a, b, w, h| Rect::new(px(x + a), px(y + b), px(w), px(h));
        let day = self.data.as_ref().is_some_and(|r| r.day);
        let bounds = rect(0, 0, width, HEIGHT);
        cv.add_blur_rounded_rect(bounds, 20. * s);
        cv.fill_rounded_rect(
            bounds,
            20. * s,
            if day {
                Color::rgba(36, 93, 145, 244)
            } else {
                Color::rgba(26, 39, 68, 244)
            },
        );
        if let Some(r) = &self.data {
            if r.code < 3 {
                cv.fill_rounded_rect(
                    rect(width - 83, 20, 52, 52),
                    26. * s,
                    if day {
                        Color::rgb(255, 213, 91)
                    } else {
                        Color::rgb(218, 230, 255)
                    },
                );
            }
            if r.code > 0 {
                cv.fill_rounded_rect(rect(width - 98, 55, 69, 26), 13. * s, Color::WHITE);
                cv.fill_rounded_rect(rect(width - 82, 39, 38, 38), 19. * s, Color::WHITE);
            }
        }
        let mut text = |a, b, size, bold, label: &str| {
            fonts.draw_styled(
                cv,
                px(x + a),
                px(y + b),
                bold,
                px(size) as u16,
                Color::WHITE,
                label,
            );
        };
        let name: String = self
            .city
            .chars()
            .take(((width - 132) / 16).max(5) as usize)
            .collect();
        text(18, 30, 16, true, &name);
        if let Some(r) = &self.data {
            text(17, 84, 42, false, &format!("{:.0}°C", r.temperature));
            text(18, 119, 15, true, condition(r.code));
            text(
                18,
                145,
                13,
                false,
                &format!("High {:.0}°   Low {:.0}°", r.high, r.low),
            );
            if width >= 320 {
                text(
                    width - 132,
                    119,
                    13,
                    false,
                    &format!("Humidity  {:.0}%", r.humidity),
                );
            }
        } else {
            text(18, 86, 15, true, self.status);
        }
        if width >= 320 {
            text(width - 132, 145, 11, false, "Open-Meteo");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_preferences_do_not_start_weather() {
        let settings: widget_settings::Widgets =
            serde_json::from_str(r#"{"desktop":true,"center":true}"#).unwrap();
        let mut weather = Weather::default();
        assert!(!weather.update(&settings));
        assert!(weather.pending.is_none() && weather.card.is_none());
    }

    #[test]
    fn weather_uses_full_row_below_calendar() {
        let mut center = center::Center::default();
        center.weather = Some(Arc::new(Card {
            city: "Test".into(),
            data: None,
            status: "Updating…",
        }));
        let mut pixels = vec![0; 452 * 480];
        let mut canvas = Canvas::new(&mut pixels, 452, 480);
        center.draw(&mut canvas, &mut Fonts::new(), ThemeKind::Black);
        assert!(canvas.blur_rects.iter().any(|r| r.w == WIDTH && r.x == 14));
        assert!(center.scrollable());
    }
}
