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

use crate::{Document, EditorError};
use ember_assets::AssetServer;
use ember_core::ClassDB;
use ember_core::main_loop::{FIXED_DT, MAX_FRAME_DT};
use ember_input::{ActionMap, ActionResolver, Input};
use ember_scene::{DrawContext, NodeTree, SceneLibrary, Servers};
use ember_servers::{LinearPhysics, MockAudio, RenderingServer};
use std::path::PathBuf;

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
}

impl PlaySession {
    /// Build the play tree from `doc` and run its `ready`, then any
    /// scene change asked for there. An error leaves nothing running.
    pub fn start(
        doc: &Document,
        action_map: Option<&ActionMap>,
        rendering: &mut dyn RenderingServer,
    ) -> Result<Self, EditorError> {
        let scene = doc.to_scene()?;
        let assets = match doc.assets() {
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
        let mut play = Self {
            tree,
            backends: Backends {
                physics: LinearPhysics::new(),
                audio: MockAudio::new(),
                input: Input::default(),
            },
            actions: action_map.cloned().map(ActionResolver::new),
            accumulator: 0.0,
            scene_dir: doc.scene_dir(),
            assets,
        };
        play.tree.flush(&mut play.backends.servers(rendering));
        play.resolve_tile_sets();
        match play.apply_scene_change(rendering, doc.classes()) {
            PlayStep::Failed(e) => Err(EditorError::Play(e)),
            PlayStep::Quit | PlayStep::Running => Ok(play),
        }
    }

    /// The play tree (read-only: the editor shows, never edits it).
    pub fn tree(&self) -> &NodeTree {
        &self.tree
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
        self.accumulator += dt;
        while self.accumulator >= FIXED_DT {
            let mut servers = self.backends.servers(rendering);
            self.tree.physics_process(&mut servers, FIXED_DT);
            self.accumulator -= FIXED_DT;
        }
        let mut servers = self.backends.servers(rendering);
        self.tree.process(&mut servers, dt);
        match self.apply_scene_change(rendering, classes) {
            PlayStep::Running if self.tree.quit_requested() => PlayStep::Quit,
            step => step,
        }
    }

    /// Draw the play tree (the caller sets the camera and clip).
    pub fn draw(&self, ctx: &mut DrawContext) {
        self.tree.draw(ctx);
    }

    fn apply_scene_change(
        &mut self,
        rendering: &mut dyn RenderingServer,
        classes: &ClassDB,
    ) -> PlayStep {
        if !self.tree.scene_change_pending() {
            return PlayStep::Running;
        }
        let library = SceneLibrary::new(Some(classes), self.assets.as_ref());
        let mut servers = self.backends.servers(rendering);
        match self.tree.apply_scene_change(&mut servers, &library) {
            Some(Err(e)) => PlayStep::Failed(e.to_string()),
            _ => {
                self.resolve_tile_sets();
                PlayStep::Running
            }
        }
    }

    /// Maps the game did not give a set in `ready` read theirs from disk,
    /// as in the edit view (ADR-055).
    fn resolve_tile_sets(&mut self) {
        if let Some(dir) = &self.scene_dir {
            crate::document::resolve_tile_sets_in(&mut self.tree, dir);
        }
    }
}

/// The play tree's own servers: muted audio, fresh physics, its input.
struct Backends {
    physics: LinearPhysics,
    audio: MockAudio,
    input: Input,
}

impl Backends {
    fn servers<'a>(&'a mut self, rendering: &'a mut dyn RenderingServer) -> Servers<'a> {
        Servers {
            rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
        }
    }
}
