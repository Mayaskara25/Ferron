//! Requests and replies of online speech services.
use crate::{
    conversation::check_url,
    riva,
    voice::wav,
    voice_config::{self as voices, Engine, Kind, Provider},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder, Response},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

type Result<T> = std::result::Result<T, String>;
type Key = Option<String>;

const MAX_AUDIO: u64 = 64 << 20;
/// Helps Whisper spell commands. It says nothing about this computer.
const HINT: &str = "Open VS Code. Open Brave. Open Firefox in tab 2. Minimize this window. Go to tab 3.";
const CARTESIA_VERSION: &str = "2024-11-13";

fn or<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.trim().is_empty() { default } else { value.trim() }
}

/// Names end up in URLs, headers and forms.
fn plain(value: &str) -> Result<&str> {
    let ok = value.len() <= 200 && value.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '?' | '#' | '"'));
    if ok && !value.contains("..") { Ok(value) } else { Err("Check the model ID and voice.".into()) }
}

/// The full URL of one service. Only the host of the entered URL matters for known services.
fn url(kind: Kind, engine: &Engine) -> Result<Url> {
    let model = plain(engine.model.trim())?;
    let voice = plain(engine.voice.trim())?;
    let text = match (voices::provider(&engine.endpoint), kind) {
        (Provider::OpenAi, _) => voices::api_url(kind, &engine.endpoint),
        (Provider::Nvidia, _) => engine.endpoint.trim().into(),
        (Provider::Fish, Kind::Speak) => "https://api.fish.audio/v1/tts".into(),
        (Provider::Fish, Kind::Listen) => "https://api.fish.audio/v1/asr".into(),
        (Provider::ElevenLabs, Kind::Speak) => format!(
            "https://api.elevenlabs.io/v1/text-to-speech/{}?output_format=pcm_24000",
            or(voice, "JBFqnCBsd6RMkjVDRZzb")
        ),
        (Provider::ElevenLabs, Kind::Listen) => "https://api.elevenlabs.io/v1/speech-to-text".into(),
        (Provider::Deepgram, Kind::Speak) => {
            format!("https://api.deepgram.com/v1/speak?model={model}&encoding=linear16&container=wav")
        }
        (Provider::Deepgram, Kind::Listen) => {
            format!("https://api.deepgram.com/v1/listen?model={model}&smart_format=true")
        }
        (Provider::Cartesia, Kind::Speak) => "https://api.cartesia.ai/tts/bytes".into(),
        (Provider::Cartesia, Kind::Listen) => "https://api.cartesia.ai/stt".into(),
        (Provider::Gemini, _) => format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            model.trim_start_matches("models/")
        ),
    };
    let url = Url::parse(&text).map_err(|_| "Invalid speech URL.")?;
    check_url(&url)?;
    Ok(url)
}

/// Checks the address and key without sending anything.
pub fn check(kind: Kind, engine: &Engine, key: Key) -> Result<()> {
    url(kind, engine)?;
    if key.is_none() && voices::provider(&engine.endpoint) != Provider::OpenAi {
        return Err("Enter the API key of this provider.".into());
    }
    Ok(())
}

fn request(kind: Kind, engine: &Engine, key: Key) -> Result<RequestBuilder> {
    let request = Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(Policy::none())
        .build()
        .map_err(|_| "Could not initialize speech.")?
        .post(url(kind, engine)?);
    let Some(key) = key else { return Ok(request) };
    Ok(match voices::provider(&engine.endpoint) {
        Provider::ElevenLabs => request.header("xi-api-key", key),
        Provider::Deepgram => request.header("Authorization", format!("Token {key}")),
        Provider::Gemini => request.header("x-goog-api-key", key),
        Provider::Cartesia => request.bearer_auth(key).header("Cartesia-Version", CARTESIA_VERSION),
        _ => request.bearer_auth(key),
    })
}

/// The explanation inside an error reply, without anything that could be a secret or markup.
fn reason(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let text = ["/error/message", "/detail/message", "/message", "/err_msg", "/error", "/detail"]
        .iter()
        .find_map(|path| value.pointer(path)?.as_str())?;
    let text: String = text.chars().filter(|c| !c.is_control()).take(160).collect();
    (!text.trim().is_empty()).then(|| text.trim().trim_end_matches('.').to_owned())
}

fn send(request: RequestBuilder) -> Result<Response> {
    let response = request.send().map_err(|e| {
        if e.is_timeout() { "The speech provider took too long to answer." } else { "Couldn't reach the speech provider." }
    })?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(response);
    }
    let mut body = String::new();
    let _ = response.take(16 << 10).read_to_string(&mut body);
    let why = match status {
        401 | 403 => "The speech provider rejected the API key",
        402 => "The speech provider needs credit",
        404 | 405 => "The provider doesn't know this URL or model",
        429 => "The provider's request limit was reached",
        _ => "The speech provider reported a problem",
    };
    Err(match reason(&body) {
        Some(reason) => format!("{why}: {reason}."),
        None => format!("{why} ({status})."),
    })
}

fn form(request: RequestBuilder, fields: &[(&str, &str)], file: &str, audio: &[u8]) -> RequestBuilder {
    const BOUNDARY: &str = "ferron-4b1f7c2e9a6d4c0f";
    let mut body = Vec::new();
    for (name, value) in fields {
        let value = value.replace(['\r', '\n'], "");
        body.extend(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes(),
        );
    }
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{file}\"; filename=\"speech.wav\"\r\n\
             Content-Type: audio/wav\r\n\r\n"
        )
        .bytes(),
    );
    body.extend(audio);
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").bytes());
    request
        .header("Content-Type", format!("multipart/form-data; boundary={BOUNDARY}"))
        .body(body)
}

pub fn transcribe(engine: &Engine, key: Key, pcm: &[u8], rate: usize) -> Result<String> {
    let provider = voices::provider(&engine.endpoint);
    if let Some(function) = voices::nvidia_function(&engine.endpoint) {
        return riva::recognize(function, key, pcm, rate);
    }
    let audio = wav(pcm, rate);
    let model = engine.model.trim();
    let request = request(Kind::Listen, engine, key)?;
    let request = match provider {
        Provider::Fish => form(request, &[("ignore_timestamps", "true")], "audio", &audio),
        Provider::ElevenLabs => {
            form(request, &[("model_id", model), ("tag_audio_events", "false")], "file", &audio)
        }
        Provider::Cartesia => form(request, &[("model", model), ("language", "en")], "file", &audio),
        Provider::Deepgram => request.header("Content-Type", "audio/wav").body(audio),
        Provider::Gemini => request.json(&json!({"contents": [{"parts": [
            {"text": "Transcribe this recording. Reply with the spoken words only, or nothing if there are none."},
            {"inlineData": {"mimeType": "audio/wav", "data": BASE64.encode(audio)}},
        ]}]})),
        _ => form(request, &[("model", model), ("response_format", "json"), ("prompt", HINT)], "file", &audio),
    };
    let reply: Value = send(request)?.json().map_err(|_| "Invalid speech response.")?;
    transcript(provider, &reply).ok_or("The provider returned no text.".into())
}

fn transcript(provider: Provider, reply: &Value) -> Option<String> {
    let path = match provider {
        Provider::Deepgram => "/results/channels/0/alternatives/0/transcript",
        Provider::Gemini => "/candidates/0/content/parts/0/text",
        _ => "/text",
    };
    match reply.pointer(path).and_then(Value::as_str) {
        Some(text) => Some(text.to_owned()),
        // Gemini leaves the text out when nothing was said.
        None => (provider == Provider::Gemini && reply["candidates"].is_array()).then(String::new),
    }
}

/// Returns a complete audio file.
pub fn speech(engine: &Engine, key: Key, text: &str) -> Result<Vec<u8>> {
    let provider = voices::provider(&engine.endpoint);
    let (model, voice) = (engine.model.trim(), engine.voice.trim());
    if let Some(function) = voices::nvidia_function(&engine.endpoint) {
        return riva::synthesize(function, key, text, voice, model).map(|pcm| wav(&pcm, riva::SPEECH_RATE));
    }
    let request = request(Kind::Speak, engine, key)?;
    let request = match provider {
        Provider::Fish => request.header("model", model).json(&fish(text, voice)),
        Provider::ElevenLabs => request.json(&json!({"text": text, "model_id": model})),
        Provider::Deepgram => request.json(&json!({"text": text})),
        Provider::Cartesia => request.json(&json!({
            "model_id": model,
            "transcript": text,
            "voice": {"mode": "id", "id": or(voice, "694f9389-aac1-45b6-b726-9d9369183238")},
            "output_format": {"container": "wav", "encoding": "pcm_s16le", "sample_rate": 44100},
            "language": "en",
        })),
        Provider::Gemini => request.json(&json!({
            "contents": [{"parts": [{"text": format!("Say: {text}")}]}],
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": or(voice, "Kore")}}},
            },
        })),
        _ => {
            let mut body = json!({"model": model, "input": text, "response_format": "wav"});
            if !voice.is_empty() {
                body["voice"] = json!(voice);
            }
            request.json(&body)
        }
    };
    let mut audio = Vec::new();
    send(request)?
        .take(MAX_AUDIO)
        .read_to_end(&mut audio)
        .map_err(|_| "The speech provider's answer was interrupted.")?;
    let audio = match provider {
        Provider::ElevenLabs => wav(&audio, 24_000),
        Provider::Gemini => {
            let reply: Value = serde_json::from_slice(&audio).map_err(|_| "Invalid speech response.")?;
            let data = reply
                .pointer("/candidates/0/content/parts/0/inlineData/data")
                .and_then(Value::as_str)
                .ok_or("The provider returned no audio.")?;
            wav(&BASE64.decode(data).map_err(|_| "Invalid speech response.")?, 24_000)
        }
        _ => repair(audio),
    };
    if audio.len() < 64 || audio.starts_with(b"{") {
        return Err("The provider returned no audio.".into());
    }
    Ok(audio)
}

fn fish(text: &str, voice: &str) -> Value {
    let mut body = json!({"text": text, "format": "wav", "latency": "balanced"});
    if !voice.is_empty() {
        body["reference_id"] = json!(voice);
    }
    body
}

/// Streaming services don't know the length of a WAV file when they write its start.
fn repair(mut audio: Vec<u8>) -> Vec<u8> {
    if !audio.starts_with(b"RIFF") || audio.get(8..12) != Some(b"WAVE") {
        return audio;
    }
    let total = audio.len();
    let mut at = 12;
    while let Some(head) = audio.get(at..at + 8) {
        let size = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
        if &head[..4] == b"data" {
            let real = total - at - 8;
            if size == 0 || size > real {
                audio[at + 4..at + 8].copy_from_slice(&(real as u32).to_le_bytes());
                audio[4..8].copy_from_slice(&((total - 8) as u32).to_le_bytes());
            }
            break;
        }
        at = at.saturating_add(8 + size + size % 2);
    }
    audio
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(endpoint: &str, model: &str, voice: &str) -> Engine {
        Engine { custom: true, endpoint: endpoint.into(), model: model.into(), voice: voice.into(), ..Engine::default() }
    }

    #[test]
    fn every_provider_gets_its_own_address() {
        for (kind, base, model, voice, expected) in [
            (Kind::Speak, "https://api.fish.audio/v1/tts", "s3-pro-free", "", "https://api.fish.audio/v1/tts"),
            (Kind::Listen, "https://api.fish.audio", "", "", "https://api.fish.audio/v1/asr"),
            (Kind::Speak, "https://api.elevenlabs.io/v1", "eleven_v4", "abc", "https://api.elevenlabs.io/v1/text-to-speech/abc?output_format=pcm_24000"),
            (Kind::Listen, "https://api.deepgram.com", "nova-3", "", "https://api.deepgram.com/v1/listen?model=nova-3&smart_format=true"),
            (Kind::Speak, "https://generativelanguage.googleapis.com", "models/tts", "", "https://generativelanguage.googleapis.com/v1beta/models/tts:generateContent"),
            (Kind::Listen, "https://api.groq.com/openai/v1/audio/transcriptions", "whisper-large-v3", "", "https://api.groq.com/openai/v1/audio/transcriptions"),
        ] {
            assert_eq!(url(kind, &engine(base, model, voice)).unwrap().as_str(), expected);
        }
        assert!(url(Kind::Speak, &engine("https://api.elevenlabs.io", "m", "../../x")).is_err());
        assert!(url(Kind::Speak, &engine("http://x.test/v1", "m", "")).is_err());
        assert!(check(Kind::Speak, &engine("https://api.fish.audio", "s1", ""), None).is_err());
    }

    #[test]
    fn reads_every_reply_format() {
        let deepgram = json!({"results": {"channels": [{"alternatives": [{"transcript": "hi"}]}]}});
        assert_eq!(transcript(Provider::Deepgram, &deepgram).unwrap(), "hi");
        assert_eq!(transcript(Provider::Fish, &json!({"text": "hi", "duration": 1})).unwrap(), "hi");
        assert_eq!(transcript(Provider::Gemini, &json!({"candidates": [{}]})).unwrap(), "");
        assert!(transcript(Provider::OpenAi, &json!({"error": "x"})).is_none());
        assert_eq!(reason(r#"{"status":400,"message":"Bad model."}"#).unwrap(), "Bad model");
        assert_eq!(reason(r#"{"error":{"message":"No quota"}}"#).unwrap(), "No quota");
        assert!(reason("<html>").is_none());
    }

    #[test]
    fn repairs_streamed_wav_files() {
        let good = wav(&[1; 400], 16_000);
        for size in [0u32, u32::MAX] {
            let mut streamed = good.clone();
            streamed[4..8].copy_from_slice(&size.to_le_bytes());
            streamed[40..44].copy_from_slice(&size.to_le_bytes());
            assert_eq!(repair(streamed), good);
        }
        assert_eq!(repair(good.clone()), good);
        assert_eq!(repair(b"ID3 mp3".to_vec()), b"ID3 mp3");
    }
}
