//! `PackedScene`: a parsed `.escene` file that instantiates into a
//! `NodeTree` (ADR-025).

use crate::{ClassDbNodes, NodeId, NodeTree, ProcessMode, SceneError};
use ember_assets::{Asset, AssetError, AssetLoadContext, AssetServer, Handle};
use ember_core::{ClassDB, Variant};
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

const SUPPORTED_FORMAT: u32 = 1;

fn yes() -> bool {
    true
}
fn is_yes(v: &bool) -> bool {
    *v
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn is_empty<T: AsRef<str>>(v: &T) -> bool {
    v.as_ref().is_empty()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ExtResource {
    #[serde(rename = "type")]
    ty: String,
    uid: String,
    path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SubResource {
    #[serde(rename = "type")]
    ty: String,
    id: String,
    #[serde(default)]
    props: BTreeMap<String, Variant>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct NodeEntry {
    name: String,
    #[serde(default, skip_serializing_if = "is_empty")]
    class: String,
    /// Empty for the root; otherwise `"."`, or a path below the root.
    #[serde(default, skip_serializing_if = "is_empty")]
    parent: String,
    /// Nested scene path, mutually exclusive with `class`.
    #[serde(default, skip_serializing_if = "is_empty")]
    instance: String,
    /// The script attached to the node (ADR-068), from the project
    /// root. Its exported fields are written in `properties`.
    #[serde(default, skip_serializing_if = "is_empty")]
    script: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    properties: BTreeMap<String, Variant>,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    visible: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    z: f32,
    /// Groups the node joins when instantiated, in order (ADR-051).
    /// Optional: files without it load as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    /// The node's [`ProcessMode`] by name (`"disabled"` pauses it, v0.4);
    /// empty for `inherit`, the default (ADR-092: only what differs).
    #[serde(default, skip_serializing_if = "is_empty")]
    process_mode: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Connection {
    signal: String,
    from: String,
    to: String,
    method: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SceneFile {
    format: u32,
    uid: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ext_resources: Vec<ExtResource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sub_resources: Vec<SubResource>,
    nodes: Vec<NodeEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    connections: Vec<Connection>,
}

/// What a scene file said about one node that the node itself does not
/// keep, so a save can write the node back as it was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeOrigin {
    /// Every property the file wrote for this node, as written. Keys the
    /// node does not export are written back unchanged.
    pub written: BTreeMap<String, Variant>,
    /// What the node returned for each written, exported key right after
    /// loading. While it still holds that value, the save writes the
    /// file's own text for it (`Int(5)` stays `Int(5)`).
    pub loaded: BTreeMap<String, Variant>,
    /// The written keys that went to the node's script, as its exports.
    /// The save writes those from the script, so one taken out stays out.
    pub script_keys: BTreeSet<String>,
    /// Set on the root of an `instance:` entry (ADR-060): a resave
    /// writes it back as `instance:` plus its overrides.
    pub instance: Option<InstanceOrigin>,
    /// Set on every node a nested scene built (not on the instance root
    /// itself): the outermost instance root it belongs to. A resave
    /// does not write these nodes; the nested file holds them.
    pub owner: Option<NodeId>,
}

/// What an instance root was before its entry's overrides: the nested
/// scene's path and its root as that scene built it (ADR-060).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstanceOrigin {
    /// The `instance:` path, as the entry wrote it.
    pub path: String,
    /// Exported properties (but `visible` and `z`) as built.
    pub properties: BTreeMap<String, Variant>,
    pub visible: bool,
    pub z: f32,
    /// Groups the nested scene gave its root.
    pub groups: Vec<String>,
    /// The script the nested scene gave its root (ADR-068).
    pub script: Option<String>,
    /// The values the nested scene set for that script's exports.
    pub script_values: BTreeMap<String, Variant>,
    /// The process mode the nested scene gave its root.
    pub process_mode: ProcessMode,
}

impl InstanceOrigin {
    fn snapshot(tree: &NodeTree, id: NodeId, path: &str) -> Self {
        let Some(node) = tree.get(id) else {
            return Self {
                path: path.to_string(),
                ..Self::default()
            };
        };
        Self {
            path: path.to_string(),
            properties: node
                .property_list()
                .iter()
                .filter(|&&k| k != "visible" && k != "z")
                .filter_map(|&k| Some((k.to_string(), node.get_property(k)?)))
                .collect(),
            visible: node.visible(),
            z: node.z(),
            groups: tree.groups_of(id).to_vec(),
            script: tree.script(id).map(|s| s.path.clone()),
            script_values: tree
                .script(id)
                .map(|s| s.overrides.clone())
                .unwrap_or_default(),
            process_mode: tree.process_mode(id),
        }
    }
}

/// Where `instance:` paths are loaded from (ADR-060): an
/// [`AssetServer`] (files under its root) or a [`SceneSet`] (scenes the
/// game embeds, for builds without a file system).
pub trait SceneSource {
    fn load_scene(&self, path: &str) -> Result<Arc<PackedScene>, SceneError>;
}

impl SceneSource for AssetServer {
    fn load_scene(&self, path: &str) -> Result<Arc<PackedScene>, SceneError> {
        let handle = self
            .load::<PackedScene>(path)
            .map_err(|e| SceneError::Asset(format!("{path}: {e}")))?;
        let scene = handle.get().clone();
        Ok(Arc::new(scene))
    }
}

/// Scenes held in memory by path, as an `instance:` source.
///
/// ```ignore
/// let pieces = SceneSet::new().with("pieces/lantern.escene", include_str!("…"))?;
/// level.instantiate_with(&classes, &pieces, &mut tree)?;
/// ```
#[derive(Clone, Debug, Default)]
pub struct SceneSet {
    scenes: HashMap<String, Arc<PackedScene>>,
}

impl SceneSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `scene` under `path` (replacing one already there).
    pub fn insert(&mut self, path: impl Into<String>, scene: PackedScene) {
        self.scenes.insert(path.into(), Arc::new(scene));
    }

    /// Parse `text` and add it under `path`.
    pub fn with(mut self, path: impl Into<String>, text: &str) -> Result<Self, SceneError> {
        self.insert(path, PackedScene::from_ron(text)?);
        Ok(self)
    }

    pub fn len(&self) -> usize {
        self.scenes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scenes.is_empty()
    }
}

impl SceneSource for SceneSet {
    fn load_scene(&self, path: &str) -> Result<Arc<PackedScene>, SceneError> {
        self.scenes
            .get(path)
            .cloned()
            .ok_or_else(|| SceneError::Asset(format!("{path}: not in the scene set")))
    }
}

/// Each instantiated node's [`NodeOrigin`], by id.
pub type NodeOrigins = HashMap<NodeId, NodeOrigin>;

/// A scene connection between two live nodes (ADR-045). Saved with the
/// paths the nodes have at save time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneConnection {
    pub signal: String,
    pub from: NodeId,
    pub to: NodeId,
    pub method: String,
}

/// What [`PackedScene::instantiate_tracked`] returns.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackedScene {
    pub root: NodeId,
    pub origins: NodeOrigins,
    /// The file's connections, in file order.
    pub connections: Vec<SceneConnection>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackedScene {
    file: SceneFile,
    /// Full path of each node (`Root/Child`), parallel to `file.nodes`.
    paths: Vec<String>,
}

impl Asset for PackedScene {
    fn extensions() -> &'static [&'static str] {
        &["escene"]
    }

    fn load(bytes: &[u8], _ctx: &mut AssetLoadContext) -> Result<Self, AssetError> {
        let text = std::str::from_utf8(bytes).map_err(|e| AssetError::Parse(e.to_string()))?;
        Self::from_ron(text).map_err(|e| AssetError::Parse(e.to_string()))
    }
}

/// `assets.scene("player.escene")`.
pub trait SceneAssets {
    fn scene(&self, path: &str) -> Result<Handle<PackedScene>, AssetError>;
}

impl SceneAssets for AssetServer {
    fn scene(&self, path: &str) -> Result<Handle<PackedScene>, AssetError> {
        self.load(path)
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && name != ".." && name != "."
}

impl PackedScene {
    pub fn from_ron(text: &str) -> Result<Self, SceneError> {
        let file: SceneFile = ron::from_str(text).map_err(|e| SceneError::Parse(e.to_string()))?;
        if file.format > SUPPORTED_FORMAT {
            return Err(SceneError::UnsupportedFormat(file.format));
        }
        let paths = Self::resolve_paths(&file)?;
        for c in &file.connections {
            for end in [&c.from, &c.to] {
                if Self::lookup(&file, &paths, end).is_none() {
                    return Err(SceneError::Parse(format!(
                        "connection `{}` references unknown node `{end}`",
                        c.signal
                    )));
                }
            }
        }
        Ok(Self { file, paths })
    }

    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, SceneError> {
        let text = std::fs::read_to_string(path.as_ref())
            .map_err(|e| SceneError::Io(format!("{}: {e}", path.as_ref().display())))?;
        Self::from_ron(&text)
    }

    pub fn to_ron(&self) -> String {
        Self::ron_of(&self.file)
    }

    pub fn uid(&self) -> &str {
        &self.file.uid
    }

    /// Give the scene another uid: a copy of a scene must not keep the
    /// original's (see [`SceneError::SharedUid`]).
    pub fn set_uid(&mut self, uid: impl Into<String>) {
        self.file.uid = uid.into();
    }

    pub fn root_template_class(&self) -> &str {
        &self.file.nodes[0].class
    }

    fn resolve_paths(file: &SceneFile) -> Result<Vec<String>, SceneError> {
        let first = file
            .nodes
            .first()
            .ok_or_else(|| SceneError::Parse("scene has no nodes".into()))?;
        if !first.parent.is_empty() {
            return Err(SceneError::Parse("first node must be the root".into()));
        }
        let mut paths: Vec<String> = Vec::with_capacity(file.nodes.len());
        for (i, n) in file.nodes.iter().enumerate() {
            if !valid_name(&n.name) {
                return Err(SceneError::InvalidName(n.name.clone()));
            }
            if n.class.is_empty() == n.instance.is_empty() {
                return Err(SceneError::Parse(format!(
                    "node `{}` needs exactly one of `class` and `instance`",
                    n.name
                )));
            }
            if !n.process_mode.is_empty() && ProcessMode::from_name(&n.process_mode).is_none() {
                return Err(SceneError::Parse(format!(
                    "node `{}` has process_mode `{}`: not inherit, pausable, always or disabled",
                    n.name, n.process_mode
                )));
            }
            for (k, g) in n.groups.iter().enumerate() {
                if g.is_empty() || n.groups[..k].contains(g) {
                    return Err(SceneError::Parse(format!(
                        "node `{}` has an empty or repeated group `{g}`",
                        n.name
                    )));
                }
            }
            if i == 0 {
                paths.push(n.name.clone());
                continue;
            }
            let root = &paths[0];
            let parent = match n.parent.as_str() {
                "" => {
                    return Err(SceneError::Parse(format!(
                        "node `{}` has no parent but the root already exists",
                        n.name
                    )));
                }
                "." => root.clone(),
                p => format!("{root}/{p}"),
            };
            if !paths[..i].contains(&parent) {
                return Err(SceneError::Parse(format!(
                    "parent `{}` of `{}` is not an earlier node",
                    n.parent, n.name
                )));
            }
            let full = format!("{parent}/{}", n.name);
            if paths.contains(&full) {
                return Err(SceneError::InvalidName(format!(
                    "{} (duplicate under `{}`)",
                    n.name, n.parent
                )));
            }
            paths.push(full);
        }
        Ok(paths)
    }

    /// Resolves a connection endpoint (`"."`, `"Name/Child"`) to a node index.
    fn lookup(file: &SceneFile, paths: &[String], rel: &str) -> Option<usize> {
        let _ = file;
        let full = if rel == "." {
            paths[0].clone()
        } else {
            format!("{}/{rel}", paths[0])
        };
        paths.iter().position(|p| *p == full)
    }

    /// Builds the scene's nodes in `tree`. The root is returned
    /// detached; the caller attaches it or calls `set_root`.
    ///
    /// Unknown or mistyped properties are skipped with a warning (they
    /// stay in the template). Connections are wired once every node
    /// exists, in file order, through the receivers registered with
    /// `ClassDbNodes::register_receiver`; one with no receiver is
    /// skipped with a warning. Nodes with `instance:` fail
    /// with `Asset`; use [`Self::instantiate_with`] for those.
    pub fn instantiate(
        &self,
        classes: &ClassDB,
        tree: &mut NodeTree,
    ) -> Result<NodeId, SceneError> {
        self.build(
            classes,
            None,
            None,
            tree,
            &mut Vec::new(),
            &mut NodeOrigins::new(),
        )
    }

    /// Like [`Self::instantiate`], also returning what the file said
    /// about each node and its connections by id, for
    /// [`Self::resave_with`].
    pub fn instantiate_tracked(
        &self,
        classes: &ClassDB,
        tree: &mut NodeTree,
    ) -> Result<TrackedScene, SceneError> {
        self.instantiate_tracked_with(classes, None, tree)
    }

    /// Like [`Self::instantiate_tracked`], resolving `instance:` entries
    /// through `source` when one is given (ADR-060). Each instance root's
    /// origin records its path and the nested root as built
    /// ([`NodeOrigin::instance`]); the nodes inside it record their
    /// instance root ([`NodeOrigin::owner`]), so [`Self::resave`] writes
    /// the entry back as `instance:`.
    pub fn instantiate_tracked_with(
        &self,
        classes: &ClassDB,
        source: Option<&dyn SceneSource>,
        tree: &mut NodeTree,
    ) -> Result<TrackedScene, SceneError> {
        let mut origins = NodeOrigins::new();
        let root = self.build(classes, source, None, tree, &mut Vec::new(), &mut origins)?;
        let id_of = |rel: &str| {
            if rel == "." {
                Some(root)
            } else {
                tree.find(root, rel)
            }
        };
        let connections = self
            .file
            .connections
            .iter()
            .filter_map(|c| {
                Some(SceneConnection {
                    signal: c.signal.clone(),
                    from: id_of(&c.from)?,
                    to: id_of(&c.to)?,
                    method: c.method.clone(),
                })
            })
            .collect();
        Ok(TrackedScene {
            root,
            origins,
            connections,
        })
    }

    /// Like [`Self::instantiate`], resolving `instance:` entries through
    /// `assets` (an [`AssetServer`] or a [`SceneSet`]). Cycles are
    /// rejected with `InstanceCycle`.
    pub fn instantiate_with(
        &self,
        classes: &ClassDB,
        assets: &dyn SceneSource,
        tree: &mut NodeTree,
    ) -> Result<NodeId, SceneError> {
        self.build(
            classes,
            Some(assets),
            None,
            tree,
            &mut Vec::new(),
            &mut NodeOrigins::new(),
        )
    }

    /// Build the scene at `path` from `source` as a new instance in a
    /// scene shaped like this one (the editor's placement, ADR-060): the
    /// root's origin is an instance of `path`, the rest are inside it.
    /// Fails with `InstanceCycle` if `path` instances this scene, at any
    /// depth. The root is returned detached.
    pub fn instantiate_instance(
        &self,
        path: &str,
        classes: &ClassDB,
        source: &dyn SceneSource,
        tree: &mut NodeTree,
    ) -> Result<TrackedScene, SceneError> {
        let mut origins = NodeOrigins::new();
        let mut chain = vec![(self.file.uid.clone(), None)];
        let (root, instance) =
            Self::build_instance(path, classes, source, tree, &mut chain, &mut origins)?;
        origins.insert(
            root,
            NodeOrigin {
                instance: Some(instance),
                ..NodeOrigin::default()
            },
        );
        Ok(TrackedScene {
            root,
            origins,
            connections: Vec::new(),
        })
    }

    /// Build nested scene `path` and mark what it built: every node under
    /// its root is owned by that root. Returns the root and its
    /// [`InstanceOrigin`] (as built, before any override).
    fn build_instance(
        path: &str,
        classes: &ClassDB,
        source: &dyn SceneSource,
        tree: &mut NodeTree,
        chain: &mut Chain,
        origins: &mut NodeOrigins,
    ) -> Result<(NodeId, InstanceOrigin), SceneError> {
        let nested = source.load_scene(path)?;
        let root = nested.build(classes, Some(source), Some(path), tree, chain, origins)?;
        let inside: Vec<NodeId> = tree.descendants(root).collect();
        for id in inside {
            origins.entry(id).or_default().owner = Some(root);
        }
        let instance = InstanceOrigin::snapshot(tree, root, path);
        Ok((root, instance))
    }

    /// `file`: where this scene was loaded from, when it was (an
    /// `instance:`), to tell a cycle from two files sharing a uid.
    fn build(
        &self,
        classes: &ClassDB,
        assets: Option<&dyn SceneSource>,
        file: Option<&str>,
        tree: &mut NodeTree,
        chain: &mut Chain,
        origins: &mut NodeOrigins,
    ) -> Result<NodeId, SceneError> {
        if let Some(at) = chain.iter().position(|(uid, _)| *uid == self.file.uid) {
            let first = chain[at].1.clone();
            if let (Some(first), Some(file)) = (&first, file)
                && first != file
            {
                // Two files, one uid: a copy, not a cycle.
                return Err(SceneError::SharedUid {
                    uid: self.file.uid.clone(),
                    first: first.clone(),
                    second: file.to_string(),
                });
            }
            chain.push((self.file.uid.clone(), file.map(str::to_string)));
            let mut text = chain_text(chain);
            if first.is_none() || file.is_none() {
                text.push_str(
                    " (or one of them is a copy of the other with the same uid: \
                     give the copy a new uid)",
                );
            }
            return Err(SceneError::InstanceCycle(text));
        }
        for n in &self.file.nodes {
            if n.instance.is_empty() && !classes.is_registered(&n.class) {
                return Err(SceneError::ClassNotRegistered(n.class.clone()));
            }
        }
        chain.push((self.file.uid.clone(), file.map(str::to_string)));
        let root_path = self.paths[0].as_str();
        let mut ids: HashMap<&str, NodeId> = HashMap::new();
        let mut result = Ok(());
        for (n, path) in self.file.nodes.iter().zip(&self.paths) {
            match self.build_node(n, path, classes, assets, tree, chain, &ids, origins) {
                Ok(id) => {
                    ids.insert(path, id);
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        chain.pop();
        match result {
            Ok(()) => {
                self.wire(classes, tree, &ids);
                Ok(ids[root_path])
            }
            Err(e) => {
                if let Some(&root) = ids.get(root_path) {
                    tree.remove(root);
                }
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_node(
        &self,
        n: &NodeEntry,
        path: &str,
        classes: &ClassDB,
        assets: Option<&dyn SceneSource>,
        tree: &mut NodeTree,
        chain: &mut Chain,
        ids: &HashMap<&str, NodeId>,
        origins: &mut NodeOrigins,
    ) -> Result<NodeId, SceneError> {
        let mut origin = NodeOrigin::default();
        let id = if n.instance.is_empty() {
            let node = classes
                .instantiate_node(&n.class)
                .ok_or_else(|| SceneError::ClassNotRegistered(n.class.clone()))?;
            tree.insert_boxed(node)
        } else {
            let assets = assets.ok_or_else(|| {
                SceneError::Asset(format!(
                    "node `{}` instances `{}` but no AssetServer was given",
                    n.name, n.instance
                ))
            })?;
            let (root, instance) =
                Self::build_instance(&n.instance, classes, assets, tree, chain, origins)?;
            origin.instance = Some(instance);
            root
        };
        let mut finish = |tree: &mut NodeTree| -> Result<(), SceneError> {
            // An instance root keeps the nested scene's script unless the
            // entry sets its own: the entry's other keys are that
            // script's exported fields (ADR-086).
            let nested = if n.script.is_empty() {
                tree.script(id).cloned()
            } else {
                None
            };
            let node = tree.get_mut(id).ok_or(SceneError::NotFound(id))?;
            node.set_name(n.name.clone());
            // A scripted node's other keys are its script's exported
            // fields (ADR-068).
            let scripted = !n.script.is_empty() || nested.is_some();
            let mut overrides = BTreeMap::new();
            for (key, value) in &n.properties {
                origin.written.insert(key.clone(), value.clone());
                let set = node.set_property(key, value);
                if let Some(back) = node.get_property(key) {
                    origin.loaded.insert(key.clone(), back);
                }
                if !set && scripted && node.get_property(key).is_none() {
                    origin.script_keys.insert(key.clone());
                    overrides.insert(key.clone(), value.clone());
                } else if !set {
                    ember_core::log_warn!(
                        "warning: scene `{}`: node `{}` ignores property `{key}`",
                        self.file.uid,
                        n.name
                    );
                }
            }
            if !n.visible {
                node.set_property("visible", &Variant::Bool(false));
            }
            if n.z != 0.0 {
                node.set_property("z", &Variant::Float(f64::from(n.z)));
            }
            if !n.script.is_empty() {
                let mut script = crate::script::ScriptRef::new(n.script.clone());
                script.overrides = overrides;
                tree.set_script(id, script);
            } else if let Some(mut script) = nested.filter(|_| !overrides.is_empty()) {
                script.overrides.extend(overrides);
                tree.set_script(id, script);
            }
            if let Some((parent, _)) = path.rsplit_once('/') {
                tree.attach(id, ids[parent])?;
            }
            // After the nested scene's own groups, for an `instance:`.
            for group in &n.groups {
                tree.add_to_group(id, group);
            }
            // Over the nested scene's own mode, for an `instance:`.
            if let Some(mode) = ProcessMode::from_name(&n.process_mode) {
                tree.set_process_mode(id, mode);
            }
            Ok(())
        };
        if let Err(e) = finish(tree) {
            tree.remove(id);
            return Err(e);
        }
        origins.insert(id, origin);
        Ok(id)
    }

    /// Wire the file's connections between the nodes just built.
    fn wire(&self, classes: &ClassDB, tree: &mut NodeTree, ids: &HashMap<&str, NodeId>) {
        for c in &self.file.connections {
            let Some(i) = Self::lookup(&self.file, &self.paths, &c.to) else {
                continue;
            };
            let target = ids[self.paths[i].as_str()];
            let class = tree
                .get(target)
                .and_then(|n| classes.class_of(Any::type_id(n.as_any())));
            let mut wired = class.is_some_and(|class| {
                classes.wire_connection(class, &c.signal, &c.method, tree, target)
            });
            // A scripted target: the script's method, through the host
            // (ADR-068), hearing only `from`.
            if !wired && tree.script(target).is_some() {
                let source = Self::lookup(&self.file, &self.paths, &c.from)
                    .map(|i| ids[self.paths[i].as_str()]);
                crate::script::connect_script(tree, source, &c.signal, target, &c.method);
                wired = true;
            }
            if !wired {
                ember_core::log_warn!(
                    "warning: scene `{}`: `{}` has no receiver `{}` for `{}`",
                    self.file.uid,
                    c.to,
                    c.method,
                    c.signal
                );
            }
        }
    }

    pub fn instantiate_into(
        &self,
        classes: &ClassDB,
        tree: &mut NodeTree,
        parent: NodeId,
    ) -> Result<NodeId, SceneError> {
        let root = self.instantiate(classes, tree)?;
        if let Err(e) = tree.attach(root, parent) {
            tree.remove(root);
            return Err(e);
        }
        Ok(root)
    }
}

// --- Writing ---------------------------------------------------------

/// `id`'s path below `root` as a scene writes it (`"."` for the root),
/// or `None` if `id` is not under `root`.
fn relative_path(tree: &NodeTree, root: NodeId, id: NodeId) -> Option<String> {
    let mut names = Vec::new();
    let mut at = id;
    while at != root {
        names.push(tree.get(at)?.name().to_string());
        at = tree.parent(at)?;
    }
    if names.is_empty() {
        return Some(".".into());
    }
    names.reverse();
    Some(names.join("/"))
}

/// One node for [`SceneWriter::write_node`].
#[derive(Clone, Debug, PartialEq)]
pub struct NodeRecord {
    pub name: String,
    pub class: String,
    /// `None` for the root, `"."` for its children, otherwise a path
    /// below the root (`"Sprite/Gun"`'s parent is `"Sprite"`).
    pub parent: Option<String>,
    pub properties: BTreeMap<String, Variant>,
    pub visible: bool,
    pub z: f32,
    /// Groups, in join order (ADR-051); empty writes no `groups:` key.
    pub groups: Vec<String>,
    /// The attached script (ADR-068); `None` writes no `script:` key.
    pub script: Option<String>,
    /// The node's process mode; `None` writes no `process_mode:` key
    /// (the node inherits, or an instance keeps its scene's).
    pub process_mode: Option<ProcessMode>,
}

/// Builds an `.escene` file node by node (ADR-037). Nodes are
/// written root first, parents before children.
///
/// ```ignore
/// let mut w = SceneWriter::new("uid://player");
/// w.write_node(NodeRecord { name: "Player".into(), class: "Player".into(), .. });
/// let scene = w.finish()?;          // validated like a loaded file
/// std::fs::write(path, scene.to_ron())?;
/// ```
#[derive(Clone, Debug)]
pub struct SceneWriter {
    file: SceneFile,
}

impl SceneWriter {
    pub fn new(uid: impl Into<String>) -> Self {
        Self {
            file: SceneFile {
                format: SUPPORTED_FORMAT,
                uid: uid.into(),
                ext_resources: Vec::new(),
                sub_resources: Vec::new(),
                nodes: Vec::new(),
                connections: Vec::new(),
            },
        }
    }

    pub fn write_ext_resource(&mut self, ty: &str, uid: &str, path: &str) {
        self.file.ext_resources.push(ExtResource {
            ty: ty.into(),
            uid: uid.into(),
            path: path.into(),
        });
    }

    pub fn write_node(&mut self, node: NodeRecord) {
        self.file.nodes.push(NodeEntry {
            name: node.name,
            class: node.class,
            parent: node.parent.unwrap_or_default(),
            instance: String::new(),
            script: node.script.unwrap_or_default(),
            properties: node.properties,
            visible: node.visible,
            z: node.z,
            groups: node.groups,
            process_mode: node
                .process_mode
                .map(|m| m.name().to_string())
                .unwrap_or_default(),
        });
    }

    /// An `instance:` entry: `node.class` is ignored, the node is built
    /// from the scene at `path` (ADR-060).
    pub fn write_instance(&mut self, node: NodeRecord, path: &str) {
        self.file.nodes.push(NodeEntry {
            name: node.name,
            class: String::new(),
            parent: node.parent.unwrap_or_default(),
            instance: path.to_string(),
            script: node.script.unwrap_or_default(),
            properties: node.properties,
            visible: node.visible,
            z: node.z,
            groups: node.groups,
            process_mode: node
                .process_mode
                .map(|m| m.name().to_string())
                .unwrap_or_default(),
        });
    }

    pub fn write_connection(&mut self, signal: &str, from: &str, to: &str, method: &str) {
        self.file.connections.push(Connection {
            signal: signal.into(),
            from: from.into(),
            to: to.into(),
            method: method.into(),
        });
    }

    /// The finished scene, checked with the same rules as a loaded file.
    pub fn finish(self) -> Result<PackedScene, SceneError> {
        PackedScene::from_ron(&PackedScene::ron_of(&self.file))
    }
}

impl PackedScene {
    // `new_line`: ron writes CRLF on Windows by default, and a scene must
    // save to the same bytes on every OS.
    fn ron_of(file: &SceneFile) -> String {
        let cfg = ron::ser::PrettyConfig::default().new_line("\n".into());
        ron::ser::to_string_pretty(file, cfg).expect("a scene always serializes")
    }

    /// Save the subtree under `root` as a scene (ADR-037): every node's
    /// class (looked up in `classes` by Rust type), name, exported
    /// properties (`NodeName::property_list`), `visible`, `z`, groups
    /// (ADR-051) and a process mode other than `inherit`. Exported
    /// properties named `visible` or `z` go to those entry fields only.
    ///
    /// Nodes that came from a nested `instance:` are written inline
    /// (no origins say otherwise). No ext resources or connections are
    /// written; see [`Self::resave`].
    /// Fails with `NotSaveable` if a node's type is not registered.
    pub fn from_tree(
        tree: &NodeTree,
        root: NodeId,
        classes: &ClassDB,
        uid: impl Into<String>,
    ) -> Result<Self, SceneError> {
        let mut w = SceneWriter::new(uid);
        Self::write_subtree(tree, root, None, classes, None, &mut w)?;
        w.finish()
    }

    /// This scene with its nodes replaced by the subtree under `root`,
    /// keeping its uid, ext resources, sub resources and connections
    /// (a lossless save). `origins` comes from
    /// [`Self::instantiate_tracked`]: a node writes the properties its
    /// file wrote (as written, while unchanged), any other it holds at a
    /// value other than its class default, and its unknown properties.
    /// A node without an origin (added since) writes the properties it
    /// holds at a value other than its class default (ADR-092), unlike
    /// [`Self::from_tree`], which writes them all. Opening a scene and
    /// resaving it unchanged gives back the same `to_ron` text.
    ///
    /// Instances stay instances (ADR-060): a node whose origin is an
    /// instance root writes `instance:` with only what differs from the
    /// nested scene's root (its overrides), and nodes owned by an
    /// instance are not written.
    pub fn resave(
        &self,
        tree: &NodeTree,
        root: NodeId,
        classes: &ClassDB,
        origins: &NodeOrigins,
    ) -> Result<Self, SceneError> {
        self.resave_inner(tree, root, classes, origins, None)
    }

    /// Like [`Self::resave`], writing `connections` (by id) with the
    /// paths their nodes have now. A connection whose end is not under
    /// `root` is left out (ADR-045).
    pub fn resave_with(
        &self,
        tree: &NodeTree,
        root: NodeId,
        classes: &ClassDB,
        origins: &NodeOrigins,
        connections: &[SceneConnection],
    ) -> Result<Self, SceneError> {
        self.resave_inner(tree, root, classes, origins, Some(connections))
    }

    fn resave_inner(
        &self,
        tree: &NodeTree,
        root: NodeId,
        classes: &ClassDB,
        origins: &NodeOrigins,
        connections: Option<&[SceneConnection]>,
    ) -> Result<Self, SceneError> {
        let mut w = SceneWriter::new(self.file.uid.clone());
        w.file.ext_resources = self.file.ext_resources.clone();
        w.file.sub_resources = self.file.sub_resources.clone();
        Self::write_subtree(tree, root, None, classes, Some(origins), &mut w)?;
        w.file.connections = match connections {
            None => self.file.connections.clone(),
            Some(list) => list
                .iter()
                .filter_map(|c| {
                    Some(Connection {
                        signal: c.signal.clone(),
                        from: relative_path(tree, root, c.from)?,
                        to: relative_path(tree, root, c.to)?,
                        method: c.method.clone(),
                    })
                })
                .collect(),
        };
        w.finish()
    }

    fn write_subtree(
        tree: &NodeTree,
        id: NodeId,
        parent: Option<&str>,
        classes: &ClassDB,
        origins: Option<&NodeOrigins>,
        w: &mut SceneWriter,
    ) -> Result<(), SceneError> {
        let node = tree.get(id).ok_or(SceneError::NotFound(id))?;
        let name = node.name().to_string();
        let origin = origins.and_then(|o| o.get(&id));
        if origin.is_some_and(|o| o.owner.is_some()) {
            // Inside an instance: the nested file holds it.
            return Ok(());
        }
        if let Some(o) = origin
            && let Some(instance) = &o.instance
        {
            Self::write_instance_root(tree, id, parent, o, instance, w);
            let here = match parent {
                None => ".".to_string(),
                Some(".") => name,
                Some(p) => format!("{p}/{name}"),
            };
            for &child in tree.children(id) {
                Self::write_subtree(tree, child, Some(&here), classes, origins, w)?;
            }
            return Ok(());
        }
        let class = classes
            .class_of(Any::type_id(node.as_any()))
            .ok_or_else(|| SceneError::NotSaveable(name.clone()))?;
        // `visible` and `z` are written as the entry's own fields.
        let exported = node
            .property_list()
            .iter()
            .filter(|&&k| k != "visible" && k != "z")
            .filter_map(|&k| Some((k, node.get_property(k)?)));
        let default = origins.and_then(|_| classes.instantiate_node(class));
        let is_default = |k: &str, v: &Variant| {
            default.as_ref().and_then(|d| d.get_property(k)).as_ref() == Some(v)
        };
        let mut properties: BTreeMap<String, Variant> = match origins.and_then(|o| o.get(&id)) {
            // `from_tree` writes every exported property (ADR-037).
            None if origins.is_none() => exported.map(|(k, v)| (k.to_string(), v)).collect(),
            // Added since the scene was opened: only what differs from a
            // fresh node of its class, as a node from the file (ADR-092).
            None => exported
                .filter(|(k, v)| !is_default(k, v))
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            Some(o) => {
                let origin = Some(o);
                let mut props = BTreeMap::new();
                for (k, v) in exported {
                    let as_written = origin.and_then(|o| {
                        let file = o.written.get(k)?;
                        Some(if o.loaded.get(k) == Some(&v) {
                            file.clone()
                        } else {
                            v.clone()
                        })
                    });
                    match as_written {
                        Some(w) => {
                            props.insert(k.to_string(), w);
                        }
                        None if !is_default(k, &v) => {
                            props.insert(k.to_string(), v);
                        }
                        None => {}
                    }
                }
                // Keys the node does not export (unknown or ignored). Those
                // its script took are written from the script below (as
                // edited), so a value taken out stays out.
                let scripted = tree.script(id).is_some();
                for (k, v) in origin.map(|o| &o.written).into_iter().flatten() {
                    if scripted && o.script_keys.contains(k) {
                        continue;
                    }
                    props.entry(k.clone()).or_insert_with(|| v.clone());
                }
                props
            }
        };
        let script = tree.script(id);
        for (k, v) in script.iter().flat_map(|s| &s.overrides) {
            properties.insert(k.clone(), v.clone());
        }
        // A scene may say `visible` and `z` as properties: they stay
        // there (as written while unchanged), and the header fields keep
        // their defaults: one place, as the file had it.
        let mut visible = node.visible();
        if let Some(written) = properties.get_mut("visible") {
            if written.as_bool() != Some(visible) {
                *written = Variant::Bool(visible);
            }
            visible = true;
        }
        let mut z = node.z();
        if let Some(written) = properties.get_mut("z") {
            if written.as_f64().map(|f| f as f32) != Some(z) {
                *written = Variant::Float(z.into());
            }
            z = 0.0;
        } else {
            // The header's `z: 0` means the class's own z (UI controls
            // draw at 100): write a z only where it differs from that,
            // and a 0 the header can't say as a property.
            let default_z = classes.instantiate_node(class).map_or(0.0, |d| d.z());
            if z == default_z {
                z = 0.0;
            } else if z == 0.0 {
                properties.insert("z".into(), Variant::Float(0.0));
            }
        }
        w.write_node(NodeRecord {
            name: name.clone(),
            class: class.to_string(),
            parent: parent.map(str::to_string),
            properties,
            visible,
            z,
            groups: tree.groups_of(id).to_vec(),
            script: script.map(|s| s.path.clone()),
            process_mode: Some(tree.process_mode(id)).filter(|m| *m != ProcessMode::Inherit),
        });
        // Paths of this node's children, relative to the root.
        let here = match parent {
            None => ".".to_string(),
            Some(".") => name,
            Some(p) => format!("{p}/{name}"),
        };
        for &child in tree.children(id) {
            Self::write_subtree(tree, child, Some(&here), classes, origins, w)?;
        }
        Ok(())
    }

    /// An instance root as `instance:` plus its overrides: properties
    /// its entry wrote (as written while unchanged), any other that
    /// differs from the nested root as built, its script's values by the
    /// same rule, unknown keys, and `visible`, `z` and groups where they differ (ADR-060).
    fn write_instance_root(
        tree: &NodeTree,
        id: NodeId,
        parent: Option<&str>,
        origin: &NodeOrigin,
        instance: &InstanceOrigin,
        w: &mut SceneWriter,
    ) {
        let Some(node) = tree.get(id) else { return };
        let mut properties = BTreeMap::new();
        for &k in node.property_list() {
            if k == "visible" || k == "z" {
                continue;
            }
            let Some(v) = node.get_property(k) else {
                continue;
            };
            if let Some(file) = origin.written.get(k) {
                let keep = origin.loaded.get(k) == Some(&v);
                properties.insert(k.to_string(), if keep { file.clone() } else { v });
            } else if instance.properties.get(k) != Some(&v) {
                properties.insert(k.to_string(), v);
            }
        }
        // The script's values as they are now: those the entry wrote, and
        // any other than the nested scene's own.
        let current = tree.script(id);
        let same_script = current.map(|s| &s.path) == instance.script.as_ref();
        for (k, v) in current.iter().flat_map(|s| &s.overrides) {
            let nested = same_script && instance.script_values.get(k) == Some(v);
            if !nested || origin.written.contains_key(k) {
                properties.insert(k.clone(), v.clone());
            }
        }
        // Keys the node does not list, as written. One that went to the
        // script and is gone was taken out, and stays out.
        for (k, v) in &origin.written {
            if current.is_some() && origin.script_keys.contains(k) {
                continue;
            }
            properties.entry(k.clone()).or_insert_with(|| v.clone());
        }
        // The entry's own script, if it set one over the nested scene's.
        let script = current
            .map(|s| s.path.clone())
            .filter(|p| instance.script.as_ref() != Some(p));
        // An entry can only hide a node or give it a z: the nested
        // scene's own values come back when the entry says nothing.
        let visible = node.visible() || !instance.visible;
        let z = if node.z() == instance.z {
            0.0
        } else {
            node.z()
        };
        let groups = tree
            .groups_of(id)
            .iter()
            .filter(|g| !instance.groups.contains(g))
            .cloned()
            .collect();
        w.write_instance(
            NodeRecord {
                name: node.name().to_string(),
                class: String::new(),
                parent: parent.map(str::to_string),
                properties,
                visible,
                z,
                groups,
                script,
                process_mode: Some(tree.process_mode(id)).filter(|m| *m != instance.process_mode),
            },
            &instance.path,
        );
    }
}

/// The scenes being built, outermost first: each one's uid and, for an
/// `instance:`, the file it came from.
type Chain = Vec<(String, Option<String>)>;

/// `a (a.escene) -> b (b.escene) -> a`, for a cycle error.
fn chain_text(chain: &Chain) -> String {
    chain
        .iter()
        .map(|(uid, file)| match file {
            Some(file) => format!("{uid} ({file})"),
            None => uid.clone(),
        })
        .collect::<Vec<_>>()
        .join(" -> ")
}
