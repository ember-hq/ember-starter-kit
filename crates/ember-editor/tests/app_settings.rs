//! E6 (ADR-076) in the editor window, headless: File > Project
//! Settings… edits `game.eproject` and the action map, comments kept;
//! a key and a gamepad button bound by pressing them; bad values
//! refused with a note; Escape stops listening, then closes.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, MenuBar, SettingsPage, SettingsPanel, build_app_tree, panel};
use ember_input::{ActionMap, GamepadButton, Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"// The test game.
(
    format: 1,
    name: "Tester",
    slug: "tester",
    version: "0.1.0",
    window: (
        width: 960,
        height: 540,
        virtual_resolution: Some((320, 180)),
    ),
    main_scene: "main.escene",
    actions: Some("actions.ron"),
)
"#;

const ACTIONS: &str = r#"// Inputs.
(
    actions: [
        // Walking.
        (name: "left", keys: [Left]),
    ],
)
"#;

fn editor() -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-settings-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("actions.ron"), ACTIONS).unwrap();
    let scene = r#"(format: 1, uid: "uid://main", nodes: [(name: "Main", class: "Node2D")])"#;
    std::fs::write(dir.join("main.escene"), scene).unwrap();
    std::fs::write(dir.join("other.escene"), scene.replace("main", "other")).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc)
        .with_action_map(Some(ActionMap::from_ron(ACTIONS).unwrap()))
        .with_project(dir.clone(), "Tester".into());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    settle(&mut e);
    (e, dir)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        step(e, Input::default());
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn settings(e: &Editor) -> SettingsPanel {
    panel::<SettingsPanel>(&e.tree).unwrap().clone()
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    assert!(r.w > 0.0, "laid out");
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    settle(e);
}

fn press(e: &mut Editor, input: Input) {
    step(e, input);
    settle(e);
}

fn key(k: Key) -> Input {
    Input {
        keys_pressed: vec![k],
        keys_down: vec![k],
        ..Input::default()
    }
}

fn set(e: &mut Editor, id: NodeId, text: &str) {
    e.tree.get_as_mut::<TextInput>(id).unwrap().set_text(text);
}

fn open_settings(e: &mut Editor) {
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let file = m.menus.iter().find(|m| m.title == "File").unwrap().clone();
    click(e, file.button);
    let item = file
        .items
        .iter()
        .map(|(b, _)| *b)
        .find(|&b| e.tree.get_as::<Button>(b).unwrap().text == "Project Settings…")
        .unwrap();
    click(e, item);
    assert!(settings(e).is_open(&e.tree));
}

#[test]
fn general_settings_save_in_place() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let f = settings(&e).fields;
    let text = |e: &Editor, id| e.tree.get_as::<TextInput>(id).unwrap().text().to_string();
    assert_eq!(text(&e, f.name), "Tester");
    assert_eq!(text(&e, f.canvas_w), "320");

    // A missing scene is refused, with a note.
    set(&mut e, f.main_scene, "nope.escene");
    let save = settings(&e).save;
    click(&mut e, save);
    assert!(settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.as_ref().unwrap().note.contains("no scene"));

    set(&mut e, f.main_scene, "other.escene");
    set(&mut e, f.name, "Tester II");
    set(&mut e, f.canvas_w, "");
    set(&mut e, f.canvas_h, "");
    set(&mut e, f.width, "1280");
    click(&mut e, f.resizable);
    click(&mut e, save);
    assert!(!settings(&e).is_open(&e.tree), "{:?}", app(&e).settings);
    let written = std::fs::read_to_string(dir.join("game.eproject")).unwrap();
    assert!(written.starts_with("// The test game.\n(\n"));
    assert!(written.contains("    name: \"Tester II\",\n"));
    assert!(written.contains("        width: 1280,\n"));
    assert!(written.contains("        virtual_resolution: None,\n"));
    assert!(written.contains("        resizable: false,\n"), "{written}");
    assert!(written.contains("    main_scene: \"other.escene\",\n"));
    // The preview frames the new size; the actions file is untouched.
    assert_eq!(app(&e).viewport, Some(Vec2::new(1280.0, 540.0)));
    assert_eq!(
        std::fs::read_to_string(dir.join("actions.ron")).unwrap(),
        ACTIONS
    );
}

#[test]
fn the_input_map_binds_by_pressing() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let tab = settings(&e).input_tab;
    click(&mut e, tab);
    assert_eq!(settings(&e).page, SettingsPage::Input);
    assert_eq!(settings(&e).rows.len(), 1);

    // "+ Key", then A.
    let row = settings(&e).rows[0];
    click(&mut e, row.key);
    press(&mut e, key(Key::A));
    // "+ Pad", then the D-pad.
    let row = settings(&e).rows[0];
    click(&mut e, row.pad);
    press(
        &mut e,
        Input {
            gamepad_pressed: vec![GamepadButton::DPadLeft],
            ..Input::default()
        },
    );
    // A new action listens for its key at once.
    let s = settings(&e);
    set(&mut e, s.new_action, "jump");
    click(&mut e, s.add_action);
    assert_eq!(
        app(&e).settings.as_ref().unwrap().listening.map(|l| l.0),
        Some(1)
    );
    press(&mut e, key(Key::Space));
    // A bad name is refused.
    let s = settings(&e);
    set(&mut e, s.new_action, "two words");
    click(&mut e, s.add_action);
    assert!(
        app(&e)
            .settings
            .as_ref()
            .unwrap()
            .note
            .contains("no spaces")
    );
    let save = settings(&e).save;
    click(&mut e, save);
    assert!(!settings(&e).is_open(&e.tree));
    assert_eq!(
        std::fs::read_to_string(dir.join("actions.ron")).unwrap(),
        "// Inputs.\n(\n    actions: [\n        // Walking.\n        (name: \"left\", keys: [Left, A], gamepad: [DPadLeft]),\n        (name: \"jump\", keys: [Space]),\n    ],\n)\n"
    );
    let map = app(&e).action_map.clone().unwrap();
    assert_eq!(map.actions.len(), 2, "Play uses the new map");
    assert_eq!(
        std::fs::read_to_string(dir.join("game.eproject")).unwrap(),
        PROJECT,
        "no general change: same bytes"
    );

    // Escape stops listening first, then closes without saving.
    open_settings(&mut e);
    let tab = settings(&e).input_tab;
    click(&mut e, tab);
    let row = settings(&e).rows[1];
    click(&mut e, row.key);
    press(&mut e, key(Key::Escape));
    assert!(settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.as_ref().unwrap().listening.is_none());
    let row = settings(&e).rows[1];
    click(&mut e, row.remove);
    press(&mut e, key(Key::Escape));
    assert!(!settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.is_none());
    assert!(
        std::fs::read_to_string(dir.join("actions.ron"))
            .unwrap()
            .contains("jump"),
        "cancelled: nothing written"
    );
}
