//! The transform hierarchy (ADR-064): positions are local to the nearest
//! transformed ancestor; plain nodes pass their parent's space through.

use ember_core::math::{Rect, Transform2D};
use ember_core::{Color, Variant};
use ember_macros::Node;
use ember_scene::prelude::*;
use ember_servers::{MockRenderer, RecordedCall, RenderingServer};
use glam::{Affine2, Vec2};

/// Draws a 10×10 square at its local origin.
#[derive(Node, Default)]
#[class_name = "Box"]
struct Square {
    name: String,
    #[transform]
    transform: Transform2D,
    #[export]
    side: f32,
}

impl Square {
    fn at(name: &str, x: f32, y: f32) -> Self {
        Self {
            name: name.into(),
            transform: Transform2D::at(Vec2::new(x, y)),
            side: 10.0,
        }
    }
}

impl Node for Square {
    fn draw(&self, ctx: &mut DrawContext) {
        ctx.render()
            .draw_rect(Rect::new(0.0, 0.0, self.side, self.side), Color::WHITE);
    }
}

/// No transform: its children use its parent's space.
#[derive(Node, Default)]
#[class_name = "Plain"]
struct Plain {
    name: String,
}

impl Node for Plain {}

fn drawn(tree: &NodeTree) -> Vec<RecordedCall> {
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 800.0, 600.0));
    tree.draw(&mut DrawContext::new(&mut render));
    render.end_frame();
    render
        .take_calls()
        .into_iter()
        .filter(|c| !matches!(c, RecordedCall::SetZ(_)))
        .collect()
}

fn rects(calls: &[RecordedCall]) -> Vec<Rect> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn test_children_draw_relative_to_their_parent() {
    let mut tree = NodeTree::with_root(Node2D::new().at(Vec2::new(100.0, 50.0)));
    let root = tree.root().unwrap();
    let a = tree.insert(Square::at("a", 5.0, 5.0));
    let b = tree.insert(Square::at("b", 20.0, 0.0));
    tree.attach(a, root).unwrap();
    tree.attach(b, a).unwrap();
    assert_eq!(
        rects(&drawn(&tree)),
        [
            Rect::new(105.0, 55.0, 10.0, 10.0),
            Rect::new(125.0, 55.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn test_a_plain_node_passes_its_parents_space_through() {
    let mut tree = NodeTree::with_root(Node2D::new().at(Vec2::new(100.0, 0.0)));
    let root = tree.root().unwrap();
    let plain = tree.insert(Plain::default());
    let a = tree.insert(Square::at("a", 1.0, 2.0));
    tree.attach(plain, root).unwrap();
    tree.attach(a, plain).unwrap();
    assert_eq!(rects(&drawn(&tree)), [Rect::new(101.0, 2.0, 10.0, 10.0)]);
    assert_eq!(tree.global_position(a), Vec2::new(101.0, 2.0));
    assert_eq!(tree.global_position(plain), Vec2::new(100.0, 0.0));
}

#[test]
fn test_a_sibling_after_a_moved_subtree_is_not_moved() {
    let mut tree = NodeTree::with_root(Plain::default());
    let root = tree.root().unwrap();
    let group = tree.insert(Node2D::new().at(Vec2::new(50.0, 50.0)));
    let inner = tree.insert(Square::at("inner", 0.0, 0.0));
    let after = tree.insert(Square::at("after", 0.0, 0.0));
    tree.attach(group, root).unwrap();
    tree.attach(inner, group).unwrap();
    tree.attach(after, root).unwrap();
    assert_eq!(
        rects(&drawn(&tree)),
        [
            Rect::new(50.0, 50.0, 10.0, 10.0),
            Rect::new(0.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn test_uniform_scale_scales_children_and_sizes() {
    let mut tree = NodeTree::with_root(
        Node2D::new()
            .at(Vec2::new(10.0, 10.0))
            .scaled(Vec2::splat(2.0)),
    );
    let root = tree.root().unwrap();
    let a = tree.insert(Square::at("a", 5.0, 0.0));
    tree.attach(a, root).unwrap();
    assert_eq!(rects(&drawn(&tree)), [Rect::new(20.0, 10.0, 20.0, 20.0)]);
}

#[test]
fn test_a_rotated_parent_is_recorded_as_a_transform_around_local_draws() {
    let turn = std::f32::consts::FRAC_PI_2;
    let mut tree = NodeTree::with_root(Node2D::new().at(Vec2::new(100.0, 0.0)).rotated(turn));
    let root = tree.root().unwrap();
    let a = tree.insert(Square::at("a", 10.0, 0.0));
    tree.attach(a, root).unwrap();
    let calls = drawn(&tree);
    // The child draws in its own space, the parent's and its own
    // transform composed into one push (v0.3 U3: draws are sorted by z,
    // each in its full space).
    let at = calls
        .iter()
        .position(|c| matches!(c, RecordedCall::DrawRect { .. }))
        .unwrap();
    let Some(RecordedCall::PushTransform(space)) = calls[..at]
        .iter()
        .rev()
        .find(|c| matches!(c, RecordedCall::PushTransform(_)))
    else {
        panic!("{calls:?}")
    };
    assert_eq!(rects(&calls), [Rect::new(0.0, 0.0, 10.0, 10.0)]);
    let count = |f: &dyn Fn(&RecordedCall) -> bool| calls.iter().filter(|c| f(c)).count();
    assert_eq!(
        count(&|c| matches!(c, RecordedCall::PushTransform(_))),
        count(&|c| matches!(c, RecordedCall::PopTransform))
    );
    // The parent turns (1, 0) into (0, 1), then moves it by 100; the
    // child adds 10 along x first.
    let p = space.transform_point2(Vec2::ZERO);
    assert!((p - Vec2::new(100.0, 10.0)).length() < 1e-4, "{p}");
    // The child's origin, in world space.
    let g = tree.global_position(a);
    assert!((g - Vec2::new(100.0, 10.0)).length() < 1e-4, "{g}");
}

#[test]
fn test_global_and_parent_transforms() {
    let mut tree = NodeTree::with_root(Node2D::new().at(Vec2::new(10.0, 0.0)));
    let root = tree.root().unwrap();
    let mid = tree.insert(
        Node2D::new()
            .at(Vec2::new(0.0, 5.0))
            .scaled(Vec2::splat(3.0)),
    );
    let leaf = tree.insert(Square::at("leaf", 1.0, 1.0));
    tree.attach(mid, root).unwrap();
    tree.attach(leaf, mid).unwrap();
    assert_eq!(tree.global_position(leaf), Vec2::new(13.0, 8.0));
    assert_eq!(
        tree.parent_transform(leaf).transform_point2(Vec2::ZERO),
        Vec2::new(10.0, 5.0)
    );
    assert_eq!(tree.parent_transform(root), Affine2::IDENTITY);
}

#[test]
fn test_moving_a_parent_moves_its_children() {
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let a = tree.insert(Square::at("a", 1.0, 1.0));
    tree.attach(a, root).unwrap();
    tree.get_mut(root)
        .unwrap()
        .transform_mut()
        .unwrap()
        .position = Vec2::new(40.0, 0.0);
    assert_eq!(tree.global_position(a), Vec2::new(41.0, 1.0));
    assert_eq!(rects(&drawn(&tree)), [Rect::new(41.0, 1.0, 10.0, 10.0)]);
}

#[test]
fn test_derive_transform_exports_position_rotation_scale() {
    let mut s = Square::at("s", 3.0, 4.0);
    assert_eq!(s.property_list(), ["position", "rotation", "scale", "side"]);
    assert_eq!(
        s.get_property("position"),
        Some(Variant::Vec2(Vec2::new(3.0, 4.0)))
    );
    assert!(s.set_property("rotation", &Variant::Float(0.5)));
    assert!(s.set_property("scale", &Variant::Vec2(Vec2::new(2.0, 3.0))));
    assert!(!s.set_property("scale", &Variant::Bool(true)));
    assert_eq!(s.transform().unwrap().rotation, 0.5);
    assert_eq!(s.transform.scale, Vec2::new(2.0, 3.0));
    assert!(Plain::default().transform().is_none());
}

#[test]
fn test_node2d_properties_round_trip() {
    let mut n = Node2D::new();
    assert!(n.set_property("position", &Variant::Vec2(Vec2::new(1.0, 2.0))));
    assert!(n.set_property("rotation", &Variant::Int(1)));
    assert!(n.set_property("scale", &Variant::Vec2(Vec2::splat(0.5))));
    assert!(n.set_property("z", &Variant::Float(3.0)));
    assert_eq!(
        n.transform,
        Transform2D::at(Vec2::new(1.0, 2.0))
            .with_rotation(1.0)
            .with_scale(Vec2::splat(0.5))
    );
    for key in n.property_list() {
        assert!(n.get_property(key).is_some(), "{key}");
    }
    assert!(!n.set_property("nope", &Variant::Nil));
}
