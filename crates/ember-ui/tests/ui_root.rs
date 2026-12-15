//! `UiRoot` inside a real `NodeTree`: one `process` lays the UI out in
//! the viewport and hands every control the theme.

mod common;
use common::*;
use ember_core::math::Rect;
use ember_input::Input;
use ember_scene::{NodeTree, Servers};
use ember_servers::{LinearPhysics, MockAudio, MockRenderer, RenderingServer};
use ember_ui::prelude::*;

#[test]
fn ui_root_lays_out_its_subtree_each_process() {
    let mut tree = NodeTree::with_root(UiRoot::new(Theme::light()).register::<Swatch>());
    let root = tree.root().unwrap();
    let bottom_half = tree.insert(Swatch::new(
        ControlBase::new().with_anchors(Anchors::new(0.0, 0.5, 1.0, 1.0)),
    ));
    tree.attach(bottom_half, root).unwrap();

    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 640.0, 480.0));
    let mut audio = MockAudio::new();
    let mut physics = LinearPhysics::new();
    let input = Input::default();
    let mut servers = Servers {
        rendering: &mut render,
        audio: &mut audio,
        physics: &mut physics,
        input: &input,
        assets: None,
        scripts: None,
    };
    tree.process(&mut servers, 0.016);

    let swatch = tree
        .get(bottom_half)
        .unwrap()
        .as_any()
        .downcast_ref::<Swatch>()
        .unwrap();
    assert_eq!(swatch.rect(), Rect::new(0.0, 240.0, 640.0, 240.0));
    assert_eq!(*swatch.base().theme, Theme::light());
    assert_eq!(tree.get(root).unwrap().z(), UI_Z);
}

/// A `Camera2D` moves the world, not the UI (ADR-069): `UiRoot` draws
/// its subtree with the screen camera, then hands the world one back.
#[test]
fn ui_root_draws_in_screen_space_under_a_moving_camera() {
    use ember_scene::{Camera2D, DrawContext, Node2D};
    use ember_servers::{Camera2d, RecordedCall};
    use glam::Vec2;

    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let camera = tree.insert(Camera2D::new().at(Vec2::new(1000.0, 1000.0)));
    tree.attach(camera, root).unwrap();
    let ui = tree.insert(UiRoot::new(Theme::light()));
    tree.attach(ui, root).unwrap();

    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 640.0, 480.0));
    let mut audio = MockAudio::new();
    let mut physics = LinearPhysics::new();
    let input = Input::default();
    let mut servers = Servers {
        rendering: &mut render,
        audio: &mut audio,
        physics: &mut physics,
        input: &input,
        assets: None,
        scripts: None,
    };
    tree.process(&mut servers, 0.016);
    tree.draw(&mut DrawContext::new(&mut render));

    let set: Vec<Camera2d> = render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::SetCamera(cam) => Some(*cam),
            _ => None,
        })
        .collect();
    let world = Camera2d::at(Vec2::new(680.0, 760.0));
    // World view, the UI's screen camera, the world again, then the
    // screen camera once the tree is drawn.
    assert_eq!(
        set,
        vec![world, Camera2d::IDENTITY, world, Camera2d::IDENTITY]
    );
}
