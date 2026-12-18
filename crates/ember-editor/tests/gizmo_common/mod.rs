//! The scene and window helpers of the D7.5b gizmo tests.
#![allow(dead_code)]

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, build_tree, preview_camera};
use ember_input::{Input, InputSink};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

pub type Editor = SceneLoop<MockRenderer, MockAudio>;

pub const SCENE: &str = r#"(
    format: 1,
    uid: "uid://groups",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "A", class: "Node2D", parent: ".", properties: {"position": Vec2(100.0, 100.0)}),
        (
            name: "Parent",
            class: "Node2D",
            parent: ".",
            properties: {"position": Vec2(200.0, 100.0), "scale": Vec2(2.0, 2.0)},
        ),
        (name: "B", class: "Node2D", parent: "Parent", properties: {"position": Vec2(10.0, 0.0)}),
        (
            name: "Turned",
            class: "Node2D",
            parent: ".",
            properties: {"position": Vec2(100.0, 200.0), "rotation": Float(1.5707964)},
        ),
        (name: "C", class: "Node2D", parent: "Turned", properties: {"position": Vec2(0.0, 10.0)}),
        (name: "Timer", class: "Timer", parent: "."),
        (
            name: "Box",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(400.0, 300.0), "size": Vec2(40.0, 40.0)},
        ),
        (
            name: "Ball",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(500.0, 300.0), "shape": String("Circle"), "radius": Float(10.0)},
        ),
        (
            name: "Rail",
            class: "Path2D",
            parent: ".",
            properties: {"position": Vec2(0.0, 400.0), "points": Array([Vec2(0.0, 0.0), Vec2(100.0, 0.0)])},
        ),
        (
            name: "Eye",
            class: "Camera2D",
            parent: ".",
            properties: {
                "position": Vec2(600.0, 100.0),
                "limits": Bool(true),
                "limit_min": Vec2(560.0, 60.0),
                "limit_max": Vec2(700.0, 200.0),
            },
        ),
        (
            name: "Hit",
            class: "CollisionShape2D",
            parent: ".",
            properties: {"position": Vec2(300.0, 300.0), "size": Vec2(20.0, 10.0)},
        ),
        (
            name: "Roof",
            class: "Occluder2D",
            parent: ".",
            properties: {"position": Vec2(300.0, 400.0), "points": Array([Vec2(0.0, 0.0), Vec2(40.0, 0.0), Vec2(20.0, 20.0)])},
        ),
    ],
)"#;

pub fn dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-gizmo-groups-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("level.escene"), SCENE).unwrap();
    dir
}

pub fn doc() -> Document {
    let dir = dir();
    Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap()
}

// --- In the window --------------------------------------------------------

pub fn editor() -> Editor {
    let mut e = SceneLoop::new(
        build_tree(doc()),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    e
}

pub fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.rendering_mut().clear_calls();
    e.draw();
}

pub fn idle(e: &mut Editor) {
    step(e, Input::default());
}

pub fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

pub fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

pub fn at(e: &Editor, world: Vec2) -> Vec2 {
    preview_camera(app(e).viewport, &app(e).layout).world_to_screen(world)
}

pub fn mouse(pos: Vec2, pressed: bool, down: bool) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: !down && !pressed,
        ..Input::default()
    }
}

pub fn select(e: &mut Editor, paths: &[&str]) {
    let sel: Vec<NodeId> = paths.iter().map(|p| app(e).doc.find(p).unwrap()).collect();
    let a = app_mut(e);
    a.select(Some(sel[0]));
    for &id in &sel[1..] {
        a.toggle_selected(id);
    }
    idle(e);
}

pub fn texts(e: &Editor) -> Vec<String> {
    e.rendering()
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, .. } | RecordedCall::DrawTextWithFont { text, .. } => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}
