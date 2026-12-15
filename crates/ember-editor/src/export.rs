//! Export (v0.3 E7, ADR-077): a game folder made into something players
//! run, from the prebuilt players shipped next to the editor.
//!
//! * **Desktop (this OS)**: `export/desktop/<slug>/` holds the
//!   `ember-player` binary renamed `<slug>` and the game's files in
//!   `game/`; the player, started with no argument, runs the `game/`
//!   folder next to it.
//! * **Web**: `export/web/` holds the web player (its `index.html`,
//!   `.wasm` and JavaScript glue, from `web-player/` next to the editor)
//!   and the game's files with `project.files`, the list the page
//!   fetches first. Serve it over HTTP, or zip it for itch.io.
//!
//! The players are found next to the editor's executable, or in
//! `EMBER_PLAYER_DIR`. The game's files are every file of the folder
//! but hidden ones, `export/` and `dist/`.

use crate::EditorError;
use ember_assets::project::{PROJECT_INDEX, Project, index_files};
use std::path::{Path, PathBuf};

/// Where an export goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Desktop,
    Web,
}

impl Target {
    pub fn label(self) -> &'static str {
        match self {
            Target::Desktop => "Desktop",
            Target::Web => "Web",
        }
    }
}

/// What an export wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// The folder made.
    pub dir: PathBuf,
    /// The game files copied into it.
    pub files: usize,
    /// What to run or serve.
    pub run: String,
}

/// The folder the prebuilt players are in.
pub fn player_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("EMBER_PLAYER_DIR") {
        return Some(PathBuf::from(dir));
    }
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

/// The game's files, as project paths: what an export copies.
pub fn game_files(project: &Path) -> Result<Vec<String>, EditorError> {
    let all = index_files(project).map_err(|e| EditorError::Io(e.to_string()))?;
    Ok(all
        .into_iter()
        .filter(|f| {
            !["export/", "dist/", "target/", "tools/", "node_modules/"]
                .iter()
                .any(|dir| f.starts_with(dir))
        })
        .collect())
}

fn io(what: &Path, e: std::io::Error) -> EditorError {
    EditorError::Io(format!("{}: {e}", what.display()))
}

fn copy_files(project: &Path, files: &[String], into: &Path) -> Result<(), EditorError> {
    for f in files {
        let to = into.join(f);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        std::fs::copy(project.join(f), &to).map_err(|e| io(&to, e))?;
    }
    Ok(())
}

/// A fresh, empty `dir` (an earlier export there goes).
fn fresh(dir: &Path) -> Result<(), EditorError> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| io(dir, e))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| io(dir, e))
}

/// Export the game in `project` for `target`, with the players in
/// `players`. Writes `<project>/export/…`.
pub fn export(project: &Path, target: Target, players: &Path) -> Result<Exported, EditorError> {
    let text = std::fs::read_to_string(project.join(ember_assets::project::PROJECT_FILE))
        .map_err(|e| io(project, e))?;
    let game = Project::from_ron(&text).map_err(|e| EditorError::Io(e.to_string()))?;
    let files = game_files(project)?;
    match target {
        Target::Desktop => {
            let player = players.join(format!("ember-player{}", std::env::consts::EXE_SUFFIX));
            if !player.is_file() {
                return Err(EditorError::Io(format!(
                    "no ember-player next to the editor ({}): build it with \
                     `cargo build --release -p ember-player`",
                    players.display()
                )));
            }
            let dir = project.join("export/desktop").join(&game.slug);
            fresh(&dir)?;
            let exe = dir.join(format!("{}{}", game.slug, std::env::consts::EXE_SUFFIX));
            std::fs::copy(&player, &exe).map_err(|e| io(&exe, e))?;
            copy_files(project, &files, &dir.join("game"))?;
            Ok(Exported {
                run: exe.display().to_string(),
                dir,
                files: files.len(),
            })
        }
        Target::Web => {
            let web = players.join("web-player");
            if !web.join("index.html").is_file() {
                return Err(EditorError::Io(format!(
                    "no web player in {}: build one with `scripts/build-player-web.sh` \
                     and copy its player files there",
                    web.display()
                )));
            }
            let dir = project.join("export/web");
            fresh(&dir)?;
            // The player's own files: the top of web-player/.
            for entry in std::fs::read_dir(&web).map_err(|e| io(&web, e))?.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let to = dir.join(entry.file_name());
                    std::fs::copy(&path, &to).map_err(|e| io(&to, e))?;
                }
            }
            copy_files(project, &files, &dir)?;
            let index = dir.join(PROJECT_INDEX);
            std::fs::write(&index, files.join("\n") + "\n").map_err(|e| io(&index, e))?;
            Ok(Exported {
                run: format!("serve {} over HTTP and open index.html", dir.display()),
                dir,
                files: files.len(),
            })
        }
    }
}
