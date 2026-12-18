//! Play / Stop (ADR-056): the scene being edited, run as the game runs
//! it, in a tree of its own.
//!
//! [`PlaySession::start`] builds a **separate** [`NodeTree`] from
//! [`Document::to_scene`] (the same path a game takes from its file)
//! with the document's `ClassDB`, and readies it. [`PlaySession::frame`]
//! steps it like `FrameStepper` + `SceneLoop` do: `physics_process` at
//! the fixed step, then `process`, then the frame's scene change
//! (ADR-054). The editor draws it in the preview with
//! [`PlaySession::draw`]. Stop drops the session: the document, its undo
//! stack and its dirty flag never saw it.
//!
//! Audio is muted (a `MockAudio`), physics is a fresh `LinearPhysics`,
//! and input is what the editor passes in, already in canvas units; the
//! game's action map resolves actions on it as `SceneLoop` does
//! (ADR-052).
//!
//! Scripts run (v0.3 E7): a `LuaHost` reads them from the resource
//! folder, as `ember-player` does. What they `print`, and the script
//! errors the tree reports, collect in [`PlaySession::output`] for the
//! Output panel. The host is not `Send`, and editor nodes must be: it
//! lives in a thread-local table, keyed by the session, for the
//! session's life.
//!
//! Hot reload (v0.3 U2): [`PlaySession::watch`], called every frame,
//! looks at the files twice a second. Scripts whose text changed (on
//! disk, or in the script view through [`PlaySession::set_script_text`])
//! are swapped into the running game: nodes keep their state, a failed
//! script starts again from `ready`. Textures, sounds and other assets
//! reload in place. A changed scene file can't be patched into a
//! running tree: `watch` names it and the editor restarts Play.

use crate::{Document, EditorError};
use ember_assets::AssetServer;
use ember_core::ClassDB;
use ember_core::Variant;
use ember_core::main_loop::{FIXED_DT, MAX_FRAME_DT};
use ember_input::{ActionMap, ActionResolver, Input, StepInput};
use ember_scene::ScriptHost;
use ember_scene::{
    DrawContext, NodeId, NodeTree, SceneChange, SceneLibrary, Servers, attach_resources,
};
use ember_servers::{LinearPhysics, MockAudio, RenderingServer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

thread_local! {
    /// Each running session's script host, by session.
    static HOSTS: RefCell<HashMap<u64, ember_script::LuaHost>> = RefCell::new(HashMap::new());
}
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

/// Run `f` with session `id`'s script host, if it has one.
fn with_host<R>(id: Option<u64>, f: impl FnOnce(Option<&dyn ScriptHost>) -> R) -> R {
    HOSTS.with(|hosts| {
        let hosts = hosts.borrow();
        let host = id
            .and_then(|id| hosts.get(&id))
            .map(|h| h as &dyn ScriptHost);
        f(host)
    })
}

/// A line of the Output panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputLine {
    /// A script's `print`.
    Print(String),
    /// A script error (the script stops) or a failed scene change.
    Error(String),
    /// Something the game should know, that did not stop it.
    Warning(String),
    /// What the editor did to the running game (a hot reload).
    Info(String),
    /// A Play started (`Playing main.escene · 14:39`): a muted rule
    /// across the Output, which keeps the lines of the Plays before.
    Divider(String),
}

impl OutputLine {
    pub fn text(&self) -> &str {
        match self {
            Self::Print(t)
            | Self::Error(t)
            | Self::Warning(t)
            | Self::Info(t)
            | Self::Divider(t) => t,
        }
    }
}

/// What one [`PlaySession::frame`] ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayStep {
    /// Keep playing.
    Running,
    /// The game called `ctx.quit()`: in the editor that means Stop.
    Quit,
    /// A scene change failed; play stops with this message.
    Failed(String),
}

/// A running Play: the play tree and the servers it runs against.
pub struct PlaySession {
    tree: NodeTree,
    backends: Backends,
    actions: Option<ActionResolver>,
    accumulator: f32,
    /// Where a scene change's tile sets are read from (the scene's folder).
    scene_dir: Option<PathBuf>,
    /// A fresh `AssetServer` on the document's scene folder, so
    /// `instance:` entries and path scene changes resolve (ADR-060).
    assets: Option<AssetServer>,
    /// A fresh `AssetServer` on the document's resource folder (the
    /// project's, ADR-069): what nodes load their textures, fonts and
    /// sounds through, as in the game.
    resources: Option<AssetServer>,
    /// This session's key in `HOSTS`, when scripts run.
    host: Option<u64>,
    /// Prints and errors not taken yet.
    output: Arc<Mutex<Vec<OutputLine>>>,
    /// Script texts the script view holds, read before the files.
    unsaved: Arc<Mutex<HashMap<String, String>>>,
    /// Seconds to the next look at the files.
    watch_in: f32,
    /// The played scene's file and when it last changed.
    scene_file: Option<(PathBuf, Option<std::time::SystemTime>)>,
    /// The last draw's time (f64 bits) and requests, when profiling:
    /// `draw` is `&self`, so the next frame closes the profile (D3).
    drawn: Mutex<Option<(f64, u64)>>,
    /// Where each node built from a scene file sat in it, by path from
    /// its root (`""` for the root): what the live inspector maps to
    /// the open scene (D4). Nodes made since are not here.
    origins: HashMap<NodeId, String>,
    /// The file the running scene was built from (canonical), when a
    /// file: the played one, then each scene change to a path.
    running_file: Option<PathBuf>,
    /// Scene changes since Play started.
    scene_changes: u32,
    /// This session among those of the editor's life.
    serial: u64,
}

/// How long one script callback may run before Play stops the script: a
/// loop that never ends must not take the editor and unsaved work down.
pub const SCRIPT_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// How often [`PlaySession::watch`] looks at the files, in seconds.
pub const WATCH_EVERY: f32 = 0.5;

fn stamp(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Drop for PlaySession {
    fn drop(&mut self) {
        if let Some(id) = self.host {
            // `try_with`: the table may be gone at thread exit.
            let _ = HOSTS.try_with(|h| h.borrow_mut().remove(&id));
        }
    }
}

impl PlaySession {
    /// Build the play tree from `doc` and run its `ready`, then any
    /// scene change asked for there. An error leaves nothing running.
    pub fn start(
        doc: &Document,
        action_map: Option<&ActionMap>,
        rendering: &mut dyn RenderingServer,
    ) -> Result<Self, EditorError> {
        Self::start_with(doc, action_map, rendering, HashMap::new())
    }

    /// [`start`](Self::start), the scripts in `unsaved` (path → text)
    /// read from there instead of their files: Play runs what the
    /// script view holds, saved or not.
    pub fn start_with(
        doc: &Document,
        action_map: Option<&ActionMap>,
        rendering: &mut dyn RenderingServer,
        unsaved: HashMap<String, String>,
    ) -> Result<Self, EditorError> {
        let scene = doc.to_scene()?;
        let assets = match doc.assets() {
            Some(a) => {
                Some(AssetServer::new(a.root()).map_err(|e| EditorError::Io(e.to_string()))?)
            }
            None => None,
        };
        let resources = match doc.resource_assets() {
            Some(a) => {
                Some(AssetServer::new(a.root()).map_err(|e| EditorError::Io(e.to_string()))?)
            }
            None => None,
        };
        let mut tree = NodeTree::new();
        let root = match &assets {
            Some(a) => scene.instantiate_with(doc.classes(), a, &mut tree)?,
            None => scene.instantiate(doc.classes(), &mut tree)?,
        };
        tree.set_root(root);
        if let Some(r) = &resources {
            attach_resources(&mut tree, root, r);
        }
        let origins = scene_paths(&tree, root);
        let output = Arc::new(Mutex::new(Vec::new()));
        let unsaved = Arc::new(Mutex::new(unsaved));
        let texts = unsaved.clone();
        let host = resources.as_ref().map(|r| {
            ember_ui::register_script_signals();
            let root = r.root().to_path_buf();
            // The game's own saves, as `ember-player` gives them (U1).
            let store = std::fs::read_to_string(root.join(ember_assets::project::PROJECT_FILE))
                .ok()
                .and_then(|t| ember_assets::project::Project::from_ron(&t).ok())
                .map(|p| ember_assets::storage::Storage::for_game(&p.slug));
            let sink = output.clone();
            let made = ember_script::LuaHost::new(move |p| {
                let held = texts.lock().ok().and_then(|t| t.get(p).cloned());
                held.or_else(|| std::fs::read_to_string(root.join(p)).ok())
            })
            .map_err(|e| e.to_string());
            match made {
                Ok(host) => {
                    let host = match store {
                        Some(s) => host.with_storage(s),
                        None => host,
                    };
                    let host = host
                        .with_classes(doc.shared_classes())
                        .with_time_limit(SCRIPT_LIMIT)
                        .with_print(move |line| {
                            if let Ok(mut out) = sink.lock() {
                                out.push(OutputLine::Print(line.to_string()));
                            }
                        });
                    let id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
                    HOSTS.with(|h| h.borrow_mut().insert(id, host));
                    Some(id)
                }
                Err(e) => {
                    if let Ok(mut out) = output.lock() {
                        out.push(OutputLine::Warning(format!("scripts cannot run: {e}")));
                    }
                    None
                }
            }
        });
        let mut play = Self {
            tree,
            backends: Backends {
                physics: LinearPhysics::new(),
                audio: MockAudio::new(),
                input: Input::default(),
                steps: StepInput::new(),
            },
            actions: action_map.cloned().map(ActionResolver::new),
            accumulator: 0.0,
            scene_dir: doc.scene_dir(),
            assets,
            resources,
            host: host.flatten(),
            output,
            unsaved,
            watch_in: WATCH_EVERY,
            scene_file: doc.path().map(|p| (p.to_path_buf(), stamp(p))),
            drawn: Mutex::new(None),
            origins,
            running_file: doc.path().map(canonical),
            scene_changes: 0,
            serial: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
        };
        // Sets found next to the scene, for maps the project's paths
        // missed, before `ready` loads their atlas.
        play.resolve_tile_sets();
        with_host(play.host, |scripts| {
            play.tree.flush(
                &mut play
                    .backends
                    .servers(rendering, play.resources.as_ref(), scripts),
            )
        });
        play.resolve_tile_sets();
        let step = play.apply_scene_change(rendering, doc.classes());
        play.collect_errors();
        match step {
            PlayStep::Failed(e) => Err(EditorError::Play(e)),
            PlayStep::Quit | PlayStep::Running => Ok(play),
        }
    }

    /// The play tree (read-only: the editor shows, never edits it).
    pub fn tree(&self) -> &NodeTree {
        &self.tree
    }

    /// What the game asked of the window since the last call (ADR-093).
    pub fn take_requests(&mut self) -> Vec<ember_core::PlatformRequest> {
        self.tree.take_platform_requests()
    }

    /// Prints and errors since the last call, oldest first.
    pub fn take_output(&mut self) -> Vec<OutputLine> {
        self.collect_errors();
        self.output
            .lock()
            .map(|mut o| std::mem::take(&mut *o))
            .unwrap_or_default()
    }

    /// Scripts run in this session.
    pub fn runs_scripts(&self) -> bool {
        self.host.is_some()
    }

    fn collect_errors(&mut self) {
        let warnings = self.tree.take_script_warnings();
        let errors = self.tree.take_script_errors();
        if let Ok(mut out) = self.output.lock() {
            out.extend(warnings.into_iter().map(OutputLine::Warning));
            out.extend(errors.into_iter().map(OutputLine::Error));
        }
    }

    /// The sounds the muted game asked for.
    pub fn audio(&self) -> &MockAudio {
        &self.backends.audio
    }

    /// The input the next frame sees, in canvas units. With an action
    /// map, its actions are resolved here (edges across frames).
    pub fn set_input(&mut self, mut input: Input) {
        if let Some(actions) = &mut self.actions {
            actions.resolve(&mut input);
        }
        self.backends.steps.feed(&input);
        self.backends.input = input;
    }

    /// One frame: `physics_process` 0..N times at `FIXED_DT`, `process`,
    /// then the scene change asked for in it, built with `classes`.
    pub fn frame(
        &mut self,
        dt: f32,
        rendering: &mut dyn RenderingServer,
        classes: &ClassDB,
    ) -> PlayStep {
        let dt = if dt > 0.0 { dt.min(MAX_FRAME_DT) } else { 0.0 };
        self.close_profile();
        self.accumulator += dt;
        with_host(self.host, |scripts| {
            while self.accumulator >= FIXED_DT {
                let mut servers =
                    self.backends
                        .step_servers(rendering, self.resources.as_ref(), scripts);
                self.tree.physics_process(&mut servers, FIXED_DT);
                self.backends.steps.stepped();
                self.accumulator -= FIXED_DT;
            }
            let mut servers = self
                .backends
                .servers(rendering, self.resources.as_ref(), scripts);
            self.tree.process(&mut servers, dt);
        });
        match self.apply_scene_change(rendering, classes) {
            PlayStep::Running if self.tree.quit_requested() => PlayStep::Quit,
            step => step,
        }
    }

    /// Run a console line in the running game (D2, ADR-098), between
    /// frames: in the game's VM, with the scene's root as `root`. A
    /// scene change it asks for happens now; script errors it caused
    /// go to the output as well.
    pub fn console(
        &mut self,
        line: &str,
        rendering: &mut dyn RenderingServer,
        classes: &ClassDB,
    ) -> ember_scene::ConsoleReply {
        let mut reply = with_host(self.host, |scripts| {
            let mut servers = self
                .backends
                .servers(rendering, self.resources.as_ref(), scripts);
            self.tree.run_console(&mut servers, line)
        });
        if let PlayStep::Failed(e) = self.apply_scene_change(rendering, classes) {
            reply
                .error
                .get_or_insert(format!("{e}; keeping the current scene"));
        }
        self.collect_errors();
        reply
    }

    /// What Tab completes in the console for `before`, the line up to
    /// the cursor (ADR-106), from the running game's VM. Nothing runs.
    pub fn complete_console(
        &mut self,
        before: &str,
        rendering: &mut dyn RenderingServer,
    ) -> ember_scene::Completion {
        with_host(self.host, |scripts| {
            let mut servers = self
                .backends
                .servers(rendering, self.resources.as_ref(), scripts);
            self.tree.complete_console(&mut servers, before)
        })
    }

    /// The script view's text for `path` (`Some`, saved or not), or
    /// the file again (`None`): what a hot reload reads for it.
    pub fn set_script_text(&mut self, path: &str, text: Option<String>) {
        if let Ok(mut held) = self.unsaved.lock() {
            match text {
                Some(t) => held.insert(path.to_string(), t),
                None => held.remove(path),
            };
        }
    }

    /// Take in the scripts changed since they were loaded, now (see
    /// [`watch`](Self::watch)). Each one is reported in the output: an
    /// [`OutputLine::Info`], or the error that kept its old code.
    pub fn reload_scripts(&mut self) {
        let reloaded = with_host(self.host, |host| {
            host.map(|h| self.tree.reload_scripts(h))
                .unwrap_or_default()
        });
        if let Ok(mut out) = self.output.lock() {
            for r in reloaded.into_iter().filter(|r| r.error.is_none()) {
                out.push(OutputLine::Info(format!("Reloaded {}", r.path)));
            }
        }
        self.collect_errors();
    }

    /// Hot reload, every frame (U2): twice a second, reload changed
    /// scripts and assets. Returns a scene file that changed (the
    /// played one, an instanced one, or one a script spawns): a running
    /// tree can't take it, so the caller restarts Play.
    pub fn watch(&mut self, dt: f32, rendering: &mut dyn RenderingServer) -> Option<String> {
        self.watch_in -= dt;
        if self.watch_in > 0.0 {
            return None;
        }
        self.watch_in = WATCH_EVERY;
        self.reload_scripts();
        let mut scene = None;
        if let Some((path, at)) = &mut self.scene_file {
            let now = stamp(path);
            if now != *at {
                *at = now;
                scene = Some(path.display().to_string());
            }
        }
        let audio = &mut self.backends.audio;
        let mut reloaded = Vec::new();
        if let Some(a) = &self.assets {
            reloaded.extend(a.reload_changed(Some(&mut *rendering), Some(&mut *audio)));
        }
        if let Some(r) = &self.resources {
            reloaded.extend(r.reload_changed(Some(&mut *rendering), Some(&mut *audio)));
        }
        if let Ok(mut out) = self.output.lock() {
            for (path, result) in reloaded {
                if path.ends_with(".escene") {
                    scene.get_or_insert(path);
                    continue;
                }
                out.push(match result {
                    Ok(()) => OutputLine::Info(format!("Reloaded {path}")),
                    // A shader's message starts with its file and line;
                    // the one before it goes on drawing (ADR-097).
                    Err(e) if path.ends_with(".eshader") => {
                        OutputLine::Error(format!("{e} (the shader before it goes on)"))
                    }
                    Err(e) => OutputLine::Warning(format!("{path}: not reloaded: {e}")),
                });
            }
        }
        scene
    }

    /// Draw the play tree (the caller sets the camera and clip).
    pub fn draw(&self, ctx: &mut DrawContext) {
        if !self.tree.profiling() {
            self.tree.draw(ctx);
            return;
        }
        let start = ember_core::perf::now();
        let before = ctx.render().draw_count();
        self.tree.draw(ctx);
        let secs = match (start, ember_core::perf::now()) {
            (Some(a), Some(b)) => b - a,
            _ => 0.0,
        };
        let calls = ctx.render().draw_count().saturating_sub(before);
        if let Ok(mut drawn) = self.drawn.lock() {
            *drawn = Some((secs, calls));
        }
    }

    /// Time the game's frames (D3, ADR-099): the Profiler tab and `perf`.
    pub fn set_profiling(&mut self, on: bool) {
        self.tree.set_profiling(on);
    }

    /// The last frame drawn, once profiling.
    pub fn profile(&self) -> &ember_scene::FrameProfile {
        self.tree.profile()
    }

    /// Close the profile of the frame drawn last.
    fn close_profile(&mut self) {
        let drawn = self.drawn.lock().ok().and_then(|mut d| d.take());
        if let Some((secs, calls)) = drawn {
            self.tree.end_profile_frame(secs, calls);
        }
    }

    fn apply_scene_change(
        &mut self,
        rendering: &mut dyn RenderingServer,
        classes: &ClassDB,
    ) -> PlayStep {
        if !self.tree.scene_change_pending() {
            return PlayStep::Running;
        }
        // The file a path change names, for the live inspector (D4).
        let to_file = self.tree.cancel_scene_change().map(|change| {
            let file = match &change {
                SceneChange::Path(p) => self.assets.as_ref().map(|a| canonical(&a.root().join(p))),
                _ => None,
            };
            self.tree.change_scene(change);
            file
        });
        let library = SceneLibrary::new(Some(classes), self.assets.as_ref());
        let changed = with_host(self.host, |scripts| {
            let mut servers = self
                .backends
                .servers(rendering, self.resources.as_ref(), scripts);
            self.tree.apply_scene_change(&mut servers, &library)
        });
        match changed {
            Some(Err(e)) => PlayStep::Failed(e.to_string()),
            Some(Ok(root)) => {
                self.scene_changes += 1;
                self.running_file = to_file.flatten();
                self.origins.retain(|id, _| self.tree.contains(*id));
                self.origins.extend(scene_paths(&self.tree, root));
                self.resolve_tile_sets();
                PlayStep::Running
            }
            None => {
                self.resolve_tile_sets();
                PlayStep::Running
            }
        }
    }

    // --- The live inspector (D4, ADR-102) ---

    /// Where `id` sat in the scene file it was built from (`""` for the
    /// root), or `None` for a node the game made since.
    pub fn scene_path_of(&self, id: NodeId) -> Option<&str> {
        self.origins.get(&id).map(String::as_str)
    }

    /// The file the running scene was built from (canonical), when it
    /// came from one.
    pub fn running_file(&self) -> Option<&std::path::Path> {
        self.running_file.as_deref()
    }

    /// This session's number, new at each Play (and each restart).
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Scene changes since Play started.
    pub fn scene_changes(&self) -> u32 {
        self.scene_changes
    }

    /// Set a property of a running node, between frames. Returns the
    /// value stored (a node may round or clamp it).
    pub fn set_property(
        &mut self,
        id: NodeId,
        key: &str,
        value: &Variant,
    ) -> Result<Variant, String> {
        let node = self
            .tree
            .get_mut(id)
            .ok_or_else(|| "the node is gone".to_string())?;
        let key = node
            .property_list()
            .iter()
            .copied()
            .find(|&k| k == key)
            .ok_or_else(|| format!("no property `{key}`"))?;
        if !node.set_property(key, value) {
            return Err(format!("`{key}` does not take that value"));
        }
        Ok(node.get_property(key).unwrap_or_else(|| value.clone()))
    }

    /// The running script's exported values of `id`, by name.
    pub fn exports(&self, id: NodeId) -> Vec<(String, Variant)> {
        let Some(instance) = self.tree.script(id).and_then(|s| s.instance()) else {
            return Vec::new();
        };
        with_host(self.host, |host| {
            let Some(host) = host else { return Vec::new() };
            host.exports(instance)
                .into_iter()
                .filter_map(|k| Some((k.clone(), host.export(instance, &k)?)))
                .collect()
        })
    }

    /// Change an exported value of `id`'s running script. Returns the
    /// value stored.
    pub fn set_export(
        &mut self,
        id: NodeId,
        key: &str,
        value: &Variant,
    ) -> Result<Variant, String> {
        let instance = self
            .tree
            .script(id)
            .and_then(|s| s.instance())
            .ok_or_else(|| "the node has no running script".to_string())?;
        with_host(self.host, |host| match host {
            Some(host) => host.set_export(instance, key, value),
            None => Err("scripts do not run".to_string()),
        })
    }

    /// Maps the game did not give a set in `ready` read theirs from disk,
    /// as in the edit view (ADR-055).
    fn resolve_tile_sets(&mut self) {
        if let Some(dir) = &self.scene_dir {
            crate::document::resolve_tile_sets_in(&mut self.tree, dir);
        }
    }
}

/// Each node under `root` by its path from it (`""` for the root).
fn scene_paths(tree: &NodeTree, root: NodeId) -> HashMap<NodeId, String> {
    fn walk(tree: &NodeTree, id: NodeId, path: String, out: &mut HashMap<NodeId, String>) {
        for &child in tree.children(id) {
            let Some(node) = tree.get(child) else {
                continue;
            };
            let p = if path.is_empty() {
                node.name().to_string()
            } else {
                format!("{path}/{}", node.name())
            };
            walk(tree, child, p.clone(), out);
            out.insert(child, p);
        }
    }
    let mut out = HashMap::new();
    out.insert(root, String::new());
    walk(tree, root, String::new(), &mut out);
    out
}

/// `path` with links and `..` resolved when it exists, as given if not.
pub(crate) fn canonical(path: &std::path::Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The play tree's own servers: muted audio, fresh physics, its input.
struct Backends {
    physics: LinearPhysics,
    audio: MockAudio,
    input: Input,
    /// `input` as physics steps see it (ADR-088).
    steps: StepInput,
}

impl Backends {
    /// [`servers`](Self::servers) for a physics step.
    fn step_servers<'a>(
        &'a mut self,
        rendering: &'a mut dyn RenderingServer,
        assets: Option<&'a AssetServer>,
        scripts: Option<&'a dyn ScriptHost>,
    ) -> Servers<'a> {
        Servers {
            rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: self.steps.input(),
            assets,
            scripts,
        }
    }

    fn servers<'a>(
        &'a mut self,
        rendering: &'a mut dyn RenderingServer,
        assets: Option<&'a AssetServer>,
        scripts: Option<&'a dyn ScriptHost>,
    ) -> Servers<'a> {
        Servers {
            rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets,
            scripts,
        }
    }
}
