//! The start screen's recent games (E1, ADR-071): at most
//! [`MAX_RECENT`], most recent first, kept with `ember_assets` storage
//! (ADR-058) in the editor's config folder ([`config_dir`]).

use crate::project::home_dir;
use ember_assets::storage::Storage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many games the list keeps.
pub const MAX_RECENT: usize = 10;

/// The storage key of the list.
const KEY: &str = "recent-games";

/// One game opened before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentGame {
    pub name: String,
    /// The project folder.
    pub path: PathBuf,
    /// When it was last opened, in seconds since the Unix epoch.
    pub opened: u64,
}

impl RecentGame {
    /// The folder still holds a project.
    pub fn exists(&self) -> bool {
        crate::project::project_dir(&self.path).is_some()
    }
}

/// The list, and the folder new games went in last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentGames {
    #[serde(default)]
    pub games: Vec<RecentGame>,
    #[serde(default)]
    pub last_location: Option<PathBuf>,
}

impl RecentGames {
    /// The list in `store`, or an empty one.
    pub fn load(store: &Storage) -> Self {
        store.load(KEY).unwrap_or_default()
    }

    pub fn save(&self, store: &Storage) -> bool {
        store.save(KEY, self)
    }

    /// Put `path` first (opened at `now`), dropping its older entry and
    /// anything past [`MAX_RECENT`].
    pub fn touch(&mut self, name: &str, path: &Path, now: u64) {
        self.games.retain(|g| g.path != path);
        self.games.insert(
            0,
            RecentGame {
                name: name.into(),
                path: path.to_path_buf(),
                opened: now,
            },
        );
        self.games.truncate(MAX_RECENT);
    }

    /// Forget `path`. `true` if it was listed.
    pub fn remove(&mut self, path: &Path) -> bool {
        let before = self.games.len();
        self.games.retain(|g| g.path != path);
        self.games.len() != before
    }
}

/// Load the list from `store`, [`touch`](RecentGames::touch) `path`
/// now and save it back.
pub fn remember(store: &Storage, name: &str, path: &Path) {
    let mut recent = RecentGames::load(store);
    recent.touch(name, path, now());
    recent.save(store);
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
pub fn ago(then: u64, now: u64) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// The editor's own settings folder: `$EMBER_EDITOR_HOME` if set, else
/// the platform's config folder (`~/Library/Application Support/Ember`,
/// `%APPDATA%\Ember`, `$XDG_CONFIG_HOME/ember` or `~/.config/ember`).
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EMBER_EDITOR_HOME").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = home_dir().unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Ember")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join("Ember")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("ember")
    }
}

/// The editor's settings store, in [`config_dir`] (made if missing).
pub fn editor_storage() -> Storage {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    Storage::in_dir("ember-editor", dir)
}
