use std::{env, fs, io, path::PathBuf};

#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widgets {
    pub desktop: bool,
    pub center: bool,
    #[serde(default)]
    pub weather_desktop: bool,
    #[serde(default)]
    pub weather_center: bool,
    #[serde(default)]
    pub city: String,
}

fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/widgets.json")
}

impl Widgets {
    pub fn load() -> io::Result<Self> {
        match fs::read(path()) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self {
                desktop: false,
                center: !path().with_file_name("calendar-hidden").exists(),
                weather_desktop: false,
                weather_center: false,
                city: String::new(),
            }),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self) -> io::Result<()> {
        let file = path();
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, file)
    }
}

// Both the Settings preview and the two shell surfaces use the same Monday-first grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Month {
    pub title: &'static str,
    pub day: u32,
    offset: u32,
    days: u32,
}

impl Month {
    pub fn new(year: i32, month: u32, day: u32, weekday: u32) -> Self {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        let title = [
            "JANUARY",
            "FEBRUARY",
            "MARCH",
            "APRIL",
            "MAY",
            "JUNE",
            "JULY",
            "AUGUST",
            "SEPTEMBER",
            "OCTOBER",
            "NOVEMBER",
            "DECEMBER",
        ][month as usize - 1];
        Self {
            title,
            day,
            days,
            offset: (weekday + 35 - (day - 1)) % 7,
        }
    }

    pub fn rows(self) -> i32 {
        (self.offset + self.days).div_ceil(7) as i32
    }

    pub fn cells(self, mut draw: impl FnMut(i32, i32, &str, bool)) {
        for (col, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
            draw(col as i32, 0, name, false);
        }
        for day in 1..=self.days {
            let i = (self.offset + day - 1) as i32;
            draw(i % 7, 1 + i / 7, &day.to_string(), day == self.day);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_handles_leap_day_and_six_week_months() {
        let feb = Month::new(2024, 2, 29, 3);
        let mut today = None;
        feb.cells(|col, row, _, active| {
            if active {
                today = Some((col, row))
            }
        });
        assert_eq!(today, Some((3, 5)));
        assert_eq!(Month::new(2026, 3, 1, 6).rows(), 6);
        assert_eq!(Month::new(2100, 2, 1, 0).days, 28);
    }
}
