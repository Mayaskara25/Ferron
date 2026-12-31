//! Theme changes in settings.toml, fed by the settings directory watcher.
use ferron_themes::ThemeKind;
use inotify::{EventMask, WatchMask};
use std::{ffi::OsStr, path::PathBuf};

/// Directory events needed to see atomic renames, in-place writes and removal.
pub(super) const MASK: WatchMask = WatchMask::CLOSE_WRITE
    .union(WatchMask::CREATE)
    .union(WatchMask::MOVED_TO)
    .union(WatchMask::DELETE)
    .union(WatchMask::MOVED_FROM);

pub(super) struct ThemeWatch {
    path: PathBuf,
    current: ThemeKind,
}

impl ThemeWatch {
    pub(super) fn new(path: PathBuf, current: ThemeKind) -> Self {
        Self { path, current }
    }

    pub(super) fn affected_by(&self, mask: EventMask, name: &OsStr) -> bool {
        // A newly created file is still empty; its CLOSE_WRITE follows. A
        // symlink is complete as soon as it exists.
        self.path.file_name() == Some(name)
            && (!mask.contains(EventMask::CREATE) || self.path.is_symlink())
    }

    /// Reload after a batch of events. Returns the theme only if it changed.
    pub(super) fn reload(&mut self) -> Option<ThemeKind> {
        match ThemeKind::load_from(&self.path) {
            Ok(theme) if theme != self.current => {
                self.current = theme;
                Some(theme)
            }
            Ok(_) => None,
            Err(error) => {
                eprintln!("Ferron theme: failed to reload saved theme: {error}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inotify::Inotify;
    use std::{fs, path::Path};

    fn changes(watcher: &mut Inotify, theme: &mut ThemeWatch) -> Option<ThemeKind> {
        let mut buffer = [0; 4096];
        // Events for our own writes are already queued.
        let affected = watcher
            .read_events(&mut buffer)
            .unwrap()
            .filter(|event| {
                event
                    .name
                    .is_some_and(|name| theme.affected_by(event.mask, name))
            })
            .count();
        (affected > 0).then(|| theme.reload()).flatten()
    }

    fn settings(theme: &str) -> String {
        format!("[appearance]\ntheme = \"{theme}\"\n")
    }

    #[test]
    fn follows_create_rename_and_in_place_writes() {
        let dir = std::env::temp_dir().join(format!("ferron-theme-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.toml");
        let mut watcher = Inotify::init().unwrap();
        watcher.watches().add(&dir, MASK).unwrap();
        let mut theme = ThemeWatch::new(path.clone(), ThemeKind::Black);
        let save = |name: &str| {
            let temporary = Path::new(&dir).join("settings.toml.tmp");
            fs::write(&temporary, settings(name)).unwrap();
            fs::rename(temporary, &path).unwrap();
        };

        // Created later.
        fs::write(&path, settings("white")).unwrap();
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::White));
        // Atomic rename.
        save("black");
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::Black));
        // In-place write.
        fs::write(&path, settings("white")).unwrap();
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::White));
        // Rewriting the same theme reports nothing.
        save("white");
        assert_eq!(changes(&mut watcher, &mut theme), None);
        // A burst is one change to the latest value.
        save("black");
        save("white");
        save("black");
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::Black));
        // Removal returns to the default.
        save("white");
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::White));
        fs::remove_file(&path).unwrap();
        assert_eq!(changes(&mut watcher, &mut theme), Some(ThemeKind::Black));
        fs::remove_dir_all(&dir).unwrap();
    }
}
