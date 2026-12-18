//! View › Frame Selection (F, the whole scene with nothing selected): a
//! level larger than the game's screen is seen whole in the edit view,
//! and clicks still land on its nodes. Without it, the part past the
//! first screen could not be seen or edited in the editor (M4).
//! Cmd/Ctrl+0 fits the game's screen again (D7.4).

mod nodes;

use ember_core::math::Rect;
use ember_core::{Color, MainLoop};
use ember_editor::Document;
use ember_editor::app::{EditorApp, build_app_tree, preview_camera};
use ember_input::{Input, InputSink, Key};
use ember_scene::{PackedScene, SceneLoop};
use ember_servers::{Camera2d, MockAudio, MockRenderer, RecordedCall};
use glam::Vec2;

type Editor = SceneLoop<MockRenderer, MockAudio>;

const VIEWPORT: Vec2 = Vec2::new(320.0, 180.0);

/// A red box three screens to the right.
const SCENE: &str = r#"(
    format: 1,
    uid: "uid://frame_scene_test",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Far",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(1000.0, 300.0),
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

fn press(e: &mut Editor, key: Key) {
    step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Input::default()
        },
    );
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

/// The red box's centre on screen, as the last frame drew it.
fn box_on_screen(e: &Editor) -> Vec2 {
    let mut camera = Camera2d::default();
    let mut found = None;
    for call in e.rendering().calls() {
        match call {
            RecordedCall::SetCamera(c) => camera = *c,
            RecordedCall::DrawRect { rect, color, .. } if *color == RED => {
                found = Some(
                    camera.world_to_screen(Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)),
                );
            }
            _ => {}
        }
    }
    found.expect("the box was drawn")
}

fn inside(r: Rect, p: Vec2) -> bool {
    p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h
}

#[test]
fn f_frames_the_whole_scene_and_back() {
    let mut e = editor();
    let preview = app(&e).layout.preview();
    assert!(
        !inside(preview, box_on_screen(&e)),
        "past the first screen, the box is out of the preview"
    );

    press(&mut e, Key::F);
    let view = app(&e).layout.view;
    assert!(!view.fit, "the scene is framed");
    let area = app(&e).layout.preview();
    let camera = preview_camera(Some(VIEWPORT), &app(&e).layout);
    for corner in [Vec2::ZERO, Vec2::new(1020.0, 320.0)] {
        assert!(
            inside(area, camera.world_to_screen(corner)),
            "the screen and the box are in it: {corner}"
        );
    }
    let at = box_on_screen(&e);
    assert!(inside(preview, at), "the box at {at} shows in {preview:?}");
    let want =
        preview_camera(Some(VIEWPORT), &app(&e).layout).world_to_screen(Vec2::new(1000.0, 300.0));
    assert!((at - want).length() < 0.01);

    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Num0],
            keys_down: vec![Key::LeftControl, Key::Num0],
            ..Input::default()
        },
    );
    assert!(app(&e).layout.view.fit, "the game's screen again");
}

#[test]
fn a_click_selects_a_node_in_the_framed_view() {
    let mut e = editor();
    press(&mut e, Key::F);
    let at = box_on_screen(&e);
    step(
        &mut e,
        Input {
            mouse_pos: at,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    step(
        &mut e,
        Input {
            mouse_pos: at,
            mouse_left_released: true,
            ..Input::default()
        },
    );
    let selected = app(&e).selected.expect("a node is selected");
    assert_eq!(app(&e).doc.tree().get(selected).unwrap().name(), "Far");
}
