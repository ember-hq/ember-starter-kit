//! E7 (ADR-077) in the editor window, headless: Play runs scripts; what
//! they print and their errors fill the Output panel, cleared on each
//! run; F5 plays the game's main scene, F6 the open one; Play runs the
//! script view's unsaved text.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorCommand, OutputPanel, build_app_tree, panel};
use ember_editor::play::OutputLine;
use ember_input::{Input, InputSink, Key};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(
    format: 1,
    name: "Scripted",
    slug: "scripted",
    window: (width: 320, height: 180),
    main_scene: "main.escene",
)"#;

fn scene(name: &str, script: &str) -> String {
    format!(
        r#"(format: 1, uid: "uid://{name}", nodes: [(name: "Root", class: "Node2D", script: "{script}")])"#
    )
}

fn editor() -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-play-scripts-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), scene("main", "scripts/main.luau")).unwrap();
    std::fs::write(
        dir.join("level.escene"),
        scene("level", "scripts/level.luau"),
    )
    .unwrap();
    std::fs::write(
        dir.join("scripts/main.luau"),
        "function ready(self)\n  print('main ready', 1)\nend\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("scripts/level.luau"),
        "function ready(self)\n  print('level ready')\nend\n\nfunction process(self, dt)\n  error('boom')\nend\n",
    )
    .unwrap();
    // The open scene is the level, not the main scene.
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_project(dir.clone(), "Scripted".into());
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

fn key(e: &mut Editor, k: Key) {
    step(
        e,
        Input {
            keys_pressed: vec![k],
            keys_down: vec![k],
            ..Input::default()
        },
    );
    settle(e);
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn texts(e: &Editor) -> Vec<String> {
    app(e).output.iter().map(|l| l.text().to_string()).collect()
}

#[test]
fn f6_plays_the_open_scene_with_its_script_and_output() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    assert!(app(&e).play_session().is_some(), "{}", app(&e).status);
    assert!(app(&e).play_session().unwrap().runs_scripts());
    let out = app(&e).output.clone();
    assert_eq!(out[0], OutputLine::Print("level ready".into()));
    assert!(
        out.iter()
            .any(|l| matches!(l, OutputLine::Error(m) if m.contains("boom"))),
        "{out:?}"
    );
    // An error opens the panel, which lists the lines.
    assert!(app(&e).show_output);
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert!(o.is_open(&e.tree));
    assert_eq!(o.labels.len(), app(&e).output.len());
    // The script stopped after its error: one error, not one a frame.
    let errors = |e: &Editor| {
        app(e)
            .output
            .iter()
            .filter(|l| matches!(l, OutputLine::Error(_)))
            .count()
    };
    settle(&mut e);
    assert_eq!(errors(&e), 1);
    key(&mut e, Key::F6);
    assert!(app(&e).play_session().is_none());
    assert!(!texts(&e).is_empty(), "the output stays after Stop");
    // Clear, then hide.
    app_mut(&mut e).request(EditorCommand::ClearOutput);
    settle(&mut e);
    assert!(app(&e).output.is_empty());
    app_mut(&mut e).request(EditorCommand::ToggleOutput);
    settle(&mut e);
    assert!(!panel::<OutputPanel>(&e.tree).unwrap().is_open(&e.tree));
}

#[test]
fn f5_plays_the_main_scene_and_unsaved_scripts() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F5);
    assert_eq!(app(&e).playing_scene.as_deref(), Some("main.escene"));
    assert_eq!(texts(&e), ["main ready\t1"]);
    key(&mut e, Key::F5);

    // The script view's unsaved text is what runs; the run clears the
    // output first.
    app_mut(&mut e).request(EditorCommand::OpenScriptFile("scripts/main.luau".into()));
    settle(&mut e);
    {
        let app = app_mut(&mut e);
        app.scripts[0].text = "function ready(self)\n  print('edited')\nend\n".into();
    }
    // Keep the editor's text in step (the view copies it back each frame).
    let editor = panel::<ember_editor::app::ScriptPanel>(&e.tree)
        .unwrap()
        .editor;
    e.tree
        .get_as_mut::<ember_ui::TextEdit>(editor)
        .unwrap()
        .set_text("function ready(self)\n  print('edited')\nend\n");
    app_mut(&mut e).request(EditorCommand::TogglePlay);
    settle(&mut e);
    assert_eq!(texts(&e), ["edited"]);
}

// --- Hot reload (v0.3 U2) ---

fn frames(e: &mut Editor, n: usize) {
    for _ in 0..n {
        step(e, Input::default());
    }
}

/// Enough frames for Play to look at the files again.
const WATCH_FRAMES: usize = 40;

const FIXED: &str = "export = { done = false }\n\
function ready(self)\n  print('level ready')\nend\n\n\
function process(self, dt)\n  if not self.done then\n    print('fixed')\n    self.done = true\n  end\nend\n";

#[test]
fn a_script_fixed_on_disk_reloads_into_the_running_game() {
    let (mut e, dir) = editor();
    key(&mut e, Key::F6);
    assert!(texts(&e).iter().any(|t| t.contains("boom")));
    std::fs::write(dir.join("scripts/level.luau"), FIXED).unwrap();
    frames(&mut e, WATCH_FRAMES);
    let out = texts(&e);
    assert!(app(&e).play_session().is_some(), "still playing");
    assert!(
        out.contains(&"Reloaded scripts/level.luau".to_string()),
        "{out:?}"
    );
    // It had failed, so it starts again from `ready`.
    let after: Vec<_> = out
        .iter()
        .skip_while(|t| !t.starts_with("Reloaded"))
        .cloned()
        .collect();
    assert_eq!(after[1..], ["level ready", "fixed"], "{out:?}");
}

#[test]
fn a_broken_save_keeps_the_game_running_on_the_old_code() {
    let (mut e, dir) = editor();
    std::fs::write(dir.join("scripts/level.luau"), FIXED).unwrap();
    key(&mut e, Key::F6);
    std::fs::write(dir.join("scripts/level.luau"), "function process(self\n").unwrap();
    frames(&mut e, WATCH_FRAMES);
    assert!(app(&e).play_session().is_some());
    let errors: Vec<_> = app(&e)
        .output
        .iter()
        .filter_map(|l| match l {
            OutputLine::Error(m) => Some(m.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("scripts/level.luau:"), "{errors:?}");
    assert!(app(&e).show_output, "the error opens the panel");
}

#[test]
fn the_script_tab_while_playing_saves_into_the_game() {
    let (mut e, dir) = editor();
    key(&mut e, Key::F6);
    // Opening a script while playing shows it; the game holds.
    app_mut(&mut e).request(EditorCommand::OpenScriptFile("scripts/level.luau".into()));
    settle(&mut e);
    assert!(app(&e).play_session().is_some());
    assert!(app(&e).script_view);
    let editor = panel::<ember_editor::app::ScriptPanel>(&e.tree)
        .unwrap()
        .editor;
    e.tree
        .get_as_mut::<ember_ui::TextEdit>(editor)
        .unwrap()
        .set_text(FIXED);
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::S],
            keys_down: vec![Key::LeftSuper, Key::S],
            ..Input::default()
        },
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("scripts/level.luau")).unwrap(),
        FIXED,
        "{}",
        app(&e).status
    );
    assert!(texts(&e).contains(&"Reloaded scripts/level.luau".to_string()));
    // Held: nothing printed until the game runs again.
    settle(&mut e);
    assert!(!texts(&e).contains(&"fixed".to_string()));
    // Escape goes back to the game, it does not stop it.
    key(&mut e, Key::Escape);
    assert!(app(&e).play_session().is_some(), "{}", app(&e).status);
    assert!(texts(&e).contains(&"fixed".to_string()), "{:?}", texts(&e));
    // Escape again stops, as before.
    key(&mut e, Key::Escape);
    assert!(app(&e).play_session().is_none());
}

#[test]
fn a_changed_scene_file_restarts_play_and_keeps_the_output() {
    let (mut e, dir) = editor();
    key(&mut e, Key::F5);
    assert_eq!(texts(&e), ["main ready\t1"]);
    std::fs::write(
        dir.join("main.escene"),
        r#"(format: 1, uid: "uid://main", nodes: [
            (name: "Root", class: "Node2D", script: "scripts/main.luau"),
            (name: "Extra", class: "Node2D", parent: ".", script: "scripts/main.luau"),
        ])"#,
    )
    .unwrap();
    frames(&mut e, WATCH_FRAMES);
    assert!(app(&e).play_session().is_some());
    assert_eq!(
        texts(&e),
        [
            "main ready\t1",
            "main.escene changed: Play restarted",
            "main ready\t1",
            "main ready\t1"
        ]
    );
}

#[test]
fn an_error_in_output_opens_its_script_at_the_line() {
    use ember_editor::app::output::script_place;
    assert_eq!(
        script_place("scripts/a.luau:12: attempt to index nil"),
        Some(("scripts/a.luau".into(), 12))
    );
    assert_eq!(
        script_place("scripts/a.luau: script not found"),
        Some(("scripts/a.luau".into(), 1))
    );
    assert_eq!(script_place("Cannot play: no scene"), None);

    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert_eq!(o.links.len(), 1, "{:?}", texts(&e));
    let (button, path, line) = o.links[0].clone();
    assert_eq!((path.as_str(), line), ("scripts/level.luau", 6));
    let command = o.on_click(button).unwrap();
    app_mut(&mut e).request(command);
    settle(&mut e);
    // While playing: the Script tab over the held game, at the line.
    assert!(app(&e).play_session().is_some());
    assert!(app(&e).script_view);
    assert_eq!(app(&e).scripts[0].path, "scripts/level.luau");
    let editor = panel::<ember_editor::app::ScriptPanel>(&e.tree)
        .unwrap()
        .editor;
    let caret = e.tree.get_as::<ember_ui::TextEdit>(editor).unwrap().caret();
    assert_eq!(caret, (5, 0));
}

#[test]
fn a_hidden_export_is_a_warning_in_the_output() {
    let (mut e, dir) = editor();
    std::fs::write(
        dir.join("scripts/level.luau"),
        "export = { visible = false, speed = 2 }\n",
    )
    .unwrap();
    key(&mut e, Key::F6);
    let out = &app(&e).output;
    assert!(
        matches!(&out[..], [OutputLine::Warning(m)] if m.contains("`visible`") && m.contains("Node2D")),
        "{out:?}"
    );
}

/// A scene whose script spawns the same scene in `ready` never ends: an
/// error in the Output panel, not a crash of the editor.
#[test]
fn a_scene_that_spawns_itself_is_an_error() {
    let (mut e, dir) = editor();
    std::fs::write(
        dir.join("scripts/main.luau"),
        "function ready(self)\n  tree.spawn('main.escene', self)\nend\n",
    )
    .unwrap();
    key(&mut e, Key::F5);
    let out = app(&e).output.clone();
    assert!(
        out.iter()
            .any(|l| matches!(l, OutputLine::Error(t) if t.contains("main.luau:2") && t.contains("spawn it again"))),
        "{out:?}"
    );
}

/// The same, side by side instead of nested: stopped too.
#[test]
#[ignore = "15 s in a debug build"]
fn scenes_that_spawn_each_other_forever_are_an_error() {
    let (mut e, dir) = editor();
    std::fs::write(
        dir.join("scripts/main.luau"),
        "function ready(self)\n  tree.spawn('main.escene', self:get_node('..') or self)\nend\n",
    )
    .unwrap();
    key(&mut e, Key::F5);
    let out = app(&e).output.clone();
    assert!(
        out.iter().any(|l| matches!(l, OutputLine::Error(_))),
        "{out:?}"
    );
}
