//! Runs installed extensions as child processes and keeps their latest frames.
//! The shell never waits for an extension: a worker thread per process answers
//! through a calloop channel, and a crash or hang only hides that extension.
use crate::extension;
use ferron_ui::gfx::{Canvas, Rect};
use serde::{Deserialize, Serialize};
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

const MAX_SIDE: i32 = 4096;
const MAX_HEADER: u64 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    Bar,
    Card,
    Popup,
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub surface: Surface,
    pub scale: f32,
    pub dark: bool,
    pub window: bool,
    pub width: i32,
    pub height: i32,
    pub settings: BTreeMap<String, String>,
}

type Key = (Surface, u32);

impl Request {
    fn key(&self) -> Key {
        (self.surface, self.scale.to_bits())
    }
}

/// Premultiplied ARGB8888 pixels at the requested scale.
#[derive(Debug, Default, PartialEq)]
pub struct Frame {
    /// Logical size.
    pub width: i32,
    pub height: i32,
    pixel_width: i32,
    pixel_height: i32,
    /// A monochrome mask that the bar tints for contrast.
    pub tint: bool,
    pub dark: bool,
    pub blur: Vec<Rect>,
    pixels: Vec<u32>,
}

impl Frame {
    /// Draws at a logical position.
    pub fn draw(&self, cv: &mut Canvas<'_>, x: i32, y: i32) {
        let px = |n: i32| (n as f32 * cv.scale).round() as i32;
        self.draw_physical(cv, px(x), px(y));
        cv.blur_rects.extend(
            self.blur
                .iter()
                .map(|r| Rect::new(r.x + x, r.y + y, r.w, r.h)),
        );
    }

    /// Draws at a physical position without blur regions.
    pub fn draw_physical(&self, cv: &mut Canvas<'_>, x: i32, y: i32) {
        cv.blit_premul(x, y, self.pixel_width, self.pixel_height, &self.pixels);
    }

    #[cfg(test)]
    pub fn solid(width: i32, height: i32, color: ferron_ui::gfx::Color) -> Self {
        Self {
            width,
            height,
            pixel_width: width,
            pixel_height: height,
            blur: vec![Rect::new(0, 0, width, height)],
            pixels: vec![color.premul(); (width * height) as usize],
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Header {
    Same,
    Hidden,
    Frame {
        width: i32,
        height: i32,
        pixel_width: i32,
        pixel_height: i32,
        tint: bool,
        blur: Vec<[i32; 4]>,
    },
}

enum Reply {
    Same,
    Hidden,
    Frame(Frame),
}

pub struct Event {
    id: &'static str,
    generation: u64,
    /// None when the process stopped.
    reply: Option<(Key, Reply)>,
}

struct Worker {
    generation: u64,
    stamp: (u64, i64, i64),
    requests: mpsc::Sender<Request>,
    child: Arc<Mutex<Child>>,
    pending: HashMap<Key, Instant>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Also unblocks the thread if the extension hangs. The thread reaps the child.
        let _ = self.child.lock().unwrap().kill();
    }
}

#[derive(Default)]
struct Slot {
    worker: Option<Worker>,
    frames: HashMap<Key, Arc<Frame>>,
    failures: u32,
    retry: Option<Instant>,
}

pub struct Host {
    events: Sender<Event>,
    slots: HashMap<&'static str, Slot>,
    generation: u64,
}

fn stamp(program: &Path) -> Option<(u64, i64, i64)> {
    let meta = program.metadata().ok()?;
    Some((meta.ino(), meta.mtime(), meta.mtime_nsec()))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn exchange(
    request: &Request,
    input: &mut ChildStdin,
    output: &mut BufReader<ChildStdout>,
) -> io::Result<Reply> {
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    input.write_all(&line)?;
    read_reply(request, output)
}

fn read_reply(request: &Request, output: &mut impl BufRead) -> io::Result<Reply> {
    let mut line = vec![];
    output.take(MAX_HEADER).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err(invalid("The extension closed or sent a long header"));
    }
    Ok(match serde_json::from_slice(&line)? {
        Header::Same => Reply::Same,
        Header::Hidden => Reply::Hidden,
        Header::Frame {
            width,
            height,
            pixel_width,
            pixel_height,
            tint,
            blur,
        } => {
            let fits = |logical: i32, pixels: i32| {
                (1..=MAX_SIDE).contains(&logical)
                    && (1..=MAX_SIDE).contains(&pixels)
                    && (logical as f32 * request.scale - pixels as f32).abs() <= 1.
            };
            if !fits(width, pixel_width) || !fits(height, pixel_height) {
                return Err(invalid("The extension sent an invalid frame size"));
            }
            let mut bytes = vec![0; (pixel_width * pixel_height * 4) as usize];
            output.read_exact(&mut bytes)?;
            // Keep blur inside the frame.
            let blur = blur
                .into_iter()
                .map(|[x, y, w, h]| {
                    let (left, top) = (x.clamp(0, width), y.clamp(0, height));
                    Rect::new(
                        left,
                        top,
                        x.saturating_add(w).clamp(left, width) - left,
                        y.saturating_add(h).clamp(top, height) - top,
                    )
                })
                .filter(|r| !r.empty())
                .collect();
            Reply::Frame(Frame {
                width,
                height,
                pixel_width,
                pixel_height,
                tint,
                dark: request.dark,
                blur,
                pixels: bytes
                    .chunks_exact(4)
                    .map(|b| u32::from_ne_bytes(b.try_into().unwrap()))
                    .collect(),
            })
        }
    })
}

impl Worker {
    fn start(
        id: &'static str,
        program: &Path,
        generation: u64,
        events: Sender<Event>,
    ) -> io::Result<Self> {
        let stamp = stamp(program).ok_or(io::ErrorKind::NotFound)?;
        let mut child = Command::new(program)
            .arg("serve")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let child = Arc::new(Mutex::new(child));
        let (requests, queue) = mpsc::channel::<Request>();
        // Dropping the worker kills the child if the thread cannot start.
        let worker = Self {
            generation,
            stamp,
            requests,
            child: child.clone(),
            pending: HashMap::new(),
        };
        std::thread::Builder::new()
            .name("extension".into())
            .spawn(move || {
                for request in queue {
                    let result = exchange(&request, &mut input, &mut output);
                    let stop = result.is_err();
                    let reply = match result {
                        Ok(reply) => Some((request.key(), reply)),
                        Err(error) => {
                            eprintln!("Ferron extension {id} stopped: {error}");
                            None
                        }
                    };
                    let event = Event {
                        id,
                        generation,
                        reply,
                    };
                    if events.send(event).is_err() || stop {
                        break;
                    }
                }
                let mut child = child.lock().unwrap();
                let _ = child.kill();
                let _ = child.wait();
            })?;
        Ok(worker)
    }
}

impl Host {
    pub fn new(events: Sender<Event>) -> Self {
        Self {
            events,
            slots: HashMap::new(),
            generation: 0,
        }
    }

    /// Stops extensions that are no longer shown anywhere.
    pub fn retain(&mut self, active: &HashSet<&'static str>) {
        self.slots.retain(|id, _| active.contains(id));
    }

    pub fn request(&mut self, id: &'static str, request: Request) {
        let slot = self.slots.entry(id).or_default();
        let Some(program) = extension::program(id) else {
            *slot = Slot::default();
            return;
        };
        // Settings replaced the program with another version.
        if slot
            .worker
            .as_ref()
            .is_some_and(|w| Some(w.stamp) != stamp(&program))
        {
            slot.worker = None;
            slot.failures = 0;
            slot.retry = None;
        }
        if slot.worker.is_none() {
            if slot.retry.is_some_and(|t| Instant::now() < t) {
                return;
            }
            self.generation += 1;
            match Worker::start(id, &program, self.generation, self.events.clone()) {
                Ok(worker) => slot.worker = Some(worker),
                Err(error) => {
                    eprintln!("Ferron extension {id} did not start: {error}");
                    slot.fail();
                    return;
                }
            }
        }
        let Some(worker) = &mut slot.worker else {
            return;
        };
        let key = request.key();
        if let Some(sent) = worker.pending.get(&key) {
            if sent.elapsed() > TIMEOUT {
                eprintln!("Ferron extension {id} does not respond");
                slot.fail();
            }
            return;
        }
        worker.pending.insert(key, Instant::now());
        let _ = worker.requests.send(request);
    }

    /// Stores a reply. Returns the extension and surface if the picture changed.
    pub fn receive(&mut self, event: Event) -> Option<(&'static str, Surface)> {
        let slot = self.slots.get_mut(event.id)?;
        let worker = slot.worker.as_mut()?;
        if worker.generation != event.generation {
            return None;
        }
        let Some((key, reply)) = event.reply else {
            slot.fail();
            return None;
        };
        worker.pending.remove(&key);
        slot.failures = 0;
        let changed = match reply {
            Reply::Same => false,
            Reply::Hidden => slot.frames.remove(&key).is_some(),
            Reply::Frame(frame) => {
                slot.frames.insert(key, Arc::new(frame));
                true
            }
        };
        changed.then_some((event.id, key.0))
    }

    pub fn frame(&self, id: &str, surface: Surface, scale: f32) -> Option<&Arc<Frame>> {
        self.slots.get(id)?.frames.get(&(surface, scale.to_bits()))
    }

    /// Logical widths of all top bar slots that have a picture.
    pub fn bar_widths(&self) -> Vec<(&'static str, i32)> {
        self.slots
            .iter()
            .filter_map(|(id, slot)| {
                let frame = slot.frames.iter().find(|((s, _), _)| *s == Surface::Bar)?;
                Some((*id, frame.1.width))
            })
            .collect()
    }
}

impl Slot {
    /// Keeps the last frames and retries after 4, 8, 16… seconds, at most 5 minutes.
    fn fail(&mut self) {
        self.worker = None;
        self.failures += 1;
        let wait = Duration::from_secs((2u64 << self.failures.min(8)).min(300));
        self.retry = Some(Instant::now() + wait);
        if self.failures > 3 {
            self.frames.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(scale: f32) -> Request {
        Request {
            surface: Surface::Bar,
            scale,
            dark: true,
            window: false,
            width: 0,
            height: 28,
            settings: BTreeMap::new(),
        }
    }

    #[test]
    fn reads_frames_and_clamps_blur() {
        let mut data = br#"{"frame":{"width":2,"height":1,"pixel_width":4,"pixel_height":2,"tint":true,"blur":[[-5,0,90,9],[7,7,1,1]]}}"#.to_vec();
        data.push(b'\n');
        data.extend([1u32, 2, 3, 4, 5, 6, 7, 8].iter().flat_map(|p| p.to_ne_bytes()));
        data.extend(b"\"same\"\n\"hidden\"\n");
        let mut data = &data[..];
        let Reply::Frame(frame) = read_reply(&request(2.), &mut data).unwrap() else {
            panic!();
        };
        assert_eq!(frame.pixels, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(frame.blur, [Rect::new(0, 0, 2, 1)]);
        assert!(matches!(read_reply(&request(2.), &mut data), Ok(Reply::Same)));
        assert!(matches!(read_reply(&request(2.), &mut data), Ok(Reply::Hidden)));
        assert!(read_reply(&request(2.), &mut data).is_err());
    }

    #[test]
    fn rejects_bad_sizes_and_endless_headers() {
        for (w, pw) in [(0, 0), (-1, -1), (2, 400), (999_999, 999_999)] {
            let line = format!(
                r#"{{"frame":{{"width":{w},"height":1,"pixel_width":{pw},"pixel_height":1,"tint":false,"blur":[]}}}}"#
            ) + "\n";
            assert!(read_reply(&request(1.), &mut line.as_bytes()).is_err());
        }
        let long = vec![b' '; MAX_HEADER as usize + 10];
        assert!(read_reply(&request(1.), &mut &long[..]).is_err());
    }

    #[test]
    fn hung_program_is_stopped_when_the_worker_drops() {
        let (events, _queue) = smithay_client_toolkit::reexports::calloop::channel::channel();
        // `yes serve` never answers with a valid header.
        let worker = Worker::start("yes-widget", Path::new("/usr/bin/yes"), 1, events).unwrap();
        let child = worker.child.clone();
        worker.requests.send(request(1.)).unwrap();
        drop(worker);
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.lock().unwrap().try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
