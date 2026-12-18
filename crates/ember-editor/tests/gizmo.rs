//! E3 (ADR-073): handles on the selection. The document side (gestures
//! as one undo step, copy / paste / duplicate, removing many) and the
//! window side, headless: drag to move, the axis arrows, the rotate
//! ring, scale handles, shape and path handles, Shift to snap, Shift-
//! click to multi-select, arrow keys to nudge, Ctrl+D, Escape.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::app::{EditorApp, build_tree, gizmo, preview_camera};
use ember_editor::{Command, Document};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{Camera2d, MockAudio, MockRenderer};
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

mod nodes;

type Editor = SceneLoop<MockRenderer, MockAudio>;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://gizmo",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Box",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(100.0, 100.0), "size": Vec2(32.0, 32.0)},
        ),
        (
            name: "Eye",
            class: "Shape2D",
            parent: "Box",
            properties: {"position": Vec2(4.0, 0.0), "size": Vec2(4.0, 4.0)},
        ),
        (
            name: "Ball",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(220.0, 100.0), "shape": String("Circle"), "radius": Float(10.0)},
        ),
        (
            name: "Hit",
            class: "CollisionShape2D",
            parent: ".",
            properties: {"position": Vec2(300.0, 200.0), "size": Vec2(20.0, 10.0)},
        ),
        (
            name: "Rail",
            class: "Path2D",
            parent: ".",
            properties: {"position": Vec2(0.0, 300.0), "points": Array([Vec2(0.0, 0.0), Vec2(100.0, 0.0)])},
        ),
        (name: "Crate", parent: ".", instance: "crate.escene", properties: {"position": Vec2(400.0, 50.0)}),
        (
            name: "Roof",
            class: "Occluder2D",
            parent: ".",
            properties: {
                "position": Vec2(440.0, 180.0),
                "scale": Vec2(2.0, 2.0),
                "points": Array([Vec2(0.0, 0.0), Vec2(40.0, 0.0), Vec2(20.0, 20.0)]),
            },
        ),
    ],
)"#;

const CRATE: &str = r#"(
    format: 1,
    uid: "uid://crate",
    nodes: [
        (name: "Crate", class: "Shape2D", properties: {"size": Vec2(16.0, 16.0)}),
        (name: "Lid", class: "Shape2D", parent: ".", properties: {"size": Vec2(16.0, 2.0)}),
    ],
)"#;

fn dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-gizmo-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("level.escene"), SCENE).unwrap();
    std::fs::write(dir.join("crate.escene"), CRATE).unwrap();
    dir
}

fn doc() -> Document {
    let dir = dir();
    Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap()
}

fn pos(doc: &Document, id: NodeId) -> String {
    doc.property_text(id, "position").unwrap()
}

#[test]
fn a_gesture_is_one_undo_step_and_escape_puts_it_back() {
    let mut d = doc();
    let b = d.find("Box").unwrap();
    for x in [110.0, 120.0, 130.0] {
        d.gesture_set(b, "position", &Variant::Vec2(Vec2::new(x, 100.0)))
            .unwrap();
    }
    d.gesture_set(b, "rotation", &Variant::Float(0.5)).unwrap();
    assert!(d.in_gesture());
    assert!(d.end_gesture());
    assert!(!d.in_gesture());
    assert_eq!(d.undo_stack().len(), 1);
    assert!(matches!(d.undo_stack()[0], Command::Batch(ref c) if c.len() == 2));
    assert_eq!(pos(&d, b), "130.0, 100.0");
    d.undo().unwrap();
    assert_eq!(pos(&d, b), "100.0, 100.0");
    d.redo().unwrap();
    assert_eq!(pos(&d, b), "130.0, 100.0");

    // Cancel: as it was, nothing recorded.
    d.gesture_set(b, "position", &Variant::Vec2(Vec2::ZERO))
        .unwrap();
    d.cancel_gesture();
    assert_eq!(pos(&d, b), "130.0, 100.0");
    assert_eq!(d.undo_stack().len(), 1);
    // A gesture that ends where it began records nothing.
    d.gesture_set(b, "position", &Variant::Vec2(Vec2::ZERO))
        .unwrap();
    d.gesture_set(b, "position", &Variant::Vec2(Vec2::new(130.0, 100.0)))
        .unwrap();
    assert!(!d.end_gesture());
    // Locked nodes (inside an instance) refuse.
    let lid = d.find("Crate/Lid").unwrap();
    assert!(
        d.gesture_set(lid, "position", &Variant::Vec2(Vec2::ONE))
            .is_err()
    );
}

#[test]
fn copy_paste_and_duplicate_keep_subtrees_and_instances() {
    let mut d = doc();
    let root = d.root();
    let b = d.find("Box").unwrap();
    let c = d.find("Crate").unwrap();
    let before = d.outline().len();

    let copies = d.duplicate(&[b, c]).unwrap();
    assert_eq!(d.undo_stack().len(), 1, "one step");
    assert_eq!(d.outline().len(), before + 4, "Box+Eye, Crate+Lid");
    let names: Vec<_> = copies
        .iter()
        .map(|&id| d.tree().get(id).unwrap().name().to_string())
        .collect();
    assert_eq!(names, ["Box2", "Crate2"]);
    assert_eq!(pos(&d, copies[0]), "100.0, 100.0", "in place");
    assert!(d.find("Box2/Eye").is_some());
    assert_eq!(d.instance_of(copies[1]), Some("crate.escene"));
    assert_eq!(pos(&d, copies[1]), "400.0, 50.0");

    // Saved: the copy of the instance is an instance.
    d.save().unwrap();
    let text = std::fs::read_to_string(d.path().unwrap()).unwrap();
    assert_eq!(
        text.matches("instance: \"crate.escene\"").count(),
        2,
        "{text}"
    );
    assert!(text.contains("name: \"Box2\""));

    d.undo().unwrap();
    assert_eq!(d.outline().len(), before);

    // Copy, then paste under the root with an offset.
    let clips = d.copy(&[b]).unwrap();
    let pasted = d.paste(root, &clips, Vec2::splat(16.0)).unwrap();
    assert_eq!(pos(&d, pasted[0]), "116.0, 116.0");
    assert!(d.copy(&[root]).is_err(), "not the root");

    // Remove many: one step, children with their parent.
    let eye = d.find("Box/Eye").unwrap();
    let ball = d.find("Ball").unwrap();
    let n = d.outline().len();
    let steps = d.undo_stack().len();
    d.remove_nodes(&[b, eye, ball]).unwrap();
    assert_eq!(d.undo_stack().len(), steps + 1);
    assert_eq!(d.outline().len(), n - 3);
    d.undo().unwrap();
    assert_eq!(d.outline().len(), n);
    assert!(d.find("Box/Eye").is_some());
}

// --- In the window -------------------------------------------------------

fn editor() -> Editor {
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

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn camera(e: &Editor) -> Camera2d {
    preview_camera(app(e).viewport, &app(e).layout)
}

/// The window point of scene point `world`.
fn at(e: &Editor, world: Vec2) -> Vec2 {
    camera(e).world_to_screen(world)
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool, keys: &[Key]) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        keys_down: keys.to_vec(),
        ..Input::default()
    }
}

/// Press at window point `from`, move in steps to `to`, release.
fn drag(e: &mut Editor, from: Vec2, to: Vec2, keys: &[Key]) {
    step(e, mouse(from, true, true, false, keys));
    for t in [0.25, 0.5, 0.75, 1.0] {
        step(e, mouse(from.lerp(to, t), false, true, false, keys));
    }
    step(e, mouse(to, false, false, true, keys));
    idle(e);
}

fn press(e: &mut Editor, keys: &[Key]) {
    let last = *keys.last().unwrap();
    step(
        e,
        Input {
            keys_down: keys.to_vec(),
            keys_pressed: vec![last],
            ..Input::default()
        },
    );
    idle(e);
}

fn id(e: &Editor, path: &str) -> NodeId {
    app(e).doc.find(path).unwrap()
}

fn text(e: &Editor, path: &str, key: &str) -> String {
    app(e).doc.property_text(id(e, path), key).unwrap()
}

fn steps(e: &Editor) -> usize {
    app(e).doc.undo_stack().len()
}

#[test]
fn dragging_a_node_moves_it_in_one_step_and_shift_snaps() {
    let mut e = editor();
    let from = at(&e, Vec2::new(100.0, 100.0));
    drag(&mut e, from, from + Vec2::new(23.0, 7.0), &[]);
    assert_eq!(app(&e).selected, Some(id(&e, "Box")));
    assert_eq!(text(&e, "Box", "position"), "123.0, 107.0");
    assert_eq!(steps(&e), 1);
    assert_eq!(app(&e).status, "Moved (Ctrl+Z to undo)");
    // The child went along (it is drawn in its parent's space).
    assert_eq!(text(&e, "Box/Eye", "position"), "4.0, 0.0");

    // Shift: the origin lands on the 16 px grid.
    let from = at(&e, Vec2::new(123.0, 107.0));
    drag(&mut e, from, from + Vec2::new(30.0, 2.0), &[Key::LeftShift]);
    assert_eq!(text(&e, "Box", "position"), "160.0, 112.0");

    // A click without moving selects and records nothing.
    let n = steps(&e);
    let ball = at(&e, Vec2::new(220.0, 100.0));
    drag(&mut e, ball, ball, &[]);
    assert_eq!(app(&e).selected, Some(id(&e, "Ball")));
    assert_eq!(steps(&e), n);

    // Escape during a drag puts it back.
    step(&mut e, mouse(ball, true, true, false, &[]));
    step(
        &mut e,
        mouse(ball + Vec2::new(40.0, 0.0), false, true, false, &[]),
    );
    assert_eq!(text(&e, "Ball", "position"), "260.0, 100.0");
    step(
        &mut e,
        Input {
            mouse_pos: ball + Vec2::new(40.0, 0.0),
            mouse_left_down: true,
            keys_pressed: vec![Key::Escape],
            keys_down: vec![Key::Escape],
            ..Input::default()
        },
    );
    step(&mut e, mouse(ball, false, false, true, &[]));
    assert_eq!(text(&e, "Ball", "position"), "220.0, 100.0");
    assert_eq!(steps(&e), n);
    assert!(e.tree.root().is_some(), "Escape cancelled, it did not quit");
}

#[test]
fn the_axis_arrows_ring_and_scale_handles() {
    let mut e = editor();
    let pivot = at(&e, Vec2::new(100.0, 100.0));
    drag(&mut e, pivot, pivot, &[]); // select Box

    // X arrow: only x moves.
    let arrow = pivot + Vec2::X * gizmo::ARM;
    drag(&mut e, arrow, arrow + Vec2::new(20.0, 15.0), &[]);
    assert_eq!(text(&e, "Box", "position"), "120.0, 100.0");
    let pivot = at(&e, Vec2::new(120.0, 100.0));
    let arrow = pivot + Vec2::Y * gizmo::ARM;
    drag(&mut e, arrow, arrow + Vec2::new(9.0, 10.0), &[]);
    assert_eq!(text(&e, "Box", "position"), "120.0, 110.0");

    // E: the ring turns it; Shift snaps to 15°.
    press(&mut e, &[Key::E]);
    assert_eq!(app(&e).mode, gizmo::Mode::Rotate);
    let pivot = at(&e, Vec2::new(120.0, 110.0));
    let ring = pivot + Vec2::X * gizmo::RING;
    drag(&mut e, ring, pivot + Vec2::new(0.0, gizmo::RING), &[]);
    let r: f32 = text(&e, "Box", "rotation").parse().unwrap();
    assert!((r - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "{r}");
    press(&mut e, &[Key::LeftControl, Key::Z]);
    let ring = pivot + Vec2::X * gizmo::RING;
    let to = pivot + Vec2::from_angle(0.3) * gizmo::RING;
    drag(&mut e, ring, to, &[Key::LeftShift]);
    let r: f32 = text(&e, "Box", "rotation").parse().unwrap();
    assert!((r - 15f32.to_radians()).abs() < 1e-3, "{r}");
    press(&mut e, &[Key::LeftControl, Key::Z]);

    // R: the x handle scales x by the drag's ratio.
    press(&mut e, &[Key::R]);
    let handle = pivot + Vec2::X * gizmo::ARM;
    drag(&mut e, handle, pivot + Vec2::X * gizmo::ARM * 2.0, &[]);
    assert_eq!(text(&e, "Box", "scale"), "2.0, 1.0");
    press(&mut e, &[Key::W]);
    assert_eq!(app(&e).mode, gizmo::Mode::Move);
}

#[test]
fn shape_path_and_collision_handles() {
    let mut e = editor();
    // A collision rect: its corner sets the size, about the centre.
    let hit = at(&e, Vec2::new(300.0, 200.0));
    drag(&mut e, hit, hit, &[]);
    assert_eq!(app(&e).selected, Some(id(&e, "Hit")));
    let corner = at(&e, Vec2::new(310.0, 205.0));
    let to = at(&e, Vec2::new(320.0, 215.0));
    drag(&mut e, corner, to, &[]);
    assert_eq!(text(&e, "Hit", "size"), "40.0, 30.0");

    // A circle's edge sets the radius.
    let ball = at(&e, Vec2::new(220.0, 100.0));
    drag(&mut e, ball, ball, &[]);
    let edge = at(&e, Vec2::new(230.0, 100.0));
    let to = at(&e, Vec2::new(245.0, 100.0));
    drag(&mut e, edge, to, &[]);
    assert_eq!(text(&e, "Ball", "radius"), "25.0");

    // A path's point, by the outline (paths have no box to click).
    let root = e.tree.root().unwrap();
    let rail = id(&e, "Rail");
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .select(Some(rail));
    idle(&mut e);
    let point = at(&e, Vec2::new(100.0, 300.0));
    let to = at(&e, Vec2::new(117.0, 290.0));
    drag(&mut e, point, to, &[Key::LeftShift]);
    assert_eq!(text(&e, "Rail", "points"), "0.0, 0.0; 112.0, -16.0");
    assert_eq!(steps(&e), 3);

    // An occluder's corner (ADR-105): clicked inside, then dragged, in
    // its own space (it is scaled twice).
    let inside = at(&e, Vec2::new(480.0, 190.0));
    drag(&mut e, inside, inside, &[]);
    let roof = id(&e, "Roof");
    assert_eq!(app(&e).selected, Some(roof));
    let corner = at(&e, Vec2::new(480.0, 220.0));
    let to = at(&e, Vec2::new(490.0, 240.0));
    drag(&mut e, corner, to, &[]);
    assert_eq!(
        text(&e, "Roof", "points"),
        "0.0, 0.0; 40.0, 0.0; 25.0, 30.0"
    );
    assert_eq!(steps(&e), 4, "one undo step");
    // The handles sit on its three corners, its outline closed.
    let handles = gizmo::handles(&app(&e).doc, roof, gizmo::Mode::Move, &camera(&e));
    let points: Vec<_> = handles
        .iter()
        .filter(|(h, _)| matches!(h, gizmo::Handle::Point(_)))
        .collect();
    assert_eq!(points.len(), 3);
    assert_eq!(points[2].1, at(&e, Vec2::new(490.0, 240.0)));
}

#[test]
fn shift_click_selects_many_and_they_move_together() {
    let mut e = editor();
    let boxed = at(&e, Vec2::new(100.0, 100.0));
    let ball = at(&e, Vec2::new(220.0, 100.0));
    drag(&mut e, boxed, boxed, &[]);
    drag(&mut e, ball, ball, &[Key::LeftShift]);
    assert_eq!(app(&e).selection(), [id(&e, "Box"), id(&e, "Ball")]);
    assert!(app(&e).status.starts_with("2 nodes selected"));
    drag(&mut e, ball, ball + Vec2::new(10.0, 20.0), &[]);
    assert_eq!(text(&e, "Box", "position"), "110.0, 120.0");
    assert_eq!(text(&e, "Ball", "position"), "230.0, 120.0");
    assert_eq!(steps(&e), 1);

    // Arrows nudge every one: 1 px, Shift a grid step; one step each.
    press(&mut e, &[Key::Left]);
    assert_eq!(text(&e, "Box", "position"), "109.0, 120.0");
    press(&mut e, &[Key::LeftShift, Key::Down]);
    assert_eq!(text(&e, "Ball", "position"), "229.0, 136.0");
    assert_eq!(steps(&e), 3);

    // Ctrl+D duplicates both and selects the copies.
    press(&mut e, &[Key::LeftControl, Key::D]);
    let sel = app(&e).selection();
    assert_eq!(sel.len(), 2);
    assert_eq!(app(&e).doc.tree().get(sel[0]).unwrap().name(), "Box2");
    assert_eq!(steps(&e), 4);

    // Ctrl+C, Ctrl+V: pasted a grid step away.
    press(&mut e, &[Key::LeftControl, Key::C]);
    press(&mut e, &[Key::LeftControl, Key::V]);
    let pasted = app(&e).selected.unwrap();
    assert_eq!(
        app(&e).doc.property_text(pasted, "position").unwrap(),
        "125.0, 152.0"
    );

    // Delete removes the selection in one step; Shift-click takes one out.
    let n = app(&e).doc.outline().len();
    press(&mut e, &[Key::Delete]);
    assert_eq!(
        app(&e).doc.outline().len(),
        n - 3,
        "the pasted Box, its Eye, Ball"
    );
    press(&mut e, &[Key::LeftControl, Key::Z]);
    // A Shift-click with no drag on a selected node takes it out.
    let boxed = at(&e, Vec2::new(109.0, 120.0));
    let ball = at(&e, Vec2::new(229.0, 136.0));
    drag(&mut e, boxed, boxed, &[]);
    let first = app(&e).selected.unwrap(); // Box2: on top of Box
    drag(&mut e, ball, ball, &[Key::LeftShift]);
    assert_eq!(app(&e).selection().len(), 2);
    drag(&mut e, ball, ball, &[Key::LeftShift]);
    assert_eq!(app(&e).selection(), [first]);

    // G shows the grid.
    press(&mut e, &[Key::G]);
    assert!(app(&e).show_grid);
}

/// Games that keep `position` as a plain export, with no transform (Pong,
/// Breakout): the gizmo sits on the node, not at its parent's origin,
/// and a drag moves it by the drag.
#[test]
fn a_node_with_a_plain_position_gets_its_gizmo_on_it() {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/player.escene");
    let mut doc = Document::open(fixture, nodes::classes()).unwrap();
    let camera = Camera2d::IDENTITY;
    for (path, place) in [
        ("Sprite", Vec2::new(40.0, 25.0)),
        ("Sprite/Gun", Vec2::new(70.0, 5.0)),
    ] {
        let id = doc.find(path).unwrap();
        doc.set_property(id, "position", &Variant::Vec2(place))
            .unwrap();
        let node = doc.tree().get(id).unwrap();
        assert!(node.transform().is_none(), "{path}: a plain position");
        let position = node.get_property("position").unwrap().as_vec2().unwrap();
        assert_eq!(position, place, "{path}");
        assert_eq!(gizmo::pivot(&doc, id), position, "{path}");
        let handles = gizmo::handles(&doc, id, gizmo::Mode::Move, &camera);
        let arrow = position + Vec2::X * gizmo::ARM;
        assert!(
            handles.contains(&(gizmo::Handle::AxisX, arrow)),
            "{path}: {handles:?}"
        );

        let mut drag = gizmo::Drag::new(
            &doc,
            gizmo::Handle::Body,
            gizmo::Mode::Move,
            &[id],
            &camera,
            position,
        );
        drag.update(
            &mut doc,
            &camera,
            position + Vec2::new(30.0, -10.0),
            false,
            0.0,
        );
        let moved = doc.tree().get(id).unwrap().get_property("position");
        assert_eq!(
            moved.and_then(|v| v.as_vec2()),
            Some(position + Vec2::new(30.0, -10.0)),
            "{path}"
        );
    }
}
