use std::{
    cmp::Ordering,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nucleo::{
    Config, Nucleo, Utf32String,
    pattern::{CaseMatching, Normalization},
};
use serde::{Deserialize, Serialize};

use crate::clients::applications::{ApplicationInfo, ApplicationsClient};

const MAX_RESULTS: usize = 50;
const FRECENCY_DECAY_SECONDS: f64 = 14.0 * 24.0 * 60.0 * 60.0;
const RETAIN_LAUNCH_DAYS: i64 = 180;

#[derive(Debug)]
pub enum SearchUpdate {
    IndexReady(usize),
    Results {
        query: String,
        applications: Vec<ApplicationInfo>,
    },
    Error {
        message: String,
        retrying: bool,
    },
    LaunchResult(Result<(), String>),
}

enum SearchCommand {
    Query(String),
    Launch(String),
    Wake,
    Stop,
}

pub struct SearchWorker {
    command_tx: mpsc::Sender<SearchCommand>,
    updates_rx: mpsc::Receiver<SearchUpdate>,
}

impl SearchWorker {
    pub fn start() -> Self {
        let (command_tx, command_rx) = mpsc::channel();
        let (updates_tx, updates_rx) = mpsc::channel();
        let wake_tx = command_tx.clone();

        thread::Builder::new()
            .name("aether-launcher-search".into())
            .spawn(move || run_worker(command_rx, updates_tx, wake_tx))
            .expect("failed to start launcher search worker");

        Self {
            command_tx,
            updates_rx,
        }
    }

    pub fn set_query(&self, query: String) -> Result<(), String> {
        self.command_tx
            .send(SearchCommand::Query(query))
            .map_err(|_| "Launcher search worker has stopped unexpectedly".to_owned())
    }

    pub fn launch(&self, desktop_id: String) -> Result<(), String> {
        self.command_tx
            .send(SearchCommand::Launch(desktop_id))
            .map_err(|_| "Launcher search worker has stopped unexpectedly".to_owned())
    }

    pub fn try_recv(&self) -> Result<SearchUpdate, mpsc::TryRecvError> {
        self.updates_rx.try_recv()
    }
}

impl Drop for SearchWorker {
    fn drop(&mut self) {
        let _ = self.command_tx.send(SearchCommand::Stop);
    }
}

#[derive(Clone)]
struct IndexedApplication {
    info: ApplicationInfo,
    matcher_text: String,
}

impl IndexedApplication {
    fn new(info: ApplicationInfo) -> Self {
        let acronym = acronym(&info.name);
        let matcher_text = [
            info.name.as_str(),
            info.executable.as_str(),
            info.description.as_str(),
            info.id.as_str(),
            acronym.as_str(),
        ]
        .into_iter()
        .chain(info.keywords.iter().map(String::as_str))
        .chain(info.categories.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

        Self { info, matcher_text }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct UsageRecord {
    launch_count: u64,
    last_launched: i64,
    total_launch_duration: u64,
    launch_timestamps: Vec<i64>,
}

fn run_worker(
    command_rx: mpsc::Receiver<SearchCommand>,
    updates_tx: mpsc::Sender<SearchUpdate>,
    wake_tx: mpsc::Sender<SearchCommand>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = updates_tx.send(SearchUpdate::Error {
                message: format!("Could not initialize application search: {error}"),
                retrying: false,
            });
            return;
        }
    };

    let mut pending_query = String::new();
    let mut last_service_error = None;
    let (client, applications) = loop {
        let attempt = runtime.block_on(async {
            let client = ApplicationsClient::new().await.map_err(|error| {
                format!("Could not connect to the applications service: {error}")
            })?;
            let applications = client
                .list_applications()
                .await
                .map_err(|error| format!("Could not load installed applications: {error}"))?;
            Ok::<_, String>((client, applications))
        });

        match attempt {
            Ok(loaded) => break loaded,
            Err(error) => {
                if last_service_error.as_deref() != Some(error.as_str()) {
                    let _ = updates_tx.send(SearchUpdate::Error {
                        message: format!("Applications unavailable; retrying: {error}"),
                        retrying: true,
                    });
                    last_service_error = Some(error);
                }
                match command_rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(SearchCommand::Query(query)) => {
                        pending_query = query;
                        if let Some(error) = &last_service_error {
                            let _ = updates_tx.send(SearchUpdate::Error {
                                message: format!("Applications unavailable; retrying: {error}"),
                                retrying: true,
                            });
                        }
                    }
                    Ok(SearchCommand::Launch(desktop_id)) => {
                        let _ = updates_tx.send(SearchUpdate::LaunchResult(Err(format!(
                            "Applications service is unavailable; could not launch {desktop_id}"
                        ))));
                    }
                    Ok(SearchCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Ok(SearchCommand::Wake) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        }
    };

    let (usage_path, mut usage) = match usage_path() {
        Ok(path) => {
            let usage = match load_usage(&path) {
                Ok(usage) => usage,
                Err(error) => {
                    eprintln!("Aether Launcher: could not read application usage: {error}");
                    HashMap::new()
                }
            };
            (Some(path), usage)
        }
        Err(error) => {
            eprintln!("Aether Launcher: application usage will not be persisted: {error}");
            (None, HashMap::new())
        }
    };

    let wake = Arc::new(move || {
        let _ = wake_tx.send(SearchCommand::Wake);
    });
    let thread_count = thread::available_parallelism()
        .map(|count| count.get().clamp(1, 4))
        .unwrap_or(1);
    let mut matcher = Nucleo::new(Config::DEFAULT, wake, Some(thread_count), 1);
    let application_count = applications.len();
    let injector = matcher.injector();
    for application in applications {
        injector.push(IndexedApplication::new(application), |item, columns| {
            columns[0] = Utf32String::from(item.matcher_text.as_str());
        });
    }
    drop(injector);
    let _ = updates_tx.send(SearchUpdate::IndexReady(application_count));

    let mut current_query = pending_query.trim().to_owned();
    let mut previous_normalized_query = String::new();
    if !current_query.is_empty() {
        let normalized_query = normalize(&current_query);
        matcher.pattern.reparse(
            0,
            normalized_query.as_str(),
            CaseMatching::Ignore,
            Normalization::Smart,
            false,
        );
        previous_normalized_query = normalized_query;
        if !matcher.tick(0).running {
            send_results(&matcher, &current_query, &usage, &updates_tx);
        }
    }
    while let Ok(command) = command_rx.recv() {
        match command {
            SearchCommand::Query(query) => {
                current_query = query.trim().to_owned();
                if current_query.is_empty() {
                    previous_normalized_query.clear();
                    continue;
                }
                let normalized_query = normalize(&current_query);
                let append = !previous_normalized_query.is_empty()
                    && normalized_query.starts_with(&previous_normalized_query);
                matcher.pattern.reparse(
                    0,
                    normalized_query.as_str(),
                    CaseMatching::Ignore,
                    Normalization::Smart,
                    append,
                );
                previous_normalized_query = normalized_query;
                let status = matcher.tick(0);
                if !status.running {
                    send_results(&matcher, &current_query, &usage, &updates_tx);
                }
            }
            SearchCommand::Wake => {
                if current_query.is_empty() {
                    continue;
                }
                let status = matcher.tick(0);
                if !status.running {
                    send_results(&matcher, &current_query, &usage, &updates_tx);
                }
            }
            SearchCommand::Launch(desktop_id) => {
                let result = runtime.block_on(client.launch_application(&desktop_id));
                if result.is_ok() {
                    record_launch(&mut usage, &desktop_id);
                    if let Some(path) = &usage_path {
                        if let Err(error) = save_usage(path, &usage) {
                            eprintln!("Aether Launcher: could not save application usage: {error}");
                        }
                    }
                }
                let _ = updates_tx.send(SearchUpdate::LaunchResult(result));
            }
            SearchCommand::Stop => break,
        }
    }
}

fn send_results(
    matcher: &Nucleo<IndexedApplication>,
    query: &str,
    usage: &HashMap<String, UsageRecord>,
    updates_tx: &mpsc::Sender<SearchUpdate>,
) {
    let snapshot = matcher.snapshot();
    let now = unix_time();
    let result_query = query.trim().to_owned();
    let query = normalize(&result_query);
    let mut ranked = snapshot
        .matched_items(..)
        .enumerate()
        .map(|(fuzzy_rank, item)| {
            let application = item.data;
            let priority = match_priority(application, &query);
            let frecency = usage
                .get(&application.info.id)
                .map(|record| frecency_score(record, now))
                .unwrap_or_default();
            let relevance = 1.0 / (fuzzy_rank as f64 + 1.0) + frecency * 0.05;

            (priority, relevance, application.info.clone())
        })
        .collect::<Vec<_>>();

    ranked.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.partial_cmp(&left.1).unwrap_or(Ordering::Equal))
            .then_with(|| left.2.name.to_lowercase().cmp(&right.2.name.to_lowercase()))
            .then_with(|| left.2.id.cmp(&right.2.id))
    });

    let applications = ranked
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, _, application)| application)
        .collect();
    let _ = updates_tx.send(SearchUpdate::Results {
        query: result_query,
        applications,
    });
}

fn match_priority(application: &IndexedApplication, query: &str) -> u8 {
    let info = &application.info;
    let name = normalize(&info.name);
    let executable = normalize(&executable_name(&info.executable));
    let id = normalize(info.id.trim_end_matches(".desktop"));
    let description = normalize(&info.description);
    let keywords = info
        .keywords
        .iter()
        .map(|value| normalize(value))
        .collect::<Vec<_>>();
    let categories = info
        .categories
        .iter()
        .map(|value| normalize(value))
        .collect::<Vec<_>>();

    if name == query {
        return 100;
    }
    if executable == query || id == query {
        return 95;
    }
    if name.starts_with(query) {
        return 90;
    }
    if executable.starts_with(query) || id.starts_with(query) {
        return 85;
    }

    let primary_fields = [&name, &executable];
    if all_tokens_match(query, |token| {
        primary_fields.iter().any(|field| {
            field
                .split(|character: char| !character.is_alphanumeric())
                .any(|word| word.starts_with(token))
        })
    }) {
        return 80;
    }
    if acronym(&info.name) == query || repeated_initial_match(&name, query) {
        return 75;
    }
    if description == query || keywords.iter().any(|keyword| keyword == query) {
        return 70;
    }
    if all_tokens_match(query, |token| {
        description
            .split(|character: char| !character.is_alphanumeric())
            .chain(
                keywords.iter().flat_map(|keyword| {
                    keyword.split(|character: char| !character.is_alphanumeric())
                }),
            )
            .chain(categories.iter().flat_map(|category| {
                category.split(|character: char| !character.is_alphanumeric())
            }))
            .any(|word| word.starts_with(token))
    }) {
        return 65;
    }

    50
}

fn repeated_initial_match(name: &str, query: &str) -> bool {
    let mut characters = query.chars();
    let Some(initial) = characters.next() else {
        return false;
    };
    characters.all(|character| character == initial)
        && name.starts_with(initial)
        && name
            .chars()
            .filter(|character| *character == initial)
            .count()
            >= query.chars().count()
}

fn all_tokens_match(query: &str, mut matches: impl FnMut(&str) -> bool) -> bool {
    let tokens = query.split_whitespace().collect::<Vec<_>>();
    !tokens.is_empty() && tokens.into_iter().all(&mut matches)
}

fn executable_name(executable: &str) -> &str {
    executable
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

fn normalize(value: &str) -> String {
    value
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn acronym(value: &str) -> String {
    let mut result = String::new();
    let mut previous = None;
    for character in value.chars() {
        if !character.is_alphanumeric() {
            previous = Some(character);
            continue;
        }
        if previous.is_none_or(|last: char| {
            !last.is_alphanumeric() || (character.is_uppercase() && last.is_lowercase())
        }) {
            result.extend(character.to_lowercase());
        }
        previous = Some(character);
    }
    result
}

fn frecency_score(record: &UsageRecord, now: i64) -> f64 {
    record
        .launch_timestamps
        .iter()
        .map(|timestamp| {
            let age = now.saturating_sub(*timestamp).max(0) as f64;
            (-age / FRECENCY_DECAY_SECONDS).exp()
        })
        .sum()
}

fn record_launch(usage: &mut HashMap<String, UsageRecord>, app_id: &str) {
    let now = unix_time();
    let record = usage.entry(app_id.to_owned()).or_default();
    record.launch_count = record.launch_count.saturating_add(1);
    record.last_launched = now;
    record.launch_timestamps.push(now);
    let cutoff = now - RETAIN_LAUNCH_DAYS * 24 * 60 * 60;
    record
        .launch_timestamps
        .retain(|timestamp| *timestamp >= cutoff);
}

fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn usage_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|home| home.join(".local/share"))
        })
        .ok_or_else(|| "neither XDG_DATA_HOME nor HOME is set".to_owned())?;
    Ok(base.join("aether/launcher/frecency.json"))
}

fn load_usage(path: &Path) -> Result<HashMap<String, UsageRecord>, String> {
    match fs::read(path) {
        Ok(contents) => serde_json::from_slice(&contents)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn save_usage(path: &Path, usage: &HashMap<String, UsageRecord>) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temporary_path = path.with_extension("tmp");
    let contents = serde_json::to_vec_pretty(usage).map_err(|error| error.to_string())?;
    if let Err(error) = fs::write(&temporary_path, contents) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("{}: {error}", temporary_path.display()));
    }
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("{}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexed(name: &str, executable: &str, id: &str) -> IndexedApplication {
        IndexedApplication::new(ApplicationInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            executable: executable.to_owned(),
            keywords: Vec::new(),
            categories: Vec::new(),
        })
    }

    #[test]
    fn exact_name_match_has_a_higher_precision_tier() {
        let exact = indexed("Firefox", "firefox", "firefox.desktop");
        let frequent = indexed(
            "Firefox Developer Edition",
            "firefox-dev",
            "firefox-dev.desktop",
        );

        assert!(match_priority(&exact, "firefox") > match_priority(&frequent, "firefox"));
    }

    #[test]
    fn acronyms_match_application_names() {
        assert_eq!(acronym("Visual Studio Code"), "vsc");
        assert_eq!(acronym("System Monitor"), "sm");
        assert_eq!(
            match_priority(
                &indexed("Visual Studio Code", "code", "code.desktop"),
                "vsc"
            ),
            75
        );
        assert_eq!(
            match_priority(&indexed("Firefox", "firefox", "firefox.desktop"), "ff"),
            75
        );
    }

    #[test]
    fn word_prefixes_match_names_and_executables() {
        let monitor = indexed("System Monitor", "gnome-system-monitor", "monitor.desktop");

        assert_eq!(match_priority(&monitor, "mon"), 80);
        assert_eq!(match_priority(&monitor, "gnome"), 85);
    }

    #[test]
    fn keywords_and_categories_are_searchable() {
        let mut browser = indexed("Firefox", "firefox", "firefox.desktop");
        browser.info.keywords = vec!["web browser".to_owned()];
        browser.info.categories = vec!["Network".to_owned()];

        assert_eq!(match_priority(&browser, "web browser"), 70);
        assert_eq!(match_priority(&browser, "network"), 65);
    }

    #[test]
    fn frecency_decays_with_launch_age() {
        let recent = UsageRecord {
            launch_timestamps: vec![1_000],
            ..UsageRecord::default()
        };
        let old = UsageRecord {
            launch_timestamps: vec![1_000],
            ..UsageRecord::default()
        };

        assert!(frecency_score(&recent, 1_000) > frecency_score(&old, 1_000 + 30 * 24 * 60 * 60));
    }
}
