
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioState {
    pub volume_percent: u8,
    pub muted: bool,
}

pub struct AudioBackend;

impl AudioBackend {
    fn run(args: &[&str]) -> Result<String, String> {
        let output = Command::new("wpctl")
            .args(args)
            .output()
            .map_err(|e| format!("Failed to execute wpctl: {e}"))?;

        if !output.status.success() {
            return Err(format!(
                "wpctl failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub fn get() -> Result<AudioState, String> {
        let output = Self::run(&[
            "get-volume",
            "@DEFAULT_AUDIO_SINK@",
        ])?;

        // Example:
        // Volume: 0.50
        // Volume: 0.50 [MUTED]

        let muted = output.contains("[MUTED]");

        let value = output
            .split_whitespace()
            .nth(1)
            .ok_or("Invalid wpctl volume output")?
            .parse::<f32>()
            .map_err(|e| format!("Invalid volume: {e}"))?;

        let volume_percent = (value * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;

        Ok(AudioState {
            volume_percent,
            muted,
        })
    }

    pub fn set_volume(percent: u8) -> Result<AudioState, String> {
        let percent = percent.min(100);
        let value = format!("{percent}%");

        Self::run(&[
            "set-volume",
            "@DEFAULT_AUDIO_SINK@",
            &value,
        ])?;

        Self::get()
    }

    pub fn set_muted(muted: bool) -> Result<AudioState, String> {
        Self::run(&[
            "set-mute",
            "@DEFAULT_AUDIO_SINK@",
            if muted { "1" } else { "0" },
        ])?;

        Self::get()
    }

    pub fn toggle_mute() -> Result<AudioState, String> {
        let current = Self::get()?;
        Self::set_muted(!current.muted)
    }

    pub fn increase(step: u8) -> Result<AudioState, String> {
        let current = Self::get()?.volume_percent;
        Self::set_volume(current.saturating_add(step).min(100))
    }

    pub fn decrease(step: u8) -> Result<AudioState, String> {
        let current = Self::get()?.volume_percent;
        Self::set_volume(current.saturating_sub(step))
    }
}
