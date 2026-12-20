//! Run a game from its project folder (ADR-067).
//!
//! A project folder holds `game.eproject` (see
//! [`assets::project`](crate::assets::project)), its scenes and its
//! assets. [`run_project`] opens the window the project describes and
//! plays its main scene with the engine's built-in classes plus the ones
//! the game registers:
//!
//! ```no_run
//! fn main() {
//!     ember::run_project(env!("CARGO_MANIFEST_DIR"), |_classes| {
//!         // classes.register_node::<Player>();
//!     });
//! }
//! ```
//!
//! [`ProjectRun`] does the same with one more hook, on the tree once the
//! main scene is built (to add a persistent node, for example).
//! [`LoadedProject`] is the headless half: the tree, classes and action
//! map, ready for a [`SceneLoop`] on any servers (mocks in tests).
//!
//! A folder is read from the disk, so it is for native development.
//! A game that ships (or builds for the web) embeds its project files
//! and runs them with [`ProjectRun::embedded`].

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use ember_assets::project::{OpenProject, ProjectSource};
use ember_assets::{AssetError, AssetServer};
use ember_core::math::Rect;
use ember_core::{ClassDB, Image};
use ember_input::ActionMap;
use ember_render_macroquad::{WindowConfig, WindowIcon};
use ember_scene::{
    NodeTree, PackedScene, SceneError, SceneLoop, attach_resources, register_builtin,
};
use ember_servers::{AudioServer, RenderingServer};

pub use ember_assets::project::{
    DirSource, MemorySource, PROJECT_FILE, PROJECT_INDEX, Project, ProjectWindow, index_files,
    parse_index, shipped_files,
};

/// Why a project could not be loaded.
#[derive(Debug)]
pub enum ProjectError {
    /// The project file or a file it names: missing, unreadable, invalid.
    Asset(AssetError),
    /// The main scene did not parse or build.
    Scene(SceneError),
    /// The action map did not parse.
    Actions(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(e) => write!(f, "{e}"),
            Self::Scene(e) => write!(f, "main scene: {e}"),
            Self::Actions(e) => write!(f, "action map: {e}"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<AssetError> for ProjectError {
    fn from(e: AssetError) -> Self {
        Self::Asset(e)
    }
}

impl From<SceneError> for ProjectError {
    fn from(e: SceneError) -> Self {
        Self::Scene(e)
    }
}

/// A project read and its main scene built, not yet running.
pub struct LoadedProject {
    pub project: Project,
    /// The built-in classes plus the game's.
    pub classes: Arc<ClassDB>,
    /// The main scene, as the tree's root.
    pub tree: NodeTree,
    pub actions: Option<ActionMap>,
    pub icon: Option<Image>,
    /// Where scripts' `storage` saves: `None` is the player's own folder
    /// for the project's slug (`Storage::for_game`). Tests and tools give
    /// a folder of their own with [`with_storage`](Self::with_storage).
    pub storage: Option<ember_assets::storage::Storage>,
    /// The dev console over the game (v0.4 D2, ADR-098): on for a dev
    /// run ([`ProjectRun::dev_run`]) or when `game.eproject` says
    /// `dev_console: true`; off in an export otherwise.
    pub dev_console: bool,
}

impl LoadedProject {
    /// Read the project from `source`, register the built-in classes and
    /// then `register`'s, and build the main scene as the root. `assets`
    /// (an `AssetServer` over the same project) resolves `instance:`
    /// entries and attaches the tile sets and sprite frames nodes name;
    /// without it, instances fail and nothing is attached.
    pub fn load(
        source: &dyn ProjectSource,
        assets: Option<&AssetServer>,
        register: impl FnOnce(&mut ClassDB),
    ) -> Result<Self, ProjectError> {
        Self::load_from(source, assets, register, None)
    }

    /// [`load`](Self::load), the root built from `first` (a scene path
    /// in the project) instead of the main scene when given: the
    /// editor's "Play this scene" in a window (v0.4 D7.6).
    pub fn load_from(
        source: &dyn ProjectSource,
        assets: Option<&AssetServer>,
        register: impl FnOnce(&mut ClassDB),
        first: Option<&str>,
    ) -> Result<Self, ProjectError> {
        let OpenProject {
            project,
            main_scene,
            actions,
            icon,
        } = ember_assets::project::Project::open(source)?;
        let (scene_path, main_scene) = match first {
            Some(path) => (path.to_string(), source.read_text(path)?),
            None => (project.main_scene.clone(), main_scene),
        };
        let actions = actions
            .map(|text| ActionMap::from_ron(&text))
            .transpose()
            .map_err(|e| ProjectError::Actions(e.to_string()))?;

        let mut classes = ClassDB::new();
        register_builtin(&mut classes);
        register(&mut classes);
        // UI controls and `UiRoot` in scenes (v0.3 U4), after the
        // game's own classes: a game `Button` keeps its name.
        ember_ui::register_classes(&mut classes);

        let scene = PackedScene::from_ron(&main_scene)
            .map_err(|e| ProjectError::Scene(with_path(&scene_path, e)))?;
        let mut tree = NodeTree::new();
        let root = match assets {
            Some(assets) => scene.instantiate_with(&classes, assets, &mut tree),
            None => scene.instantiate(&classes, &mut tree),
        }
        .map_err(|e| ProjectError::Scene(with_path(&scene_path, e)))?;
        if let Some(assets) = assets {
            for failed in attach_resources(&mut tree, root, assets) {
                ember_core::log_warn!("⚠️  {}: {failed}", scene_path);
            }
        }
        tree.set_root(root);

        Ok(Self {
            dev_console: project.dev_console,
            project,
            classes: Arc::new(classes),
            tree,
            actions,
            icon,
            storage: None,
        })
    }

    /// The window the project asks for.
    pub fn window_config(&self) -> WindowConfig {
        let w = &self.project.window;
        let mut config = WindowConfig::new(self.project.title(), w.width as i32, w.height as i32)
            .resizable(w.resizable)
            .high_dpi(w.high_dpi)
            .fullscreen(w.fullscreen);
        if let Some(icon) = &self.icon {
            config = config.with_icon(window_icon(icon));
        }
        config
    }

    /// The loop that plays the project on `rendering` and `audio`: the
    /// classes for scene changes, the action map, and the virtual
    /// resolution if the project has one (else the viewport follows the
    /// window).
    pub fn scene_loop<R: RenderingServer, A: AudioServer>(
        self,
        rendering: R,
        audio: A,
    ) -> SceneLoop<R, A> {
        let w = &self.project.window;
        let (vw, vh) = w
            .virtual_resolution
            .map_or((w.width as f32, w.height as f32), |(x, y)| {
                (x as f32, y as f32)
            });
        let mut game = SceneLoop::new(self.tree, rendering, audio, Rect::new(0.0, 0.0, vw, vh))
            .with_class_db(self.classes);
        if let Some(map) = self.actions {
            game = game.with_action_map(map);
        }
        if w.virtual_resolution.is_some() {
            game.with_virtual_resolution(vw, vh)
                .with_canvas_fit(w.fit)
                .with_max_canvas(w.max_canvas.map(|(x, y)| (x as f32, y as f32)))
                .with_sharp_pixels(w.sharp_pixels)
                .with_backdrop(w.backdrop.as_deref())
        } else {
            game.with_viewport_following_window()
        }
    }
}

impl LoadedProject {
    /// Scripts' `storage` saves to `storage` instead of the player's
    /// save folder: a test's own temporary folder, so runs neither share
    /// a save nor touch the player's.
    pub fn with_storage(mut self, storage: ember_assets::storage::Storage) -> Self {
        self.storage = Some(storage);
        self
    }

    /// [`scene_loop`](Self::scene_loop) with the project's
    /// `AssetServer`, ready to play: with the `script` feature, its
    /// scripted nodes run (a [`LuaHost`](ember_script::LuaHost) reading
    /// `.luau` files through `assets`, ADR-068); without it they run as
    /// plain nodes, and a project with scripts says so once. Scripts'
    /// `storage` saves under the project's slug
    /// (`Storage::for_game`, v0.3 U1) unless
    /// [`with_storage`](Self::with_storage) gave another.
    pub fn playing<R: RenderingServer, A: AudioServer>(
        self,
        rendering: R,
        audio: A,
        assets: AssetServer,
    ) -> SceneLoop<R, A> {
        let assets = Arc::new(assets);
        let classes = self.classes.clone();
        let storage = self
            .storage
            .clone()
            .unwrap_or_else(|| ember_assets::storage::Storage::for_game(&self.project.slug));
        let scripted = self
            .tree
            .iter()
            .any(|(id, _)| self.tree.script(id).is_some());
        let dev_console = self.dev_console;
        let game = self
            .scene_loop(rendering, audio)
            .with_assets(assets.clone())
            .with_dev_console(dev_console);
        attach_scripts(game, scripted, classes, assets, storage)
    }
}

#[cfg(feature = "script")]
fn attach_scripts<R: RenderingServer, A: AudioServer>(
    game: SceneLoop<R, A>,
    _scripted: bool,
    classes: Arc<ClassDB>,
    assets: Arc<AssetServer>,
    storage: ember_assets::storage::Storage,
) -> SceneLoop<R, A> {
    ember_ui::register_script_signals();
    match ember_script::LuaHost::with_assets(assets) {
        Ok(host) => game.with_scripts(Box::new(host.with_classes(classes).with_storage(storage))),
        Err(e) => {
            ember_core::log_error!("⚠️  scripts cannot run: {e}");
            game
        }
    }
}

#[cfg(not(feature = "script"))]
fn attach_scripts<R: RenderingServer, A: AudioServer>(
    game: SceneLoop<R, A>,
    scripted: bool,
    _classes: Arc<ClassDB>,
    _assets: Arc<AssetServer>,
    _storage: ember_assets::storage::Storage,
) -> SceneLoop<R, A> {
    if scripted {
        ember_core::log_warn!(
            "⚠️  this project has scripts, but this build has no script support \
             (the `ember` crate's `script` feature): they will not run"
        );
    }
    game
}

/// A `SceneError` that says which file it came from.
fn with_path(path: &str, e: SceneError) -> SceneError {
    match e {
        SceneError::Parse(m) => SceneError::Parse(format!("{path}: {m}")),
        other => other,
    }
}

/// `image` at 16, 32 and 64 pixels square, each pixel the average of
/// the source pixels it covers.
pub fn window_icon(image: &Image) -> WindowIcon {
    WindowIcon {
        small: scaled(image, 16),
        medium: scaled(image, 32),
        big: scaled(image, 64),
    }
}

fn scaled(image: &Image, side: u32) -> Image {
    let (w, h) = (image.width().max(1), image.height().max(1));
    let src = image.as_bytes();
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        let (y0, y1) = span(y, side, h);
        for x in 0..side {
            let (x0, x1) = span(x, side, w);
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * image.width() + sx) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(src.get(i + c).copied().unwrap_or(0));
                    }
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            out.extend(sum.map(|s| (s / n.max(1)) as u8));
        }
    }
    Image::from_rgba8(side, side, out).expect("side × side × 4 bytes")
}

/// The source pixels `[start, end)` that target pixel `i` of `side`
/// covers, at least one.
fn span(i: u32, side: u32, len: u32) -> (u32, u32) {
    let start = (i * len / side).min(len - 1);
    let end = ((i + 1) * len / side).clamp(start + 1, len);
    (start, end)
}

type ClassHook = Box<dyn FnOnce(&mut ClassDB)>;
type TreeHook = Box<dyn FnOnce(&mut NodeTree)>;

/// [`run_project`] with a hook on the tree as well.
/// Where a [`ProjectRun`] reads the project.
enum Origin {
    /// A folder on the disk.
    Dir(PathBuf),
    /// Files built into the game (`include_str!`): a released binary
    /// needs no folder next to it, and the web build has none.
    Embedded(MemorySource),
    /// Files fetched once the window is open: [`PROJECT_INDEX`] first,
    /// then what it lists (the web player).
    Fetched,
}

/// What the fetched project still needs, from what has arrived.
#[derive(Debug)]
pub enum FetchNeed {
    /// Fetch these next.
    Files(Vec<String>),
    /// Everything listed is here.
    Ready(MemorySource),
}

/// The next step of fetching a project: [`PROJECT_INDEX`], then every
/// path it lists. A file that failed to arrive is an error naming it.
pub fn fetch_need(fetched: &ember_render_macroquad::Fetched) -> Result<FetchNeed, ProjectError> {
    let arrived = |path: &str| -> Result<Option<&Vec<u8>>, ProjectError> {
        match fetched.get(path) {
            None => Ok(None),
            Some(Ok(bytes)) => Ok(Some(bytes)),
            // The fetch error itself (a 404, a closed connection) goes to
            // the console; the screen names the file.
            Some(Err(_)) => Err(ProjectError::Asset(AssetError::NotFound(path.to_string()))),
        }
    };
    let Some(index) = arrived(PROJECT_INDEX)? else {
        return Ok(FetchNeed::Files(vec![PROJECT_INDEX.to_string()]));
    };
    let index = String::from_utf8_lossy(index);
    let paths = parse_index(&index)?;
    let mut missing = Vec::new();
    let mut files = MemorySource::new();
    for path in &paths {
        match arrived(path)? {
            Some(bytes) => files.insert(path, bytes.clone()),
            None => missing.push(path.clone()),
        }
    }
    if missing.is_empty() {
        Ok(FetchNeed::Ready(files))
    } else {
        Ok(FetchNeed::Files(missing))
    }
}

pub struct ProjectRun {
    origin: Origin,
    classes: Option<ClassHook>,
    tree: Option<TreeHook>,
    dev: bool,
    first: Option<String>,
}

impl ProjectRun {
    /// The project in the folder `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::from_origin(Origin::Dir(root.into()))
    }

    /// The project held in `files` (paths relative to the project
    /// folder, `game.eproject` among them). Its `AssetServer` reads
    /// only those files.
    pub fn embedded(files: MemorySource) -> Self {
        Self::from_origin(Origin::Embedded(files))
    }

    /// The project the page serves: the web player. [`run`](Self::run)
    /// opens the window, fetches [`PROJECT_INDEX`] and the files it
    /// lists, then plays. [`load`](Self::load) cannot read it.
    pub fn fetched() -> Self {
        Self::from_origin(Origin::Fetched)
    }

    fn from_origin(origin: Origin) -> Self {
        Self {
            origin,
            classes: None,
            tree: None,
            dev: false,
            first: None,
        }
    }

    /// Start on `scene` (a path in the project, as `main_scene` is
    /// written) instead of the main scene. `ember-player <folder>
    /// --scene <path>` is one: the editor's "Play this scene" in a
    /// window (v0.4 D7.6).
    pub fn first_scene(mut self, scene: impl Into<String>) -> Self {
        self.first = Some(scene.into());
        self
    }

    /// A dev run (v0.4 D2): the dev console is on whatever
    /// `game.eproject` says. `ember-player <folder>` is one; an exported
    /// game, the web player and an embedded game are not.
    pub fn dev_run(mut self, dev: bool) -> Self {
        self.dev = dev;
        self
    }

    /// Register the game's classes, after the built-in ones.
    pub fn classes(mut self, register: impl FnOnce(&mut ClassDB) + 'static) -> Self {
        self.classes = Some(Box::new(register));
        self
    }

    /// Change the tree once the main scene is its root, before `ready`.
    pub fn tree(mut self, setup: impl FnOnce(&mut NodeTree) + 'static) -> Self {
        self.tree = Some(Box::new(setup));
        self
    }

    /// Load the project and run the hooks. The `AssetServer` over the
    /// project resolves `instance:` entries, scene changes by path, and
    /// the tile sets and sprite frames nodes name. Playing only reads the
    /// project: that server is [read-only](AssetServer::read_only), so a
    /// file seen for the first time gets its uid in memory and the
    /// folder, which may be an exported game's, is left as it was.
    pub fn load(self) -> Result<(LoadedProject, AssetServer), ProjectError> {
        let register = self.classes;
        let register = |db: &mut ClassDB| {
            if let Some(register) = register {
                register(db);
            }
        };
        let (mut loaded, assets) = match &self.origin {
            Origin::Dir(root) => {
                let assets = AssetServer::new(root)?.read_only();
                let loaded = LoadedProject::load_from(
                    &DirSource::new(root),
                    Some(&assets),
                    register,
                    self.first.as_deref(),
                )?;
                (loaded, assets)
            }
            Origin::Embedded(files) => {
                let assets = AssetServer::from_source(files.clone())?.read_only();
                let loaded = LoadedProject::load_from(
                    files,
                    Some(&assets),
                    register,
                    self.first.as_deref(),
                )?;
                (loaded, assets)
            }
            Origin::Fetched => {
                return Err(ProjectError::Asset(AssetError::Io(
                    "a fetched project loads once the window is open (ProjectRun::run)".into(),
                )));
            }
        };
        if let Some(setup) = self.tree {
            setup(&mut loaded.tree);
        }
        loaded.dev_console |= self.dev;
        Ok((loaded, assets))
    }

    /// Open the window and play. A project that does not load ends the
    /// program with the reason.
    pub fn run(self) {
        let place = match &self.origin {
            Origin::Dir(root) => format!("in {}", root.display()),
            Origin::Embedded(_) => "built into the game".to_string(),
            Origin::Fetched => return self.run_fetched(),
        };
        let dev = self.dev;
        let (loaded, assets) = match self.load() {
            Ok(ok) => ok,
            Err(e) => {
                eprintln!("ember: cannot run the project {place}: {e}");
                std::process::exit(1);
            }
        };
        let config = loaded.window_config();
        let game = loaded.playing(
            ember_render_macroquad::MacroquadRenderer::new(),
            ember_audio_macroquad::MacroquadAudio::new(),
            assets,
        );
        // Played from the editor in a window: its Profiler tab follows.
        #[cfg(not(target_arch = "wasm32"))]
        if dev && std::env::var_os(crate::profile_pipe::PROFILE_PIPE_ENV).is_some() {
            let game = crate::profile_pipe::ProfilePipe::over_stdio(game);
            return ember_render_macroquad::run_window_with(config, game);
        }
        let _ = dev;
        ember_render_macroquad::run_window_with(config, game);
    }
}

impl ProjectRun {
    /// [`run`](Self::run) for a fetched project: the window opens first
    /// (on the web the page gives the canvas its size), then the files
    /// come.
    fn run_fetched(self) {
        let mut hooks = Some((self.classes, self.tree));
        let config = WindowConfig::new("Ember", 800, 600);
        ember_render_macroquad::run_window_fetching(config, move |fetched| {
            use ember_render_macroquad::FetchStep;
            let fail = |e: ProjectError| FetchStep::Fail(format!("Cannot run this game:\n{e}"));
            let files = match fetch_need(fetched) {
                Ok(FetchNeed::Files(paths)) => return FetchStep::Files(paths),
                Ok(FetchNeed::Ready(files)) => files,
                Err(e) => return fail(e),
            };
            let Some((classes, tree)) = hooks.take() else {
                return FetchStep::Fail("the project was already started".into());
            };
            let mut run = ProjectRun::embedded(files);
            run.classes = classes;
            run.tree = tree;
            match run.load() {
                Ok((loaded, assets)) => FetchStep::Run(loaded.playing(
                    ember_render_macroquad::MacroquadRenderer::new(),
                    ember_audio_macroquad::MacroquadAudio::new(),
                    assets,
                )),
                Err(e) => fail(e),
            }
        });
    }
}

/// Run the project in the folder `root`, with the built-in classes and
/// those `register` adds (ADR-067).
pub fn run_project(root: impl Into<PathBuf>, register: impl FnOnce(&mut ClassDB) + 'static) {
    ProjectRun::new(root).classes(register).run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_servers::{MockAudio, MockRenderer};

    const SCENE: &str = r#"(
    format: 1,
    uid: "uid://test_main",
    nodes: [
        (name: "World", class: "Node2D", properties: {}),
        (name: "Map", class: "TileMap", parent: ".", properties: {}),
    ],
)"#;

    fn source(project: &str) -> MemorySource {
        MemorySource::new()
            .with(PROJECT_FILE, project)
            .with("scenes/main.escene", SCENE)
            .with(
                "actions.ron",
                r#"(actions: [(name: "jump", keys: [Space])])"#,
            )
    }

    #[test]
    fn the_main_scene_becomes_the_root_with_the_builtin_classes() {
        let src =
            source(r#"(name: "Coin Run", slug: "coin-run", main_scene: "scenes/main.escene")"#);
        let p = LoadedProject::load(&src, None, |_| {}).unwrap();
        let root = p.tree.root().unwrap();
        assert_eq!(p.tree.get(root).unwrap().name(), "World");
        assert!(p.tree.find(root, "Map").is_some());
        assert!(p.actions.is_none());
        let config = p.window_config();
        assert_eq!(
            (config.title.as_str(), config.width, config.height),
            ("Coin Run", 800, 600)
        );
    }

    #[test]
    fn another_scene_can_be_the_first_one_and_a_missing_one_is_named() {
        let src = source(r#"(name: "A", slug: "a", main_scene: "scenes/main.escene")"#).with(
            "scenes/room.escene",
            r#"(format: 1, uid: "uid://test_room", nodes: [(name: "Room", class: "Node2D", properties: {})])"#,
        );
        let p = LoadedProject::load_from(&src, None, |_| {}, Some("scenes/room.escene")).unwrap();
        let root = p.tree.root().unwrap();
        assert_eq!(p.tree.get(root).unwrap().name(), "Room");
        assert_eq!(
            p.project.main_scene, "scenes/main.escene",
            "the project is as written"
        );
        let missing = LoadedProject::load_from(&src, None, |_| {}, Some("scenes/nope.escene"));
        let e = missing.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("scenes/nope.escene"), "{e}");
        // `ProjectRun` reads it the same way.
        let (loaded, _) = ProjectRun::embedded(src)
            .first_scene("scenes/room.escene")
            .load()
            .unwrap();
        let root = loaded.tree.root().unwrap();
        assert_eq!(loaded.tree.get(root).unwrap().name(), "Room");
    }

    #[test]
    fn the_project_sets_actions_window_and_canvas() {
        let src = source(
            r#"(name: "A", slug: "a", main_scene: "scenes/main.escene", actions: Some("actions.ron"),
                window: (title: Some("A!"), width: 1280, height: 720, virtual_resolution: Some((320, 180)), high_dpi: true, resizable: false))"#,
        );
        let p = LoadedProject::load(&src, None, |_| {}).unwrap();
        assert!(p.actions.is_some());
        let config = p.window_config();
        assert_eq!(config.title, "A!");
        assert!(config.high_dpi && !config.resizable);
        let game = p.scene_loop(MockRenderer::new(), MockAudio::new());
        let vr = game.virtual_resolution().unwrap();
        assert_eq!(vr.size, glam::Vec2::new(320.0, 180.0));
        assert!(game.action_map().is_some());
    }

    /// A game class, written out by hand (`#[derive(Node)]` names
    /// `::ember`, which this crate cannot see as itself).
    #[derive(Default)]
    struct Player {
        name: String,
    }

    impl ember_core::Object for Player {
        fn class_name() -> &'static str {
            "Player"
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    impl ember_scene::NodeName for Player {
        fn name(&self) -> &str {
            &self.name
        }
        fn set_name(&mut self, name: String) {
            self.name = name;
        }
    }

    impl ember_scene::Node for Player {}

    #[test]
    fn the_game_registers_its_classes_after_the_builtin_ones() {
        let src = source(r#"(name: "A", slug: "a", main_scene: "scenes/main.escene")"#).with(
            "scenes/main.escene",
            r#"(format: 1, uid: "uid://test_hero", nodes: [(name: "World", class: "Node2D", properties: {}), (name: "Hero", class: "Player", parent: ".", properties: {})])"#,
        );
        let err = LoadedProject::load(&src, None, |_| {}).err().unwrap();
        assert!(matches!(err, ProjectError::Scene(_)), "{err}");
        let p = LoadedProject::load(&src, None, |db| {
            ember_scene::ClassDbNodes::register_node::<Player>(db);
        })
        .unwrap();
        let root = p.tree.root().unwrap();
        let hero = p.tree.find(root, "Hero").unwrap();
        assert!(p.tree.get(hero).unwrap().as_any().is::<Player>());
    }

    #[test]
    fn errors_name_the_file() {
        let bad_scene = source(r#"(name: "A", slug: "a", main_scene: "scenes/main.escene")"#)
            .with("scenes/main.escene", "(nodes: oops");
        let err = LoadedProject::load(&bad_scene, None, |_| {})
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("scenes/main.escene"), "{err}");

        let bad_actions = source(
            r#"(name: "A", slug: "a", main_scene: "scenes/main.escene", actions: Some("actions.ron"))"#,
        )
        .with("actions.ron", "nope");
        let err = LoadedProject::load(&bad_actions, None, |_| {})
            .err()
            .unwrap();
        assert!(matches!(err, ProjectError::Actions(_)));
    }

    #[test]
    fn a_fetched_project_asks_for_the_index_then_its_files() {
        use ember_render_macroquad::Fetched;
        let mut fetched = Fetched::new();
        let next = |f: &Fetched| match fetch_need(f).unwrap() {
            FetchNeed::Files(p) => p,
            FetchNeed::Ready(_) => vec!["<ready>".into()],
        };
        assert_eq!(next(&fetched), vec![PROJECT_INDEX.to_string()]);
        fetched.insert(
            PROJECT_INDEX.into(),
            Ok(b"game.eproject\nscenes/main.escene\n".to_vec()),
        );
        assert_eq!(
            next(&fetched),
            vec!["game.eproject".to_string(), "scenes/main.escene".into()]
        );
        fetched.insert(
            "game.eproject".into(),
            Ok(br#"(name: "A", slug: "a", main_scene: "scenes/main.escene")"#.to_vec()),
        );
        fetched.insert("scenes/main.escene".into(), Ok(SCENE.as_bytes().to_vec()));
        let FetchNeed::Ready(files) = fetch_need(&fetched).unwrap() else {
            panic!("all files are here");
        };
        let p = LoadedProject::load(&files, None, |_| {}).unwrap();
        assert!(p.tree.root().is_some());

        fetched.insert("scenes/main.escene".into(), Err("404".into()));
        let err = fetch_need(&fetched).unwrap_err().to_string();
        assert_eq!(err, "asset `scenes/main.escene` not found");
    }

    #[test]
    fn the_icon_is_scaled_to_the_three_sizes() {
        let mut image = Image::new(128, 128);
        image.set_pixel(0, 0, ember_core::Color::WHITE);
        let icon = window_icon(&image);
        assert_eq!(
            (icon.small.width(), icon.medium.width(), icon.big.width()),
            (16, 32, 64)
        );
        // The white pixel is one of the 2×2 pixels the big icon's first
        // pixel covers: a quarter of its brightness.
        assert_eq!(icon.big.as_bytes()[0], 63);
        let tiny = window_icon(&Image::new(8, 8));
        assert_eq!(tiny.big.as_bytes().len(), 64 * 64 * 4);
    }
}
