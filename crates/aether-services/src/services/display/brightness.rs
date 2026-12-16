
use std::{
    fs,
    path::PathBuf,
    process::Command,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrightnessState {
    pub percent: u8,
}

pub struct BrightnessBackend;

impl BrightnessBackend {
    fn device_path() -> Result<PathBuf, String> {
        let entries = fs::read_dir("/sys/class/backlight")
            .map_err(|e| format!("Cannot access backlight devices: {e}"))?;

        for entry in entries.flatten() {
            let path = entry.path();

            let brightness = path.join("brightness");
            let maximum = path.join("max_brightness");

            if brightness.exists() && maximum.exists() {
                return Ok(path);
            }
        }

        Err("No backlight device found".into())
    }

    pub fn get() -> Result<BrightnessState, String> {
        let device = Self::device_path()?;

        let current: u64 = fs::read_to_string(device.join("brightness"))
            .map_err(|e| e.to_string())?
            .trim()
            .parse()
            .map_err(|e| format!("Invalid brightness value: {e}"))?;

        let maximum: u64 = fs::read_to_string(device.join("max_brightness"))
            .map_err(|e| e.to_string())?
            .trim()
            .parse()
            .map_err(|e| format!("Invalid maximum brightness: {e}"))?;

        if maximum == 0 {
            return Err("Invalid maximum brightness".into());
        }

        let percent = ((current * 100 + maximum / 2) / maximum)
            .min(100) as u8;

        Ok(BrightnessState { percent })
    }

     pub fn set(percent: u8) -> Result<BrightnessState, String> {
        let percent = percent.min(100);

        let output = Command::new("brightnessctl")
            .args(["set", &format!("{percent}%")])
            .output()
            .map_err(|e| format!("Failed to execute brightnessctl: {e}"))?;

        if !output.status.success() {
            return Err(format!(
                "brightnessctl failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        Self::get()
    }

    pub fn increase(step: u8) -> Result<BrightnessState, String> {
        let current = Self::get()?.percent;
        Self::set(current.saturating_add(step).min(100))
    }

    pub fn decrease(step: u8) -> Result<BrightnessState, String> {
        let current = Self::get()?.percent;
        Self::set(current.saturating_sub(step))
    }
}