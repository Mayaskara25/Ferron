use crate::ai_config::{self, AETHER, Config};
use cpui::Ui;
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    time::Duration,
};
use zeroize::Zeroizing;

pub fn visible() -> bool {
    static OS: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "ai-preview")
        || *OS.get_or_init(|| {
            fs::read_to_string("/etc/os-release")
                .unwrap_or_default()
                .lines()
                .any(|line| {
                    line.strip_prefix("ID=")
                        .is_some_and(|id| matches!(id.trim_matches('"'), "ferron" | "ferron-os"))
                })
        })
}

type Job<T> = Receiver<Result<T, &'static str>>;
fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Job<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}
fn poll<T>(pending: &mut Option<Job<T>>) -> Option<Result<T, &'static str>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(r) => r,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(_) => Err("Background task failed."),
    };
    *pending = None;
    Some(result)
}
fn models() -> Result<Vec<String>, &'static str> {
    let out = Command::new("curl")
        .args([
            "-q",
            "--noproxy",
            "*",
            "-fsS",
            "--max-time",
            "4",
            "http://127.0.0.1:11434/api/tags",
        ])
        .output()
        .map_err(|_| "Unable to run curl.")?;
    let data: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Start Ollama and refresh the model list.")?;
    let mut names: Vec<_> = data["models"]
        .as_array()
        .ok_or("Invalid model list.")?
        .iter()
        .filter_map(|v| v["name"].as_str().map(str::to_owned))
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

fn save(mut cfg: Config, key: Zeroizing<String>) -> Result<Config, &'static str> {
    let path = ai_config::path().map_err(|_| "No settings directory.")?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|_| "Could not create settings directory.")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Cannot write settings.")?;
    if cfg.custom {
        let url =
            url::Url::parse(&cfg.endpoint).map_err(|_| "Enter a full Chat Completions URL.")?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !(url.scheme() == "https"
                || url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return Err("Use HTTPS or local HTTP without credentials or query parameters.");
        }
        if cfg.model.is_empty() {
            return Err("Enter the provider model ID.");
        }
        if !key.trim().is_empty() {
            let mut child = Command::new("timeout")
                .args([
                    "30",
                    "secret-tool",
                    "store",
                    "--label=Ferron AI",
                    "application",
                    "ferron-ai",
                    "endpoint",
                    &cfg.endpoint,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Install secret-tool to save API keys.")?;
            let wrote = child.stdin.take().unwrap().write_all(key.trim().as_bytes());
            if !child.wait().is_ok_and(|s| s.success()) || wrote.is_err() {
                return Err("Unlock Passwords and try saving again.");
            }
            cfg.has_key = true;
        }
    }
    serde_json::to_writer(&mut file, &cfg).map_err(|_| "Cannot write settings.")?;
    file.persist(path).map_err(|_| "Cannot save settings.")?;
    Ok(cfg)
}

const CUSTOM: &str = "@custom-api";
pub struct Ai {
    cfg: Config,
    selected: String,
    models: Vec<String>,
    lookup: Option<Job<Vec<String>>>,
    saving: Option<Job<Config>>,
    key: Zeroizing<String>,
    message: String,
}
impl Ai {
    pub fn load() -> Self {
        let saved = ai_config::read();
        let message = if saved.is_err() {
            "Could not read AI preferences.".into()
        } else {
            String::new()
        };
        let cfg = saved.ok().flatten().unwrap_or_default();
        Self {
            selected: if cfg.custom {
                CUSTOM.into()
            } else {
                cfg.local.clone()
            },
            cfg,
            models: vec![],
            lookup: Some(spawn(models)),
            saving: None,
            key: Default::default(),
            message,
        }
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if let Some(result) = poll(&mut self.lookup) {
            match result {
                Ok(names) => self.models = names,
                Err(e) => self.message = e.into(),
            }
        }
        if let Some(result) = poll(&mut self.saving) {
            match result {
                Ok(cfg) => {
                    self.cfg = cfg;
                    self.message = "Saved. Your next question uses this model.".into()
                }
                Err(e) => self.message = e.into(),
            }
        }
        if self.lookup.is_some() || self.saving.is_some() {
            ui.request_repaint_after(Duration::from_millis(80));
        }
        if self.saving.is_some() {
            ui.text("Saving AI settings…");
            return;
        }
        ui.card().w_fill().gap(8).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading("Computer control").text_size(16).w_fill();
                ui.text("Aether");
            });
            ui.text("FunctionGemma 270M handles desktop actions locally. API providers cannot operate your computer.").muted().text_sm();
            if self.lookup.is_none()&&!self.models.iter().any(|s|s==AETHER){ui.text("Aether is unavailable in Ollama.").muted().text_sm();}
        });
        let mut options: Vec<_> = self
            .models
            .iter()
            .map(|s| {
                (
                    s.clone(),
                    if s == AETHER {
                        "Aether (desktop actions)".to_string()
                    } else {
                        s.clone()
                    },
                )
            })
            .collect();
        if !self.models.contains(&self.cfg.local) {
            options.push((
                self.cfg.local.clone(),
                format!("{} (unavailable)", self.cfg.local),
            ));
        }
        options.push((CUSTOM.into(), "Custom API".to_string()));
        ui.card().w_fill().gap(10).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading("Reasoning").text_size(16).w_fill();
                if ui.button("Refresh").disabled(self.lookup.is_some()).clicked(){self.lookup=Some(spawn(models));self.message.clear();}
            });
            ui.text("General questions automatically use the selected model.").muted().text_sm();
            let previous=self.selected.clone();
            ui.select(&mut self.selected,&options).w_fill();
            if previous!=self.selected {
                self.key=Zeroizing::default();
                self.message.clear();
            }
            if self.selected==AETHER {
                ui.text("Aether is trained for actions. Choose a chat model for general answers.").muted().text_sm();
            }
            if self.selected==CUSTOM{
                ui.separator();
                ui.text("Chat Completions URL");
                let previous_endpoint=self.cfg.endpoint.clone();
                ui.text_input(&mut self.cfg.endpoint).placeholder("https://provider.example/v1/chat/completions").w_fill();
                if previous_endpoint!=self.cfg.endpoint{
                    self.key=Zeroizing::default();
                    self.cfg.has_key=ai_config::read().ok().flatten().is_some_and(|old|old.has_key && old.endpoint==self.cfg.endpoint.trim());
                }
                ui.text("Model ID");
                ui.text_input(&mut self.cfg.model).placeholder("Model name from your provider").w_fill();
                ui.text("API key");
                ui.text_input(&mut *self.key).password().placeholder(if self.cfg.has_key{"Saved in Passwords • leave blank to keep"}else{"Optional for local servers"}).w_fill();
                ui.text("Questions and up to four previous exchanges go to this provider. Switching models clears conversation history.").muted().text_sm();
            }
        });
        if ui.button("Save changes").clicked() {
            let mut cfg = if self.selected == CUSTOM {
                self.cfg.clone()
            } else {
                ai_config::read().ok().flatten().unwrap_or_default()
            };
            cfg.custom = self.selected == CUSTOM;
            if !cfg.custom {
                cfg.local = self.selected.clone();
            }
            cfg.endpoint = cfg.endpoint.trim().to_string();
            cfg.model = cfg.model.trim().to_string();
            cfg.has_key = ai_config::read()
                .ok()
                .flatten()
                .is_some_and(|old| old.endpoint == cfg.endpoint && old.has_key);
            let key = std::mem::take(&mut self.key);
            self.saving = Some(spawn(move || save(cfg, key)));
            self.message.clear();
            ui.request_repaint();
        }
        if !self.message.is_empty() {
            ui.text(&self.message).muted().text_sm();
        }
    }
}
