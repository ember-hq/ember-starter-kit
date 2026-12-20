//! The editor as a library (ADR-039): a game opens its own scenes by
//! passing its node classes.
//!
//! ```ignore
//! // games/<game>/examples/edit.rs
//! const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/main.escene");
//!
//! fn main() {
//!     // A scene given on the command line wins; else the game's own.
//!     let config = ember_editor::EditorConfig::from_args_or(my_game::scene::classes(), SCENE);
//!     ember_editor::run(config.with_viewport(800.0, 600.0));
//! }
//! ```
//!
//! `ember-editor` cannot depend on games (layers), so the dependency
//! points the other way: the game's example depends on the editor.

use crate::app::start::{self, StartScreen};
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
    /// Every class the scene uses: the game's, and the built-in node
    /// library (added by [`Self::new`]; a game class of the same name
    /// wins).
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
    pub fn new(mut classes: ClassDB, scene: impl Into<PathBuf>) -> Self {
        // Library nodes can be added to any game's scene (ADR-069).
        ember_scene::register_builtin(&mut classes);
        ember_ui::register_classes(&mut classes);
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
    /// A command (`run`, `classes`, `check`, ADR-091) runs with the
    /// game's classes, and the process exits with its code.
    pub fn from_args(classes: ClassDB) -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let classes = run_command(&args, classes);
        Self::parse(classes, args).unwrap_or_else(|usage| {
            eprintln!("{usage}");
            std::process::exit(2);
        })
    }

    /// [`parse`](Self::parse), with `default_scene` when the arguments
    /// name no scene: a scene given wins, and `--print` works either way.
    pub fn parse_or<I, S>(classes: ClassDB, args: I, default_scene: impl Into<PathBuf>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        let print = args.iter().any(|a| a == "--print");
        let scene = match args.iter().find(|a| !a.starts_with("--")) {
            Some(scene) => PathBuf::from(scene),
            None => default_scene.into(),
        };
        Self {
            print,
            ..Self::new(classes, scene)
        }
    }

    /// [`from_args`](Self::from_args) for a game's `edit` example that
    /// opens its own scene when none is given:
    ///
    /// ```ignore
    /// const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/main.escene");
    /// let config = EditorConfig::from_args_or(my_game::scene::classes(), SCENE);
    /// ```
    ///
    /// A command (`check`, `run`, `classes`, `render`, `play`) runs with
    /// the game's classes, and the process exits with its code.
    pub fn from_args_or(classes: ClassDB, default_scene: impl Into<PathBuf>) -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let classes = run_command(&args, classes);
        Self::parse_or(classes, args, default_scene)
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
///
/// When the program's arguments start with a command (`check`, `run`,
/// `classes`, `render`, `play`, ADR-091), it runs with the config's
/// classes and the process exits with its code: an edit example that
/// builds its config with [`EditorConfig::parse`] checks its game with
/// the game's own classes too.
pub fn run(mut config: EditorConfig) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    config.classes = run_command(&args, std::mem::take(&mut config.classes));
    let path = config.scene.display().to_string();
    let root = config.scene_root();
    let opened = if config.print {
        open_read_only(&config.scene, &root, config.classes)
    } else {
        AssetServer::new(&root)
            .map_err(|e| crate::EditorError::Io(e.to_string()))
            .and_then(|assets| Document::open_with(&config.scene, config.classes, assets))
    };
    let doc = opened.unwrap_or_else(|e| {
        eprintln!("ember-editor: {path}: {e}");
        std::process::exit(1);
    });
    if config.print {
        print_outline(&doc);
        return;
    }
    load_theme();
    // The docks' arrangement comes from the editor's settings (D7.3).
    let app = EditorApp::new(doc)
        .with_viewport(config.viewport)
        .with_action_map(config.action_map)
        .with_storage(crate::recent::editor_storage());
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
    .confirm_close(true)
    // Sharp text and icons on a Retina screen (v0.4 D7.6); games keep
    // their own setting.
    .high_dpi(true);
    run_window_with(window, editor);
}

/// What the `ember-editor` command opens (ADR-071).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// No argument: the start screen.
    Start,
    /// A project folder, or its `game.eproject`.
    Project(PathBuf),
    /// One `.escene` (`print`: the outline, no window), as before E1.
    Scene { scene: PathBuf, print: bool },
}

pub const LAUNCH_USAGE: &str =
    "usage: ember-editor [<game folder> | <game.eproject> | <scene.escene> [--print]]
       ember-editor run <game folder> <script.luau>
       ember-editor classes [--json]
       ember-editor check [<game folder>]
       ember-editor render <game folder> [<scene>] [-o shot.png] [--size WxH] [--frames N]
       ember-editor play <game folder> [<scene>] [--frames N] [--snap A,B,…]
                         [--input file] [-o folder] [--size WxH] [--seed N]
       ember-editor mcp
       ember-editor demo <script.luau> [<game folder>] [--speed X] [--record folder]";

impl Launch {
    /// From command-line arguments (without the program name).
    pub fn parse<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        let print = args.iter().any(|a| a == "--print");
        if let Some(bad) = args.iter().find(|a| a.starts_with("--") && *a != "--print") {
            return Err(format!("unknown option {bad}\n{LAUNCH_USAGE}"));
        }
        let Some(path) = args.iter().find(|a| !a.starts_with("--")) else {
            return if print {
                Err(LAUNCH_USAGE.into())
            } else {
                Ok(Self::Start)
            };
        };
        let path = PathBuf::from(path);
        if path.extension().is_some_and(|e| e == "escene") {
            return Ok(Self::Scene { scene: path, print });
        }
        if print {
            return Err(format!("--print takes a .escene\n{LAUNCH_USAGE}"));
        }
        crate::project::project_dir(&path)
            .map(Self::Project)
            .ok_or_else(|| format!("{}: not a game folder (no game.eproject)", path.display()))
    }
}

/// The `ember-editor` command: the start screen, a project, or a scene
/// (see [`Launch`]), with `classes` (the built-in library added).
/// Exits the process on a bad argument.
/// Draw with the theme Editor Settings picked (D7.7), before the first
/// window is built; its problems are printed (the Output tab names them
/// again once the editor runs).
fn load_theme() {
    let dir = crate::recent::editor_storage().dir().to_path_buf();
    for problem in crate::app::themes::load_at_start(&dir) {
        eprintln!("ember-editor: {problem}");
    }
}

pub fn launch(classes: ClassDB) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut classes = run_command(&args, classes);
    let launch = Launch::parse(args).unwrap_or_else(|e| {
        eprintln!("ember-editor: {e}");
        std::process::exit(2);
    });
    load_theme();
    // A scene inside a game folder opens with its game: its nested
    // scenes and textures are named from the game folder.
    let (dir, on) = match launch {
        Launch::Scene { scene, print } => {
            match crate::project::project_of_scene(&scene) {
                // In a game folder, instances are named from it (ADR-067).
                Some(dir) if print => {
                    ember_scene::register_builtin(&mut classes);
                    ember_ui::register_classes(&mut classes);
                    let doc = open_read_only(&scene, &dir, classes).unwrap_or_else(|e| {
                        eprintln!("ember-editor: {}: {e}", scene.display());
                        std::process::exit(1);
                    });
                    print_outline(&doc);
                    return;
                }
                Some(dir) => (dir, scene.canonicalize().ok()),
                None => {
                    let config = EditorConfig::new(classes, scene);
                    run(EditorConfig { print, ..config });
                    return;
                }
            }
        }
        Launch::Project(dir) => (dir, None),
        Launch::Start => {
            ember_scene::register_builtin(&mut classes);
            ember_ui::register_classes(&mut classes);
            let mut screen = StartScreen::new(classes, crate::recent::editor_storage());
            // Dev aid, with `EMBER_SCREENSHOT`: the New Game form or the
            // folder browser open (D7.7).
            match std::env::var("EMBER_EDITOR_DIALOG").as_deref() {
                Ok("new-game") => screen = screen.with_mode(start::StartMode::NewGame),
                Ok("open-game") => screen = screen.with_mode(start::StartMode::OpenGame),
                _ => {}
            }
            open_window("Ember Editor", start::build_start_tree(screen));
            return;
        }
    };
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    let store = crate::recent::editor_storage();
    match crate::project::open_project_on(&dir, on.as_deref(), std::sync::Arc::new(classes)) {
        Ok(opened) => {
            crate::recent::remember(&store, &opened.project.name, &opened.dir);
            let title = format!("Ember Editor — {}", opened.project.name);
            let mut app = opened.app.with_storage(store);
            // Dev aid, with `EMBER_SCREENSHOT`: a picture of the open scene as
            // Play shows it.
            if std::env::var_os("EMBER_EDITOR_PLAY").is_some() {
                app.request(crate::app::EditorCommand::PlayCurrent);
            }
            // Dev aid, with `EMBER_SCREENSHOT`: the bottom dock open on
            // this tab (`output`, `console`, `shell`, `profiler`).
            if let Ok(name) = std::env::var("EMBER_EDITOR_BOTTOM")
                && let Some(tab) = crate::app::BottomTab::ALL
                    .into_iter()
                    .find(|t| t.name() == name)
            {
                app.request(crate::app::EditorCommand::OpenDock(
                    crate::app::DockPlace::Bottom(tab),
                ));
            }
            // Dev aid, with `EMBER_SCREENSHOT`: these console lines (one a
            // line of the variable) are run at start, as typed in the
            // Console tab, for a picture of its transcript.
            if let Ok(lines) = std::env::var("EMBER_EDITOR_CONSOLE") {
                for line in lines.lines().filter(|l| !l.trim().is_empty()) {
                    app.request(crate::app::EditorCommand::ConsoleRun(line.into()));
                }
            }
            // Dev aid, with `EMBER_SCREENSHOT`: the node at this path
            // (`Player/Sprite`) is selected, for a picture of the
            // inspector.
            // Dev aid, with `EMBER_SCREENSHOT`: a dialog open at start
            // (D7.7), for pictures of it.
            // `add-node` opens the Add Node dialog (D7.8), its search
            // typed with `EMBER_EDITOR_ADD_FILTER`.
            app.dev_add_filter = std::env::var("EMBER_EDITOR_ADD_FILTER").ok();
            // Dev aid: where each piece of the UI sits, as JSON, for a
            // script that cuts screenshots into parts.
            app.dev_parts = std::env::var_os("EMBER_EDITOR_PARTS").map(Into::into);
            match std::env::var("EMBER_EDITOR_DIALOG").as_deref() {
                Ok("add-node") => app.request(crate::app::EditorCommand::OpenAddNode),
                Ok(which) => crate::app::preview_dialog(&mut app, which),
                Err(_) => {}
            }
            // Dev aid, with `EMBER_SCREENSHOT`: a file of the game open in
            // its tab (a script, a shader, a sprite sheet, a tile set), as
            // a double click in the Project tab opens it.
            if let Ok(rel) = std::env::var("EMBER_EDITOR_OPEN") {
                let command = match rel.rsplit('.').next() {
                    Some("luau" | "eshader") => {
                        Some(crate::app::EditorCommand::OpenScriptFile(rel))
                    }
                    Some("esprites") => Some(crate::app::EditorCommand::OpenSpritesFile(rel)),
                    Some("etileset") => Some(crate::app::EditorCommand::OpenTilesFile(rel)),
                    _ => None,
                };
                if let Some(command) = command {
                    app.request(command);
                }
            }
            if let Some(path) = std::env::var_os("EMBER_EDITOR_SELECT")
                && let Some(id) = app.doc.find(&path.to_string_lossy())
            {
                app.select(Some(id));
            }
            // Dev aid, with `EMBER_EDITOR_PLAY`: the running node at this
            // path is picked, for a picture of the live inspector.
            app.dev_pick = std::env::var("EMBER_EDITOR_PICK").ok();
            app.dev_play_menu = std::env::var_os("EMBER_EDITOR_PLAY_MENU").is_some();
            // Dev aid, with `EMBER_EDITOR_SELECT`: the inspector's list of
            // this property opens (`process_mode`).
            app.dev_option_list = std::env::var("EMBER_EDITOR_OPTION_LIST")
                .ok()
                .map(|key| (key, 0));
            // Dev aid, with `EMBER_EDITOR_SELECT`: its row menu opens.
            app.dev_row_menu = std::env::var_os("EMBER_EDITOR_ROW_MENU").map(|_| 0);
            // Dev aid, with `EMBER_SCREENSHOT`: the Project tab with this
            // file selected (`art/flame.png`), its menu open with
            // `EMBER_EDITOR_PROJECT_MENU`, a filter typed with
            // `EMBER_EDITOR_PROJECT_FILTER`.
            app.dev_project = std::env::var("EMBER_EDITOR_PROJECT").ok().map(|rel| {
                crate::app::project_tab::DevProject {
                    rel,
                    menu: std::env::var_os("EMBER_EDITOR_PROJECT_MENU").is_some(),
                    filter: std::env::var("EMBER_EDITOR_PROJECT_FILTER").ok(),
                    frames: 0,
                }
            });
            open_window(&title, build_app_tree(app));
        }
        Err(e) => {
            eprintln!("ember-editor: {}: {e}", dir.display());
            std::process::exit(1);
        }
    }
}

/// When `args` start with a command's name (ADR-091), run it and exit
/// with its code; otherwise give `classes` back.
fn run_command(args: &[String], classes: ClassDB) -> ClassDB {
    match crate::cli::Command::parse(args) {
        None => classes,
        Some(Err(e)) => {
            eprintln!("ember-editor: {e}");
            std::process::exit(2);
        }
        Some(Ok(command)) => std::process::exit(command.run(classes)),
    }
}

/// Open the editor window on `tree`.
fn open_window(title: &str, tree: ember_scene::NodeTree) {
    let editor = SceneLoop::new(
        tree,
        MacroquadRenderer::new(),
        MacroquadAudio::new(),
        Rect::new(0.0, 0.0, WINDOW_W, WINDOW_H),
    )
    .with_viewport_following_window()
    // Shortcuts by the letter typed: Cmd+Z on AZERTY too (v0.4.2).
    .with_typed_keys();
    let window = WindowConfig::new(title, WINDOW_W as i32, WINDOW_H as i32)
        .confirm_close(true)
        .high_dpi(true);
    run_window_with(window, editor);
}

/// Open `scene` only to read it, its instances and files named from
/// `root`: what `--print` shows. Nothing is written, not even the uid
/// of a file seen for the first time (`AssetServer::read_only`).
pub fn open_read_only(
    scene: &Path,
    root: &Path,
    classes: ClassDB,
) -> Result<Document, crate::EditorError> {
    let assets = AssetServer::new(root)
        .map_err(|e| crate::EditorError::Io(e.to_string()))?
        .read_only();
    Document::open_with(scene, classes, assets)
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

/// The outline with each node's properties, script, the values the
/// scene gives its script's exports and its groups, then the
/// connections: as `--print` shows it.
pub fn outline_text(doc: &Document) -> String {
    let mut out = String::new();
    let mut paths = std::collections::HashMap::new();
    let mut stack: Vec<String> = Vec::new();
    for row in doc.outline() {
        stack.truncate(row.depth);
        let path = if row.depth == 0 {
            ".".to_string()
        } else {
            stack[1..]
                .iter()
                .cloned()
                .chain([row.name.clone()])
                .collect::<Vec<_>>()
                .join("/")
        };
        stack.push(row.name.clone());
        paths.insert(row.id, path);
        let indent = "  ".repeat(row.depth);
        out += &format!("{indent}{} ({})\n", row.name, row.class);
        for (key, v) in doc.properties(row.id).unwrap_or_default() {
            out += &format!("{indent}  · {key} = {}\n", value::format(&v));
        }
        if let Some(script) = doc.script_of(row.id) {
            out += &format!("{indent}  · script {}\n", script.path);
            for (key, v) in &script.overrides {
                out += &format!("{indent}  · script.{key} = {}\n", value::format(v));
            }
        }
        let groups = doc.tree().groups_of(row.id);
        if !groups.is_empty() {
            out += &format!("{indent}  · groups {}\n", groups.join(", "));
        }
    }
    for c in doc.connections() {
        let name = |id| paths.get(&id).map_or("?", String::as_str);
        out += &format!(
            "connection {}: {} → {}.{}\n",
            c.signal,
            name(c.from),
            name(c.to),
            c.method
        );
    }
    out
}

fn print_outline(doc: &Document) {
    print!("{}", outline_text(doc));
}
