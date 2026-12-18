//! `ember-player`: plays any Ember project folder (ADR-067) with the
//! engine's built-in classes, so a game made in the editor ships without
//! a compiler.
//!
//! ```text
//! ember-player <folder>           play the project in <folder>
//! ember-player <folder> --scene <path>
//!                                 … starting on that scene of it
//! ember-player --index <folder>   print the files a build of it ships
//! ember-player                    play the game/ folder next to it
//! ```
//!
//! The last is an exported game (the editor's Export, v0.3 E7): the
//! player renamed for the game, its files in `game/` beside it, or in
//! `Contents/Resources/game/` when the player is a macOS app's.
//!
//! On the web there are no arguments: the page serves the project next
//! to the player, with `project.files` listing its files (written by
//! `--index`; `scripts/build-player-web.sh` does both).
//!
//! On Windows a release build is a window program, so an exported game
//! opens without a console window. Started from a terminal, it still
//! prints its log there (`windows_console`). A debug build keeps its
//! own console.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    #[cfg(all(windows, not(debug_assertions)))]
    windows_console::attach_parent();
    #[cfg(target_arch = "wasm32")]
    ember::ProjectRun::fetched().run();
    #[cfg(not(target_arch = "wasm32"))]
    native(std::env::args().skip(1).collect());
}

/// A window program has no console, so what it prints is lost. When a
/// terminal started the player, write to that terminal instead. Opened
/// by a double-click, there is no parent console and this does nothing.
#[cfg(all(windows, not(debug_assertions)))]
mod windows_console {
    /// `ATTACH_PARENT_PROCESS`: the console of the process that started us.
    const PARENT: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }

    pub fn attach_parent() {
        // SAFETY: AttachConsole takes a plain number and only fails
        // (returns 0) when there is no console to attach to, which is fine.
        unsafe {
            AttachConsole(PARENT);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native(args: Vec<String>) {
    use std::path::Path;
    match args.as_slice() {
        // What a web build lists in `project.files`: no earlier
        // exports, no tools, nothing `leave_out` keeps home.
        [flag, folder] if flag == "--index" => {
            match ember::project::shipped_files(Path::new(folder)) {
                Ok(files) => {
                    for file in files {
                        println!("{file}");
                    }
                }
                Err(e) => {
                    eprintln!("ember-player: {e}");
                    std::process::exit(1);
                }
            }
        }
        // A folder named on the command line is a dev run: the dev
        // console (the key under Escape) is on (v0.4 D2).
        [folder] if !folder.starts_with('-') => ember::ProjectRun::new(folder).dev_run(true).run(),
        // The editor's "Play this scene" in a window (v0.4 D7.6).
        [folder, flag, scene] if flag == "--scene" && !folder.starts_with('-') => {
            ember::ProjectRun::new(folder)
                .dev_run(true)
                .first_scene(scene.as_str())
                .run()
        }
        [] if exported_game().is_some() => {
            if let Some(game) = exported_game() {
                ember::ProjectRun::new(game).run();
            }
        }
        _ => {
            eprintln!("usage: ember-player <folder> [--scene <path>]");
            eprintln!("       ember-player --index <folder>");
            std::process::exit(2);
        }
    }
}

/// The `game/` folder next to the executable, when it holds a game.
#[cfg(not(target_arch = "wasm32"))]
fn exported_game() -> Option<std::path::PathBuf> {
    game_beside(&std::env::current_exe().ok()?)
}

/// The game of the player at `exe`: `game/` next to it, or, in a macOS
/// app (`<Name>.app/Contents/MacOS/<exe>`), `Contents/Resources/game/`,
/// where a signed app keeps what is not code.
#[cfg(not(target_arch = "wasm32"))]
fn game_beside(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let dir = exe.parent()?;
    [dir.join("game"), dir.join("../Resources/game")]
        .into_iter()
        .find(|game| game.join("game.eproject").is_file())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::game_beside;

    #[test]
    fn the_game_is_found_beside_the_player_or_in_an_apps_resources() {
        let root = std::env::temp_dir().join(format!("ember-player-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let loose = root.join("loose");
        std::fs::create_dir_all(loose.join("game")).unwrap();
        std::fs::write(loose.join("game/game.eproject"), "").unwrap();
        assert_eq!(
            game_beside(&loose.join("butterpaws")),
            Some(loose.join("game"))
        );

        let app = root.join("Butterpaws.app/Contents");
        std::fs::create_dir_all(app.join("MacOS")).unwrap();
        std::fs::create_dir_all(app.join("Resources/game")).unwrap();
        let exe = app.join("MacOS/butterpaws");
        assert_eq!(game_beside(&exe), None, "no game.eproject yet");
        std::fs::write(app.join("Resources/game/game.eproject"), "").unwrap();
        assert_eq!(game_beside(&exe), Some(app.join("MacOS/../Resources/game")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
