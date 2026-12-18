//! ADR-056, headless: Play runs the scene in a tree of its own
//! and Stop drops it. The document (its file form, dirty flag, undo
//! stack, selection) is the same after Stop as before Play; editing is
//! off while playing; the game's `quit` and a failed scene change stop
//! play, not the editor; the pointer reaches the game in canvas units
//! and the game's action map resolves.

mod nodes;

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::app::{
    EditorApp, EditorLayout, Toolbar, build_app_tree, canvas_input, game_camera, panel,
};
use ember_editor::{Document, PlaySession};
use ember_input::{ActionMap, Input, InputSink, Key};
use ember_macros::Node;
use ember_scene::{ClassDbNodes, NodeContext, NodeId, PackedScene, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;

type Editor = SceneLoop<MockRenderer, MockAudio>;

/// A game node: walks right at `speed`, counts `jump`, remembers the
/// pointer; Q quits, C asks for a scene change that cannot be built.
/// With `fail_on_ready`, its `ready` asks for that change.
#[derive(Node, Default)]
#[class_name = "Walker"]
struct Walker {
    name: String,
    #[export]
    position: Vec2,
    #[export]
    speed: f32,
    #[export]
    fail_on_ready: bool,
    jumps: u32,
    pointer: Vec2,
}

impl ember_scene::Node for Walker {
    fn ready(&mut self, ctx: &mut NodeContext) {
        if self.fail_on_ready {
            ctx.change_scene("missing.escene");
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.position.x += self.speed * dt;
        let input = ctx.input();
        self.pointer = input.mouse_pos;
        if input.action_pressed("jump") {
            self.jumps += 1;
        }
        let (quit, change) = (input.is_key_pressed(Key::Q), input.is_key_pressed(Key::C));
        if quit {
            ctx.quit();
        }
        if change {
            ctx.change_scene("missing.escene");
        }
    }
}

/// A boot node: its `ready` spawns a walking `Progress` and makes it
/// persistent (ADR-059).
#[derive(Node, Default)]
#[class_name = "Boot"]
struct Boot {
    name: String,
}

impl ember_scene::Node for Boot {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let progress = ctx.spawn(Walker {
            name: "Progress".into(),
            speed: 60.0,
            ..Walker::default()
        });
        ctx.make_persistent(progress);
    }
}

const BOOT: &str = r#"(
    format: 1,
    uid: "uid://play_boot",
    nodes: [
        (name: "Boot", class: "Boot"),
    ],
)"#;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://play_fixture",
    nodes: [
        (
            name: "Walker",
            class: "Walker",
            properties: {
                "speed": Float(60.0),
            },
        ),
        (
            name: "Sprite",
            class: "Sprite",
            parent: ".",
        ),
    ],
)"#;

fn classes() -> ClassDB {
    let mut db = nodes::classes();
    db.register_node::<Walker>();
    db.register_node::<Boot>();
    db
}

fn document(scene: &str) -> Document {
    Document::from_scene(&PackedScene::from_ron(scene).unwrap(), classes()).unwrap()
}

fn editor_with(app: EditorApp) -> Editor {
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    e
}

fn editor() -> Editor {
    editor_with(EditorApp::new(document(SCENE)))
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn idle(e: &mut Editor) -> bool {
    step(e, Input::default())
}

fn press(e: &mut Editor, key: Key) -> bool {
    step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Input::default()
        },
    )
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree
        .get_mut(root)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}

/// The `Walker` of the play tree.
fn played(e: &Editor) -> &Walker {
    let play = app(e).play_session().expect("playing");
    let tree = play.tree();
    tree.get_as::<Walker>(tree.root().unwrap()).unwrap()
}

fn click_button(e: &mut Editor, id: NodeId) {
    let b: &Button = e.tree.get(id).unwrap().as_any().downcast_ref().unwrap();
    let r = b.rect();
    let pos = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let down = Input {
        mouse_pos: pos,
        mouse_left_pressed: true,
        mouse_left_down: true,
        ..Input::default()
    };
    step(e, down);
    let up = Input {
        mouse_pos: pos,
        mouse_left_released: true,
        ..Input::default()
    };
    step(e, up);
    idle(e);
}

fn play_button(e: &Editor) -> (NodeId, String) {
    let id = panel::<Toolbar>(&e.tree).unwrap().play;
    let b: &Button = e.tree.get(id).unwrap().as_any().downcast_ref().unwrap();
    (id, b.text.clone())
}

#[test]
fn f5_plays_and_f5_stops_leaving_the_document_as_it_was() {
    let mut e = editor();
    // A dirty document with one undo step and a selection.
    let walker = app(&e).doc.root();
    app_mut(&mut e)
        .doc
        .set_property_text(walker, "speed", "90")
        .unwrap();
    app_mut(&mut e).select(Some(walker));
    let before = app(&e).doc.to_scene().unwrap().to_ron();
    let undo = app(&e).doc.undo_stack().len();

    press(&mut e, Key::F5);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    for _ in 0..30 {
        assert!(idle(&mut e));
    }
    // The play tree moved; the document did not.
    assert!(played(&e).position.x > 40.0, "{}", played(&e).position.x);
    assert_eq!(
        app(&e).doc.property_text(walker, "position").unwrap(),
        "0.0, 0.0"
    );

    press(&mut e, Key::F5);
    let a = app(&e);
    assert!(!a.is_playing());
    assert_eq!(a.status, "Stopped");
    assert_eq!(a.doc.to_scene().unwrap().to_ron(), before);
    assert!(a.doc.is_dirty());
    assert_eq!(a.doc.undo_stack().len(), undo);
    assert_eq!(a.selected, Some(walker));
}

#[test]
fn play_builds_from_the_unsaved_document() {
    let mut e = editor();
    let walker = app(&e).doc.root();
    app_mut(&mut e)
        .doc
        .set_property_text(walker, "position", "100, 20")
        .unwrap();
    press(&mut e, Key::F5);
    // `ready` ran, then one frame: starts where the document says.
    let x = played(&e).position.x;
    assert!((100.0..102.0).contains(&x), "{x}");
    assert_eq!(played(&e).position.y, 20.0);
}

#[test]
fn the_toolbar_button_plays_and_stops() {
    let mut e = editor();
    let (id, text) = play_button(&e);
    assert_eq!(text, "Play");
    click_button(&mut e, id);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    assert_eq!(play_button(&e).1, "Stop");
    // Editing buttons are greyed while playing.
    let toolbar = panel::<Toolbar>(&e.tree).unwrap().clone();
    for b in [toolbar.save, toolbar.add, toolbar.delete] {
        let b: &Button = e.tree.get(b).unwrap().as_any().downcast_ref().unwrap();
        assert!(b.is_disabled());
    }
    click_button(&mut e, id);
    assert!(!app(&e).is_playing());
    assert_eq!(play_button(&e).1, "Play");
}

#[test]
fn the_game_tab_plays_and_the_scene_tab_edits_while_the_game_holds() {
    let mut e = editor();
    let toolbar = panel::<Toolbar>(&e.tree).unwrap().clone();
    let tab = |e: &Editor, id| {
        let b: &Button = e.tree.get(id).unwrap().as_any().downcast_ref().unwrap();
        b.selected
    };
    assert!(tab(&e, toolbar.scene_tab) && !tab(&e, toolbar.game_tab));
    // The Scene tab while editing does nothing.
    click_button(&mut e, toolbar.scene_tab);
    assert!(!app(&e).is_playing());
    click_button(&mut e, toolbar.game_tab);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    assert!(!tab(&e, toolbar.scene_tab) && tab(&e, toolbar.game_tab));
    click_button(&mut e, toolbar.game_tab);
    assert!(app(&e).is_playing(), "the Game tab again keeps playing");
    // The Scene tab no longer stops (D7.6): the game holds aside and
    // the scene is edited.
    click_button(&mut e, toolbar.scene_tab);
    assert!(app(&e).is_playing());
    assert!(!app(&e).game_front());
    assert!(tab(&e, toolbar.scene_tab) && !tab(&e, toolbar.game_tab));
    let save: &Button = e
        .tree
        .get(toolbar.save)
        .unwrap()
        .as_any()
        .downcast_ref()
        .unwrap();
    assert!(!save.is_disabled(), "editing is on");
    assert_eq!(play_button(&e).1, "Stop");
    click_button(&mut e, toolbar.game_tab);
    assert!(app(&e).game_front());
    press(&mut e, Key::F5);
    assert!(!app(&e).is_playing());
}

#[test]
fn editing_is_off_while_playing() {
    let mut e = editor();
    let sprite = app(&e).doc.find("Sprite").unwrap();
    app_mut(&mut e).select(Some(sprite));
    press(&mut e, Key::F5);
    assert!(app(&e).is_playing());
    // Delete and Ctrl+S are not heard.
    press(&mut e, Key::Delete);
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::S],
            keys_down: vec![Key::LeftControl, Key::S],
            ..Input::default()
        },
    );
    assert!(app(&e).doc.is_live(sprite));
    assert!(app(&e).doc.undo_stack().is_empty());
    assert!(app(&e).is_playing());
}

#[test]
fn the_game_keys_do_not_drive_the_editor_panels() {
    let mut e = editor();
    press(&mut e, Key::F5);
    // Tab / Down move UI focus and Enter / Space activate it in edit
    // mode; while playing they are the game's.
    for key in [
        Key::Tab,
        Key::Down,
        Key::Down,
        Key::Enter,
        Key::Space,
        Key::Enter,
    ] {
        press(&mut e, key);
        idle(&mut e);
    }
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    press(&mut e, Key::F5);
    // Back in edit mode, the panels have the keyboard again.
    let ui = panel::<UiRoot>(&e.tree).unwrap();
    assert!(ui.keyboard());
}

#[test]
fn escape_neither_stops_play_nor_quits() {
    let mut e = editor();
    let walker = app(&e).doc.root();
    app_mut(&mut e)
        .doc
        .set_property_text(walker, "speed", "1")
        .unwrap();
    press(&mut e, Key::F5);
    assert!(press(&mut e, Key::Escape), "the editor keeps running");
    assert!(app(&e).is_playing(), "Escape is not Stop (D7.6)");
    press(&mut e, Key::F5);
    assert!(!app(&e).is_playing());
    // Stopped, Escape still never quits.
    assert!(press(&mut e, Key::Escape));
    assert!(!app(&e).status.starts_with("Unsaved changes"));
}

#[test]
fn the_game_quitting_stops_play_not_the_editor() {
    let mut e = editor();
    press(&mut e, Key::F5);
    assert!(press(&mut e, Key::Q));
    assert!(!app(&e).is_playing());
    assert_eq!(app(&e).status, "The game quit: stopped");
    assert!(idle(&mut e));
}

#[test]
fn a_failed_scene_change_stops_play_with_the_reason() {
    let mut e = editor();
    press(&mut e, Key::F5);
    assert!(press(&mut e, Key::C));
    let a = app(&e);
    assert!(!a.is_playing());
    assert!(a.status.starts_with("Play stopped:"), "{}", a.status);
    assert!(a.status.contains("AssetServer"), "{}", a.status);
}

#[test]
fn a_scene_that_cannot_play_stays_in_edit_mode() {
    let mut e = editor();
    let walker = app(&e).doc.root();
    app_mut(&mut e)
        .doc
        .set_property_text(walker, "fail_on_ready", "true")
        .unwrap();
    press(&mut e, Key::F5);
    let a = app(&e);
    assert!(!a.is_playing());
    assert!(a.status.starts_with("Cannot play:"), "{}", a.status);
    // Still editing.
    assert_eq!(a.doc.undo_stack().len(), 1);
}

#[test]
fn the_pointer_reaches_the_game_in_canvas_units() {
    let viewport = Some(Vec2::new(480.0, 480.0));
    let mut e = editor_with(EditorApp::new(document(SCENE)).with_viewport(viewport));
    press(&mut e, Key::F5);
    let layout = app(&e).layout;
    let screen = game_camera(viewport, &layout).world_to_screen(Vec2::new(100.0, 50.0));
    step(
        &mut e,
        Input {
            mouse_pos: screen,
            ..Input::default()
        },
    );
    let p = played(&e).pointer;
    assert!((p - Vec2::new(100.0, 50.0)).length() < 0.01, "{p}");
}

#[test]
fn canvas_input_maps_touches_too() {
    let layout = EditorLayout::new(Vec2::new(1100.0, 700.0));
    let viewport = Some(Vec2::new(800.0, 600.0));
    let camera = game_camera(viewport, &layout);
    let mut input = Input {
        mouse_pos: camera.world_to_screen(Vec2::new(10.0, 20.0)),
        ..Input::default()
    };
    input.touch_points.push(ember_input::TouchPoint {
        id: 1,
        position: camera.world_to_screen(Vec2::new(400.0, 300.0)),
        phase: ember_input::TouchPhase::Started,
    });
    let mapped = canvas_input(&input, viewport, &layout);
    assert!((mapped.mouse_pos - Vec2::new(10.0, 20.0)).length() < 0.01);
    assert!((mapped.touch_points[0].position - Vec2::new(400.0, 300.0)).length() < 0.01);
}

#[test]
fn the_game_action_map_resolves_in_play() {
    let map = ActionMap::new().with_key("jump", Key::Space);
    let mut e = editor_with(EditorApp::new(document(SCENE)).with_action_map(Some(map)));
    press(&mut e, Key::F5);
    // Held for three frames: pressed once.
    for _ in 0..3 {
        step(
            &mut e,
            Input {
                keys_pressed: vec![Key::Space],
                keys_down: vec![Key::Space],
                ..Input::default()
            },
        );
    }
    assert_eq!(played(&e).jumps, 1);
}

#[test]
fn a_session_runs_without_a_window() {
    let doc = document(SCENE);
    let mut r = MockRenderer::new();
    let mut play = PlaySession::start(&doc, None, &mut r).unwrap();
    for _ in 0..60 {
        assert_eq!(
            play.frame(1.0 / 60.0, &mut r, doc.classes()),
            ember_editor::PlayStep::Running
        );
    }
    let tree = play.tree();
    let w = tree.get_as::<Walker>(tree.root().unwrap()).unwrap();
    assert!((w.position.x - 60.0).abs() < 0.01, "{}", w.position.x);
    // The document's tree is a different one.
    assert_ne!(
        doc.tree().get_as::<Walker>(doc.root()).unwrap().position.x,
        w.position.x
    );
}

#[test]
fn a_persistent_node_made_in_play_lives_in_the_play_tree_only() {
    let doc = document(BOOT);
    let mut r = MockRenderer::new();
    for _ in 0..2 {
        // each Play starts from the document: one fresh Progress
        let mut play = PlaySession::start(&doc, None, &mut r).unwrap();
        for _ in 0..60 {
            play.frame(1.0 / 60.0, &mut r, doc.classes());
        }
        let tree = play.tree();
        assert_eq!(tree.persistent_nodes().len(), 1);
        let p = tree.persistent::<Walker>("Progress").unwrap();
        assert!((p.position.x - 60.0).abs() < 0.01, "{}", p.position.x);
    }
    assert!(doc.tree().persistent_nodes().is_empty());
}

/// A shape with a dissolve and a tween that waits to be told what to move.
const FADE: &str = r#"(
    format: 1,
    uid: "uid://fade",
    nodes: [
        (
            name: "Toy",
            class: "Shape2D",
            properties: {
                "material": String("dissolve"),
            },
        ),
        (
            name: "Fade",
            class: "Tween",
            parent: ".",
        ),
    ],
)"#;

#[test]
fn a_tween_set_in_the_inspector_moves_a_materials_parameter_in_play() {
    let mut doc = document(FADE);
    let fade = doc.find("Fade").unwrap();
    // As typed in the inspector's fields.
    doc.set_property_text(fade, "property", "material_params/progress")
        .unwrap();
    doc.set_property_text(fade, "from", "0").unwrap();
    doc.set_property_text(fade, "to", "1").unwrap();
    doc.set_property_text(fade, "duration", "1").unwrap();
    let mut r = MockRenderer::new();
    let mut play = PlaySession::start(&doc, None, &mut r).unwrap();
    for _ in 0..30 {
        play.frame(1.0 / 60.0, &mut r, doc.classes());
    }
    let tree = play.tree();
    let toy = tree.get(tree.root().unwrap()).unwrap();
    let Some(ember_core::Variant::Float(p)) =
        toy.material().unwrap().params.get("progress").cloned()
    else {
        panic!("not tweened");
    };
    assert!((0.45..0.55).contains(&p), "{p}");
    // The document keeps no parameter of its own.
    let doc_toy = doc.tree().get(doc.root()).unwrap();
    assert!(doc_toy.material().unwrap().params.is_empty());
}
