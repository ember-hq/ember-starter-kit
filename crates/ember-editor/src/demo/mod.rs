//! Demos (v0.4): a Luau script that plays the editor's own UI, so a tour
//! of the engine replays the same way every time (`docs/guides/demos.md`).
//!
//! - [`ember_script::demo`]: the `demo` table, run as a coroutine; each
//!   call yields a [`DemoCall`](ember_script::demo::DemoCall).
//! - [`player::Player`]: acts each call out over real frames, as the
//!   [`Input`] a person's hands would make; [`find`]: names a control
//!   by its text or tooltip; [`overlay`]: the drawn pointer, ripple, key
//!   chip and caption.
//! - [`DemoLoop`]: the editor's `SceneLoop` with the player in front of
//!   its input and the overlay drawn over its frame ([`tap::Tap`]).
//! - [`play`]: `ember-editor demo <script.luau> [<game folder>]`.
//!
//! Safety (the guide's "Safety" section):
//! - The Shell is the user's own shell. `demo.shell` takes a plain
//!   string written in the script; before the demo starts the editor
//!   lists every command and asks; declined, the steps are skipped.
//!   `demo.type` and `demo.key` never reach the Shell.
//! - A demo plays on a copy: the game folder given is copied into a
//!   fresh work folder, New Game defaults to that folder, and the
//!   editor's settings and recent list there are the demo's own, so
//!   neither the user's games nor their settings change.
//! - Luau keeps its sandbox, with no `editor` table: a demo changes the
//!   game only through the UI. The editor bridge (MCP) cannot start one.

pub mod find;
pub mod keys;
pub mod overlay;
pub mod player;
pub mod record;
pub mod tap;

use crate::app::build_app_tree;
use crate::app::start::{self, StartScreen};
use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop, PlatformRequest};
use ember_input::{Input, InputSink};
use ember_scene::{NodeTree, SceneLoop};
use ember_script::demo::DemoScript;
use ember_servers::{AudioServer, RenderingServer};
use player::{Options, Player, ShellPolicy};
use record::Recorder;
use std::path::{Path, PathBuf};
use tap::Tap;

/// A demo built into the editor, listed in the Help menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltIn {
    /// Its file name in `demos/`, without `.luau`.
    pub id: &'static str,
    /// The Help menu's entry.
    pub title: &'static str,
    pub script: &'static str,
    /// It plays on a fresh copy of [`SAMPLE_GAME`]; `false`: on the
    /// start screen (it makes its own game with New Game).
    pub sample_game: bool,
    /// How long it plays at speed 1, as the start screen shows it.
    pub length: &'static str,
}

/// The demos built into the editor, in the Help menu's order.
pub const BUILT_IN: &[BuiltIn] = &[
    BuiltIn {
        id: "first-scene",
        title: "Demo: Your First Scene",
        script: include_str!("../../../../demos/first-scene.luau"),
        sample_game: true,
        length: "1 min",
    },
    BuiltIn {
        id: "tour",
        title: "Demo: Make a Game from Nothing",
        script: include_str!("../../../../demos/tour.luau"),
        sample_game: false,
        length: "8 min",
    },
];

macro_rules! sample {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../../../ember-player/demo/", $path)) as &[u8])),*]
    };
}

/// The player's demo game (`crates/ember-player/demo`), built in so the
/// Help menu's demos that need a game have one wherever the editor is.
pub const SAMPLE_GAME: &[(&str, &[u8])] = sample![
    "actions.ron",
    "art/flame.png",
    "art/spark.png",
    "art/tiles.png",
    "game.eproject",
    "scenes/main.escene",
    "scripts/coin.luau",
    "scripts/flame.luau",
    "sprites/spark.esprites",
    "tiles/ember.etileset",
    "uid_registry.ron",
];

/// Writes [`SAMPLE_GAME`] into `dir/demo` (made new) and returns it.
pub fn write_sample_game(dir: &Path) -> Result<PathBuf, String> {
    let game = dir.join("demo");
    for (path, bytes) in SAMPLE_GAME {
        let to = game.join(path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(game)
}

/// The editor's loop with a demo playing on it.
pub struct DemoLoop<R: RenderingServer, A: AudioServer> {
    pub inner: SceneLoop<Tap<R>, A>,
    pub player: Player,
    /// The last frame's length.
    dt: f32,
    /// Every frame lasts this long (recording).
    fixed_dt: Option<f32>,
    /// The frame cap the editor last asked for, given back after.
    cap: Option<Option<u32>>,
    uncapped: bool,
    recorder: Option<Recorder>,
    quit: bool,
    /// Ask the window to grow to the screen once, at the start.
    maximize: bool,
}

impl<R: RenderingServer, A: AudioServer> DemoLoop<R, A> {
    pub fn new(inner: SceneLoop<Tap<R>, A>, player: Player) -> Self {
        Self {
            inner,
            player,
            dt: 1.0 / 60.0,
            fixed_dt: None,
            cap: None,
            uncapped: false,
            recorder: None,
            quit: false,
            maximize: false,
        }
    }

    /// Grow the window to the screen's usable area as the demo opens.
    pub fn maximized(mut self) -> Self {
        self.maximize = true;
        self
    }

    /// Save every frame (and step the clock 1/30 s a frame).
    pub fn recording(mut self, recorder: Recorder) -> Self {
        self.fixed_dt = Some(1.0 / record::FPS as f32);
        self.recorder = Some(recorder);
        self
    }

    pub fn tree(&self) -> &NodeTree {
        &self.inner.tree
    }

    fn print_log(&mut self) {
        for line in self.player.take_log() {
            println!("{line}");
        }
    }
}

impl<R: RenderingServer, A: AudioServer> MainLoop for DemoLoop<R, A> {
    fn init(&mut self) -> bool {
        self.inner.init()
    }

    fn process(&mut self, dt: f32) -> bool {
        let dt = self.fixed_dt.unwrap_or(dt);
        self.dt = dt;
        let going = self.inner.process(dt);
        self.print_log();
        if self.recorder.is_some() && self.player.done_showing() {
            self.quit = true;
        }
        going && !self.quit
    }

    fn physics_process(&mut self, fixed_dt: f32) {
        self.inner.physics_process(fixed_dt);
    }

    fn draw(&mut self) {
        let overlay = self.player.overlay();
        self.inner.rendering_mut().overlay = overlay;
        self.inner.draw();
        self.player.dialog_buttons = self.inner.rendering().overlay.dialog_buttons.clone();
        // The Shell dialog is not part of the film, nor the first
        // moments, while the window takes its size.
        if let Some(rec) = self.recorder.as_mut()
            && *self.player.status() != player::Status::Asking
            && self.player.started()
        {
            let vp = self.inner.rendering().viewport();
            if let Some(image) = self.inner.rendering_mut().read_back(vp) {
                rec.frame(&image);
            }
        }
    }

    fn finalize(&mut self) {
        if let Some(rec) = self.recorder.as_mut() {
            rec.finish();
        }
        self.inner.finalize();
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.inner.resize(width, height);
    }

    fn take_errors(&mut self) -> Vec<String> {
        self.inner.take_errors()
    }

    fn take_warnings(&mut self) -> Vec<String> {
        self.inner.take_warnings()
    }

    /// While the demo plays, every frame is drawn (the editor's rest cap
    /// would make the pointer stutter) and the system pointer keeps its
    /// shape; after, the editor's last cap is given back.
    fn take_requests(&mut self) -> Vec<PlatformRequest> {
        let mut out = Vec::new();
        if std::mem::take(&mut self.maximize) {
            out.push(PlatformRequest::Maximize);
        }
        let playing = !self.player.status().over();
        for r in self.inner.take_requests() {
            match r {
                PlatformRequest::FrameCap(cap) if playing => self.cap = Some(cap),
                PlatformRequest::Cursor(_) if playing => {}
                other => out.push(other),
            }
        }
        if playing && !self.uncapped {
            self.uncapped = true;
            out.push(PlatformRequest::FrameCap(None));
        }
        if !playing && self.uncapped {
            self.uncapped = false;
            if let Some(cap) = self.cap.take() {
                out.push(PlatformRequest::FrameCap(cap));
            }
        }
        out
    }
}

impl<R: RenderingServer, A: AudioServer> InputSink for DemoLoop<R, A> {
    fn set_input(&mut self, input: Input) {
        let synthetic = self.player.frame(
            &input,
            self.dt,
            &self.inner.tree,
            self.inner.rendering().seen(),
        );
        self.inner.set_input(synthetic);
    }
}

/// `ember-editor demo`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct DemoArgs {
    pub script: PathBuf,
    /// The game to play on (a copy of it); `None`: the start screen.
    pub game: Option<PathBuf>,
    /// The work folder (empty or new); default a fresh one in the
    /// system's temp folder.
    pub work: Option<PathBuf>,
    pub speed: f64,
    /// `dark` or `light`; default the editor's own default.
    pub theme: Option<String>,
    /// Save the frames (and an mp4 with ffmpeg) in this folder.
    pub record: Option<PathBuf>,
    /// No window: play at full speed on a stand-in renderer and say
    /// whether the demo got to its end (an end-to-end test).
    pub check: bool,
    /// The window's size.
    pub window: WindowSize,
}

/// How big a demo's window is (`--window`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowSize {
    /// As large as the screen's usable area allows (not fullscreen):
    /// the most room for the viewer and a recording. Where the window
    /// cannot learn the screen's size (only macOS can), the editor's
    /// own size.
    #[default]
    Max,
    /// The editor's own window size, the same on every screen: a
    /// recording the same size each time.
    Editor,
    /// This many points wide and high.
    Points(u32, u32),
}

impl WindowSize {
    fn parse(v: &str) -> Result<Self, String> {
        let bad = || format!("--window {v}: max, editor, or a size like 1280x800");
        match v {
            "max" => Ok(Self::Max),
            "editor" => Ok(Self::Editor),
            _ => {
                let (w, h) = v.split_once('x').ok_or_else(bad)?;
                let n = |t: &str| {
                    t.parse::<u32>()
                        .ok()
                        .filter(|n| (320..=8192).contains(n))
                        .ok_or_else(bad)
                };
                Ok(Self::Points(n(w)?, n(h)?))
            }
        }
    }

    /// The size the window opens at.
    fn opening(self) -> (i32, i32) {
        match self {
            Self::Points(w, h) => (w as i32, h as i32),
            Self::Max | Self::Editor => (crate::app::WINDOW_W as i32, crate::app::WINDOW_H as i32),
        }
    }
}

/// `speed` is checked finite (0.1 to 10), so equality is total.
impl Eq for DemoArgs {}

pub const USAGE: &str = "usage: ember-editor demo <script.luau> [<game folder>] [--speed X] \
     [--theme dark|light] [--window max|editor|WxH] [--work <empty folder>] \
     [--record <folder>] [--check]";

impl DemoArgs {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut words = Vec::new();
        let mut speed = 1.0;
        let (mut theme, mut work, mut record) = (None, None, None);
        let mut check = false;
        let mut window = WindowSize::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = |name: &str| {
                it.next()
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match a.as_str() {
                "--speed" => {
                    let v = value("--speed")?;
                    speed = v
                        .parse::<f64>()
                        .ok()
                        .filter(|s| (0.1..=10.0).contains(s))
                        .ok_or_else(|| format!("--speed {v}: a number from 0.1 to 10"))?;
                }
                "--theme" => {
                    let v = value("--theme")?;
                    if v != "dark" && v != "light" {
                        return Err(format!("--theme {v}: dark or light"));
                    }
                    theme = Some(v);
                }
                "--work" => work = Some(PathBuf::from(value("--work")?)),
                "--record" => record = Some(PathBuf::from(value("--record")?)),
                "--check" => check = true,
                "--window" => window = WindowSize::parse(&value("--window")?)?,
                f if f.starts_with('-') => return Err(format!("unknown option {f}")),
                w => words.push(PathBuf::from(w)),
            }
        }
        let mut words = words.into_iter();
        let script = words.next().ok_or("demo takes a script")?;
        let game = words.next();
        if words.next().is_some() {
            return Err("demo takes a script and at most one game folder".into());
        }
        Ok(Self {
            script,
            game,
            work,
            speed,
            theme,
            record,
            check,
            window,
        })
    }
}

/// The folder a demo works in: `work` if given (it must be empty or
/// not exist), else a new one in the system's temp folder. Holds
/// `home/` (the editor's settings and recent list for the run) and
/// `games/` (where the game is copied and New Game creates).
pub fn work_folder(work: Option<&Path>) -> Result<PathBuf, String> {
    let dir = match work {
        Some(w) => {
            if w.exists()
                && std::fs::read_dir(w)
                    .map_err(|e| format!("{}: {e}", w.display()))?
                    .next()
                    .is_some()
            {
                return Err(format!(
                    "{}: not empty; a demo works in an empty or new folder",
                    w.display()
                ));
            }
            w.to_path_buf()
        }
        None => {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            std::env::temp_dir().join(format!("ember-demo-{stamp}-{}", std::process::id()))
        }
    };
    for sub in ["home", "games"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(dir)
}

/// Folders a copied game leaves out: builds, exports, version control.
const SKIP: &[&str] = &["target", "export", "dist", "node_modules"];

/// Copy the game folder `from` into `into` (its name kept); the copy's
/// path. Hidden files and [`SKIP`] folders are left out.
pub fn copy_game(from: &Path, into: &Path) -> Result<PathBuf, String> {
    let dir = crate::project::project_dir(from)
        .ok_or_else(|| format!("{}: not a game folder (no game.eproject)", from.display()))?;
    let name = dir
        .canonicalize()
        .ok()
        .and_then(|d| d.file_name().map(|n| n.to_owned()))
        .unwrap_or_else(|| "game".into());
    let to = into.join(name);
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            let text = name.to_string_lossy();
            if text.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                if !SKIP.contains(&text.as_ref()) {
                    copy(&path, &to.join(&name))?;
                }
            } else {
                std::fs::copy(&path, to.join(&name))?;
            }
        }
        Ok(())
    }
    copy(&dir, &to).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(to)
}

/// The editor tree a demo starts on: the game at `game` opened, or the
/// start screen (New Game then defaults to `games`), with its settings
/// and recent list in `store`. Its window title.
pub fn start_tree(
    mut classes: ClassDB,
    game: Option<&Path>,
    games: &Path,
    store: ember_assets::storage::Storage,
) -> Result<(NodeTree, String), String> {
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    // New Game offers the work folder, never the user's own.
    let mut recent = crate::recent::RecentGames::load(&store);
    recent.last_location = Some(games.to_path_buf());
    recent.save(&store);
    match game {
        Some(dir) => {
            let opened = crate::project::open_project_on(dir, None, std::sync::Arc::new(classes))
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            crate::recent::remember(&store, &opened.project.name, &opened.dir);
            let title = format!("Ember Editor — {} (demo)", opened.project.name);
            Ok((build_app_tree(opened.app.with_storage(store)), title))
        }
        None => {
            let screen = StartScreen::new(classes, store);
            Ok((
                start::build_start_tree(screen),
                "Ember Editor (demo)".to_string(),
            ))
        }
    }
}

/// `ember-editor demo`: check the script, make the work folder, copy the
/// game, open the window and play. The exit code.
pub fn play(args: DemoArgs, classes: ClassDB) -> i32 {
    let source = match std::fs::read_to_string(&args.script) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ember-editor: {}: {e}", args.script.display());
            return 2;
        }
    };
    let name = args
        .script
        .file_stem()
        .map_or_else(|| "demo".into(), |s| s.to_string_lossy().into_owned());
    let path = args.script.display().to_string();
    let script = match DemoScript::new(&path, &source) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let work = match work_folder(args.work.as_deref()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("ember-editor: {e}");
            return 2;
        }
    };
    // SAFETY: set once, on the main thread, before the window or any
    // thread starts: every `editor_storage()` of this run reads it, so
    // the demo's settings and recent list stay in the work folder.
    unsafe { std::env::set_var("EMBER_EDITOR_HOME", work.join("home")) };
    if let Some(theme) = &args.theme {
        let home = work.join("home");
        let mut settings = crate::prefs::EditorSettings::load(&home);
        settings.set_theme_choice(if theme == "light" {
            crate::prefs::ThemeChoice::EmberLight
        } else {
            crate::prefs::ThemeChoice::EmberDark
        });
        if let Err(e) = settings.save(&home) {
            eprintln!("ember-editor: {}: {e}", home.display());
        }
    }
    let game = match args
        .game
        .as_deref()
        .map(|g| copy_game(g, &work.join("games")))
    {
        Some(Ok(g)) => Some(g),
        Some(Err(e)) => {
            eprintln!("ember-editor: {e}");
            return 2;
        }
        None => None,
    };
    println!("demo: {path}, working in {}", work.display());
    for problem in crate::app::themes::load_at_start(&work.join("home")) {
        eprintln!("ember-editor: {problem}");
    }
    let store = crate::recent::editor_storage();
    let (tree, title) = match start_tree(classes, game.as_deref(), &work.join("games"), store) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("ember-editor: {e}");
            return 1;
        }
    };
    if args.check {
        let opts = Options {
            fast: true,
            shell: ShellPolicy::Skip,
            ..Options::default()
        };
        let mut demo = headless(tree, Player::new(script, &path, opts));
        let finished = run_headless(&mut demo, HEADLESS_FRAMES);
        if !demo.player.status().over() {
            eprintln!("demo: still playing after {HEADLESS_FRAMES} frames");
        }
        return if finished { 0 } else { 1 };
    }
    let opts = Options {
        speed: args.speed,
        shell: ShellPolicy::Ask,
        ..Options::default()
    };
    let player = Player::new(script, &path, opts);
    let editor = SceneLoop::new(
        tree,
        Tap::new(ember_render_macroquad::MacroquadRenderer::new()),
        ember_audio_macroquad::MacroquadAudio::new(),
        Rect::new(0.0, 0.0, crate::app::WINDOW_W, crate::app::WINDOW_H),
    )
    .with_viewport_following_window();
    let mut demo = DemoLoop::new(editor, player);
    if let Some(dir) = &args.record {
        demo = demo.recording(Recorder::new(dir, &name));
    }
    if args.window == WindowSize::Max {
        demo = demo.maximized();
    }
    let (w, h) = args.window.opening();
    let window = ember_render_macroquad::WindowConfig::new(&title, w, h)
        .confirm_close(true)
        .high_dpi(true);
    ember_render_macroquad::run_window_with(window, demo);
    0
}

/// A demo with no window: the editor drawn on a stand-in renderer.
pub type Headless = DemoLoop<ember_servers::MockRenderer, ember_servers::MockAudio>;

/// Frames a headless run plays at most (half an hour of demo at 60).
pub const HEADLESS_FRAMES: usize = 108_000;

/// The editor `tree` with `player` in front, on a stand-in renderer the
/// editor's size.
pub fn headless(tree: NodeTree, player: Player) -> Headless {
    let editor = SceneLoop::new(
        tree,
        Tap::new(ember_servers::MockRenderer::new()),
        ember_servers::MockAudio::new(),
        Rect::new(0.0, 0.0, crate::app::WINDOW_W, crate::app::WINDOW_H),
    );
    DemoLoop::new(editor, player)
}

/// Play `demo` frame by frame until it is over (or `max` frames);
/// `true` when the script got to its end.
pub fn run_headless(demo: &mut Headless, max: usize) -> bool {
    if !demo.init() {
        return false;
    }
    for _ in 0..max {
        demo.set_input(Input::default());
        let going = demo.process(1.0 / 60.0);
        demo.draw();
        // The stand-in keeps every call it gets: a frame's are enough.
        demo.inner.rendering_mut().inner.clear_calls();
        if demo.player.status().over() || !going {
            break;
        }
    }
    *demo.player.status() == player::Status::Finished
}

/// Help › a demo: the built-in demo `index` in a new editor window, on
/// a fresh copy of the sample game or on the start screen, as the demo
/// asks (the window open now is left as it is). Started as
/// `ember-editor demo`, so the Shell dialog and the work folder are the
/// same as from a terminal.
pub fn launch_built_in(index: usize) -> Result<(), String> {
    let demo = BUILT_IN
        .get(index)
        .ok_or_else(|| format!("no built-in demo {index}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dir = std::env::temp_dir().join(format!(
        "ember-demo-{}-{stamp}-{}",
        demo.id,
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let script = dir.join(format!("{}.luau", demo.id));
    std::fs::write(&script, demo.script).map_err(|e| format!("{}: {e}", script.display()))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = std::process::Command::new(exe);
    command.arg("demo").arg(&script);
    if demo.sample_game {
        command.arg(write_sample_game(&dir)?);
    }
    command
        .arg("--work")
        .arg(dir.join("work"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("the demo did not start: {e}"))
}
