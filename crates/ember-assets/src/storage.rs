//! Cross-platform key/value storage for saves (ADR-058).
//!
//! One API, two backends:
//!
//! - **Native**: one file per key, `<dir>/<key>.ron`. `dir` is the
//!   working directory for [`Storage::new`], the one given to
//!   [`Storage::in_dir`], or the user's save folder for
//!   [`Storage::for_game`] (see [`saves_dir`]). The namespace is not part of the file name:
//!   games keep their files apart by directory.
//! - **Web** (`wasm32`): the browser's `localStorage`, key
//!   `"{namespace}:{key}"` (several games share one itch.io origin). It
//!   goes through a miniquad JS plugin, `crates/ember-assets/web/ember_storage.js`
//!   (`wasm-bindgen` cannot be used next to miniquad), which the page loads
//!   after `mq_js_bundle.js`. `dir` is ignored.
//!
//! Values are strings; [`Storage::load`] / [`Storage::save`] go through
//! RON. Every call is best-effort: a failure reads as `None` / `false`,
//! never a panic, so a broken save never stops a game.
//!
//! A key is 1–64 ASCII letters, digits, `-`, `_` or `.`, not starting with
//! `.` (it becomes a file name on native). Any other key reads as missing
//! and fails to write, on both targets.
//!
//! ```ignore
//! use ember_assets::storage::Storage;
//!
//! let store = Storage::new("accretion");          // web: "accretion:save"
//! let game: Game = store.load("save").unwrap_or_default();
//! store.save("save", &game);                      // native: ./save.ron
//! ```

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Version of the web bridge, returned by the wasm export
/// `ember_storage_crate_version` and compared by miniquad with the JS
/// plugin's `version` (plugin `name: 'ember_storage'`). Bump both together;
/// a test checks `web/ember_storage.js` declares this number.
pub const PLUGIN_VERSION: u32 = 2;

/// The JS plugin's source (`crates/ember-assets/web/ember_storage.js`),
/// for tools and tests. The web build copies the file itself.
pub const PLUGIN_JS: &str = include_str!("../web/ember_storage.js");

/// Longest key accepted, in bytes.
pub const MAX_KEY_LEN: usize = 64;

/// A namespaced key/value store: a game's saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Storage {
    namespace: String,
    dir: PathBuf,
}

impl Storage {
    /// A store for `namespace` (the game's slug). Native files go in the
    /// working directory.
    pub fn new(namespace: &str) -> Self {
        Self::in_dir(namespace, ".")
    }

    /// A store whose native files go in `dir` (created on the first
    /// write). On the web `dir` is ignored.
    pub fn in_dir(namespace: &str, dir: impl Into<PathBuf>) -> Self {
        Self {
            namespace: namespace.to_owned(),
            dir: dir.into(),
        }
    }

    /// A game's saves: namespace `slug`, native files in
    /// [`saves_dir`]`(slug)` (made on the first write). What
    /// `ember-player` and the editor's Play give a game's scripts (U1).
    pub fn for_game(slug: &str) -> Self {
        Self::in_dir(slug, saves_dir(slug))
    }

    /// The namespace given at construction.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The native directory (unused on the web).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The `localStorage` key used on the web: `"{namespace}:{key}"`.
    pub fn web_key(&self, key: &str) -> String {
        format!("{}:{key}", self.namespace)
    }

    /// The native file of `key`: `<dir>/<key>.ron`, or `None` for an
    /// invalid key.
    pub fn path(&self, key: &str) -> Option<PathBuf> {
        is_valid_key(key).then(|| self.dir.join(format!("{key}.ron")))
    }

    /// The stored string, or `None` if missing, unreadable or the key is
    /// invalid.
    pub fn get(&self, key: &str) -> Option<String> {
        if !is_valid_key(key) {
            return None;
        }
        backend::get(self, key)
    }

    /// Store `value` under `key`. `true` on success.
    pub fn set(&self, key: &str, value: &str) -> bool {
        is_valid_key(key) && backend::set(self, key, value)
    }

    /// Delete `key`. `true` if the key is absent afterwards (removing a
    /// missing key succeeds); `false` on an error or an invalid key.
    pub fn remove(&self, key: &str) -> bool {
        is_valid_key(key) && backend::remove(self, key)
    }

    /// Whether `key` holds a value.
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Read `key` as RON. `None` if missing or not a valid `T`.
    pub fn load<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        ron::from_str(&self.get(key)?).ok()
    }

    /// Write `value` to `key` as (pretty) RON. `true` on success.
    pub fn save<T: Serialize>(&self, key: &str, value: &T) -> bool {
        match ron::ser::to_string_pretty(
            value,
            ron::ser::PrettyConfig::default().new_line("\n".into()),
        ) {
            Ok(text) => self.set(key, &text),
            Err(_) => false,
        }
    }
}

/// Whether `key` can be stored: 1–[`MAX_KEY_LEN`] ASCII letters, digits,
/// `-`, `_` or `.`, not starting with `.`.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_LEN
        && !key.starts_with('.')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Where a game's native saves go: `$EMBER_SAVE_HOME/<slug>` if that is
/// set, else the platform's data folder: `~/Library/Application
/// Support/Ember/saves/<slug>` on macOS, `%APPDATA%\Ember\saves\<slug>`
/// on Windows, `$XDG_DATA_HOME/ember/saves/<slug>` (or
/// `~/.local/share/ember/saves/<slug>`) elsewhere. A `slug` that is not
/// a valid key goes under `invalid` so it never escapes the folder.
pub fn saves_dir(slug: &str) -> PathBuf {
    let slug = if is_valid_key(slug) { slug } else { "invalid" };
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(home) = var("EMBER_SAVE_HOME") {
        return PathBuf::from(home).join(slug);
    }
    let home = var("HOME")
        .or_else(|| var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Ember")
    } else if cfg!(windows) {
        var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join("Ember")
    } else {
        var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("ember")
    };
    base.join("saves").join(slug)
}

/// Write `bytes` to `path` whole or not at all: into a file beside it,
/// then renamed over it, so a crash or a full disk leaves the old one.
/// A link is followed; the file keeps its permissions.
pub fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let written = std::fs::write(&temp, bytes).and_then(|()| {
        if let Ok(old) = std::fs::metadata(&path) {
            std::fs::set_permissions(&temp, old.permissions())?;
        }
        std::fs::rename(&temp, &path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

// ─── Native: one RON file per key ───────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use super::Storage;

    pub fn get(store: &Storage, key: &str) -> Option<String> {
        std::fs::read_to_string(store.path(key)?).ok()
    }

    pub fn set(store: &Storage, key: &str, value: &str) -> bool {
        let Some(path) = store.path(key) else {
            return false;
        };
        if !store.dir.as_os_str().is_empty() && std::fs::create_dir_all(&store.dir).is_err() {
            return false;
        }
        super::write_file(&path, value.as_bytes()).is_ok()
    }

    pub fn remove(store: &Storage, key: &str) -> bool {
        let Some(path) = store.path(key) else {
            return false;
        };
        match std::fs::remove_file(path) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    }
}

// ─── Web: localStorage through the miniquad plugin ─────────────────────

#[cfg(target_arch = "wasm32")]
mod backend {
    use std::ffi::CString;

    use super::Storage;

    // Provided by `web/ember_storage.js` (strings are NUL-terminated UTF-8).
    unsafe extern "C" {
        /// Byte length of the value, or -1 if missing / on error.
        fn ember_storage_len(key: *const u8) -> i32;
        /// Copies the value (+ NUL) into `out`; bytes written, -1 on error.
        fn ember_storage_get(key: *const u8, out: *mut u8, out_len: usize) -> i32;
        /// 0 on success, -1 on error (quota, private mode).
        fn ember_storage_set(key: *const u8, value: *const u8) -> i32;
        /// 0 on success, -1 on error.
        fn ember_storage_remove(key: *const u8) -> i32;
    }

    fn c_key(store: &Storage, key: &str) -> Option<CString> {
        CString::new(store.web_key(key)).ok()
    }

    pub fn get(store: &Storage, key: &str) -> Option<String> {
        let key = c_key(store, key)?;
        let len = unsafe { ember_storage_len(key.as_ptr() as *const u8) };
        if len < 0 {
            return None;
        }
        let cap = len as usize + 1;
        let mut buf = vec![0u8; cap];
        let n = unsafe { ember_storage_get(key.as_ptr() as *const u8, buf.as_mut_ptr(), cap) };
        if n < 0 {
            return None;
        }
        buf.truncate(n as usize);
        String::from_utf8(buf).ok()
    }

    pub fn set(store: &Storage, key: &str, value: &str) -> bool {
        let (Some(key), Ok(value)) = (c_key(store, key), CString::new(value)) else {
            return false;
        };
        unsafe { ember_storage_set(key.as_ptr() as *const u8, value.as_ptr() as *const u8) == 0 }
    }

    pub fn remove(store: &Storage, key: &str) -> bool {
        let Some(key) = c_key(store, key) else {
            return false;
        };
        unsafe { ember_storage_remove(key.as_ptr() as *const u8) == 0 }
    }
}

/// Read by miniquad's `init_plugins` and compared with the JS plugin's
/// `version`. Defined here once for every game; see ADR-058 for how it
/// reaches the final wasm's exports.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn ember_storage_crate_version() -> u32 {
    PLUGIN_VERSION
}
