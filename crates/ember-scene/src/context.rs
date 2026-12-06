//! `NodeContext` and `DrawContext`, plus the `Servers` bundle the tree
//! hands to every callback.

use crate::scene_change::{SceneChange, SceneLibrary};
use crate::signal::ScopedConnection;
use crate::{Node, NodeId, NodeTree, SceneError, Signal};
use ember_core::math::Rect;
use ember_input::Input;
use ember_servers::{AudioServer, Camera2d, PhysicsServer, RenderingServer};
use glam::Vec2;

/// The backends a frame runs against. Borrowed from the `MainLoop`.
pub struct Servers<'a> {
    pub rendering: &'a mut dyn RenderingServer,
    pub audio: &'a mut dyn AudioServer,
    pub physics: &'a mut dyn PhysicsServer,
    pub input: &'a Input,
}

/// Everything a node may touch during `ready`, `process` and
/// `physics_process`. A reborrow of the loop's state; never stored.
///
/// While a node's callback runs, the node itself is checked out of the
/// tree: `ctx.tree().get(ctx.current_id())` is `None`.
pub struct NodeContext<'a> {
    tree: &'a mut NodeTree,
    rendering: &'a mut dyn RenderingServer,
    audio: &'a mut dyn AudioServer,
    physics: &'a mut dyn PhysicsServer,
    input: &'a Input,
    current: NodeId,
    delta: f32,
}

impl<'a> NodeContext<'a> {
    pub(crate) fn new(
        tree: &'a mut NodeTree,
        servers: &'a mut Servers<'_>,
        current: NodeId,
        delta: f32,
    ) -> Self {
        Self {
            tree,
            rendering: &mut *servers.rendering,
            audio: &mut *servers.audio,
            physics: &mut *servers.physics,
            input: servers.input,
            current,
            delta,
        }
    }

    // --- Identity ---

    pub fn current_id(&self) -> NodeId {
        self.current
    }

    pub fn parent_id(&self) -> Option<NodeId> {
        self.tree.parent(self.current)
    }

    /// `dt` for `process`, the fixed step for `physics_process`, `0.0`
    /// for `ready`.
    pub fn delta(&self) -> f32 {
        self.delta
    }

    // --- Frame snapshot (ADR-050) ---

    /// Seconds since the tree started: the sum of every `process` `dt`,
    /// this frame's included (`NodeTree::time`). The same value in
    /// `process`, `physics_process` and `draw` of one frame.
    pub fn time(&self) -> f64 {
        self.tree.time()
    }

    /// Completed `process` passes (`NodeTree::frame`).
    pub fn frame(&self) -> u64 {
        self.tree.frame()
    }

    /// The viewport of the frame being drawn, or of the last one drawn
    /// while `process` runs: with a virtual resolution, its canvas
    /// (ADR-041); else what the runner passed to `begin_frame`.
    pub fn viewport(&self) -> Rect {
        self.rendering.viewport()
    }

    /// The renderer's camera as it is now (ADR-040): the last one set,
    /// by `ctx.render().set_camera` in this pass or by the last draw.
    pub fn camera(&self) -> Camera2d {
        self.rendering.camera()
    }

    /// The pointer in screen (viewport) coordinates: the mouse, or the
    /// first touch when one is down. With a virtual resolution these are
    /// canvas coordinates already (ADR-041).
    pub fn pointer(&self) -> Vec2 {
        self.input
            .touch_points
            .first()
            .map_or(self.input.mouse_pos, |t| t.position)
    }

    /// [`pointer`](Self::pointer) in world space, through
    /// [`camera`](Self::camera). A game with a world camera sets it
    /// (`ctx.render().set_camera`) before reading this, so hit tests
    /// and drawing agree on the same transform.
    pub fn pointer_world(&self) -> Vec2 {
        self.camera().screen_to_world(self.pointer())
    }

    // --- Servers ---

    pub fn render(&mut self) -> &mut dyn RenderingServer {
        &mut *self.rendering
    }

    pub fn audio(&mut self) -> &mut dyn AudioServer {
        &mut *self.audio
    }

    pub fn physics(&mut self) -> &mut dyn PhysicsServer {
        &mut *self.physics
    }

    pub fn input(&self) -> &Input {
        self.input
    }

    // --- Tree ---

    pub fn tree(&mut self) -> &mut NodeTree {
        self.tree
    }

    /// The tree and the renderer at once, for passes that walk the tree
    /// and measure text in the same loop (`ember_ui` layout). Separate
    /// `tree()` / `render()` calls cannot be held together.
    pub fn tree_and_render(&mut self) -> (&mut NodeTree, &mut dyn RenderingServer) {
        (self.tree, &mut *self.rendering)
    }

    /// Resolve `path` relative to the current node (see `NodeTree::find`).
    pub fn find(&self, path: &str) -> Option<NodeId> {
        self.tree.find(self.current, path)
    }

    // --- Typed queries and groups (ADR-051) ---

    /// The first node of type `T` in the whole tree, from the root in
    /// `NodeTree::descendants` order (the root itself included). The
    /// current node is checked out, so it is never found. For a subtree,
    /// use `ctx.tree().find_by_class::<T>(id)`.
    pub fn find_by_class<T: Node>(&self) -> Option<NodeId> {
        let root = self.tree.root()?;
        if self.tree.get_as::<T>(root).is_some() {
            return Some(root);
        }
        self.tree.find_by_class::<T>(root)
    }

    /// Every node of type `T` in the whole tree, in the order of
    /// [`find_by_class`](Self::find_by_class).
    pub fn find_all_by_class<T: Node>(&self) -> Vec<NodeId> {
        let Some(root) = self.tree.root() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        if self.tree.get_as::<T>(root).is_some() {
            all.push(root);
        }
        all.extend(self.tree.find_all_by_class::<T>(root));
        all
    }

    /// The current node's children of type `T`, in child order.
    pub fn children_of<T: Node>(&self) -> impl Iterator<Item = (NodeId, &T)> + '_ {
        self.tree.children_of::<T>(self.current)
    }

    /// Put the current node in `group` (`NodeTree::add_to_group`).
    pub fn add_to_group(&mut self, group: &str) -> bool {
        self.tree.add_to_group(self.current, group)
    }

    /// Take the current node out of `group`.
    pub fn remove_from_group(&mut self, group: &str) -> bool {
        self.tree.remove_from_group(self.current, group)
    }

    /// True if the current node is in `group`.
    pub fn is_in_group(&self, group: &str) -> bool {
        self.tree.is_in_group(self.current, group)
    }

    /// The live members of `group`, in join order (`NodeTree::nodes_in_group`).
    pub fn nodes_in_group(&self, group: &str) -> Vec<NodeId> {
        self.tree.nodes_in_group(group)
    }

    // --- Persistent nodes (ADR-059) ---

    /// The persistent node named `name`, as a `T` (`NodeTree::persistent`).
    /// `None` if there is none, it is not a `T`, or it is the current node.
    pub fn persistent<T: Node>(&self, name: &str) -> Option<&T> {
        self.tree.persistent::<T>(name)
    }

    /// Mutable [`persistent`](Self::persistent).
    pub fn persistent_mut<T: Node>(&mut self, name: &str) -> Option<&mut T> {
        self.tree.persistent_mut::<T>(name)
    }

    /// Make `id` persistent at flush time (`NodeTree::make_persistent`),
    /// so it works on a node just spawned or on the current node. A
    /// request that fails there (a duplicate name, the root) is dropped.
    pub fn make_persistent(&mut self, id: NodeId) {
        self.tree.make_persistent_deferred(id);
    }

    /// End the game after the current frame.
    pub fn quit(&mut self) {
        self.tree.request_quit();
    }

    // --- Signals ---

    /// Call every `T` handler now, in connection order. Inside a handler
    /// `current_id()` is the handler's target. Handlers may emit again;
    /// the inner dispatch finishes first. A target that is not live is
    /// skipped (and, if gone for good, disconnected).
    pub fn emit<T: Signal>(&mut self, payload: T) {
        let listeners = self.tree.signals_mut().snapshot::<T>();
        let mut stale = Vec::new();
        let outer = self.current;
        for (id, target, handler) in listeners {
            if !self.tree.contains(target) {
                if !self.tree.is_allocated(target) {
                    stale.push(id);
                }
                continue;
            }
            if !self.tree.signals().is_connected(id) {
                continue;
            }
            self.current = target;
            (**handler)(self, &payload);
        }
        self.current = outer;
        self.tree.signals_mut().disconnect_ids(&stale);
    }

    /// Queue an emit for the end of the pass (FIFO). Use it where an
    /// immediate emit could recurse.
    pub fn emit_deferred<T: Signal>(&mut self, payload: T) {
        self.tree.queue_emit(Box::new(move |ctx| ctx.emit(payload)));
    }

    pub fn connect<T: Signal>(
        &mut self,
        target: NodeId,
        handler: impl Fn(&mut NodeContext<'_>, &T) + Send + Sync + 'static,
    ) {
        self.tree.connect(target, handler);
    }

    pub fn connect_scoped<T: Signal>(
        &mut self,
        target: NodeId,
        handler: impl Fn(&mut NodeContext<'_>, &T) + Send + Sync + 'static,
    ) -> ScopedConnection {
        self.tree.connect_scoped(target, handler)
    }

    pub fn disconnect<T: Signal>(&mut self, target: NodeId) {
        self.tree.disconnect::<T>(target);
    }

    // --- Deferred structure changes ---

    /// Queue `node` for insertion. The id is valid immediately, but the
    /// node is only visible to the tree after the current pass flushes.
    pub fn spawn(&mut self, node: impl Node) -> NodeId {
        self.tree.spawn(Box::new(node), None)
    }

    /// Like `spawn`, attached under `parent` at flush time.
    pub fn spawn_child(&mut self, parent: NodeId, node: impl Node) -> NodeId {
        self.tree.spawn(Box::new(node), Some(parent))
    }

    /// Queue `id` and its descendants for removal at flush time.
    pub fn despawn(&mut self, id: NodeId) {
        self.tree.despawn(id);
    }

    // --- Scene change (ADR-054) ---

    /// Replace the whole scene at the end of this frame's `process`
    /// (`NodeTree::change_scene`): a `PackedScene`, an `.escene` path,
    /// or a [`SceneChange::build`]. The last request in a frame wins.
    pub fn change_scene(&mut self, change: impl Into<SceneChange>) {
        self.tree.change_scene(change);
    }

    /// [`change_scene`](Self::change_scene) with a builder: it gets the
    /// tree and the loop's [`SceneLibrary`], and returns the new root,
    /// floating.
    pub fn change_scene_with(
        &mut self,
        build: impl for<'l> FnOnce(&mut NodeTree, &SceneLibrary<'l>) -> Result<NodeId, SceneError>
        + Send
        + Sync
        + 'static,
    ) {
        self.tree.change_scene(SceneChange::build(build));
    }
}

/// Read-only rendering access for `Node::draw`. There is no tree here by
/// construction.
pub struct DrawContext<'a> {
    rendering: &'a mut dyn RenderingServer,
    time: f64,
}

impl<'a> DrawContext<'a> {
    pub fn new(rendering: &'a mut dyn RenderingServer) -> Self {
        Self {
            rendering,
            time: 0.0,
        }
    }

    /// Seconds since the tree started, as `NodeContext::time` (ADR-050).
    /// `NodeTree::draw` sets it; `0.0` on a context drawn outside a tree.
    pub fn time(&self) -> f64 {
        self.time
    }

    pub(crate) fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    pub fn render(&mut self) -> &mut dyn RenderingServer {
        &mut *self.rendering
    }

    pub fn viewport(&self) -> Rect {
        self.rendering.viewport()
    }

    /// The renderer's camera (ADR-040).
    pub fn camera(&self) -> Camera2d {
        self.rendering.camera()
    }

    pub fn current_z(&self) -> f32 {
        self.rendering.current_z()
    }

    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        self.camera().world_to_screen(world)
    }

    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        self.camera().screen_to_world(screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_servers::MockRenderer;

    #[test]
    fn world_screen_round_trip_through_camera() {
        let mut r = MockRenderer::new();
        r.set_camera(Camera2d::at(Vec2::new(10.0, 20.0)).with_zoom(2.0));
        let ctx = DrawContext::new(&mut r);
        let w = Vec2::new(15.0, 25.0);
        assert_eq!(ctx.world_to_screen(w), Vec2::new(10.0, 10.0));
        assert_eq!(ctx.screen_to_world(ctx.world_to_screen(w)), w);
    }
}
