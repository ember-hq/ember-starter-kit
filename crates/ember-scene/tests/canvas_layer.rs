//! `CanvasLayer` (v0.3 U4): a HUD in screen space, on its own layer.

use ember_core::math::Rect;
use ember_core::{Color, MainLoop};
use ember_scene::{Camera2D, CanvasLayer, Node2D, NodeTree, SceneLoop, Shape2D};
use ember_servers::{Camera2d, MockAudio, MockRenderer, RecordedCall};
use glam::Vec2;

fn rect(name: &str, z: f32, color: Color) -> Shape2D {
    let mut s = Shape2D::rect(Vec2::splat(10.0), color).named(name);
    s.z = z;
    s
}

const WORLD: Color = Color::new(1.0, 0.0, 0.0, 1.0);
const HUD: Color = Color::new(0.0, 1.0, 0.0, 1.0);
const BACK: Color = Color::new(0.0, 0.0, 1.0, 1.0);

/// A world moved by a camera, a HUD on layer 1 under a moved Node2D,
/// and a backdrop on layer -1.
fn game() -> SceneLoop<MockRenderer, MockAudio> {
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let world = tree.insert(rect("World", 50.0, WORLD).at(Vec2::new(500.0, 300.0)));
    tree.attach(world, root).unwrap();
    let mut cam = Camera2D::new();
    cam.zoom = 2.0;
    let cam = tree.insert(cam.at(Vec2::new(500.0, 300.0)));
    tree.attach(cam, root).unwrap();
    // The HUD's parent is moved: the layer ignores it.
    let holder = tree.insert(Node2D::new().at(Vec2::new(1000.0, 1000.0)));
    tree.attach(holder, root).unwrap();
    let hud = tree.insert(CanvasLayer::new(1).offset(Vec2::new(5.0, 7.0)));
    tree.attach(hud, holder).unwrap();
    let score = tree.insert(rect("Score", -20.0, HUD).at(Vec2::new(10.0, 10.0)));
    tree.attach(score, hud).unwrap();
    let back = tree.insert(CanvasLayer::new(-1));
    tree.attach(back, root).unwrap();
    let sky = tree.insert(rect("Sky", 0.0, BACK));
    tree.attach(sky, back).unwrap();
    let mut game = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    );
    game.init();
    game
}

#[test]
fn layers_draw_in_order_whatever_their_z() {
    let mut game = game();
    game.draw();
    let colors: Vec<Color> = game
        .rendering()
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRect { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    // The backdrop (-1), the world (0, z 50), the HUD (1, z -20).
    assert_eq!(colors, [BACK, WORLD, HUD]);
}

#[test]
fn a_layer_draws_in_screen_space_with_only_its_own_transform() {
    let mut game = game();
    game.draw();
    let calls = game.rendering().calls().to_vec();
    let hud = calls
        .iter()
        .position(|c| matches!(c, RecordedCall::DrawRect { color, .. } if *color == HUD))
        .unwrap();
    // The last camera before the HUD's draw is the screen's, not the
    // zoomed world's.
    let camera = calls[..hud]
        .iter()
        .rev()
        .find_map(|c| match c {
            RecordedCall::SetCamera(cam) => Some(*cam),
            _ => None,
        })
        .unwrap();
    assert_eq!(camera, Camera2d::IDENTITY);
    // Its place: the layer's offset then the rect's own (a 10 × 10
    // rect centred there), not the holder's (1000, 1000).
    let RecordedCall::DrawRect { rect, .. } = &calls[hud] else {
        unreachable!()
    };
    assert_eq!(*rect, Rect::new(10.0, 12.0, 10.0, 10.0));
    assert_eq!(
        calls.iter().rev().find_map(|c| match c {
            RecordedCall::SetCamera(cam) => Some(*cam),
            _ => None,
        }),
        Some(Camera2d::IDENTITY),
        "the screen camera at the end"
    );
}

#[test]
fn a_node_under_a_layer_has_a_screen_space_global_transform() {
    let game = game();
    let root = game.tree.root().unwrap();
    let score = game.tree.find(root, "Node2D/CanvasLayer/Score").unwrap();
    assert_eq!(game.tree.global_position(score), Vec2::new(15.0, 17.0));
}

#[test]
fn a_layer_saves_its_properties() {
    use ember_scene::NodeName;
    let mut l = CanvasLayer::default();
    assert_eq!(l.get_property("layer"), Some(ember_core::Variant::Int(1)));
    assert!(l.set_property("layer", &ember_core::Variant::Int(-3)));
    assert!(l.set_property("offset", &ember_core::Variant::Vec2(Vec2::ONE)));
    assert_eq!(l.layer, -3);
    assert!(!l.set_property("layer", &ember_core::Variant::Float(2.0)));
    assert!(ember_scene::builtin_classes().is_registered("CanvasLayer"));
}
