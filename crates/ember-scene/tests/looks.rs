//! v0.4 L1 to L3 and H2: blend modes, sprite effects, light, sharp
//! pixels and how a canvas meets the window.

use ember_assets::project::CanvasFit;
use ember_core::math::Rect;
use ember_core::{Color, MainLoop, Variant};
use ember_scene::{
    AnimatedSprite, CanvasLayer, Darkness2D, DrawContext, Light2D, Node2D, NodeName, NodeTree,
    Particles2D, SceneLoop, Shape2D, Sprite,
};
use ember_servers::{
    BlendMode, MockAudio, MockRenderer, Picture, RecordedCall, RenderFeature, RenderingServer,
    TextureId,
};
use glam::Vec2;

const VIEW: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 270.0,
    h: 480.0,
};

fn draw(tree: &NodeTree) -> Vec<RecordedCall> {
    let mut r = MockRenderer::new();
    r.begin_frame(VIEW);
    tree.draw(&mut DrawContext::new(&mut r));
    assert_eq!(r.blend(), BlendMode::Alpha, "the tree leaves it as it was");
    r.end_frame();
    r.take_calls()
}

type Plant = Box<dyn FnOnce(&mut NodeTree)>;

fn tree_of(nodes: Vec<Plant>) -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::new());
    for add in nodes {
        add(&mut tree);
    }
    tree
}

fn under_root(node: impl ember_scene::Node) -> Box<dyn FnOnce(&mut NodeTree)> {
    Box::new(move |tree| {
        let root = tree.root().unwrap();
        let id = tree.insert(node);
        tree.attach(id, root).unwrap();
    })
}

#[test]
fn a_plain_scene_says_nothing_new_to_the_backend() {
    let mut sprite = Sprite::default().with_texture(TextureId::new(1), Vec2::splat(8.0));
    sprite.z = 1.0;
    let calls = draw(&tree_of(vec![
        under_root(Shape2D::default()),
        under_root(sprite),
    ]));
    assert!(!calls.iter().any(|c| matches!(
        c,
        RecordedCall::SetBlend(_)
            | RecordedCall::DrawSpriteFx { .. }
            | RecordedCall::DrawLights { .. }
    )));
}

#[test]
fn each_node_is_drawn_in_its_own_blend() {
    let mut glow = Shape2D::circle(4.0, Color::WHITE);
    glow.blend = BlendMode::Add;
    let calls = draw(&tree_of(vec![
        under_root(Shape2D::default()),
        under_root(glow),
        under_root(Shape2D::default()),
    ]));
    let order: Vec<&str> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::SetBlend(BlendMode::Add) => Some("add"),
            RecordedCall::SetBlend(BlendMode::Alpha) => Some("alpha"),
            RecordedCall::DrawRect { .. } => Some("rect"),
            RecordedCall::DrawCircle { .. } => Some("circle"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["rect", "add", "circle", "alpha", "rect"]);
}

#[test]
fn a_flash_or_an_outline_goes_through_the_effect_call() {
    let mut sprite = Sprite::default().with_texture(TextureId::new(1), Vec2::splat(8.0));
    sprite.outline = Color::WHITE;
    let calls = draw(&tree_of(vec![under_root(sprite)]));
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawSpriteFx { fx, .. } if fx.outline == Color::WHITE && fx.flash.a == 0.0)));
}

#[test]
fn lights_shine_where_they_stand_and_only_on_their_own_canvas() {
    let mut tree = NodeTree::new();
    let root = tree.insert(Node2D::new().at(Vec2::new(10.0, 20.0)));
    tree.set_root(root);
    let mut lamp = Light2D::new(30.0, Color::WHITE).at(Vec2::new(5.0, 0.0));
    lamp.transform.rotation = std::f32::consts::FRAC_PI_2;
    lamp.transform.scale = Vec2::splat(2.0);
    lamp.spread = 90.0;
    let mut off = Light2D::new(30.0, Color::WHITE);
    off.visible = false;
    for node in [lamp, off] {
        let id = tree.insert(node);
        tree.attach(id, root).unwrap();
    }
    let hud = tree.insert(CanvasLayer::default());
    tree.attach(hud, root).unwrap();
    let on_hud = tree.insert(Light2D::default());
    tree.attach(on_hud, hud).unwrap();
    let floor = tree.insert(Shape2D::default());
    tree.attach(floor, root).unwrap();
    let dark = tree.insert(Darkness2D::new(Color::BLACK));
    tree.attach(dark, root).unwrap();

    let calls = draw(&tree);
    let lit = calls
        .iter()
        .position(|c| matches!(c, RecordedCall::DrawLights { .. }))
        .expect("the darkness is drawn");
    let floor = calls
        .iter()
        .position(|c| matches!(c, RecordedCall::DrawRect { .. }))
        .unwrap();
    assert!(floor < lit, "what is below its z is darkened");
    let RecordedCall::DrawLights {
        ambient, lights, ..
    } = &calls[lit]
    else {
        unreachable!()
    };
    assert_eq!((*ambient, lights.len()), (Color::BLACK, 1));
    let l = lights[0];
    assert_eq!((l.center, l.radius), (Vec2::new(15.0, 20.0), 60.0));
    assert!((l.direction - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    assert!((l.spread - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
}

#[test]
fn the_new_properties_read_and_write_by_name() {
    let mut a = AnimatedSprite::default();
    let mut b = Particles2D::default();
    let add = Variant::String("Add".into());
    assert!(a.set_property("blend", &add) && b.set_property("blend", &add));
    assert_eq!(a.get_property("blend"), Some(add.clone()));
    assert_eq!(b.blend, BlendMode::Add);
    assert!(!a.set_property("blend", &Variant::String("Sideways".into())));
    assert!(a.set_property("flash", &Variant::Color(Color::WHITE)));
    assert_eq!(a.flash, Color::WHITE);
}

fn game(pictures: bool) -> SceneLoop<MockRenderer, MockAudio> {
    let mut r = MockRenderer::new();
    if pictures {
        r.grant(RenderFeature::Pictures);
    }
    let tree = NodeTree::with_root(Shape2D::default());
    SceneLoop::new(tree, r, MockAudio::new(), VIEW)
        .with_virtual_resolution(270.0, 480.0)
        .with_sharp_pixels(true)
}

#[test]
fn sharp_pixels_draw_the_canvas_on_a_picture_of_its_size() {
    let mut g = game(true);
    g.resize(540.0, 1000.0);
    g.init();
    g.draw();
    let calls = g.rendering().calls();
    let at = |want: &dyn Fn(&RecordedCall) -> bool| calls.iter().position(want).unwrap();
    let begin = at(&|c| {
        matches!(
            c,
            RecordedCall::BeginPicture {
                width: 270,
                height: 480,
                ..
            }
        )
    });
    let rect = at(&|c| matches!(c, RecordedCall::DrawRect { .. }));
    let end = at(&|c| *c == RecordedCall::EndPicture);
    let shown = at(&|c| {
        *c == RecordedCall::DrawPicture {
            picture: Picture::Canvas,
            dst: Rect::new(0.0, 20.0, 540.0, 960.0),
        }
    });
    assert!(begin < rect && rect < end && end < shown);
}

#[test]
fn a_backend_without_pictures_draws_as_before() {
    let mut g = game(false);
    g.resize(540.0, 960.0);
    g.init();
    g.draw();
    let calls = g.rendering().calls();
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, RecordedCall::DrawRect { .. }))
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, RecordedCall::DrawPicture { .. }))
    );
}

#[test]
fn a_taller_fit_gives_the_game_a_taller_viewport_and_the_pointer_follows() {
    use ember_input::{Input, InputSink};
    let mut g = game(false).with_canvas_fit(CanvasFit::Taller);
    g.resize(540.0, 1200.0);
    assert_eq!(
        g.screen_camera().world_to_screen(Vec2::new(270.0, 600.0)),
        Vec2::new(540.0, 1200.0)
    );
    g.set_input(Input {
        mouse_pos: Vec2::new(540.0, 1200.0),
        ..Default::default()
    });
    assert_eq!(g.input_mut().mouse_pos, Vec2::new(270.0, 600.0));
    g.init();
    g.draw();
    assert_eq!(g.rendering().viewport(), Rect::new(0.0, 0.0, 270.0, 600.0));
    g.resize(1000.0, 500.0);
    g.draw();
    assert_eq!(g.rendering().viewport(), Rect::new(0.0, 0.0, 270.0, 480.0));
}

#[test]
fn a_max_canvas_stops_the_growth_and_bars_the_rest() {
    use ember_input::{Input, InputSink};
    let mut g = game(false)
        .with_canvas_fit(CanvasFit::Both)
        .with_max_canvas(Some((400.0, 600.0)));
    g.resize(1600.0, 480.0);
    g.init();
    g.draw();
    assert_eq!(g.rendering().viewport(), Rect::new(0.0, 0.0, 400.0, 480.0));
    assert_eq!(
        g.screen_camera().world_to_screen(Vec2::ZERO),
        Vec2::new(600.0, 0.0),
        "the canvas sits in the middle, bars at its sides"
    );
    g.set_input(Input {
        mouse_pos: Vec2::new(600.0, 0.0),
        ..Default::default()
    });
    assert_eq!(g.input_mut().mouse_pos, Vec2::ZERO);
    g.resize(540.0, 960.0);
    g.draw();
    assert_eq!(
        g.rendering().viewport(),
        Rect::new(0.0, 0.0, 270.0, 480.0),
        "under the max, as before"
    );
}

#[test]
fn typed_keys_name_shortcuts_by_their_letter_and_keep_the_physical_ones() {
    use ember_input::{Input, InputSink, Key};
    let mut g = game(false).with_typed_keys();
    // AZERTY: Cmd + the key right of Tab types `z`.
    g.set_input(Input {
        keys_pressed: vec![Key::W],
        keys_down: vec![Key::LeftSuper, Key::W],
        chars_typed: vec!['z'],
        ..Default::default()
    });
    assert!(g.input_mut().is_key_pressed(Key::Z));
    assert!(!g.input_mut().is_key_pressed(Key::W));
    let game_view = g.input_mut().clone().with_physical_keys();
    assert!(
        game_view.is_key_pressed(Key::W),
        "a game reads where it sits"
    );
    // A plain loop leaves keys as they are.
    let mut plain = game(false);
    plain.set_input(Input {
        keys_pressed: vec![Key::W],
        chars_typed: vec!['z'],
        ..Default::default()
    });
    assert!(plain.input_mut().is_key_pressed(Key::W));
}
