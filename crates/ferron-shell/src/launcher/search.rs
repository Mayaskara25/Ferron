use std::{
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    process::Command,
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
const MAX_FS_DEPTH: usize = 4;
const MAX_FS_ENTRIES: usize = 12_000;
const FRECENCY_DECAY_SECONDS: f64 = 14.0 * 24.0 * 60.0 * 60.0;
const RETAIN_LAUNCH_DAYS: i64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherEntryKind {
    Application,
    Folder,
    File,
    Clipboard,
}

impl LauncherEntryKind {
    pub const fn priority_rank(self) -> u8 {
        match self {
            Self::Application => 2,
            Self::Folder => 1,
            Self::File | Self::Clipboard => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherItem {
    pub kind: LauncherEntryKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub path: Option<PathBuf>,
    pub executable: String,
    pub icon_names: Vec<String>,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
}

impl LauncherItem {
    pub fn from_application(app: ApplicationInfo) -> Self {
        let subtitle = if app.description.trim().is_empty() {
            app.executable.clone()
        } else {
            app.description
        };
        Self {
            kind: LauncherEntryKind::Application,
            id: app.id,
            title: app.name,
            subtitle,
            path: None,
            executable: app.executable,
            icon_names: app.icon_names,
            keywords: app.keywords,
            categories: app.categories,
        }
    }

    pub fn from_path(kind: LauncherEntryKind, path: PathBuf, home: Option<&Path>) -> Self {
        let title = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let subtitle = display_path(&path, home);
        let id = path.to_string_lossy().into_owned();
        Self {
            kind,
            id,
            title,
            subtitle,
            path: Some(path),
            executable: String::new(),
            icon_names: Vec::new(),
            keywords: Vec::new(),
            categories: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub enum SearchUpdate {
    IndexReady(Vec<LauncherItem>),
    Recents(Vec<LauncherItem>),
    Results {
        query: String,
        items: Vec<LauncherItem>,
    },
    Error {
        message: String,
        retrying: bool,
    },
    LaunchResult(Result<(), String>),
}

enum SearchCommand {
    Query(String),
    Launch(LauncherItem),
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
            .name("ferron-launcher-search".into())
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

    pub fn launch(&self, item: LauncherItem) -> Result<(), String> {
        self.command_tx
            .send(SearchCommand::Launch(item))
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
struct IndexedEntry {
    item: LauncherItem,
    matcher_text: String,
}

impl IndexedEntry {
    fn new(item: LauncherItem) -> Self {
        let matcher_text = match item.kind {
            LauncherEntryKind::Application => {
                let acronym = acronym(&item.title);
                [
                    item.title.as_str(),
                    item.executable.as_str(),
                    item.subtitle.as_str(),
                    item.id.as_str(),
                    acronym.as_str(),
                ]
                .into_iter()
                .chain(item.keywords.iter().map(String::as_str))
                .chain(item.categories.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ")
            }
            LauncherEntryKind::Folder | LauncherEntryKind::File | LauncherEntryKind::Clipboard => {
                format!("{} {}", item.title, item.subtitle)
            }
        };

        Self { item, matcher_text }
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
                    Ok(SearchCommand::Launch(item)) => match item.kind {
                        LauncherEntryKind::Application => {
                            let _ = updates_tx.send(SearchUpdate::LaunchResult(Err(format!(
                                "Applications service is unavailable; could not launch {}",
                                item.id
                            ))));
                        }
                        LauncherEntryKind::Folder | LauncherEntryKind::File => {
                            let result = open_path_target(item.path.as_deref(), &item.id);
                            let _ = updates_tx.send(SearchUpdate::LaunchResult(result));
                        }
                        LauncherEntryKind::Clipboard => {
                            let _ = updates_tx.send(SearchUpdate::LaunchResult(Err(
                                "Clipboard entries are handled directly by the launcher".to_owned(),
                            )));
                        }
                    },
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
                    eprintln!("Ferron Launcher: could not read application usage: {error}");
                    HashMap::new()
                }
            };
            (Some(path), usage)
        }
        Err(error) => {
            eprintln!("Ferron Launcher: application usage will not be persisted: {error}");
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
    let mut apps = Vec::with_capacity(applications.len());
    let injector = matcher.injector();
    for application in applications {
        let item = LauncherItem::from_application(application);
        apps.push(item.clone());
        injector.push(IndexedEntry::new(item), |entry, columns| {
            columns[0] = Utf32String::from(entry.matcher_text.as_str());
        });
    }
    apps.sort_by_cached_key(|app| app.title.to_lowercase());
    let _ = updates_tx.send(SearchUpdate::IndexReady(apps));
    let recent_tx = updates_tx.clone();
    let launches: HashMap<_, _> = usage
        .iter()
        .filter(|(id, _)| id.starts_with('/'))
        .map(|(id, r)| (id.clone(), r.last_launched))
        .collect();

    // Index user folders and files in the background so apps remain immediately searchable.
    let worker = thread::Builder::new()
        .name("ferron-launcher-fs".into())
        .spawn(move || {
            let items = home_dir()
                .map(|home| index_home_entries(&home, &injector, &launches))
                .unwrap_or_default();
            let _ = recent_tx.send(SearchUpdate::Recents(items));
        });
    if worker.is_err() {
        let _ = updates_tx.send(SearchUpdate::Recents(vec![]));
    }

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
            SearchCommand::Launch(item) => {
                let result = match item.kind {
                    LauncherEntryKind::Application => {
                        runtime.block_on(client.launch_application(&item.id))
                    }
                    LauncherEntryKind::Folder | LauncherEntryKind::File => {
                        open_path_target(item.path.as_deref(), &item.id)
                    }
                    LauncherEntryKind::Clipboard => {
                        Err("Clipboard entries are handled directly by the launcher".to_owned())
                    }
                };
                if result.is_ok() {
                    record_launch(&mut usage, &item.id);
                    if let Some(path) = &usage_path {
                        if let Err(error) = save_usage(path, &usage) {
                            eprintln!("Ferron Launcher: could not save launcher usage: {error}");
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
    matcher: &Nucleo<IndexedEntry>,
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
            let entry = item.data;
            let kind_rank = entry.item.kind.priority_rank();
            let priority = match_priority(entry, &query);
            let frecency = usage
                .get(&entry.item.id)
                .map(|record| frecency_score(record, now))
                .unwrap_or_default();
            let relevance = 1.0 / (fuzzy_rank as f64 + 1.0) + frecency * 0.05;

            (kind_rank, priority, relevance, entry.item.clone())
        })
        .collect::<Vec<_>>();

    ranked.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.2.partial_cmp(&left.2).unwrap_or(Ordering::Equal))
            .then_with(|| {
                left.3
                    .title
                    .to_lowercase()
                    .cmp(&right.3.title.to_lowercase())
            })
            .then_with(|| left.3.id.cmp(&right.3.id))
    });

    let items = ranked
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, _, _, item)| item)
        .collect();
    let _ = updates_tx.send(SearchUpdate::Results {
        query: result_query,
        items,
    });
}

fn match_priority(entry: &IndexedEntry, query: &str) -> u8 {
    let item = &entry.item;
    let name = normalize(&item.title);
    if item.kind != LauncherEntryKind::Application {
        if name == query {
            return 100;
        }
        if name.starts_with(query) {
            return 90;
        }
        if all_tokens_match(query, |token| {
            name.split(|character: char| !character.is_alphanumeric())
                .any(|word| word.starts_with(token))
        }) {
            return 80;
        }
        let path = normalize(&item.subtitle);
        if all_tokens_match(query, |token| {
            path.split(|character: char| !character.is_alphanumeric())
                .any(|word| word.starts_with(token))
        }) {
            return 65;
        }
        return 50;
    }

    let executable = normalize(&executable_name(&item.executable));
    let id = normalize(item.id.trim_end_matches(".desktop"));
    let description = normalize(&item.subtitle);
    let keywords = item
        .keywords
        .iter()
        .map(|value| normalize(value))
        .collect::<Vec<_>>();
    let categories = item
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
    if acronym(&item.title) == query || repeated_initial_match(&name, query) {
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

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if let Ok(rel) = path.strip_prefix(home) {
            let rel_str = rel.to_string_lossy();
            if rel_str.is_empty() {
                return "~".to_owned();
            }
            return format!("~/{rel_str}");
        }
    }
    path.to_string_lossy().into_owned()
}

fn should_skip_dir_name(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules" | "target" | "__pycache__" | "venv" | ".venv" | "dist"
        )
}

fn index_home_entries(
    home: &Path,
    injector: &nucleo::Injector<IndexedEntry>,
    launches: &HashMap<String, i64>,
) -> Vec<LauncherItem> {
    let mut recent = Vec::new();
    let mut queue = VecDeque::from([(home.to_path_buf(), 0usize)]);
    let mut indexed = 0usize;

    while let Some((dir, depth)) = queue.pop_front() {
        if depth >= MAX_FS_DEPTH || indexed >= MAX_FS_ENTRIES {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            if indexed >= MAX_FS_ENTRIES {
                break;
            }
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            if name_str.starts_with('.') {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            let kind = if file_type.is_dir() {
                if !should_skip_dir_name(name_str) && depth + 1 < MAX_FS_DEPTH {
                    queue.push_back((path.clone(), depth + 1));
                }
                LauncherEntryKind::Folder
            } else if file_type.is_file() {
                LauncherEntryKind::File
            } else {
                continue;
            };

            let item = LauncherItem::from_path(kind, path, Some(home));
            let opened = launches.get(&item.id).copied();
            let modified = entry.metadata().and_then(|m| m.modified()).ok();
            recent.push((opened, modified, item.clone()));
            injector.push(IndexedEntry::new(item), |entry, columns| {
                columns[0] = Utf32String::from(entry.matcher_text.as_str());
            });
            indexed += 1;
        }
    }
    rank_recent(recent)
}

fn rank_recent(
    mut recent: Vec<(Option<i64>, Option<SystemTime>, LauncherItem)>,
) -> Vec<LauncherItem> {
    recent.sort_unstable_by_key(|(opened, modified, _)| std::cmp::Reverse((*opened, *modified)));
    let mut counts = [0usize; 3];
    recent
        .into_iter()
        .filter_map(|(_, _, item)| {
            let count = &mut counts[item.kind.priority_rank() as usize];
            *count += 1;
            (*count <= MAX_RESULTS).then_some(item)
        })
        .collect()
}

fn open_path_target(path: Option<&Path>, fallback: &str) -> Result<(), String> {
    let target = path
        .map(|p| p.as_os_str().to_os_string())
        .unwrap_or_else(|| fallback.into());
    Command::new("xdg-open")
        .arg(&target)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Failed to open {}: {error}", target.to_string_lossy()))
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
    Ok(base.join("ferron/launcher/frecency.json"))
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

    #[test]
    fn recents_prioritize_launches_and_limit_each_kind_separately() {
        use LauncherEntryKind::{File, Folder};
        let entry = |kind, name: &str| LauncherItem::from_path(kind, name.into(), None);
        let mut items = vec![
            (None, Some(UNIX_EPOCH), entry(Folder, "older")),
            (
                None,
                Some(UNIX_EPOCH + Duration::from_secs(1)),
                entry(Folder, "newer"),
            ),
            (Some(1), None, entry(File, "first")),
            (Some(2), None, entry(File, "last")),
        ];
        items.extend((0..MAX_RESULTS).map(|_| (None, None, entry(File, "extra"))));
        let ranked = rank_recent(items);
        assert_eq!(ranked.len(), MAX_RESULTS + 2);
        assert_eq!(
            ranked
                .iter()
                .take(4)
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            ["last", "first", "newer", "older"]
        );
    }

    fn indexed(name: &str, executable: &str, id: &str) -> IndexedEntry {
        IndexedEntry::new(LauncherItem::from_application(ApplicationInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            executable: executable.to_owned(),
            icon_names: Vec::new(),
            keywords: Vec::new(),
            categories: Vec::new(),
        }))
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
        let monitor = indexed(
            "System Monitor",
            "gnome-system-monitor",
            "org.gnome.Monitor.desktop",
        );

        assert_eq!(match_priority(&monitor, "mon"), 80);
        assert_eq!(match_priority(&monitor, "gnome"), 85);
    }

    #[test]
    fn keywords_and_categories_are_searchable() {
        let mut browser = indexed("Firefox", "firefox", "firefox.desktop");
        browser.item.keywords = vec!["web browser".to_owned()];
        browser.item.categories = vec!["Network".to_owned()];

        assert_eq!(match_priority(&browser, "web browser"), 70);
        assert_eq!(match_priority(&browser, "network"), 65);
    }

    #[test]
    fn priority_orders_apps_then_folders_then_files() {
        assert!(
            LauncherEntryKind::Application.priority_rank()
                > LauncherEntryKind::Folder.priority_rank()
        );
        assert!(
            LauncherEntryKind::Folder.priority_rank() > LauncherEntryKind::File.priority_rank()
        );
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
