//! `check` on games laid out as the starter kit's are (ADR-091): what a
//! game that runs and opens in its own editor holds must not show as a
//! problem, and what is wrong is still found.

use ember_core::ClassDB;
use ember_editor::check::check;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-check-games-{what}-{}-{}",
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

fn lines(dir: &Path) -> Vec<String> {
    let report = check(dir, ClassDB::new()).unwrap();
    report.problems.iter().map(ToString::to_string).collect()
}

const PROJECT: &str = r#"(
    format: 1,
    name: "Test",
    slug: "test",
    main_scene: "scenes/main.escene",
)"#;

const MAIN: &str = r#"(
    format: 1,
    uid: "uid://main",
    nodes: [
        (
            name: "Main",
            class: "Node2D",
        ),
    ],
)"#;

/// A level in a scene folder the game's own editor opened (ADR-060):
/// its instance, tile set and script are named from `scenes/`, where
/// that editor keeps its `uid_registry.ron`.
const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (
            name: "Level",
            class: "Node2D",
            script: "logic/level.luau",
        ),
        (
            name: "Board",
            class: "TileMap",
            parent: ".",
            properties: {
                "tile_set": String("court.etileset"),
            },
        ),
        (
            name: "Lamp",
            parent: ".",
            instance: "pieces/lamp.escene",
            properties: {
                "position": Vec2(10.0, 20.0),
            },
        ),
    ],
    connections: [
        (
            signal: "ready",
            from: ".",
            to: ".",
            method: "on_ready",
        ),
    ],
)"#;

const LAMP: &str = r#"(
    format: 1,
    uid: "uid://lamp",
    nodes: [
        (
            name: "Lamp",
            class: "Node2D",
        ),
    ],
)"#;

/// A game whose levels are named from its scene folder.
fn scene_folder_game() -> PathBuf {
    let dir = temp("scene-folder");
    write(&dir, "game.eproject", PROJECT);
    write(&dir, "scenes/main.escene", MAIN);
    write(&dir, "scenes/levels/1.escene", LEVEL);
    write(&dir, "scenes/pieces/lamp.escene", LAMP);
    write(
        &dir,
        "scenes/court.etileset",
        "(tiles: [(symbol: '#', name: \"wall\")])\n",
    );
    write(
        &dir,
        "scenes/logic/level.luau",
        "export = { par = 3 }\n\nfunction on_ready(self) end\n",
    );
    write(
        &dir,
        "scenes/uid_registry.ron",
        "(\n    assets: {\n        \"pieces/lamp.escene\": \"uid://lamp\",\n    },\n)",
    );
    dir
}

#[test]
fn a_scene_folder_with_its_own_registry_names_files_from_there() {
    let dir = scene_folder_game();
    assert_eq!(lines(&dir), Vec::<String>::new());
    // Read only: the registry is as it was.
    assert!(
        !std::fs::read_to_string(dir.join("scenes/uid_registry.ron"))
            .unwrap()
            .contains("uid://level")
    );
}

#[test]
fn a_scene_folder_with_its_own_registry_still_finds_what_is_missing() {
    let dir = scene_folder_game();
    write(
        &dir,
        "scenes/levels/2.escene",
        &LEVEL
            .replace("uid://level", "uid://level2")
            .replace("court.etileset", "cuort.etileset")
            .replace("pieces/lamp.escene", "pieces/lump.escene")
            .replace("logic/level.luau", "logic/levle.luau"),
    );
    assert_eq!(
        lines(&dir),
        [
            "scenes/levels/2.escene:6: `Level`: no script `logic/levle.luau` (did you mean \
             `logic/level.luau`?)",
            "scenes/levels/2.escene:15: `Board`: `tile_set` names `cuort.etileset`, which is \
             not there (did you mean `court.etileset`?)",
            "scenes/levels/2.escene:19: `Lamp` instances `pieces/lump.escene`, which is not there \
             (did you mean `pieces/lamp.escene`?)",
        ]
    );
}

#[test]
fn without_its_own_registry_a_scene_folder_names_files_from_the_project() {
    // A project game's scenes name files from the game folder: the
    // player reads them so, and `pieces/lamp.escene` is not there.
    let dir = scene_folder_game();
    std::fs::remove_file(dir.join("scenes/uid_registry.ron")).unwrap();
    let found = lines(&dir);
    assert!(
        found.contains(
            &"scenes/levels/1.escene:19: `Lamp` instances `pieces/lamp.escene`, which is not \
              there (did you mean `scenes/pieces/lamp.escene`?)"
                .to_string()
        ),
        "{found:#?}"
    );
}

/// A piece whose class the game's Rust code makes.
const PIECE: &str = r#"(
    format: 1,
    uid: "uid://piece",
    nodes: [
        (
            name: "Piece",
            class: "Piece",
        ),
    ],
)"#;

#[test]
fn a_class_of_the_games_rust_code_is_told_once_with_how_to_check_it() {
    let dir = temp("rust-classes");
    write(&dir, "game.eproject", PROJECT);
    write(&dir, "scenes/main.escene", MAIN);
    write(&dir, "scenes/piece.escene", PIECE);
    write(
        &dir,
        "scenes/board.escene",
        r#"(
    format: 1,
    uid: "uid://board",
    nodes: [
        (
            name: "Board",
            class: "Node2D",
        ),
        (
            name: "Piece",
            parent: ".",
            instance: "scenes/piece.escene",
        ),
    ],
)"#,
    );
    // The instance does not tell it again: the piece's scene does.
    let found = lines(&dir);
    assert_eq!(
        found,
        ["scenes/piece.escene:6: `Piece`: no node class `Piece`"]
    );
    assert!(check(&dir, ClassDB::new()).unwrap().notes.is_empty());
    // A game folder that is a Rust crate gets a note on how to check
    // it with its own classes.
    write(&dir, "Cargo.toml", "[package]\nname = \"test\"\n");
    let report = check(&dir, ClassDB::new()).unwrap();
    assert_eq!(report.problems.len(), 1);
    assert_eq!(report.notes.len(), 1);
    assert!(
        report.notes[0]
            .starts_with("`Piece` is not built in, and this game folder is a Rust crate"),
        "{}",
        report.notes[0]
    );
    assert!(report.notes[0].contains("-- check <game folder>"));
}

#[test]
fn the_note_names_the_command_that_checks_with_the_games_own_editor() {
    let dir = temp("edit-command");
    write(&dir, "game.eproject", PROJECT);
    write(&dir, "scenes/main.escene", MAIN);
    write(&dir, "scenes/piece.escene", PIECE);
    let note = |dir: &Path| {
        let report = check(dir, ClassDB::new()).unwrap();
        assert_eq!(report.notes.len(), 1, "{:?}", report.notes);
        report.notes[0].clone()
    };
    // An editor example cargo finds by itself is named `edit`.
    write(&dir, "examples/edit.rs", "fn main() {}\n");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"test\"\nversion.workspace = true\n\n[dependencies]\nname = \"not this\"\n",
    );
    let folder = dir.display();
    assert!(
        note(&dir).ends_with(&format!(
            "`cargo run -p test --example edit -- check {folder}`"
        )),
        "{}",
        note(&dir)
    );
    // One named in the manifest, as each game names its own (`make edit`
    // runs <game>-edit), by that name.
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"test\"\n\n[[example]]\nname = \"other\"\npath = \"examples/other.rs\"\n\n\
         [[example]]\nname = \"test-edit\" # the editor\npath = \"examples/edit.rs\"\n",
    );
    assert!(
        note(&dir).ends_with(&format!(
            "`cargo run -p test --example test-edit -- check {folder}`"
        )),
        "{}",
        note(&dir)
    );
}

#[test]
fn the_main_scene_names_files_from_the_game_folder_as_the_player_reads_it() {
    // In the scene folder with its own registry, but the player opens it.
    let dir = scene_folder_game();
    write(
        &dir,
        "scenes/main.escene",
        r#"(
    format: 1,
    uid: "uid://main",
    nodes: [
        (
            name: "Main",
            class: "Node2D",
        ),
        (
            name: "Lamp",
            parent: ".",
            instance: "pieces/lamp.escene",
        ),
    ],
)"#,
    );
    assert_eq!(
        lines(&dir),
        [
            "scenes/main.escene:10: `Lamp` instances `pieces/lamp.escene`, which is not there \
          (did you mean `scenes/pieces/lamp.escene`?)"
        ]
    );
}

#[test]
fn an_export_folder_is_not_read_as_the_game() {
    let dir = temp("export");
    write(&dir, "game.eproject", PROJECT);
    write(&dir, "scenes/main.escene", MAIN);
    // What File > Export leaves: copies of the game's scenes, same uids.
    write(&dir, "export/web/scenes/main.escene", MAIN);
    write(&dir, "export/desktop/test/scenes/main.escene", MAIN);
    assert_eq!(lines(&dir), Vec::<String>::new());
    // A folder named `export` deeper in the game is still the game's.
    write(&dir, "levels/export/copy.escene", MAIN);
    let found = lines(&dir);
    assert!(
        found
            .iter()
            .any(|l| l.contains("levels/export/copy.escene")),
        "{found:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// One node entry of a scene: `props` as `"key": Value,` lines.
fn node(name: &str, class: &str, parent: &str, extra: &str, props: &str) -> String {
    format!(
        "        (\n            name: \"{name}\",\n            class: \"{class}\",\n            \
         parent: \"{parent}\",{extra}\n            properties: {{{props}}},\n        ),\n"
    )
}

fn tween(name: &str, parent: &str, target: Option<&str>, property: &str) -> String {
    let target = target
        .map(|t| format!("\n                \"target\": String(\"{t}\"),"))
        .unwrap_or_default();
    let props =
        format!("{target}\n                \"property\": String(\"{property}\"),\n            ");
    node(name, "Tween", parent, "", &props)
}

fn scene(nodes: &[String]) -> String {
    format!(
        "(\n    format: 1,\n    uid: \"uid://main\",\n    nodes: [\n        (\n            \
         name: \"Main\",\n            class: \"Node2D\",\n        ),\n{}    ],\n)",
        nodes.concat()
    )
}

/// A game whose scene sets up tweens, each `(name, problem)`: `None`
/// for one that is right.
fn tween_game(what: &str, nodes: &[String]) -> PathBuf {
    let dir = temp(what);
    write(&dir, "game.eproject", PROJECT);
    write(
        &dir,
        "shaders/glow.eshader",
        "uniform float strength = 0.5;\nuniform int steps = 3;\n\
         vec4 fragment() { return pick(UV) * strength; }\n",
    );
    write(
        &dir,
        "logic/mover.luau",
        "export = { speed = 2, label = \"a\", pace = 1.5 }\n",
    );
    write(&dir, "scenes/main.escene", &scene(nodes));
    dir
}

#[test]
fn check_reads_what_a_tween_moves() {
    let lamp = r#"
                "material": String("dissolve"),
            "#;
    let glow = r#"
                "material": String("shaders/glow.eshader"),
            "#;
    let nodes = [
        node("Lamp", "Sprite", ".", "", lamp),
        tween("Fade", "Lamp", None, "modulate"),
        tween("Fadee", "Lamp", Some(".."), "modulte"),
        tween("Flip", "Lamp", None, "flip_h"),
        tween("Burn", "Lamp", None, "material_params/progress"),
        tween("Burnt", "Lamp", None, "material_params/progres"),
        node("Sky", "Node2D", ".", "", ""),
        tween("Lost", "Sky", Some("../Lamp"), "position"),
        tween("Rooted", "Sky", Some("Lamp"), "position"),
        tween("Plain", "Sky", None, "material_params/progress"),
        node("Frames", "AnimatedSprite", ".", "", ""),
        tween("Count", "Frames", None, "frame"),
        node("Glow", "Sprite", ".", "", glow),
        tween("Steps", "Glow", None, "material_params/steps"),
        tween("Shine", "Glow", None, "material_params/strength"),
        node("Bare", "Sprite", ".", "", ""),
        tween("Melt", "Bare", None, "material_params/progress"),
        node(
            "Mover",
            "Node2D",
            ".",
            "\n            script: \"logic/mover.luau\",",
            "",
        ),
        tween("Speed", "Mover", None, "speed"),
        tween("Pace", "Mover", None, "pace"),
        tween("Name", "Mover", None, "label"),
        tween("Typo", "Mover", None, "sped"),
        // Above the scene: its parent where it is placed.
        tween("Out", ".", Some("../.."), "position"),
        tween("Up", ".", None, "position"),
        // Its own script may set what it moves before it starts.
        node(
            "Scripted",
            "Tween",
            ".",
            "\n            script: \"logic/mover.luau\",",
            "\n                \"property\": String(\"nope\"),\n            ",
        ),
        // Set from a script at run time: nothing in the file.
        node("Later", "Tween", "Sky", "", ""),
    ];
    let dir = tween_game("tween", &nodes);
    let kinds = "a tween moves a number, a Vec2 or a colour";
    let starts = "the path starts at the tween, `..` is its parent";
    assert_eq!(
        lines(&dir),
        [
            "scenes/main.escene:31: `Fadee` (Tween) moves `modulte`: `Lamp` (Sprite) has no \
             property `modulte` (did you mean `modulate`?)"
                .to_string(),
            format!(
                "scenes/main.escene:39: `Flip` (Tween) moves `flip_h`: `Lamp` (Sprite)'s \
                 `flip_h` is a bool; {kinds}"
            ),
            "scenes/main.escene:55: `Burnt` (Tween) moves `material_params/progres`: dissolve \
             has no parameter `progres` (it has: progress, edge_color, edge_width, grain) (did \
             you mean `progress`?)"
                .to_string(),
            format!(
                "scenes/main.escene:69: `Lost` (Tween): no node at `../Lamp`; {starts} (did you \
                 mean `../../Lamp`?)"
            ),
            format!(
                "scenes/main.escene:78: `Rooted` (Tween): no node at `Lamp`; {starts} (did you \
                 mean `../../Lamp`?)"
            ),
            "scenes/main.escene:87: `Plain` (Tween) moves `material_params/progress`: `Sky` \
             (Node2D) takes no material"
                .to_string(),
            "scenes/main.escene:101: `Count` (Tween) moves `frame`: `Frames` (AnimatedSprite)'s \
             `frame` is an integer, and a tween writes numbers with a fraction, which it does \
             not take"
                .to_string(),
            "scenes/main.escene:117: `Steps` (Tween) moves `material_params/steps`: \
             shaders/glow.eshader's `steps` is int; a tween moves a float, a vec2 or a colour \
             (vec3, vec4)"
                .to_string(),
            "scenes/main.escene:139: `Melt` (Tween) moves `material_params/progress`: `Bare` has \
             no material: give it one in `material`"
                .to_string(),
            format!(
                "scenes/main.escene:170: `Name` (Tween) moves `label`: `Mover`'s `label` \
                 (exported by logic/mover.luau) is a string; {kinds}"
            ),
            "scenes/main.escene:178: `Typo` (Tween) moves `sped`: `Mover` (Node2D) has no \
             property `sped`, and logic/mover.luau exports none (did you mean `speed`?)"
                .to_string(),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn right_tweens_leave_nothing_to_tell() {
    // Inside an instance, its own scene is checked on its own.
    let lamp_scene = r#"(
    format: 1,
    uid: "uid://lamp",
    nodes: [
        (
            name: "Lamp",
            class: "Sprite",
        ),
        (
            name: "Flame",
            class: "Light2D",
            parent: ".",
        ),
    ],
)"#;
    let nodes = [
        node("Sky", "Node2D", ".", "", ""),
        tween("Drift", "Sky", None, "position"),
        tween("Spin", "Sky", Some("./.."), "rotation"),
        tween("Root", "Sky", Some("../.."), "scale"),
        node(
            "Lamp",
            ".",
            ".",
            "\n            instance: \"pieces/lamp.escene\",",
            "",
        )
        .replace("            class: \".\",\n", ""),
        tween("Tint", ".", Some("../Lamp"), "modulate"),
        tween("Glow", ".", Some("../Lamp/Flame"), "radius"),
        tween("Hidden", ".", Some("../Lamp/Wick"), "nothing"),
    ];
    let dir = tween_game("tween-right", &nodes);
    write(&dir, "pieces/lamp.escene", lamp_scene);
    assert_eq!(lines(&dir), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn check_tells_a_shader_range_written_wrong() {
    let dir = temp("shader-range");
    write(&dir, "game.eproject", PROJECT);
    write(&dir, "scenes/main.escene", MAIN);
    write(
        &dir,
        "shaders/glow.eshader",
        "uniform float strength = 0.5; // [0 2] how bright\n\
         uniform float speed = 1.0; // [0, 4] how fast\n\
         uniform bool on; // [0, 1] lit\n\
         vec4 fragment() { return pick(UV) * strength; }\n",
    );
    assert_eq!(
        lines(&dir),
        [
            "shaders/glow.eshader:1: `[0 2]` is not a range: write `[min, max]` at the start \
             of the comment, for example `[0, 1]`",
            "shaders/glow.eshader:3: `on` is a bool: a range does nothing for it",
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
