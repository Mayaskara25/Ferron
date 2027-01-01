//! Speech models hosted by NVIDIA. They speak Riva's gRPC protocol, which needs only a
//! few message fields: https://github.com/nvidia-riva/common/tree/main/riva/proto
use reqwest::{blocking::Client, redirect::Policy};
use std::time::Duration;

const SERVER: &str = "https://grpc.nvcf.nvidia.com";
pub const SPEECH_RATE: usize = 44_100;
const LINEAR_PCM: u64 = 1;
const MAX_REPLY: usize = 64 << 20;

type Result<T> = std::result::Result<T, String>;

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}
fn number(out: &mut Vec<u8>, field: u64, value: u64) {
    varint(out, field << 3);
    varint(out, value);
}
fn bytes(out: &mut Vec<u8>, field: u64, value: &[u8]) {
    varint(out, field << 3 | 2);
    varint(out, value.len() as u64);
    out.extend(value);
}

fn read_varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = data.split_first()?;
        *data = rest;
        value |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// Every length-delimited value of one field, or nothing for a broken message.
fn fields(mut data: &[u8], wanted: u64) -> Option<Vec<&[u8]>> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let tag = read_varint(&mut data)?;
        let size = match tag & 7 {
            0 => {
                read_varint(&mut data)?;
                continue;
            }
            1 => 8,
            2 => usize::try_from(read_varint(&mut data)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let (value, rest) = data.split_at_checked(size)?;
        data = rest;
        if tag == wanted << 3 | 2 {
            found.push(value);
        }
    }
    Some(found)
}

/// Explains a failed call. The second value tells whether another try can help.
fn failure(status: &str, message: &str) -> (String, bool) {
    if message.contains("worker") || matches!(status, "4" | "14") {
        return ("NVIDIA has no free server for this speech model right now. Try again later.".into(), true);
    }
    let text = match status {
        "7" | "16" => "NVIDIA rejected the API key for this speech model.".into(),
        "5" | "12" => "This NVIDIA model does not support this kind of speech.".into(),
        "8" => "NVIDIA's request limit was reached. Try again later.".into(),
        _ => format!(
            "NVIDIA speech error: {}",
            message.chars().filter(|c| !c.is_control()).take(160).collect::<String>()
        ),
    };
    (text, false)
}

fn attempt(function: &str, key: &str, method: &str, body: Vec<u8>) -> std::result::Result<Vec<u8>, (String, bool)> {
    let no = |text: &str| (text.to_owned(), false);
    let response = Client::builder()
        .timeout(Duration::from_secs(45))
        .redirect(Policy::none())
        .build()
        .map_err(|_| no("Could not initialize speech."))?
        .post(format!("{SERVER}/{method}"))
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .header("function-id", function)
        .bearer_auth(key)
        .body(body)
        .send()
        .map_err(|e| if e.is_timeout() { failure("4", "") } else { no("Couldn't reach NVIDIA.") })?;
    let header = |name| response.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default();
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(failure("16", "")),
        429 => return Err(failure("8", "")),
        502..=504 => return Err(failure("14", "")),
        other => return Err(failure("", &format!("status {other}"))),
    }
    if !matches!(header("grpc-status"), "" | "0") {
        return Err(failure(header("grpc-status"), header("grpc-message")));
    }
    let reply = response.bytes().map_err(|_| no("NVIDIA's answer was interrupted."))?;
    message(&reply).map(<[u8]>::to_vec).ok_or_else(|| no("NVIDIA sent no usable answer."))
}

/// Removes the gRPC frame around a single uncompressed message.
fn message(reply: &[u8]) -> Option<&[u8]> {
    let (head, data) = reply.split_at_checked(5)?;
    let size = u32::from_be_bytes(head[1..].try_into().ok()?) as usize;
    (head[0] == 0 && size <= MAX_REPLY).then(|| data.get(..size))?
}

fn call(function: &str, key: Option<String>, method: &str, request: &[u8]) -> Result<Vec<u8>> {
    let key = key.ok_or("Enter your NVIDIA API key.")?;
    let mut body = vec![0];
    body.extend((request.len() as u32).to_be_bytes());
    body.extend(request);
    match attempt(function, &key, method, body.clone()) {
        // The first request often only wakes the server up.
        Err((_, true)) => attempt(function, &key, method, body),
        other => other,
    }
    .map_err(|(text, _)| text)
}

fn recognize_request(pcm: &[u8], rate: usize) -> Vec<u8> {
    let mut config = Vec::new();
    number(&mut config, 1, LINEAR_PCM);
    number(&mut config, 2, rate as u64);
    bytes(&mut config, 3, b"en-US");
    number(&mut config, 4, 1); // One alternative.
    number(&mut config, 7, 1); // One channel.
    number(&mut config, 11, 1); // Punctuation.
    let mut request = Vec::new();
    bytes(&mut request, 1, &config);
    bytes(&mut request, 2, pcm);
    request
}

fn transcript(reply: &[u8]) -> Option<String> {
    let mut text = String::new();
    for result in fields(reply, 1)? {
        if let Some(best) = fields(result, 1)?.first() {
            for part in fields(best, 1)? {
                text.push_str(std::str::from_utf8(part).ok()?);
                text.push(' ');
            }
        }
    }
    Some(text)
}

pub fn recognize(function: &str, key: Option<String>, pcm: &[u8], rate: usize) -> Result<String> {
    let request = recognize_request(pcm, rate);
    let reply = call(function, key, "nvidia.riva.asr.RivaSpeechRecognition/Recognize", &request)?;
    transcript(&reply).ok_or("NVIDIA sent an invalid transcript.".into())
}

/// Full voice name and language. Magpie voices can be given by first name.
fn voice(name: &str, model: &str) -> (String, String) {
    let magpie = model.to_ascii_lowercase().contains("magpie");
    let name = match name.trim() {
        "" if magpie => "Magpie-Multilingual.EN-US.Aria".into(),
        short if magpie && !short.contains('.') => format!("Magpie-Multilingual.EN-US.{short}"),
        full => full.to_owned(),
    };
    let language = name
        .split('.')
        .find_map(|part| {
            let (language, region) = part.split_once('-')?;
            (language.len() == 2 && region.len() == 2)
                .then(|| format!("{}-{}", language.to_lowercase(), region.to_uppercase()))
        })
        .unwrap_or("en-US".into());
    (name, language)
}

fn speech_request(text: &str, name: &str, model: &str) -> Vec<u8> {
    let (name, language) = voice(name, model);
    let mut request = Vec::new();
    bytes(&mut request, 1, text.as_bytes());
    bytes(&mut request, 2, language.as_bytes());
    number(&mut request, 3, LINEAR_PCM);
    number(&mut request, 4, SPEECH_RATE as u64);
    if !name.is_empty() {
        bytes(&mut request, 5, name.as_bytes());
    }
    request
}

/// Returns mono 16-bit audio at `SPEECH_RATE`.
pub fn synthesize(function: &str, key: Option<String>, text: &str, name: &str, model: &str) -> Result<Vec<u8>> {
    let request = speech_request(text, name, model);
    let reply = call(function, key, "nvidia.riva.tts.RivaSpeechSynthesis/Synthesize", &request)?;
    let audio = fields(&reply, 1).ok_or("NVIDIA sent invalid audio.")?.concat();
    if audio.is_empty() { Err("NVIDIA sent no audio.".into()) } else { Ok(audio) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_match_the_riva_definitions() {
        let speech = speech_request("Hi", "", "magpie-tts-multilingual");
        assert_eq!(fields(&speech, 1).unwrap(), [b"Hi"]);
        assert_eq!(fields(&speech, 2).unwrap(), [b"en-US"]);
        assert_eq!(fields(&speech, 5).unwrap(), [b"Magpie-Multilingual.EN-US.Aria"]);
        let audio = vec![7; 300];
        let request = recognize_request(&audio, 16_000);
        assert_eq!(fields(&request, 2).unwrap(), [&audio[..]]);
        assert_eq!(fields(fields(&request, 1).unwrap()[0], 3).unwrap(), [b"en-US"]);
        if let Ok(dir) = std::env::var("RIVA_DUMP_DIR") {
            std::fs::write(format!("{dir}/speech"), speech).unwrap();
            std::fs::write(format!("{dir}/recognize"), request).unwrap();
        }
    }

    #[test]
    fn reads_transcripts_and_rejects_broken_replies() {
        let mut reply = Vec::new();
        for words in ["open firefox", "and search"] {
            let (mut best, mut result) = (Vec::new(), Vec::new());
            bytes(&mut best, 1, words.as_bytes());
            best.extend([2 << 3 | 5, 0, 0, 128, 63]); // Confidence.
            bytes(&mut result, 1, &best);
            number(&mut result, 2, 1);
            bytes(&mut reply, 1, &result);
        }
        assert_eq!(transcript(&reply).unwrap().trim(), "open firefox and search");
        assert_eq!(transcript(b"").unwrap(), "");
        assert!(transcript(&reply[..reply.len() - 9]).is_none());
        let mut framed = vec![0];
        framed.extend((reply.len() as u32).to_be_bytes());
        framed.extend(&reply);
        assert_eq!(message(&framed), Some(&reply[..]));
        assert!(message(&framed[..9]).is_none() && message(b"").is_none());
    }

    #[test]
    fn voices_and_errors_are_understood() {
        let model = "magpie-tts-multilingual";
        assert_eq!(voice("Jason", model).0, "Magpie-Multilingual.EN-US.Jason");
        assert_eq!(voice("Magpie-Multilingual.FR-FR.Louise", model).1, "fr-FR");
        assert_eq!(voice("", "other"), (String::new(), "en-US".into()));
        assert!(failure("4", "reason:\"failed to establish link to worker\"").1);
        assert!(!failure("16", "").1);
    }
}
