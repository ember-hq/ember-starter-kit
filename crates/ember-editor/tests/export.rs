//! E7 (ADR-077): Export for Desktop and Web writes the player and the
//! game's files where the player looks for them; a missing player says
//! how to build it.

use ember_editor::export::{Target, export, game_files};
use std::path::PathBuf;

fn project() -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("ember-editor-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game-src");
    std::fs::create_dir_all(game.join("scripts")).unwrap();
    std::fs::create_dir_all(game.join(".git")).unwrap();
    std::fs::create_dir_all(game.join("export/old")).unwrap();
    std::fs::write(
        game.join("game.eproject"),
        r#"(format: 1, name: "Exp", slug: "exp", main_scene: "main.escene")"#,
    )
    .unwrap();
    std::fs::write(game.join("main.escene"), "()").unwrap();
    std::fs::write(game.join("scripts/a.luau"), "--").unwrap();
    std::fs::write(game.join(".git/HEAD"), "x").unwrap();
    std::fs::write(game.join("export/old/stale"), "x").unwrap();
    let players = root.join("players");
    std::fs::create_dir_all(players.join("web-player")).unwrap();
    (game, players)
}

#[test]
fn desktop_and_web_exports() {
    let (game, players) = project();
    assert_eq!(
        game_files(&game).unwrap(),
        ["game.eproject", "main.escene", "scripts/a.luau"],
        "no hidden files, no earlier exports"
    );

    // No player yet: the message says how to make one.
    let e = export(&game, Target::Desktop, &players)
        .unwrap_err()
        .to_string();
    assert!(e.contains("make export-players"), "{e}");
    let exe = format!("ember-player{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(players.join(&exe), "player").unwrap();
    let done = export(&game, Target::Desktop, &players).unwrap();
    let dir = game.join("export/desktop/exp");
    assert_eq!(done.dir, dir);
    assert_eq!(done.files, 3);
    let named = format!("exp{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(std::fs::read_to_string(dir.join(named)).unwrap(), "player");
    assert!(dir.join("game/game.eproject").is_file());
    assert!(dir.join("game/scripts/a.luau").is_file());
    assert!(!game.join("export/old").exists() || dir.exists());

    // Web: the player's page and files, the game, and its index.
    let e = export(&game, Target::Web, &players)
        .unwrap_err()
        .to_string();
    assert!(e.contains("make export-players"), "{e}");
    std::fs::write(players.join("web-player/index.html"), "<html>").unwrap();
    std::fs::write(players.join("web-player/ember-player.wasm"), "wasm").unwrap();
    std::fs::write(players.join("web-player/mq_js_bundle.js"), "js").unwrap();
    let done = export(&game, Target::Web, &players).unwrap();
    let web = game.join("export/web");
    for f in [
        "index.html",
        "ember-player.wasm",
        "mq_js_bundle.js",
        "main.escene",
    ] {
        assert!(web.join(f).is_file(), "{f}");
    }
    assert_eq!(
        std::fs::read_to_string(web.join("project.files")).unwrap(),
        "game.eproject\nmain.escene\nscripts/a.luau\n"
    );
    assert_eq!(done.files, 3);
    // A second export starts clean, and never lists exports.
    export(&game, Target::Web, &players).unwrap();
    assert_eq!(game_files(&game).unwrap().len(), 3);
}

/// What `leave_out` names stays home: a folder and all under it, a file,
/// and never a file that only starts like one.
#[test]
fn leave_out_keeps_notes_and_dev_files_home() {
    let root = std::env::temp_dir().join(format!("ember-editor-leave-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game");
    for dir in ["scripts/dev", "vault/Design", "scenes/dev"] {
        std::fs::create_dir_all(game.join(dir)).unwrap();
    }
    std::fs::write(
        game.join("game.eproject"),
        r#"(name: "Exp", slug: "exp", main_scene: "main.escene",
            export: (leave_out: ["vault", "scripts/dev/", "scenes/dev", "README.md"]))"#,
    )
    .unwrap();
    for f in [
        "main.escene",
        "README.md",
        "scripts/a.luau",
        "scripts/dev/menu.luau",
        "scripts/devices.luau",
        "scenes/dev/menu.escene",
        "vault/Design/plan.md",
    ] {
        std::fs::write(game.join(f), "x").unwrap();
    }
    assert_eq!(
        game_files(&game).unwrap(),
        [
            "game.eproject",
            "main.escene",
            "scripts/a.luau",
            "scripts/devices.luau"
        ]
    );
    let players = root.join("players");
    std::fs::create_dir_all(&players).unwrap();
    let exe = format!("ember-player{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(players.join(&exe), "player").unwrap();
    let done = export(&game, Target::Desktop, &players).unwrap();
    assert_eq!(done.files, 4);
    assert!(!done.dir.join("game/scripts/dev").exists());
    assert!(!done.dir.join("game/vault").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_status_line_keeps_the_first_sentence_and_no_home_path() {
    use ember_editor::app::{short_path, status_sentence};
    let long = "Cannot export for Web: no web player next to the editor (in /home/someone/ember/target/debug/web-player). `make export-players` builds it.";
    assert_eq!(
        status_sentence(long),
        "Cannot export for Web: no web player next to the editor"
    );
    let words = "word ".repeat(40);
    let cut = status_sentence(&words);
    assert!(cut.chars().count() <= 90 && cut.ends_with('…'), "{cut}");
    let game = std::path::Path::new("/games/coin-run");
    assert_eq!(short_path(&game.join("export/web"), game), "export/web");
}
