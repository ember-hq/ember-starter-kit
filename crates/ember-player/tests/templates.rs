//! The editor's New Game templates (`crates/ember-editor/templates/`,
//! ADR-071) are projects the player runs as they are: each loads, runs
//! 60 frames with no script error, and the Platformer's player stands
//! on the floor, runs and jumps.

use ember::ProjectRun;
use ember::prelude::*;
use ember::scene::KinematicBody2D;
use ember::servers::{MockAudio, MockRenderer};

const TEMPLATES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ember-editor/templates");
const DT: f32 = 1.0 / 60.0;

type Game = ember::scene::SceneLoop<MockRenderer, MockAudio>;

fn start(template: &str) -> Game {
    let (p, assets) = ProjectRun::new(format!("{TEMPLATES}/{template}"))
        .load()
        .unwrap_or_else(|e| panic!("{template}: {e}"));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game
}

fn frame(game: &mut Game, down: &[&str], pressed: &[&str]) {
    let actions = &mut game.input_mut().actions;
    actions.down = down.iter().map(|s| s.to_string()).collect();
    actions.pressed = pressed.iter().map(|s| s.to_string()).collect();
    game.process(DT);
    game.physics_process(DT);
    game.draw();
}

fn no_errors(game: &mut Game, template: &str) {
    assert_eq!(
        game.tree.take_script_errors(),
        Vec::<String>::new(),
        "{template}"
    );
}

#[test]
fn every_template_runs_60_frames_without_an_error() {
    for template in ["empty", "platformer"] {
        let mut game = start(template);
        for _ in 0..60 {
            frame(&mut game, &[], &[]);
        }
        no_errors(&mut game, template);
        let root = game.tree.root().unwrap();
        assert!(game.tree.find(root, "Camera2D").is_some(), "{template}");
    }
}

#[test]
fn the_platformer_player_stands_runs_and_jumps() {
    let mut game = start("platformer");
    let root = game.tree.root().unwrap();
    let player = game.tree.find(root, "Player").unwrap();
    let body = |game: &Game| game.tree.get_as::<KinematicBody2D>(player).unwrap().clone();
    for _ in 0..30 {
        frame(&mut game, &[], &[]);
    }
    let rest = body(&game);
    assert!(rest.is_on_floor(), "lands on the floor");
    for _ in 0..30 {
        frame(&mut game, &["right"], &[]);
    }
    let ran = body(&game);
    assert!(
        ran.transform.position.x > rest.transform.position.x + 40.0,
        "runs right"
    );
    frame(&mut game, &["jump"], &["jump"]);
    for _ in 0..10 {
        frame(&mut game, &[], &[]);
    }
    assert!(
        body(&game).transform.position.y < ran.transform.position.y - 20.0,
        "jumps"
    );
    no_errors(&mut game, "platformer");
}
