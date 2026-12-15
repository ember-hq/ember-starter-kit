//! `ember-player`: plays any Ember project folder (ADR-067) with the
//! engine's built-in classes, so a game made in the editor ships without
//! a compiler.
//!
//! ```text
//! ember-player <folder>           play the project in <folder>
//! ember-player --index <folder>   print the folder's file list
//! ember-player                    play the game/ folder next to it
//! ```
//!
//! The last is an exported game (the editor's Export, v0.3 E7): the
//! player renamed for the game, its files in `game/` beside it.
//!
//! On the web there are no arguments: the page serves the project next
//! to the player, with `project.files` listing its files (written by
//! `--index`; `scripts/build-player-web.sh` does both).

fn main() {
    #[cfg(target_arch = "wasm32")]
    ember::ProjectRun::fetched().run();
    #[cfg(not(target_arch = "wasm32"))]
    native(std::env::args().skip(1).collect());
}

#[cfg(not(target_arch = "wasm32"))]
fn native(args: Vec<String>) {
    use std::path::Path;
    match args.as_slice() {
        [flag, folder] if flag == "--index" => match ember::project::index_files(Path::new(folder))
        {
            Ok(files) => {
                for file in files {
                    println!("{file}");
                }
            }
            Err(e) => {
                eprintln!("ember-player: {e}");
                std::process::exit(1);
            }
        },
        [folder] if !folder.starts_with('-') => ember::ProjectRun::new(folder).run(),
        [] if exported_game().is_some() => {
            if let Some(game) = exported_game() {
                ember::ProjectRun::new(game).run();
            }
        }
        _ => {
            eprintln!("usage: ember-player <folder>");
            eprintln!("       ember-player --index <folder>");
            std::process::exit(2);
        }
    }
}

/// The `game/` folder next to the executable, when it holds a game.
#[cfg(not(target_arch = "wasm32"))]
fn exported_game() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join("game");
    dir.join("game.eproject").is_file().then_some(dir)
}
