//! `Document`: one opened scene, editable without a window.

use crate::value;
use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{ClassDB, Variant};
use ember_scene::{
    BUILTIN_CLASSES, ClassDbNodes, DrawContext, NodeGroup, NodeId, NodeOrigins, NodeTree,
    PackedScene, ProcessMode, PropertyHint, SceneConnection, SceneError, ScriptRef, Servers,
    TileMap, TileSet, attach_resources,
};
use ember_servers::{BoundsRecorder, RenderingServer};
use glam::Vec2;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum EditorError {
    Scene(SceneError),
    Io(String),
    /// The node id is not in the document.
    UnknownNode,
    /// The node has no exported property of that name.
    UnknownProperty(String),
    /// The text does not parse as the property's kind.
    BadValue {
        key: String,
        expected: &'static str,
    },
    /// The node refused a value of the right kind (e.g. out of range).
    Rejected(String),
    /// `save` on a document that has no path yet.
    NoPath,
    /// `add_node` with a class the `ClassDB` cannot build as a node.
    UnknownClass(String),
    /// Empty, contains `/`, or is `.` / `..`.
    InvalidName(String),
    /// A sibling already has that name (scene paths must be unique).
    NameTaken(String),
    /// The root cannot be removed or moved.
    IsRoot,
    /// A [`Shift`] with nowhere to go (first, last, no sibling above…).
    CannotMove(&'static str),
    /// A brush call on a node that is not a `TileMap`.
    NotATileMap,
    /// A symbol the map's `TileSet` does not list (or a blank one).
    UnknownTile(char),
    /// Terrain painting on a map whose tile set has no autotile rule.
    NoAutotile,
    /// Play could not start or had to stop (a scene change failed).
    Play(String),
    /// The node is inside an instance: its nested scene owns it
    /// (ADR-060). Also: nothing can be added under an instance.
    Locked,
    /// `add_instance` on a document opened without an `AssetServer`.
    NoAssets,
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(e) => write!(f, "{e}"),
            Self::Io(m) => write!(f, "{m}"),
            Self::UnknownNode => write!(f, "no such node"),
            Self::UnknownProperty(k) => write!(f, "no property `{k}`"),
            Self::BadValue { key, expected } => write!(f, "`{key}` expects {expected}"),
            Self::Rejected(k) => write!(f, "`{k}` rejected that value"),
            Self::NoPath => write!(f, "the scene has no file yet"),
            Self::UnknownClass(c) => write!(f, "no node class `{c}`"),
            Self::InvalidName(n) => write!(f, "`{n}` is not a valid node name"),
            Self::NameTaken(n) => write!(f, "a sibling is already called `{n}`"),
            Self::IsRoot => write!(f, "the root cannot be removed or moved"),
            Self::CannotMove(why) => write!(f, "cannot move: {why}"),
            Self::NotATileMap => write!(f, "not a TileMap"),
            Self::UnknownTile(c) => write!(f, "the tile set has no tile `{c}`"),
            Self::NoAutotile => write!(f, "the tile set has no autotile rule"),
            Self::Play(why) => write!(f, "play stopped: {why}"),
            Self::Locked => write!(f, "that node belongs to an instance (locked)"),
            Self::NoAssets => write!(f, "no scene folder to place instances from"),
        }
    }
}

impl std::error::Error for EditorError {}

impl From<SceneError> for EditorError {
    fn from(e: SceneError) -> Self {
        Self::Scene(e)
    }
}

/// A move in the outline, built on [`Document::reparent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// Swap with the sibling above.
    Up,
    /// Swap with the sibling below.
    Down,
    /// Become the last child of the sibling above.
    In,
    /// Leave the parent, landing just after it.
    Out,
}

/// One line of the outline (node tree panel).
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineRow {
    pub id: NodeId,
    pub name: String,
    pub class: &'static str,
    /// 0 for the root.
    pub depth: usize,
    /// For an instance root: the scene it instances (ADR-060).
    pub instance: Option<String>,
    /// Inside an instance: shown greyed, not editable.
    pub locked: bool,
}

/// One undoable edit (ADR-045). Each holds both states, so redo and undo
/// run the same change either way. Removed and un-added nodes stay in
/// the document's tree, detached, so every id stays valid.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    SetProperty {
        node: NodeId,
        key: &'static str,
        before: Variant,
        after: Variant,
    },
    /// `node` was inserted once; it is attached at `index` under `parent`.
    AddNode {
        node: NodeId,
        parent: NodeId,
        index: usize,
    },
    /// Like `AddNode`, for an instance of the scene at `path` (ADR-060):
    /// `node` is the instance root, built once with its contents.
    AddInstance {
        node: NodeId,
        parent: NodeId,
        index: usize,
        path: String,
    },
    /// `node` was at `index` under `parent`.
    RemoveNode {
        node: NodeId,
        parent: NodeId,
        index: usize,
    },
    RenameNode {
        node: NodeId,
        before: String,
        after: String,
    },
    /// From `(parent, index)` to `(parent, index)`.
    Reparent {
        node: NodeId,
        from: (NodeId, usize),
        to: (NodeId, usize),
    },
    /// Several commands as one undo step (a drag of many nodes, a
    /// paste): run in order, undone in reverse (E3).
    Batch(Vec<Command>),
    /// Attach, change or detach a node's script, its export values
    /// included (E4).
    SetScript {
        node: NodeId,
        before: Option<ScriptRef>,
        after: Option<ScriptRef>,
    },
    /// A node's groups, in order (E4).
    SetGroups {
        node: NodeId,
        before: Vec<String>,
        after: Vec<String>,
    },
    /// A node's process mode (`Disabled`: the tree's pause toggle).
    SetProcessMode {
        node: NodeId,
        before: ProcessMode,
        after: ProcessMode,
    },
    /// A scene connection added at `index` of the document's list (E4).
    Connect {
        index: usize,
        connection: SceneConnection,
    },
    /// The connection that was at `index` (E4).
    Disconnect {
        index: usize,
        connection: SceneConnection,
    },
}

impl Command {
    fn run(
        &self,
        tree: &mut NodeTree,
        conns: &mut Vec<SceneConnection>,
        forward: bool,
    ) -> Result<(), EditorError> {
        match self {
            Self::SetProperty {
                node,
                key,
                before,
                after,
            } => {
                let n = tree.get_mut(*node).ok_or(EditorError::UnknownNode)?;
                if !n.set_property(key, if forward { after } else { before }) {
                    return Err(EditorError::Rejected(key.to_string()));
                }
                // A path to a file changed: the node loads it in `ready`.
                if RELOAD_KEYS.contains(key) {
                    tree.request_ready(*node);
                }
            }
            Self::AddNode {
                node,
                parent,
                index,
            }
            | Self::AddInstance {
                node,
                parent,
                index,
                ..
            }
            | Self::RemoveNode {
                node,
                parent,
                index,
            } => {
                let added = !matches!(self, Self::RemoveNode { .. });
                let attach = added == forward;
                if attach {
                    tree.attach_at(*node, *parent, *index)?;
                } else {
                    tree.detach(*node)?;
                }
            }
            Self::RenameNode {
                node,
                before,
                after,
            } => {
                let n = tree.get_mut(*node).ok_or(EditorError::UnknownNode)?;
                n.set_name(if forward { after } else { before }.clone());
            }
            Self::Reparent { node, from, to } => {
                let (parent, index) = if forward { to } else { from };
                tree.detach(*node)?;
                tree.attach_at(*node, *parent, *index)?;
            }
            Self::SetScript {
                node,
                before,
                after,
            } => {
                let want = if forward { after } else { before };
                match want {
                    Some(script) => {
                        tree.set_script(*node, script.clone());
                    }
                    None => {
                        tree.clear_script(*node);
                    }
                }
            }
            Self::SetGroups {
                node,
                before,
                after,
            } => {
                let (from, to) = if forward {
                    (before, after)
                } else {
                    (after, before)
                };
                for g in from {
                    tree.remove_from_group(*node, g);
                }
                for g in to {
                    tree.add_to_group(*node, g);
                }
            }
            Self::SetProcessMode {
                node,
                before,
                after,
            } => {
                tree.get(*node).ok_or(EditorError::UnknownNode)?;
                tree.set_process_mode(*node, if forward { *after } else { *before });
            }
            Self::Connect { index, connection } | Self::Disconnect { index, connection } => {
                let add = matches!(self, Self::Connect { .. }) == forward;
                if add {
                    conns.insert((*index).min(conns.len()), connection.clone());
                } else if conns.get(*index) == Some(connection) {
                    conns.remove(*index);
                } else if let Some(at) = conns.iter().position(|c| c == connection) {
                    conns.remove(at);
                }
            }
            Self::Batch(commands) => {
                if forward {
                    for c in commands {
                        c.run(tree, conns, true)?;
                    }
                } else {
                    for c in commands.iter().rev() {
                        c.run(tree, conns, false)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// A script as a command keeps it: no host instance (the tree gives
/// one when the node is readied again).
fn fresh_script(s: ScriptRef) -> ScriptRef {
    let mut out = ScriptRef::new(s.path);
    out.overrides = s.overrides;
    out
}

/// Properties that name a file a node loads in `ready` (ADR-069): an
/// edit to one runs the node's `ready` again at the next
/// [`Document::ready`].
const RELOAD_KEYS: &[&str] = &["texture", "font", "stream", "material"];

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && name != "." && name != ".."
}

/// The tree shape and root [`Document::node_ids`] walked at, and what it
/// found.
type IdsMemo = ((u64, NodeId), Arc<[NodeId]>);

/// An opened scene: the nodes live in their own [`NodeTree`], built by
/// `PackedScene::instantiate_tracked` and saved with
/// `PackedScene::resave`, so ext resources, connections and properties
/// the nodes do not know come back on save.
pub struct Document {
    classes: Arc<ClassDB>,
    /// [`Self::node_ids`] and the tree shape and root it was walked at.
    ids_memo: std::sync::Mutex<Option<IdsMemo>>,
    /// Where `instance:` paths resolve (ADR-060); `None` for a scene
    /// opened without one (then it may not hold instances).
    assets: Option<AssetServer>,
    /// What the nodes load their files through (textures, fonts, tile
    /// sets): the project folder, the one holding `game.eproject` above
    /// the scene file (ADR-069). `None` outside a project: `assets`
    /// then serves.
    project_assets: Option<AssetServer>,
    tree: NodeTree,
    root: NodeId,
    /// The scene as opened: its header (uid, ext resources,
    /// connections) is written back on save.
    base: PackedScene,
    origins: NodeOrigins,
    connections: Vec<SceneConnection>,
    path: Option<PathBuf>,
    /// Applied commands; `history[..cursor]` are done, the rest redoable.
    history: Vec<Command>,
    cursor: usize,
    /// `cursor` at the last open or save; `None` once that state was
    /// dropped from the stack.
    saved_at: Option<usize>,
    /// Counts every change to the history (an edit, undo, redo, a
    /// grouping): see [`Self::revision`].
    revision: u64,
    /// The brush stroke being painted, recorded on [`Self::end_stroke`].
    stroke: Option<Stroke>,
    /// The file ended with a line break: saving keeps it (a file made
    /// by a script or a text editor saves back unchanged).
    final_newline: bool,
    /// A drag in progress (E3): each property's value before it,
    /// recorded as one command by [`Self::end_gesture`].
    gesture: Vec<(NodeId, &'static str, Variant)>,
    /// What each node drew in the last frame, in its own space, for
    /// nodes that give no bounds and no `size` (a HUD's text): what the
    /// editor outlines and picks for them. See [`Self::record_drawn`].
    drawn: std::sync::Mutex<HashMap<NodeId, Rect>>,
}

/// A copied node (E3): an instance by its path and what its root holds
/// (values, script with its exports, groups), or any
/// other subtree as a scene of its own.
#[derive(Debug, Clone)]
pub enum Clip {
    Instance {
        path: String,
        name: String,
        values: Vec<(&'static str, Variant)>,
        script: Option<ScriptRef>,
        groups: Vec<String>,
        process_mode: ProcessMode,
    },
    Tree(PackedScene),
}

/// An open brush stroke (ADR-055): the map and its `rows` before the
/// stroke's first cell. The whole stroke becomes one `SetProperty`.
#[derive(Debug, Clone)]
struct Stroke {
    map: NodeId,
    before: Variant,
}

impl Document {
    /// Run `ready` on the scene's nodes, as a game's first frame does,
    /// so nodes that set themselves up there (children, fonts) preview
    /// as they play. Does not mark the document dirty; a node that
    /// rewrites its own exported fields in `ready` changes what Save
    /// writes.
    ///
    /// Nodes load the files they name (textures, fonts) through
    /// [`Self::resource_assets`], whatever `servers.assets` holds. Call
    /// it again after edits: it readies nodes added since, and nodes
    /// whose file path was edited; nothing else runs twice.
    pub fn ready(&mut self, servers: &mut Servers) {
        let assets = self.project_assets.as_ref().or(self.assets.as_ref());
        let mut servers = Servers {
            rendering: &mut *servers.rendering,
            audio: &mut *servers.audio,
            physics: &mut *servers.physics,
            input: servers.input,
            assets,
            // The edit view never runs scripts.
            scripts: None,
        };
        self.tree.flush(&mut servers);
        // A `Camera2D` gives the tree its view when readied: the game's
        // screen, not the edit view, which shows the scene as it lies.
        self.tree.set_view(None);
        self.resolve_tile_sets();
    }

    /// Instantiate `scene` with `classes` (no file attached).
    pub fn from_scene(
        scene: &PackedScene,
        classes: impl Into<Arc<ClassDB>>,
    ) -> Result<Self, EditorError> {
        Self::from_scene_with(scene, classes, None)
    }

    /// Like [`Self::from_scene`], resolving `instance:` entries through
    /// `assets` (ADR-060). A cycle of instances is refused
    /// (`SceneError::InstanceCycle`).
    pub fn from_scene_with(
        scene: &PackedScene,
        classes: impl Into<Arc<ClassDB>>,
        assets: Option<AssetServer>,
    ) -> Result<Self, EditorError> {
        let classes = classes.into();
        let mut tree = NodeTree::new();
        let source = assets.as_ref().map(|a| a as &dyn ember_scene::SceneSource);
        let t = scene.instantiate_tracked_with(&classes, source, &mut tree)?;
        tree.set_root(t.root);
        let mut doc = Self {
            classes,
            assets,
            project_assets: None,
            tree,
            root: t.root,
            base: scene.clone(),
            origins: t.origins,
            connections: t.connections,
            path: None,
            history: Vec::new(),
            cursor: 0,
            saved_at: Some(0),
            revision: 0,
            ids_memo: Default::default(),
            stroke: None,
            final_newline: false,
            gesture: Vec::new(),
            drawn: Default::default(),
        };
        doc.attach_resources();
        Ok(doc)
    }

    /// Open a scene without instances (an `instance:` entry fails with
    /// `SceneError::Asset`; see [`Self::open_with`]).
    pub fn open(
        path: impl AsRef<Path>,
        classes: impl Into<Arc<ClassDB>>,
    ) -> Result<Self, EditorError> {
        Self::open_inner(path.as_ref(), classes.into(), None)
    }

    /// Open a scene whose `instance:` paths resolve through `assets`
    /// (rooted at the game's scene folder). Instances stay instances on
    /// save, and [`Self::add_instance`] can place more (ADR-060).
    pub fn open_with(
        path: impl AsRef<Path>,
        classes: impl Into<Arc<ClassDB>>,
        assets: AssetServer,
    ) -> Result<Self, EditorError> {
        Self::open_inner(path.as_ref(), classes.into(), Some(assets))
    }

    fn open_inner(
        path: &Path,
        classes: Arc<ClassDB>,
        assets: Option<AssetServer>,
    ) -> Result<Self, EditorError> {
        let scene = PackedScene::from_file(path)?;
        let mut doc = Self::from_scene_with(&scene, classes, assets)?;
        doc.path = Some(path.to_path_buf());
        doc.final_newline = std::fs::read(path).is_ok_and(|b| b.ends_with(b"\n"));
        // A read-only open (`--print`, `check`) records no new uid here either.
        let read_only = doc.assets.as_ref().is_some_and(AssetServer::is_read_only);
        doc.project_assets = match project_root(path) {
            Some(root) => {
                let assets = AssetServer::new(&root).map_err(|e| EditorError::Io(e.to_string()))?;
                Some(if read_only {
                    assets.read_only()
                } else {
                    assets
                })
            }
            None => None,
        };
        doc.attach_resources();
        doc.resolve_tile_sets();
        Ok(doc)
    }

    /// The `AssetServer` instances resolve through, if any.
    pub fn assets(&self) -> Option<&AssetServer> {
        self.assets.as_ref()
    }

    /// The `AssetServer` the nodes load their files through: the
    /// project folder's, else [`Self::assets`].
    pub fn resource_assets(&self) -> Option<&AssetServer> {
        self.project_assets.as_ref().or(self.assets.as_ref())
    }

    /// What the edit view's nodes reported since the last call: a
    /// material that names no shader, a shader that does not compile
    /// (v0.4 L2). The edit view runs no script, so nothing else.
    pub fn take_errors(&mut self) -> Vec<String> {
        self.tree.take_script_errors()
    }

    /// Read again the shader files changed on disk (saved in the script
    /// view), so the edit view draws the new ones: `(path, error)` for
    /// each that does not compile, the one before it going on.
    pub fn reload_shaders(&mut self, rendering: &mut dyn RenderingServer) -> Vec<(String, String)> {
        let Some(assets) = self.project_assets.as_ref().or(self.assets.as_ref()) else {
            return Vec::new();
        };
        let failed = assets
            .reload_changed(Some(rendering), None)
            .into_iter()
            .filter(|(path, _)| path.ends_with(".eshader"))
            .filter_map(|(path, r)| r.err().map(|e| (path, e.to_string())))
            .collect();
        // A node whose shader failed to load tries again in `ready`.
        let shaded: Vec<NodeId> = self
            .tree
            .iter()
            .filter(|(_, n)| n.material().is_some_and(|m| m.name.ends_with(".eshader")))
            .map(|(id, _)| id)
            .collect();
        for id in shaded {
            self.tree.request_ready(id);
        }
        failed
    }

    /// Give tile maps and animated sprites the tile sets and frames
    /// their paths name, read through [`Self::resource_assets`], before
    /// `ready` loads their textures (as a project's game does, ADR-067).
    /// Paths it cannot read are left to [`Self::resolve_tile_sets`].
    fn attach_resources(&mut self) {
        if let Some(assets) = self.project_assets.as_ref().or(self.assets.as_ref()) {
            attach_resources(&mut self.tree, self.root, assets);
        }
    }

    /// The classes, shared (to open another scene with them).
    pub fn shared_classes(&self) -> Arc<ClassDB> {
        Arc::clone(&self.classes)
    }

    /// The scene `id` instances, if it is an instance root (ADR-060).
    pub fn instance_of(&self, id: NodeId) -> Option<&str> {
        self.origins
            .get(&id)?
            .instance
            .as_ref()
            .map(|i| i.path.as_str())
    }

    /// `id` was built by a nested scene (inside an instance, not its
    /// root): it cannot be edited, renamed, moved or removed.
    pub fn is_locked(&self, id: NodeId) -> bool {
        self.origins.get(&id).is_some_and(|o| o.owner.is_some())
    }

    /// The instance root a locked node belongs to.
    pub fn owner_of(&self, id: NodeId) -> Option<NodeId> {
        self.origins.get(&id)?.owner
    }

    fn unlocked(&self, id: NodeId) -> Result<(), EditorError> {
        if self.is_locked(id) {
            Err(EditorError::Locked)
        } else {
            Ok(())
        }
    }

    /// New children may go under `parent`: not an instance or inside one
    /// (no editable instance children in v0.2).
    fn open_parent(&self, parent: NodeId) -> Result<(), EditorError> {
        self.live(parent)?;
        if self.is_locked(parent) || self.instance_of(parent).is_some() {
            return Err(EditorError::Locked);
        }
        Ok(())
    }

    /// Lay out every `UiRoot`'s controls against the game's canvas
    /// (`canvas`), as the game does each frame (v0.3 U4): the edit view
    /// never processes the scene, so without this its controls would
    /// have no place. Nothing is marked dirty.
    pub fn layout_ui(
        &mut self,
        render: &dyn ember_servers::RenderingServer,
        canvas: ember_core::math::Rect,
    ) {
        let mut roots = self.tree.find_all_by_class::<ember_ui::UiRoot>(self.root);
        if self.tree.get_as::<ember_ui::UiRoot>(self.root).is_some() {
            roots.insert(0, self.root);
        }
        for id in roots {
            let Some((registry, theme)) = self
                .tree
                .get_as::<ember_ui::UiRoot>(id)
                .map(|r| (r.registry().clone(), Arc::new(r.theme().clone())))
            else {
                continue;
            };
            ember_ui::layout::layout_children(
                &mut self.tree,
                &registry,
                render,
                id,
                canvas,
                &theme,
            );
        }
    }

    pub fn tree(&self) -> &NodeTree {
        &self.tree
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Edited since the last open or save (undoing back to it clears it).
    pub fn is_dirty(&self) -> bool {
        self.saved_at != Some(self.cursor)
    }

    /// How many undo steps the document is from its saved state, when
    /// it can tell (`None` once the saved state was undone past and
    /// overwritten).
    pub fn changes_since_save(&self) -> Option<usize> {
        self.saved_at.map(|s| self.cursor.abs_diff(s))
    }

    /// The node classes `add_node` can build, in Add Node order: the
    /// [groups](Self::addable_groups) one after the other.
    pub fn addable_classes(&self) -> Vec<&'static str> {
        self.addable_groups()
            .into_iter()
            .flat_map(|(_, classes)| classes)
            .collect()
    }

    /// The node classes `add_node` can build, grouped as the Add Node
    /// list shows them (ADR-069): each [`NodeGroup`] in order, its
    /// built-in classes in [`BUILTIN_CLASSES`] order, then `"Game"`
    /// with every class that has no group, sorted. Empty groups are
    /// left out.
    pub fn addable_groups(&self) -> Vec<(&'static str, Vec<&'static str>)> {
        let mut names: Vec<_> = self
            .classes
            .names()
            .into_iter()
            .filter(|c| self.classes.instantiate_node(c).is_some())
            .collect();
        let rank = |c: &str| BUILTIN_CLASSES.iter().position(|b| *b == c);
        names.sort_unstable_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
        let mut groups: Vec<(&'static str, Vec<&'static str>)> = NodeGroup::ALL
            .iter()
            .map(|g| (g.label(), Vec::new()))
            .chain(std::iter::once(("Game", Vec::new())))
            .collect();
        for name in names {
            let at = match self.classes.node_group(name) {
                Some(g) => NodeGroup::ALL.iter().position(|x| *x == g).unwrap_or(0),
                None => NodeGroup::ALL.len(),
            };
            groups[at].1.push(name);
        }
        groups.retain(|(_, classes)| !classes.is_empty());
        groups
    }

    /// The node is the root or under it (not removed).
    pub fn is_live(&self, id: NodeId) -> bool {
        let mut at = id;
        loop {
            if at == self.root {
                return self.tree.contains(id);
            }
            match self.tree.parent(at) {
                Some(p) => at = p,
                None => return false,
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.history.len()
    }

    /// Done commands, oldest first.
    /// A number that changes with every edit, undo, redo or grouping
    /// of the history: what the panels compare to know they may be
    /// stale (v0.5).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn undo_stack(&self) -> &[Command] {
        &self.history[..self.cursor]
    }

    /// Run `cmd` and push it, dropping the redo tail.
    pub fn apply(&mut self, cmd: Command) -> Result<(), EditorError> {
        self.end_stroke();
        self.end_gesture();
        cmd.run(&mut self.tree, &mut self.connections, true)?;
        self.record(cmd);
        Ok(())
    }

    /// Push `cmd` (already run), after any open stroke.
    fn record(&mut self, cmd: Command) {
        self.end_stroke();
        self.push(cmd);
    }

    fn push(&mut self, cmd: Command) {
        // Edits made in place (not through `Command::run`) reload too.
        if let Command::SetProperty { node, key, .. } = &cmd
            && RELOAD_KEYS.contains(key)
        {
            self.tree.request_ready(*node);
        }
        self.history.truncate(self.cursor);
        if self.saved_at.is_some_and(|s| s > self.cursor) {
            self.saved_at = None;
        }
        self.history.push(cmd);
        self.cursor += 1;
        self.revision += 1;
    }

    /// Where the undo stack stands, for [`Self::group_since`] and
    /// [`Self::rollback_to`] (one `editor.*` call, ADR-091).
    /// Closes any open stroke or gesture first.
    pub fn history_mark(&mut self) -> usize {
        self.end_stroke();
        self.end_gesture();
        self.cursor
    }

    /// Make the commands done since `mark` one undo step.
    pub fn group_since(&mut self, mark: usize) {
        self.end_stroke();
        self.end_gesture();
        if self.cursor <= mark + 1 || mark > self.history.len() {
            return;
        }
        let steps: Vec<Command> = self.history.drain(mark..self.cursor).collect();
        self.history.insert(mark, Command::Batch(steps));
        self.cursor = mark + 1;
        self.revision += 1;
        if self.saved_at.is_some_and(|s| s > mark) {
            self.saved_at = None;
        }
    }

    /// Undo the commands done since `mark` and forget them, as if they
    /// had never run (a call that failed half way).
    pub fn rollback_to(&mut self, mark: usize) -> Result<(), EditorError> {
        self.end_stroke();
        self.end_gesture();
        while self.cursor > mark {
            self.undo()?;
        }
        self.history.truncate(self.cursor);
        if self.saved_at.is_some_and(|s| s > self.cursor) {
            self.saved_at = None;
        }
        Ok(())
    }

    /// Undo the last command; `false` if there is none.
    pub fn undo(&mut self) -> Result<bool, EditorError> {
        self.end_stroke();
        self.end_gesture();
        if !self.can_undo() {
            return Ok(false);
        }
        self.history[self.cursor - 1].run(&mut self.tree, &mut self.connections, false)?;
        self.cursor -= 1;
        self.revision += 1;
        Ok(true)
    }

    /// Redo the next command; `false` if there is none.
    pub fn redo(&mut self) -> Result<bool, EditorError> {
        self.end_stroke();
        self.end_gesture();
        if !self.can_redo() {
            return Ok(false);
        }
        self.history[self.cursor].run(&mut self.tree, &mut self.connections, true)?;
        self.cursor += 1;
        self.revision += 1;
        Ok(true)
    }

    fn live(&self, id: NodeId) -> Result<(), EditorError> {
        if self.is_live(id) {
            Ok(())
        } else {
            Err(EditorError::UnknownNode)
        }
    }

    fn sibling_named(&self, parent: NodeId, name: &str, except: NodeId) -> bool {
        self.tree
            .children(parent)
            .iter()
            .any(|&c| c != except && self.tree.get(c).is_some_and(|n| n.name() == name))
    }

    fn place(&self, id: NodeId) -> Result<(NodeId, usize), EditorError> {
        if id == self.root {
            return Err(EditorError::IsRoot);
        }
        self.live(id)?;
        self.unlocked(id)?;
        let parent = self.tree.parent(id).ok_or(EditorError::UnknownNode)?;
        let index = self.tree.children(parent).iter().position(|&c| c == id);
        Ok((parent, index.unwrap_or(0)))
    }

    /// Add a new `class` node as the last child of `parent`, named after
    /// its class (`Sprite`, `Sprite2`…).
    pub fn add_node(&mut self, parent: NodeId, class: &str) -> Result<NodeId, EditorError> {
        self.open_parent(parent)?;
        let mut node = self
            .classes
            .instantiate_node(class)
            .ok_or_else(|| EditorError::UnknownClass(class.to_string()))?;
        node.set_name(self.free_name(parent, class));
        let id = self.tree.insert_boxed(node);
        let index = self.tree.children(parent).len();
        self.apply(Command::AddNode {
            node: id,
            parent,
            index,
        })?;
        Ok(id)
    }

    /// Like [`Self::add_node`], named after `name` (made unique among
    /// `parent`'s children) and with `properties` set before it is
    /// added: one undoable `AddNode` (a dropped image's `Sprite`).
    pub fn add_node_with(
        &mut self,
        parent: NodeId,
        class: &str,
        name: &str,
        properties: &[(&str, Variant)],
    ) -> Result<NodeId, EditorError> {
        self.open_parent(parent)?;
        let mut node = self
            .classes
            .instantiate_node(class)
            .ok_or_else(|| EditorError::UnknownClass(class.to_string()))?;
        for (key, value) in properties {
            if !node.set_property(key, value) {
                return Err(EditorError::Rejected(key.to_string()));
            }
        }
        node.set_name(self.free_name(parent, name));
        let id = self.tree.insert_boxed(node);
        let index = self.tree.children(parent).len();
        self.apply(Command::AddNode {
            node: id,
            parent,
            index,
        })?;
        Ok(id)
    }

    /// `base`, or `base2`, `base3`… : a name no child of `parent` has.
    fn free_name(&self, parent: NodeId, base: &str) -> String {
        let mut name = base.to_string();
        let mut n = 2;
        while self.sibling_named(parent, &name, NodeId::default()) {
            name = format!("{base}{n}");
            n += 1;
        }
        name
    }

    /// A name for a copy of `name` under `parent`: its own when free,
    /// else the next free number after it (`Door10` gives `Door11`).
    fn copy_name(&self, parent: NodeId, name: &str) -> String {
        let taken = |n: &str| self.sibling_named(parent, n, NodeId::default());
        if !taken(name) {
            return name.to_string();
        }
        let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let Ok(number) = name[base.len()..].parse::<u32>() else {
            return self.free_name(parent, name);
        };
        (u64::from(number) + 1..)
            .map(|n| format!("{base}{n}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| name.to_string())
    }

    /// Place an instance of the scene at `path` (relative to the
    /// `AssetServer`'s root, e.g. `"pieces/lantern.escene"`) as the last
    /// child of `parent`, named after the nested root (`Lantern`,
    /// `Lantern2`…), at `position` if given and the root exports one
    /// (ADR-060). One undoable `AddInstance`. Fails with
    /// `SceneError::InstanceCycle` if `path` instances this scene.
    pub fn add_instance(
        &mut self,
        parent: NodeId,
        path: &str,
        position: Option<Vec2>,
    ) -> Result<NodeId, EditorError> {
        self.open_parent(parent)?;
        let assets = self.assets.as_ref().ok_or(EditorError::NoAssets)?;
        let t = self
            .base
            .instantiate_instance(path, &self.classes, assets, &mut self.tree)?;
        let id = t.root;
        let base = self
            .tree
            .get(id)
            .map_or_else(String::new, |n| n.name().to_string());
        let name = self.free_name(parent, if base.is_empty() { "Instance" } else { &base });
        if let Some(node) = self.tree.get_mut(id) {
            node.set_name(name);
            if let Some(p) = position
                && node.property_list().contains(&"position")
            {
                node.set_property("position", &Variant::Vec2(p));
            }
        }
        self.origins.extend(t.origins);
        let index = self.tree.children(parent).len();
        self.apply(Command::AddInstance {
            node: id,
            parent,
            index,
            path: path.to_string(),
        })?;
        Ok(id)
    }

    // --- Scripts, groups, connections, overrides (E4) ---

    /// The node's script, if it has one.
    pub fn script_of(&self, id: NodeId) -> Option<&ScriptRef> {
        self.tree.script(id)
    }

    /// Attach the script at `path` (from the project root), replacing
    /// any; `None` detaches. One undo step.
    pub fn set_script(&mut self, id: NodeId, path: Option<&str>) -> Result<(), EditorError> {
        self.live(id)?;
        self.unlocked(id)?;
        let before = self.tree.script(id).cloned().map(fresh_script);
        let after = path.map(|p| {
            // Keep the values set for the old script's exports when the
            // path stays the same.
            match &before {
                Some(old) if old.path == p => old.clone(),
                _ => ScriptRef::new(p),
            }
        });
        if before == after {
            return Ok(());
        }
        self.apply(Command::SetScript {
            node: id,
            before,
            after,
        })
    }

    /// Set the scene's value for the script export `key` (`None` drops
    /// it: the script's default applies). One undo step.
    pub fn set_script_export(
        &mut self,
        id: NodeId,
        key: &str,
        value: Option<Variant>,
    ) -> Result<(), EditorError> {
        self.live(id)?;
        self.unlocked(id)?;
        let before = self
            .tree
            .script(id)
            .cloned()
            .map(fresh_script)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        let mut after = before.clone();
        match value {
            Some(v) => {
                after.overrides.insert(key.to_string(), v);
            }
            // An instance root goes back to the nested scene's value.
            None => match self.nested_export(id, &before.path, key) {
                Some(v) => {
                    after.overrides.insert(key.to_string(), v);
                }
                None => {
                    after.overrides.remove(key);
                }
            },
        }
        if after == before {
            return Ok(());
        }
        self.apply(Command::SetScript {
            node: id,
            before: Some(before),
            after: Some(after),
        })
    }

    /// The value the nested scene gives `key` of its root's script, if
    /// `id` is an instance root that still runs that script.
    fn nested_export(&self, id: NodeId, script: &str, key: &str) -> Option<Variant> {
        let base = self.origins.get(&id)?.instance.as_ref()?;
        (base.script.as_deref() == Some(script))
            .then(|| base.script_values.get(key).cloned())
            .flatten()
    }

    /// Put `id` in `group` (`add`) or take it out. One undo step;
    /// nothing when it already is (or is not).
    pub fn set_group(&mut self, id: NodeId, group: &str, add: bool) -> Result<(), EditorError> {
        self.live(id)?;
        self.unlocked(id)?;
        let group = group.trim();
        if group.is_empty() || group.contains(char::is_whitespace) {
            return Err(EditorError::InvalidName(group.to_string()));
        }
        let before = self.tree.groups_of(id).to_vec();
        let mut after = before.clone();
        let has = before.iter().any(|g| g == group);
        match (add, has) {
            (true, false) => after.push(group.to_string()),
            (false, true) => after.retain(|g| g != group),
            _ => return Ok(()),
        }
        self.apply(Command::SetGroups {
            node: id,
            before,
            after,
        })
    }

    /// Set `id`'s process mode (`Disabled` pauses it and what is under
    /// it, in the game too). One undo step; nothing when it already has
    /// that mode.
    pub fn set_process_mode(&mut self, id: NodeId, mode: ProcessMode) -> Result<(), EditorError> {
        self.live(id)?;
        self.unlocked(id)?;
        let before = self.tree.process_mode(id);
        if before == mode {
            return Ok(());
        }
        self.apply(Command::SetProcessMode {
            node: id,
            before,
            after: mode,
        })
    }

    /// The scene's connections, in file order.
    pub fn connections(&self) -> &[SceneConnection] {
        &self.connections
    }

    /// Connect `from`'s `signal` to `to`'s `method`. One undo step;
    /// refuses a connection the scene already has.
    pub fn connect(
        &mut self,
        from: NodeId,
        signal: &str,
        to: NodeId,
        method: &str,
    ) -> Result<(), EditorError> {
        self.live(from)?;
        self.live(to)?;
        let (signal, method) = (signal.trim(), method.trim());
        if signal.is_empty() || method.is_empty() {
            return Err(EditorError::InvalidName(format!("{signal} → {method}")));
        }
        let connection = SceneConnection {
            signal: signal.to_string(),
            from,
            to,
            method: method.to_string(),
        };
        if self.connections.contains(&connection) {
            return Err(EditorError::NameTaken(format!("{signal} → {method}")));
        }
        self.apply(Command::Connect {
            index: self.connections.len(),
            connection,
        })
    }

    /// Remove the connection at `index`. One undo step.
    pub fn disconnect(&mut self, index: usize) -> Result<(), EditorError> {
        let connection = self
            .connections
            .get(index)
            .cloned()
            .ok_or(EditorError::UnknownNode)?;
        self.apply(Command::Disconnect { index, connection })
    }

    /// An instance root's overrides (E4): each property it holds at a
    /// value other than the nested scene's root, with that scene's
    /// value. Empty for any other node.
    pub fn overrides(&self, id: NodeId) -> Vec<(&'static str, Variant)> {
        let Some(base) = self.origins.get(&id).and_then(|o| o.instance.as_ref()) else {
            return Vec::new();
        };
        let Ok(props) = self.properties(id) else {
            return Vec::new();
        };
        props
            .into_iter()
            .filter_map(|(k, v)| {
                let was = base.properties.get(k)?;
                (was != &v).then(|| (k, was.clone()))
            })
            .collect()
    }

    /// Put an instance root's `key` back to the nested scene's value.
    pub fn reset_override(&mut self, id: NodeId, key: &str) -> Result<(), EditorError> {
        let base = self
            .overrides(id)
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        self.set_property(id, key, &base)
    }

    // --- Gestures and the clipboard (E3) ---

    /// Set `key` on `id` as part of the open gesture (a drag), opening
    /// one if needed: the node changes now, the undo stack at
    /// [`Self::end_gesture`].
    pub fn gesture_set(&mut self, id: NodeId, key: &str, v: &Variant) -> Result<(), EditorError> {
        self.unlocked(id)?;
        let node = self.tree.get_mut(id).ok_or(EditorError::UnknownNode)?;
        let key = node
            .property_list()
            .iter()
            .copied()
            .find(|&k| k == key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        let before = node
            .get_property(key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        if !node.set_property(key, v) {
            return Err(EditorError::Rejected(key.to_string()));
        }
        if !self.gesture.iter().any(|(n, k, _)| *n == id && *k == key) {
            self.gesture.push((id, key, before));
        }
        Ok(())
    }

    /// A gesture is open.
    pub fn in_gesture(&self) -> bool {
        !self.gesture.is_empty()
    }

    /// Record the open gesture as one undo step: `false` if it changed
    /// nothing.
    pub fn end_gesture(&mut self) -> bool {
        let touched = std::mem::take(&mut self.gesture);
        let mut commands: Vec<Command> = touched
            .into_iter()
            .filter_map(|(node, key, before)| {
                let after = self.tree.get(node)?.get_property(key)?;
                (after != before).then_some(Command::SetProperty {
                    node,
                    key,
                    before,
                    after,
                })
            })
            .collect();
        match commands.len() {
            0 => return false,
            1 => self.record(commands.pop().unwrap_or(Command::Batch(Vec::new()))),
            _ => self.record(Command::Batch(commands)),
        }
        true
    }

    /// Put back what the open gesture changed (Escape during a drag).
    pub fn cancel_gesture(&mut self) {
        for (node, key, before) in std::mem::take(&mut self.gesture).into_iter().rev() {
            if let Some(n) = self.tree.get_mut(node) {
                n.set_property(key, &before);
            }
        }
    }

    /// Set several properties as one undo step (a nudge of a selection).
    pub fn set_properties(
        &mut self,
        edits: &[(NodeId, &str, Variant)],
    ) -> Result<bool, EditorError> {
        self.end_gesture();
        for (id, key, v) in edits {
            if let Err(e) = self.gesture_set(*id, key, v) {
                self.cancel_gesture();
                return Err(e);
            }
        }
        Ok(self.end_gesture())
    }

    /// `ids` as clips for [`Self::paste`]: an instance root by its path
    /// and values, any other node with its subtree (instances in it stay
    /// instances).
    pub fn copy(&self, ids: &[NodeId]) -> Result<Vec<Clip>, EditorError> {
        let mut clips = Vec::new();
        for &id in ids {
            self.live(id)?;
            if id == self.root {
                return Err(EditorError::IsRoot);
            }
            let node = self.tree.get(id).ok_or(EditorError::UnknownNode)?;
            if let Some(path) = self.instance_of(id) {
                let values = node
                    .property_list()
                    .iter()
                    .filter_map(|&k| Some((k, node.get_property(k)?)))
                    .collect();
                clips.push(Clip::Instance {
                    path: path.to_string(),
                    name: node.name().to_string(),
                    values,
                    script: self.tree.script(id).cloned().map(fresh_script),
                    groups: self.tree.groups_of(id).to_vec(),
                    process_mode: self.tree.process_mode(id),
                });
            } else {
                let scene = self.base.resave_with(
                    &self.tree,
                    id,
                    &self.classes,
                    &self.origins,
                    &self.connections,
                )?;
                clips.push(Clip::Tree(scene));
            }
        }
        Ok(clips)
    }

    /// Add `clips` under `parent`, each moved by `offset` (when it has a
    /// `position`), named so no sibling shares a name: one undo step.
    pub fn paste(
        &mut self,
        parent: NodeId,
        clips: &[Clip],
        offset: Vec2,
    ) -> Result<Vec<NodeId>, EditorError> {
        self.open_parent(parent)?;
        let mut commands = Vec::new();
        let mut added = Vec::new();
        let mut index = self.tree.children(parent).len();
        let undo = |doc: &mut Self, commands: &[Command]| {
            for c in commands.iter().rev() {
                let _ = c.run(&mut doc.tree, &mut doc.connections, false);
            }
        };
        for clip in clips {
            let built = self.build_clip(clip);
            let (id, path) = match built {
                Ok(b) => b,
                Err(e) => {
                    undo(self, &commands);
                    return Err(e);
                }
            };
            let base = self
                .tree
                .get(id)
                .map_or_else(|| "Node".to_string(), |n| n.name().to_string());
            let name = self.copy_name(parent, &base);
            if let Some(node) = self.tree.get_mut(id) {
                node.set_name(name);
                if offset != Vec2::ZERO
                    && let Some(p) = node.get_property("position").and_then(|v| v.as_vec2())
                {
                    node.set_property("position", &Variant::Vec2(p + offset));
                }
            }
            let cmd = match path {
                Some(path) => Command::AddInstance {
                    node: id,
                    parent,
                    index,
                    path,
                },
                None => Command::AddNode {
                    node: id,
                    parent,
                    index,
                },
            };
            if let Err(e) = cmd.run(&mut self.tree, &mut self.connections, true) {
                undo(self, &commands);
                return Err(e);
            }
            commands.push(cmd);
            added.push(id);
            index += 1;
        }
        match commands.len() {
            0 => {}
            1 => self.record(commands.remove(0)),
            _ => self.record(Command::Batch(commands)),
        }
        Ok(added)
    }

    /// Build a clip's nodes, detached: the root, and the instance path
    /// for an instance.
    fn build_clip(&mut self, clip: &Clip) -> Result<(NodeId, Option<String>), EditorError> {
        match clip {
            Clip::Instance {
                path,
                name,
                values,
                script,
                groups,
                process_mode,
            } => {
                let assets = self.assets.as_ref().ok_or(EditorError::NoAssets)?;
                let t =
                    self.base
                        .instantiate_instance(path, &self.classes, assets, &mut self.tree)?;
                if let Some(node) = self.tree.get_mut(t.root) {
                    node.set_name(name.clone());
                    for (k, v) in values {
                        node.set_property(k, v);
                    }
                }
                if let Some(script) = script {
                    self.tree.set_script(t.root, script.clone());
                }
                for group in groups {
                    self.tree.add_to_group(t.root, group);
                }
                self.tree.set_process_mode(t.root, *process_mode);
                self.origins.extend(t.origins);
                Ok((t.root, Some(path.clone())))
            }
            Clip::Tree(scene) => {
                let source = self
                    .assets
                    .as_ref()
                    .map(|a| a as &dyn ember_scene::SceneSource);
                let t = scene.instantiate_tracked_with(&self.classes, source, &mut self.tree)?;
                self.origins.extend(t.origins);
                Ok((t.root, None))
            }
        }
    }

    /// Copy `ids` and paste each beside itself, under its own parent:
    /// one undo step. The copies come back in order.
    pub fn duplicate(&mut self, ids: &[NodeId]) -> Result<Vec<NodeId>, EditorError> {
        let mut by_parent: Vec<(NodeId, Vec<NodeId>)> = Vec::new();
        for &id in ids {
            let parent = self.tree.parent(id).ok_or(EditorError::IsRoot)?;
            match by_parent.iter_mut().find(|(p, _)| *p == parent) {
                Some((_, list)) => list.push(id),
                None => by_parent.push((parent, vec![id])),
            }
        }
        let start = self.cursor;
        let mut out = Vec::new();
        for (parent, list) in by_parent {
            let clips = self.copy(&list)?;
            out.extend(self.paste(parent, &clips, Vec2::ZERO)?);
        }
        // Several parents: fold their pastes into one step.
        if self.cursor > start + 1 {
            let folded: Vec<Command> = self.history.drain(start..self.cursor).collect();
            self.cursor = start;
            self.push(Command::Batch(folded));
        }
        Ok(out)
    }

    /// Remove several nodes as one undo step (a multi-selection).
    pub fn remove_nodes(&mut self, ids: &[NodeId]) -> Result<(), EditorError> {
        // Skip nodes under another removed node: they go with it.
        let tops: Vec<NodeId> = ids
            .iter()
            .copied()
            .filter(|&id| {
                !std::iter::successors(self.tree.parent(id), |&p| self.tree.parent(p))
                    .any(|p| ids.contains(&p))
            })
            .collect();
        let mut commands = Vec::new();
        for id in tops {
            let (parent, index) = match self.place(id) {
                Ok(p) => p,
                Err(e) => {
                    for c in commands.iter().rev() {
                        let _ = Command::run(c, &mut self.tree, &mut self.connections, false);
                    }
                    return Err(e);
                }
            };
            let cmd = Command::RemoveNode {
                node: id,
                parent,
                index,
            };
            cmd.run(&mut self.tree, &mut self.connections, true)?;
            commands.push(cmd);
        }
        match commands.len() {
            0 => {}
            1 => self.record(commands.remove(0)),
            _ => self.record(Command::Batch(commands)),
        }
        Ok(())
    }

    /// Remove `id` and its subtree (undo puts them back).
    pub fn remove_node(&mut self, id: NodeId) -> Result<(), EditorError> {
        let (parent, index) = self.place(id)?;
        self.apply(Command::RemoveNode {
            node: id,
            parent,
            index,
        })
    }

    pub fn rename_node(&mut self, id: NodeId, name: &str) -> Result<(), EditorError> {
        self.live(id)?;
        self.unlocked(id)?;
        if !valid_name(name) {
            return Err(EditorError::InvalidName(name.to_string()));
        }
        let before = self
            .tree
            .get(id)
            .ok_or(EditorError::UnknownNode)?
            .name()
            .to_string();
        if before == name {
            return Ok(());
        }
        if let Some(parent) = self.tree.parent(id)
            && self.sibling_named(parent, name, id)
        {
            return Err(EditorError::NameTaken(name.to_string()));
        }
        self.apply(Command::RenameNode {
            node: id,
            before,
            after: name.to_string(),
        })
    }

    /// Move `id` under `parent` at `index` (`None`: last).
    pub fn reparent(
        &mut self,
        id: NodeId,
        parent: NodeId,
        index: Option<usize>,
    ) -> Result<(), EditorError> {
        let from = self.place(id)?;
        self.open_parent(parent)?;
        let mut at = Some(parent);
        while let Some(p) = at {
            if p == id {
                return Err(SceneError::Cycle { child: id, parent }.into());
            }
            at = self.tree.parent(p);
        }
        let name = self
            .tree
            .get(id)
            .ok_or(EditorError::UnknownNode)?
            .name()
            .to_string();
        if self.sibling_named(parent, &name, id) {
            return Err(EditorError::NameTaken(name));
        }
        let others = self
            .tree
            .children(parent)
            .iter()
            .filter(|&&c| c != id)
            .count();
        let to = (parent, index.unwrap_or(others).min(others));
        if to == from {
            return Ok(());
        }
        self.apply(Command::Reparent { node: id, from, to })
    }

    /// Move `id` one step in the outline (one undoable `Reparent`).
    pub fn shift(&mut self, id: NodeId, shift: Shift) -> Result<(), EditorError> {
        let (parent, index) = self.place(id)?;
        let siblings = self.tree.children(parent).len();
        match shift {
            Shift::Up if index == 0 => Err(EditorError::CannotMove("already first")),
            Shift::Up => self.reparent(id, parent, Some(index - 1)),
            Shift::Down if index + 1 >= siblings => Err(EditorError::CannotMove("already last")),
            Shift::Down => self.reparent(id, parent, Some(index + 1)),
            Shift::In if index == 0 => Err(EditorError::CannotMove("no sibling above")),
            Shift::In => {
                let above = self.tree.children(parent)[index - 1];
                self.reparent(id, above, None)
            }
            Shift::Out => {
                let (grand, at) = self
                    .place(parent)
                    .map_err(|_| EditorError::CannotMove("already under the root"))?;
                self.reparent(id, grand, Some(at + 1))
            }
        }
    }

    /// Every node, depth first, as the outline panel lists them.
    pub fn outline(&self) -> Vec<OutlineRow> {
        let mut rows = Vec::new();
        self.outline_from(self.root, 0, &mut rows);
        rows
    }

    /// The nodes [`Self::outline`] lists, in its order, without the
    /// rest of each row: what the edit view walks every frame (v0.5).
    pub fn node_ids(&self) -> Arc<[NodeId]> {
        // Kept until the tree's shape changes: the edit view asks
        // several times a frame.
        let key = (self.tree.shape(), self.root);
        let mut memo = self.ids_memo.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((k, ids)) = memo.as_ref()
            && *k == key
        {
            return Arc::clone(ids);
        }
        let ids: Arc<[NodeId]> = self.walk_ids().into();
        *memo = Some((key, Arc::clone(&ids)));
        ids
    }

    fn walk_ids(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            if self.tree.get(id).is_none() {
                continue;
            }
            out.push(id);
            stack.extend(self.tree.children(id).iter().rev().copied());
        }
        out
    }

    /// How many rows [`Self::outline`] has.
    pub fn node_count(&self) -> usize {
        self.node_ids().len()
    }

    fn outline_from(&self, id: NodeId, depth: usize, rows: &mut Vec<OutlineRow>) {
        let Some(node) = self.tree.get(id) else {
            return;
        };
        rows.push(OutlineRow {
            id,
            name: node.name().to_string(),
            class: self.class_of(id).unwrap_or("?"),
            depth,
            instance: self.instance_of(id).map(str::to_string),
            locked: self.is_locked(id),
        });
        for &child in self.tree.children(id) {
            self.outline_from(child, depth + 1, rows);
        }
    }

    /// The node's class, as registered in the `ClassDB`.
    pub fn class_of(&self, id: NodeId) -> Option<&'static str> {
        let node = self.tree.get(id)?;
        self.classes.class_of(std::any::Any::type_id(node.as_any()))
    }

    /// `"Sprite/Gun"`-style path below the root (`""` for the root).
    pub fn find(&self, path: &str) -> Option<NodeId> {
        if path.is_empty() {
            return Some(self.root);
        }
        self.tree.find(self.root, path)
    }

    /// The node's exported properties and their values, in declaration
    /// order.
    pub fn properties(&self, id: NodeId) -> Result<Vec<(&'static str, Variant)>, EditorError> {
        let node = self.tree.get(id).ok_or(EditorError::UnknownNode)?;
        Ok(node
            .property_list()
            .iter()
            .filter_map(|&k| Some((k, node.get_property(k)?)))
            .collect())
    }

    /// The property as the inspector shows it.
    pub fn property_text(&self, id: NodeId, key: &str) -> Result<String, EditorError> {
        let node = self.tree.get(id).ok_or(EditorError::UnknownNode)?;
        let v = node
            .get_property(key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        Ok(value::format(&v))
    }

    /// How the inspector should offer `key` (`#[export(enum)]`, ADR-049).
    pub fn property_hint(&self, id: NodeId, key: &str) -> PropertyHint {
        self.tree
            .get(id)
            .map_or(PropertyHint::None, |n| n.property_hint(key))
    }

    /// What `key` does, for the inspector's tooltip (`""`: not known).
    pub fn property_doc(&self, id: NodeId, key: &str) -> &'static str {
        self.tree.get(id).map_or("", |n| n.property_doc(key))
    }

    /// Set one component of a `Vec2` (0–1) or `Color` (0–3) from
    /// `text`; other kinds parse the whole value. One `SetProperty`.
    pub fn set_property_component(
        &mut self,
        id: NodeId,
        key: &str,
        index: usize,
        text: &str,
    ) -> Result<(), EditorError> {
        let node = self.tree.get(id).ok_or(EditorError::UnknownNode)?;
        let current = node
            .get_property(key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        let v = value::with_component(&current, index, text).map_err(|expected| {
            EditorError::BadValue {
                key: key.to_string(),
                expected,
            }
        })?;
        self.set_property(id, key, &v)
    }

    /// Set an exported property (one undoable `SetProperty`). Setting
    /// the value it already has pushes nothing.
    pub fn set_property(&mut self, id: NodeId, key: &str, v: &Variant) -> Result<(), EditorError> {
        self.unlocked(id)?;
        let node = self.tree.get_mut(id).ok_or(EditorError::UnknownNode)?;
        let key = node
            .property_list()
            .iter()
            .copied()
            .find(|&k| k == key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        let before = node
            .get_property(key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        if !node.set_property(key, v) {
            return Err(EditorError::Rejected(key.to_string()));
        }
        let after = node.get_property(key).unwrap_or_else(|| v.clone());
        if after != before {
            self.record(Command::SetProperty {
                node: id,
                key,
                before,
                after,
            });
        }
        Ok(())
    }

    /// Parse `text` as the property's current kind and set it.
    pub fn set_property_text(
        &mut self,
        id: NodeId,
        key: &str,
        text: &str,
    ) -> Result<(), EditorError> {
        let node = self.tree.get(id).ok_or(EditorError::UnknownNode)?;
        let current = node
            .get_property(key)
            .ok_or_else(|| EditorError::UnknownProperty(key.to_string()))?;
        let v = value::parse_like(&current, text).map_err(|expected| EditorError::BadValue {
            key: key.to_string(),
            expected,
        })?;
        self.set_property(id, key, &v)
    }

    /// The document as a scene (what `save` writes).
    pub fn to_scene(&self) -> Result<PackedScene, EditorError> {
        Ok(self.base.resave_with(
            &self.tree,
            self.root,
            &self.classes,
            &self.origins,
            &self.connections,
        )?)
    }

    /// Draw each visible node that gives no bounds and no `size` on a
    /// [`BoundsRecorder`] (text measured by `fonts`, the real renderer)
    /// and keep what it covered, for [`Self::drawn_bounds`]. The editor
    /// calls it every frame, before it draws the scene.
    pub fn record_drawn(&self, fonts: &dyn RenderingServer) {
        let mut drawn = HashMap::new();
        for id in self.tree.descendants(self.root).chain([self.root]) {
            let Some(node) = self.tree.get(id) else {
                continue;
            };
            // Cheapest first: most nodes know their bounds (v0.5).
            if !node.visible() || node.local_bounds().is_some() {
                continue;
            }
            let sized = node
                .get_property("size")
                .is_some_and(|v| v.as_vec2().is_some());
            if sized {
                continue;
            }
            let mut recorder = BoundsRecorder::new(fonts);
            node.draw(&mut DrawContext::new(&mut recorder));
            if let Some(bounds) = recorder.bounds() {
                drawn.insert(id, bounds);
            }
        }
        *self
            .drawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = drawn;
    }

    /// What `id` drew in the last recorded frame, in its own space;
    /// `None` for a node that gives its bounds or `size`, or drew
    /// nothing.
    pub fn drawn_bounds(&self, id: NodeId) -> Option<Rect> {
        self.drawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&id)
            .copied()
    }

    /// Write to the file it was opened from.
    pub fn save(&mut self) -> Result<(), EditorError> {
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        self.save_as(path)
    }

    /// Write to `path` and make it the document's file. Written to
    /// another file than its own, the scene is a copy and gets a new uid
    /// there (two files with one uid cannot be placed in each other).
    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), EditorError> {
        self.end_stroke();
        let path = path.as_ref();
        if self
            .path
            .as_deref()
            .is_some_and(|own| !same_file(own, path))
        {
            let rel = project_root(path)
                .and_then(|root| path.strip_prefix(&root).ok().map(Path::to_path_buf))
                .unwrap_or_else(|| path.file_name().map(PathBuf::from).unwrap_or_default());
            let rel = rel.to_string_lossy().replace('\\', "/");
            self.base.set_uid(crate::files::scene_uid(&rel));
        }
        let mut text = self.to_scene()?.to_ron();
        if self.final_newline && !text.ends_with('\n') {
            text.push('\n');
        }
        ember_assets::storage::write_file(path, text.as_bytes())
            .map_err(|e| EditorError::Io(format!("{}: {e}", path.display())))?;
        self.path = Some(path.to_path_buf());
        self.saved_at = Some(self.cursor);
        Ok(())
    }

    // --- Tile brush (ADR-055) ---

    /// The node as a `TileMap`, if it is one.
    pub fn tile_map(&self, id: NodeId) -> Option<&TileMap> {
        self.tree.get_as::<TileMap>(id)
    }

    /// Every live `TileMap`, in outline order.
    pub fn tile_maps(&self) -> Vec<NodeId> {
        self.outline()
            .into_iter()
            .map(|r| r.id)
            .filter(|&id| self.tile_map(id).is_some())
            .collect()
    }

    /// The symbol at `(col, row)` of `map` (`None`: empty, out of
    /// bounds, or not a map).
    pub fn pick_cell(&self, map: NodeId, col: usize, row: usize) -> Option<char> {
        self.tile_map(map)?.cell(col, row)
    }

    /// A stroke is open (painted cells not yet on the undo stack).
    pub fn is_painting(&self) -> bool {
        self.stroke.is_some()
    }

    /// Paint one cell of `map` with `symbol` (`None` erases) as part of
    /// the open stroke, opening one if needed. `Ok(false)` when nothing
    /// changed (out of bounds, or already that symbol). The symbol must
    /// be a tile of the map's set; without a set, any printable,
    /// non-space character. Painting another map ends the open stroke.
    pub fn paint_cell(
        &mut self,
        map: NodeId,
        col: usize,
        row: usize,
        symbol: Option<char>,
    ) -> Result<bool, EditorError> {
        self.live(map)?;
        self.unlocked(map)?;
        let tiles = self.tile_map(map).ok_or(EditorError::NotATileMap)?;
        if let Some(s) = symbol {
            let known = match tiles.tile_set() {
                Some(set) => set.tile(s).is_some(),
                None => s != ember_scene::tiles::EMPTY && !s.is_control(),
            };
            if !known {
                return Err(EditorError::UnknownTile(s));
            }
        }
        if col >= tiles.width() || row >= tiles.height() || tiles.cell(col, row) == symbol {
            return Ok(false);
        }
        let before = tiles.get_property_rows();
        if self.stroke.as_ref().is_some_and(|s| s.map != map) {
            self.end_stroke();
        }
        if self.stroke.is_none() {
            self.stroke = Some(Stroke { map, before });
        }
        let changed = self
            .tree
            .get_as_mut::<TileMap>(map)
            .is_some_and(|m| m.set_cell(col, row, symbol));
        Ok(changed)
    }

    /// The autotile rule of `map`'s tile set, if it has one.
    pub fn autotile(&self, map: NodeId) -> Option<ember_scene::Autotile> {
        self.tile_map(map)?.tile_set()?.autotile.clone()
    }

    /// Paint terrain at `(col, row)` of `map` with its tile set's
    /// autotile rule (ADR-079), as part of the open stroke: `on` makes
    /// the cell terrain, otherwise empties it, and the cell and its
    /// terrain neighbours take the tile their neighbours call for.
    /// `Ok(false)` when nothing changed. Errors with `NoAutotile` when
    /// the set has no rule.
    pub fn paint_terrain(
        &mut self,
        map: NodeId,
        col: usize,
        row: usize,
        on: bool,
    ) -> Result<bool, EditorError> {
        self.live(map)?;
        self.unlocked(map)?;
        let tiles = self.tile_map(map).ok_or(EditorError::NotATileMap)?;
        let rule = self.autotile(map).ok_or(EditorError::NoAutotile)?;
        let before = tiles.get_property_rows();
        if self.stroke.as_ref().is_some_and(|s| s.map != map) {
            self.end_stroke();
        }
        let changed = self
            .tree
            .get_as_mut::<TileMap>(map)
            .is_some_and(|m| !m.paint_terrain(&rule, col, row, on).is_empty());
        if changed && self.stroke.is_none() {
            self.stroke = Some(Stroke { map, before });
        }
        Ok(changed)
    }

    /// Close the open stroke: one undoable `SetProperty` on the map's
    /// `rows` if the cells changed. `true` if a command was pushed.
    pub fn end_stroke(&mut self) -> bool {
        let Some(stroke) = self.stroke.take() else {
            return false;
        };
        let Some(after) = self.tile_map(stroke.map).map(|m| m.get_property_rows()) else {
            return false;
        };
        if after == stroke.before {
            return false;
        }
        self.push(Command::SetProperty {
            node: stroke.map,
            key: ROWS,
            before: stroke.before,
            after,
        });
        true
    }

    /// Paint `cells` of `map` as one stroke (one undo step). `Ok(true)`
    /// if anything changed.
    pub fn paint(
        &mut self,
        map: NodeId,
        cells: &[(usize, usize)],
        symbol: Option<char>,
    ) -> Result<bool, EditorError> {
        self.end_stroke();
        for &(col, row) in cells {
            if let Err(e) = self.paint_cell(map, col, row, symbol) {
                self.end_stroke();
                return Err(e);
            }
        }
        Ok(self.end_stroke())
    }

    /// Give each `TileMap` that has a `tile_set` path but no loaded set
    /// the `.etileset` found next to the scene file, or in a folder
    /// above it (`scenes/levels/1-01.escene` finds
    /// `scenes/courtyard.etileset`). Atlas textures are not loaded (no
    /// renderer here): tiles draw as their colour. A set the game gave
    /// in `ready` is kept.
    pub fn resolve_tile_sets(&mut self) {
        if let Some(dir) = self.scene_dir() {
            resolve_tile_sets_in(&mut self.tree, &dir);
        }
    }

    /// The folder of the scene file, if the document has one.
    pub fn scene_dir(&self) -> Option<PathBuf> {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// The classes the scene is built with (also what Play builds with).
    pub fn classes(&self) -> &ClassDB {
        &self.classes
    }
}

/// `a` and `b` name one file: the same path, or, when both exist, the
/// same file once resolved (`./a.escene` and `a.escene`).
fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

/// The folder holding `game.eproject` at or above `scene`'s folder: the
/// project the scene belongs to, whose paths (`art/…`, `tiles/…`) its
/// nodes name.
pub fn project_root(scene: &Path) -> Option<PathBuf> {
    let dir = scene.parent()?;
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    dir.ancestors()
        .find(|d| d.join(ember_assets::project::PROJECT_FILE).is_file())
        .map(Path::to_path_buf)
}

/// [`Document::resolve_tile_sets`] for any tree (the play tree too):
/// each `TileMap` with a `tile_set` path and no set gets the
/// `.etileset` found in `dir` or a folder above it.
pub fn resolve_tile_sets_in(tree: &mut NodeTree, dir: &Path) {
    let mut found: HashMap<String, Option<Arc<TileSet>>> = HashMap::new();
    let maps: Vec<NodeId> = tree
        .root()
        .map(|root| {
            std::iter::once(root)
                .chain(tree.descendants(root))
                .filter(|&id| tree.get_as::<TileMap>(id).is_some())
                .collect()
        })
        .unwrap_or_default();
    for id in maps {
        let Some(map) = tree.get_as::<TileMap>(id) else {
            continue;
        };
        if map.tile_set().is_some() || map.tile_set_path.is_empty() {
            continue;
        }
        let rel = map.tile_set_path.clone();
        let set = found
            .entry(rel.clone())
            .or_insert_with(|| load_tile_set(dir, &rel))
            .clone();
        if let (Some(set), Some(map)) = (set, tree.get_as_mut::<TileMap>(id)) {
            map.set_tile_set(set);
        }
    }
}

const ROWS: &str = "rows";

/// `rel` read from `dir` or the first folder above it that has it.
fn load_tile_set(dir: &Path, rel: &str) -> Option<Arc<TileSet>> {
    dir.ancestors()
        .map(|d| d.join(rel))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| TileSet::from_ron(&text).ok())
        .map(Arc::new)
}

/// `rows` as the property holds it.
trait RowsProperty {
    fn get_property_rows(&self) -> Variant;
}

impl RowsProperty for TileMap {
    fn get_property_rows(&self) -> Variant {
        use ember_scene::NodeName;
        self.get_property(ROWS).unwrap_or(Variant::Nil)
    }
}
