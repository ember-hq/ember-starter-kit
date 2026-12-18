//! Lossless documents: a `Document` saves back what it opened,
//! ext resources, connections and unknown properties included.

mod nodes;

use ember_editor::Document;
use nodes::{Hit, Player};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const FIXTURE: &str = "assets/test_fixtures/player.escene";

/// Every engine `.escene` (under `crates/` and `assets/`) and the test
/// that round-trips it. A new scene needs a byte-for-byte test and a line
/// here. Game scenes are covered by their game: see
/// `every_game_with_scenes_has_an_editor_test`.
const COVERED: &[(&str, &str)] = &[
    (FIXTURE, "crates/ember-editor/tests/lossless.rs"),
    (
        "crates/ember-editor/tests/fixtures/brush/board.escene",
        "crates/ember-editor/tests/tile_brush.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/cycle/a.escene",
        "crates/ember-editor/tests/instances.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/cycle/b.escene",
        "crates/ember-editor/tests/instances.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/instances/levels/yard.escene",
        "crates/ember-editor/tests/instances.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/instances/pieces/crate.escene",
        "crates/ember-editor/tests/instances.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/transforms/group.escene",
        "crates/ember-editor/tests/transforms.rs",
    ),
    (
        "crates/ember-player/demo/scenes/main.escene",
        "crates/ember-editor/tests/lossless.rs",
    ),
    (
        "crates/ember-player/webcheck/scenes/main.escene",
        "crates/ember-editor/tests/lossless.rs",
    ),
    (
        "crates/ember-editor/tests/fixtures/scripts/scripted.escene",
        "crates/ember-editor/tests/lossless.rs",
    ),
    (
        "crates/ember-editor/templates/empty/scenes/main.escene",
        "crates/ember-editor/tests/start.rs",
    ),
    (
        "crates/ember-editor/templates/platformer/scenes/main.escene",
        "crates/ember-editor/tests/start.rs",
    ),
];

fn scenes_under(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(
                name.as_ref(),
                "target" | ".git" | ".claude" | "node_modules"
            ) {
                scenes_under(&path, root, out);
            }
        } else if name.ends_with(".escene") {
            let rel = path.strip_prefix(root).unwrap();
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The player's demo (built-in classes only, ADR-067) opens and saves
/// byte for byte, so it stays editable.
#[test]
fn the_player_demo_saves_unchanged() {
    let demo = repo().join("crates/ember-player/demo");
    let dir = std::env::temp_dir().join(format!("ember-demo-{}", std::process::id()));
    for rel in [
        "scenes/main.escene",
        "tiles/ember.etileset",
        "sprites/spark.esprites",
    ] {
        std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
        std::fs::copy(demo.join(rel), dir.join(rel)).unwrap();
    }
    let path = dir.join("scenes/main.escene");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut doc = Document::open(&path, ember_scene::builtin_classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The web check's game (`make web-check`): its v0.4 nodes (a light
/// with shadows, materials, a `ScreenEffect`) open and save byte for byte.
#[test]
fn the_web_check_game_saves_unchanged() {
    let game = repo().join("crates/ember-player/webcheck");
    let dir = std::env::temp_dir().join(format!("ember-webcheck-{}", std::process::id()));
    for rel in [
        "scenes/main.escene",
        "tiles/walls.etileset",
        "shaders/tint.eshader",
        "art/flame.png",
    ] {
        std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
        std::fs::copy(game.join(rel), dir.join(rel)).unwrap();
    }
    let path = dir.join("scenes/main.escene");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut doc = Document::open(&path, ember_scene::builtin_classes()).unwrap();
    doc.save().unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(saved, text);
}

/// A scripted node (ADR-068) keeps its `script:` and its exported
/// fields (`height`, `speed`, which `Shape2D` does not have) through an
/// open and a save, and through an edit of a real property.
#[test]
fn a_scripted_node_keeps_its_script_and_exports() {
    let source = repo().join("crates/ember-editor/tests/fixtures/scripts/scripted.escene");
    let dir = std::env::temp_dir().join(format!("ember-scripted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("scripted.escene");
    std::fs::copy(&source, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let mut doc = Document::open(&path, ember_scene::builtin_classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

    let bob = doc.find("Bob").unwrap();
    doc.set_property_text(bob, "position", "50, 20").unwrap();
    doc.save().unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        saved,
        text.replace("Vec2(40.0, 20.0)", "Vec2(50.0, 20.0)"),
        "only the edited value moved"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_engine_escene_has_a_round_trip_test() {
    let root = repo().canonicalize().unwrap();
    let mut found = Vec::new();
    for dir in ["crates", "assets"] {
        scenes_under(&root.join(dir), &root, &mut found);
    }
    found.sort();
    let mut covered: Vec<_> = COVERED.iter().map(|(s, _)| s.to_string()).collect();
    covered.sort();
    assert_eq!(found, covered, "add a round-trip test for each new scene");
}

/// A game's scenes are its own to round-trip, with its own `ClassDB`:
/// any game folder holding an `.escene` has a `tests/editor.rs` that
/// opens and saves each one unchanged. A project folder has no crate to
/// hold one: `afterglow_files.rs` opens and saves its files.
#[test]
fn every_game_with_scenes_has_an_editor_test() {
    let root = repo().canonicalize().unwrap();
    let Ok(games) = std::fs::read_dir(root.join("games")) else {
        return;
    };
    for game in games.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let mut found = Vec::new();
        scenes_under(&game, &root, &mut found);
        if game.join("game.eproject").is_file() && !game.join("Cargo.toml").is_file() {
            continue;
        }
        if !found.is_empty() {
            assert!(
                game.join("tests/editor.rs").is_file(),
                "{} has scenes but no tests/editor.rs",
                game.display()
            );
        }
    }
}

fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ember-lossless-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("player.escene");
    std::fs::copy(repo().join(FIXTURE), &path).unwrap();
    path
}

#[test]
fn opening_and_saving_the_fixture_changes_no_byte() {
    let path = scratch("bytes");
    let before = std::fs::read(&path).unwrap();
    let mut doc = Document::open(&path, nodes::classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn an_edit_keeps_ext_resources_connections_and_unknown_properties() {
    let path = scratch("edit");
    let mut doc = Document::open(&path, nodes::classes()).unwrap();
    let sprite = doc.find("Sprite").unwrap();
    doc.set_property_text(sprite, "size", "64, 64").unwrap();
    doc.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for kept in [
        r#"uid: "uid://sprite_player_a3b1c""#,
        r#"path: "sprites/player.png""#,
        r#"method: "on_hit""#,
        r#""mystery": Bool(true)"#,
        r#""speed": Int(5)"#,
        "Vec2(64.0, 64.0)",
    ] {
        assert!(text.contains(kept), "`{kept}` missing from\n{text}");
    }
    // Defaults the file left out stay out.
    assert!(!text.contains("texture"), "{text}");
}

#[test]
fn an_edited_value_is_written_as_the_node_holds_it() {
    let path = scratch("retype");
    let mut doc = Document::open(&path, nodes::classes()).unwrap();
    doc.set_property_text(doc.root(), "speed", "7").unwrap();
    doc.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(r#""speed": Float(7.0)"#), "{text}");
    assert!(!text.contains("Int(5)"), "{text}");
}

#[test]
fn the_fixture_connection_is_wired_in_the_document() {
    let doc = Document::open(scratch("wired"), nodes::classes()).unwrap();
    assert_eq!(doc.tree().signals().len(), 1);
    // The receiver itself, as the wired handler calls it.
    let mut p = Player::default();
    p.on_hit(&Hit);
    assert_eq!(p.hits, 1);
}

/// A scene written by a script (Afterglow's `make_courses.py`) says
/// `visible` and `z` as properties and ends with a line break: it saves
/// back as it was, and an edit lands in the property, not in a second
/// header field (E2, ADR-072).
#[test]
fn visible_and_z_written_as_properties_stay_properties() {
    let text = r#"(
    format: 1,
    uid: "uid://props",
    nodes: [
        (
            name: "Ghost",
            class: "Sprite",
            properties: {
                "visible": Bool(false),
                "z": Float(-10.0),
            },
        ),
    ],
)
"#;
    let path = scratch("props-visible").with_file_name("ghost.escene");
    std::fs::write(&path, text).unwrap();
    let mut doc = Document::open(&path, ember_scene::builtin_classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

    let root = doc.root();
    doc.set_property(root, "visible", &ember_core::Variant::Bool(true))
        .unwrap();
    doc.set_property(root, "z", &ember_core::Variant::Float(2.0))
        .unwrap();
    doc.save().unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("\"visible\": Bool(true)"), "{saved}");
    assert!(saved.contains("\"z\": Float(2.0)"), "{saved}");
    assert!(
        !saved.contains("visible: ") && !saved.contains(" z: "),
        "{saved}"
    );
    assert!(saved.ends_with(")\n"));
    let again = Document::open(&path, ember_scene::builtin_classes()).unwrap();
    let node = again.tree().get(again.root()).unwrap();
    assert!(node.visible());
    assert_eq!(node.z(), 2.0);
}
