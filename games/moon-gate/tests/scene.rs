//! Moon Gate on mocks (`SceneLoop`, ADR-052 actions, ADR-054 scene
//! change): keys move the spirit, the pieces follow the rules, and
//! passing the gate leads to the next level. Moves animate
//! without ever holding input back, and play their sounds.

use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer, RecordedAudioCall, RecordedCall};
use moon_gate::Dir;
use moon_gate::anim::Cue;
use moon_gate::menu::LevelSelect;
use moon_gate::scene::{self, Courtyard, Gate, LEVEL_FILES, Lantern, Spirit, Stone};

type Game = SceneLoop<MockRenderer, MockAudio>;

fn game(index: usize) -> Game {
    let mut g = SceneLoop::new(
        scene::level_tree(index).unwrap(),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, scene::CANVAS.x, scene::CANVAS.y),
    )
    .with_class_db(scene::classes())
    .with_action_map(scene::action_map());
    assert!(g.init());
    g
}

/// One frame with `key` pressed, then one with nothing (a fresh edge).
fn press(g: &mut Game, key: Key) {
    g.set_input(Input {
        keys_pressed: vec![key],
        keys_down: vec![key],
        ..Default::default()
    });
    g.process(1.0 / 60.0);
    g.set_input(Input::default());
    g.process(1.0 / 60.0);
}

fn key(dir: Dir) -> Key {
    match dir {
        Dir::Up => Key::Up,
        Dir::Down => Key::Down,
        Dir::Left => Key::Left,
        Dir::Right => Key::Right,
    }
}

fn courtyard(g: &Game) -> &Courtyard {
    g.tree.get_as::<Courtyard>(g.tree.root().unwrap()).unwrap()
}

fn node<'a, T: Node>(g: &'a Game, name: &str) -> &'a T {
    let root = g.tree.root().unwrap();
    g.tree
        .get_as::<T>(g.tree.find(root, name).unwrap())
        .unwrap()
}

fn solve(g: &Game) -> Vec<Dir> {
    moon_gate::solve(courtyard(g).game.as_ref().unwrap().level()).unwrap()
}

fn index_of(id: &str) -> usize {
    LEVEL_FILES.iter().position(|f| f.id == id).unwrap()
}

/// Frames with no input until the running move has finished animating.
fn settle(g: &mut Game) {
    for _ in 0..240 {
        if !courtyard(g).is_animating() {
            return;
        }
        g.set_input(Input::default());
        g.process(1.0 / 60.0);
    }
    panic!("the motion never ended");
}

/// The sound cues played since call `*seen` of the mock audio, read
/// back from its clip ids; moves `*seen` to the end.
fn cues(g: &Game, seen: &mut usize) -> Vec<Cue> {
    let kit = courtyard(g).kit.clone().expect("the kit is made in ready");
    let all = [
        Cue::Step,
        Cue::Push,
        Cue::Teleport,
        Cue::Gate,
        Cue::Win,
        Cue::Light(0),
        Cue::Light(1),
        Cue::Light(2),
        Cue::Light(3),
        Cue::Light(4),
    ];
    let calls = &g.audio().calls()[*seen..];
    *seen += calls.len();
    calls
        .iter()
        .filter_map(|call| match call {
            RecordedAudioCall::Play { clip, .. } => all
                .into_iter()
                .find(|&cue| kit.sounds.clip(cue).map(|(c, _)| c) == Some(*clip)),
            _ => None,
        })
        .collect()
}

#[test]
fn ready_reads_the_level_and_places_the_pieces() {
    let g = game(0);
    let c = courtyard(&g);
    assert_eq!(
        (c.id(), c.title.as_str(), c.par),
        ("1-01", "First Light", 3)
    );
    assert!(c.error.is_none());
    assert_eq!(c.game.as_ref().unwrap().moves(), 0);
    assert_eq!(
        node::<Spirit>(&g, "Spirit").position,
        Vec2::new(120.0, 208.0)
    );
    assert!(!node::<Lantern>(&g, "Lantern").lit);
    assert!(!node::<Gate>(&g, "Gate").open);
}

#[test]
fn a_key_slides_the_spirit_and_lights_the_lantern() {
    let mut g = game(0);
    press(&mut g, Key::Right);
    // Slides to the cell left of the lantern, which lights; the gate opens.
    assert_eq!(
        node::<Spirit>(&g, "Spirit").position,
        Vec2::new(264.0, 208.0)
    );
    assert!(node::<Lantern>(&g, "Lantern").lit);
    assert!(node::<Gate>(&g, "Gate").open);
    assert_eq!(courtyard(&g).game.as_ref().unwrap().moves(), 1);
    // A blocked move is not counted; WASD works too.
    press(&mut g, Key::D);
    assert_eq!(courtyard(&g).game.as_ref().unwrap().moves(), 1);
    // Undo and restart put the pieces back.
    press(&mut g, Key::Z);
    assert_eq!(
        node::<Spirit>(&g, "Spirit").position,
        Vec2::new(120.0, 208.0)
    );
    assert!(!node::<Lantern>(&g, "Lantern").lit);
    press(&mut g, Key::Down);
    press(&mut g, Key::R);
    assert_eq!(
        node::<Spirit>(&g, "Spirit").position,
        Vec2::new(120.0, 208.0)
    );
    assert_eq!(courtyard(&g).game.as_ref().unwrap().moves(), 0);
}

#[test]
fn a_push_moves_the_stone_node() {
    let mut g = game(index_of("2-01"));
    let before: Vec<Vec2> = ["Stone1", "Stone2"]
        .iter()
        .map(|n| node::<Stone>(&g, n).position)
        .collect();
    press(&mut g, Key::Up); // the spirit pushes the stone above it
    let after: Vec<Vec2> = ["Stone1", "Stone2"]
        .iter()
        .map(|n| node::<Stone>(&g, n).position)
        .collect();
    assert_ne!(before, after);
    assert!(after.contains(&Vec2::new(96.0, 256.0)), "{after:?}");
}

#[test]
fn every_level_plays_through_to_the_next() {
    let mut g = game(0);
    for (i, file) in LEVEL_FILES.iter().enumerate() {
        assert_eq!(courtyard(&g).id(), file.id);
        for dir in solve(&g) {
            assert!(!courtyard(&g).game.as_ref().unwrap().is_won());
            press(&mut g, key(dir));
        }
        let c = courtyard(&g);
        let played = c.game.as_ref().unwrap();
        assert!(
            played.is_won() && played.within_par(c.par as usize),
            "{}",
            file.id
        );
        // Moves after the win do nothing; Enter changes the scene.
        press(&mut g, Key::Left);
        assert_eq!(courtyard(&g).id(), file.id);
        press(&mut g, Key::Enter);
        assert!(g.take_scene_error().is_none());
        let Some(next) = LEVEL_FILES.get(i + 1) else {
            // After the last level: the level select, on that level.
            let root = g.tree.root().unwrap();
            let select = g.tree.get_as::<LevelSelect>(root).unwrap();
            assert_eq!(select.selected, i);
            return;
        };
        assert_eq!(courtyard(&g).id(), next.id);
        assert_eq!(courtyard(&g).game.as_ref().unwrap().moves(), 0);
    }
    unreachable!("the last level leads to the level select");
}

#[test]
fn the_board_and_hud_draw() {
    let mut g = game(0);
    g.rendering_mut().clear_calls();
    g.draw();
    let calls = g.rendering().calls();
    let atlas = courtyard(&g).kit.as_ref().unwrap().tiles.texture_id;
    assert!(atlas.is_some(), "the atlas is painted and uploaded");
    // The board: one atlas sprite per cell, painted in code.
    let cells = calls
        .iter()
        .filter(
            |c| matches!(c, RecordedCall::DrawSprite { texture, .. } if Some(*texture) == atlas),
        )
        .count();
    assert_eq!(cells, 7 * 5, "one atlas sprite per board cell");
    // The spirit's idle frame is a sprite too.
    assert!(
        calls
            .iter()
            .filter(|c| matches!(c, RecordedCall::DrawSprite { .. }))
            .count()
            > 7 * 5
    );
    let texts: Vec<String> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("First Light")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "moves 0 / par 3"), "{texts:?}");
}

#[test]
fn escape_goes_back_to_the_level_select() {
    let mut g = game(1);
    press(&mut g, Key::Escape);
    assert!(!g.tree.quit_requested());
    let root = g.tree.root().unwrap();
    assert_eq!(g.tree.get_as::<LevelSelect>(root).unwrap().selected, 1);
}

// --- Animation and sound ------------------------------------------------------

#[test]
fn the_kit_is_made_once_and_handed_to_the_next_level() {
    let mut g = game(0);
    let textures = |g: &Game| {
        g.rendering()
            .calls()
            .iter()
            .filter(|c| matches!(c, RecordedCall::CreateTexture(_)))
            .count()
    };
    // Board atlas, spirit frames, flame frames.
    assert_eq!(textures(&g), 3);
    let loads = g
        .audio()
        .calls()
        .iter()
        .filter(|c| matches!(c, RecordedAudioCall::LoadClip(_)))
        .count();
    assert_eq!(loads, moon_gate::sound::CLIPS.len());
    let kit = courtyard(&g).kit.clone().unwrap();
    for dir in solve(&g) {
        press(&mut g, key(dir));
    }
    press(&mut g, Key::Enter);
    assert_eq!(courtyard(&g).id(), "1-02");
    assert!(std::sync::Arc::ptr_eq(
        courtyard(&g).kit.as_ref().unwrap(),
        &kit
    ));
    assert_eq!(textures(&g), 3, "no texture made twice");
}

#[test]
fn a_move_animates_then_comes_to_rest() {
    let mut g = game(0);
    press(&mut g, Key::Right);
    // The rules moved at once; the view is on its way.
    let c = courtyard(&g);
    assert!(c.is_animating());
    let spirit = node::<Spirit>(&g, "Spirit");
    assert_eq!(spirit.position, Vec2::new(264.0, 208.0));
    assert!(
        spirit.offset.x < 0.0,
        "drawn behind its cell: {:?}",
        spirit.offset
    );
    assert!(node::<Lantern>(&g, "Lantern").lit);
    assert!(node::<Lantern>(&g, "Lantern").dark, "not reached yet");
    assert!(node::<Gate>(&g, "Gate").open);
    assert!(node::<Gate>(&g, "Gate").opening < 1.0);
    settle(&mut g);
    let spirit = node::<Spirit>(&g, "Spirit");
    assert_eq!(spirit.offset, Vec2::ZERO);
    assert_eq!(spirit.scale, 1.0);
    assert!(!node::<Lantern>(&g, "Lantern").dark);
    assert_eq!(node::<Gate>(&g, "Gate").opening, 1.0);
}

/// Input is never held back: a move pressed the very next frame plays at
/// once, the first one's animation is skipped to its end.
#[test]
fn animation_never_blocks_input() {
    let mut g = game(0);
    let solution = solve(&g);
    for (i, &dir) in solution.iter().enumerate() {
        // One frame per move, no settling in between.
        g.set_input(Input {
            keys_pressed: vec![key(dir)],
            keys_down: vec![key(dir)],
            ..Default::default()
        });
        g.process(1.0 / 60.0);
        assert_eq!(courtyard(&g).game.as_ref().unwrap().moves(), i + 1);
        g.set_input(Input::default());
    }
    assert!(courtyard(&g).game.as_ref().unwrap().is_won());
    // Undo and restart interrupt too, and snap the view to the rules.
    let mut g = game(0);
    press(&mut g, Key::Right);
    assert!(courtyard(&g).is_animating());
    press(&mut g, Key::Z);
    assert!(!courtyard(&g).is_animating());
    assert_eq!(node::<Spirit>(&g, "Spirit").offset, Vec2::ZERO);
    assert!(!node::<Lantern>(&g, "Lantern").lit);
    press(&mut g, Key::Down);
    press(&mut g, Key::R);
    assert!(!courtyard(&g).is_animating());
    assert_eq!(
        node::<Spirit>(&g, "Spirit").position,
        Vec2::new(120.0, 208.0)
    );
}

#[test]
fn a_pushed_stone_slides_to_its_cell() {
    let mut g = game(index_of("2-01"));
    let mut seen = g.audio().calls().len();
    press(&mut g, Key::Up);
    let moving: Vec<Vec2> = ["Stone1", "Stone2"]
        .iter()
        .map(|n| node::<Stone>(&g, n).offset)
        .collect();
    assert!(moving.iter().any(|o| *o != Vec2::ZERO), "{moving:?}");
    settle(&mut g);
    for n in ["Stone1", "Stone2"] {
        assert_eq!(node::<Stone>(&g, n).offset, Vec2::ZERO);
    }
    assert_eq!(cues(&g, &mut seen), vec![Cue::Push]);
}

#[test]
fn moves_play_their_sounds() {
    let mut g = game(0);
    let mut seen = g.audio().calls().len();
    // 1-01: right lights the lantern on the way and opens the gate.
    press(&mut g, Key::Right);
    settle(&mut g);
    assert_eq!(
        cues(&g, &mut seen),
        vec![Cue::Step, Cue::Light(0), Cue::Gate]
    );
    // A blocked move is silent.
    press(&mut g, Key::Right);
    settle(&mut g);
    assert!(cues(&g, &mut seen).is_empty());
    // The rest of the solution ends on the win.
    press(&mut g, Key::Z);
    let mut seen = g.audio().calls().len();
    for dir in solve(&g) {
        press(&mut g, key(dir));
        settle(&mut g);
    }
    let heard = cues(&g, &mut seen);
    assert_eq!(heard.last(), Some(&Cue::Win), "{heard:?}");
    assert!(heard.contains(&Cue::Gate));
}

#[test]
fn a_skipped_motion_still_sounds_its_gate_and_win() {
    let mut g = game(0);
    let mut seen = g.audio().calls().len();
    press(&mut g, Key::Right); // the gate opens mid-slide...
    press(&mut g, Key::Z); // ...and undo skips the rest at once
    let heard = cues(&g, &mut seen);
    assert_eq!(heard, vec![Cue::Step, Cue::Gate], "the light is dropped");
}

#[test]
fn every_level_is_won_in_par_with_its_sounds() {
    for (i, file) in LEVEL_FILES.iter().enumerate() {
        let mut g = game(i);
        let mut seen = g.audio().calls().len();
        let moves = solve(&g);
        for dir in &moves {
            press(&mut g, key(*dir));
            settle(&mut g);
        }
        let c = courtyard(&g);
        let played = c.game.as_ref().unwrap();
        assert!(played.within_par(c.par as usize), "{}", file.id);
        let heard = cues(&g, &mut seen);
        // A slide after a warp out of a pool is a step of its own.
        let count = |cue| heard.iter().filter(|c| **c == cue).count();
        let steps = count(Cue::Step);
        let most = moves.len() + count(Cue::Teleport);
        assert!(steps >= 1 && steps <= most, "{}: {heard:?}", file.id);
        assert_eq!(heard.last(), Some(&Cue::Win), "{}", file.id);
        if file.id.starts_with('2') {
            assert!(heard.contains(&Cue::Push), "{}: stones are pushed", file.id);
        }
        if file.id.starts_with('3') {
            assert!(heard.contains(&Cue::Teleport), "{}: pools warp", file.id);
        }
        // Every lantern lit by the end.
        for (_, id) in &c.layout.lanterns {
            assert!(g.tree.get_as::<Lantern>(*id).unwrap().lit, "{}", file.id);
        }
    }
}
