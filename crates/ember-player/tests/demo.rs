//! The demo project plays on mocks with no game code: the built-in
//! classes, the tile sets and sprite frames attached by path, and their
//! textures loaded in `ready` (ADR-069), and two Luau scripts (ADR-068):
//! the flame walks and jumps, the coin counts pickups.

use ember::ProjectRun;
use ember::prelude::*;
use ember::scene::{Area2D, KinematicBody2D, Label2D, Particles2D, SceneLoop, Shape2D};
use ember::servers::{MockAudio, MockRenderer, RecordedCall};

const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/demo");

#[test]
fn the_demo_loads_with_the_builtin_classes() {
    let (p, _assets) = ProjectRun::new(DEMO).load().expect("the demo loads");
    assert_eq!(p.project.slug, "ember-player-demo");
    let root = p.tree.root().unwrap();
    for name in [
        "Word",
        "Ground",
        "Player",
        "Player/Body",
        "Player/Look",
        "Coin",
        "Coin/Pickup",
        "Coin/Spark",
        "Moon",
        "Moon/Glow",
        "Drift",
        "Drift/Firefly",
        "Drift/Firefly/Light",
        "LeftFlame",
        "LeftFlame/Embers",
        "RightFlame/Embers",
        "RightFlame",
        "Caption",
    ] {
        assert!(p.tree.find(root, name).is_some(), "{name}");
    }
    let word = p.tree.find(root, "Word").unwrap();
    assert!(p.tree.get_as::<TileMap>(word).unwrap().tile_set().is_some());
}

#[test]
fn the_demo_draws_textured_tiles_sprites_a_shape_and_text() {
    let (p, assets) = ProjectRun::new(DEMO).load().unwrap();
    let mut game = p
        .scene_loop(MockRenderer::new(), MockAudio::new())
        .with_assets(assets);
    assert!(game.init());
    game.process(1.0 / 60.0);
    game.draw();
    let calls = game.rendering().calls();
    let count = |f: &dyn Fn(&RecordedCall) -> bool| calls.iter().filter(|c| f(c)).count();
    // Three textures, all pixel art: loaded once each, drawn Nearest.
    let created: std::collections::BTreeSet<_> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::CreateTexture(id) => Some(id.raw()),
            _ => None,
        })
        .collect();
    let nearest: std::collections::BTreeSet<_> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::SetTextureFilter(id, ember::servers::TextureFilter::Nearest) => {
                Some(id.raw())
            }
            _ => None,
        })
        .collect();
    assert_eq!(created.len(), 3);
    assert_eq!(nearest, created);
    // EMBER is 53 lit cells, the ground 2 × 27, plus the spark's frame
    // and three flames (the player's look among them): every one a
    // textured sprite, no fallback colour. Collision shapes draw nothing.
    assert_eq!(
        count(&|c| matches!(c, RecordedCall::DrawSprite { .. })),
        53 + 54 + 1 + 3
    );
    assert_eq!(count(&|c| matches!(c, RecordedCall::DrawRect { .. })), 0);
    // The moon and the firefly; the embers have not started yet.
    assert_eq!(count(&|c| matches!(c, RecordedCall::DrawCircle { .. })), 2);
    assert_eq!(count(&|c| matches!(c, RecordedCall::DrawCircles { .. })), 0);
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawText { text, .. } if text == "arrows walk, space jumps")));
}

/// Walks the player right under gravity, as a game's controller would.
#[derive(Node, Default)]
#[class_name = "Walker"]
struct Walker {
    name: String,
    player: NodeId,
}

impl Node for Walker {
    fn physics_process(&mut self, dt: f32, ctx: &mut NodeContext) {
        if let Some(b) = ctx.tree().get_as_mut::<KinematicBody2D>(self.player) {
            b.velocity.y += 980.0 * dt;
            b.velocity.x = 90.0;
        }
        ctx.move_and_slide(self.player);
    }
}

#[test]
fn the_player_stands_on_the_ash_and_walks_into_the_coin() {
    let (p, assets) = ProjectRun::new(DEMO).load().unwrap();
    let mut game = p
        .scene_loop(MockRenderer::new(), MockAudio::new())
        .with_assets(assets);
    assert!(game.init());
    let root = game.tree.root().unwrap();
    let player = game.tree.find(root, "Player").unwrap();
    let coin = game.tree.find(root, "Coin").unwrap();
    let walker = game.tree.insert(Walker {
        name: "Walker".into(),
        player,
    });
    game.tree.attach(walker, root).unwrap();
    let overlapping = |game: &SceneLoop<MockRenderer, MockAudio>| {
        game.tree
            .get_as::<Area2D>(coin)
            .unwrap()
            .overlaps_body(player)
    };
    let mut touched = false;
    // 1.2 s at 90 px/s: from x = 110 past the coin at 210.
    for _ in 0..72 {
        game.physics_process(1.0 / 60.0);
        touched |= overlapping(&game);
    }
    let b = game.tree.get_as::<KinematicBody2D>(player).unwrap();
    assert!(b.is_on_floor(), "on the ash");
    assert!(
        (b.transform.position.y - 149.0).abs() < 0.01,
        "{:?}",
        b.transform.position
    );
    assert!(b.transform.position.x > 210.0);
    assert!(touched, "the coin saw the player pass");
}

#[test]
fn the_moon_glows_the_firefly_drifts_and_the_flames_throw_embers() {
    let (p, assets) = ProjectRun::new(DEMO).load().unwrap();
    let mut game = p
        .scene_loop(MockRenderer::new(), MockAudio::new())
        .with_assets(assets);
    assert!(game.init());
    let root = game.tree.root().unwrap();
    let firefly = game.tree.find(root, "Drift/Firefly").unwrap();
    let start = game.tree.global_position(firefly);
    for _ in 0..60 {
        game.process(1.0 / 60.0);
    }
    let moon = game.tree.find(root, "Moon").unwrap();
    let radius = game.tree.get_as::<Shape2D>(moon).unwrap().radius;
    assert!(
        radius > 9.0 && radius < 10.5,
        "half way up the glow: {radius}"
    );
    assert!(game.tree.global_position(firefly).distance(start) > 10.0);
    for flame in ["LeftFlame/Embers", "RightFlame/Embers"] {
        let embers = game.tree.find(root, flame).unwrap();
        let alive = game.tree.get_as::<Particles2D>(embers).unwrap().alive();
        assert_eq!(alive, 5, "{flame}: five a second");
    }
    game.draw();
    let calls = game.rendering().calls();
    let shapes = calls
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawCircle { .. }))
        .count();
    // Each emitter's embers are one batch (v0.3 U5).
    let batches: Vec<usize> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawCircles { circles, .. } => Some(circles.len()),
            _ => None,
        })
        .collect();
    assert_eq!(shapes, 2);
    assert_eq!(batches, [5, 5]);
}

#[test]
fn the_index_lists_the_demo() {
    let files = ember::project::index_files(std::path::Path::new(DEMO)).unwrap();
    assert_eq!(
        files,
        [
            "actions.ron",
            "art/flame.png",
            "art/spark.png",
            "art/tiles.png",
            "game.eproject",
            "scenes/main.escene",
            "scripts/coin.luau",
            "scripts/flame.luau",
            "sprites/spark.esprites",
            "tiles/ember.etileset",
            "uid_registry.ron"
        ]
    );
}

#[test]
fn the_scripted_flame_walks_to_the_coin_which_counts_and_hops() {
    let (p, assets) = ProjectRun::new(DEMO).load().unwrap();
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    let root = game.tree.root().unwrap();
    let player = game.tree.find(root, "Player").unwrap();
    let coin = game.tree.find(root, "Coin").unwrap();
    let caption = game.tree.find(root, "Caption").unwrap();
    let mut caught_at = None;
    // Hold right: from x = 110 to the coin at 210 at 90 px/s.
    for frame in 0..90 {
        game.input_mut().actions.down = vec!["right".into()];
        game.process(1.0 / 60.0);
        game.physics_process(1.0 / 60.0);
        let text = &game.tree.get_as::<Label2D>(caption).unwrap().text;
        if caught_at.is_none() && text == "coins: 1" {
            caught_at = Some(frame);
        }
    }
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
    let b = game.tree.get_as::<KinematicBody2D>(player).unwrap();
    assert!(b.is_on_floor(), "the script's gravity keeps it on the ash");
    assert!(b.transform.position.x > 210.0, "{:?}", b.transform.position);
    assert!(caught_at.is_some(), "the coin counted the pickup");
    let c = game.tree.get_as::<Area2D>(coin).unwrap();
    assert_eq!(c.transform.position.x, 60.0, "and hopped to its next spot");

    // Space jumps: up, then back on the ash.
    game.input_mut().actions.down = Vec::new();
    game.input_mut().actions.pressed = vec!["jump".into()];
    game.process(1.0 / 60.0);
    game.physics_process(1.0 / 60.0);
    game.input_mut().actions.pressed = Vec::new();
    for _ in 0..6 {
        game.process(1.0 / 60.0);
        game.physics_process(1.0 / 60.0);
    }
    let y = game
        .tree
        .get_as::<KinematicBody2D>(player)
        .unwrap()
        .transform
        .position
        .y;
    assert!(y < 140.0, "in the air: {y}");
    for _ in 0..90 {
        game.process(1.0 / 60.0);
        game.physics_process(1.0 / 60.0);
    }
    let b = game.tree.get_as::<KinematicBody2D>(player).unwrap();
    assert!(b.is_on_floor() && (b.transform.position.y - 149.0).abs() < 0.01);
}
