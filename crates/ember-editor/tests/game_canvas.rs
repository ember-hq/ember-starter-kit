//! A scene with a `Camera2D` in the editor: the edit view shows the
//! scene where it lies (the camera is the game's), and Play centres the
//! camera on the game's canvas, not the editor's window. Both came out
//! shifted by half the window (seen in the editor window, M4).

mod nodes;

use ember_core::math::Rect;
use ember_core::{Color, MainLoop};
use ember_editor::Document;
use ember_editor::app::{EditorApp, build_app_tree, game_camera, preview_camera};
use ember_input::{Input, InputSink, Key};
use ember_scene::{PackedScene, SceneLoop};
use ember_servers::{Camera2d, MockAudio, MockRenderer, RecordedCall};
use glam::Vec2;

type Editor = SceneLoop<MockRenderer, MockAudio>;

const VIEWPORT: Vec2 = Vec2::new(320.0, 180.0);

/// A red box at the canvas centre, under a camera on the same spot: the
/// game shows the box in the middle of its screen.
const SCENE: &str = r#"(
    format: 1,
    uid: "uid://game_canvas_test",
    nodes: [
        (name: "Game", class: "Node2D"),
        (
            name: "View",
            class: "Camera2D",
            parent: ".",
            properties: {"position": Vec2(160.0, 90.0)},
        ),
        (
            name: "Box",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(160.0, 90.0),
                "size": Vec2(20.0, 20.0),
                "color": Color(1.0, 0.0, 0.0, 1.0),
            },
        ),
    ],
)"#;

const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);

fn editor() -> Editor {
    let doc =
        Document::from_scene(&PackedScene::from_ron(SCENE).unwrap(), nodes::classes()).unwrap();
    let app = EditorApp::new(doc).with_viewport(Some(VIEWPORT));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    step(&mut e, Input::default());
    e
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

/// Where the last frame drew the red box's top-left corner, on screen.
fn box_on_screen(e: &Editor) -> Vec2 {
    let mut camera = Camera2d::default();
    let mut found = None;
    for call in e.rendering().calls() {
        match call {
            RecordedCall::SetCamera(c) => camera = *c,
            RecordedCall::DrawRect { rect, color, .. } if *color == RED => {
                found = Some(camera.world_to_screen(Vec2::new(rect.x, rect.y)));
            }
            _ => {}
        }
    }
    found.expect("the box was drawn")
}

/// Where the preview puts a point of the game's canvas: through the
/// edit view's camera, or the Game tab's while playing.
fn expected(e: &Editor, canvas: Vec2) -> Vec2 {
    let camera = if app(e).is_playing() {
        game_camera(Some(VIEWPORT), &app(e).layout)
    } else {
        preview_camera(Some(VIEWPORT), &app(e).layout)
    };
    camera.world_to_screen(canvas)
}

#[test]
fn the_edit_view_shows_the_scene_where_it_lies() {
    let mut e = editor();
    step(&mut e, Input::default());
    let at = box_on_screen(&e);
    let want = expected(&e, Vec2::new(150.0, 80.0));
    assert!((at - want).length() < 0.01, "drawn at {at}, want {want}");
}

#[test]
fn play_centres_the_camera_on_the_game_canvas() {
    let mut e = editor();
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::F5],
            keys_down: vec![Key::F5],
            ..Input::default()
        },
    );
    step(&mut e, Input::default());
    assert!(app(&e).play_session().is_some(), "playing");
    let at = box_on_screen(&e);
    let want = expected(&e, Vec2::new(150.0, 80.0));
    assert!((at - want).length() < 0.01, "drawn at {at}, want {want}");
}
