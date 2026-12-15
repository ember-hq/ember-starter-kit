//! `SpriteFrames` and the `AnimatedSprite` node (ADR-057): the
//! `.esprites` file and its validation, frame timing, loop vs one-shot,
//! the finished signal and flag, speed scale, drawing, and `.escene`
//! round trips.

use ember_core::math::Rect;
use ember_core::{ClassDB, Color, MainLoop, Variant};
use ember_scene::prelude::*;
use ember_servers::{MockAudio, MockRenderer, RecordedCall, TextureId};
use glam::Vec2;
use std::sync::{Arc, Mutex};

const RED: Color = Color::new(0.8, 0.1, 0.1, 1.0);

const SHEET: &str = r#"(
    texture: "spirit.png",
    frame_size: (16.0, 24.0),
    columns: 4,
    spacing: 2.0,
    margin: 1.0,
    clips: [
        (name: "idle", frames: [0, 1, 2, 1], fps: 4.0),
        (name: "land", frames: [4, 5, 6], fps: 10.0, loop: false),
        (name: "glow", frames: [7], fps: 1.0, color: (1.0, 0.8, 0.2, 1.0)),
    ],
)"#;

/// Three clips at 4 fps (0.25 s a frame), no texture.
fn frames() -> Arc<SpriteFrames> {
    Arc::new(
        SpriteFrames::new()
            .with_frame_size(Vec2::new(10.0, 20.0))
            .with_clip(SpriteClip::new("walk", [0, 1, 2], 4.0).with_color(RED))
            .with_clip(SpriteClip::new("jump", [3, 4, 5], 4.0).once())
            .with_clip(SpriteClip::new("blink", [6, 7], 4.0)),
    )
}

fn sprite() -> AnimatedSprite {
    AnimatedSprite::new(frames())
}

// --- SpriteFrames file ---

#[test]
fn a_sheet_parses_with_defaults() {
    let set = SpriteFrames::from_ron(SHEET).unwrap();
    assert_eq!(set.texture, "spirit.png");
    assert_eq!(set.frame_size, Vec2::new(16.0, 24.0));
    assert_eq!((set.columns, set.spacing, set.margin), (4, 2.0, 1.0));
    let idle = set.clip("idle").unwrap();
    assert_eq!(idle.frames, [0, 1, 2, 1]);
    assert!(idle.looping, "clips loop by default");
    assert_eq!(idle.color, Color::WHITE);
    assert!(!set.clip("land").unwrap().looping);
    assert_eq!(
        set.clip("glow").unwrap().color,
        Color::new(1.0, 0.8, 0.2, 1.0)
    );
    assert!(set.clip("nope").is_none());
    assert_eq!(set.texture_id, None);

    let minimal = SpriteFrames::from_ron(
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [0], fps: 1.0)])"#,
    )
    .unwrap();
    assert_eq!((minimal.columns, minimal.texture.as_str()), (1, ""));
}

#[test]
fn a_sheet_writes_back_what_it_read() {
    let set = SpriteFrames::from_ron(SHEET).unwrap();
    let text = set.to_ron();
    assert!(text.contains("loop: false"), "{text}");
    assert!(
        !text.contains("loop: true"),
        "the default is not written: {text}"
    );
    assert_eq!(SpriteFrames::from_ron(&text).unwrap(), set);
}

#[test]
fn frame_regions_follow_columns_spacing_and_margin() {
    let set = SpriteFrames::from_ron(SHEET).unwrap();
    assert_eq!(set.region(0), Rect::new(1.0, 1.0, 16.0, 24.0));
    assert_eq!(set.region(1), Rect::new(19.0, 1.0, 16.0, 24.0));
    assert_eq!(set.region(5), Rect::new(19.0, 27.0, 16.0, 24.0), "row 1");
}

#[test]
fn bad_sheets_are_refused() {
    for text in [
        "(",
        r#"(clips: [])"#,
        r#"(frame_size: (0.0, 8.0), clips: [])"#,
        r#"(frame_size: (8.0, -1.0), clips: [])"#,
        r#"(frame_size: (8.0, 8.0), columns: 0, clips: [])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "", frames: [0], fps: 1.0)])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [], fps: 1.0)])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [0], fps: 0.0)])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [0], fps: -2.0)])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [0], fps: 1.0), (name: "a", frames: [1], fps: 1.0)])"#,
        r#"(frame_size: (8.0, 8.0), clips: [(name: "a", frames: [-1], fps: 1.0)])"#,
    ] {
        assert!(
            matches!(SpriteFrames::from_ron(text), Err(SceneError::Parse(_))),
            "{text}"
        );
    }
}

#[test]
fn sprite_frames_load_through_the_asset_server() {
    let dir = std::env::temp_dir().join(format!("ember-sprites-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("spirit.esprites"),
        r#"(frame_size: (8.0, 8.0), clips: [(name: "idle", frames: [0, 1], fps: 2.0)])"#,
    )
    .unwrap();
    let assets = ember_assets::AssetServer::new(&dir).unwrap();
    let handle = assets.load::<SpriteFrames>("spirit.esprites").unwrap();
    let mut set = handle.get().clone();
    assert_eq!(set.clip("idle").unwrap().frames, [0, 1]);
    let mut r = MockRenderer::new();
    set.load_texture(&assets, &mut r).unwrap();
    assert_eq!(set.texture_id, None, "no texture: nothing to load");
}

// --- Playback ---

#[test]
fn a_new_sprite_is_stopped_on_the_first_clip() {
    let s = sprite();
    assert!(!s.is_playing());
    assert_eq!(s.clip(), "");
    assert_eq!(
        s.current_clip().unwrap().name,
        "walk",
        "empty clip: the first"
    );
    assert_eq!((s.frame(), s.sheet_frame()), (0, Some(0)));
}

#[test]
fn frames_advance_at_the_clip_fps() {
    let mut s = sprite().playing("walk");
    s.advance(0.2);
    assert_eq!(s.frame(), 0, "not yet a quarter second");
    s.advance(0.05);
    assert_eq!(s.frame(), 1);
    // Small steps accumulate.
    for _ in 0..5 {
        s.advance(0.05);
    }
    assert_eq!(s.frame(), 2);
    assert_eq!(s.sheet_frame(), Some(2));
}

#[test]
fn a_looping_clip_wraps_even_on_a_long_frame() {
    let mut s = sprite().playing("walk");
    for _ in 0..3 {
        assert!(!s.advance(0.25));
    }
    assert_eq!(s.frame(), 0, "wrapped after three frames");
    assert!(!s.advance(0.25 * 3.0 * 1000.0 + 0.5), "a huge dt wraps too");
    assert_eq!(s.frame(), 2);
    assert!(s.is_playing() && !s.is_finished());
}

#[test]
fn a_one_shot_clip_stops_on_its_last_frame_and_finishes_once() {
    let mut s = sprite().playing("jump");
    assert!(!s.advance(0.25));
    assert!(!s.advance(0.25));
    assert_eq!(s.frame(), 2);
    assert!(!s.is_finished(), "the last frame shows for its full time");
    assert!(s.advance(0.25), "finishes now");
    assert!(s.is_finished());
    assert!(!s.is_playing());
    assert_eq!((s.frame(), s.sheet_frame()), (2, Some(5)));
    assert!(!s.advance(1.0), "only once");
    // A long dt finishes in one call.
    let mut t = sprite().playing("jump");
    assert!(t.advance(10.0));
    assert_eq!(t.frame(), 2);
}

#[test]
fn play_after_finishing_restarts_and_clears_the_flag() {
    let mut s = sprite().playing("jump");
    s.advance(10.0);
    assert!(s.play("jump"));
    assert!(!s.is_finished());
    assert_eq!(s.frame(), 0);
    assert!(s.is_playing());
}

#[test]
fn play_switches_resumes_or_carries_on() {
    let mut s = sprite().playing("walk");
    s.advance(0.3);
    assert_eq!(s.frame(), 1);
    assert!(s.play("walk"));
    assert_eq!(s.frame(), 1, "already playing: undisturbed");
    s.advance(0.2); // 0.05 + 0.2 = one more frame
    assert_eq!(s.frame(), 2, "frame time kept");

    s.pause();
    s.advance(1.0);
    assert_eq!(s.frame(), 2, "paused holds");
    s.play("walk");
    assert_eq!(s.frame(), 2, "resumes where it paused");

    assert!(s.play("blink"));
    assert_eq!((s.clip(), s.frame()), ("blink", 0));
    assert!(!s.play("fly"), "unknown clip");
    assert_eq!(s.clip(), "blink", "unchanged");

    s.advance(0.25);
    s.stop();
    assert!(!s.is_playing());
    assert_eq!(s.frame(), 0, "stop rewinds");
    s.set_frame(1);
    assert_eq!(s.sheet_frame(), Some(7));
    s.restart();
    assert!(s.is_playing());
    assert_eq!(s.frame(), 0);
}

#[test]
fn any_clip_name_is_taken_before_the_frames_load() {
    let mut s = AnimatedSprite::default();
    assert!(s.play("later"));
    assert!(!s.advance(1.0), "nothing to step yet");
    assert_eq!(s.sheet_frame(), None);
    s.set_frames(frames());
    assert!(s.current_clip().is_none(), "the set has no `later`");
}

#[test]
fn speed_scale_scales_time_and_zero_or_negative_holds() {
    let mut s = sprite().playing("walk");
    s.speed_scale = 2.0;
    s.advance(0.125);
    assert_eq!(s.frame(), 1);
    s.speed_scale = 0.5;
    s.advance(0.25);
    assert_eq!(s.frame(), 1, "half speed: half a frame");
    s.advance(0.25);
    assert_eq!(s.frame(), 2);
    for scale in [0.0, -1.0, f32::NAN] {
        s.speed_scale = scale;
        s.advance(5.0);
        assert_eq!(s.frame(), 2, "{scale}");
    }
}

// --- In a tree: the finished signal ---

#[test]
fn process_emits_animation_finished_for_a_one_shot() {
    let mut tree = NodeTree::with_root(sprite().named("Spirit").playing("jump"));
    let id = tree.root().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tree.connect::<AnimationFinished>(id, move |_, e| log.lock().unwrap().push(e.clone()));

    let mut l = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 100.0, 100.0),
    );
    assert!(l.init());
    for _ in 0..12 {
        l.process(0.1);
    }
    assert_eq!(
        *seen.lock().unwrap(),
        [AnimationFinished {
            node: id,
            clip: "jump".into()
        }],
        "once"
    );
    assert!(l.tree.get_as::<AnimatedSprite>(id).unwrap().is_finished());
}

#[test]
fn a_looping_clip_never_emits() {
    let mut tree = NodeTree::with_root(sprite().playing("walk"));
    let id = tree.root().unwrap();
    let seen = Arc::new(Mutex::new(0));
    let log = Arc::clone(&seen);
    tree.connect::<AnimationFinished>(id, move |_, _| *log.lock().unwrap() += 1);
    let mut l = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 100.0, 100.0),
    );
    l.init();
    for _ in 0..40 {
        l.process(0.1);
    }
    assert_eq!(*seen.lock().unwrap(), 0);
}

// --- Drawing ---

fn draw(s: AnimatedSprite) -> Vec<RecordedCall> {
    let tree = NodeTree::with_root(s);
    let mut r = MockRenderer::new();
    tree.draw(&mut DrawContext::new(&mut r));
    r.take_calls()
        .into_iter()
        .filter(|c| {
            matches!(
                c,
                RecordedCall::DrawRect { .. } | RecordedCall::DrawSprite { .. }
            )
        })
        .collect()
}

#[test]
fn without_a_texture_the_frame_is_a_clip_coloured_rect() {
    let mut s = sprite().at(Vec2::new(5.0, 6.0));
    s.transform.scale = Vec2::splat(2.0);
    s.tint = Color::new(1.0, 1.0, 1.0, 0.5);
    s.z = 2.0;
    assert_eq!(
        draw(s),
        [RecordedCall::DrawRect {
            rect: Rect::new(5.0, 6.0, 20.0, 40.0),
            color: Color::new(RED.r, RED.g, RED.b, 0.5),
            z: 2.0
        }]
    );
}

#[test]
fn with_a_texture_the_frame_draws_its_sheet_region() {
    let tex = TextureId::new(9);
    let set = Arc::new(SpriteFrames::from_ron(SHEET).unwrap().with_texture_id(tex));
    let mut s = AnimatedSprite::new(set).playing("land");
    s.advance(0.1); // frame 1 of `land` = sheet frame 5
    s.tint = RED;
    assert_eq!(
        draw(s.clone()),
        [RecordedCall::DrawSprite {
            texture: tex,
            dst: Rect::new(0.0, 0.0, 16.0, 24.0),
            src: Some(Rect::new(19.0, 27.0, 16.0, 24.0)),
            tint: RED,
            z: 0.0
        }]
    );
    s.flip_h = true;
    s.flip_v = true;
    let RecordedCall::DrawSprite { src, .. } = draw(s)[0].clone() else {
        panic!("a sprite")
    };
    assert_eq!(
        src,
        Some(Rect::new(35.0, 51.0, -16.0, -24.0)),
        "flips mirror the source"
    );
}

#[test]
fn no_set_unknown_clip_or_hidden_draws_nothing() {
    assert!(draw(AnimatedSprite::default()).is_empty());
    let mut unknown = sprite();
    unknown.set_property("clip", &Variant::String("fly".into()));
    assert!(draw(unknown).is_empty());
    let mut hidden = sprite();
    hidden.visible = false;
    assert!(draw(hidden).is_empty());
}

// --- .escene ---

fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    db.register_node::<AnimatedSprite>();
    db
}

const SCENE: &str = "(
    format: 1,
    uid: \"uid://spirit\",
    nodes: [
        (name: \"Spirit\", class: \"AnimatedSprite\", z: 2.0, properties: {
            \"clip\": String(\"idle\"),
            \"flip_h\": Bool(true),
            \"frames\": String(\"sprites/spirit.esprites\"),
            \"playing\": Bool(true),
            \"position\": Vec2(48.0, 96.0),
            \"speed_scale\": Float(1.5),
            \"tint\": Color(1.0, 0.9, 0.8, 1.0),
        }),
    ],
)";

#[test]
fn an_animated_sprite_loads_from_an_escene() {
    let scene = PackedScene::from_ron(SCENE).unwrap();
    let mut tree = NodeTree::new();
    let root = scene.instantiate(&classes(), &mut tree).unwrap();
    let s = tree.get_as::<AnimatedSprite>(root).unwrap();
    assert_eq!(s.name(), "Spirit");
    assert_eq!(s.frames_path, "sprites/spirit.esprites");
    assert_eq!(s.clip(), "idle");
    assert!(s.is_playing(), "playing: true autoplays");
    assert!(s.flip_h && !s.flip_v);
    assert_eq!(s.transform.position, Vec2::new(48.0, 96.0));
    assert_eq!(s.speed_scale, 1.5);
    assert_eq!(s.tint, Color::new(1.0, 0.9, 0.8, 1.0));
    assert_eq!(s.transform.scale, Vec2::ONE);
    assert_eq!(s.z(), 2.0);

    // The game resolves the frames after instantiating.
    let set = Arc::new(SpriteFrames::from_ron(SHEET).unwrap());
    let s = tree.get_as_mut::<AnimatedSprite>(root).unwrap();
    s.set_frames(set);
    s.advance(0.25 / 1.5);
    assert_eq!(s.frame(), 1);
}

#[test]
fn an_animated_sprite_round_trips_through_resave_and_from_tree() {
    let db = classes();
    let scene = PackedScene::from_ron(SCENE).unwrap();
    let mut tree = NodeTree::new();
    let tracked = scene.instantiate_tracked(&db, &mut tree).unwrap();
    let root = tracked.root;
    let resaved = scene.resave(&tree, root, &db, &tracked.origins).unwrap();
    assert_eq!(
        resaved.to_ron(),
        scene.to_ron(),
        "unchanged resave is lossless"
    );

    {
        let s = tree.get_as_mut::<AnimatedSprite>(root).unwrap();
        s.set_frames(frames());
        s.play("blink");
        s.set_frame(1);
        s.pause();
        s.transform.scale = Vec2::new(-1.0, 2.0);
        s.visible = false;
    }
    let saved = PackedScene::from_tree(&tree, root, &db, "uid://spirit").unwrap();
    let mut back = NodeTree::new();
    let id = saved.instantiate(&db, &mut back).unwrap();
    let s = back.get_as::<AnimatedSprite>(id).unwrap();
    assert_eq!((s.clip(), s.frame(), s.is_playing()), ("blink", 1, false));
    assert_eq!(s.transform.scale, Vec2::new(-1.0, 2.0));
    assert!(!s.visible);
    assert_eq!(s.z(), 2.0);
    assert!(s.flip_h);
    assert_eq!(s.frames_path, "sprites/spirit.esprites");
    // And that save resaves byte for byte.
    let mut again = NodeTree::new();
    let t2 = saved.instantiate_tracked(&db, &mut again).unwrap();
    let r2 = saved.resave(&again, t2.root, &db, &t2.origins).unwrap();
    assert_eq!(r2.to_ron(), saved.to_ron());
}

#[test]
fn bad_property_values_are_ignored_not_fatal() {
    let mut s = sprite();
    assert!(!s.set_property("frame", &Variant::Int(-1)));
    assert!(!s.set_property("frame", &Variant::String("2".into())));
    assert!(!s.set_property("clip", &Variant::Int(3)));
    assert!(!s.set_property("tint", &Variant::Vec2(Vec2::ONE)));
    assert!(!s.set_property("nope", &Variant::Nil));
    assert_eq!(s.frame(), 0);
    assert!(s.set_property("z", &Variant::Int(4)));
    assert_eq!(s.z(), 4.0);
    assert_eq!(s.property_list().len(), 15);
    for key in s.property_list() {
        assert!(s.get_property(key).is_some(), "{key}");
    }
}

#[test]
fn a_centred_sprite_turns_about_its_middle() {
    // Frames are 10 × 20: top-left by default, centred on request,
    // `offset` on top of either (v0.3 U3).
    let mut s = sprite();
    assert_eq!(s.local_rect(), Some(Rect::new(0.0, 0.0, 10.0, 20.0)));
    assert!(s.set_property("centered", &Variant::Bool(true)));
    assert_eq!(s.local_rect(), Some(Rect::new(-5.0, -10.0, 10.0, 20.0)));
    assert!(s.set_property("offset", &Variant::Vec2(Vec2::new(1.0, 2.0))));
    assert_eq!(s.local_rect(), Some(Rect::new(-4.0, -8.0, 10.0, 20.0)));
    assert_eq!(s.get_property("centered"), Some(Variant::Bool(true)));
    assert_eq!(
        s.local_bounds(),
        s.local_rect(),
        "the editor picks the same rect"
    );
}
