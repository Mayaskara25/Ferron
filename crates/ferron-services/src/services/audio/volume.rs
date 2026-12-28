use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioState {
    pub volume_percent: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: u32,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDevices {
    pub sinks: Vec<AudioDevice>,
    pub sources: Vec<AudioDevice>,
}

pub fn parse_wpctl_audio_devices(status: &str) -> AudioDevices {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Sinks,
        Sources,
    }

    let mut in_audio = false;
    let mut section = Section::None;
    let mut devices = AudioDevices::default();

    for raw in status.lines() {
        let trimmed = raw.trim();
        if !raw.starts_with(' ') && !raw.starts_with('\t') && !trimmed.is_empty() {
            in_audio = trimmed == "Audio";
            section = Section::None;
            continue;
        }
        if !in_audio {
            continue;
        }

        let stripped = raw
            .trim_start_matches([' ', '\t', '│', '├', '└', '─']);
        if stripped.starts_with("Sinks:") {
            section = Section::Sinks;
            continue;
        }
        if stripped.starts_with("Sources:") {
            section = Section::Sources;
            continue;
        }
        if stripped.starts_with("Devices:")
            || stripped.starts_with("Filters:")
            || stripped.starts_with("Streams:")
        {
            section = Section::None;
            continue;
        }

        if section == Section::None || stripped.is_empty() {
            continue;
        }

        let (is_default, rest) = match stripped.strip_prefix('*') {
            Some(after) => (true, after.trim_start()),
            None => (false, stripped),
        };

        let Some((id_str, after_id)) = rest.split_once('.') else {
            continue;
        };
        let Ok(id) = id_str.trim().parse::<u32>() else {
            continue;
        };

        let name_part = after_id.split(" [").next().unwrap_or(after_id).trim();
        if name_part.is_empty() {
            continue;
        }

        let device = AudioDevice {
            id,
            name: name_part.to_owned(),
            is_default,
        };
        match section {
            Section::Sinks => devices.sinks.push(device),
            Section::Sources => devices.sources.push(device),
            Section::None => {}
        }
    }

    devices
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
        let output = Self::run(&["get-volume", "@DEFAULT_AUDIO_SINK@"])?;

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

        let volume_percent = (value * 100.0).round().clamp(0.0, 255.0) as u8;

        Ok(AudioState {
            volume_percent,
            muted,
        })
    }

    pub fn set_volume(percent: u8) -> Result<AudioState, String> {
        let percent = percent.min(100);
        let value = format!("{percent}%");

        Self::run(&["set-volume", "@DEFAULT_AUDIO_SINK@", &value])?;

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

    pub fn list_devices() -> Result<AudioDevices, String> {
        let output = Self::run(&["status"])?;
        Ok(parse_wpctl_audio_devices(&output))
    }

    pub fn set_default_device(id: u32) -> Result<AudioDevices, String> {
        let id_str = id.to_string();
        Self::run(&["set-default", &id_str])?;
        Self::list_devices()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_audio_sinks_and_sources_ignoring_video() {
        let sample = "\
PipeWire 'pipewire-0' [1.6.12]
Audio
 ├─ Devices:
 │      47. TU117 High Definition Audio Controller [alsa]
 │  
 ├─ Sinks:
 │  *   59. Built-in Audio Analog Stereo        [vol: 1.00]
 │      62. WH-1000XM5 Headphones               [vol: 0.55 MUTED]
 │  
 ├─ Sources:
 │  *   60. Built-in Audio Analog Stereo        [vol: 0.27]
 │      63. USB Condenser Microphone            [vol: 0.80]
 │  
 └─ Streams:

Video
 ├─ Sinks:
 │      99. Should Not Appear
 ├─ Sources:
 │  *   65. HP TrueVision HD Camera (V4L2)
";
        let devices = parse_wpctl_audio_devices(sample);
        assert_eq!(devices.sinks.len(), 2);
        assert_eq!(devices.sinks[0].id, 59);
        assert!(devices.sinks[0].is_default);
        assert_eq!(devices.sinks[0].name, "Built-in Audio Analog Stereo");
        assert_eq!(devices.sinks[1].id, 62);
        assert!(!devices.sinks[1].is_default);
        assert_eq!(devices.sinks[1].name, "WH-1000XM5 Headphones");

        assert_eq!(devices.sources.len(), 2);
        assert_eq!(devices.sources[0].id, 60);
        assert!(devices.sources[0].is_default);
        assert_eq!(devices.sources[1].id, 63);
        assert!(!devices.sources[1].is_default);
        assert_eq!(devices.sources[1].name, "USB Condenser Microphone");
    }
}
