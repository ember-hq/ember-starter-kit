//! E5 (ADR-075) in the editor window, headless: a script opened from
//! the inspector and the Project tab, typed into with auto-indent, its
//! compile error shown on its line, saved with Ctrl+S, find, a change
//! made outside taken in, tabs, and the guard on unsaved scripts.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{
    Action, EditorApp, EditorCommand, Inspector, ScriptPanel, build_app_tree, panel,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Door", class: "Area2D", parent: ".", script: "scripts/door.luau"),
    ],
)"#;

const DOOR: &str = "export = { speed = 2 }\n\nfunction ready(self)\nend\n";

fn editor() -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-script-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(dir.join("scripts/door.luau"), DOOR).unwrap();
    std::fs::write(dir.join("scripts/util.luau"), "local M = {}\nreturn M\n").unwrap();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc);
    app.scene_root = Some(dir.clone());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    (e, dir)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        idle(e);
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn view(e: &Editor) -> ScriptPanel {
    panel::<ScriptPanel>(&e.tree).unwrap().clone()
}

fn code(e: &Editor) -> &TextEdit {
    let id = view(e).editor;
    e.tree.get_as::<TextEdit>(id).unwrap()
}

fn command(e: &mut Editor, c: EditorCommand) {
    app_mut(e).request(c);
    settle(e);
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

fn keys(e: &mut Editor, down: &[Key], pressed: &[Key]) {
    let mut keys_down = down.to_vec();
    keys_down.extend_from_slice(pressed);
    step(
        e,
        Input {
            keys_down,
            keys_pressed: pressed.to_vec(),
            ..Input::default()
        },
    );
    settle(e);
}

fn type_text(e: &mut Editor, text: &str) {
    step(
        e,
        Input {
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
    settle(e);
}

#[test]
fn edit_check_save_and_find() {
    let (mut e, dir) = editor();
    // The inspector's Open on a scripted node.
    let root = e.tree.root().unwrap();
    {
        let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
        let door = app.doc.find("Door").unwrap();
        app.select(Some(door));
    }
    settle(&mut e);
    let open = panel::<Inspector>(&e.tree)
        .unwrap()
        .action_button(&Action::Open)
        .unwrap();
    click(&mut e, open);
    assert!(app(&e).script_view);
    assert!(view(&e).is_open(&e.tree));
    assert_eq!(code(&e).text(), DOOR);
    assert_eq!(
        view(&e).shown.files,
        [("scripts/door.luau".to_string(), false)]
    );

    // Typed at the end of `function ready(self)`: Enter indents.
    let editor = view(&e).editor;
    e.tree
        .get_as_mut::<TextEdit>(editor)
        .unwrap()
        .set_caret(2, 99);
    keys(&mut e, &[], &[Key::Enter]);
    type_text(&mut e, "print(");
    assert!(
        code(&e)
            .text()
            .contains("function ready(self)\n  print(\nend")
    );
    assert!(app(&e).scripts[0].is_dirty());
    assert!(view(&e).shown.files[0].1, "the tab says unsaved");
    // The compile error is on its line.
    assert!(!app(&e).script_error.is_empty(), "an open call is an error");
    assert!(!code(&e).errors.is_empty());
    // Typing into the code does not reach the editor's shortcuts.
    type_text(&mut e, "1)");
    assert!(app(&e).script_error.is_empty(), "{}", app(&e).script_error);
    assert!(code(&e).errors.is_empty());

    // Ctrl+S writes the script, not the scene.
    keys(&mut e, &[Key::LeftControl], &[Key::S]);
    let saved = std::fs::read_to_string(dir.join("scripts/door.luau")).unwrap();
    assert!(saved.contains("  print(1)"));
    assert!(!app(&e).scripts[0].is_dirty());
    // Ctrl+Z undoes the typing in the code.
    keys(&mut e, &[Key::LeftControl], &[Key::Z]);
    assert!(!code(&e).text().contains("print(1)"));

    // Find.
    command(&mut e, EditorCommand::FindInScript("speed".into()));
    assert_eq!(code(&e).caret(), (0, 16), "after the match");

    // Back to the scene: the preview is in front again.
    command(&mut e, EditorCommand::ViewScene);
    assert!(!view(&e).is_open(&e.tree));
    command(&mut e, EditorCommand::ViewScript);
    assert!(view(&e).is_open(&e.tree));
}

#[test]
fn tabs_outside_changes_and_unsaved_guard() {
    let (mut e, dir) = editor();
    command(
        &mut e,
        EditorCommand::OpenScriptFile("scripts/door.luau".into()),
    );
    command(
        &mut e,
        EditorCommand::OpenScriptFile("scripts/util.luau".into()),
    );
    assert_eq!(view(&e).tabs.len(), 2);
    assert_eq!(app(&e).script_current, 1);
    assert!(code(&e).text().starts_with("local M"));
    // A tab click shows the other file.
    let first = view(&e).tabs[0].0;
    click(&mut e, first);
    assert_eq!(code(&e).text(), DOOR);

    // Changed outside while unchanged here: taken in.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("scripts/door.luau"), "export = { speed = 5 }\n").unwrap();
    for _ in 0..70 {
        idle(&mut e);
    }
    assert_eq!(code(&e).text(), "export = { speed = 5 }\n");
    assert!(app(&e).status.contains("reloaded"), "{}", app(&e).status);

    // Unsaved: × asks once, then closes.
    type_text(&mut e, "x");
    let close = view(&e).tabs[0].1;
    click(&mut e, close);
    assert_eq!(view(&e).tabs.len(), 2, "kept: {}", app(&e).status);
    let close = view(&e).tabs[0].1;
    click(&mut e, close);
    assert_eq!(view(&e).tabs.len(), 1);
    assert!(code(&e).text().starts_with("local M"));
    assert_eq!(
        std::fs::read_to_string(dir.join("scripts/door.luau")).unwrap(),
        "export = { speed = 5 }\n",
        "closing without saving leaves the file"
    );
}
