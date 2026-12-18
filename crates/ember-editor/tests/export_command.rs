//! `ember-editor export` (ADR-077): File > Export with no window, for CI.
//! The command is run as a program, on a copy of the player's demo in a
//! temporary folder, with fake players in `EMBER_PLAYER_DIR`; a last test
//! uses the real `ember-player` when it is built next to the editor.

use ember_editor::cli::Command;
use ember_editor::export::{Target, game_files};
use std::path::{Path, PathBuf};
use std::process::Output;

/// A fresh temporary folder for `name`.
fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ember-export-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()));
        } else {
            std::fs::copy(&path, to.join(entry.file_name())).unwrap();
        }
    }
}

/// A copy of `crates/ember-player/demo` in `root/demo`, with notes its
/// `leave_out` keeps home.
fn demo(root: &Path) -> PathBuf {
    let game = root.join("demo");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../ember-player/demo"),
        &game,
    );
    let file = game.join("game.eproject");
    let text = std::fs::read_to_string(&file).unwrap();
    let text = text.replace(
        "main_scene:",
        "export: (leave_out: [\"notes\"]),\n    main_scene:",
    );
    std::fs::write(&file, text).unwrap();
    std::fs::create_dir_all(game.join("notes")).unwrap();
    std::fs::write(game.join("notes/plan.md"), "secret").unwrap();
    game
}

/// Fake players: export only copies them.
fn fake_players(root: &Path) -> PathBuf {
    let players = root.join("players");
    std::fs::create_dir_all(players.join("web-player")).unwrap();
    let exe = format!("ember-player{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(players.join(exe), "player").unwrap();
    for f in ["index.html", "ember-player.wasm", "mq_js_bundle.js"] {
        std::fs::write(players.join("web-player").join(f), f).unwrap();
    }
    players
}

fn export(players: Option<&Path>, args: &[&str]) -> Output {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_ember-editor"));
    command.arg("export").args(args);
    match players {
        Some(dir) => command.env("EMBER_PLAYER_DIR", dir),
        None => command.env_remove("EMBER_PLAYER_DIR"),
    };
    command.output().expect("ember-editor runs")
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

#[test]
fn the_arguments_parse() {
    let parse = |list: &[&str]| Command::parse(&args(list)).expect("a command");
    assert_eq!(
        parse(&["export", "game", "--desktop"]),
        Ok(Command::Export {
            project: "game".into(),
            target: Target::Desktop,
            out: None
        })
    );
    assert_eq!(
        parse(&["export", "--web", "-o", "dist/web", "game"]),
        Ok(Command::Export {
            project: "game".into(),
            target: Target::Web,
            out: Some("dist/web".into())
        })
    );
    assert_eq!(
        parse(&["export", "--web"]),
        Ok(Command::Export {
            project: ".".into(),
            target: Target::Web,
            out: None
        }),
        "the folder is here by default, as check's"
    );
    assert!(matches!(parse(&["export", "--help"]), Ok(Command::Help(_))));
    for (bad, says) in [
        (&["export", "game"][..], "needs --desktop or --web"),
        (
            &["export", "game", "--desktop", "--web"],
            "one kind at a time",
        ),
        (&["export", "game", "--desktop", "-o"], "-o needs a folder"),
        (
            &["export", "game", "--web", "-o", "a", "-o", "b"],
            "-o comes once",
        ),
        (&["export", "a", "b", "--web"], "one game folder"),
        (&["export", "game", "--mac"], "unknown option --mac"),
    ] {
        let e = parse(bad).unwrap_err();
        assert!(e.contains(says) && e.contains("usage:"), "{bad:?}: {e}");
    }
}

#[test]
fn bad_commands_exit_with_2() {
    let root = temp("usage");
    let players = fake_players(&root);
    let game = demo(&root);
    let out = export(Some(&players), &["--desktop", "--web"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");

    // Not a game folder.
    let out = export(Some(&players), &[root.to_str().unwrap(), "--desktop"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(text(&out).1.contains("is not a game folder"), "{out:?}");

    // An -o folder export would replace, and must not.
    let mine = root.join("mine");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("keep.txt"), "mine").unwrap();
    let g = game.to_str().unwrap();
    for (o, says) in [
        (mine.to_str().unwrap(), "not an earlier desktop export"),
        (root.to_str().unwrap(), "holds the game folder"),
        (g, "holds the game folder"),
        (
            &*game.join("build").to_string_lossy(),
            "inside the game folder",
        ),
    ] {
        let out = export(Some(&players), &[g, "--desktop", "-o", o]);
        assert_eq!(out.status.code(), Some(2), "{o}: {out:?}");
        assert!(text(&out).1.contains(says), "{o}: {out:?}");
    }
    assert_eq!(
        std::fs::read_to_string(mine.join("keep.txt")).unwrap(),
        "mine"
    );
    assert!(game.join("game.eproject").is_file());
    assert!(!game.join("build").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_player_exits_with_1_and_says_how_to_build_it() {
    let root = temp("missing");
    let game = demo(&root);
    let empty = root.join("no-players");
    std::fs::create_dir_all(&empty).unwrap();
    let g = game.to_str().unwrap();
    let out = export(Some(&empty), &[g, "--desktop"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let e = text(&out).1;
    assert!(
        e.contains("make export-players") && e.contains("cargo build --release"),
        "{e}"
    );
    let out = export(Some(&empty), &[g, "--web"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let e = text(&out).1;
    assert!(
        e.contains("no web player") && e.contains("make export-players"),
        "{e}"
    );
    assert!(!game.join("export").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn desktop_and_web_exports_from_the_command_line() {
    let root = temp("both");
    let players = fake_players(&root);
    let game = demo(&root);
    let g = game.to_str().unwrap();
    let files = game_files(&game).unwrap();
    assert!(!files.iter().any(|f| f.starts_with("notes")), "{files:?}");

    // Desktop, where File > Export puts it.
    let out = export(Some(&players), &[g, "--desktop"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let (stdout, _) = text(&out);
    let dir = game.join("export/desktop/ember-player-demo");
    let exe = format!("ember-player-demo{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(std::fs::read_to_string(dir.join(&exe)).unwrap(), "player");
    for f in &files {
        assert!(dir.join("game").join(f).is_file(), "{f}");
    }
    assert!(!dir.join("game/notes").exists(), "leave_out stays home");
    assert!(stdout.starts_with("exported for Desktop: "), "{stdout}");
    assert!(
        stdout.contains(&format!("  game: {} files in game/", files.len())),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("  total: {} files", files.len() + 1)),
        "{stdout}"
    );
    assert!(stdout.contains("next: run "), "{stdout}");

    // Web, into a folder of the CI's choice; twice, the second replaces.
    let web = root.join("dist/web");
    let w = web.to_str().unwrap();
    for _ in 0..2 {
        let out = export(Some(&players), &[g, "--web", "-o", w]);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }
    let listed = std::fs::read_to_string(web.join("project.files")).unwrap();
    assert_eq!(listed, files.join("\n") + "\n");
    for f in ["index.html", "ember-player.wasm", "game.eproject"] {
        assert!(web.join(f).is_file(), "{f}");
    }
    assert!(!web.join("notes").exists());
    let (stdout, _) = text(&export(Some(&players), &[g, "--web", "-o", w]));
    assert!(stdout.contains("  player: 3 files"), "{stdout}");
    assert!(stdout.contains("and project.files"), "{stdout}");
    assert!(stdout.contains("over HTTP"), "{stdout}");

    // A desktop export into the game's dist/ is never shipped by the next.
    let inside = game.join("dist/desktop");
    let out = export(
        Some(&players),
        &[g, "--desktop", "-o", inside.to_str().unwrap()],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(game_files(&game).unwrap(), files);
    let _ = std::fs::remove_dir_all(&root);
}

/// With `ember-player` built next to the editor (`cargo build -p
/// ember-player`), the export runs as a player: it lists the files it
/// was given, all of the game's. Skipped when the player is not built.
#[test]
fn the_real_player_exports_and_lists_its_game() {
    let editor = Path::new(env!("CARGO_BIN_EXE_ember-editor"));
    let exe = format!("ember-player{}", std::env::consts::EXE_SUFFIX);
    if !editor.with_file_name(&exe).is_file() {
        eprintln!(
            "skipped: no {exe} next to {} (cargo build -p ember-player)",
            editor.display()
        );
        return;
    }
    let root = temp("real");
    let game = demo(&root);
    let to = root.join("ci/demo-desktop");
    let out = export(
        None,
        &[
            game.to_str().unwrap(),
            "--desktop",
            "-o",
            to.to_str().unwrap(),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let player = to.join(format!("ember-player-demo{}", std::env::consts::EXE_SUFFIX));
    let index = std::process::Command::new(&player)
        .arg("--index")
        .arg(to.join("game"))
        .output()
        .expect("the exported player runs");
    assert!(index.status.success(), "{index:?}");
    let listed: Vec<String> = String::from_utf8_lossy(&index.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(listed, game_files(&game).unwrap());
    let _ = std::fs::remove_dir_all(&root);
}
