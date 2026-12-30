mod backend;
#[allow(dead_code)]
#[path = "../../ferron-services/src/services/audio/volume.rs"]
mod volume;

use backend::{Change, Channel, Mixer, Side, Target};
use cpui::Ui;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};

struct Worker {
    requests: Sender<Vec<Change>>,
    updates: Receiver<(usize, Result<Mixer, String>, Option<String>)>,
    pending: usize,
}

impl Worker {
    fn start() -> Self {
        let (requests, rx) = mpsc::channel::<Vec<Change>>();
        let (tx, updates) = mpsc::channel();
        std::thread::spawn(move || {
            let mut changes = Vec::new();
            let mut completed = 0;
            loop {
                let mut error = None;
                // Collapse consecutive slider events without reordering mute or device changes.
                for batch in rx.try_iter() {
                    completed += 1;
                    for change in batch {
                        if let (Some(Change::Volume(old)), Change::Volume(new)) =
                            (changes.last_mut(), &change)
                            && old.target == new.target
                        {
                            *old = new.clone();
                        } else {
                            changes.push(change);
                        }
                    }
                }
                for change in changes.drain(..) {
                    if let Err(e) = change.apply() {
                        error = Some(e);
                    }
                }
                let _ = tx.send((completed, backend::read(), error));
                completed = 0;
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(batch) => {
                        changes = batch;
                        completed = 1;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Self {
            requests,
            updates,
            pending: 0,
        }
    }
}

#[derive(Default)]
pub struct Sound {
    worker: Option<Worker>,
    mixer: Option<Mixer>,
    error: Option<String>,
}

impl Sound {
    pub fn leave(&mut self) {
        *self = Self::default();
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        let worker = self.worker.get_or_insert_with(Worker::start);
        while let Ok((completed, result, error)) = worker.updates.try_recv() {
            worker.pending -= completed;
            if let Some(message) = error {
                ui.toast("Could not apply audio change")
                    .description(message)
                    .danger();
            }
            if worker.pending == 0 {
                match result {
                    Ok(mixer) => {
                        self.mixer = Some(mixer);
                        self.error = None;
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.mixer = None;
                    }
                }
            }
        }
        let mut changes = Vec::new();
        let mut retry = false;
        if let Some(mixer) = &mut self.mixer {
            device(ui, true, &mut mixer.outputs, &mut changes);
            if let Some(reason) = &mixer.fallback {
                ui.text("Only output volume is available. The full mixer needs pactl and a PulseAudio-compatible server.").muted().text_sm();
                ui.text(reason).muted().text_sm();
            } else {
                device(ui, false, &mut mixer.inputs, &mut changes);
                ui.heading("Application volume").text_size(16);
                ui.card().w_fill().gap(12).children(|ui| {
                    if mixer.streams.is_empty() {
                        ui.text("Apps appear here when they play audio.").muted();
                    }
                    for (i, stream) in mixer.streams.iter_mut().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        controls(ui, stream, "Mute", &mut changes);
                    }
                });
            }
        } else if let Some(message) = &self.error {
            ui.heading("Audio unavailable");
            ui.text(message).muted();
            retry = ui.button("Retry").outline().clicked();
        } else {
            ui.text("Checking audio devices…").muted();
        }
        if retry || !changes.is_empty() {
            if worker.requests.send(changes).is_ok() {
                worker.pending += 1;
            } else {
                self.worker = None;
                return;
            }
        }
        ui.request_repaint_after(Duration::from_millis(
            if worker.pending > 0 || self.mixer.is_none() && self.error.is_none() {
                50
            } else {
                500
            },
        ));
    }
}

fn device(ui: &mut Ui<'_>, output: bool, items: &mut [Channel], changes: &mut Vec<Change>) {
    ui.heading(if output { "Sound output" } else { "Microphone" })
        .text_size(16);
    ui.card().w_fill().gap(12).children(|ui| {
        if items.is_empty() {
            ui.text(if output {
                "No output device connected."
            } else {
                "No microphone connected."
            })
            .muted();
            return;
        }
        let options: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(i, item)| (i, item.label.clone()))
            .collect();
        let mut selected = 0;
        ui.row().w_fill().items_center().children(|ui| {
            ui.text(if output {
                "Play sound through"
            } else {
                "Record sound from"
            })
            .w_fill();
            ui.select(&mut selected, &options).w(240);
        });
        if selected != 0 {
            items.swap(0, selected);
            changes.push(Change::Default(items[0].target.clone()));
        }
        ui.separator();
        let item = &mut items[0];
        controls(
            ui,
            item,
            if output {
                "Mute output"
            } else {
                "Mute microphone"
            },
            changes,
        );
        if let Target::Output(name) = &item.target {
            ui.separator();
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text("Speaker test").w_fill();
                let buttons: &[(&str, Side)] = if item.balance.is_some() {
                    &[("Left", Side::Left), ("Right", Side::Right)]
                } else {
                    &[("Play tone", Side::Both)]
                };
                for &(label, side) in buttons {
                    if ui
                        .button(label)
                        .disabled(item.muted || item.level == 0)
                        .small()
                        .outline()
                        .clicked()
                    {
                        changes.push(Change::Test(name.clone(), side));
                    }
                }
            });
        }
    });
}

fn controls(ui: &mut Ui<'_>, item: &mut Channel, mute: &str, changes: &mut Vec<Change>) {
    let before = (item.level, item.balance);
    ui.row().w_fill().items_center().children(|ui| {
        match item.target {
            Target::Stream(_) => {
                ui.text(&item.label).w_fill();
            }
            Target::Input(_) => {
                ui.text("Input volume").w_fill();
            }
            _ => {
                ui.text("Output volume").w_fill();
            }
        }
        ui.text(format!("{}%", item.level)).muted();
    });
    let mut level = item.level.min(100);
    let initial = level;
    ui.slider(&mut level, 0..=100).step(1).w_fill();
    if level != initial {
        item.level = level;
    }
    if let Some(balance) = &mut item.balance {
        ui.row().w_fill().items_center().gap(10).children(|ui| {
            ui.text("Balance");
            ui.text("L").muted();
            ui.slider(balance, -100..=100).step(1).w_fill();
            ui.text("R").muted();
            if ui.button("Center").small().outline().clicked() {
                *balance = 0;
            }
        });
    }
    if before != (item.level, item.balance) {
        changes.push(Change::Volume(item.clone()));
    }
    let old = item.muted;
    ui.switch(&mut item.muted, mute);
    if old != item.muted {
        changes.push(Change::Mute(item.target.clone(), item.muted));
    }
}
