//! Commands that only read a project write nothing: `--print` and
//! `check` keep the uid of a file seen for the first time in memory,
//! and leave `uid_registry.ron` as it was. The editor that opens a scene
//! to edit it still records them.

use ember_core::ClassDB;
use ember_editor::Document;
use ember_editor::run::{open_read_only, outline_text};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-read-only-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const MAIN: &str = r#"(
    format: 1,
    uid: "uid://main",
    nodes: [
        (name: "Main", class: "Node2D"),
        (
            name: "Court",
            class: "TileMap",
            parent: ".",
            properties: {
                "tile_set": String("tiles/court.etileset"),
            },
        ),
        (name: "Lamp", parent: ".", instance: "scenes/lamp.escene"),
    ],
)
"#;

const LAMP: &str = r#"(
    format: 1,
    uid: "uid://lamp",
    nodes: [
        (name: "Lamp", class: "Node2D"),
    ],
)
"#;

/// A game whose registry knows only its main scene: its tile set and
/// the instanced lamp scene have no uid yet.
fn game(registry: bool) -> PathBuf {
    let dir = temp("game");
    write(
        &dir,
        "game.eproject",
        "(\n    format: 1,\n    name: \"Test\",\n    slug: \"test\",\n    main_scene: \"scenes/main.escene\",\n)\n",
    );
    write(&dir, "scenes/main.escene", MAIN);
    write(&dir, "scenes/lamp.escene", LAMP);
    write(
        &dir,
        "tiles/court.etileset",
        "(tiles: [(symbol: '#', name: \"wall\")])\n",
    );
    if registry {
        write(
            &dir,
            "uid_registry.ron",
            "(\n    assets: {\n        \"scenes/main.escene\": \"uid://main\",\n    },\n)",
        );
    }
    dir
}

/// Every file under `dir`, with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, &mut out);
    out
}

fn classes() -> ClassDB {
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    classes
}

#[test]
fn print_writes_nothing() {
    for registry in [true, false] {
        let dir = game(registry);
        let before = files(&dir);
        let doc = open_read_only(&dir.join("scenes/main.escene"), &dir, classes()).unwrap();
        let text = outline_text(&doc);
        assert!(text.contains("tiles/court.etileset"), "{text}");
        assert!(text.contains("Lamp (Node2D)"), "{text}");
        assert_eq!(files(&dir), before, "registry file: {registry}");
    }
}

#[test]
fn check_writes_nothing() {
    for registry in [true, false] {
        let dir = game(registry);
        let before = files(&dir);
        let report = ember_editor::check::check(&dir, ClassDB::new()).unwrap();
        assert_eq!(report.problems, vec![], "a sound game");
        assert_eq!(files(&dir), before, "registry file: {registry}");
    }
}

#[test]
fn classes_json_reads_no_project() {
    // `classes` takes no folder: it cannot write into one.
    let dir = game(true);
    let before = files(&dir);
    let command = ember_editor::cli::Command::parse(&["classes".into(), "--json".into()]);
    assert_eq!(
        command,
        Some(Ok(ember_editor::cli::Command::Classes { json: true }))
    );
    let _ = ember_editor::cli::classes_json(&classes());
    assert_eq!(files(&dir), before);
}

#[test]
fn the_editor_opening_a_scene_to_edit_it_records_new_uids() {
    let dir = game(true);
    let assets = ember_assets::AssetServer::new(&dir).unwrap();
    assert!(!assets.is_read_only());
    let _doc = Document::open_with(dir.join("scenes/main.escene"), classes(), assets).unwrap();
    let registry = std::fs::read_to_string(dir.join("uid_registry.ron")).unwrap();
    assert!(registry.contains("tiles/court.etileset"), "{registry}");
    assert!(registry.contains("scenes/main.escene"), "{registry}");
}

#[test]
fn a_read_only_server_gives_uids_in_memory() {
    let dir = game(false);
    let assets = ember_assets::AssetServer::new(&dir).unwrap().read_only();
    assert!(assets.is_read_only());
    let set = assets
        .load::<ember_scene::TileSet>("tiles/court.etileset")
        .unwrap();
    assert_eq!(
        assets.uid_of("tiles/court.etileset").as_ref(),
        Some(set.uid())
    );
    // Loaded again: the same uid, still not written.
    let again = assets
        .load::<ember_scene::TileSet>("tiles/court.etileset")
        .unwrap();
    assert_eq!(again.uid(), set.uid());
    assert!(!dir.join("uid_registry.ron").exists());
}

fn editor(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_ember-editor"))
        .args(args)
        .output()
        .expect("ember-editor runs")
}

#[test]
fn the_commands_write_nothing() {
    let dir = game(true);
    let before = files(&dir);
    let scene = dir.join("scenes/main.escene");
    let out = editor(&[scene.to_str().unwrap(), "--print"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("Court (TileMap)"));
    let out = editor(&["check", dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let out = editor(&["classes", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(files(&dir), before);
}
