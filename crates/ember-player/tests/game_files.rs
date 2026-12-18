//! Playing a game folder changes none of its files. A file the game
//! names that has no uid yet (a tile set, an instanced scene, a scene a
//! script changes to) gets one in memory only: `uid_registry.ron` is
//! left as it was. This is the path `ember-player <folder>` and an
//! exported game take, without the window.

use ember::ProjectRun;
use ember::assets::storage::Storage;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-player-files-{what}-{}-{}",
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
        (name: "Main", class: "Node2D", script: "scripts/main.luau"),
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

const END: &str = r#"(
    format: 1,
    uid: "uid://end",
    nodes: [
        (name: "End", class: "Node2D"),
    ],
)
"#;

/// Goes to a scene the registry does not know, loaded by path.
const SCRIPT: &str = r#"
function ready(self)
  tree.change_scene("scenes/end.escene")
end
"#;

/// A game whose registry knows only its main scene, or that has none.
fn game(registry: bool) -> PathBuf {
    let dir = temp("game");
    write(
        &dir,
        "game.eproject",
        "(\n    format: 1,\n    name: \"Files\",\n    slug: \"player-files-test\",\n    main_scene: \"scenes/main.escene\",\n)\n",
    );
    write(&dir, "scenes/main.escene", MAIN);
    write(&dir, "scenes/lamp.escene", LAMP);
    write(&dir, "scenes/end.escene", END);
    write(&dir, "scripts/main.luau", SCRIPT);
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

/// The files under `dir` that are new, gone or changed since `before`.
fn changed(dir: &Path, before: &BTreeMap<PathBuf, Vec<u8>>) -> Vec<PathBuf> {
    let after = files(dir);
    let mut paths: Vec<PathBuf> = before.keys().chain(after.keys()).cloned().collect();
    paths.sort();
    paths.dedup();
    paths.retain(|p| before.get(p) != after.get(p));
    paths
        .into_iter()
        .map(|p| p.strip_prefix(dir).unwrap().to_path_buf())
        .collect()
}

/// What the player does with a folder, short of opening the window:
/// load it, then play a few frames, through the scene change.
fn play(run: ProjectRun, saves: &Path) {
    let (p, assets) = run.load().expect("the project loads");
    let p = p.with_storage(Storage::in_dir("player-files-test", saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    for _ in 0..3 {
        game.process(1.0 / 60.0);
    }
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
    let root = game.tree.root().expect("a scene is playing");
    assert_eq!(game.tree.get(root).unwrap().name(), "End");
}

#[test]
fn playing_a_game_folder_writes_nothing_into_it() {
    for registry in [true, false] {
        let dir = game(registry);
        let saves = temp("saves");
        let before = files(&dir);
        // `ember-player <folder>`: a dev run.
        play(ProjectRun::new(&dir).dev_run(true), &saves);
        assert_eq!(
            changed(&dir, &before),
            Vec::<PathBuf>::new(),
            "registry file: {registry}"
        );
        // An exported game, from the `game/` folder beside the player.
        play(ProjectRun::new(&dir), &saves);
        assert_eq!(
            changed(&dir, &before),
            Vec::<PathBuf>::new(),
            "registry file: {registry}"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&saves);
    }
}
