use super::volume::AudioBackend;
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Output(String),
    Input(String),
    Stream(u64),
    Fallback,
}

impl Target {
    fn address(&self) -> (&str, String) {
        match self {
            Self::Output(name) => ("sink", name.clone()),
            Self::Input(name) => ("source", name.clone()),
            Self::Stream(index) => ("sink-input", index.to_string()),
            Self::Fallback => unreachable!("wpctl handles the fallback device"),
        }
    }
}

#[derive(Clone)]
pub struct Channel {
    pub target: Target,
    pub label: String,
    pub level: u32,
    pub muted: bool,
    pub balance: Option<i32>,
}

#[derive(Default)]
pub struct Mixer {
    pub outputs: Vec<Channel>,
    pub inputs: Vec<Channel>,
    pub streams: Vec<Channel>,
    pub fallback: Option<String>,
}

fn channel(item: &Value, kind: &str) -> Option<Channel> {
    let props = &item["properties"];
    let name = item["name"].as_str().unwrap_or_default();
    let target = match kind {
        "sinks" if !name.is_empty() => Target::Output(name.into()),
        "sources"
            if !name.is_empty()
                && !name.ends_with(".monitor")
                && props["device.class"] != "monitor" =>
        {
            Target::Input(name.into())
        }
        "sink_inputs" => Target::Stream(item["index"].as_u64()?),
        _ => return None,
    };
    let label = if let Target::Stream(index) = target {
        [
            "application.name",
            "application.process.binary",
            "media.name",
        ]
        .iter()
        .find_map(|key| props[*key].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Playback stream {index}"))
    } else {
        item["description"].as_str().unwrap_or(name).to_owned()
    };
    let volume = &item["volume"];
    let peak = volume
        .as_object()?
        .values()
        .filter_map(|v| v["value"].as_u64())
        .max()?;
    let balance = if kind == "sinks" && item["channel_map"] == "front-left,front-right" {
        let left = volume["front-left"]["value"].as_f64()?;
        let right = volume["front-right"]["value"].as_f64()?;
        Some(((right - left) * 100.0 / peak.max(1) as f64).round() as i32)
    } else {
        None
    };
    Some(Channel {
        target,
        label,
        level: (peak as f64 * 100. / 65536.).round() as u32,
        muted: item["mute"].as_bool()?,
        balance,
    })
}

fn parse(list: &Value, info: &Value) -> Result<Mixer, String> {
    let devices = |kind: &str, default: &str| -> Result<Vec<Channel>, String> {
        let mut items = list[kind]
            .as_array()
            .ok_or_else(|| format!("Missing {kind} in audio response"))?
            .iter()
            .filter_map(|item| channel(item, kind))
            .collect::<Vec<_>>();
        // The first entry is the active default. Streams retain server order.
        if let Some(name) = info[default].as_str() {
            items.sort_by_key(|item| item.target.address().1 != name);
        }
        Ok(items)
    };
    Ok(Mixer {
        outputs: devices("sinks", "default_sink_name")?,
        inputs: devices("sources", "default_source_name")?,
        streams: devices("sink_inputs", "")?,
        fallback: None,
    })
}

fn pactl(args: &[&str]) -> Result<Vec<u8>, String> {
    let result = Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("Cannot run pactl ({e})"))?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }
    Ok(result.stdout)
}

fn read_pulse() -> Result<Mixer, String> {
    let json = |cmd| {
        serde_json::from_slice(&pactl(&["-f", "json", cmd])?)
            .map_err(|e| format!("Invalid audio response ({e})"))
    };
    parse(&json("list")?, &json("info")?)
}

pub fn read() -> Result<Mixer, String> {
    read_pulse().or_else(|reason| {
        let state = AudioBackend::get().map_err(|_| reason.clone())?;
        Ok(Mixer {
            outputs: vec![Channel {
                target: Target::Fallback,
                label: "Default output".into(),
                level: state.volume_percent.into(),
                muted: state.muted,
                balance: None,
            }],
            fallback: Some(reason),
            ..Default::default()
        })
    })
}

pub enum Change {
    Default(Target),
    Volume(Channel),
    Mute(Target, bool),
    Test(String, Side),
}

fn levels(level: u32, balance: Option<i32>) -> Vec<String> {
    let Some(b) = balance else {
        return vec![format!("{level}%")];
    };
    [100 - b.max(0), 100 + b.min(0)]
        .map(|gain| ((level as f64 * gain as f64 * 65536. / 10000.).round() as u32).to_string())
        .to_vec()
}

impl Change {
    pub fn apply(self) -> Result<(), String> {
        match self {
            Self::Default(target) => {
                let (kind, id) = target.address();
                pactl(&[&format!("set-default-{kind}"), &id])?;
            }
            Self::Mute(Target::Fallback, mute) => {
                AudioBackend::set_muted(mute)?;
            }
            Self::Mute(target, mute) => {
                let (kind, id) = target.address();
                pactl(&[
                    &format!("set-{kind}-mute"),
                    &id,
                    if mute { "1" } else { "0" },
                ])?;
            }
            Self::Volume(item) if item.target == Target::Fallback => {
                AudioBackend::set_volume(item.level as u8)?;
            }
            Self::Volume(item) => {
                let (kind, id) = item.target.address();
                let cmd = format!("set-{kind}-volume");
                let values = levels(item.level, item.balance);
                let mut args = vec![cmd.as_str(), id.as_str()];
                args.extend(values.iter().map(String::as_str));
                pactl(&args)?;
            }
            Self::Test(name, side) => test_speaker(&name, side)?,
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum Side {
    Left,
    Right,
    Both,
}

fn tone(side: Side) -> Vec<u8> {
    let mut pcm = Vec::with_capacity(4 * 16800);
    for i in 0..16800 {
        let phase = std::f32::consts::PI * i as f32;
        let sample =
            (5200. * (phase / 16800.).sin().powi(2) * (phase * 880. / 48000.).sin()) as i16;
        let pair = match side {
            Side::Left => [sample, 0],
            Side::Right => [0, sample],
            Side::Both => [sample, sample],
        };
        for value in pair {
            pcm.extend(value.to_le_bytes());
        }
    }
    pcm
}

fn test_speaker(name: &str, side: Side) -> Result<(), String> {
    let mut child = Command::new("paplay")
        .args([
            "--raw",
            "--format=s16le",
            "--channels=2",
            "--rate=48000",
            "--device",
            name,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run paplay ({e})"))?;
    let written = child.stdin.take().unwrap().write_all(&tone(side));
    let result = child.wait().map_err(|e| e.to_string())?;
    if !result.success() {
        return Err("Speaker test failed".into());
    }
    written.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_monitors_and_apps() {
        let device =
            |name: &str| json!({"name":name,"mute":false,"volume":{"mono":{"value":32768}}});
        let mut app = device("music");
        app["index"] = json!(72);
        app["properties"] = json!({"application.name":"Player"});
        let list = json!({
            "sinks":[device("speakers"),device("headphones")],
            "sources":[device("speakers.monitor"),device("mic"),device("usb")],
            "sink_inputs":[app]
        });
        let mixer = parse(
            &list,
            &json!({"default_sink_name":"headphones","default_source_name":"usb"}),
        )
        .unwrap();
        assert_eq!(mixer.outputs[0].target, Target::Output("headphones".into()));
        assert_eq!(mixer.inputs.len(), 2);
        assert_eq!(mixer.inputs[0].target, Target::Input("usb".into()));
        assert_eq!(mixer.streams[0].label, "Player");
        assert_eq!(mixer.streams[0].target, Target::Stream(72));
        assert_eq!(mixer.streams[0].level, 50);
    }

    #[test]
    fn stereo_level_retains_balance() {
        for balance in [-100, -50, 0, 50, 100] {
            let values = levels(50, Some(balance));
            let output = json!({"name":"stereo","mute":true,"channel_map":"front-left,front-right",
                "volume":{"front-left":{"value":values[0].parse::<u32>().unwrap()},
                          "front-right":{"value":values[1].parse::<u32>().unwrap()}}});
            let state = channel(&output, "sinks").unwrap();
            assert_eq!(state.balance, Some(balance));
            assert_eq!(state.level, 50);
            assert!(state.muted);
        }
    }

    #[test]
    fn test_tone_is_isolated_to_the_chosen_side() {
        for (side, offset) in [(Side::Left, 0), (Side::Right, 2)] {
            let bytes = tone(side);
            assert!(
                bytes
                    .chunks_exact(4)
                    .any(|f| f[offset..offset + 2] != [0, 0])
            );
            assert!(
                bytes
                    .chunks_exact(4)
                    .all(|f| f[2 - offset..4 - offset] == [0, 0])
            );
        }
    }

    #[test]
    #[ignore = "requires a running audio server with an output"]
    fn live_devices() {
        let mixer = read_pulse().unwrap();
        assert!(!mixer.outputs.is_empty());
        eprintln!(
            "{} outputs, {} inputs, {} playback streams",
            mixer.outputs.len(),
            mixer.inputs.len(),
            mixer.streams.len()
        );
    }
}
