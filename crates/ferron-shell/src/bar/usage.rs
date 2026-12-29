use super::preferences::Item;
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect},
};
use std::fs;

#[derive(Default, PartialEq, Clone)]
pub struct Meter([Option<u8>; 12]);

impl Meter {
    fn push(&mut self, value: Option<u8>) {
        self.0.rotate_left(1);
        self.0[11] = value;
    }

    pub fn draw(&self, cv: &mut Canvas<'_>, fonts: &mut Fonts, slot: Rect, label: &str) {
        if slot.w == 0 {
            return;
        }
        let s = cv.scale;
        let px = |n: i32| (n as f32 * s).round() as i32;
        let value = self.0[11].map_or_else(|| "—".into(), |n| format!("{n}%"));
        for (text, y, size) in [(label, 10, 9), (value.as_str(), 22, 11)] {
            let font = px(size) as u16;
            let w = fonts.measure_styled(true, font, text).0;
            fonts.draw_styled(
                cv,
                slot.x + (px(34) - w) / 2,
                px(y),
                true,
                font,
                Color::WHITE,
                text,
            );
        }
        let x = slot.x + px(37);
        for (i, v) in self.0.iter().enumerate() {
            let offset = 2 * i as i32;
            let h = v
                .map_or(0, |n| (px(17) * i32::from(n) + 50) / 100)
                .max(px(1));
            let color = if v.is_some() {
                Color::WHITE
            } else {
                Color::rgba(255, 255, 255, 80)
            };
            cv.fill_rect(
                Rect::new(x + px(offset), px(23) - h, px(offset + 2) - px(offset), h),
                color,
            );
        }
    }
}

#[derive(Default)]
pub struct Usage {
    pub cpu: Meter,
    pub ram: Meter,
    previous: Option<(u64, u64)>,
}

fn cpu_ticks(stat: &str) -> Option<(u64, u64)> {
    let mut fields = stat.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    // Guest and guest_nice are already included in user and nice.
    let mut ticks = [0u64; 8];
    for tick in &mut ticks {
        *tick = fields.next()?.parse().ok()?;
    }
    Some((ticks.iter().sum(), ticks[3] + ticks[4]))
}

fn percent(total: u64, unused: u64) -> Option<u8> {
    if total == 0 {
        return None;
    }
    Some((100. * total.checked_sub(unused)? as f64 / total as f64).round() as u8)
}

fn ram_percent(info: &str) -> Option<u8> {
    let field = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    percent(field("MemTotal:")?, field("MemAvailable:")?)
}

impl Usage {
    fn sample_cpu(&mut self, ticks: Option<(u64, u64)>) -> Option<u8> {
        let previous = std::mem::replace(&mut self.previous, ticks)?;
        let (total, idle) = ticks?;
        percent(
            total.checked_sub(previous.0)?,
            idle.checked_sub(previous.1)?,
        )
    }

    pub fn update(&mut self, items: &[Item]) -> bool {
        let mut changed = false;
        if items.contains(&Item::Cpu) {
            let old = self.cpu.clone();
            let ticks = fs::read_to_string("/proc/stat")
                .ok()
                .and_then(|s| cpu_ticks(&s));
            let value = self.sample_cpu(ticks);
            self.cpu.push(value);
            changed |= old != self.cpu;
        } else {
            self.previous = None;
            self.cpu = Meter::default();
        }
        if items.contains(&Item::Ram) {
            let old = self.ram.clone();
            self.ram.push(
                fs::read_to_string("/proc/meminfo")
                    .ok()
                    .and_then(|s| ram_percent(&s)),
            );
            changed |= old != self.ram;
        } else {
            self.ram = Meter::default();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_uses_interval_and_excludes_guest_and_iowait() {
        let mut usage = Usage::default();
        assert_eq!(
            usage.sample_cpu(cpu_ticks("cpu 10 0 0 90 0 0 0 0 5 0")),
            None
        );
        assert_eq!(
            usage.sample_cpu(cpu_ticks("cpu 35 0 0 150 15 0 0 0 10 0")),
            Some(25)
        );
        assert_eq!(usage.sample_cpu(Some((1, 0))), None);
    }
    #[test]
    fn ram_uses_available_including_reclaimable_cache() {
        assert_eq!(
            ram_percent("MemTotal: 1000 kB\nMemFree: 40 kB\nMemAvailable: 250 kB"),
            Some(75)
        );
        assert_eq!(ram_percent("MemTotal: 0 kB"), None);
    }
}
