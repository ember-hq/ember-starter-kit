//! The player's dev console (v0.4 D2, ADR-098): on in a dev run
//! (`ember-player <folder>`), off in an export unless `game.eproject`
//! says `dev_console: true`; the key under Escape opens it, its lines
//! run in the game's scripts, and while it is open the game hears no
//! keys.

use ember::ProjectRun;
use ember::assets::project::MemorySource;
use ember::assets::storage::Storage;
use ember::input::{Input, InputSink, Key};
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};

const SCENE: &str = r#"(format: 1, uid: "uid://dev_console_main", nodes: [
    (name: "Main", class: "Node2D", script: "scripts/main.luau"),
])"#;
const SCRIPT: &str = "export = { jumps = 0 }\nfunction process(self, dt)\n  if input.pressed(\"jump\") then self.jumps += 1 end\nend\n";

fn project(dev_console: bool) -> MemorySource {
    let flag = if dev_console {
        ", dev_console: true"
    } else {
        ""
    };
    MemorySource::new()
        .with(
            "game.eproject",
            format!(
                r#"(format: 1, name: "Dev", slug: "dev-console-test", main_scene: "main.escene", actions: Some("actions.ron"){flag})"#
            ),
        )
        .with("main.escene", SCENE)
        .with("actions.ron", r#"(actions: [(name: "jump", keys: [Space])])"#)
        .with("scripts/main.luau", SCRIPT)
}

type Game = ember::scene::SceneLoop<MockRenderer, MockAudio>;

fn game(run: ProjectRun) -> Game {
    let (p, assets) = run.load().expect("the project loads");
    let saves = std::env::temp_dir().join(format!("ember-dev-console-{}", std::process::id()));
    let p = p.with_storage(Storage::in_dir("dev-console-test", &saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game
}

fn frame(game: &mut Game, input: Input) {
    game.set_input(input);
    game.process(1.0 / 60.0);
    game.draw();
}

fn press(game: &mut Game, key: Key, text: &str) {
    frame(
        game,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
}

#[test]
fn an_export_has_no_dev_console_unless_the_game_turns_it_on() {
    assert!(
        game(ProjectRun::embedded(project(false)))
            .dev_console()
            .is_none()
    );
    assert!(
        game(ProjectRun::embedded(project(true)))
            .dev_console()
            .is_some()
    );
    assert!(
        game(ProjectRun::embedded(project(false)).dev_run(true))
            .dev_console()
            .is_some()
    );
}

#[test]
fn the_key_under_escape_opens_it_and_its_lines_run_in_the_game() {
    let mut g = game(ProjectRun::embedded(project(false)).dev_run(true));
    press(&mut g, Key::Space, " ");
    press(&mut g, Key::Backquote, "`");
    assert!(g.dev_console().unwrap().open);
    // Space while it is open is typing, not the game's jump.
    press(&mut g, Key::Space, " ");
    frame(
        &mut g,
        Input {
            chars_typed: "root.jumps".chars().collect(),
            ..Input::default()
        },
    );
    assert_eq!(g.dev_console().unwrap().line, " root.jumps");
    press(&mut g, Key::Enter, "");
    let console = g.dev_console().unwrap();
    assert!(
        console.lines.iter().any(|(text, _)| text == "  1"),
        "one jump, before it opened: {:?}",
        console.lines
    );
    assert_eq!(console.history, ["root.jumps"]);
    // A mistake comes back with the line it is on.
    frame(
        &mut g,
        Input {
            chars_typed: "nope(".chars().collect(),
            ..Input::default()
        },
    );
    press(&mut g, Key::Enter, "");
    let (last, _) = g.dev_console().unwrap().lines.last().unwrap().clone();
    assert!(last.starts_with("  × console:1:"), "{last}");
    // Escape closes it; the keys are the game's again.
    press(&mut g, Key::Escape, "");
    assert!(!g.dev_console().unwrap().open);
    press(&mut g, Key::Space, " ");
    assert_eq!(g.run_console("root.jumps").value.as_deref(), Some("2"));
}
