use super::preferences::Item;
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect},
};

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
    pub codex: super::codex::Tracker,
    pub claude: super::claude::Tracker,
    pub cpu: Meter,
    pub ram: Meter,
    sampler: ferron_cpu_topbar::Cpu,
    pub snapshot: ferron_cpu_topbar::monitor::SystemSnapshot,
}

impl Usage {
    pub fn refresh_snapshot(&mut self) {
        let cpu = self.cpu.0[11].or_else(|| self.sampler.sample());
        self.snapshot = ferron_cpu_topbar::monitor::SystemSnapshot::read(cpu);
    }

    pub fn update(&mut self, items: &[Item], monitor_open: bool) -> bool {
        let mut changed = false;
        if items.contains(&Item::Cpu) {
            let old = self.cpu.clone();
            self.cpu.push(self.sampler.sample());
            changed |= old != self.cpu;
        } else {
            if !monitor_open {
                self.sampler = Default::default();
            }
            self.cpu = Meter::default();
        }
        if monitor_open {
            self.refresh_snapshot();
        }
        if items.contains(&Item::Ram) {
            let old = self.ram.clone();
            self.ram.push(if monitor_open {
                self.snapshot.ram_percent
            } else {
                ferron_ram_topbar::sample()
            });
            changed |= old != self.ram;
        } else {
            self.ram = Meter::default();
        }
        changed
    }
}
