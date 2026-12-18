//! D7.5b: the gizmo's new look and feel, headless. Colours from the
//! theme, hover on every handle (the both-axes square too) and the
//! pointer's shape, the readout of each kind of drag, one gizmo for a
//! multi-selection (move, turn and scale about its centre, each node in
//! its own parent's space, one undo step), and nudging several nodes.

use ember_core::CursorIcon;
use ember_editor::Document;
use ember_editor::app::style;
use ember_editor::app::{gizmo, preview_camera};
use ember_input::{Input, Key};
use ember_scene::NodeId;
use ember_servers::{Camera2d, RecordedCall};
use gizmo::{Drag, Handle, Hover, Mode};
use glam::Vec2;
use std::f32::consts::FRAC_PI_2;

mod gizmo_common;
use gizmo_common::*;

fn ids(d: &Document, paths: &[&str]) -> Vec<NodeId> {
    paths.iter().map(|p| d.find(p).unwrap()).collect()
}

fn vec2(d: &Document, id: NodeId, key: &str) -> Vec2 {
    d.tree()
        .get(id)
        .unwrap()
        .get_property(key)
        .unwrap()
        .as_vec2()
        .unwrap()
}

fn float(d: &Document, id: NodeId, key: &str) -> f32 {
    d.tree()
        .get(id)
        .unwrap()
        .get_property(key)
        .unwrap()
        .as_f64()
        .unwrap() as f32
}

fn near(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-3
}

const CAM: Camera2d = Camera2d::IDENTITY;

/// Drag `handle` of the selection `sel` from window point `from` to `to`
/// in one move, then land it.
fn drag_doc(
    d: &mut Document,
    sel: &[NodeId],
    handle: Handle,
    mode: Mode,
    from: Vec2,
    to: Vec2,
    snap: bool,
) -> Drag {
    let mut drag = Drag::new(d, handle, mode, sel, &CAM, from);
    drag.update(d, &CAM, to, snap, 16.0);
    drag
}

// --- One gizmo for a multi-selection --------------------------------------

/// The box of A (a 12 px marker), B (one, scaled twice) and C (one, turned
/// a quarter): x 84 to 232, y 88 to 206.
const CENTRE: Vec2 = Vec2::new(158.0, 147.0);

#[test]
fn a_group_gets_one_gizmo_at_the_centre_of_its_box() {
    let d = doc();
    let sel = ids(&d, &["A", "Parent/B", "Turned/C"]);
    let f = gizmo::frame(&d, &sel).unwrap();
    assert!(f.group);
    assert!(near(f.pivot, CENTRE), "{f:?}");
    assert_eq!((f.x, f.y), (Vec2::X, Vec2::Y), "along the scene's axes");
    let handles = gizmo::handles_for(&d, &sel, Mode::Move, &CAM);
    assert_eq!(
        handles,
        [
            (Handle::AxisX, CENTRE + Vec2::X * gizmo::ARM),
            (Handle::AxisY, CENTRE + Vec2::Y * gizmo::ARM),
            (Handle::MoveBoth, CENTRE + Vec2::splat(16.0)),
        ],
        "one gizmo, no shape handles"
    );
    // A selection with nothing that moves has none.
    let timer = ids(&d, &["Timer"]);
    assert!(gizmo::frame(&d, &timer).is_none());
}

#[test]
fn moving_a_group_moves_each_node_in_its_own_parent_space_in_one_step() {
    let mut d = doc();
    let sel = ids(&d, &["A", "Parent/B", "Turned/C", "Timer"]);
    let before: Vec<Vec2> = sel[..3].iter().map(|&id| gizmo::pivot(&d, id)).collect();
    let by = Vec2::new(20.0, -10.0);
    let drag = drag_doc(
        &mut d,
        &sel,
        Handle::Body,
        Mode::Move,
        CENTRE,
        CENTRE + by,
        false,
    );
    for (&id, &was) in sel[..3].iter().zip(&before) {
        assert!(near(gizmo::pivot(&d, id), was + by), "moved by the drag");
    }
    // B's parent is scaled twice: its own position moved half as far.
    assert!(near(vec2(&d, sel[1], "position"), Vec2::new(20.0, -5.0)));
    // C's parent is turned a quarter: its position moved along its axes.
    assert!(near(vec2(&d, sel[2], "position"), Vec2::new(-10.0, -10.0)));
    let r = drag.readout.clone().unwrap();
    assert_eq!(r.text, "+20, \u{2212}10");
    assert_eq!(
        r.detail.as_deref(),
        Some("3 of 4 nodes"),
        "the Timer has no position"
    );
    assert_eq!(drag.done_text(), "Moved 3 of 4 nodes");

    assert!(d.end_gesture());
    assert_eq!(d.undo_stack().len(), 1, "one undo step");
    d.undo().unwrap();
    for (&id, &was) in sel[..3].iter().zip(&before) {
        assert!(near(gizmo::pivot(&d, id), was));
    }
}

#[test]
fn a_child_of_a_selected_parent_goes_along_once() {
    let mut d = doc();
    let sel = ids(&d, &["Parent", "Parent/B"]);
    let from = gizmo::frame(&d, &sel).unwrap().pivot;
    drag_doc(
        &mut d,
        &sel,
        Handle::Body,
        Mode::Move,
        from,
        from + Vec2::X * 10.0,
        false,
    );
    assert!(near(vec2(&d, sel[0], "position"), Vec2::new(210.0, 100.0)));
    assert!(
        near(vec2(&d, sel[1], "position"), Vec2::new(10.0, 0.0)),
        "not twice"
    );
}

#[test]
fn shift_moves_a_group_by_whole_grid_steps() {
    let mut d = doc();
    let sel = ids(&d, &["A", "Parent/B"]);
    let from = gizmo::frame(&d, &sel).unwrap().pivot;
    let drag = drag_doc(
        &mut d,
        &sel,
        Handle::Body,
        Mode::Move,
        from,
        from + Vec2::new(23.0, 7.0),
        true,
    );
    // By 16, 0 (not onto the grid: A stays off it, as it was).
    assert!(near(vec2(&d, sel[0], "position"), Vec2::new(116.0, 100.0)));
    assert!(near(vec2(&d, sel[1], "position"), Vec2::new(18.0, 0.0)));
    assert_eq!(drag.readout.unwrap().text, "+16, 0");
}

#[test]
fn turning_a_group_turns_it_about_its_centre() {
    let mut d = doc();
    let sel = ids(&d, &["A", "Parent/B", "Turned/C"]);
    let f = gizmo::frame(&d, &sel).unwrap();
    let ring = f.pivot + Vec2::X * gizmo::RING;
    assert_eq!(
        gizmo::hit_for(&d, &sel, Mode::Rotate, &CAM, ring),
        Some(Handle::Ring)
    );
    let mut drag = Drag::new(&d, Handle::Ring, Mode::Rotate, &sel, &CAM, ring);
    // Through a few steps, a quarter turn clockwise on screen.
    for a in [0.3f32, 0.9, 1.3, FRAC_PI_2] {
        drag.update(
            &mut d,
            &CAM,
            f.pivot + Vec2::from_angle(a) * gizmo::RING,
            false,
            16.0,
        );
    }
    let quarter = |v: Vec2| CENTRE + Vec2::new(-(v.y - CENTRE.y), v.x - CENTRE.x);
    assert!(near(
        gizmo::pivot(&d, sel[0]),
        quarter(Vec2::new(100.0, 100.0))
    ));
    assert!(near(
        gizmo::pivot(&d, sel[1]),
        quarter(Vec2::new(220.0, 100.0))
    ));
    assert!(near(
        gizmo::pivot(&d, sel[2]),
        quarter(Vec2::new(90.0, 200.0))
    ));
    for &id in &sel {
        assert!(
            (float(&d, id, "rotation") - FRAC_PI_2).abs() < 1e-4,
            "each turns too"
        );
    }
    let r = drag.readout.clone().unwrap();
    assert_eq!(
        (r.text.as_str(), r.detail.as_deref()),
        ("90°", Some("3 nodes"))
    );
    assert!(d.end_gesture());
    assert_eq!(d.undo_stack().len(), 1);

    // Past half a turn the angle keeps counting; Shift snaps it to 15°.
    let mut d = doc();
    let mut drag = Drag::new(&d, Handle::Ring, Mode::Rotate, &sel, &CAM, ring);
    for a in [1.0f32, 2.0, 3.0, 3.5, 4.0] {
        drag.update(
            &mut d,
            &CAM,
            f.pivot + Vec2::from_angle(a) * gizmo::RING,
            true,
            16.0,
        );
    }
    // 4 rad is 229°: snapped, 225°.
    assert_eq!(drag.readout.unwrap().text, "225°");
}

#[test]
fn scaling_a_group_scales_positions_and_scales_about_the_centre() {
    let mut d = doc();
    let sel = ids(&d, &["A", "Turned/C"]);
    let c = gizmo::frame(&d, &sel).unwrap().pivot;
    let drag = drag_doc(
        &mut d,
        &sel,
        Handle::ScaleBoth,
        Mode::Scale,
        c + Vec2::X * 40.0,
        c + Vec2::X * 80.0,
        false,
    );
    assert!(near(
        gizmo::pivot(&d, sel[0]),
        c + (Vec2::new(100.0, 100.0) - c) * 2.0
    ));
    assert!(near(
        gizmo::pivot(&d, sel[1]),
        c + (Vec2::new(90.0, 200.0) - c) * 2.0
    ));
    assert!(near(vec2(&d, sel[0], "scale"), Vec2::splat(2.0)));
    assert!(near(vec2(&d, sel[1], "scale"), Vec2::splat(2.0)));
    let r = drag.readout.unwrap();
    assert_eq!(
        (r.text.as_str(), r.detail.as_deref()),
        ("×2, ×2", Some("2 nodes"))
    );
    assert!(d.end_gesture());
    assert_eq!(d.undo_stack().len(), 1);

    // Along the scene's x: a node turned a quarter stretches along its y.
    let mut d = doc();
    let handle = c + Vec2::X * gizmo::ARM;
    assert_eq!(
        gizmo::hit_for(&d, &sel, Mode::Scale, &CAM, handle),
        Some(Handle::ScaleX)
    );
    drag_doc(
        &mut d,
        &sel,
        Handle::ScaleX,
        Mode::Scale,
        handle,
        c + Vec2::X * gizmo::ARM * 2.0,
        false,
    );
    assert!(near(vec2(&d, sel[0], "scale"), Vec2::new(2.0, 1.0)));
    assert!(near(vec2(&d, sel[1], "scale"), Vec2::new(1.0, 2.0)));
    assert!(near(
        gizmo::pivot(&d, sel[0]),
        Vec2::new(c.x + (100.0 - c.x) * 2.0, 100.0)
    ));
}

// --- Hover and handles ----------------------------------------------------

#[test]
fn every_handle_is_hit_where_it_is_drawn() {
    let d = doc();
    let one = |path: &str| ids(&d, &[path]);
    let a = one("A");
    let p = Vec2::new(100.0, 100.0);
    let hit = |sel: &[NodeId], mode, at| gizmo::hit_for(&d, sel, mode, &CAM, at);
    // Move: the arrows at their tips and along their shafts, the square.
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::X * gizmo::ARM),
        Some(Handle::AxisX)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::new(30.0, 3.0)),
        Some(Handle::AxisX)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::Y * gizmo::ARM),
        Some(Handle::AxisY)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::new(-3.0, 30.0)),
        Some(Handle::AxisY)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::splat(16.0)),
        Some(Handle::MoveBoth)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::splat(11.0)),
        Some(Handle::MoveBoth)
    );
    assert_eq!(
        hit(&a, Mode::Move, p + Vec2::splat(21.0)),
        Some(Handle::MoveBoth)
    );
    assert_eq!(hit(&a, Mode::Move, p), None, "the pivot is the body");
    assert_eq!(hit(&a, Mode::Move, p + Vec2::new(-30.0, -30.0)), None);
    // Rotate: anywhere on the ring.
    for angle in [0.0f32, 1.0, 2.5, -2.0] {
        let at = p + Vec2::from_angle(angle) * gizmo::RING;
        assert_eq!(hit(&a, Mode::Rotate, at), Some(Handle::Ring), "{angle}");
    }
    assert_eq!(hit(&a, Mode::Rotate, p + Vec2::X * 20.0), None);
    // Scale.
    assert_eq!(
        hit(&a, Mode::Scale, p + Vec2::X * gizmo::ARM),
        Some(Handle::ScaleX)
    );
    assert_eq!(
        hit(&a, Mode::Scale, p + Vec2::Y * gizmo::ARM),
        Some(Handle::ScaleY)
    );
    assert_eq!(hit(&a, Mode::Scale, p), Some(Handle::ScaleBoth));
    // Shapes, points, limits.
    let boxed = one("Box");
    assert_eq!(
        hit(&boxed, Mode::Move, Vec2::new(420.0, 320.0)),
        Some(Handle::Size)
    );
    let ball = one("Ball");
    assert_eq!(
        hit(&ball, Mode::Move, Vec2::new(510.0, 300.0)),
        Some(Handle::Radius)
    );
    let rail = one("Rail");
    assert_eq!(
        hit(&rail, Mode::Move, Vec2::new(100.0, 400.0)),
        Some(Handle::Point(1))
    );
    let eye = one("Eye");
    assert_eq!(
        hit(&eye, Mode::Move, Vec2::new(560.0, 60.0)),
        Some(Handle::LimitMin)
    );
    assert_eq!(
        hit(&eye, Mode::Move, Vec2::new(700.0, 200.0)),
        Some(Handle::LimitMax)
    );
    // A turned node's square turns with it.
    let turned = one("Turned");
    let q = Vec2::new(100.0, 200.0) + (Vec2::Y + -Vec2::X) * 16.0;
    assert_eq!(hit(&turned, Mode::Move, q), Some(Handle::MoveBoth));
}

#[test]
fn handles_keep_their_screen_size_at_any_zoom() {
    let d = doc();
    let a = ids(&d, &["A"]);
    for zoom in [0.25, 1.0, 4.0] {
        let cam = Camera2d::placing_origin_at(Vec2::new(30.0, 40.0), zoom);
        let p = cam.world_to_screen(Vec2::new(100.0, 100.0));
        for (h, at) in gizmo::handles_for(&d, &a, Mode::Move, &cam) {
            let want = match h {
                Handle::MoveBoth => 16.0 * 2f32.sqrt(),
                _ => gizmo::ARM,
            };
            assert!((at.distance(p) - want).abs() < 1e-3, "{h:?} at {zoom}");
        }
    }
}

#[test]
fn the_square_moves_on_both_axes() {
    let mut d = doc();
    let turned = ids(&d, &["Turned"]);
    let p = Vec2::new(100.0, 200.0);
    let square = p + Vec2::new(-16.0, 16.0);
    let drag = drag_doc(
        &mut d,
        &turned,
        Handle::MoveBoth,
        Mode::Move,
        square,
        square + Vec2::new(15.0, 5.0),
        false,
    );
    assert!(near(
        vec2(&d, turned[0], "position"),
        Vec2::new(115.0, 205.0)
    ));
    let r = drag.readout.unwrap();
    assert_eq!(
        (r.text.as_str(), r.detail.as_deref()),
        ("+15, +5", Some("115, 205"))
    );
}

#[test]
fn each_drag_reads_out_what_it_does() {
    let readout = |paths: &[&str], handle, mode, from: Vec2, to: Vec2, snap| {
        let mut d = doc();
        let sel = ids(&d, paths);
        let drag = drag_doc(&mut d, &sel, handle, mode, from, to, snap);
        let r = drag.readout.unwrap();
        (r.text, r.detail)
    };
    let p = Vec2::new(100.0, 100.0);
    assert_eq!(
        readout(
            &["A"],
            Handle::Body,
            Mode::Move,
            p,
            p + Vec2::new(12.0, -4.0),
            false
        ),
        ("+12, \u{2212}4".into(), Some("112, 96".into()))
    );
    let ring = p + Vec2::X * gizmo::RING;
    let to = p + Vec2::from_angle(35f32.to_radians()) * gizmo::RING;
    assert_eq!(
        readout(&["A"], Handle::Ring, Mode::Rotate, ring, to, false),
        ("35°".into(), None)
    );
    assert_eq!(
        readout(&["A"], Handle::Ring, Mode::Rotate, ring, to, true),
        ("30°".into(), None),
        "the snapped value"
    );
    assert_eq!(
        readout(
            &["A"],
            Handle::ScaleBoth,
            Mode::Scale,
            p + Vec2::X * 40.0,
            p + Vec2::X * 60.0,
            false
        ),
        ("×1.5, ×1.5".into(), None)
    );
    assert_eq!(
        readout(
            &["Box"],
            Handle::Size,
            Mode::Move,
            Vec2::new(420.0, 320.0),
            Vec2::new(416.0, 309.0),
            false
        ),
        ("32 × 18".into(), None)
    );
    assert_eq!(
        readout(
            &["Ball"],
            Handle::Radius,
            Mode::Move,
            Vec2::new(507.0, 300.0),
            Vec2::new(512.0, 300.0),
            false
        ),
        ("r 12".into(), None)
    );
    assert_eq!(
        readout(
            &["Rail"],
            Handle::Point(1),
            Mode::Move,
            Vec2::new(100.0, 400.0),
            Vec2::new(40.0, 412.0),
            false
        ),
        ("Point 2: 40, 12".into(), None)
    );
    assert_eq!(
        readout(
            &["Eye"],
            Handle::LimitMax,
            Mode::Move,
            Vec2::new(700.0, 200.0),
            Vec2::new(710.0, 190.0),
            false
        ),
        ("Limit max: 710, 190".into(), None)
    );
}

#[test]
fn the_pointer_takes_the_shape_of_what_it_would_do() {
    let d = doc();
    let a = ids(&d, &["A"]);
    let shape = |mode, hover| gizmo::cursor(&d, &a, mode, &CAM, hover, None);
    assert_eq!(shape(Mode::Move, None), CursorIcon::Default);
    assert_eq!(
        shape(Mode::Move, Some(Hover::Handle(Handle::AxisX))),
        CursorIcon::Move
    );
    assert_eq!(
        shape(Mode::Move, Some(Hover::Handle(Handle::MoveBoth))),
        CursorIcon::Move
    );
    assert_eq!(shape(Mode::Move, Some(Hover::Node(a[0]))), CursorIcon::Move);
    let other = d.find("Box").unwrap();
    assert_eq!(
        shape(Mode::Move, Some(Hover::Node(other))),
        CursorIcon::Pointer
    );
    assert_eq!(
        shape(Mode::Rotate, Some(Hover::Handle(Handle::Ring))),
        CursorIcon::Pointer
    );
    assert_eq!(
        shape(Mode::Scale, Some(Hover::Handle(Handle::ScaleX))),
        CursorIcon::ResizeEw
    );
    assert_eq!(
        shape(Mode::Scale, Some(Hover::Handle(Handle::ScaleY))),
        CursorIcon::ResizeNs
    );
    assert_eq!(
        shape(Mode::Scale, Some(Hover::Handle(Handle::ScaleBoth))),
        CursorIcon::ResizeNwse
    );
    let boxed = ids(&d, &["Box"]);
    let size = gizmo::cursor(
        &d,
        &boxed,
        Mode::Move,
        &CAM,
        Some(Hover::Handle(Handle::Size)),
        None,
    );
    assert_eq!(size, CursorIcon::ResizeNwse);
}

// --- In the window --------------------------------------------------------

#[test]
fn hovering_lights_a_handle_and_sets_the_pointer() {
    let mut e = editor();
    select(&mut e, &["A"]);
    let p = at(&e, Vec2::new(100.0, 100.0));
    step(&mut e, mouse(p + Vec2::X * gizmo::ARM, false, false));
    assert_eq!(app(&e).gizmo_hover, Some(Hover::Handle(Handle::AxisX)));
    assert_eq!(app(&e).cursor, CursorIcon::Move);
    // The hovered arrow is drawn thicker.
    let thick = e.rendering().calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawLine { thickness, color, .. }
            if *thickness == 3.0 && *color != style::palette().axis_x)
    });
    assert!(thick, "the hovered arrow brightens and thickens");
    // Over the square: both arrows light.
    step(&mut e, mouse(p + Vec2::splat(16.0), false, false));
    assert_eq!(app(&e).gizmo_hover, Some(Hover::Handle(Handle::MoveBoth)));
    let lit = e
        .rendering()
        .calls()
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawLine { thickness, .. } if *thickness == 3.0))
        .count();
    assert_eq!(lit, 2, "both arrows");
    // Over another node: its outline, and a hand.
    let ball = at(&e, Vec2::new(500.0, 300.0));
    step(&mut e, mouse(ball, false, false));
    assert_eq!(
        app(&e).gizmo_hover,
        Some(Hover::Node(app(&e).doc.find("Ball").unwrap()))
    );
    assert_eq!(app(&e).cursor, CursorIcon::Pointer);
    let outline = e.rendering().calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawRectOutline { color, .. }
            if *color == style::palette().accent_alpha(0.45))
    });
    assert!(outline, "the hovered node's outline");
    // Over nothing: the arrow.
    let nowhere = at(&e, Vec2::new(-200.0, -200.0));
    step(&mut e, mouse(nowhere, false, false));
    assert_eq!(app(&e).gizmo_hover, None);
    assert_eq!(app(&e).cursor, CursorIcon::Default);
}

#[test]
fn dragging_a_group_in_the_window_reads_out_and_lands_as_one_step() {
    let mut e = editor();
    select(&mut e, &["A", "Parent/B"]);
    let sel = app(&e).selection();
    let c = gizmo::frame(&app(&e).doc, &sel).unwrap().pivot;
    let from = at(&e, c) + Vec2::X * gizmo::ARM;
    step(&mut e, mouse(from, true, true));
    let zoom = preview_camera(app(&e).viewport, &app(&e).layout).zoom;
    step(
        &mut e,
        mouse(from + Vec2::new(10.0 * zoom, 30.0), false, true),
    );
    // The X arrow: only x moves, both nodes.
    assert!(near(
        gizmo::pivot(&app(&e).doc, sel[0]),
        Vec2::new(110.0, 100.0)
    ));
    assert!(near(
        gizmo::pivot(&app(&e).doc, sel[1]),
        Vec2::new(230.0, 100.0)
    ));
    let shown = texts(&e);
    assert!(shown.iter().any(|t| t == "+10, 0"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "2 nodes"), "{shown:?}");
    let label = e.rendering().calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawRectRounded { color, thickness: None, .. }
            if *color == style::palette().raised)
    });
    assert!(label, "on the raised surface");
    assert_eq!(app(&e).cursor, CursorIcon::Move);
    step(
        &mut e,
        mouse(from + Vec2::new(10.0 * zoom, 30.0), false, false),
    );
    idle(&mut e);
    assert_eq!(app(&e).doc.undo_stack().len(), 1);
    assert_eq!(app(&e).status, "Moved 2 nodes (Ctrl+Z to undo)");
}

#[test]
fn arrows_nudge_every_selected_node_as_one_step() {
    let mut e = editor();
    select(&mut e, &["A", "Parent/B", "Turned/C"]);
    step(
        &mut e,
        Input {
            keys_down: vec![Key::Right],
            keys_pressed: vec![Key::Right],
            ..Input::default()
        },
    );
    idle(&mut e);
    let d = &app(&e).doc;
    let sel = app(&e).selection();
    assert!(near(gizmo::pivot(d, sel[0]), Vec2::new(101.0, 100.0)));
    assert!(
        near(gizmo::pivot(d, sel[1]), Vec2::new(221.0, 100.0)),
        "a scene pixel"
    );
    assert!(near(gizmo::pivot(d, sel[2]), Vec2::new(91.0, 200.0)));
    assert!(near(vec2(d, sel[1], "position"), Vec2::new(10.5, 0.0)));
    assert_eq!(d.undo_stack().len(), 1);
}
