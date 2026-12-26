use cpui::{IconName, Ui};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
#[allow(dead_code)]
#[path = "../../ferron-services/src/services/audio/volume.rs"]
mod volume;
use volume::{AudioBackend, AudioState};

#[derive(Default)]
pub struct Sound {
    current: Option<AudioState>,
    worker: Option<Receiver<Result<AudioState, String>>>,
    next_read: Option<Instant>,
    volume: Option<u8>,
    mute: Option<bool>,
    failed: bool,
}

impl Sound {
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if let Some(rx) = &self.worker {
            let result = rx.try_recv();
            if !matches!(result, Err(TryRecvError::Empty)) {
                self.worker = None;
                self.next_read = Some(Instant::now() + Duration::from_secs(2));
                self.current = result.ok().and_then(Result::ok);
                self.failed = self.current.is_none();
            }
        }
        ui.heading("Sound output").text_size(16);
        ui.card().w_fill().gap(12).children(|ui| {
            if let Some(state) = self.current.as_mut() {
                if let Some(v) = self.volume {
                    state.volume_percent = v;
                }
                if let Some(m) = self.mute {
                    state.muted = m;
                }
                let mut percent = u32::from(state.volume_percent.min(100));
                let before = percent;
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("Output volume").w_fill();
                    ui.text(format!("{}%", state.volume_percent)).muted();
                });
                ui.row().w_fill().items_center().gap(12).children(|ui| {
                    ui.icon(IconName::Minus).size(14);
                    ui.slider(&mut percent, 0..=100).step(1).w_fill();
                    ui.icon(IconName::VolumeHigh).size(18);
                });
                if before != percent {
                    state.volume_percent = percent as u8;
                    self.volume = Some(percent as u8);
                }
                ui.separator();
                let old = state.muted;
                ui.switch(&mut state.muted, "Mute output");
                if old != state.muted {
                    self.mute = Some(state.muted);
                }
            } else if self.failed {
                ui.text("No audio output available").muted();
                if ui.button("Retry").clicked() {
                    self.next_read = None;
                }
            } else {
                ui.text("Checking audio output…").muted();
            }
        });
        // Keep at most one wpctl job in flight, retaining the latest slider value.
        if self.worker.is_none()
            && (self.volume.is_some()
                || self.mute.is_some()
                || self.next_read.is_none_or(|t| Instant::now() >= t))
        {
            let volume = self.volume.take();
            let mute = self.mute.take();
            let (tx, rx) = mpsc::channel();
            self.worker = Some(rx);
            std::thread::spawn(move || {
                let result = (|| {
                    let mut state = None;
                    if let Some(v) = volume {
                        state = Some(AudioBackend::set_volume(v)?);
                    }
                    if let Some(m) = mute {
                        state = Some(AudioBackend::set_muted(m)?);
                    }
                    state.map_or_else(AudioBackend::get, Ok)
                })();
                let _ = tx.send(result);
            });
        }
        ui.request_repaint_after(if self.worker.is_some() {
            Duration::from_millis(50)
        } else {
            Duration::from_secs(2)
        });
    }
}
