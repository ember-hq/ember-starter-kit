//! A loaded project can save to a folder of its own
//! (`LoadedProject::with_storage`): two games given two folders don't
//! share a save, and neither touches the player's save folder.

use ember::ProjectRun;
use ember::assets::storage::Storage;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};
use std::path::{Path, PathBuf};

const PROJECT: &str =
    r#"(format: 1, name: "Own Save", slug: "own-save-test", main_scene: "scenes/main.escene")"#;
const SCENE: &str = r#"(format: 1, uid: "uid://own_save_main", nodes: [
    (name: "Main", class: "Node2D", script: "scripts/main.luau"),
])"#;
const SCRIPT: &str = r#"
function ready(self)
  storage.set("runs", storage.get("runs", 0) + 1)
end
"#;

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn play(project: &Path, saves: &Path) {
    let (p, assets) = ProjectRun::new(project).load().expect("the project loads");
    let p = p.with_storage(Storage::in_dir("own-save-test", saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game.process(1.0 / 60.0);
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
}

#[test]
fn each_game_saves_in_the_folder_it_was_given() {
    let base: PathBuf = std::env::temp_dir().join(format!("ember-own-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let project = base.join("game");
    write(&project, "game.eproject", PROJECT);
    write(&project, "scenes/main.escene", SCENE);
    write(&project, "scripts/main.luau", SCRIPT);
    let (a, b) = (base.join("a"), base.join("b"));
    play(&project, &a);
    play(&project, &a);
    play(&project, &b);
    assert_eq!(
        std::fs::read_to_string(a.join("runs.ron")).unwrap(),
        "Int(2)"
    );
    assert_eq!(
        std::fs::read_to_string(b.join("runs.ron")).unwrap(),
        "Int(1)"
    );
    assert!(
        !ember::assets::storage::saves_dir("own-save-test").exists(),
        "the player's folder is untouched"
    );
    let _ = std::fs::remove_dir_all(&base);
}
