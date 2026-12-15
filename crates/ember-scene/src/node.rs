//! The `Node` trait. Every scene entity implements this.

use crate::{DrawContext, NodeContext};
use ember_core::Object;
use ember_core::Variant;
use ember_core::math::{Rect, Transform2D};

slotmap::new_key_type! {
    /// Generational handle to a node in a `NodeTree`. `Copy`, hashable,
    /// and stale-safe: after the node is removed, `tree.get(id)` is
    /// `None`. `NodeId::default()` is the null id; it is never issued.
    pub struct NodeId;
}

impl NodeId {
    pub fn is_null(self) -> bool {
        self == Self::default()
    }
}

/// The half of a node that `#[derive(Node)]` writes: the instance name
/// and the `#[export]` properties. Split from [`Node`] so the user writes
/// the lifecycle in their own `impl Node` block (ADR-030, ADR-037).
///
/// Hand-written nodes implement `name` / `set_name` and, if they load
/// from or save to `.escene` files, the three property methods.
/// What an editor may know about a property beyond its value (ADR-049).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PropertyHint {
    /// Edit by the value's kind.
    #[default]
    None,
    /// One of these names, carried as `Variant::String`
    /// (`#[export(enum = "A,B,C")]`).
    Enum(&'static [&'static str]),
}

pub trait NodeName {
    /// The instance's name, used by `NodeTree::find` and `.escene`
    /// serialization.
    fn name(&self) -> &str;

    /// Set the instance's name. Called by `NodeTree::attach` and by the
    /// scene loader.
    fn set_name(&mut self, name: String);

    /// Exported property names, in declaration order. The scene writer
    /// saves exactly these; an editor lists them.
    fn property_list(&self) -> &'static [&'static str] {
        &[]
    }

    /// The current value of an exported property; `None` for an unknown
    /// key.
    fn get_property(&self, _key: &str) -> Option<Variant> {
        None
    }

    /// Set an exported property, e.g. from a scene file. Returns `false`
    /// for an unknown key or a wrongly typed value (ADR-025).
    fn set_property(&mut self, _key: &str, _value: &Variant) -> bool {
        false
    }

    /// How an editor should offer `key` (`#[export(enum)]`, ADR-049).
    fn property_hint(&self, _key: &str) -> PropertyHint {
        PropertyHint::None
    }

    /// The node's place relative to its parent (ADR-064); `None` for a
    /// node without one, whose children use its parent's space. Written
    /// by `#[derive(Node)]` for a `#[transform]` field.
    fn transform(&self) -> Option<&Transform2D> {
        None
    }

    fn transform_mut(&mut self) -> Option<&mut Transform2D> {
        None
    }
}

/// Lifecycle of a scene entity (properties live on [`NodeName`]). Every
/// method has a default,
/// so a node without behaviour is `impl Node for T {}`.
///
/// ```ignore
/// #[derive(Node)]                  // Object + NodeName (+ properties)
/// #[class_name = "Player"]
/// struct Player { name: String, #[export] speed: f32 }
///
/// impl Node for Player {           // only what the node does
///     fn process(&mut self, dt: f32, ctx: &mut NodeContext) { /* … */ }
/// }
/// ```
pub trait Node: Object + NodeName {
    /// Draw layer (v0.3 U3): the tree draws every visible node in
    /// order of `z`, lowest first, whatever its place in the tree; nodes
    /// of one `z` keep tree order (parents before children). It counts
    /// from the parent's: the children of a node at -9 draw at -9 unless
    /// they say otherwise ([`NodeTree::global_z`](crate::NodeTree::global_z)
    /// is the sum). A canvas layer starts again at 0. The sum is also
    /// forwarded to `RenderingServer::set_z` before `draw`.
    fn z(&self) -> f32 {
        0.0
    }

    /// `true` when `draw` and `draw_after_children` bracket the subtree
    /// (a clip, screen space: UI controls): then the subtree is drawn as
    /// one unit at this node's `z`, in tree order, and its nodes' own `z`
    /// do not move them out of it. Default `false`.
    fn draws_with_children(&self) -> bool {
        false
    }

    /// `Some(layer)` for a node that starts a screen-space layer
    /// ([`CanvasLayer`](crate::CanvasLayer), v0.3 U4): its subtree draws
    /// on that layer, in screen space, without its ancestors'
    /// transforms. Layers sort before `z`; the world is layer 0.
    fn canvas_layer(&self) -> Option<i32> {
        None
    }

    /// `false` hides this node and its whole subtree from `draw`;
    /// `process` still runs.
    fn visible(&self) -> bool {
        true
    }

    /// The area the node draws in its own space (before its transform),
    /// if it knows it: what the editor picks and outlines. `None`: the
    /// editor falls back to an exported `size`, or a small marker.
    fn local_bounds(&self) -> Option<Rect> {
        None
    }

    // --- Lifecycle: all defaulted ---

    fn ready(&mut self, _ctx: &mut NodeContext) {}
    fn process(&mut self, _dt: f32, _ctx: &mut NodeContext) {}
    fn physics_process(&mut self, _fixed_dt: f32, _ctx: &mut NodeContext) {}
    fn draw(&self, _ctx: &mut DrawContext) {}
    /// Runs after this node's children have drawn (and only when `draw`
    /// ran, i.e. the node is visible). The server's z is reset to `z()`
    /// first. Use it to close what `draw` opened for the subtree, such as
    /// a clip rect (then also return `true` from
    /// [`draws_with_children`](Self::draws_with_children)), or to draw on
    /// top of the children (ADR-035). Without `draws_with_children`, it
    /// runs at this node's `z`, after every node of its subtree at that
    /// `z`.
    fn draw_after_children(&self, _ctx: &mut DrawContext) {}
    fn finalize(&mut self) {}
}
