//! `ember_assets::storage` (ADR-058): the native backend on temp
//! dirs, and the web bridge's version kept in sync with its JS plugin.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use ember_assets::storage::{self, MAX_KEY_LEN, PLUGIN_JS, PLUGIN_VERSION, Storage};
use serde::{Deserialize, Serialize};

/// A fresh, empty directory under the system temp dir; removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ember-storage-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Save {
    level: u32,
    gold: f64,
    #[serde(default)]
    stars: HashMap<String, u8>,
}

#[test]
fn set_then_get_returns_the_string() {
    let tmp = TempDir::new("get");
    let store = Storage::in_dir("game", &tmp.0);
    assert!(store.set("note", "hello, world"));
    assert_eq!(store.get("note").as_deref(), Some("hello, world"));
    assert!(store.contains("note"));
}

#[test]
fn set_creates_the_directory_and_writes_key_ron() {
    let tmp = TempDir::new("layout");
    let dir = tmp.0.join("nested/deeper");
    let store = Storage::in_dir("game", &dir);
    assert!(store.set("save", "(level: 1)"));
    let file = dir.join("save.ron");
    assert_eq!(store.path("save"), Some(file.clone()));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "(level: 1)");
}

#[test]
fn missing_key_reads_as_none() {
    let tmp = TempDir::new("missing");
    let store = Storage::in_dir("game", &tmp.0);
    assert_eq!(store.get("nothing"), None);
    assert!(!store.contains("nothing"));
    assert_eq!(store.load::<Save>("nothing"), None);
}

#[test]
fn typed_round_trip() {
    let tmp = TempDir::new("typed");
    let store = Storage::in_dir("game", &tmp.0);
    let mut save = Save {
        level: 7,
        gold: 1234.5,
        ..Save::default()
    };
    save.stars.insert("1-01".into(), 3);
    assert!(store.save("progress", &save));
    assert_eq!(store.load::<Save>("progress"), Some(save));
}

#[test]
fn load_accepts_compact_ron() {
    // Saves written by the old per-game bridges used `ron::ser::to_string`.
    let tmp = TempDir::new("compact");
    let store = Storage::in_dir("game", &tmp.0);
    assert!(store.set("save", "(level:2,gold:0.5,stars:{})"));
    let save: Save = store.load("save").unwrap();
    assert_eq!(save.level, 2);
}

#[test]
fn load_of_garbage_or_wrong_type_is_none() {
    let tmp = TempDir::new("garbage");
    let store = Storage::in_dir("game", &tmp.0);
    assert!(store.set("save", "not valid ron"));
    assert_eq!(store.load::<Save>("save"), None);
    assert!(store.save("n", &42u32));
    assert_eq!(store.load::<Save>("n"), None);
    assert_eq!(store.load::<u32>("n"), Some(42));
}

#[test]
fn set_overwrites() {
    let tmp = TempDir::new("overwrite");
    let store = Storage::in_dir("game", &tmp.0);
    assert!(store.save("n", &1u32));
    assert!(store.save("n", &2u32));
    assert_eq!(store.load::<u32>("n"), Some(2));
}

#[test]
fn remove_deletes_and_is_idempotent() {
    let tmp = TempDir::new("remove");
    let store = Storage::in_dir("game", &tmp.0);
    assert!(store.set("save", "x"));
    assert!(store.remove("save"));
    assert_eq!(store.get("save"), None);
    assert!(!store.path("save").unwrap().exists());
    // Removing a missing key succeeds (the key is absent afterwards).
    assert!(store.remove("save"));
}

#[test]
fn namespaces_are_isolated() {
    let a_dir = TempDir::new("ns-a");
    let b_dir = TempDir::new("ns-b");
    let a = Storage::in_dir("alpha", &a_dir.0);
    let b = Storage::in_dir("beta", &b_dir.0);
    assert!(a.set("save", "from a"));
    assert!(b.set("save", "from b"));
    assert_eq!(a.get("save").as_deref(), Some("from a"));
    assert_eq!(b.get("save").as_deref(), Some("from b"));
    assert!(a.remove("save"));
    assert_eq!(b.get("save").as_deref(), Some("from b"));

    // On the web both live in one localStorage, apart by prefix.
    assert_eq!(a.web_key("save"), "alpha:save");
    assert_eq!(b.web_key("save"), "beta:save");
    assert_ne!(a.web_key("save"), b.web_key("save"));
}

#[test]
fn new_uses_the_working_directory() {
    let store = Storage::new("accretion");
    assert_eq!(store.namespace(), "accretion");
    assert_eq!(store.dir(), std::path::Path::new("."));
    assert_eq!(store.path("save"), Some(PathBuf::from("./save.ron")));
    assert_eq!(store.web_key("save"), "accretion:save");
}

#[test]
fn invalid_keys_are_refused() {
    let tmp = TempDir::new("invalid");
    let store = Storage::in_dir("game", &tmp.0);
    let long = "k".repeat(MAX_KEY_LEN + 1);
    for key in [
        "",
        ".hidden",
        "../escape",
        "a/b",
        "a\\b",
        "sp ace",
        "é",
        &long,
    ] {
        assert!(!storage::is_valid_key(key), "{key:?} should be invalid");
        assert!(!store.set(key, "x"), "{key:?}");
        assert_eq!(store.get(key), None, "{key:?}");
        assert!(!store.remove(key), "{key:?}");
        assert_eq!(store.path(key), None, "{key:?}");
    }
    for key in ["save", "progress", "best-times", "slot_2", "v1.save", "A9"] {
        assert!(storage::is_valid_key(key), "{key:?} should be valid");
    }
    assert!(storage::is_valid_key(&"k".repeat(MAX_KEY_LEN)));
    // Nothing escaped the directory.
    assert!(!tmp.0.join("../escape.ron").exists());
}

#[test]
fn js_plugin_declares_the_rust_version() {
    assert!(
        PLUGIN_JS.contains(&format!("version: {PLUGIN_VERSION},")),
        "web/ember_storage.js must declare `version: {PLUGIN_VERSION},`"
    );
    assert!(PLUGIN_JS.contains("name: 'ember_storage'"));
    for import in [
        "ember_storage_len",
        "ember_storage_get",
        "ember_storage_set",
        "ember_storage_remove",
    ] {
        assert!(
            PLUGIN_JS.contains(&format!("importObject.env.{import} = {import};")),
            "the plugin must register {import}"
        );
    }
}

#[test]
fn a_game_saves_in_its_own_folder_of_the_user_save_folder() {
    let store = Storage::for_game("afterglow");
    assert_eq!(store.namespace(), "afterglow");
    assert_eq!(store.dir(), storage::saves_dir("afterglow"));
    assert!(store.dir().ends_with("afterglow"));
    // `$EMBER_SAVE_HOME/<slug>` when set, else `…/saves/<slug>`.
    let home = std::env::var_os("EMBER_SAVE_HOME").filter(|v| !v.is_empty());
    match home {
        Some(h) => assert_eq!(store.dir(), PathBuf::from(h).join("afterglow")),
        None => assert!(store.dir().parent().unwrap().ends_with("saves")),
    }
    // A slug that is not a key cannot climb out of the folder.
    assert!(storage::saves_dir("../x").ends_with("invalid"));
    assert_eq!(
        storage::saves_dir("../x").parent(),
        storage::saves_dir("afterglow").parent()
    );
}
