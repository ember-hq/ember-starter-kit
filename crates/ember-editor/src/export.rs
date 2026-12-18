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
//! `EMBER_PLAYER_DIR`: `make export-players` builds the release editor
//! and puts both players beside it. The game's files are every file of the folder
//! but hidden ones, `export/`, `dist/`, `tools/`, and what the project
//! file's `export: (leave_out: [...])` names (its notes, a dev menu).
//!
//! File > Export and `ember-editor export` (no window, for CI) both call
//! [`export_to`]; [`run`] is the command.

use crate::EditorError;
use ember_assets::project::{NOT_SHIPPED, PROJECT_FILE, PROJECT_INDEX, Project, shipped_files};
use std::fmt;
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
    /// Their size in bytes.
    pub game_bytes: u64,
    /// The player's files copied into it (1 for the desktop).
    pub player_files: usize,
    /// Their size in bytes.
    pub player_bytes: u64,
    /// Every file written, `project.files` included, in bytes.
    pub bytes: u64,
    /// What to run or serve.
    pub run: String,
}

/// Why an export was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The request was wrong: not a game folder, or an output folder
    /// export must not replace. `ember-editor export` exits with 2.
    Request(String),
    /// The export failed: the project file, a player missing, a file
    /// not written. `ember-editor export` exits with 1.
    Failed(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request(e) | Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ExportError {}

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

/// The game's files, as project paths: what an export copies
/// ([`shipped_files`], which `ember-player --index` lists too).
pub fn game_files(project: &Path) -> Result<Vec<String>, EditorError> {
    shipped_files(project).map_err(|e| EditorError::Io(e.to_string()))
}

fn io(what: &Path, e: std::io::Error) -> ExportError {
    ExportError::Failed(format!("{}: {e}", what.display()))
}

/// Copy `files` of `project` into `into`; their size in bytes.
fn copy_files(project: &Path, files: &[String], into: &Path) -> Result<u64, ExportError> {
    let mut bytes = 0;
    for f in files {
        let to = into.join(f);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        bytes += std::fs::copy(project.join(f), &to).map_err(|e| io(&to, e))?;
    }
    Ok(bytes)
}

/// A fresh, empty `dir` (an earlier export there goes).
fn fresh(dir: &Path) -> Result<(), ExportError> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| io(dir, e))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| io(dir, e))
}

/// Export the game in `project` for `target`, with the players in
/// `players`. Writes `<project>/export/…`.
pub fn export(project: &Path, target: Target, players: &Path) -> Result<Exported, ExportError> {
    export_to(project, target, players, None)
}

/// [`export`] into `out` when given (else `<project>/export/…`). `out`
/// is replaced, so it must be new, empty or an earlier export for
/// `target`, and must not be the game folder, hold it, or sit in it
/// where the next export would ship it.
pub fn export_to(
    project: &Path,
    target: Target,
    players: &Path,
    out: Option<&Path>,
) -> Result<Exported, ExportError> {
    let file = project.join(PROJECT_FILE);
    if !file.is_file() {
        return Err(ExportError::Request(format!(
            "{} is not a game folder: it has no {PROJECT_FILE}",
            project.display()
        )));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| io(&file, e))?;
    let game = Project::from_ron(&text)
        .map_err(|e| ExportError::Failed(format!("{}: {e}", file.display())))?;
    let files = game_files(project).map_err(|e| ExportError::Failed(e.to_string()))?;
    if let Some(out) = out {
        check_out(project, &game, target, out)?;
    }
    match target {
        Target::Desktop => {
            let player = players.join(format!("ember-player{}", std::env::consts::EXE_SUFFIX));
            if !player.is_file() {
                return Err(ExportError::Failed(format!(
                    "no ember-player next to the editor ({}). Build the players beside \
                     the release editor with `make export-players` (or `cargo build \
                     --release -p ember-editor -p ember-player`), then export with \
                     target/release/ember-editor; or set EMBER_PLAYER_DIR to the folder \
                     that holds ember-player",
                    players.display()
                )));
            }
            let dir = out.map_or_else(
                || project.join("export/desktop").join(&game.slug),
                Path::to_path_buf,
            );
            fresh(&dir)?;
            let exe = dir.join(format!("{}{}", game.slug, std::env::consts::EXE_SUFFIX));
            let player_bytes = std::fs::copy(&player, &exe).map_err(|e| io(&exe, e))?;
            let game_bytes = copy_files(project, &files, &dir.join("game"))?;
            Ok(Exported {
                run: exe.display().to_string(),
                dir,
                files: files.len(),
                game_bytes,
                player_files: 1,
                player_bytes,
                bytes: player_bytes + game_bytes,
            })
        }
        Target::Web => {
            let web = players.join("web-player");
            if !web.join("index.html").is_file() {
                return Err(ExportError::Failed(format!(
                    "no web player next to the editor (in {}). `make export-players` builds it beside the \
                     release editor (macOS or Linux, after `make setup-wasi` once); then \
                     export with target/release/ember-editor. On Windows, copy \
                     target/release/web-player/ from such a machine; or set \
                     EMBER_PLAYER_DIR to the folder that holds web-player/",
                    web.display()
                )));
            }
            let dir = out.map_or_else(|| project.join("export/web"), Path::to_path_buf);
            fresh(&dir)?;
            // The player's own files: the top of web-player/.
            let (mut player_files, mut player_bytes) = (0, 0);
            for entry in std::fs::read_dir(&web).map_err(|e| io(&web, e))?.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let to = dir.join(entry.file_name());
                    player_bytes += std::fs::copy(&path, &to).map_err(|e| io(&to, e))?;
                    player_files += 1;
                }
            }
            let game_bytes = copy_files(project, &files, &dir)?;
            let index = dir.join(PROJECT_INDEX);
            let list = files.join("\n") + "\n";
            std::fs::write(&index, &list).map_err(|e| io(&index, e))?;
            Ok(Exported {
                run: format!("serve {} over HTTP and open index.html", dir.display()),
                dir,
                files: files.len(),
                game_bytes,
                player_files,
                player_bytes,
                bytes: player_bytes + game_bytes + list.len() as u64,
            })
        }
    }
}

/// `path` made absolute, with links resolved as far as it exists (the
/// rest may not be made yet).
fn resolved(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rest = Vec::new();
    let mut head = abs.as_path();
    loop {
        if let Ok(real) = head.canonicalize() {
            return rest.iter().rev().fold(real, |p, name| p.join(name));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                head = parent;
            }
            _ => return abs,
        }
    }
}

/// Whether `dir` holds an earlier export for `target`: a desktop one is
/// files (the player) and `game/` with the project file; a web one has
/// the page, `project.files` and a `.wasm` file.
fn is_export(dir: &Path, target: Target) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let names: Vec<(String, bool)> = entries
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                e.path().is_dir(),
            )
        })
        .collect();
    match target {
        Target::Desktop => {
            dir.join("game").join(PROJECT_FILE).is_file()
                && names.iter().all(|(name, is_dir)| !is_dir || name == "game")
        }
        Target::Web => {
            dir.join("index.html").is_file()
                && dir.join(PROJECT_INDEX).is_file()
                && names.iter().any(|(name, _)| name.ends_with(".wasm"))
        }
    }
}

/// Refuse an `out` folder an export must not replace.
fn check_out(
    project: &Path,
    game: &Project,
    target: Target,
    out: &Path,
) -> Result<(), ExportError> {
    let bad = |why: &str| Err(ExportError::Request(format!("-o {}: {why}", out.display())));
    let (home, there) = (resolved(project), resolved(out));
    if home.starts_with(&there) {
        return bad("it holds the game folder, and export replaces it; choose another folder");
    }
    if let Ok(inside) = there.strip_prefix(&home) {
        let inside = inside.to_string_lossy().replace('\\', "/");
        let skipped = NOT_SHIPPED
            .iter()
            .any(|dir| format!("{inside}/").starts_with(dir))
            || game.export.leaves_out(&inside);
        if !skipped {
            return bad(
                "it is inside the game folder, so the next export would ship it; \
                 choose a folder outside it, or in its export/ or dist/ folder",
            );
        }
    }
    if out.is_file() {
        return bad("it is a file; export makes a folder");
    }
    let empty = std::fs::read_dir(out).map_or(true, |mut e| e.next().is_none());
    if !empty && !is_export(out, target) {
        return bad(&format!(
            "it holds files that are not an earlier {} export, and export replaces \
             the folder; choose a new or empty one",
            target.label().to_lowercase()
        ));
    }
    Ok(())
}

/// A size as people read it: `512 B`, `48 KB`, `7.2 MB`.
pub fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{} KB", bytes.div_ceil(KB))
    } else {
        format!("{bytes} B")
    }
}

/// What `ember-editor export` prints after `done`.
pub fn report(done: &Exported, target: Target) -> String {
    let plural = |n: usize| if n == 1 { "file" } else { "files" };
    let mut lines = vec![format!(
        "exported for {}: {}",
        target.label(),
        done.dir.display()
    )];
    match target {
        Target::Desktop => {
            let exe = Path::new(&done.run);
            let name = exe.file_name().unwrap_or_default().to_string_lossy();
            lines.push(format!("  player: {name}, {}", size(done.player_bytes)));
            lines.push(format!(
                "  game: {} {} in game/, {}",
                done.files,
                plural(done.files),
                size(done.game_bytes)
            ));
        }
        Target::Web => {
            lines.push(format!(
                "  player: {} {}, {}",
                done.player_files,
                plural(done.player_files),
                size(done.player_bytes)
            ));
            lines.push(format!(
                "  game: {} {} and {PROJECT_INDEX}, {}",
                done.files,
                plural(done.files),
                size(done.game_bytes)
            ));
        }
    }
    let total = done.player_files + done.files + usize::from(target == Target::Web);
    lines.push(format!(
        "  total: {total} {}, {}",
        plural(total),
        size(done.bytes)
    ));
    lines.push(match target {
        Target::Desktop => format!("next: run {}", done.run),
        Target::Web => format!("next: {}", done.run),
    });
    lines.join("\n") + "\n"
}

/// `ember-editor export`: export with the players [`player_dir`] finds;
/// returns the exit code (0 exported, 1 failed, 2 a bad request).
pub fn run(project: &Path, target: Target, out: Option<&Path>) -> i32 {
    let Some(players) = player_dir() else {
        eprintln!("ember-editor: cannot find the folder this program is in; set EMBER_PLAYER_DIR");
        return 1;
    };
    match export_to(project, target, &players, out) {
        Ok(done) => {
            print!("{}", report(&done, target));
            0
        }
        Err(e) => {
            eprintln!("ember-editor: cannot export for {}: {e}", target.label());
            match e {
                ExportError::Request(_) => 2,
                ExportError::Failed(_) => 1,
            }
        }
    }
}
