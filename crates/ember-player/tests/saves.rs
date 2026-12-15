//! A played project's scripts save under its slug (v0.3 U1): `storage`
//! writes to `$EMBER_SAVE_HOME/<slug>/<key>.ron`, and the next run
//! reads it back. Its own test binary: it sets `EMBER_SAVE_HOME`.

use ember::ProjectRun;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};
use std::path::{Path, PathBuf};

const PROJECT: &str = r#"(
    format: 1,
    name: "Save Test",
    slug: "save-test",
    main_scene: "scenes/main.escene",
)
"#;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://save_test_main",
    nodes: [
        (name: "Main", class: "Node2D", script: "scripts/main.luau"),
    ],
)
"#;

/// Counts the runs: each one reads the last count and saves one more.
const SCRIPT: &str = r#"
function ready(self)
  local runs = storage.get("runs", 0) + 1
  storage.set("runs", runs)
  print("run " .. runs)
end
"#;

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn play(project: &Path) {
    let (p, assets) = ProjectRun::new(project).load().expect("the project loads");
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game.process(1.0 / 60.0);
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
}

#[test]
fn a_played_project_saves_under_its_slug_and_reads_it_next_run() {
    let base: PathBuf =
        std::env::temp_dir().join(format!("ember-player-saves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = base.join("game");
    let saves = base.join("saves");
    write(&project, "game.eproject", PROJECT);
    write(&project, "scenes/main.escene", SCENE);
    write(&project, "scripts/main.luau", SCRIPT);
    // SAFETY: the only test in this binary, so no other thread reads
    // the environment meanwhile.
    unsafe { std::env::set_var("EMBER_SAVE_HOME", &saves) };

    play(&project);
    let file = saves.join("save-test").join("runs.ron");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Int(1)");
    play(&project);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Int(2)");

    let _ = std::fs::remove_dir_all(&base);
}
