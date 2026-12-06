//! The editor as a library (ADR-039): a game opens its own scenes by
//! passing its node classes.
//!
//! ```ignore
//! // games/<game>/examples/edit.rs
//! fn main() {
//!     let config = ember_editor::EditorConfig::from_args(my_game::scene::classes());
//!     ember_editor::run(config.with_viewport(800.0, 600.0));
//! }
//! ```
//!
//! `ember-editor` cannot depend on games (layers), so the dependency
//! points the other way: the game's example depends on the editor.

use crate::app::{EditorApp, WINDOW_H, WINDOW_W, build_app_tree};
use crate::{Document, value};
use ember_assets::AssetServer;
use ember_audio_macroquad::MacroquadAudio;
use ember_core::ClassDB;
use ember_core::math::Rect;
use ember_input::ActionMap;
use ember_render_macroquad::{MacroquadRenderer, WindowConfig, run_window_with};
use ember_scene::SceneLoop;
use glam::Vec2;
use std::path::{Path, PathBuf};

/// What the editor opens, and with which classes.
pub struct EditorConfig {
    /// Every class the scene uses.
    pub classes: ClassDB,
    /// The `.escene` file to open and save.
    pub scene: PathBuf,
    /// The game's resolution; the preview frames it.
    pub viewport: Option<Vec2>,
    /// Print the outline and properties instead of opening a window.
    pub print: bool,
    /// The game's input actions, for Play (ADR-056).
    pub action_map: Option<ActionMap>,
    /// The folder the scene picker lists and `instance:` paths are
    /// relative to (ADR-060). `None`: [`default_scene_root`] of `scene`.
    pub scene_root: Option<PathBuf>,
}

pub const USAGE: &str = "usage: <editor> <scene.escene> [--print]";

impl EditorConfig {
    pub fn new(classes: ClassDB, scene: impl Into<PathBuf>) -> Self {
        Self {
            classes,
            scene: scene.into(),
            viewport: None,
            print: false,
            action_map: None,
            scene_root: None,
        }
    }

    /// The scene folder: the one given, or [`default_scene_root`].
    pub fn scene_root(&self) -> PathBuf {
        self.scene_root
            .clone()
            .unwrap_or_else(|| default_scene_root(&self.scene))
    }

    /// List and instance scenes from `root` instead of the default.
    pub fn with_scene_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.scene_root = Some(root.into());
        self
    }

    /// From command-line arguments (without the program name):
    /// the scene path and an optional `--print`.
    pub fn parse<I, S>(classes: ClassDB, args: I) -> Result<Self, &'static str>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        let print = args.iter().any(|a| a == "--print");
        let scene = args.iter().find(|a| !a.starts_with("--")).ok_or(USAGE)?;
        Ok(Self {
            print,
            ..Self::new(classes, scene)
        })
    }

    /// From `std::env::args()`; prints the usage and exits on error.
    pub fn from_args(classes: ClassDB) -> Self {
        Self::parse(classes, std::env::args().skip(1)).unwrap_or_else(|usage| {
            eprintln!("{usage}");
            std::process::exit(2);
        })
    }

    pub fn with_viewport(mut self, width: f32, height: f32) -> Self {
        self.viewport = Some(Vec2::new(width, height));
        self
    }

    /// The actions the game reads (`ctx.input().action_pressed(…)`), so
    /// Play resolves them as the game's `SceneLoop` does.
    pub fn with_action_map(mut self, map: ActionMap) -> Self {
        self.action_map = Some(map);
        self
    }
}

/// Opens `config.scene` in the editor window (or prints it with
/// `print`). Exits the process if the scene cannot be opened.
pub fn run(config: EditorConfig) {
    let path = config.scene.display().to_string();
    let root = config.scene_root();
    let doc = AssetServer::new(&root)
        .map_err(|e| crate::EditorError::Io(e.to_string()))
        .and_then(|assets| Document::open_with(&config.scene, config.classes, assets))
        .unwrap_or_else(|e| {
            eprintln!("ember-editor: {path}: {e}");
            std::process::exit(1);
        });
    if config.print {
        print_outline(&doc);
        return;
    }
    let app = EditorApp::new(doc)
        .with_viewport(config.viewport)
        .with_action_map(config.action_map);
    let editor = SceneLoop::new(
        build_app_tree(app),
        MacroquadRenderer::new(),
        MacroquadAudio::new(),
        Rect::new(0.0, 0.0, WINDOW_W, WINDOW_H),
    )
    // The panels follow the window when it is resized.
    .with_viewport_following_window();
    // The close button asks first when there are unsaved changes (ADR-045).
    let window = WindowConfig::new(
        &format!("Ember Editor — {path}"),
        WINDOW_W as i32,
        WINDOW_H as i32,
    )
    .confirm_close(true);
    run_window_with(window, editor);
}

/// The folder named `scenes` that holds `scene` (the nearest one
/// above it), else the scene's own folder (ADR-060).
pub fn default_scene_root(scene: &Path) -> PathBuf {
    let dir = scene.parent().unwrap_or(Path::new("."));
    dir.ancestors()
        .find(|d| d.file_name().is_some_and(|n| n == "scenes"))
        .unwrap_or(dir)
        .to_path_buf()
}

/// Every `.escene` under `root`, as `/`-separated paths relative to it,
/// sorted (the scene picker's list). A missing folder lists nothing.
pub fn list_scenes(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let path = entry.path();
            if path.is_dir() {
                walk(&path, &rel, out);
            } else if path.extension().is_some_and(|e| e == "escene") {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", &mut out);
    out.sort();
    out
}

/// `path` relative to `root`, `/`-separated (`None` if outside it).
pub fn scene_rel_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The outline with each node's properties, as `--print` shows it.
pub fn outline_text(doc: &Document) -> String {
    let mut out = String::new();
    for row in doc.outline() {
        let indent = "  ".repeat(row.depth);
        out += &format!("{indent}{} ({})\n", row.name, row.class);
        for (key, v) in doc.properties(row.id).unwrap_or_default() {
            out += &format!("{indent}  · {key} = {}\n", value::format(&v));
        }
    }
    out
}

fn print_outline(doc: &Document) {
    print!("{}", outline_text(doc));
}
