//! D2 (ADR-098) in the editor window, headless: the Console tab runs a
//! line on the open scene through D0's `editor` table (one undo step a
//! call), or, while playing, in the running game; its history is kept
//! across Play, and its keys are not the game's.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::Document;
use ember_editor::app::{
    ConsoleInput, ConsolePanel, EditorApp, EditorCommand, build_app_tree, panel,
};
use ember_editor::console::ConsoleLine;
use ember_editor::scripting::Workspace;
use ember_input::{Input, InputSink, Key};
use ember_scene::SceneLoop;
use ember_script::editor::{EditorConsole, run};
use ember_servers::{MockAudio, MockRenderer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(
    format: 1,
    name: "Console",
    slug: "console",
    window: (width: 320, height: 180),
    main_scene: "main.escene",
)"#;

const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
    (name: "Player", class: "Sprite", parent: ".", properties: { "position": Vec2(40.0, 200.0) }),
])"#;

const BAT: &str = r#"(format: 1, uid: "uid://bat", nodes: [(name: "Bat", class: "Node2D")])"#;

/// The game counts the frames it heard Space on.
const SCRIPT: &str = "export = { jumps = 0 }\nfunction process(self, dt)\n  if input.pressed(\"jump\") then self.jumps += 1 end\nend\n";

fn project() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-console-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    std::fs::write(dir.join("bat.escene"), BAT).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), SCRIPT).unwrap();
    dir
}

fn editor() -> (Editor, PathBuf) {
    let dir = project();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let actions =
        ember_input::ActionMap::from_ron(r#"(actions: [(name: "jump", keys: [Space])])"#).unwrap();
    let app = EditorApp::new(doc)
        .with_project(dir.clone(), "Console".into())
        .with_action_map(Some(actions));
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

/// Run `line` as the Console tab does; the lines it added.
fn line(e: &mut Editor, text: &str) -> Vec<ConsoleLine> {
    let before = app(e).console.lines.len();
    app_mut(e).request(EditorCommand::ConsoleRun(text.into()));
    settle(e);
    app(e).console.lines[before..].to_vec()
}

fn value(e: &mut Editor, text: &str) -> String {
    let lines = line(e, text);
    match lines.last() {
        Some(ConsoleLine::Value(v)) => v.clone(),
        other => panic!("{text}: {other:?} ({lines:?})"),
    }
}

#[test]
fn a_line_edits_the_open_scene_one_undo_step_a_call() {
    let (mut e, _dir) = editor();
    app_mut(&mut e).request(EditorCommand::ToggleConsole);
    settle(&mut e);
    assert!(app(&e).console_shown());
    let p = panel::<ConsolePanel>(&e.tree).unwrap().clone();
    assert!(e.tree.get(p.panel).unwrap().visible());

    assert_eq!(
        value(&mut e, "spawn(\"Sprite\", vec2(10, 20))"),
        "\"Sprite\""
    );
    let doc = &app(&e).doc;
    let sprite = doc.find("Sprite").expect("the console added a node");
    assert_eq!(
        doc.tree().get(sprite).unwrap().get_property("position"),
        Some(ember_core::Variant::Vec2(glam::Vec2::new(10.0, 20.0)))
    );
    assert!(doc.is_dirty());
    // Variables are kept from one line to the next.
    let lines = line(
        &mut e,
        "lamp = editor.add(\"Timer\", { name = \"Hi\", parent = \"Player\" })",
    );
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(value(&mut e, "lamp"), "\"Player/Hi\"");
    assert_eq!(value(&mut e, "#editor.nodes()"), "4");
    assert_eq!(value(&mut e, "scene()"), "\"main.escene\"");
    // Each call was one step: undo takes the label, then the sprite.
    app_mut(&mut e).undo();
    assert!(app(&e).doc.find("Player/Hi").is_none());
    app_mut(&mut e).undo();
    assert!(app(&e).doc.find("Sprite").is_none());
    // Errors name the console's line; the game's helpers say they wait
    // for Play.
    let lines = line(&mut e, "editor.set(\"Player\", \"positon\", vec2(1, 1))");
    let Some(ConsoleLine::Error(msg)) = lines.last() else {
        panic!("{lines:?}")
    };
    assert!(
        msg.starts_with("console:1:") && msg.contains("did you mean `position`"),
        "{msg}"
    );
    let lines = line(&mut e, "speed(0.5)");
    assert!(
        matches!(lines.last(), Some(ConsoleLine::Error(m)) if m.contains("while the game plays"))
    );
    // `print` comes back as its own lines.
    let lines = line(&mut e, "for _, n in editor.nodes() do print(n.path) end");
    assert_eq!(
        lines[1..],
        [
            ConsoleLine::Print(".".into()),
            ConsoleLine::Print("Player".into())
        ]
    );
}

#[test]
fn while_playing_a_line_runs_in_the_game_and_the_history_stays() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    assert_eq!(
        value(&mut e, "tree.find(\"Player\").position"),
        "vec2(40, 200)"
    );
    assert_eq!(value(&mut e, "root"), "<Node2D .>");
    assert_eq!(
        value(&mut e, "spawn(\"bat.escene\", vec2(1, 2))"),
        "<Node2D Bat>"
    );
    assert_eq!(value(&mut e, "speed(0.5)"), "0.5");
    let play = app(&e).play_session().unwrap();
    assert_eq!(play.tree().time_scale(), 0.5);
    let root = play.tree().root().unwrap();
    assert!(play.tree().find(root, "Bat").is_some());
    assert!(matches!(
        app(&e).console.lines.last(),
        Some(ConsoleLine::Value(_))
    ));
    assert!(
        app(&e)
            .console
            .lines
            .iter()
            .any(|l| matches!(l, ConsoleLine::Input { playing: true, .. }))
    );
    // Stop: the next line edits the scene again; the history is kept.
    key(&mut e, Key::F6);
    assert!(!app(&e).is_playing());
    assert_eq!(app(&e).console.history.len(), 4);
    assert_eq!(value(&mut e, "root"), "nil", "no `root` while editing");
}

#[test]
fn the_console_takes_the_keys_from_the_game_until_escape() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    app_mut(&mut e).request(EditorCommand::ToggleConsole);
    settle(&mut e);
    let input = panel::<ConsolePanel>(&e.tree).unwrap().input;
    // Typing (a space too: the game's jump) and Enter run a line.
    step(
        &mut e,
        Input {
            chars_typed: "1 + 1".chars().collect(),
            keys_pressed: vec![Key::Space],
            keys_down: vec![Key::Space],
            ..Input::default()
        },
    );
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Enter],
            keys_down: vec![Key::Enter],
            ..Input::default()
        },
    );
    settle(&mut e);
    assert!(app(&e).is_playing());
    assert_eq!(
        app(&e).console.lines.last(),
        Some(&ConsoleLine::Value("2".into()))
    );
    assert_eq!(value(&mut e, "root.jumps"), "0", "the game never saw Space");
    assert_eq!(e.tree.get_as::<ConsoleInput>(input).unwrap().text(), "");
    // Up brings the line back.
    key(&mut e, Key::Up);
    assert_eq!(
        e.tree.get_as::<ConsoleInput>(input).unwrap().text(),
        "root.jumps"
    );
    // Escape gives the keys back to the game: Play goes on, and Space
    // is a jump again.
    key(&mut e, Key::Escape);
    assert!(app(&e).is_playing(), "Escape in the console does not stop");
    key(&mut e, Key::Space);
    assert_eq!(value(&mut e, "root.jumps"), "1");
    // Escape no longer stops (v0.4 D7.6): F5 does.
    key(&mut e, Key::Escape);
    assert!(app(&e).is_playing());
    key(&mut e, Key::F5);
    assert!(!app(&e).is_playing());
}

#[test]
fn an_editor_script_and_a_console_line_do_the_same() {
    let dir = project();
    let text = "editor.open(\"main.escene\")\neditor.add(\"Sprite\", { name = \"A\", position = vec2(1, 2) })";
    let mut ws = Workspace::new(&dir, ClassDB::new()).unwrap();
    run("edit.luau", text, &mut ws, &mut |_| {}).unwrap();
    let by_script = ember_editor::run::outline_text(ws.document().unwrap());
    let mut ws = Workspace::new(&dir, ClassDB::new()).unwrap();
    let mut console = EditorConsole::new().unwrap();
    for l in text.lines() {
        let reply = console.run(l, &mut ws);
        assert_eq!(reply.error, None, "{l}");
    }
    let by_console = ember_editor::run::outline_text(ws.document().unwrap());
    assert_eq!(by_script, by_console);
}

/// Type `text` into the focused console line.
fn type_text(e: &mut Editor, text: &str) {
    step(
        e,
        Input {
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
}

/// Press `k`, with Shift held when `shift`.
fn press(e: &mut Editor, k: Key, shift: bool) {
    let mut down = vec![k];
    if shift {
        down.push(Key::LeftShift);
    }
    step(
        e,
        Input {
            keys_pressed: vec![k],
            keys_down: down,
            ..Input::default()
        },
    );
    settle(e);
}

fn console_line(e: &Editor) -> (String, Vec<String>) {
    let id = panel::<ConsolePanel>(&e.tree).unwrap().input;
    let i = e.tree.get_as::<ConsoleInput>(id).unwrap();
    (i.text().to_string(), i.pending.clone())
}

fn open_console(e: &mut Editor) {
    app_mut(e).request(EditorCommand::ToggleConsole);
    settle(e);
}

#[test]
fn tab_completes_the_word_while_editing_and_lists_the_choices() {
    let (mut e, _dir) = editor();
    open_console(&mut e);
    type_text(&mut e, "edi");
    press(&mut e, Key::Tab, false);
    assert_eq!(console_line(&e).0, "editor");
    type_text(&mut e, ".sa");
    press(&mut e, Key::Tab, false);
    assert_eq!(console_line(&e).0, "editor.save");
    // Several fit: the common part, then the choices in the transcript,
    // and nothing ran.
    let ran = app(&e).console.history.len();
    let undo = app(&e).doc.can_undo();
    let id = panel::<ConsolePanel>(&e.tree).unwrap().input;
    e.tree.get_as_mut::<ConsoleInput>(id).unwrap().set_text("");
    type_text(&mut e, "s");
    press(&mut e, Key::Tab, false);
    assert_eq!(
        console_line(&e).0,
        "s",
        "scene, select, spawn, string…: nothing shared"
    );
    match app(&e).console.lines.last() {
        Some(ConsoleLine::Choices(names)) => {
            assert!(
                names.contains("scene") && names.contains("spawn"),
                "{names}"
            );
        }
        other => panic!("no choices: {other:?}"),
    }
    assert_eq!(app(&e).console.history.len(), ran, "Tab runs nothing");
    assert_eq!(app(&e).doc.can_undo(), undo);
    // A variable kept by a line completes too.
    line(&mut e, "treasure = 3");
    let c = app_mut(&mut e).complete_console("tre", &mut MockRenderer::new());
    assert_eq!(c.matches, ["treasure"]);
}

#[test]
fn tab_completes_from_the_running_game() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    open_console(&mut e);
    type_text(&mut e, "root.ju");
    press(&mut e, Key::Tab, false);
    assert_eq!(console_line(&e).0, "root.jumps", "the script's export");
    let c = app_mut(&mut e).complete_console("root:get_n", &mut MockRenderer::new());
    assert_eq!(c.matches, ["get_node"]);
    assert_eq!(c.start, 5);
    // A Tab in the middle of the line keeps what follows the caret.
    let id = panel::<ConsolePanel>(&e.tree).unwrap().input;
    e.tree
        .get_as_mut::<ConsoleInput>(id)
        .unwrap()
        .set_text("pau()");
    for _ in 0..2 {
        press(&mut e, Key::Left, false);
    }
    press(&mut e, Key::Tab, false);
    assert_eq!(console_line(&e).0, "pause()");
}

#[test]
fn an_open_chunk_waits_for_more_lines_and_runs_as_one() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    open_console(&mut e);
    type_text(&mut e, "function twice(n)");
    press(&mut e, Key::Enter, false);
    assert_eq!(
        console_line(&e),
        ("".into(), vec!["function twice(n)".into()])
    );
    let input = panel::<ConsolePanel>(&e.tree).unwrap().input;
    let prompt = |e: &Editor| e.tree.get_as::<ConsoleInput>(input).unwrap().prompt();
    assert_eq!(prompt(&e), "…");
    type_text(&mut e, "return n * 2");
    press(&mut e, Key::Enter, false);
    type_text(&mut e, "end");
    press(&mut e, Key::Enter, false);
    assert_eq!(console_line(&e), ("".into(), vec![]));
    assert_eq!(prompt(&e), "›");
    assert_eq!(value(&mut e, "twice(4)"), "8");
    // The chunk is one entry of the history, and Up brings it back.
    let entry = "function twice(n)\nreturn n * 2\nend";
    assert!(app(&e).console.history.iter().any(|h| h == entry));
    assert!(
        app(&e)
            .console
            .lines
            .iter()
            .any(|l| matches!(l, ConsoleLine::Input { text, .. } if text == entry))
    );
    press(&mut e, Key::Up, false);
    press(&mut e, Key::Up, false);
    assert_eq!(
        console_line(&e),
        (
            "end".into(),
            vec!["function twice(n)".into(), "return n * 2".into()]
        )
    );
}

#[test]
fn shift_enter_adds_a_line_and_escape_drops_the_waiting_ones() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    open_console(&mut e);
    type_text(&mut e, "x = 1");
    press(&mut e, Key::Enter, true);
    assert_eq!(console_line(&e).1, ["x = 1"], "Shift+Enter waits");
    type_text(&mut e, "x + 1");
    press(&mut e, Key::Enter, false);
    assert_eq!(console_line(&e), ("".into(), vec![]));
    assert_eq!(
        app(&e).console.lines.last(),
        Some(&ConsoleLine::Value("2".into()))
    );
    // Escape drops waiting lines and keeps the keys; a second gives
    // them back. Play goes on.
    type_text(&mut e, "if true then");
    press(&mut e, Key::Enter, false);
    assert_eq!(console_line(&e).1.len(), 1);
    press(&mut e, Key::Escape, false);
    assert_eq!(console_line(&e), ("".into(), vec![]));
    assert!(app(&e).is_playing());
    let input = panel::<ConsolePanel>(&e.tree).unwrap().input;
    let focused = |e: &Editor| {
        let ui = app(e).panels().unwrap().ui_root;
        e.tree
            .get_as::<ember_ui::prelude::UiRoot>(ui)
            .unwrap()
            .focused()
    };
    assert_eq!(focused(&e), Some(input), "the console keeps the keys");
    press(&mut e, Key::Escape, false);
    assert_ne!(focused(&e), Some(input));
    assert!(app(&e).is_playing());
}

// D7: the Console's new look.

fn ui(e: &Editor) -> &ember_ui::prelude::UiRoot {
    let id = app(e).panels().unwrap().ui_root;
    e.tree.get_as::<ember_ui::prelude::UiRoot>(id).unwrap()
}

fn rect_of(e: &Editor, id: ember_scene::NodeId) -> Rect {
    ui(e)
        .registry()
        .cast(e.tree.get(id).unwrap())
        .unwrap()
        .rect()
}

fn shows(e: &Editor, id: ember_scene::NodeId) -> bool {
    let mut at = Some(id);
    while let Some(n) = at {
        if !e.tree.get(n).unwrap().visible() {
            return false;
        }
        at = e.tree.parent(n);
    }
    true
}

fn click(e: &mut Editor, id: ember_scene::NodeId) {
    let r = rect_of(e, id);
    assert!(r.w > 0.0 && r.h > 0.0, "laid out: {r:?}");
    let pos = glam::Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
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

fn label_text(e: &Editor, id: ember_scene::NodeId) -> String {
    e.tree
        .get_as::<ember_ui::prelude::Label>(id)
        .unwrap()
        .text
        .clone()
}

/// The chip in the head: what it says and its tooltip.
fn chip(e: &Editor) -> (String, String) {
    use ember_ui::prelude::Control;
    let id = panel::<ConsolePanel>(&e.tree).unwrap().mode;
    let c = e.tree.get_as::<ember_editor::app::ModeChip>(id).unwrap();
    (c.text().into(), c.base().tooltip.clone())
}

/// The console's head strip (always the dock's head height).
fn head(e: &Editor) -> Rect {
    let p = panel::<ConsolePanel>(&e.tree).unwrap().panel;
    rect_of(e, e.tree.children(p)[0])
}

#[test]
fn the_empty_console_says_what_a_line_does_and_offers_lines_to_try() {
    let (mut e, _dir) = editor();
    open_console(&mut e);
    let p = panel::<ConsolePanel>(&e.tree).unwrap().clone();
    assert!(shows(&e, p.empty) && !shows(&e, p.scroll));
    let (title, _) = ember_editor::app::console_view::empty_words(false);
    assert_eq!(label_text(&e, p.empty_title), title);
    assert!(label_text(&e, p.empty_note).contains("undo step"));
    // Two lines to try; a click puts one in the line and gives it the
    // keys, but runs nothing.
    let tries = ember_editor::app::console_view::examples(false);
    assert_eq!(p.examples.len(), 2);
    for (&b, line) in p.examples.iter().zip(tries) {
        let text = &e.tree.get_as::<ember_ui::prelude::Button>(b).unwrap().text;
        assert!(text.ends_with(line), "{text}");
    }
    press(&mut e, Key::Escape, false);
    assert_ne!(ui(&e).focused(), Some(p.input));
    click(&mut e, p.examples[0]);
    assert_eq!(console_line(&e).0, tries[0]);
    assert_eq!(ui(&e).focused(), Some(p.input), "the line has the keys");
    assert!(app(&e).console.lines.is_empty(), "nothing ran");
    // Enter runs it: the transcript takes the page's place.
    press(&mut e, Key::Enter, false);
    assert!(!app(&e).console.lines.is_empty());
    assert!(!shows(&e, p.empty) && shows(&e, p.scroll));
    // Cleared, the page is back.
    app_mut(&mut e).request(EditorCommand::ClearConsole);
    settle(&mut e);
    assert!(shows(&e, p.empty) && !shows(&e, p.scroll));
}

#[test]
fn the_head_chip_says_scene_or_game_and_the_head_keeps_its_height() {
    let (mut e, _dir) = editor();
    open_console(&mut e);
    let p = panel::<ConsolePanel>(&e.tree).unwrap().clone();
    let (text, tip) = chip(&e);
    assert_eq!(text, "Scene");
    assert!(tip.contains("open scene") && tip.contains("undo"), "{tip}");
    let before = head(&e);
    assert_eq!(before.h, ember_editor::app::TAB_H);
    // Whole, inside the dock, before the Clear button.
    let c = rect_of(&e, p.mode);
    let dock = app(&e).layout.bottom_dock();
    assert!(c.w > 0.0 && c.x >= dock.x && c.x + c.w <= rect_of(&e, p.clear).x + 0.5);
    let input = rect_of(&e, p.input);
    assert_eq!(
        input.h,
        ember_editor::app::style::CONTROL_H,
        "one line high"
    );
    let hint = e
        .tree
        .get_as::<ConsoleInput>(p.input)
        .unwrap()
        .placeholder();
    assert!(hint.chars().count() <= 30, "a short placeholder: {hint}");
    // Playing: the chip says Game, the page speaks of the game, the
    // head and the line keep their height.
    key(&mut e, Key::F6);
    assert!(app(&e).is_playing());
    open_console(&mut e);
    settle(&mut e);
    let (text, tip) = chip(&e);
    assert_eq!(text, "Game");
    assert!(tip.contains("running game"), "{tip}");
    assert_eq!(
        label_text(&e, p.empty_title),
        ember_editor::app::console_view::empty_words(true).0
    );
    let b = &e
        .tree
        .get_as::<ember_ui::prelude::Button>(p.examples[0])
        .unwrap()
        .text;
    assert!(b.ends_with(ember_editor::app::console_view::examples(true)[0]));
    assert_eq!(head(&e).h, before.h);
    assert_eq!(rect_of(&e, p.input).h, input.h);
}

#[test]
fn errors_and_echoes_take_their_marks_and_colours() {
    let (mut e, _dir) = editor();
    open_console(&mut e);
    line(&mut e, "nope()");
    settle(&mut e);
    let p = panel::<ConsolePanel>(&e.tree).unwrap().clone();
    let colours = ember_editor::app::style::palette();
    // Each row: a gap, the mark, the text.
    let row = |i: usize| {
        let kids = e.tree.children(p.labels[i]).to_vec();
        let l = |id| e.tree.get_as::<ember_ui::prelude::Label>(id).unwrap();
        (l(kids[1]), l(kids[2]))
    };
    assert_eq!(p.labels.len(), 2, "the line and its error");
    let (mark, text) = row(0);
    assert_eq!((mark.text.as_str(), text.text.as_str()), ("›", "nope()"));
    assert_eq!(text.font, ember_ui::prelude::FontRole::Mono, "code");
    let (mark, text) = row(1);
    assert_eq!(mark.text, "×");
    assert_eq!(mark.color, Some(colours.error));
    assert_eq!(text.color, Some(colours.error));
    assert!(text.text.starts_with("console:1:"), "{}", text.text);
    // The marks line up with the line's prompt.
    let gap = rect_of(&e, e.tree.children(p.labels[0])[0]);
    assert_eq!(gap.w, ember_editor::app::console_view::PROMPT_PAD);
    assert_eq!(gap.x, rect_of(&e, p.input).x);
}
