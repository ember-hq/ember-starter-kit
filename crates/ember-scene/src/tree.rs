//! `NodeTree`: the ownership container for every live node.
//!
//! Structural changes made through `NodeContext` (`spawn`, `despawn`)
//! are queued and applied by `flush`, so a pass never iterates a tree
//! that changes under it.

use crate::library::WorldView;
use crate::scene_change::{SceneChange, SceneLibrary};
use crate::signal::{ScopedConnection, SignalTable};
use crate::{DrawContext, Node, NodeContext, NodeId, SceneError, Servers, Signal};
use ember_servers::SoundId;
use glam::{Affine2, Vec2};
use slotmap::SlotMap;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

struct NodeSlot {
    /// `None` while the node's callback is running (checked out).
    node: Option<Box<dyn Node>>,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    ready: bool,
    /// Spawned through a context but not yet flushed in.
    pending: bool,
    /// Groups this node is in, in join order (ADR-051).
    groups: Vec<String>,
    /// Sounds that stop when the node leaves the tree (ADR-069).
    sounds: Vec<SoundId>,
    /// The node's name while it is checked out, so paths through it
    /// still resolve (a signal handler run from its callback, U4). Read
    /// only while `node` is `None`; the buffer is kept for the next time.
    out_name: Option<String>,
    /// Its transform, kept while the node is checked out: where its
    /// children are then (v0.4 Q2).
    out_transform: Option<ember_core::math::Transform2D>,
}

enum DeferredCmd {
    Activate(NodeId),
    Attach { child: NodeId, parent: NodeId },
    Despawn(NodeId),
    MakePersistent(NodeId),
}

/// Upper bound on ready/flush cascades (a `ready` that spawns nodes whose
/// `ready` spawns nodes ...). Hitting it means an unbounded spawn loop.
const MAX_FLUSH_ROUNDS: usize = 1000;

/// Upper bound on scene changes applied in one go (a new scene whose
/// `ready` asks for another, ...). Hitting it means a change loop.
const MAX_SCENE_CHANGES: usize = 64;

#[derive(Default)]
pub struct NodeTree {
    nodes: SlotMap<NodeId, NodeSlot>,
    root: Option<NodeId>,
    pending: Vec<DeferredCmd>,
    frame: u64,
    /// Seconds of `process` time so far (ADR-050).
    time: f64,
    needs_ready: bool,
    quit: bool,
    /// What nodes asked of the window, until the loop takes it (ADR-093).
    requests: Vec<ember_core::PlatformRequest>,
    signals: SignalTable,
    deferred_emits: Vec<DeferredEmit>,
    /// Members of each group, in join order (ADR-051). A group with no
    /// members has no entry.
    groups: BTreeMap<String, Vec<NodeId>>,
    /// Requested by `change_scene`, applied by `apply_scene_change`
    /// (ADR-054). A later request replaces an earlier one.
    scene_change: Option<SceneChange>,
    /// Persistent nodes (ADR-059), in the order they were made
    /// persistent: floating subtrees that outlive scene changes and run
    /// before the scene.
    persistent: Vec<NodeId>,
    /// The world view a `Camera2D` set (ADR-069), applied by `draw` on
    /// top of the renderer's camera. Kept through a `process` (nodes
    /// read it before the camera runs) but dropped at its end if no
    /// camera set it again, and on a scene change: a camera that is gone
    /// stops moving the world.
    view: Option<WorldView>,
    view_set: bool,
    /// Sounds of removed nodes, stopped by the next `flush`.
    orphan_sounds: Vec<SoundId>,
    /// Body shapes registered with the `PhysicsServer`, and what each
    /// `Area2D` held after the last step (ADR-070).
    physics: crate::physics_world::PhysicsWorld,
    /// Each scripted node's script (ADR-068).
    scripts: std::collections::HashMap<NodeId, crate::script::ScriptRef>,
    /// Instances of removed scripted nodes, freed by the next `flush`.
    freed_scripts: Vec<u64>,
    /// Script errors not taken yet (`take_script_errors`), oldest first.
    script_errors: Vec<String>,
    /// Script warnings not taken yet (`take_script_warnings`).
    script_warnings: Vec<String>,
    /// While paused, only nodes whose mode is `Always` process (U3).
    paused: bool,
    /// Multiplies every pass's `dt` (U3).
    time_scale: TimeScale,
    /// Every light's shadows turned off at once (v0.4 L3, ADR-101).
    shadows_off: bool,
    /// Where each frame's time goes, when on (v0.4 D3).
    profiler: crate::profiler::Profiler,
    /// Nodes whose process mode is not `Inherit`.
    process_modes: std::collections::HashMap<NodeId, ProcessMode>,
    /// Nodes a script set a property on, caught up at the end of the
    /// pass ([`Node::catch_up`]).
    touched: Vec<NodeId>,
    /// Bumped whenever the live tree's shape changes (a node attached,
    /// detached, removed, made the root or persistent, activated) or a
    /// script is set or cleared: [`Self::passes`] is rebuilt then.
    shape: u64,
    /// The passes' lists as of `shape` (v0.5): walking the whole tree
    /// several times a frame cost the editor most of its time.
    passes: Option<PassLists>,
}

/// What each pass walks, in pass order (persistent nodes first, then the
/// scene; top-down, child order), kept until the tree's shape changes.
struct PassLists {
    shape: u64,
    /// Of every node a pass reaches, the ones `process` calls: they want it or have a script.
    process: Arc<[NodeId]>,
    /// The ones `physics_process` calls.
    physics: Arc<[NodeId]>,
    /// The ones the physics bookkeeping looks at (tile maps, shapes,
    /// areas), and any checked out when the lists were made.
    bodies: Arc<[NodeId]>,
}

/// Whether a node processes while the tree is paused (v0.3 U3), or at
/// all (`Disabled`, v0.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProcessMode {
    /// As its parent; a top node is `Pausable`.
    #[default]
    Inherit,
    /// Stops while the tree is paused.
    Pausable,
    /// Runs while paused too: menus, overlays, the pause screen itself.
    Always,
    /// Never processes, paused tree or not, and nor does anything under
    /// it, whatever their own modes: a `Tween` holds still, a `Timer`
    /// stops counting, a player plays nothing. `ready` and `draw` still
    /// run. The editor's pause toggle in the Scene tree sets it.
    Disabled,
}

impl ProcessMode {
    /// Every mode, in the order the docs list them.
    pub const ALL: [Self; 4] = [Self::Inherit, Self::Pausable, Self::Always, Self::Disabled];

    /// The mode's name in scene files and scripts: `"inherit"`,
    /// `"pausable"`, `"always"` or `"disabled"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Pausable => "pausable",
            Self::Always => "always",
            Self::Disabled => "disabled",
        }
    }

    /// The mode named `name` (see [`Self::name`]).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// The tree's time scale: 1 by default.
#[derive(Clone, Copy, Debug)]
struct TimeScale(f32);

impl Default for TimeScale {
    fn default() -> Self {
        Self(1.0)
    }
}

// `Sync` too (a signal payload is `Send + Sync`), so a whole `NodeTree`
// is `Send + Sync` and can live inside a node, as the editor's
// document does.
type DeferredEmit = Box<dyn FnOnce(&mut NodeContext<'_>) + Send + Sync>;

const _: () = {
    fn send_sync<T: Send + Sync>() {}
    let _ = send_sync::<NodeTree>;
};

impl NodeTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// A tree whose root is `node`.
    pub fn with_root(node: impl Node) -> Self {
        let mut tree = Self::new();
        let id = tree.insert(node);
        tree.set_root(id);
        tree
    }

    // --- Insert / remove ---

    /// Insert a floating node. Attach it or make it the root to bring it
    /// into the live tree.
    pub fn insert(&mut self, node: impl Node) -> NodeId {
        self.insert_boxed(Box::new(node))
    }

    pub fn insert_boxed(&mut self, node: Box<dyn Node>) -> NodeId {
        self.nodes.insert(NodeSlot {
            node: Some(node),
            parent: None,
            children: Vec::new(),
            ready: false,
            pending: false,
            groups: Vec::new(),
            sounds: Vec::new(),
            out_name: None,
            out_transform: None,
        })
    }

    /// Remove `id` and all its descendants, running `finalize` on each
    /// bottom-up. Returns the removed node itself.
    pub fn remove(&mut self, id: NodeId) -> Option<Box<dyn Node>> {
        if !self.contains(id) {
            return None;
        }
        let order = self.postorder(id);
        self.shape += 1;
        if let Some(parent) = self.nodes[id].parent
            && let Some(p) = self.nodes.get_mut(parent)
        {
            p.children.retain(|c| *c != id);
        }
        if self.root == Some(id) {
            self.root = None;
        }
        // Only a subtree's top can be persistent (it has no parent).
        self.persistent.retain(|p| *p != id);
        let mut removed = None;
        for nid in order {
            let Some(slot) = self.nodes.remove(nid) else {
                continue;
            };
            self.signals.remove_target(nid);
            self.orphan_sounds.extend(slot.sounds.iter().copied());
            self.process_modes.remove(&nid);
            if let Some(instance) = self.scripts.remove(&nid).and_then(|s| s.instance()) {
                self.freed_scripts.push(instance);
            }
            for group in &slot.groups {
                self.leave_index(group, nid);
            }
            if let Some(mut node) = slot.node {
                node.finalize();
                if nid == id {
                    removed = Some(node);
                }
            }
        }
        removed
    }

    /// Remove every node, finalizing each.
    pub fn clear(&mut self) {
        let all: Vec<NodeId> = self.nodes.keys().collect();
        for id in all {
            self.remove(id);
        }
        self.pending.clear();
        self.deferred_emits.clear();
        self.groups.clear();
        self.scene_change = None;
        self.persistent.clear();
        self.root = None;
        self.shape += 1;
    }

    // --- Access ---

    pub fn get(&self, id: NodeId) -> Option<&dyn Node> {
        let slot = self.nodes.get(id)?;
        if slot.pending {
            return None;
        }
        slot.node.as_deref()
    }

    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut dyn Node> {
        let slot = self.nodes.get_mut(id)?;
        if slot.pending {
            return None;
        }
        slot.node.as_deref_mut()
    }

    /// The node at `id` as its concrete type `T`; `None` if `id` is not
    /// live, is checked out (the node whose callback is running), or is
    /// not a `T` (ADR-051).
    pub fn get_as<T: Node>(&self, id: NodeId) -> Option<&T> {
        self.get(id)?.as_any().downcast_ref::<T>()
    }

    /// Mutable [`get_as`](Self::get_as).
    pub fn get_as_mut<T: Node>(&mut self, id: NodeId) -> Option<&mut T> {
        self.get_mut(id)?.as_any_mut().downcast_mut::<T>()
    }

    /// True if `id` is live (not stale, not merely queued by `spawn`).
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.get(id).is_some_and(|s| !s.pending)
    }

    /// Number of live nodes.
    pub fn len(&self) -> usize {
        self.nodes.values().filter(|s| !s.pending).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    // --- Structure ---

    pub fn attach(&mut self, child: NodeId, parent: NodeId) -> Result<(), SceneError> {
        if !self.contains(child) {
            return Err(SceneError::NotFound(child));
        }
        if !self.contains(parent) {
            return Err(SceneError::NotFound(parent));
        }
        if child == parent {
            return Err(SceneError::SelfParent(child));
        }
        if self.root == Some(child) {
            return Err(SceneError::IsRoot(child));
        }
        if self.is_persistent(child) {
            return Err(SceneError::IsPersistent(child));
        }
        if self.nodes[child].parent.is_some() {
            return Err(SceneError::AlreadyAttached(child));
        }
        if self.is_ancestor(child, parent) {
            return Err(SceneError::Cycle { child, parent });
        }
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
        self.shape += 1;
        self.needs_ready = true;
        Ok(())
    }

    /// Like [`Self::attach`], placing `child` at `index` among the
    /// parent's children (clamped to the end). ADR-045.
    pub fn attach_at(
        &mut self,
        child: NodeId,
        parent: NodeId,
        index: usize,
    ) -> Result<(), SceneError> {
        self.attach(child, parent)?;
        let children = &mut self.nodes[parent].children;
        if let Some(last) = children.pop() {
            children.insert(index.min(children.len()), last);
        }
        self.shape += 1;
        Ok(())
    }

    /// Make `child` a floating subtree. Its own children stay attached
    /// to it; the node is not removed.
    pub fn detach(&mut self, child: NodeId) -> Result<(), SceneError> {
        if !self.contains(child) {
            return Err(SceneError::NotFound(child));
        }
        let parent = self.nodes[child]
            .parent
            .take()
            .ok_or(SceneError::NotAttached(child))?;
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.retain(|c| *c != child);
        }
        self.shape += 1;
        Ok(())
    }

    /// Move `child` under `new_parent`, appended last. Leaves the tree
    /// untouched on error.
    pub fn reparent(&mut self, child: NodeId, new_parent: NodeId) -> Result<(), SceneError> {
        if !self.contains(child) {
            return Err(SceneError::NotFound(child));
        }
        if !self.contains(new_parent) {
            return Err(SceneError::NotFound(new_parent));
        }
        if child == new_parent {
            return Err(SceneError::SelfParent(child));
        }
        if self.root == Some(child) {
            return Err(SceneError::IsRoot(child));
        }
        if self.is_persistent(child) {
            return Err(SceneError::IsPersistent(child));
        }
        if self.is_ancestor(child, new_parent) {
            return Err(SceneError::Cycle {
                child,
                parent: new_parent,
            });
        }
        if self.nodes[child].parent.is_some() {
            self.detach(child)?;
        }
        self.attach(child, new_parent)
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id)?.parent
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.nodes.get(id).map_or(&[], |s| &s.children)
    }

    /// Depth-first, top-down, in child order; excludes `id` itself.
    pub fn descendants(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.preorder(id).into_iter().skip(1)
    }

    // --- Root ---

    pub fn root(&self) -> Option<NodeId> {
        self.root
    }

    /// Run `id`'s `ready` again at the next `flush`, as if it had just
    /// entered the tree: the editor does this after a property that
    /// names a file (a texture, a font) is edited. Ignored if `id` is
    /// not in the tree.
    pub fn request_ready(&mut self, id: NodeId) {
        if let Some(slot) = self.nodes.get_mut(id) {
            slot.ready = false;
            self.needs_ready = true;
        }
    }

    /// Make `id` the root. Ignored if `id` is not live, has a parent, or
    /// is persistent.
    /// A number that changes whenever the tree's shape may have: a node
    /// attached, detached or removed, the root set, a script added or
    /// taken. Equal numbers mean the same nodes under the same parents,
    /// in the same order (v0.5: callers keep lists they built from it).
    pub fn shape(&self) -> u64 {
        self.shape
    }

    pub fn set_root(&mut self, id: NodeId) {
        if self.contains(id) && self.nodes[id].parent.is_none() && !self.is_persistent(id) {
            self.root = Some(id);
            self.shape += 1;
            self.needs_ready = true;
        }
    }

    // --- Scripts (ADR-068) ---

    /// Attach `script` to `id`, replacing any script it had (whose
    /// instance is freed). The script's `ready` runs before its next
    /// callback. `false` if `id` is not in the tree.
    pub fn set_script(&mut self, id: NodeId, script: crate::script::ScriptRef) -> bool {
        if !self.contains(id) {
            return false;
        }
        let mut script = script;
        script.set_instance(None);
        self.shape += 1;
        if let Some(old) = self.scripts.insert(id, script).and_then(|s| s.instance()) {
            self.freed_scripts.push(old);
        }
        true
    }

    /// Detach `id`'s script, freeing its instance.
    pub fn clear_script(&mut self, id: NodeId) -> Option<crate::script::ScriptRef> {
        let old = self.scripts.remove(&id)?;
        self.shape += 1;
        if let Some(instance) = old.instance() {
            self.freed_scripts.push(instance);
        }
        Some(old)
    }

    /// `id`'s script, if it has one.
    pub fn script(&self, id: NodeId) -> Option<&crate::script::ScriptRef> {
        self.scripts.get(&id)
    }

    /// Script errors since the last call, oldest first: each failing
    /// script once, as `path:line: message`.
    pub fn take_script_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.script_errors)
    }

    /// Script warnings since the last call, oldest first: mistakes the
    /// script host found that stop nothing.
    pub fn take_script_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.script_warnings)
    }

    /// Report a mistake that is not a script's (a shader that does not
    /// compile, v0.4 L2): printed, and kept for
    /// [`take_script_errors`](Self::take_script_errors), which the
    /// editor's Output shows. The game goes on.
    pub fn report_error(&mut self, message: String) {
        ember_core::log_error!("⚠️  {message}");
        self.script_errors.push(message);
    }

    /// Report a mistake in a script that does not stop it: printed, and
    /// kept for [`take_script_warnings`](Self::take_script_warnings). A
    /// script host calls it, once per mistake.
    pub fn script_warning(&mut self, message: String) {
        ember_core::log_warn!("⚠️  script warning: {message}");
        self.script_warnings.push(message);
    }

    /// Hot reload (v0.3 U2): ask `host` for the script files changed on
    /// disk and take them in. Running nodes keep their state and run the
    /// new functions from their next callback. A node whose script had
    /// failed starts again from a fresh instance (its `ready` first). A
    /// file that does not compile is reported as a script error and its
    /// old code goes on. Returns what the host looked at.
    pub fn reload_scripts(&mut self, host: &dyn crate::ScriptHost) -> Vec<crate::ScriptReload> {
        let reloaded = host.reload_changed();
        for r in &reloaded {
            match &r.error {
                Some(e) => self.script_errors.push(e.clone()),
                None => {
                    for script in self.scripts.values_mut().filter(|s| s.path == r.path) {
                        if script.failed() {
                            self.freed_scripts.extend(script.restart());
                        }
                    }
                }
            }
        }
        reloaded
    }

    /// Run a console line in the game's script host (D2), between
    /// passes: the scene's root is checked out as the running node (a
    /// script's `tree.spawn` puts a scene under it), and what the line
    /// spawns or removes is in the tree when this returns. A scene
    /// change it asks for waits for the loop, as one asked by a script.
    pub fn run_console(&mut self, servers: &mut Servers, source: &str) -> crate::ConsoleReply {
        use crate::ConsoleReply;
        let Some(host) = servers.scripts else {
            return ConsoleReply::failed("this game runs no scripts: the console needs Luau");
        };
        self.flush(servers);
        let Some(root) = self.root else {
            return ConsoleReply::failed("no scene is running");
        };
        let Some(mut node) = self.check_out(root) else {
            return ConsoleReply::failed("the scene's root is busy");
        };
        let reply = {
            let mut ctx = NodeContext::new(self, servers, root, 0.0);
            host.console(source, node.as_mut(), &mut ctx)
        };
        self.check_in(root, node);
        self.flush(servers);
        reply
    }

    /// What Tab completes in the console for `before`, the line up to
    /// the cursor (ADR-106): asked of the script host with the scene's
    /// root checked out, as [`run_console`](Self::run_console) does, but
    /// nothing runs and nothing is flushed.
    pub fn complete_console(&mut self, servers: &mut Servers, before: &str) -> crate::Completion {
        let (Some(host), Some(root)) = (servers.scripts, self.root) else {
            return crate::Completion::default();
        };
        let Some(mut node) = self.check_out(root) else {
            return crate::Completion::default();
        };
        let completion = {
            let mut ctx = NodeContext::new(self, servers, root, 0.0);
            host.console_complete(before, node.as_mut(), &mut ctx)
        };
        self.check_in(root, node);
        completion
    }

    // --- Profiling (v0.4 D3, ADR-099) ---

    /// Time each frame (see [`profiler`](crate::profiler)). Off by
    /// default; off, each place it would measure costs a `bool` test.
    pub fn set_profiling(&mut self, on: bool) {
        self.profiler.set_on(on);
    }

    pub fn profiling(&self) -> bool {
        self.profiler.is_on()
    }

    /// The last frame the loop closed ([`end_profile_frame`](Self::end_profile_frame)).
    pub fn profile(&self) -> &crate::profiler::FrameProfile {
        self.profiler.last()
    }

    /// Close the frame: the loop calls it after drawing, with the time
    /// `draw` took and the draw requests it made. Nothing when off.
    pub fn end_profile_frame(&mut self, draw_secs: f64, draw_calls: u64) {
        if self.profiler.is_on() {
            let nodes = self.len();
            self.profiler
                .end_frame(self.frame, draw_secs, draw_calls, nodes);
        }
    }

    /// The profiler, for a script's call timed elsewhere.
    pub(crate) fn profiler_mut(&mut self) -> &mut crate::profiler::Profiler {
        &mut self.profiler
    }

    // --- Queries ---

    /// Resolve a path: `""`/`"."` self, `".."` parent, `"A/B"` children
    /// by name.
    pub fn find(&self, from: NodeId, path: &str) -> Option<NodeId> {
        if !self.contains(from) {
            return None;
        }
        let mut cur = from;
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => cur = self.parent(cur)?,
                name => {
                    cur = self
                        .children(cur)
                        .iter()
                        .copied()
                        .find(|c| self.name_of(*c) == Some(name))?;
                }
            }
        }
        Some(cur)
    }

    /// `id`'s name, also while its callback runs (checked out).
    fn name_of(&self, id: NodeId) -> Option<&str> {
        let slot = self.nodes.get(id)?;
        match &slot.node {
            Some(n) => Some(n.name()),
            None => slot.out_name.as_deref(),
        }
    }

    /// The first descendant of `from` (not `from` itself) whose type is
    /// `T`, in [`descendants`](Self::descendants) order: depth-first,
    /// top-down, child order (ADR-051). A checked-out node is not seen.
    pub fn find_by_class<T: Node>(&self, from: NodeId) -> Option<NodeId> {
        self.descendants(from)
            .find(|id| self.get_as::<T>(*id).is_some())
    }

    /// Every descendant of `from` whose type is `T`, in
    /// [`descendants`](Self::descendants) order.
    pub fn find_all_by_class<T: Node>(&self, from: NodeId) -> Vec<NodeId> {
        self.descendants(from)
            .filter(|id| self.get_as::<T>(*id).is_some())
            .collect()
    }

    /// The direct children of `id` whose type is `T`, in child order,
    /// already downcast.
    pub fn children_of<T: Node>(&self, id: NodeId) -> impl Iterator<Item = (NodeId, &T)> + '_ {
        self.children(id)
            .iter()
            .filter_map(|c| Some((*c, self.get_as::<T>(*c)?)))
    }

    // --- Groups (ADR-051) ---

    /// Put `id` in `group`. Works on a node queued by `spawn` too, so a
    /// node can tag what it spawns. Returns `false` if `id` has no slot,
    /// `group` is empty, or `id` is in it already.
    pub fn add_to_group(&mut self, id: NodeId, group: &str) -> bool {
        let Some(slot) = self.nodes.get_mut(id) else {
            return false;
        };
        if group.is_empty() || slot.groups.iter().any(|g| g == group) {
            return false;
        }
        slot.groups.push(group.to_string());
        self.groups.entry(group.to_string()).or_default().push(id);
        true
    }

    /// Take `id` out of `group`. Returns `false` if it was not in it.
    pub fn remove_from_group(&mut self, id: NodeId, group: &str) -> bool {
        let Some(slot) = self.nodes.get_mut(id) else {
            return false;
        };
        let Some(at) = slot.groups.iter().position(|g| g == group) else {
            return false;
        };
        slot.groups.remove(at);
        self.leave_index(group, id);
        true
    }

    /// True if `id` is live and in `group`.
    pub fn is_in_group(&self, id: NodeId, group: &str) -> bool {
        self.nodes
            .get(id)
            .is_some_and(|s| !s.pending && s.groups.iter().any(|g| g == group))
    }

    /// The live members of `group`, in the order they joined; attached
    /// or floating. A node queued by `spawn` shows up once flushed.
    pub fn nodes_in_group(&self, group: &str) -> Vec<NodeId> {
        self.groups.get(group).map_or_else(Vec::new, |members| {
            members
                .iter()
                .copied()
                .filter(|id| self.contains(*id))
                .collect()
        })
    }

    /// The groups `id` is in, in the order it joined them. Empty for a
    /// stale id.
    pub fn groups_of(&self, id: NodeId) -> &[String] {
        self.nodes.get(id).map_or(&[], |s| &s.groups)
    }

    /// Every group with at least one member (live or queued), sorted
    /// by name.
    pub fn group_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.groups.keys().map(String::as_str)
    }

    /// Live nodes in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &dyn Node)> + '_ {
        self.nodes
            .iter()
            .filter(|(_, s)| !s.pending)
            .filter_map(|(id, s)| s.node.as_deref().map(|n| (id, n)))
    }

    /// Ask the loop to stop after the current frame.
    pub fn request_quit(&mut self) {
        self.quit = true;
    }

    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Ask the window for something (ADR-093): carried out after the
    /// frame, in order.
    pub fn request_platform(&mut self, request: ember_core::PlatformRequest) {
        self.requests.push(request);
    }

    /// The window requests made since the last call.
    pub fn take_platform_requests(&mut self) -> Vec<ember_core::PlatformRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Completed `process` passes. During the first pass it is `0`.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Seconds since the tree started (ADR-050): the sum of every
    /// `process` `dt` so far, the current one included, so it reads the
    /// same in `process`, `physics_process` and `draw` of one frame.
    /// `0.0` before the first `process`; a negative `dt` adds nothing.
    /// `f64`, so it keeps millisecond precision over days of play.
    pub fn time(&self) -> f64 {
        self.time
    }

    // --- Scene change (ADR-054) ---

    /// Ask for the current scene to be replaced. Nothing happens until
    /// the owner of the frame boundary calls
    /// [`apply_scene_change`](Self::apply_scene_change) (`SceneLoop` does
    /// at the end of each `process`). A second request before then
    /// replaces the first: the last one wins.
    pub fn change_scene(&mut self, change: impl Into<SceneChange>) {
        self.scene_change = Some(change.into());
    }

    /// True while a requested change waits to be applied.
    pub fn scene_change_pending(&self) -> bool {
        self.scene_change.is_some()
    }

    /// Drop a requested change without applying it.
    pub fn cancel_scene_change(&mut self) -> Option<SceneChange> {
        self.scene_change.take()
    }

    /// Apply the requested change, if any; call it between passes. The
    /// new scene is built first, as a floating subtree; on success every
    /// old node is finalized (the old root's subtree bottom-up, then any
    /// other old node in insertion order) except persistent subtrees
    /// (ADR-059), which stay as they are; queued emits are dropped, the
    /// new root becomes the root and is readied by a `flush`. A change
    /// the new scene asks for in its `ready` is applied next, in the same
    /// call (chained changes). On error nothing of the new scene is
    /// left, the current scene stays, and the error is returned.
    ///
    /// `None` when no change was pending; else the last result.
    pub fn apply_scene_change(
        &mut self,
        servers: &mut Servers,
        library: &SceneLibrary,
    ) -> Option<Result<NodeId, SceneError>> {
        let mut result = None;
        let mut applied = 0;
        while let Some(change) = self.scene_change.take() {
            applied += 1;
            if applied > MAX_SCENE_CHANGES {
                return Some(Err(SceneError::SceneChange(format!(
                    "scene changes never settled: {MAX_SCENE_CHANGES} in one frame, each from a `ready`"
                ))));
            }
            match self.replace_scene(change, servers, library) {
                Ok(root) => result = Some(Ok(root)),
                Err(e) => return Some(Err(e)),
            }
        }
        result
    }

    fn replace_scene(
        &mut self,
        change: SceneChange,
        servers: &mut Servers,
        library: &SceneLibrary,
    ) -> Result<NodeId, SceneError> {
        let old: HashSet<NodeId> = self.nodes.keys().collect();
        let built = change.run(self, library).and_then(|root| {
            let fresh = !old.contains(&root) && self.contains(root);
            if fresh && self.nodes[root].parent.is_none() && !self.is_persistent(root) {
                Ok(root)
            } else {
                Err(SceneError::SceneChange(format!(
                    "the builder returned {root:?}, which is not a new floating node"
                )))
            }
        });
        let new_root = match built {
            Ok(root) => root,
            Err(e) => {
                let leaked: Vec<NodeId> =
                    self.nodes.keys().filter(|id| !old.contains(id)).collect();
                for id in leaked {
                    self.remove(id);
                }
                return Err(e);
            }
        };
        // Queued spawns become live first so they are finalized too.
        self.apply_pending();
        if let Some(root) = self.root {
            self.remove(root);
        }
        let kept: HashSet<NodeId> = self
            .persistent
            .iter()
            .flat_map(|p| self.preorder(*p))
            .collect();
        let rest: Vec<NodeId> = self
            .nodes
            .keys()
            .filter(|id| old.contains(id) && !kept.contains(id))
            .collect();
        for id in rest {
            self.remove(id);
        }
        self.pending.clear();
        self.deferred_emits.clear();
        self.view = None;
        self.set_root(new_root);
        self.flush(servers);
        Ok(new_root)
    }

    // --- Persistent nodes (ADR-059) ---

    /// Make `id` persistent: its subtree leaves the scene (detached from
    /// its parent if it has one), outlives every scene change, and is
    /// readied, processed and drawn before the scene, persistent nodes
    /// in the order they were made so. Any scene reaches it by name
    /// ([`persistent`](Self::persistent)). It goes only through
    /// [`remove`](Self::remove) (or `ctx.despawn`) or
    /// [`clear`](Self::clear).
    ///
    /// Already persistent: `Ok`, its place is kept. Errors: `NotFound`
    /// if `id` is not live or is checked out (from a node's own callback,
    /// use `ctx.make_persistent`, applied at flush), `IsRoot` for the
    /// scene's root, `DuplicatePersistent` if another persistent node has
    /// its name.
    pub fn make_persistent(&mut self, id: NodeId) -> Result<(), SceneError> {
        let name = self
            .get(id)
            .ok_or(SceneError::NotFound(id))?
            .name()
            .to_string();
        if self.is_persistent(id) {
            return Ok(());
        }
        if self.root == Some(id) {
            return Err(SceneError::IsRoot(id));
        }
        if self.find_persistent(&name).is_some() {
            return Err(SceneError::DuplicatePersistent(name));
        }
        if self.nodes[id].parent.is_some() {
            self.detach(id)?;
        }
        self.persistent.push(id);
        self.shape += 1;
        self.needs_ready = true;
        Ok(())
    }

    /// True if `id` is the top of a persistent subtree.
    pub fn is_persistent(&self, id: NodeId) -> bool {
        self.persistent.contains(&id)
    }

    /// The persistent nodes, in the order they were made persistent.
    pub fn persistent_nodes(&self) -> &[NodeId] {
        &self.persistent
    }

    /// The persistent node named `name`. `None` while it is checked out
    /// (its own callback is running).
    pub fn find_persistent(&self, name: &str) -> Option<NodeId> {
        self.persistent
            .iter()
            .copied()
            .find(|id| self.get(*id).is_some_and(|n| n.name() == name))
    }

    /// The persistent node named `name`, as its concrete type `T`.
    pub fn persistent<T: Node>(&self, name: &str) -> Option<&T> {
        self.get_as::<T>(self.find_persistent(name)?)
    }

    /// Mutable [`persistent`](Self::persistent).
    pub fn persistent_mut<T: Node>(&mut self, name: &str) -> Option<&mut T> {
        let id = self.find_persistent(name)?;
        self.get_as_mut::<T>(id)
    }

    // --- Signals ---

    /// Connect `handler` to signals of type `T`, run on behalf of
    /// `target`. Handlers run in connection order.
    pub fn connect<T: Signal>(
        &mut self,
        target: NodeId,
        handler: impl Fn(&mut NodeContext<'_>, &T) + Send + Sync + 'static,
    ) {
        self.signals.connect(target, handler);
    }

    /// Like `connect`; dropping the returned handle disconnects.
    pub fn connect_scoped<T: Signal>(
        &mut self,
        target: NodeId,
        handler: impl Fn(&mut NodeContext<'_>, &T) + Send + Sync + 'static,
    ) -> ScopedConnection {
        self.signals.connect_scoped(target, handler)
    }

    /// Remove every `T` handler targeting `target`.
    pub fn disconnect<T: Signal>(&mut self, target: NodeId) {
        self.signals.disconnect_type_target::<T>(target);
    }

    pub fn signals(&self) -> &SignalTable {
        &self.signals
    }

    pub(crate) fn signals_mut(&mut self) -> &mut SignalTable {
        &mut self.signals
    }

    pub(crate) fn queue_emit(&mut self, emit: DeferredEmit) {
        self.deferred_emits.push(emit);
    }

    /// True while `id` has a slot, even one still queued by `spawn`.
    pub(crate) fn is_allocated(&self, id: NodeId) -> bool {
        self.nodes.contains_key(id)
    }

    // --- Frame loop ---

    /// Tie `sound` to `id`: when the node leaves the tree (removed,
    /// despawned, or its scene changed away), the next `flush` stops it
    /// (ADR-069). `false` for an unknown node.
    pub fn own_sound(&mut self, id: NodeId, sound: SoundId) -> bool {
        match self.nodes.get_mut(id) {
            Some(slot) => {
                slot.sounds.push(sound);
                true
            }
            None => false,
        }
    }

    /// Untie a sound [`own_sound`](Self::own_sound) tied (it stopped).
    pub fn release_sound(&mut self, id: NodeId, sound: SoundId) {
        if let Some(slot) = self.nodes.get_mut(id) {
            slot.sounds.retain(|s| *s != sound);
        }
    }

    /// The world view `draw` applies: what the current `Camera2D` set
    /// (ADR-069). `None` draws the world through the renderer's camera
    /// as it is.
    pub fn view(&self) -> Option<WorldView> {
        self.view
    }

    /// Set the world view (a `Camera2D` does, in `ready` and each
    /// `process`). The last call in a frame wins.
    pub fn set_view(&mut self, view: Option<WorldView>) {
        self.view = view;
        self.view_set = true;
    }

    /// Variable-step pass: top-down, child insertion order.
    pub fn process(&mut self, servers: &mut Servers, dt: f32) {
        let dt = dt * self.time_scale.0;
        let mark = self.profiler.mark();
        self.view_set = false;
        self.time += f64::from(dt.max(0.0));
        self.flush(servers);
        let hook = Some(crate::script::Callback::Process(dt));
        self.run_pass(servers, dt, hook, |node, ctx| node.process(dt, ctx));
        self.flush(servers);
        self.catch_up(servers);
        self.profiler
            .pass_done(mark, crate::profiler::Part::Process);
        if !self.view_set {
            self.view = None;
        }
        self.frame += 1;
    }

    /// Fixed-step pass; same order as `process`.
    ///
    /// The physics nodes (ADR-070) are kept in step around it: body
    /// shapes are registered or moved in the `PhysicsServer` before the
    /// pass (so a node's queries see where bodies are) and again after
    /// it; then each `Area2D` asks what it overlaps and emits
    /// `BodyEntered` / `BodyExited` (areas in tree order, bodies in id
    /// order, exits first), and a last `flush` runs.
    ///
    /// The time scale multiplies `fixed_dt`. While the tree is paused
    /// only `Always` nodes run, and bodies and areas are left as they
    /// are (no sync, no area events).
    pub fn physics_process(&mut self, servers: &mut Servers, fixed_dt: f32) {
        let mark = self.profiler.mark();
        self.physics_pass(servers, fixed_dt);
        self.catch_up(servers);
        self.profiler
            .pass_done(mark, crate::profiler::Part::Physics);
    }

    fn physics_pass(&mut self, servers: &mut Servers, fixed_dt: f32) {
        let fixed_dt = fixed_dt * self.time_scale.0;
        if self.paused {
            self.flush(servers);
            let hook = Some(crate::script::Callback::PhysicsProcess(fixed_dt));
            self.run_pass(servers, fixed_dt, hook, |node, ctx| {
                node.physics_process(fixed_dt, ctx)
            });
            self.flush(servers);
            return;
        }
        self.flush(servers);
        self.sync_physics(servers);
        let hook = Some(crate::script::Callback::PhysicsProcess(fixed_dt));
        self.run_pass(servers, fixed_dt, hook, |node, ctx| {
            node.physics_process(fixed_dt, ctx)
        });
        self.flush(servers);
        self.sync_physics(servers);
        self.detect_areas(servers);
        self.flush(servers);
    }

    /// A script set a property of `id`: it catches up at the end of the
    /// pass ([`Node::catch_up`]).
    pub fn touch(&mut self, id: NodeId) {
        if !self.touched.contains(&id) {
            self.touched.push(id);
        }
    }

    /// Run [`Node::catch_up`] on every node touched in this pass, then
    /// what that queued.
    fn catch_up(&mut self, servers: &mut Servers) {
        if self.touched.is_empty() {
            return;
        }
        for id in std::mem::take(&mut self.touched) {
            self.with_node(id, servers, 0.0, None, |node, ctx| node.catch_up(ctx));
        }
        self.flush(servers);
    }

    /// The tree's physics bookkeeping (ADR-070).
    pub(crate) fn physics_world(&self) -> &crate::physics_world::PhysicsWorld {
        &self.physics
    }

    /// Bring the server's body shapes in step with the tree (ADR-070).
    fn sync_physics(&mut self, servers: &mut Servers) {
        let order = self.pass_lists().bodies.clone();
        let mut world = std::mem::take(&mut self.physics);
        world.sync(self, &order, &mut *servers.physics);
        self.physics = world;
    }

    /// Areas' overlaps, stored on each `Area2D` and emitted as signals.
    fn detect_areas(&mut self, servers: &mut Servers) {
        use crate::library::physics::{Area2D, BodyEntered, BodyExited};
        use crate::physics_world::AreaEvent;
        let order = self.pass_lists().bodies.clone();
        let mut world = std::mem::take(&mut self.physics);
        let (events, lists) = world.detect(self, &order, &*servers.physics);
        self.physics = world;
        for (area, bodies) in lists {
            if let Some(a) = self.get_as_mut::<Area2D>(area) {
                a.set_overlapping(bodies);
            }
        }
        if events.is_empty() {
            return;
        }
        let mut ctx = NodeContext::new(self, servers, NodeId::default(), 0.0);
        for event in events {
            match event {
                AreaEvent::Entered { area, body } => ctx.emit(BodyEntered { area, body }),
                AreaEvent::Exited { area, body } => ctx.emit(BodyExited { area, body }),
            }
        }
    }

    /// What the passes walk, made again if the tree's shape changed
    /// since.
    fn pass_lists(&mut self) -> &PassLists {
        if self.passes.as_ref().is_none_or(|p| p.shape != self.shape) {
            let live: Vec<NodeId> = self
                .pass_tops()
                .into_iter()
                .flat_map(|top| self.preorder(top))
                .collect();
            let wants = |want: fn(&dyn Node) -> bool| -> Arc<[NodeId]> {
                live.iter()
                    .copied()
                    .filter(|id| {
                        self.scripts.contains_key(id)
                            || self.nodes[*id].node.as_deref().is_none_or(want)
                    })
                    .collect()
            };
            let process = wants(|n| n.wants_process());
            let physics = wants(|n| n.wants_physics_process());
            let bodies = wants(|n| {
                let any = n.as_any();
                any.is::<crate::TileMap>()
                    || any.is::<crate::library::physics::CollisionShape2D>()
                    || any.is::<crate::library::physics::Area2D>()
            });
            self.passes = Some(PassLists {
                shape: self.shape,
                process,
                physics,
                bodies,
            });
        }
        self.passes.as_ref().expect("just made")
    }

    /// Top-down, tree order: persistent nodes first (ADR-059), then the
    /// scene. Each node sets the server's z first, then
    /// `draw`, its children, and `draw_after_children` (ADR-035). A node
    /// with `visible() == false` hides its whole subtree. `ctx.time()`
    /// reads this tree's [`time`](Self::time).
    pub fn draw(&self, ctx: &mut DrawContext) {
        ctx.set_time(self.time);
        let screen = ctx.camera();
        if let Some(view) = self.view {
            let canvas = ctx.viewport();
            let world = view.camera(Vec2::new(canvas.w, canvas.h)).then(screen);
            ctx.set_cameras(screen, world);
            ctx.render().set_camera(world);
        }
        // Every visible node, sorted by z (stable: tree order within a
        // z), each drawn in its own space (v0.3 U3).
        let mut items = Vec::new();
        for id in self.pass_tops() {
            self.collect_draws(id, Affine2::IDENTITY, 0.0, (0, false), &mut items);
        }
        // Canvas layers first (the world is 0, U4), then z.
        items.sort_by(|a, b| a.layer.cmp(&b.layer).then(a.z.total_cmp(&b.z)));
        // The space pushed now: draws in a row in one space share it.
        let mut pushed: Option<Affine2> = None;
        let mut in_screen = false;
        for item in &items {
            let Some(node) = self.get(item.id) else {
                continue;
            };
            if item.screen != in_screen {
                if pushed.take().is_some() {
                    ctx.render().pop_transform();
                }
                if item.screen {
                    ctx.enter_screen_space();
                } else {
                    ctx.leave_screen_space();
                }
                in_screen = item.screen;
            }
            // UI drawing is timed apart when profiling (v0.4 D3).
            let ui_start = match self.profiler.is_on() && node.is_ui() {
                true => ember_core::perf::now(),
                false => None,
            };
            let wanted = (item.space != Affine2::IDENTITY).then_some(item.space);
            if wanted != pushed {
                if pushed.is_some() {
                    ctx.render().pop_transform();
                }
                if let Some(space) = wanted {
                    ctx.render().push_transform(space);
                }
                pushed = wanted;
            }
            match item.kind {
                DrawKind::Node => {
                    if let Some(ambient) = node.darkness() {
                        // Lights stand in the world, not in this node.
                        if pushed.take().is_some() {
                            ctx.render().pop_transform();
                        }
                        let (lights, shadows) = self.lights(&items, item, ctx);
                        ctx.render().draw_lights(ambient, &lights, &shadows);
                    }
                    ctx.render().set_z(item.z);
                    draw_shaded(ctx, node, item.space);
                }
                DrawKind::After => {
                    ctx.render().set_z(item.z);
                    set_blend(ctx, node);
                    node.draw_after_children(ctx);
                }
                DrawKind::Subtree => self.draw_subtree(item.id, item.z, ctx),
            }
            if let (Some(start), Some(end)) = (ui_start, ui_start.and(ember_core::perf::now())) {
                self.profiler.add_ui_draw(end - start);
            }
        }
        if ctx.render().blend() != ember_servers::BlendMode::Alpha {
            ctx.render().set_blend(ember_servers::BlendMode::Alpha);
        }
        if pushed.is_some() {
            ctx.render().pop_transform();
        }
        if in_screen {
            ctx.leave_screen_space();
        }
        if self.view.is_some() {
            ctx.render().set_camera(screen);
            ctx.clear_cameras();
        }
    }

    /// The lights on the same canvas as `dark`, a darkness drawn there,
    /// and what casts each one's shadows there (ADR-101): nothing for a
    /// light without `shadows`, when they are all off, or on a renderer
    /// that cannot draw them.
    fn lights(
        &self,
        items: &[DrawItem],
        dark: &DrawItem,
        ctx: &mut DrawContext,
    ) -> (Vec<ember_servers::Light>, Vec<ember_servers::Outlines>) {
        let here = |i: &&DrawItem| {
            matches!(i.kind, DrawKind::Node) && (i.layer, i.screen) == (dark.layer, dark.screen)
        };
        let lights: Vec<_> = items
            .iter()
            .filter(here)
            .filter_map(|i| self.get(i.id)?.light(i.space))
            .collect();
        let shaded = !self.shadows_off
            && lights.iter().any(|l| l.shadows)
            && ctx.render().supports(ember_servers::RenderFeature::Shadows);
        if !shaded {
            return (lights, Vec::new());
        }
        let casters: Vec<(&dyn Node, Affine2)> = items
            .iter()
            .filter(here)
            .filter_map(|i| self.get(i.id).map(|n| (n, i.space)))
            .filter(|(n, _)| n.casts_shadow())
            .collect();
        let shadows = lights
            .iter()
            .map(|light| {
                let mut out = ember_servers::Outlines::new();
                if light.shadows {
                    for (node, space) in &casters {
                        node.occluders(*space, light, &mut out);
                    }
                }
                out
            })
            .collect();
        (lights, shadows)
    }

    /// The `z` the tree draws `id` at: its own plus its ancestors', from
    /// the top or from its canvas layer down. What is drawn inside a
    /// node that brackets its subtree (a UI control) is at that node's.
    pub fn global_z(&self, id: NodeId) -> f32 {
        let mut z = 0.0;
        let mut cur = Some(id);
        while let Some(n) = cur {
            if let Some(node) = self.get(n) {
                if node.draws_with_children() {
                    z = 0.0;
                }
                z += node.z();
                if node.canvas_layer().is_some() {
                    break;
                }
            }
            cur = self.parent(n);
        }
        z
    }

    /// The map from `id`'s local space to the tree's (world) space: the
    /// product of the transforms on the path from the top down (ADR-064).
    /// Nodes without a transform add nothing. Identity for an unknown id.
    pub fn global_transform(&self, id: NodeId) -> Affine2 {
        let mut global = Affine2::IDENTITY;
        let mut cur = Some(id);
        while let Some(n) = cur {
            let node = self.get(n);
            let out = || self.nodes.get(n).and_then(|s| s.out_transform.as_ref());
            if let Some(t) = node.and_then(|node| node.transform()).or_else(out) {
                global = t.to_affine() * global;
            }
            // A canvas layer is a screen space of its own (U4).
            if node.is_some_and(|node| node.canvas_layer().is_some()) {
                break;
            }
            cur = self.parent(n);
        }
        global
    }

    /// Where the running (checked out) node `id` is now: it may have
    /// moved since its callback began. Script hosts call it before they
    /// ask for a place in the world.
    #[doc(hidden)]
    pub fn note_place(&mut self, id: NodeId, place: Option<ember_core::math::Transform2D>) {
        if let Some(slot) = self.nodes.get_mut(id).filter(|s| s.node.is_none()) {
            slot.out_transform = place;
        }
    }

    /// The world point of `id`'s local origin.
    pub fn global_position(&self, id: NodeId) -> Vec2 {
        self.global_transform(id).translation
    }

    /// The map from `id`'s parent space to world space: what a node's
    /// own `position` is relative to.
    pub fn parent_transform(&self, id: NodeId) -> Affine2 {
        self.parent(id)
            .map_or(Affine2::IDENTITY, |p| self.global_transform(p))
    }

    /// Apply queued structural changes, then call `ready` bottom-up on
    /// every newly reachable node. Repeats until nothing is pending.
    pub fn flush(&mut self, servers: &mut Servers) {
        for sound in std::mem::take(&mut self.orphan_sounds) {
            servers.audio.stop(sound);
        }
        let freed = std::mem::take(&mut self.freed_scripts);
        if let Some(host) = servers.scripts {
            for instance in freed {
                host.free(instance);
            }
        }
        let mut rounds = 0;
        loop {
            self.apply_pending();
            self.signals.tick();
            if !self.deferred_emits.is_empty() {
                self.run_deferred_emits(servers);
            } else if self.needs_ready {
                self.needs_ready = false;
                self.ready_pass(servers);
            } else {
                break;
            }
            rounds += 1;
            // A script's mistake is reported, never a crash.
            if rounds >= MAX_FLUSH_ROUNDS && servers.scripts.is_some() {
                self.pending.clear();
                self.deferred_emits.clear();
                self.needs_ready = false;
                let message = "nodes never stopped spawning or emitting: does a `ready` spawn \
                               its own scene?";
                ember_core::log_error!("⚠️  script error: {message}");
                self.script_errors.push(message.into());
                break;
            }
            assert!(
                rounds < MAX_FLUSH_ROUNDS,
                "ready/spawn cascade never settled"
            );
        }
    }

    // --- Crate-internal: deferred commands ---

    pub(crate) fn spawn(&mut self, node: Box<dyn Node>, parent: Option<NodeId>) -> NodeId {
        let id = self.nodes.insert(NodeSlot {
            node: Some(node),
            parent: None,
            children: Vec::new(),
            ready: false,
            pending: true,
            groups: Vec::new(),
            sounds: Vec::new(),
            out_name: None,
            out_transform: None,
        });
        self.pending.push(DeferredCmd::Activate(id));
        if let Some(parent) = parent {
            self.pending.push(DeferredCmd::Attach { child: id, parent });
        }
        id
    }

    pub(crate) fn despawn(&mut self, id: NodeId) {
        self.pending.push(DeferredCmd::Despawn(id));
    }

    pub(crate) fn make_persistent_deferred(&mut self, id: NodeId) {
        self.pending.push(DeferredCmd::MakePersistent(id));
    }

    // --- Internals ---

    fn leave_index(&mut self, group: &str, id: NodeId) {
        if let Some(members) = self.groups.get_mut(group) {
            members.retain(|m| *m != id);
            if members.is_empty() {
                self.groups.remove(group);
            }
        }
    }

    fn apply_pending(&mut self) {
        for cmd in std::mem::take(&mut self.pending) {
            match cmd {
                DeferredCmd::Activate(id) => {
                    if let Some(slot) = self.nodes.get_mut(id) {
                        slot.pending = false;
                        self.shape += 1;
                        self.needs_ready = true;
                    }
                }
                // A queued attach whose target vanished or became invalid
                // is dropped; the spawned node stays a floating node.
                DeferredCmd::Attach { child, parent } => {
                    let _ = self.attach(child, parent);
                }
                DeferredCmd::Despawn(id) => {
                    self.remove(id);
                }
                // Dropped on error, like a stale attach.
                DeferredCmd::MakePersistent(id) => {
                    let _ = self.make_persistent(id);
                }
            }
        }
    }

    /// FIFO. Emits queued by these emits wait for the next round.
    fn run_deferred_emits(&mut self, servers: &mut Servers) {
        let emits = std::mem::take(&mut self.deferred_emits);
        let mut ctx = NodeContext::new(self, servers, NodeId::default(), 0.0);
        for emit in emits {
            emit(&mut ctx);
        }
    }

    /// The tops a pass walks, in order: persistent nodes, then the root.
    fn pass_tops(&self) -> Vec<NodeId> {
        self.persistent.iter().copied().chain(self.root).collect()
    }

    fn ready_pass(&mut self, servers: &mut Servers) {
        let order: Vec<NodeId> = self
            .pass_tops()
            .into_iter()
            .flat_map(|top| self.postorder(top))
            .collect();
        for id in order {
            let due = self.nodes.get(id).is_some_and(|s| !s.ready && !s.pending);
            if !due {
                continue;
            }
            self.nodes[id].ready = true;
            let hook = Some(crate::script::Callback::Ready);
            self.with_node(id, servers, 0.0, hook, |node, ctx| node.ready(ctx));
        }
    }

    fn run_pass(
        &mut self,
        servers: &mut Servers,
        delta: f32,
        hook: Option<crate::script::Callback>,
        mut call: impl FnMut(&mut dyn Node, &mut NodeContext),
    ) {
        let physics = matches!(hook, Some(crate::script::Callback::PhysicsProcess(_)));
        let lists = self.pass_lists();
        let order = if physics {
            Arc::clone(&lists.physics)
        } else {
            Arc::clone(&lists.process)
        };
        // Who runs is settled before the first runs, as a pause or a
        // process mode set during the pass waits for the next one.
        let order: Vec<NodeId> = order
            .iter()
            .copied()
            .filter(|&id| self.processes(id))
            .collect();
        for id in order {
            self.with_node(id, servers, delta, hook, &mut call);
        }
    }

    // --- Pause and time scale (v0.3 U3) ---

    /// Pause or resume: while paused, `process` and `physics_process`
    /// run only the nodes whose [`ProcessMode`] comes out `Always` (and
    /// none under a `Disabled` node, paused or not);
    /// bodies and areas stand still. `ready`, `draw` and scene changes
    /// go on.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Multiply every pass's `dt` by `scale` (0 freezes time, 0.5 is
    /// slow motion); a negative or non-finite scale is taken as 0. The
    /// tree's clock (`time`) follows.
    pub fn set_time_scale(&mut self, scale: f32) {
        self.time_scale = TimeScale(if scale.is_finite() {
            scale.max(0.0)
        } else {
            0.0
        });
    }

    pub fn time_scale(&self) -> f32 {
        self.time_scale.0
    }

    /// Turn every light's shadows off (`false`) or back on (v0.4 L3,
    /// ADR-101): for a game's settings, or a slow machine. A light still
    /// casts them only if its own `shadows` are on. Kept through scene
    /// changes.
    pub fn set_shadows(&mut self, on: bool) {
        self.shadows_off = !on;
    }

    /// Whether lights may cast shadows (`true` unless turned off).
    pub fn shadows(&self) -> bool {
        !self.shadows_off
    }

    /// `id`'s own process mode (`Inherit` unless set).
    pub fn set_process_mode(&mut self, id: NodeId, mode: ProcessMode) {
        if mode == ProcessMode::Inherit {
            self.process_modes.remove(&id);
        } else if self.nodes.contains_key(id) {
            self.process_modes.insert(id, mode);
        }
    }

    pub fn process_mode(&self, id: NodeId) -> ProcessMode {
        self.process_modes.get(&id).copied().unwrap_or_default()
    }

    /// Whether `id` runs while paused: the first mode that is not
    /// `Inherit` on the way up, `Pausable` at the top. Never under a
    /// `Disabled` node.
    pub fn runs_while_paused(&self, id: NodeId) -> bool {
        if self.is_process_disabled(id) {
            return false;
        }
        let mut cur = Some(id);
        while let Some(n) = cur {
            match self.process_mode(n) {
                ProcessMode::Always => return true,
                ProcessMode::Pausable | ProcessMode::Disabled => return false,
                ProcessMode::Inherit => cur = self.parent(n),
            }
        }
        false
    }

    /// `id` or a node above it is `Disabled`: it does not process.
    pub fn is_process_disabled(&self, id: NodeId) -> bool {
        if !self
            .process_modes
            .values()
            .any(|m| *m == ProcessMode::Disabled)
        {
            return false;
        }
        let mut cur = Some(id);
        while let Some(n) = cur {
            if self.process_mode(n) == ProcessMode::Disabled {
                return true;
            }
            cur = self.parent(n);
        }
        false
    }

    /// Whether `id`'s `process` and `physics_process` run this pass: not
    /// disabled, and the tree is not paused or it runs while paused.
    pub fn processes(&self, id: NodeId) -> bool {
        if self.paused {
            self.runs_while_paused(id)
        } else {
            !self.is_process_disabled(id)
        }
    }

    /// Check `id`'s node out of its slot, run `call` with a context, then
    /// the node's script for `hook` (ADR-068), and put it back. A node
    /// removed during its own callback is finalized.
    fn with_node(
        &mut self,
        id: NodeId,
        servers: &mut Servers,
        delta: f32,
        hook: Option<crate::script::Callback>,
        mut call: impl FnMut(&mut dyn Node, &mut NodeContext),
    ) {
        let Some(slot) = self.nodes.get_mut(id) else {
            return;
        };
        if slot.pending {
            return;
        }
        let Some(mut node) = slot.node.take() else {
            return;
        };
        // Its name into the slot's own buffer, kept between callbacks:
        // read only while the node is out.
        let name = slot.out_name.get_or_insert_with(String::new);
        name.clear();
        name.push_str(node.name());
        slot.out_transform = node.transform().copied();
        // The script's instance, made on its first callback. A fresh one
        // gets `ready` first, whatever the callback.
        let (instance, fresh) = match hook {
            Some(_) => self.script_instance(id, servers),
            None => (None, false),
        };
        // Profiling (v0.4 D3): UI nodes' own work, and the script's time
        // by its file.
        let profiling = self.profiler.is_on();
        let ui = profiling && node.is_ui();
        let path = match (profiling, instance) {
            (true, Some(_)) => self.scripts.get(&id).map(|s| s.path.clone()),
            _ => None,
        };
        let mut error = None;
        {
            let mut ctx = NodeContext::new(self, servers, id, delta);
            let start = if ui { ember_core::perf::now() } else { None };
            call(node.as_mut(), &mut ctx);
            if let (Some(start), Some(end)) = (start, start.and(ember_core::perf::now())) {
                ctx.tree().profiler.add_ui(end - start);
            }
            if let (Some(instance), Some(hook), Some(host)) = (instance, hook, ctx.scripts()) {
                let mut run = |cb| {
                    let timed = path.is_some() && ctx.tree().profiler.script_begin();
                    let result = host.call(instance, cb, node.as_mut(), &mut ctx);
                    if let (true, Some(path)) = (timed, &path) {
                        ctx.tree().profiler.script_end(path);
                    }
                    result
                };
                let ready = match (fresh, hook) {
                    (true, crate::script::Callback::Ready) | (false, _) => Ok(()),
                    (true, _) => run(crate::script::Callback::Ready),
                };
                error = ready.and_then(|()| run(hook)).err();
            }
        }
        if let Some(message) = error {
            self.script_failed(id, message);
        }
        match self.nodes.get_mut(id) {
            Some(slot) => {
                slot.node = Some(node);
                slot.out_transform = None;
            }
            None => node.finalize(),
        }
    }

    /// `id`'s live script instance, made now if it has none yet (`true`
    /// then). `None` without a host, a script, or for a failed one.
    fn script_instance(&mut self, id: NodeId, servers: &Servers) -> (Option<u64>, bool) {
        let Some(host) = servers.scripts else {
            return (None, false);
        };
        let Some(script) = self.scripts.get_mut(&id) else {
            return (None, false);
        };
        if script.failed() {
            return (None, false);
        }
        if let Some(instance) = script.instance() {
            return (Some(instance), false);
        }
        match host.instantiate(&script.path, id, &script.overrides) {
            Ok(instance) => {
                script.set_instance(Some(instance));
                (Some(instance), true)
            }
            Err(message) => {
                self.script_failed(id, message);
                (None, false)
            }
        }
    }

    /// `id`'s live script instance, without making one: `None` before
    /// its first callback, without a script, or for a failed one.
    pub(crate) fn live_instance(&self, id: NodeId) -> Option<u64> {
        self.scripts
            .get(&id)
            .filter(|s| !s.failed())
            .and_then(|s| s.instance())
    }

    /// Take `id`'s node out of its slot, outside a pass (a script method
    /// run by a signal). `None` if it is not live or already checked out.
    pub(crate) fn check_out(&mut self, id: NodeId) -> Option<Box<dyn Node>> {
        let slot = self.nodes.get_mut(id)?;
        if slot.pending {
            return None;
        }
        let node = slot.node.take()?;
        // Its name into the slot's own buffer, kept between callbacks:
        // read only while the node is out.
        let name = slot.out_name.get_or_insert_with(String::new);
        name.clear();
        name.push_str(node.name());
        slot.out_transform = node.transform().copied();
        Some(node)
    }

    /// Put back a node [`check_out`](Self::check_out) took; a node
    /// removed meanwhile is finalized.
    pub(crate) fn check_in(&mut self, id: NodeId, mut node: Box<dyn Node>) {
        match self.nodes.get_mut(id) {
            Some(slot) => {
                slot.node = Some(node);
                slot.out_transform = None;
            }
            None => node.finalize(),
        }
    }

    /// Stop `id`'s script and report `message` once.
    pub(crate) fn script_failed(&mut self, id: NodeId, message: String) {
        if let Some(script) = self.scripts.get_mut(&id) {
            script.fail();
        }
        ember_core::log_error!("⚠️  script error: {message}");
        self.script_errors.push(message);
    }

    /// The draws of `id`'s visible subtree, in tree order: `space` maps
    /// the parent's space to the tree's top. A node that
    /// [`draws_with_children`](Node::draws_with_children) is one item.
    /// `canvas` is the layer and whether it is in screen space (a
    /// `CanvasLayer` above, U4).
    fn collect_draws(
        &self,
        id: NodeId,
        space: Affine2,
        base_z: f32,
        canvas: (i32, bool),
        out: &mut Vec<DrawItem>,
    ) {
        let Some(node) = self.get(id) else { return };
        if !node.visible() {
            return;
        }
        // A canvas layer starts over: its own layer, screen space, none
        // of its ancestors' transforms.
        let (space, base_z, (layer, screen)) = match node.canvas_layer() {
            Some(l) => (Affine2::IDENTITY, 0.0, (l, true)),
            None => (space, base_z, canvas),
        };
        let z = base_z + node.z();
        if node.draws_with_children() {
            out.push(DrawItem {
                z,
                layer,
                screen,
                id,
                space,
                kind: DrawKind::Subtree,
            });
            return;
        }
        let own = match node.transform() {
            Some(t) if !t.is_identity() => space * t.to_affine(),
            _ => space,
        };
        out.push(DrawItem {
            z,
            layer,
            screen,
            id,
            space: own,
            kind: DrawKind::Node,
        });
        for child in self.children(id) {
            self.collect_draws(*child, own, z, (layer, screen), out);
        }
        out.push(DrawItem {
            z,
            layer,
            screen,
            id,
            space: own,
            kind: DrawKind::After,
        });
    }

    fn draw_subtree(&self, id: NodeId, z: f32, ctx: &mut DrawContext) {
        let Some(node) = self.get(id) else { return };
        if !node.visible() {
            return;
        }
        // A node with a transform draws itself and its subtree in its
        // own space (ADR-064); others pass their parent's through.
        let pushed = match node.transform() {
            Some(t) if !t.is_identity() => {
                ctx.render().push_transform(t.to_affine());
                true
            }
            _ => false,
        };
        ctx.render().set_z(z);
        set_blend(ctx, node);
        node.draw(ctx);
        let children = self.children(id);
        for child in children {
            let child_z = self.get(*child).map_or(0.0, |c| c.z());
            self.draw_subtree(*child, z + child_z, ctx);
        }
        if !children.is_empty() {
            ctx.render().set_z(z);
        }
        set_blend(ctx, node);
        node.draw_after_children(ctx);
        if pushed {
            ctx.render().pop_transform();
        }
    }

    /// True if `ancestor` is `node` or one of its ancestors.
    fn is_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut cur = Some(node);
        while let Some(id) = cur {
            if id == ancestor {
                return true;
            }
            cur = self.parent(id);
        }
        false
    }

    fn preorder(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        if self.nodes.contains_key(id) {
            let mut stack = vec![id];
            while let Some(n) = stack.pop() {
                out.push(n);
                stack.extend(self.children(n).iter().rev().copied());
            }
        }
        out
    }

    fn postorder(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        if self.nodes.contains_key(id) {
            self.postorder_into(id, &mut out);
        }
        out
    }

    fn postorder_into(&self, id: NodeId, out: &mut Vec<NodeId>) {
        for child in self.children(id) {
            self.postorder_into(*child, out);
        }
        out.push(id);
    }
}

/// One draw of the sorted pass ([`NodeTree::draw`]).
struct DrawItem {
    z: f32,
    /// The canvas layer (0: the world) and whether it is screen space.
    layer: i32,
    screen: bool,
    id: NodeId,
    /// The node's space (or, for `Subtree`, its parent's) from the top.
    space: Affine2,
    kind: DrawKind,
}

/// Draw `node`, through its material when the tree does that (v0.4
/// L2): on a layer laid through the shader, or as a screen effect. A
/// material that cannot draw (none, a broken file, a backend without
/// layers) leaves the plain draw. `space` maps the node's own space to
/// the camera's.
fn draw_shaded(ctx: &mut DrawContext, node: &dyn Node, space: Affine2) {
    use crate::material::Shading;
    let shaded = node
        .material()
        .filter(|m| !matches!(m.shading, Shading::Own) && !m.name.is_empty());
    let Some(m) = shaded else {
        set_blend(ctx, node);
        node.draw(ctx);
        return;
    };
    let mut buf = [[0.0; 4]; ember_servers::shader::MAX_PARAMS];
    let time = ctx.time();
    let Some(material) = m.resolve(time, &mut buf) else {
        set_blend(ctx, node);
        node.draw(ctx);
        return;
    };
    let view = {
        let r = ctx.render();
        r.visible_area().unwrap_or_else(|| r.viewport())
    };
    match m.shading {
        Shading::Screen => {
            set_blend(ctx, node);
            ctx.render().draw_screen_material(view, &material);
        }
        Shading::Layer(local) => {
            let area = match local {
                Some(rect) => screen_box(ctx.render().camera(), space, rect),
                None => view,
            };
            if ctx.render().begin_layer(area) {
                if ctx.render().blend() != ember_servers::BlendMode::Alpha {
                    ctx.render().set_blend(ember_servers::BlendMode::Alpha);
                }
                node.draw(ctx);
                set_blend(ctx, node);
                ctx.render().end_layer(&material);
            } else {
                set_blend(ctx, node);
                node.draw(ctx);
            }
        }
        Shading::Own => unreachable!("filtered above"),
    }
}

/// The screen box around `rect` (a node's own space), through `space`
/// and the camera.
fn screen_box(
    camera: ember_servers::Camera2d,
    space: Affine2,
    rect: ember_core::math::Rect,
) -> ember_core::math::Rect {
    let corners = [
        Vec2::new(rect.x, rect.y),
        Vec2::new(rect.x + rect.w, rect.y),
        Vec2::new(rect.x, rect.y + rect.h),
        Vec2::new(rect.x + rect.w, rect.y + rect.h),
    ]
    .map(|p| camera.world_to_screen(space.transform_point2(p)));
    let (mut lo, mut hi) = (corners[0], corners[0]);
    for c in &corners[1..] {
        lo = lo.min(*c);
        hi = hi.max(*c);
    }
    ember_core::math::Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y)
}

/// Draw `node` the way it blends; nothing is said when it already is so.
fn set_blend(ctx: &mut DrawContext, node: &dyn Node) {
    let blend = node.blend();
    if ctx.render().blend() != blend {
        ctx.render().set_blend(blend);
    }
}

enum DrawKind {
    /// `draw`.
    Node,
    /// `draw_after_children`.
    After,
    /// The whole subtree in tree order (`draws_with_children`).
    Subtree,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Dummy;

    #[test]
    fn attach_rejects_cycles_and_double_parents() {
        let mut t = NodeTree::new();
        let a = t.insert(Dummy::named("a"));
        let b = t.insert(Dummy::named("b"));
        let c = t.insert(Dummy::named("c"));
        t.attach(b, a).unwrap();
        t.attach(c, b).unwrap();
        assert_eq!(
            t.attach(a, c),
            Err(SceneError::Cycle {
                child: a,
                parent: c
            })
        );
        assert_eq!(t.attach(a, a), Err(SceneError::SelfParent(a)));
        assert_eq!(t.attach(c, a), Err(SceneError::AlreadyAttached(c)));
    }

    #[test]
    fn find_resolves_relative_paths() {
        let mut t = NodeTree::new();
        let root = t.insert(Dummy::named("root"));
        let a = t.insert(Dummy::named("a"));
        let b = t.insert(Dummy::named("b"));
        t.attach(a, root).unwrap();
        t.attach(b, root).unwrap();
        assert_eq!(t.find(root, "a"), Some(a));
        assert_eq!(t.find(a, "../b"), Some(b));
        assert_eq!(t.find(a, ".."), Some(root));
        assert_eq!(t.find(a, "."), Some(a));
        assert_eq!(t.find(root, "nope"), None);
    }

    #[test]
    fn reparent_moves_and_keeps_tree_on_error() {
        let mut t = NodeTree::new();
        let a = t.insert(Dummy::named("a"));
        let b = t.insert(Dummy::named("b"));
        let c = t.insert(Dummy::named("c"));
        t.attach(b, a).unwrap();
        t.attach(c, b).unwrap();
        assert!(t.reparent(a, c).is_err());
        assert_eq!(t.children(a), &[b]);
        t.reparent(c, a).unwrap();
        assert_eq!(t.children(a), &[b, c]);
        assert!(t.children(b).is_empty());
    }

    #[test]
    fn remove_takes_the_subtree() {
        let mut t = NodeTree::new();
        let a = t.insert(Dummy::named("a"));
        let b = t.insert(Dummy::named("b"));
        t.attach(b, a).unwrap();
        assert!(t.remove(a).is_some());
        assert!(t.is_empty());
        assert!(t.get(b).is_none());
    }
}
