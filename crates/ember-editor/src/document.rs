//! `Document`: one opened scene, editable without a window.

use crate::value;
use ember_assets::AssetServer;
use ember_core::{ClassDB, Variant};
use ember_scene::{
    ClassDbNodes, NodeId, NodeOrigins, NodeTree, PackedScene, PropertyHint, SceneConnection,
    SceneError, Servers, TileMap, TileSet,
};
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
}

impl Command {
    fn run(&self, tree: &mut NodeTree, forward: bool) -> Result<(), EditorError> {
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
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && name != "." && name != ".."
}

/// An opened scene: the nodes live in their own [`NodeTree`], built by
/// `PackedScene::instantiate_tracked` and saved with
/// `PackedScene::resave`, so ext resources, connections and properties
/// the nodes do not know come back on save.
pub struct Document {
    classes: Arc<ClassDB>,
    /// Where `instance:` paths resolve (ADR-060); `None` for a scene
    /// opened without one (then it may not hold instances).
    assets: Option<AssetServer>,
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
    /// The brush stroke being painted, recorded on [`Self::end_stroke`].
    stroke: Option<Stroke>,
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
    pub fn ready(&mut self, servers: &mut Servers) {
        self.tree.flush(servers);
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
        Ok(Self {
            classes,
            assets,
            tree,
            root: t.root,
            base: scene.clone(),
            origins: t.origins,
            connections: t.connections,
            path: None,
            history: Vec::new(),
            cursor: 0,
            saved_at: Some(0),
            stroke: None,
        })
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
        doc.resolve_tile_sets();
        Ok(doc)
    }

    /// The `AssetServer` instances resolve through, if any.
    pub fn assets(&self) -> Option<&AssetServer> {
        self.assets.as_ref()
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

    /// The node classes `add_node` can build, sorted.
    pub fn addable_classes(&self) -> Vec<&'static str> {
        let mut names: Vec<_> = self
            .classes
            .names()
            .into_iter()
            .filter(|c| self.classes.instantiate_node(c).is_some())
            .collect();
        names.sort_unstable();
        names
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
    pub fn undo_stack(&self) -> &[Command] {
        &self.history[..self.cursor]
    }

    /// Run `cmd` and push it, dropping the redo tail.
    pub fn apply(&mut self, cmd: Command) -> Result<(), EditorError> {
        self.end_stroke();
        cmd.run(&mut self.tree, true)?;
        self.record(cmd);
        Ok(())
    }

    /// Push `cmd` (already run), after any open stroke.
    fn record(&mut self, cmd: Command) {
        self.end_stroke();
        self.push(cmd);
    }

    fn push(&mut self, cmd: Command) {
        self.history.truncate(self.cursor);
        if self.saved_at.is_some_and(|s| s > self.cursor) {
            self.saved_at = None;
        }
        self.history.push(cmd);
        self.cursor += 1;
    }

    /// Undo the last command; `false` if there is none.
    pub fn undo(&mut self) -> Result<bool, EditorError> {
        self.end_stroke();
        if !self.can_undo() {
            return Ok(false);
        }
        self.history[self.cursor - 1].run(&mut self.tree, false)?;
        self.cursor -= 1;
        Ok(true)
    }

    /// Redo the next command; `false` if there is none.
    pub fn redo(&mut self) -> Result<bool, EditorError> {
        self.end_stroke();
        if !self.can_redo() {
            return Ok(false);
        }
        self.history[self.cursor].run(&mut self.tree, true)?;
        self.cursor += 1;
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

    /// Write to the file it was opened from.
    pub fn save(&mut self) -> Result<(), EditorError> {
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        self.save_as(path)
    }

    /// Write to `path` and make it the document's file.
    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), EditorError> {
        self.end_stroke();
        let path = path.as_ref();
        let text = self.to_scene()?.to_ron();
        std::fs::write(path, text)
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
