//! Microphone input and spoken answers for the Dynamic Island.
//!
//! Every command exits as soon as its standard input closes, so no speech model can
//! outlive the island. Speech programs run once per sentence and keep nothing loaded.
use crate::{
    config,
    conversation::{api_key, check_url},
    voice_config::{self as voices, Engine, Kind},
};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const RATE: usize = 16_000;
/// 20 ms of audio.
const FRAME: usize = RATE / 50;
const MAX_SPEECH: usize = RATE * 28;

/// Children to stop when the island closes.
static CHILDREN: Mutex<Vec<Child>> = Mutex::new(Vec::new());
static STOPPING: AtomicBool = AtomicBool::new(false);

type Result<T> = std::result::Result<T, String>;

fn emit(event: Value) {
    let mut out = io::stdout().lock();
    if writeln!(out, "{event}").and_then(|_| out.flush()).is_err() {
        stop();
    }
}

fn stop() -> ! {
    STOPPING.store(true, Ordering::SeqCst);
    for child in CHILDREN.lock().unwrap().iter_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_dir_all(scratch());
    std::process::exit(0)
}

/// Private memory-backed storage for the audio of this process.
fn scratch() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join(format!("ferron-voice-{}", std::process::id()))
}

fn prepare() -> Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = scratch();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|_| "Cannot store audio.")?;
    Ok(dir)
}

/// Starts a child that stops together with this process. Returns its id.
fn start(command: &mut Command, missing: &str) -> Result<(u32, Option<std::process::ChildStdout>)> {
    let mut children = CHILDREN.lock().unwrap();
    if STOPPING.load(Ordering::SeqCst) {
        return Err("Stopped.".into());
    }
    let mut child = command.stdin(Stdio::null()).spawn().map_err(|_| missing)?;
    let id = child.id();
    let output = child.stdout.take();
    children.push(child);
    Ok((id, output))
}

fn finish(id: u32) -> bool {
    loop {
        {
            let mut children = CHILDREN.lock().unwrap();
            let Some(at) = children.iter().position(|c| c.id() == id) else {
                return false;
            };
            if let Ok(Some(status)) = children[at].try_wait() {
                children.remove(at);
                return status.success();
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn kill(id: u32) {
    if let Some(child) = CHILDREN.lock().unwrap().iter_mut().find(|c| c.id() == id) {
        let _ = child.kill();
    }
    finish(id);
}

fn engine(kind: Kind) -> Result<Engine> {
    let path = config::path().map_err(|_| "No settings directory.")?;
    voices::read(&path)
        .map(|v| v.engine(kind).clone())
        .map_err(|_| "Cannot read speech preferences.".into())
}

fn local(kind: Kind, id: &str) -> Result<Command> {
    let (program, missing) = match kind {
        Kind::Listen => ("sherpa-onnx-offline", "Download a speech to text model in Ferron AI settings."),
        Kind::Speak => ("sherpa-onnx-offline-tts", "Download a voice in Ferron AI settings."),
    };
    let args = (!id.contains('/') && voices::runtime_ready())
        .then(|| voices::arguments(kind, &voices::models_dir(kind).join(id)))
        .flatten()
        .ok_or(missing)?;
    let runtime = voices::runtime_dir();
    let mut command = Command::new(runtime.join("bin").join(program));
    command
        .env("LD_LIBRARY_PATH", runtime.join("lib"))
        .arg("--num-threads=4")
        .args(args)
        .stderr(Stdio::null());
    Ok(command)
}

fn client(engine: &Engine, kind: Kind) -> Result<reqwest::blocking::RequestBuilder> {
    let url = Url::parse(&voices::api_url(kind, &engine.endpoint)).map_err(|_| "Invalid speech URL.")?;
    check_url(&url)?;
    let client = Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(Policy::none())
        .build()
        .map_err(|_| "Could not initialize speech.")?;
    let request = client.post(url);
    Ok(if engine.has_key {
        request.bearer_auth(api_key(&engine.endpoint)?)
    } else {
        request
    })
}

fn send(request: reqwest::blocking::RequestBuilder) -> Result<reqwest::blocking::Response> {
    let response = request.send().map_err(|_| "Couldn't reach the speech provider.")?;
    if !response.status().is_success() {
        return Err(format!("Speech provider returned {}.", response.status()));
    }
    Ok(response)
}

/// Checks a choice without starting the microphone.
fn check(kind: Kind, engine: &Engine) -> Result<()> {
    if engine.custom { client(engine, kind).map(drop) } else { local(kind, &engine.local).map(drop) }
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

fn transcribe(engine: &Engine, samples: &[i16]) -> Result<String> {
    let audio = wav(samples);
    let text = if engine.custom {
        const BOUNDARY: &str = "ferron-4b1f7c2e9a6d4c0f";
        let mut body = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{}\r\n\
             --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"response_format\"\r\n\r\njson\r\n\
             --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\n\
             Content-Type: audio/wav\r\n\r\n",
            engine.model.replace(['\r', '\n'], "")
        )
        .into_bytes();
        body.extend(audio);
        body.extend(format!("\r\n--{BOUNDARY}--\r\n").into_bytes());
        let request = client(engine, Kind::Listen)?
            .header("Content-Type", format!("multipart/form-data; boundary={BOUNDARY}"))
            .body(body);
        let reply: Value = send(request)?.json().map_err(|_| "Invalid speech response.")?;
        reply["text"].as_str().ok_or("The provider returned no text.")?.to_owned()
    } else {
        let file = prepare()?.join("speech.wav");
        fs::write(&file, audio).map_err(|_| "Cannot store audio.")?;
        // Results go to standard output or error, depending on the version.
        let log = file.with_extension("txt");
        let out = fs::File::create(&log).map_err(|_| "Cannot store text.")?;
        let err = out.try_clone().map_err(|_| "Cannot store text.")?;
        let mut command = local(Kind::Listen, &engine.local)?;
        let (id, _) = start(command.arg(&file).stdout(out).stderr(err), "Speech to text is not installed.")?;
        let ok = finish(id);
        let output = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(&file);
        let _ = fs::remove_file(&log);
        if !ok {
            return Err("The speech to text model failed. Download it again in Settings.".into());
        }
        recognized(&output).ok_or("The speech to text model returned nothing.")?
    };
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn recognized(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l).ok()?["text"].as_str().map(str::to_owned))
}

/// Finds where speech starts and ends, so the model only runs on real speech.
#[derive(Default)]
struct Detector {
    floor: Option<f32>,
    loud: usize,
    quiet: usize,
    speaking: bool,
}

#[derive(Debug, PartialEq)]
enum Heard {
    Nothing,
    Speech,
    End,
}

impl Detector {
    fn frame(&mut self, level: f32) -> Heard {
        let floor = self.floor.get_or_insert(level.min(0.01));
        // Follow quieter rooms quickly and louder ones slowly.
        let rate = if level < *floor { 0.2 } else if self.speaking { 0. } else { 0.01 };
        *floor += (level - *floor) * rate;
        let threshold = (*floor * 3.).clamp(0.007, 0.08);
        if level > threshold {
            self.loud += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
            if !self.speaking {
                self.loud = self.loud.saturating_sub(1);
            }
        }
        if !self.speaking && self.loud >= 6 {
            self.speaking = true;
        }
        match self.speaking {
            true if self.quiet >= 55 => Heard::End,
            true => Heard::Speech,
            false => Heard::Nothing,
        }
    }
}

fn level(frame: &[i16]) -> f32 {
    let sum: f32 = frame.iter().map(|s| (*s as f32 / 32768.).powi(2)).sum();
    (sum / frame.len().max(1) as f32).sqrt()
}

/// Waits for one spoken sentence and prints it. A line on standard input ends it early.
fn listen() -> Result<()> {
    let engine = engine(Kind::Listen)?;
    check(Kind::Listen, &engine)?;
    let early = std::sync::Arc::new(AtomicBool::new(false));
    let flag = early.clone();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if line.is_err() {
                break;
            }
            flag.store(true, Ordering::SeqCst);
        }
        stop()
    });
    let (id, output) = start(
        Command::new("pw-record")
            .args(["--rate=16000", "--channels=1", "--format=s16", "--latency=40ms", "--raw", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
        "Install pipewire-utils to use the microphone.",
    )?;
    let mut output = output.unwrap();
    let mut detector = Detector::default();
    let mut samples: Vec<i16> = Vec::new();
    let mut bytes = [0; FRAME * 2];
    let mut frames = 0;
    loop {
        if output.read_exact(&mut bytes).is_err() {
            kill(id);
            return Err("The microphone is unavailable.".into());
        }
        let frame: Vec<i16> =
            bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let volume = level(&frame);
        samples.extend(frame);
        frames += 1;
        if frames % 3 == 0 {
            emit(json!({"level": (volume * 9.).min(1.)}));
        }
        let heard = detector.frame(volume);
        if heard == Heard::Nothing {
            // Keep a moment from before the first word.
            let extra = samples.len().saturating_sub(RATE / 2);
            samples.drain(..extra);
        }
        let asked = early.swap(false, Ordering::SeqCst) && heard == Heard::Speech;
        if heard == Heard::End || asked || samples.len() >= MAX_SPEECH {
            break;
        }
    }
    kill(id);
    emit(json!({"transcribing": true}));
    let text = transcribe(&engine, &samples)?;
    emit(json!({"text": text}));
    Ok(())
}

/// Leaves out what sounds bad when read aloud.
fn spoken(text: &str) -> String {
    text.split_whitespace()
        .filter(|w| !w.contains("://"))
        .map(|w| w.replace(['*', '`', '#', '_', '|', '“', '”', '"'], " "))
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(1500)
        .collect()
}

/// Short first, so the voice starts early while the rest is prepared.
fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut part = String::new();
    for word in text.split_whitespace() {
        if !part.is_empty() {
            part.push(' ');
        }
        part.push_str(word);
        let enough = if out.is_empty() { 12 } else { 160 };
        if word.ends_with(['.', '!', '?', ':', ';']) && part.len() >= enough || part.len() > 400 {
            out.push(std::mem::take(&mut part));
        }
    }
    if !part.is_empty() {
        out.push(part);
    }
    out
}

fn synthesize(engine: &Engine, text: &str, file: &Path) -> Result<()> {
    if engine.custom {
        let mut body = json!({"model": engine.model, "input": text, "response_format": "wav"});
        if !engine.voice.is_empty() {
            body["voice"] = json!(engine.voice);
        }
        let response = send(client(engine, Kind::Speak)?.json(&body))?;
        let mut out = fs::File::create(file).map_err(|_| "Cannot store audio.")?;
        io::copy(&mut response.take(64 << 20), &mut out).map_err(|_| "Invalid speech response.")?;
        return Ok(());
    }
    let mut command = local(Kind::Speak, &engine.local)?;
    command
        .arg(format!("--output-filename={}", file.display()))
        // Text is never an option, even if it starts with a dash.
        .arg(text.trim_start_matches('-'))
        .stdout(Stdio::null());
    let (id, _) = start(&mut command, "Text to speech is not installed.")?;
    if finish(id) && file.is_file() {
        Ok(())
    } else {
        Err("The voice failed. Download it again in Settings.".into())
    }
}

/// Reads one JSON string from standard input and says it.
fn speak() -> Result<()> {
    let engine = engine(Kind::Speak)?;
    check(Kind::Speak, &engine)?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).map_err(|_| "Invalid request.")?;
    let text: String = serde_json::from_str(&line).map_err(|_| "Invalid request.")?;
    thread::spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        stop()
    });
    let dir = prepare()?;
    // One sentence is prepared while the previous one plays.
    let (tx, rx) = mpsc::sync_channel::<Result<PathBuf>>(1);
    thread::spawn(move || {
        for (i, part) in sentences(&spoken(&text)).iter().enumerate() {
            let file = dir.join(format!("{i}.wav"));
            let result = synthesize(&engine, part, &file).map(|_| file);
            let failed = result.is_err();
            if tx.send(result).is_err() || failed {
                return;
            }
        }
    });
    for file in rx {
        let file = file?;
        emit(json!({"speaking": true}));
        let (id, _) = start(
            Command::new("pw-play").arg(&file).stdout(Stdio::null()).stderr(Stdio::null()),
            "Install pipewire-utils to hear answers.",
        )?;
        if !finish(id) {
            return Err("Could not play the voice.".into());
        }
        let _ = fs::remove_file(file);
    }
    Ok(())
}

fn fetch(url: &str, sha256: &str, file: &Path, done: u64, part: u64, total: u64) -> Result<()> {
    let (id, _) = start(
        Command::new("curl")
            .args(["-q", "--fail", "--silent", "--location", "--proto", "=https", "--retry", "2", "--output"])
            .arg(file)
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        "Install curl to download models.",
    )?;
    let (tx, rx) = mpsc::channel::<()>();
    let path = file.to_owned();
    thread::spawn(move || {
        while rx.recv_timeout(Duration::from_millis(250)) == Err(mpsc::RecvTimeoutError::Timeout) {
            let size = fs::metadata(&path).map_or(0, |m| m.len() / 1_000_000).min(part);
            emit(json!({"progress": (done + size) as f64 / total as f64}));
        }
    });
    let ok = finish(id);
    drop(tx);
    if !ok {
        return Err("Download failed. Check your connection and try again.".into());
    }
    let sum = Command::new("sha256sum")
        .arg(file)
        .output()
        .map_err(|_| "Cannot verify the download.")?;
    if !String::from_utf8_lossy(&sum.stdout).starts_with(&format!("{sha256} ")) {
        return Err("The download is damaged. Try again.".into());
    }
    Ok(())
}

fn unpack(archive: &Path, name: &str, into: &Path, target: &Path) -> Result<()> {
    let (id, _) = start(
        Command::new("tar")
            .args(["--extract", "--bzip2", "--no-same-owner", "--file"])
            .arg(archive)
            .arg("--directory")
            .arg(into)
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
        "Install tar to unpack models.",
    )?;
    if !finish(id) {
        return Err("Could not unpack the download. Install bzip2 and check your disk space.".into());
    }
    if target.exists() {
        fs::remove_dir_all(target).map_err(|_| "Cannot replace the old model.")?;
    }
    fs::rename(into.join(name), target).map_err(|_| "Cannot install the download.".into())
}

/// Downloads a listed model, and the speech runtime the first time.
fn install(id: &str) -> Result<()> {
    let model = voices::download(id).ok_or("Unknown speech model.")?;
    if cfg!(not(all(target_os = "linux", target_arch = "x86_64"))) {
        return Err("Local speech models need x86-64 Linux. Use a custom API instead.".into());
    }
    let dir = voices::models_dir(model.kind);
    let runtime = voices::runtime_dir();
    for path in [&dir, runtime.parent().unwrap()] {
        fs::create_dir_all(path).map_err(|_| "Cannot create the model folder.")?;
    }
    // On the same disk as the target, so finished downloads appear at once.
    let temp = dir.join(format!(".download-{}", std::process::id()));
    fs::create_dir_all(&temp).map_err(|_| "Cannot create the model folder.")?;
    let result = (|| {
        let archive = temp.join("download");
        let first = if voices::runtime_ready() { 0 } else { voices::RUNTIME_MEGABYTES };
        let total = first + model.megabytes;
        if first > 0 {
            fetch(&voices::runtime_url(), voices::RUNTIME_SHA256, &archive, 0, first, total)?;
            unpack(&archive, voices::RUNTIME, &temp, &runtime)?;
        }
        fetch(&model.url(), model.sha256, &archive, first, model.megabytes, total)?;
        unpack(&archive, model.id, &temp, &dir.join(model.id))
    })();
    let _ = fs::remove_dir_all(temp);
    result
}

/// Runs a speech command and reports failures as one event.
pub fn run(args: &[&str]) -> bool {
    let started = Instant::now();
    let result = match args {
        ["listen"] => listen(),
        ["speak"] => speak(),
        ["voice-install", id] => install(id),
        _ => return false,
    };
    let _ = fs::remove_dir_all(scratch());
    if let Err(error) = result {
        emit(json!({"error": error, "after": started.elapsed().as_millis() as u64}));
        std::process::exit(1);
    }
    emit(json!({"done": true}));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_one_sentence_and_ignores_noise() {
        let mut d = Detector::default();
        // A quiet room with a click.
        for i in 0..200 {
            let level = if i == 50 { 0.3 } else { 0.002 };
            assert_eq!(d.frame(level), Heard::Nothing);
        }
        let mut heard = Vec::new();
        // Words with a short pause, then silence.
        for (level, frames) in [(0.08, 40), (0.003, 25), (0.06, 40), (0.003, 60)] {
            heard.extend((0..frames).map(|_| d.frame(level)));
        }
        let end = heard.iter().position(|h| *h == Heard::End).unwrap();
        assert!((40 + 25 + 40 + 50..).contains(&end));
    }

    #[test]
    fn steady_background_noise_is_not_speech() {
        let mut d = Detector::default();
        let heard = (0..3000).filter(|_| d.frame(0.006) != Heard::Nothing).count();
        assert_eq!(heard, 0);
    }

    #[test]
    fn prepares_text_for_the_voice() {
        assert_eq!(
            spoken("**Rust** is `fast`.\nSee https://rust-lang.org now, #43"),
            "Rust is fast . See now, 43"
        );
        let parts = sentences("Firefox is open. Rust is fast. It is safe too. And one more.");
        assert_eq!(parts[0], "Firefox is open.");
        assert_eq!(parts.len(), 2);
        assert!(sentences("").is_empty());
        assert!(sentences(&"word ".repeat(400)).iter().all(|s| s.len() < 420));
    }

    #[test]
    fn audio_and_results_have_the_expected_format() {
        let data = wav(&[0, 1, -1]);
        assert_eq!((data.len(), &data[..4], &data[36..40]), (50, &b"RIFF"[..], &b"data"[..]));
        let output = "Started\n{\"lang\": \"\", \"text\": \" Open Firefox.\"}\n---\nRTF: 0.1";
        assert_eq!(recognized(output).unwrap(), " Open Firefox.");
        assert!(recognized("nothing").is_none());
    }
}
