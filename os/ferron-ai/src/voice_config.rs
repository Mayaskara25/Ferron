//! Speech models and preferences. Shared between Ferron Settings and the assistant.
#![allow(dead_code)] // Each side uses part of it.
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Speech to text.
    Listen,
    /// Text to speech.
    Speak,
}

pub struct Download {
    pub kind: Kind,
    /// The archive name, its top folder and the installed folder.
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub megabytes: u64,
    pub sha256: &'static str,
}

const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
pub const RUNTIME: &str = "sherpa-onnx-v1.13.8-linux-x64-shared";
pub const RUNTIME_SHA256: &str = "c0bdb7907d3a74bba1d55d22bf4d9fa75586cf1530614ebe88a27b9118e015c4";
pub const RUNTIME_MEGABYTES: u64 = 28;

/// The first model of each kind is the default.
pub const DOWNLOADS: [Download; 9] = [
    Download {
        kind: Kind::Listen,
        id: "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
        name: "Moonshine Base",
        detail: "English. Accurate and fast. Recommended.",
        megabytes: 111,
        sha256: "43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891",
    },
    Download {
        kind: Kind::Listen,
        id: "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
        name: "Moonshine Tiny",
        detail: "English. The smallest and fastest.",
        megabytes: 29,
        sha256: "9ec31b342d8fa3240c3b81b8f82e1cf7e3ac467c93ca5a999b741d5887164f8d",
    },
    Download {
        kind: Kind::Listen,
        id: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
        name: "SenseVoice Small",
        detail: "English, Chinese, Cantonese, Japanese and Korean.",
        megabytes: 163,
        sha256: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
    },
    Download {
        kind: Kind::Listen,
        id: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        name: "Parakeet v3",
        detail: "25 European languages. Needs the most memory.",
        megabytes: 488,
        sha256: "45894326b0394a80b928be7f80dad937e94275acd0ebbd8de356c95f4d539f9d",
    },
    Download {
        kind: Kind::Speak,
        id: "vits-piper-en_US-lessac-medium-int8",
        name: "Piper Lessac",
        detail: "Clear American English voice. Recommended.",
        megabytes: 20,
        sha256: "f1c6d0295cf16087b05f80fdca5b44daca5cd78e2c425d419a42ba34929805f9",
    },
    Download {
        kind: Kind::Speak,
        id: "vits-piper-en_US-amy-medium-int8",
        name: "Piper Amy",
        detail: "Warm American English voice.",
        megabytes: 21,
        sha256: "bd23c0aa629eb3719448582f45ede49e8fa6a679061fed5eab16a6a6fd8e7e82",
    },
    Download {
        kind: Kind::Speak,
        id: "vits-piper-en_US-ryan-medium-int8",
        name: "Piper Ryan",
        detail: "Deeper American English voice.",
        megabytes: 21,
        sha256: "376eb489d42e98cb49f0e13a633e8d88580bd247ed8aacc298a733210404f771",
    },
    Download {
        kind: Kind::Speak,
        id: "kitten-nano-en-v0_8-int8",
        name: "Kitten Nano",
        detail: "Expressive English voice.",
        megabytes: 31,
        sha256: "6fa5be852612ce761094ba74ee6123b4fc4acfefa79bf64dc63acae4a83af2fd",
    },
    Download {
        kind: Kind::Speak,
        id: "kokoro-int8-en-v0_19",
        name: "Kokoro",
        detail: "The most natural English voice, but it starts more slowly.",
        megabytes: 103,
        sha256: "c9f0dd393615805b0bab050c340834d5e684e732aec91c0e860cd30e982c08bd",
    },
];

impl Download {
    pub fn url(&self) -> String {
        let release = match self.kind {
            Kind::Listen => "asr-models",
            Kind::Speak => "tts-models",
        };
        format!("{RELEASES}/{release}/{}.tar.bz2", self.id)
    }
}

pub fn runtime_url() -> String {
    format!("{RELEASES}/v1.13.8/{RUNTIME}.tar.bz2")
}

pub fn download(id: &str) -> Option<&'static Download> {
    DOWNLOADS.iter().find(|d| d.id == id)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub local: String,
    /// What the user calls the custom API.
    pub name: String,
    pub custom: bool,
    pub endpoint: String,
    pub model: String,
    /// Only used for speaking.
    pub voice: String,
    pub has_key: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            local: String::new(),
            name: String::new(),
            custom: false,
            endpoint: String::new(),
            model: String::new(),
            voice: String::new(),
            has_key: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    pub listen: Engine,
    pub speak: Engine,
    /// Saved custom APIs.
    pub listen_apis: Vec<Engine>,
    pub speak_apis: Vec<Engine>,
}

impl Voice {
    pub fn apis(&self, kind: Kind) -> &[Engine] {
        match kind {
            Kind::Listen => &self.listen_apis,
            Kind::Speak => &self.speak_apis,
        }
    }
    pub fn apis_mut(&mut self, kind: Kind) -> &mut Vec<Engine> {
        match kind {
            Kind::Listen => &mut self.listen_apis,
            Kind::Speak => &mut self.speak_apis,
        }
    }
    pub fn engine(&self, kind: Kind) -> &Engine {
        match kind {
            Kind::Listen => &self.listen,
            Kind::Speak => &self.speak,
        }
    }
    pub fn engine_mut(&mut self, kind: Kind) -> &mut Engine {
        match kind {
            Kind::Listen => &mut self.listen,
            Kind::Speak => &mut self.speak,
        }
    }
}

/// Lives next to the chat preferences in `ai.json`.
pub fn path(ai: &Path) -> PathBuf {
    ai.with_file_name("ai-voice.json")
}

pub fn read(ai: &Path) -> io::Result<Voice> {
    let mut voice: Voice = match fs::read(path(ai)) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Voice::default(),
        Err(e) => return Err(e),
    };
    for kind in [Kind::Listen, Kind::Speak] {
        let engine = voice.engine_mut(kind);
        if engine.local.is_empty() {
            engine.local = DOWNLOADS.iter().find(|d| d.kind == kind).unwrap().id.into();
        }
        // APIs saved before they had names.
        if !engine.endpoint.is_empty() && engine.name.is_empty() {
            engine.name = engine.model.clone();
            let api = Engine { custom: true, ..engine.clone() };
            voice.apis_mut(kind).push(api);
        }
    }
    Ok(voice)
}

fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}
pub fn runtime_dir() -> PathBuf {
    home().join(".local/lib/ferron/speech")
}
pub fn models_dir(kind: Kind) -> PathBuf {
    home().join(".local/share/ferron/ai/voice").join(match kind {
        Kind::Listen => "listen",
        Kind::Speak => "speak",
    })
}
pub fn runtime_ready() -> bool {
    runtime_dir().join("bin/sherpa-onnx-offline").is_file()
}

/// Every usable model on this computer, including folders added by hand.
pub fn installed(kind: Kind) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(models_dir(kind))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| arguments(kind, &e.path()).is_some())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

/// Recognizes the model in a folder by its files and returns the engine arguments.
pub fn arguments(kind: Kind, dir: &Path) -> Option<Vec<String>> {
    let mut files: Vec<String> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    // Prefer the smaller quantized weights when both are there.
    files.sort_by_key(|f| (!f.contains("int8"), f.clone()));
    let find = |test: &dyn Fn(&str) -> bool| {
        files.iter().find(|f| test(f)).map(|f| dir.join(f).display().to_string())
    };
    let model = |part: &str| {
        find(&|f| f.contains(part) && (f.ends_with(".onnx") || f.ends_with(".ort")))
    };
    let arg = |name: &str, value: String| format!("--{name}={value}");
    let tokens = find(&|f| f.ends_with("tokens.txt"))?;
    let mut args;
    match kind {
        Kind::Listen => {
            args = vec![arg("tokens", tokens)];
            if let Some(decoder) = model("decoder_model_merged") {
                args.push(arg("moonshine-encoder", model("encoder_model")?));
                args.push(arg("moonshine-merged-decoder", decoder));
            } else if let Some(joiner) = model("joiner") {
                args.push(arg("encoder", model("encoder")?));
                args.push(arg("decoder", model("decoder")?));
                args.push(arg("joiner", joiner));
                args.push(arg("model-type", "nemo_transducer".into()));
            } else if let Some(encoder) = model("encoder") {
                args.push(arg("whisper-encoder", encoder));
                args.push(arg("whisper-decoder", model("decoder")?));
            } else {
                args.push(arg("sense-voice-model", model("model")?));
                args.push(arg("sense-voice-use-itn", "true".into()));
            }
        }
        Kind::Speak => {
            let name = dir.file_name()?.to_string_lossy();
            let family = match find(&|f| f == "voices.bin") {
                Some(_) if name.contains("kokoro") => "kokoro",
                Some(_) => "kitten",
                None => "vits",
            };
            args = vec![
                arg(&format!("{family}-model"), model("")?),
                arg(&format!("{family}-tokens"), tokens),
                arg(&format!("{family}-data-dir"), find(&|f| f == "espeak-ng-data")?),
            ];
            if let Some(voices) = find(&|f| f == "voices.bin") {
                args.push(arg(&format!("{family}-voices"), voices));
            }
        }
    }
    Some(args)
}

/// The function id of a speech model hosted by NVIDIA. These use Riva instead of
/// the OpenAI-compatible endpoints.
pub fn nvidia_function(endpoint: &str) -> Option<&str> {
    let host = endpoint.trim().strip_prefix("https://")?.split('/').next()?;
    let id = host.strip_suffix(".invocation.api.nvcf.nvidia.com")?;
    (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then_some(id)
}

/// Speech services with their own request format. Everything else is treated as
/// OpenAI-compatible, which covers OpenAI, Groq, Mistral, Together and local servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    OpenAi,
    Nvidia,
    Fish,
    ElevenLabs,
    Deepgram,
    Cartesia,
    Gemini,
}

pub fn provider(endpoint: &str) -> Provider {
    if nvidia_function(endpoint).is_some() {
        return Provider::Nvidia;
    }
    let rest = endpoint.trim().strip_prefix("https://").unwrap_or_default();
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    match host {
        "api.fish.audio" => Provider::Fish,
        "api.elevenlabs.io" => Provider::ElevenLabs,
        "api.deepgram.com" => Provider::Deepgram,
        "api.cartesia.ai" => Provider::Cartesia,
        "generativelanguage.googleapis.com" if !path.contains("openai") => Provider::Gemini,
        _ => Provider::OpenAi,
    }
}

impl Provider {
    /// What to enter as the voice.
    pub fn voice_hint(self) -> &'static str {
        match self {
            Provider::OpenAi => "alloy",
            Provider::Nvidia => "Magpie-Multilingual.EN-US.Aria",
            Provider::Fish => "Voice model ID · optional",
            Provider::ElevenLabs | Provider::Cartesia => "Voice ID · optional",
            Provider::Deepgram => "Part of the model ID",
            Provider::Gemini => "Kore",
        }
    }
}

/// Accepts an API base ending in `/v1` or the full URL of the speech endpoint.
pub fn api_url(kind: Kind, endpoint: &str) -> String {
    let path = match kind {
        Kind::Listen => "/audio/transcriptions",
        Kind::Speak => "/audio/speech",
    };
    let base = endpoint.trim().trim_end_matches('/');
    if base.ends_with(path) { base.into() } else { format!("{base}{path}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_models_by_their_files() {
        let root = env::temp_dir().join(format!("ferron-voice-{}", std::process::id()));
        for (kind, name, files, expected) in [
            (Kind::Listen, "moonshine", &["encoder_model.ort", "decoder_model_merged.ort", "tokens.txt"][..], "--moonshine-encoder="),
            (Kind::Listen, "parakeet", &["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"], "--joiner="),
            (Kind::Listen, "whisper", &["tiny-encoder.onnx", "tiny-encoder.int8.onnx", "tiny-decoder.int8.onnx", "tiny-tokens.txt"], "--whisper-encoder="),
            (Kind::Listen, "sense", &["model.int8.onnx", "tokens.txt"], "--sense-voice-model="),
            (Kind::Speak, "piper", &["en.onnx", "en.onnx.json", "tokens.txt", "espeak-ng-data"], "--vits-model="),
            (Kind::Speak, "kokoro-x", &["model.onnx", "voices.bin", "tokens.txt", "espeak-ng-data"], "--kokoro-voices="),
            (Kind::Speak, "kitten-x", &["model.onnx", "voices.bin", "tokens.txt", "espeak-ng-data"], "--kitten-voices="),
        ] {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            assert!(arguments(kind, &dir).is_none());
            for file in files {
                fs::write(dir.join(file), b"").unwrap();
            }
            let args = arguments(kind, &dir).unwrap();
            assert!(args.iter().any(|a| a.starts_with(expected)), "{args:?}");
            assert!(!args.iter().any(|a| a.ends_with(".json") || a.ends_with("encoder.onnx")));
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn older_custom_apis_get_a_name_once() {
        let dir = env::temp_dir().join(format!("ferron-voice-old-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ai = dir.join("ai.json");
        fs::write(path(&ai), r#"{"speak":{"custom":true,"endpoint":"https://x.test","model":"tts"}}"#).unwrap();
        let voice = read(&ai).unwrap();
        assert_eq!((voice.speak.name.as_str(), voice.apis(Kind::Speak)), ("tts", &[voice.speak.clone()][..]));
        assert!(voice.listen_apis.is_empty());
        fs::write(path(&ai), serde_json::to_vec(&voice).unwrap()).unwrap();
        assert_eq!(read(&ai).unwrap(), voice);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn recognizes_models_hosted_by_nvidia() {
        let id = "877104f7-e885-42b9-8de8-f6e4c6303969";
        for end in ["", "/", "/v1/audio/synthesize"] {
            let url = format!("https://{id}.invocation.api.nvcf.nvidia.com{end}");
            assert_eq!(nvidia_function(&url), Some(id));
        }
        for url in ["https://api.openai.com/v1", "https://evil.test/a.invocation.api.nvcf.nvidia.com"] {
            assert_eq!(nvidia_function(url), None);
        }
    }
    #[test]
    fn recognizes_providers_by_their_host() {
        for (url, expected) in [
            ("https://api.fish.audio/v1/tts", Provider::Fish),
            ("https://api.elevenlabs.io", Provider::ElevenLabs),
            ("https://api.groq.com/openai/v1/audio/transcriptions", Provider::OpenAi),
            ("https://generativelanguage.googleapis.com/v1beta/openai", Provider::OpenAi),
            ("https://generativelanguage.googleapis.com/v1beta", Provider::Gemini),
            ("http://127.0.0.1:8000/v1", Provider::OpenAi),
            ("https://x.test/https://api.fish.audio", Provider::OpenAi),
        ] {
            assert_eq!(provider(url), expected, "{url}");
        }
    }
    #[test]
    fn defaults_and_partial_files() {
        let voice: Voice = serde_json::from_str(r#"{"speak":{"custom":true}}"#).unwrap();
        assert!(voice.speak.custom && !voice.listen.custom);
        let missing = read(Path::new("/nonexistent/ai.json")).unwrap();
        for kind in [Kind::Listen, Kind::Speak] {
            assert_eq!(download(&missing.engine(kind).local).unwrap().kind, kind);
        }
        for endpoint in ["https://x.test/v1/", "https://x.test/v1/audio/speech"] {
            assert_eq!(api_url(Kind::Speak, endpoint), "https://x.test/v1/audio/speech");
        }
    }
}
