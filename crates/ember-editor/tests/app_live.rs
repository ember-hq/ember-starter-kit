//! D4 (ADR-102) in the editor window, headless: while playing, the
//! outline's Game tab lists the running tree (spawned nodes in, freed
//! ones out), the live inspector shows a running node's values as they
//! change, a value set there changes the game, and Keep writes it into
//! the open scene as one undo step. What is not kept is gone on Stop.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::Variant;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{
    EditorApp, EditorCommand, Inspector, LiveAsk, LiveInspector, Outline, build_app_tree, panel,
};
use ember_editor::live::{LiveKey, NotKept};
use ember_editor::play::OutputLine;
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
    (name: "Player", class: "Sprite", parent: ".", properties: { "position": Vec2(40.0, 200.0) }),
    (name: "Coin", class: "Node2D", parent: "."),
])"#;

const BAT: &str = r#"(format: 1, uid: "uid://bat", nodes: [(name: "Bat", class: "Node2D")])"#;

/// Spawns a bat, frees the coin, walks the player right at `speed` and
/// counts jumps.
const SCRIPT: &str = r#"export = { speed = 60, jumps = 0 }
function ready(self)
  tree.spawn("bat.escene", self)
  self:get_node("Coin"):free()
end
function process(self, dt)
  if input.pressed("jump") then self.jumps += 1 end
  local p = self:get_node("Player")
  p.position = p.position + vec2(self.speed * dt, 0)
end
"#;

/// A hub that goes to the level on its first frame.
const HUB: &str = r#"(format: 1, uid: "uid://hub", nodes: [
    (name: "Hub", class: "Node2D", script: "scripts/hub.luau"),
])"#;
const HUB_SCRIPT: &str = "local gone = false\nfunction process(self, dt)\n  if not gone then gone = true; tree.change_scene(\"main.escene\") end\nend\n";

fn project(main: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-live-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    let project = format!(
        r#"(format: 1, name: "Live", slug: "live", window: (width: 320, height: 180), main_scene: "{main}")"#
    );
    std::fs::write(dir.join("game.eproject"), project).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    std::fs::write(dir.join("bat.escene"), BAT).unwrap();
    std::fs::write(dir.join("hub.escene"), HUB).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), SCRIPT).unwrap();
    std::fs::write(dir.join("scripts/hub.luau"), HUB_SCRIPT).unwrap();
    dir
}

fn editor_on(main: &str) -> (Editor, PathBuf) {
    let dir = project(main);
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let actions =
        ember_input::ActionMap::from_ron(r#"(actions: [(name: "jump", keys: [Space])])"#).unwrap();
    let app = EditorApp::new(doc)
        .with_project(dir.clone(), "Live".into())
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

fn editor() -> (Editor, PathBuf) {
    editor_on("main.escene")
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

fn frames(e: &mut Editor, n: usize) {
    for _ in 0..n {
        step(e, Input::default());
    }
}

/// Click button `id` at its middle (press, then release).
fn click(e: &mut Editor, id: NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    let pos = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    for (pressed, released) in [(true, false), (false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: pressed,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    settle(e);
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

fn live(e: &Editor, path: &str) -> NodeId {
    app(e)
        .live_find(path)
        .unwrap_or_else(|| panic!("no running {path}"))
}

fn running(e: &Editor, path: &str, key: &str) -> Variant {
    let id = live(e, path);
    let node = app(e).live_node(id).unwrap();
    node.values
        .into_iter()
        .find(|v| v.key.name() == key)
        .unwrap_or_else(|| panic!("{path} has no {key}"))
        .value
}

fn scene_position(e: &Editor, path: &str) -> Vec2 {
    let doc = &app(e).doc;
    let id = doc.find(path).unwrap();
    doc.tree()
        .get(id)
        .unwrap()
        .get_property("position")
        .unwrap()
        .as_vec2()
        .unwrap()
}

fn live_panel(e: &Editor) -> LiveInspector {
    panel::<LiveInspector>(&e.tree).unwrap().clone()
}

fn shown(e: &Editor, id: NodeId) -> bool {
    e.tree.get(id).is_some_and(|n| n.visible())
}

fn field_text(e: &Editor, id: NodeId) -> String {
    e.tree.get_as::<TextInput>(id).unwrap().text().to_string()
}

#[test]
fn the_game_tab_lists_the_running_tree() {
    let (mut e, _dir) = editor();
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    let scene_rows = outline.rows.len();
    assert_eq!(scene_rows, 3, "Root, Player, Coin");
    key(&mut e, Key::F6);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    assert!(app(&e).shows_live());
    let rows = app(&e).live_rows();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Root", "Player", "Bat"], "Coin freed, Bat spawned");
    assert!(rows[0].origin.is_ok() && rows[1].origin.is_ok());
    assert_eq!(rows[2].origin, Err(NotKept::Spawned));
    assert_eq!(rows[2].depth, 1);
    // Quiet Play (D7.6): nothing moves by itself. The Scene tab keeps
    // the scene's rows, with a "Running" toggle; the scene's inspector
    // stays.
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    assert!(!outline.live);
    assert!(shown(&e, outline.running));
    let inspector = panel::<Inspector>(&e.tree).unwrap().panel;
    assert!(shown(&e, inspector));
    assert!(!shown(&e, live_panel(&e).panel));
    // The toggle shows the running tree, the tab keeps its name.
    click(&mut e, outline.running);
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    assert!(outline.live);
    let ids: Vec<NodeId> = outline.rows.iter().map(|(_, n)| *n).collect();
    assert_eq!(ids, rows.iter().map(|r| r.id).collect::<Vec<_>>());
    let tab = e.tree.get_as::<Button>(outline.scene_tab).unwrap();
    assert_eq!(tab.text, "Scene");
    let bat_row = outline.rows[2].0;
    assert_eq!(
        e.tree.get_as::<Button>(bat_row).unwrap().hint,
        "Node2D · new"
    );
    // A running row picked: the scene's inspector gives way to the
    // live one, until "Back to scene".
    click(&mut e, bat_row);
    assert!(!shown(&e, inspector));
    assert!(shown(&e, live_panel(&e).panel));
    let back = live_panel(&e).back;
    click(&mut e, back);
    assert!(shown(&e, inspector));
    assert!(!shown(&e, live_panel(&e).panel));
    assert!(app(&e).is_playing());
    // Again: the scene's rows.
    click(&mut e, outline.running);
    assert!(!panel::<Outline>(&e.tree).unwrap().live);
    // Stop: the scene's tree and inspector again.
    key(&mut e, Key::F6);
    assert!(!app(&e).is_playing());
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    assert!(!outline.live);
    assert_eq!(outline.rows.len(), scene_rows);
    assert_eq!(
        e.tree.get_as::<Button>(outline.scene_tab).unwrap().text,
        "Scene"
    );
    assert!(shown(&e, inspector));
    assert!(!shown(&e, live_panel(&e).panel));
}

#[test]
fn a_running_node_shows_its_values_as_they_change() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let player = live(&e, "Player");
    app_mut(&mut e).ask_live(LiveAsk::Select(player));
    settle(&mut e);
    let p = live_panel(&e);
    assert_eq!(p.node, Some(player));
    let x = p.fields_of("position")[0];
    let before: f32 = field_text(&e, x).parse().unwrap();
    frames(&mut e, 30);
    let after: f32 = field_text(&e, x).parse().unwrap();
    assert!(
        after > before + 10.0,
        "{before} → {after}: the field follows the game"
    );
    // The root shows its script's exports after its properties.
    let root = live(&e, ".");
    let node = app(&e).live_node(root).unwrap();
    let speed = node
        .values
        .iter()
        .find(|v| v.key.name() == "speed")
        .unwrap();
    assert_eq!(speed.key, LiveKey::Export("speed".into()));
    assert_eq!(node.script.as_deref(), Some("scripts/main.luau"));
}

#[test]
fn keep_writes_a_changed_value_into_the_scene_as_one_undo_step() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let player = live(&e, "Player");
    app_mut(&mut e).ask_live(LiveAsk::Select(player));
    app_mut(&mut e).ask_live(LiveAsk::Set {
        node: player,
        key: "position".into(),
        edit: ember_editor::app::Edit::Part {
            index: 1,
            text: "50".into(),
        },
    });
    settle(&mut e);
    // The game has it; the scene does not, yet.
    let pos = running(&e, "Player", "position").as_vec2().unwrap();
    assert_eq!(pos.y, 50.0);
    assert_eq!(scene_position(&e, "Player"), Vec2::new(40.0, 200.0));
    assert!(!app(&e).doc.is_dirty());
    let changes = app(&e).live_changes().to_vec();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].key, LiveKey::Property("position"));
    let set = changes[0].value.as_vec2().unwrap();
    // The row is marked changed, with × and Keep on.
    let p = live_panel(&e);
    assert!(p.revert_of("position").is_some());
    // The changed value's fields have the `changed` border (v0.4 D7.5).
    for f in p.fields_of("position") {
        let field = e.tree.get_as::<TextInput>(f).unwrap();
        assert_eq!(
            field.border_color,
            Some(ember_editor::app::style::palette().changed)
        );
    }
    let origin = e.tree.get_as::<Label>(p.origin).unwrap().text.clone();
    assert_eq!(origin, "1 change, not in the scene until Keep.");
    assert!(!e.tree.get_as::<Button>(p.keep).unwrap().is_disabled());
    assert_eq!(
        e.tree.get_as::<Button>(p.keep_all).unwrap().text,
        "Keep all (1)"
    );
    // The game walks on; Keep writes what was set, not where it went.
    frames(&mut e, 20);
    let undo = app(&e).doc.undo_stack().len();
    let asked = p.on_click(p.keep).unwrap();
    assert_eq!(asked, LiveAsk::Keep(Some(player)));
    app_mut(&mut e).ask_live(asked);
    settle(&mut e);
    assert_eq!(scene_position(&e, "Player"), set);
    assert!(app(&e).doc.is_dirty());
    assert_eq!(app(&e).doc.undo_stack().len(), undo + 1);
    assert!(app(&e).live_changes().is_empty());
    assert!(
        app(&e).status.starts_with("Kept Player.position"),
        "{}",
        app(&e).status
    );
    // After Stop, the scene keeps it, and Undo takes it back.
    key(&mut e, Key::F6);
    assert_eq!(scene_position(&e, "Player"), set);
    app_mut(&mut e).request(EditorCommand::Undo);
    settle(&mut e);
    assert_eq!(scene_position(&e, "Player"), Vec2::new(40.0, 200.0));
}

#[test]
fn a_script_export_changed_while_playing_is_kept_too() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let root = live(&e, ".");
    let x0 = running(&e, "Player", "position").as_vec2().unwrap().x;
    app_mut(&mut e).set_live_text(root, "speed", "600").unwrap();
    frames(&mut e, 30);
    let x1 = running(&e, "Player", "position").as_vec2().unwrap().x;
    assert!(
        x1 - x0 > 200.0,
        "the game runs at the new speed: {x0} → {x1}"
    );
    assert!(
        app_mut(&mut e)
            .set_live_text(root, "speed", "fast")
            .is_err()
    );
    let report = app_mut(&mut e).keep(None);
    assert_eq!(report.kept.len(), 1, "{report:?}");
    let doc = &app(&e).doc;
    let script = doc.script_of(doc.root()).unwrap();
    assert_eq!(
        script.overrides.get("speed").and_then(Variant::as_f64),
        Some(600.0)
    );
}

#[test]
fn a_node_made_while_playing_can_change_but_not_be_kept() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let bat = live(&e, "Bat");
    app_mut(&mut e)
        .set_live_text(bat, "position", "7, 8")
        .unwrap();
    assert_eq!(
        running(&e, "Bat", "position").as_vec2(),
        Some(Vec2::new(7.0, 8.0))
    );
    app_mut(&mut e).ask_live(LiveAsk::Select(bat));
    settle(&mut e);
    let p = live_panel(&e);
    assert!(e.tree.get_as::<Button>(p.keep).unwrap().is_disabled());
    let origin = e.tree.get_as::<Label>(p.origin).unwrap().text.clone();
    assert!(origin.contains("cannot be kept"), "{origin}");
    let report = app_mut(&mut e).keep(None);
    assert!(report.kept.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(app(&e).live_changes().len(), 1, "it stays in the list");
    assert!(!app(&e).doc.is_dirty());
}

#[test]
fn revert_puts_a_value_back_and_forgets_it() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let root = live(&e, ".");
    app_mut(&mut e).set_live_text(root, "speed", "0").unwrap();
    app_mut(&mut e).ask_live(LiveAsk::Revert {
        node: root,
        key: "speed".into(),
    });
    assert!(app(&e).live_changes().is_empty());
    assert_eq!(running(&e, ".", "speed").as_f64(), Some(60.0));
    // Setting a value back by hand forgets the change too.
    app_mut(&mut e).set_live_text(root, "speed", "5").unwrap();
    app_mut(&mut e).set_live_text(root, "speed", "60").unwrap();
    assert!(app(&e).live_changes().is_empty());
}

#[test]
fn what_is_not_kept_is_gone_on_stop() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let player = live(&e, "Player");
    app_mut(&mut e).select_live(Some(player));
    app_mut(&mut e)
        .set_live_text(player, "visible", "false")
        .unwrap();
    key(&mut e, Key::F6);
    assert!(!app(&e).is_playing());
    assert!(!app(&e).doc.is_dirty());
    assert!(app(&e).live_changes().is_empty());
    assert!(app(&e).output.iter().any(
        |l| matches!(l, OutputLine::Info(t) if t.starts_with("1 change made while playing was not kept"))
    ));
    // The running node shown is selected in the scene after Stop.
    let doc = &app(&e).doc;
    assert_eq!(app(&e).selected, doc.find("Player"));
    // And the next Play starts with nothing pending.
    key(&mut e, Key::F6);
    assert!(app(&e).live_changes().is_empty());
}

#[test]
fn typing_a_value_takes_the_keys_from_the_game_and_enter_gives_them_back() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    let root = live(&e, ".");
    app_mut(&mut e).ask_live(LiveAsk::Select(root));
    settle(&mut e);
    let field = live_panel(&e).fields_of("speed")[0];
    let ui = panel::<Outline>(&e.tree).unwrap().ui_root;
    e.tree
        .get_as_mut::<UiRoot>(ui)
        .unwrap()
        .request_focus(Some(field));
    settle(&mut e);
    // Space is typed into the field, not a jump; Enter sets the value.
    for _ in 0..2 {
        step(
            &mut e,
            Input {
                keys_pressed: vec![Key::Backspace],
                keys_down: vec![Key::Backspace],
                ..Input::default()
            },
        );
    }
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Space],
            keys_down: vec![Key::Space],
            chars_typed: vec![' ', '9'],
            ..Input::default()
        },
    );
    assert_eq!(
        field_text(&e, field),
        " 9",
        "the field is not overwritten while typed in"
    );
    frames(&mut e, 10);
    assert_eq!(field_text(&e, field), " 9");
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
    assert_eq!(running(&e, ".", "jumps").as_f64(), Some(0.0), "no jump");
    assert_eq!(
        running(&e, ".", "speed").as_f64(),
        Some(9.0),
        "{}",
        app(&e).status
    );
    // The keys are the game's again.
    key(&mut e, Key::Space);
    assert_eq!(running(&e, ".", "jumps").as_f64(), Some(1.0));
}

#[test]
fn a_change_to_the_open_scene_from_another_can_be_kept() {
    let (mut e, _dir) = editor_on("hub.escene");
    key(&mut e, Key::F5);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    frames(&mut e, 5);
    // The hub went to main.escene, the open scene: its nodes map.
    let rows = app(&e).live_rows();
    assert_eq!(rows[0].name, "Root", "{rows:?}");
    assert!(rows[1].origin.is_ok(), "{:?}", rows[1]);
    let player = live(&e, "Player");
    app_mut(&mut e)
        .set_live_text(player, "position", "1, 2")
        .unwrap();
    let report = app_mut(&mut e).keep(Some(player));
    assert_eq!(report.kept.len(), 1, "{report:?}");
    assert_eq!(scene_position(&e, "Player"), Vec2::new(1.0, 2.0));
}

#[test]
fn another_scene_is_not_kept_into_the_open_one() {
    let dir = project("hub.escene");
    // The hub stays: no script to leave it.
    std::fs::write(dir.join("scripts/hub.luau"), "").unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app_ = EditorApp::new(doc).with_project(dir.clone(), "Live".into());
    let mut e = SceneLoop::new(
        build_app_tree(app_),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    settle(&mut e);
    key(&mut e, Key::F5);
    let rows = app(&e).live_rows();
    assert_eq!(rows[0].name, "Hub");
    assert_eq!(rows[0].origin, Err(NotKept::OtherScene));
}

#[test]
fn a_big_running_tree_is_cut_and_counted() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    app_mut(&mut e).request(EditorCommand::ToggleRunningTree);
    app_mut(&mut e).request(EditorCommand::ConsoleRun(
        "for i = 1, 400 do spawn(\"Node2D\") end".into(),
    ));
    // The tree is read four times a second.
    frames(&mut e, 20);
    let rows = app(&e).live_rows();
    assert_eq!(rows.len(), 403, "Root, Player, Bat and 400 more");
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    assert_eq!(
        outline.rows.len(),
        ember_editor::app::live_view::MAX_LIVE_ROWS + 1
    );
    let (last, id) = *outline.rows.last().unwrap();
    assert!(id.is_null());
    assert_eq!(
        e.tree.get_as::<Button>(last).unwrap().text,
        "… 103 more nodes"
    );
}
