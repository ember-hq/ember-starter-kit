//! The built-in node library (ADR-069, round N1), headless on the mock
//! servers: what each node draws or plays, the camera's view, and the
//! files nodes load through the loop's `AssetServer`.

mod common;

use common::Harness;
use ember_assets::AssetServer;
use ember_assets::project::MemorySource;
use ember_core::math::Rect;
use ember_core::{Color, MainLoop};
use ember_scene::{
    AnimatedSprite, AudioPlayer, Camera2D, ClassDbNodes, Label2D, MusicPlayer, Node2D, NodeTree,
    PackedScene, Shape2D, ShapeKind, Sprite, TextAlign, TileMap, Timeout, Timer, builtin_classes,
};
use ember_servers::{
    Camera2d, MockAudio, MockRenderer, RecordedAudioCall, RecordedCall, RenderingServer, SoundId,
    TextureId,
};
use glam::Vec2;
use std::sync::{Arc, Mutex};

const PIXEL: &[u8] = include_bytes!("../../../assets/test_fixtures/pixel.png");

fn assets() -> AssetServer {
    AssetServer::from_source(
        MemorySource::new()
            .with("art/pixel.png", PIXEL)
            .with("sfx/hit.wav", b"RIFF....WAVE".to_vec())
            .with("music/theme.ogg", b"OggS".to_vec())
            .with(
                "tiles/ground.etileset",
                r#"(texture: "art/pixel.png", tile_size: (1.0, 1.0), tiles: [(symbol: '#', name: "wall", atlas: Some((0, 0)))])"#,
            )
            .with(
                "sprites/spark.esprites",
                r#"(texture: "art/pixel.png", frame_size: (1.0, 1.0), clips: [(name: "glow", frames: [0], fps: 1.0)])"#,
            )
            .with(
                "sprites/ember.esprites",
                r#"(texture: "art/pixel.png", frame_size: (2.0, 2.0), clips: [(name: "cool", frames: [0], fps: 1.0)])"#,
            ),
    )
    .unwrap()
}

/// A loop over `tree` on the mocks, 800 × 600, with the `AssetServer`.
fn run(tree: NodeTree) -> ember_scene::SceneLoop<MockRenderer, MockAudio> {
    let mut game = ember_scene::SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    )
    .with_assets(assets());
    game.init();
    game
}

fn sprites(calls: &[RecordedCall]) -> Vec<(TextureId, Rect, Option<Rect>, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawSprite {
                texture,
                dst,
                src,
                tint,
                ..
            } => Some((*texture, *dst, *src, *tint)),
            _ => None,
        })
        .collect()
}

fn cameras(calls: &[RecordedCall]) -> Vec<Camera2d> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::SetCamera(cam) => Some(*cam),
            _ => None,
        })
        .collect()
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 1e-3
}

// --- Sprite ---------------------------------------------------------

#[test]
fn a_sprite_loads_its_texture_in_ready_and_draws_it_centred() {
    let tree = NodeTree::with_root(Sprite::new("art/pixel.png").at(Vec2::new(100.0, 50.0)));
    let mut game = run(tree);
    game.draw();
    let drawn = sprites(game.rendering().calls());
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    let (_, dst, src, tint) = drawn[0];
    // 2 × 2 pixels, centred on (100, 50).
    assert_eq!(dst, Rect::new(99.0, 49.0, 2.0, 2.0));
    assert_eq!(src, Some(Rect::new(0.0, 0.0, 2.0, 2.0)));
    assert_eq!(tint, Color::WHITE);
}

/// A script that gives a running sprite another picture, or another sheet
/// and one of its clips, sees it from the next frame on.
#[test]
fn a_picture_changed_while_the_game_runs_is_loaded() {
    let mut tree = NodeTree::with_root(Sprite::default());
    let root = tree.root().unwrap();
    let classes = builtin_classes();
    let spark = PackedScene::from_ron(
        r#"(format: 1, uid: "uid://spark", nodes: [(name: "Spark", class: "AnimatedSprite",
            properties: {"frames": String("sprites/spark.esprites")})])"#,
    )
    .unwrap();
    let files = assets();
    let library = ember_scene::SceneLibrary::new(Some(&classes), Some(&files));
    let spark = library.instantiate(&spark, &mut tree).unwrap();
    tree.attach(spark, root).unwrap();
    let mut game = run(tree);

    let sprite = game.tree.get_as_mut::<Sprite>(root).unwrap();
    assert!(sprite.loaded_texture().is_none());
    sprite.texture = "art/pixel.png".into();
    let sheet = game.tree.get_as_mut::<AnimatedSprite>(spark).unwrap();
    assert!(!sheet.play("cool"), "this sheet has no such clip");
    sheet.frames_path = "sprites/ember.esprites".into();
    assert!(sheet.play("cool"), "the one on its way may have");
    game.process(0.016);

    let tree = &game.tree;
    let sprite = tree.get_as::<Sprite>(root).unwrap();
    assert!(sprite.loaded_texture().is_some());
    let sheet = tree.get_as::<AnimatedSprite>(spark).unwrap();
    assert!(sheet.frames().unwrap().texture_id.is_some());
    assert_eq!(sheet.current_clip().unwrap().name, "cool");
}

#[test]
fn a_sprite_draws_its_region_flipped_and_modulated() {
    let mut s = Sprite::default().with_texture(TextureId::new(7), Vec2::new(64.0, 32.0));
    s.region_position = Vec2::new(16.0, 0.0);
    s.region_size = Vec2::new(16.0, 16.0);
    s.centered = false;
    s.offset = Vec2::new(2.0, 3.0);
    s.flip_h = true;
    s.modulate = Color::new(1.0, 0.5, 0.5, 1.0);
    assert_eq!(s.local_rect(), Some(Rect::new(2.0, 3.0, 16.0, 16.0)));

    let mut h = Harness::new();
    let tree = NodeTree::with_root(s);
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    let drawn = sprites(h.render.calls());
    assert_eq!(drawn.len(), 1);
    let (tex, dst, src, tint) = drawn[0];
    assert_eq!(tex, TextureId::new(7));
    assert_eq!(dst, Rect::new(2.0, 3.0, 16.0, 16.0));
    assert_eq!(src, Some(Rect::new(32.0, 0.0, -16.0, 16.0)));
    assert_eq!(tint, Color::new(1.0, 0.5, 0.5, 1.0));
}

#[test]
fn a_sprite_without_a_texture_draws_nothing() {
    let mut h = Harness::new();
    let tree = NodeTree::with_root(Sprite::new("missing.png"));
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    assert!(sprites(h.render.calls()).is_empty());
}

// --- Shape2D --------------------------------------------------------

#[test]
fn shapes_draw_centred_on_their_origin() {
    let mut h = Harness::new();
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    for shape in [
        Shape2D::rect(Vec2::new(20.0, 10.0), Color::WHITE).at(Vec2::new(100.0, 100.0)),
        Shape2D::circle(5.0, Color::WHITE).outlined(1.5),
        Shape2D::polygon(3, 8.0, Color::WHITE),
    ] {
        let id = tree.insert(shape);
        tree.attach(id, root).unwrap();
    }
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    let calls = h.render.calls();
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawRect { rect, .. } if *rect == Rect::new(90.0, 95.0, 20.0, 10.0))));
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawCircleOutline { center, radius, thickness, .. }
            if *center == Vec2::ZERO && *radius == 5.0 && *thickness == 1.5)));
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawRegularPolygon { sides: 3, radius, rotation, thickness: None, .. }
            if *radius == 8.0 && (*rotation + std::f32::consts::FRAC_PI_2).abs() < 1e-6)));
}

#[test]
fn a_shape_knows_what_it_covers() {
    let rect = Shape2D::rect(Vec2::new(20.0, 10.0), Color::WHITE);
    assert!(rect.contains_local(Vec2::new(9.0, -4.0)));
    assert!(!rect.contains_local(Vec2::new(11.0, 0.0)));
    let circle = Shape2D::circle(5.0, Color::WHITE);
    assert!(circle.contains_local(Vec2::new(3.0, 4.0)));
    assert!(!circle.contains_local(Vec2::new(4.0, 4.0)));
    assert_eq!(circle.local_rect(), Rect::new(-5.0, -5.0, 10.0, 10.0));
}

// --- Label2D --------------------------------------------------------

#[test]
fn a_label_aligns_its_text_on_its_origin() {
    let mut h = Harness::new();
    let width = h.render.measure_text("EMBER", 20.0).width;
    let label = Label2D::new("EMBER")
        .aligned(TextAlign::Center)
        .at(Vec2::new(400.0, 10.0));
    let mut label = label;
    label.font_size = 20.0;
    let tree = NodeTree::with_root(label);
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    let pos = h
        .render
        .calls()
        .iter()
        .find_map(|c| match c {
            RecordedCall::DrawText { text, pos, .. } if text == "EMBER" => Some(*pos),
            _ => None,
        })
        .expect("the label draws its text");
    assert!((pos.x - (400.0 - width / 2.0)).abs() < 1e-3, "{pos}");
    assert!(pos.y > 10.0, "the baseline is below the top: {pos}");
}

#[test]
fn labels_at_the_same_height_share_a_baseline() {
    let mut h = Harness::new();
    h.render.text_ink = true;
    for text in ["new game", "help", "EMBER"] {
        let tree = NodeTree::with_root(Label2D::new(text));
        tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    }
    let baselines: Vec<f32> = h
        .render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { pos, .. } => Some(pos.y),
            _ => None,
        })
        .collect();
    assert_eq!(baselines, [baselines[0]; 3]);
}

fn texts_drawn(h: &Harness) -> Vec<(String, Vec2)> {
    h.render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, pos, .. } => Some((text.clone(), *pos)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_line_break_starts_a_new_line_each_aligned_on_the_origin() {
    let mut h = Harness::new();
    let mut label = Label2D::new("Tea\nfor two").aligned(TextAlign::Center);
    label.font_size = 20.0;
    let wide = h.render.measure_text("for two", 20.0).width;
    let tree = NodeTree::with_root(label);
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    let drawn = texts_drawn(&h);
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    assert_eq!(drawn[0].0, "Tea");
    assert_eq!(drawn[1].0, "for two");
    assert!(
        (drawn[1].1.x + wide / 2.0).abs() < 1e-3,
        "centred: {drawn:?}"
    );
    assert!(
        (drawn[1].1.y - drawn[0].1.y - 25.0).abs() < 1e-3,
        "1.25 times the font size apart: {drawn:?}"
    );
}

#[test]
fn a_wrap_width_breaks_lines_at_spaces() {
    let mut h = Harness::new();
    let word = h.render.measure_text("lantern", 16.0).width;
    let label = Label2D::new("lantern lantern lantern\n\nmoon").wrapped(word * 2.5);
    let lines = label.lines(|s| h.render.measure_text(s, 16.0).width);
    assert_eq!(lines, ["lantern lantern", "lantern", "", "moon"]);
    let narrow = Label2D::new("longword yes").wrapped(1.0);
    assert_eq!(
        narrow.lines(|s| s.len() as f32 * 10.0),
        ["longword", "yes"],
        "a word wider than the wrap keeps a line of its own"
    );
    let off = Label2D::new("a b c");
    assert_eq!(off.lines(|_| 1e9), ["a b c"], "0: no wrapping");
    let tree = NodeTree::with_root(label);
    tree.draw(&mut ember_scene::DrawContext::new(&mut h.render));
    let drawn = texts_drawn(&h);
    assert_eq!(drawn.len(), 3, "the empty line draws nothing: {drawn:?}");
    assert!(
        (drawn[2].1.y - drawn[0].1.y - 3.0 * 20.0).abs() < 1e-3,
        "{drawn:?}"
    );
}

// --- Timer ----------------------------------------------------------

#[test]
fn a_timer_repeats_and_keeps_its_overshoot() {
    let mut t = Timer::new(1.0);
    assert!(!t.advance(5.0), "a stopped timer does not run");
    t.start();
    assert!(!t.advance(0.6));
    assert!(t.advance(0.6));
    assert!((t.time_left() - 0.8).abs() < 1e-5);
    assert!(!t.is_stopped());

    let mut once = Timer::new(0.5).once();
    once.start();
    assert!(once.advance(0.5));
    assert!(once.is_stopped());
    assert!(!once.advance(1.0));
}

#[test]
fn an_autostarting_timer_emits_timeout() {
    let fired: Arc<Mutex<Vec<ember_scene::NodeId>>> = Arc::default();
    let mut h = Harness::new();
    let mut tree = NodeTree::with_root(Timer::new(0.25).autostarting().named("Tick"));
    let timer = tree.root().unwrap();
    let log = fired.clone();
    tree.connect::<Timeout>(timer, move |_, t| log.lock().unwrap().push(t.node));
    for _ in 0..4 {
        tree.process(&mut h.servers(), 0.1);
    }
    // 0.4 s: one timeout, from the timer itself.
    assert_eq!(*fired.lock().unwrap(), vec![timer]);
}

// --- Camera2D -------------------------------------------------------

/// root (Node2D) → Player (Shape2D at `at`), Camera (following it).
fn followed(at: Vec2, camera: Camera2D) -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let player = tree.insert(
        Shape2D::rect(Vec2::splat(10.0), Color::WHITE)
            .named("Player")
            .at(at),
    );
    tree.attach(player, root).unwrap();
    let cam = tree.insert(camera.named("Camera").following("../Player"));
    tree.attach(cam, root).unwrap();
    tree
}

#[test]
fn a_camera_centres_the_view_on_what_it_follows() {
    let mut game = run(followed(Vec2::new(500.0, 300.0), Camera2D::new()));
    let view = game.tree.view().expect("the current camera sets a view");
    assert!(close(view.center, Vec2::new(500.0, 300.0)));
    game.draw();
    // An 800 × 600 canvas centred on (500, 300): the corner is (100, 0).
    let set = cameras(game.rendering().calls());
    assert!(
        set.iter()
            .any(|c| close(c.offset, Vec2::new(100.0, 0.0)) && c.zoom == 1.0),
        "{set:?}"
    );
    // Back to the screen camera after the world.
    assert_eq!(set.last(), Some(&Camera2d::IDENTITY));
}

#[test]
fn a_camera_keeps_to_its_limits_and_zooms() {
    let mut cam = Camera2D::new().limited(Vec2::ZERO, Vec2::new(1000.0, 400.0));
    cam.zoom = 2.0;
    let mut game = run(followed(Vec2::new(950.0, 0.0), cam));
    game.draw();
    // At zoom 2 the view is 400 × 300 world units: x stays at most
    // 1000 - 200, y at least 150.
    let set = cameras(game.rendering().calls());
    let world = set.iter().find(|c| c.zoom == 2.0).expect("the zoomed view");
    assert!(close(world.offset, Vec2::new(600.0, 0.0)), "{world:?}");
}

#[test]
fn a_smoothed_camera_glides_and_a_shake_moves_then_settles() {
    let mut cam = Camera2D::new();
    cam.smoothing = 5.0;
    let tree = followed(Vec2::new(100.0, 100.0), cam);
    let mut game = run(tree);
    let root = game.tree.root().unwrap();
    let player = game.tree.find(root, "Player").unwrap();
    game.tree
        .get_as_mut::<Shape2D>(player)
        .unwrap()
        .transform
        .position = Vec2::new(200.0, 100.0);
    game.process(0.1);
    let center = game.tree.view().unwrap().center;
    assert!(center.x > 100.0 && center.x < 200.0, "{center}");

    let cam = game.tree.find(root, "Camera").unwrap();
    game.tree
        .get_as_mut::<Camera2D>(cam)
        .unwrap()
        .shake(8.0, 0.2);
    game.process(0.016);
    assert_ne!(game.tree.view().unwrap().shake, Vec2::ZERO);
    for _ in 0..30 {
        game.process(0.016);
    }
    assert_eq!(game.tree.view().unwrap().shake, Vec2::ZERO);
}

#[test]
fn a_camera_that_is_not_current_or_gone_leaves_the_world_alone() {
    let mut cam = Camera2D::new();
    cam.current = false;
    let game = run(followed(Vec2::new(500.0, 300.0), cam));
    assert!(game.tree.view().is_none());

    let mut game = run(followed(Vec2::new(500.0, 300.0), Camera2D::new()));
    let root = game.tree.root().unwrap();
    let cam = game.tree.find(root, "Camera").unwrap();
    game.tree.remove(cam);
    game.process(0.016);
    assert!(game.tree.view().is_none(), "no camera ran: no view");
}

#[test]
fn the_pointer_is_read_through_the_view() {
    let mut game = run(followed(Vec2::new(500.0, 300.0), Camera2D::new()));
    game.draw(); // the viewport of the last frame drawn
    let seen: Arc<Mutex<Option<Vec2>>> = Arc::default();
    let out = seen.clone();
    let root = game.tree.root().unwrap();
    let probe = game.tree.insert(common::Script::new("probe", move |ctx| {
        *out.lock().unwrap() = Some(ctx.pointer_world());
    }));
    game.tree.attach(probe, root).unwrap();
    game.input_mut().mouse_pos = Vec2::new(400.0, 300.0);
    game.process(0.016);
    assert!(close(
        seen.lock().unwrap().unwrap(),
        Vec2::new(500.0, 300.0)
    ));
}

#[test]
fn any_screen_point_is_read_through_the_view() {
    let mut game = run(followed(Vec2::new(500.0, 300.0), Camera2D::new()));
    game.draw();
    let seen: Arc<Mutex<Vec<Vec2>>> = Arc::default();
    let out = seen.clone();
    let root = game.tree.root().unwrap();
    let probe = game.tree.insert(common::Script::new("probe", move |ctx| {
        *out.lock().unwrap() = vec![
            ctx.to_world(Vec2::new(400.0, 300.0)),
            ctx.to_world(Vec2::new(0.0, 0.0)),
            ctx.pointer_world(),
        ];
    }));
    game.tree.attach(probe, root).unwrap();
    game.input_mut().mouse_pos = Vec2::new(0.0, 0.0);
    game.process(0.016);
    let seen = seen.lock().unwrap();
    assert!(close(seen[0], Vec2::new(500.0, 300.0)), "the centre");
    assert!(close(seen[1], Vec2::new(100.0, 0.0)), "the corner");
    assert!(close(seen[2], seen[1]), "pointer_world agrees");
}

// --- Audio ----------------------------------------------------------

fn audio_calls(game: &ember_scene::SceneLoop<MockRenderer, MockAudio>) -> Vec<RecordedAudioCall> {
    game.audio().calls().to_vec()
}

#[test]
fn an_audio_player_loads_its_clip_and_autoplays() {
    let mut player = AudioPlayer::new("sfx/hit.wav");
    player.autoplay = true;
    player.volume = 0.5;
    let mut game = run(NodeTree::with_root(player));
    game.process(0.016);
    let calls = audio_calls(&game);
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, RecordedAudioCall::LoadClip(_)))
    );
    assert!(calls.iter().any(|c| matches!(c,
        RecordedAudioCall::Play { volume, .. } if *volume == 0.5)));
}

#[test]
fn music_fades_in_fades_out_and_stops_when_its_node_goes() {
    let mut music = MusicPlayer::new("music/theme.ogg");
    music.autoplay = true;
    music.fade_in = 0.5;
    music.fade_out = 0.25;
    let mut game = run(NodeTree::with_root(Node2D::new()));
    let root = game.tree.root().unwrap();
    let id = game.tree.insert(music);
    game.tree.attach(id, root).unwrap();

    game.process(0.016); // readied and started, silent
    game.process(0.25); // half way in
    let calls = audio_calls(&game);
    let sound = calls
        .iter()
        .find_map(|c| match c {
            RecordedAudioCall::PlayLooped { volume, sound, .. } => {
                assert_eq!(*volume, 0.0);
                Some(*sound)
            }
            _ => None,
        })
        .expect("the music starts");
    assert!(calls.iter().any(|c| matches!(c,
        RecordedAudioCall::SetVolume { sound: s, volume } if *s == sound && (*volume - 0.5).abs() < 1e-5)));

    game.tree.get_as_mut::<MusicPlayer>(id).unwrap().stop();
    game.process(0.3);
    game.process(0.3);
    assert!(audio_calls(&game).contains(&RecordedAudioCall::Stop(sound)));
    assert_eq!(game.tree.get_as::<MusicPlayer>(id).unwrap().sound(), None);

    // Started again, then the node is removed: the tree stops it.
    game.tree.get_as_mut::<MusicPlayer>(id).unwrap().play();
    game.process(0.016);
    let again: SoundId = game
        .tree
        .get_as::<MusicPlayer>(id)
        .unwrap()
        .sound()
        .unwrap();
    game.tree.remove(id);
    game.process(0.016);
    assert!(audio_calls(&game).contains(&RecordedAudioCall::Stop(again)));
}

// --- Textures behind tile maps and sprite sheets ---------------------

const SCENE: &str = r##"(
    format: 1,
    uid: "uid://library_test",
    nodes: [
        (name: "Map", class: "TileMap", properties: {
            "tile_set": String("tiles/ground.etileset"),
            "rows": Array([String("#")]),
        }),
        (name: "Spark", class: "AnimatedSprite", parent: ".", properties: {
            "frames": String("sprites/spark.esprites"),
        }),
    ],
)"##;

#[test]
fn tile_atlases_and_sprite_sheets_get_their_textures_in_ready() {
    let assets = assets();
    let mut tree = NodeTree::new();
    let classes = builtin_classes();
    let library = ember_scene::SceneLibrary::new(Some(&classes), Some(&assets));
    let root = library
        .instantiate(&PackedScene::from_ron(SCENE).unwrap(), &mut tree)
        .unwrap();
    tree.set_root(root);
    let mut game = run(tree);
    let root = game.tree.root().unwrap();
    assert!(
        game.tree
            .get_as::<TileMap>(root)
            .unwrap()
            .tile_set()
            .unwrap()
            .texture_id
            .is_some()
    );
    let spark = game.tree.find(root, "Spark").unwrap();
    assert!(
        game.tree
            .get_as::<AnimatedSprite>(spark)
            .unwrap()
            .frames()
            .unwrap()
            .texture_id
            .is_some()
    );
    game.draw();
    assert_eq!(
        sprites(game.rendering().calls()).len(),
        2,
        "a tile and a frame"
    );
}

// --- Scene files ----------------------------------------------------

const LIBRARY_SCENE: &str = r##"(
    format: 1,
    uid: "uid://library_classes",
    nodes: [
        (name: "Root", class: "Node"),
        (name: "Ball", class: "Shape2D", parent: ".", properties: {
            "shape": String("Circle"),
            "radius": Float(6.0),
            "filled": Bool(false),
        }),
        (name: "Score", class: "Label2D", parent: ".", properties: {
            "text": String("0"),
            "align": String("Right"),
        }),
        (name: "Tick", class: "Timer", parent: ".", properties: {
            "wait_time": Float(0.5),
            "one_shot": Bool(true),
        }),
        (name: "View", class: "Camera2D", parent: ".", properties: {
            "follow": String("../Ball"),
            "zoom": Float(2.0),
        }),
        (name: "Logo", class: "Sprite", parent: ".", properties: {
            "texture": String("art/pixel.png"),
            "flip_v": Bool(true),
        }),
        (name: "Hit", class: "AudioPlayer", parent: ".", properties: {
            "stream": String("sfx/hit.wav"),
        }),
        (name: "Theme", class: "MusicPlayer", parent: ".", properties: {
            "stream": String("music/theme.ogg"),
            "fade_in": Float(1.0),
        }),
    ],
)"##;

#[test]
fn every_library_class_loads_from_a_scene_file() {
    let classes = builtin_classes();
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(LIBRARY_SCENE)
        .unwrap()
        .instantiate(&classes, &mut tree)
        .unwrap();
    let get = |name: &str| tree.find(root, name).unwrap();
    let ball = tree.get_as::<Shape2D>(get("Ball")).unwrap();
    assert_eq!(
        (ball.shape, ball.radius, ball.filled),
        (ShapeKind::Circle, 6.0, false)
    );
    assert_eq!(
        tree.get_as::<Label2D>(get("Score")).unwrap().align,
        TextAlign::Right
    );
    let tick = tree.get_as::<Timer>(get("Tick")).unwrap();
    assert!(tick.one_shot && tick.wait_time == 0.5);
    let view = tree.get_as::<Camera2D>(get("View")).unwrap();
    assert_eq!((view.follow.as_str(), view.zoom), ("../Ball", 2.0));
    assert!(tree.get_as::<Sprite>(get("Logo")).unwrap().flip_v);
    assert_eq!(
        tree.get_as::<AudioPlayer>(get("Hit")).unwrap().stream,
        "sfx/hit.wav"
    );
    assert_eq!(
        tree.get_as::<MusicPlayer>(get("Theme")).unwrap().fade_in,
        1.0
    );

    // Saved back, then loaded again: the same properties.
    let saved = PackedScene::from_tree(&tree, root, &classes, "uid://library_classes")
        .unwrap()
        .to_ron();
    let mut again = NodeTree::new();
    let root2 = PackedScene::from_ron(&saved)
        .unwrap()
        .instantiate(&classes, &mut again)
        .unwrap();
    let ball = again.find(root2, "Ball").unwrap();
    assert_eq!(
        again.get_as::<Shape2D>(ball).unwrap().shape,
        ShapeKind::Circle
    );
    let _ = ClassDbNodes::instantiate_node(&classes, "Node").unwrap();
}

#[test]
fn layers_of_one_piece_start_in_the_same_frame_and_follow_their_volume() {
    let mut game = run(NodeTree::with_root(Node2D::new()));
    let root = game.tree.root().unwrap();
    let mut ids = Vec::new();
    for path in ["music/theme.ogg", "sfx/hit.wav"] {
        let mut layer = MusicPlayer::new(path);
        layer.autoplay = true;
        layer.sync = "night".into();
        let id = game.tree.insert(layer);
        game.tree.attach(id, root).unwrap();
        ids.push(id);
    }
    game.process(0.016);
    let clips: Vec<_> = audio_calls(&game)
        .iter()
        .filter_map(|c| match c {
            RecordedAudioCall::LoadClip(clip) => Some(*clip),
            _ => None,
        })
        .collect();
    assert_eq!(clips.len(), 2);
    let started = |g: &ember_scene::SceneLoop<MockRenderer, MockAudio>| {
        audio_calls(g)
            .iter()
            .filter(|c| matches!(c, RecordedAudioCall::PlayLooped { .. }))
            .count()
    };
    assert_eq!(started(&game), 2, "both were ready: both started");

    // A volume changed while it plays reaches the backend, once.
    game.tree.get_as_mut::<MusicPlayer>(ids[1]).unwrap().volume = 0.25;
    game.process(0.016);
    game.process(0.016);
    let sets = audio_calls(&game)
        .iter()
        .filter(|c| matches!(c, RecordedAudioCall::SetVolume { volume, .. } if *volume == 0.25))
        .count();
    assert_eq!(sets, 1);
}
