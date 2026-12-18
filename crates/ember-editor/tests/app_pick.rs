//! ADR-106 in the editor window, headless: while playing, the running
//! node shown in the live inspector is outlined in the game view, and a
//! click in the game picks the node under it, in pick mode (the Pick
//! button over the game view) or with Cmd or Ctrl held. A picking click
//! never reaches the game; a plain click still does.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorCommand, Toolbar, build_app_tree, panel, preview};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

/// A box at (100, 60), a label (no size, no bounds: what it draws), and
/// a HUD: a full-screen layout box with a button in a corner.
const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
    (name: "Box", class: "Shape2D", parent: ".", properties: { "position": Vec2(100.0, 60.0), "size": Vec2(40.0, 20.0) }),
    (name: "Ground", class: "TileMap", parent: "."),
    (name: "Hud", class: "UiRoot", parent: "."),
    (name: "Fill", class: "VBox", parent: "Hud", properties: { "anchors": String("full_rect") }),
])"#;

/// Counts the game's clicks.
const SCRIPT: &str = r#"export = { clicks = 0 }
function process(self, dt)
  if input.pressed("click") then self.clicks += 1 end
end
"#;

/// A camera that looks 100 units right of the box.
const CAMERA: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
    (name: "Box", class: "Shape2D", parent: ".", properties: { "position": Vec2(100.0, 60.0), "size": Vec2(40.0, 20.0) }),
    (name: "Eye", class: "Camera2D", parent: ".", properties: { "position": Vec2(260.0, 90.0) }),
])"#;

fn project(main: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-pick-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    let project = r#"(format: 1, name: "Pick", slug: "pick", window: (width: 320, height: 180), main_scene: "main.escene")"#;
    std::fs::write(dir.join("game.eproject"), project).unwrap();
    std::fs::write(dir.join("main.escene"), main).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), SCRIPT).unwrap();
    dir
}

fn classes() -> std::sync::Arc<ember_core::ClassDB> {
    let mut c = ember_scene::builtin_classes();
    ember_ui::register_classes(&mut c);
    std::sync::Arc::new(c)
}

fn editor_on(main: &str) -> (Editor, PathBuf) {
    let dir = project(main);
    let doc = Document::open_with(
        dir.join("main.escene"),
        classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let actions =
        ember_input::ActionMap::from_ron(r#"(actions: [(name: "click", mouse: [Left])])"#).unwrap();
    let mut app = EditorApp::new(doc)
        .with_project(dir.clone(), "Pick".into())
        .with_action_map(Some(actions));
    // The game's canvas, as `game.eproject`'s window gives it.
    app.viewport = Some(Vec2::new(320.0, 180.0));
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

/// A left click at `at` (a window point), `held` keys down meanwhile.
fn click(e: &mut Editor, at: Vec2, held: &[Key]) {
    let base = Input {
        mouse_pos: at,
        keys_down: held.to_vec(),
        ..Input::default()
    };
    step(
        e,
        Input {
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..base.clone()
        },
    );
    step(
        e,
        Input {
            mouse_left_released: true,
            ..base.clone()
        },
    );
    step(e, base);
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

/// Where the game point `game` is in the window, through the preview.
fn on_screen(e: &Editor, game: Vec2) -> Vec2 {
    let a = app(e);
    preview::game_camera(a.viewport, &a.layout).world_to_screen(game)
}

fn clicks(e: &Editor) -> i64 {
    let root = live(e, ".");
    let node = app(e).live_node(root).unwrap();
    match node
        .values
        .into_iter()
        .find(|v| v.key.name() == "clicks")
        .unwrap()
        .value
    {
        Variant::Int(n) => n,
        Variant::Float(f) => f as i64,
        other => panic!("clicks is {other:?}"),
    }
}

/// The outlines of the picked running node a frame draws.
fn outlines(e: &mut Editor) -> Vec<Rect> {
    e.rendering_mut().clear_calls();
    e.draw();
    e.rendering()
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRectOutline { rect, color, .. } if *color == preview::picked() => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

fn play(main: &str) -> Editor {
    let (mut e, _dir) = editor_on(main);
    key(&mut e, Key::F6);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    e
}

#[test]
fn the_pick_button_shows_while_playing_and_turns_pick_mode_on() {
    let (mut e, _dir) = editor_on(MAIN);
    let pick = panel::<Toolbar>(&e.tree).unwrap().pick;
    let button = |e: &Editor| -> (bool, bool) {
        let b = e.tree.get_as::<Button>(pick).unwrap();
        (b.base().visible, b.selected)
    };
    assert!(!button(&e).0, "no Pick while editing");
    key(&mut e, Key::F6);
    assert!(button(&e).0);
    assert!(!app(&e).picking());
    app_mut(&mut e).request(EditorCommand::TogglePick);
    settle(&mut e);
    assert!(app(&e).picking());
    assert!(button(&e).1, "the button reads on");
    // Stop: pick mode is gone with the game.
    key(&mut e, Key::F6);
    assert!(!app(&e).picking());
    assert!(!button(&e).0);
}

#[test]
fn a_click_in_pick_mode_picks_the_node_and_does_not_reach_the_game() {
    let mut e = play(MAIN);
    app_mut(&mut e).set_picking(true);
    let at = on_screen(&e, Vec2::new(105.0, 62.0));
    click(&mut e, at, &[]);
    settle(&mut e);
    assert_eq!(app(&e).live_selected(), Some(live(&e, "Box")));
    assert_eq!(clicks(&e), 0, "the game never saw the click");
    // Off again: the game gets its clicks, the selection stays.
    app_mut(&mut e).set_picking(false);
    click(&mut e, at, &[]);
    settle(&mut e);
    assert_eq!(clicks(&e), 1);
    assert_eq!(app(&e).live_selected(), Some(live(&e, "Box")));
}

#[test]
fn cmd_or_ctrl_click_picks_without_pick_mode() {
    let mut e = play(MAIN);
    let at = on_screen(&e, Vec2::new(100.0, 60.0));
    for held in [Key::LeftSuper, Key::LeftControl] {
        app_mut(&mut e).select_live(None);
        click(&mut e, at, &[held]);
        settle(&mut e);
        assert_eq!(app(&e).live_selected(), Some(live(&e, "Box")), "{held:?}");
    }
    assert_eq!(clicks(&e), 0);
}

#[test]
fn a_click_on_empty_ground_or_a_layout_box_picks_them_last() {
    let mut e = play(MAIN);
    app_mut(&mut e).set_picking(true);
    // On the box: the box, not the full-screen VBox over it.
    let at = on_screen(&e, Vec2::new(100.0, 60.0));
    click(&mut e, at, &[]);
    assert_eq!(app(&e).live_selected(), Some(live(&e, "Box")));
    // Away from it, only the HUD's layout box covers the point.
    let at = on_screen(&e, Vec2::new(250.0, 150.0));
    click(&mut e, at, &[]);
    assert_eq!(app(&e).live_selected(), Some(live(&e, "Hud/Fill")));
}

#[test]
fn a_click_outside_the_game_or_on_a_strip_picks_nothing() {
    let mut e = play(MAIN);
    app_mut(&mut e).set_picking(true);
    // The console's strip covers the bottom of the game view.
    app_mut(&mut e).request(EditorCommand::ToggleConsole);
    settle(&mut e);
    let a = app(&e);
    let strip = ember_editor::app::console_rect(&a.layout);
    let in_strip = Vec2::new(strip.x + strip.w / 2.0, strip.y + strip.h / 2.0);
    assert!(!a.over_game(in_strip));
    let outside = Vec2::new(2.0, 2.0);
    assert!(!a.over_game(outside));
    click(&mut e, in_strip, &[]);
    click(&mut e, outside, &[]);
    assert_eq!(app(&e).live_selected(), None);
}

#[test]
fn the_selected_running_node_is_outlined_in_the_game_view() {
    let mut e = play(MAIN);
    assert!(outlines(&mut e).is_empty(), "nothing selected");
    let id = live(&e, "Box");
    app_mut(&mut e).select_live(Some(id));
    settle(&mut e);
    let drawn = outlines(&mut e);
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    // Around the box's 40 × 20 (centred on its position, drawn in its
    // own space), a few points out at the preview's zoom.
    let r = drawn[0];
    assert!(
        r.w > 40.0 && r.h > 20.0 && r.w < 60.0 && r.h < 40.0,
        "{r:?}"
    );
    let centre = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert!((centre - Vec2::new(100.0, 60.0)).length() < 0.01, "{r:?}");
    app_mut(&mut e).select_live(None);
    settle(&mut e);
    assert!(outlines(&mut e).is_empty());
}

#[test]
fn picking_follows_the_games_camera() {
    let mut e = play(CAMERA);
    app_mut(&mut e).set_picking(true);
    // The camera centres (260, 90) on the 320 × 180 canvas: the world is
    // drawn 100 to the left, so the box at (100, 60) shows at (0, 60).
    let shown_at = on_screen(&e, Vec2::new(0.0, 60.0) + Vec2::new(2.0, 2.0));
    click(&mut e, shown_at, &[]);
    assert_eq!(app(&e).live_selected(), Some(live(&e, "Box")));
    // Where the box sits in the world is empty on screen.
    app_mut(&mut e).select_live(None);
    let at = on_screen(&e, Vec2::new(100.0, 60.0));
    click(&mut e, at, &[]);
    assert_ne!(app(&e).live_selected(), Some(live(&e, "Box")));
}
