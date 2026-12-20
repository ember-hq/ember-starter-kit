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

/// What a property that many nodes share does (`position`, `z`,
/// `material`…), for a node that does not say it itself; `""` for any
/// other key.
pub fn common_property_doc(key: &str) -> &'static str {
    match key {
        "position" => "Where the node is, in pixels from its parent's origin.",
        "rotation" => "How far the node is turned, in radians. Positive turns clockwise.",
        "scale" => "How big the node is drawn on each axis: 1 is its own size, -1 flips it.",
        "z" => {
            "Draw order: higher draws on top. It adds to the parent's z; \
             nodes with the same z draw in tree order."
        }
        "visible" => "Off hides the node and its children. They still run.",
        "material" => {
            "The shader it is drawn through: a built-in (outline, flash, dissolve, \
             water, crt) or a project .eshader file. Empty: none."
        }
        "material_params" => {
            "The values the scene gives the shader's parameters. The others keep \
             the shader's defaults."
        }
        "blend" => {
            "How it mixes with what is under it: Alpha lays it over, Add makes it \
             glow, Multiply darkens, Screen lightens softly."
        }
        "collision_layer" => {
            "The layers it is on, as bits: 1 is layer 1, 2 is layer 2, 4 is layer 3, \
             and they add up. Others find it there."
        }
        "collision_mask" => {
            "The layers it looks at, as bits: 1 is layer 1, 2 is layer 2, 4 is layer 3, \
             and they add up. It meets what is there."
        }
        "casts_shadow" => {
            "On: it stops the light of a Light2D whose shadows are on, and leaves a \
             shadow behind it."
        }
        _ => "",
    }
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

    /// What `key` does, in a sentence or two for the person editing the
    /// scene: the inspector's tooltip and `ember-editor classes` show it.
    /// `#[derive(Node)]` takes the first paragraph of the field's `///`
    /// comment. The default, and a field without a comment, use
    /// [`common_property_doc`]; `""` when nothing is known.
    fn property_doc(&self, key: &str) -> &'static str {
        common_property_doc(key)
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

    /// `true` for UI: controls and `UiRoot` (ember-ui says so). The
    /// profiler counts their `process` and `draw` as UI (v0.4 D3).
    fn is_ui(&self) -> bool {
        false
    }

    /// `Some(layer)` for a node that starts a screen-space layer
    /// ([`CanvasLayer`](crate::CanvasLayer), v0.3 U4): its subtree draws
    /// on that layer, in screen space, without its ancestors'
    /// transforms. Layers sort before `z`; the world is layer 0.
    fn canvas_layer(&self) -> Option<i32> {
        None
    }

    /// How `draw` is laid over what is there (v0.4 L1).
    fn blend(&self) -> ember_servers::BlendMode {
        ember_servers::BlendMode::Alpha
    }

    /// The node's material (v0.4 L2): the shader it is drawn through,
    /// and how. `None`: a node that takes none.
    fn material(&self) -> Option<crate::material::MaterialRef<'_>> {
        None
    }

    /// Its `material_params`, to set one by name (Luau's
    /// `set_material_param`). `None` for a node without a material.
    fn material_params_mut(&mut self) -> Option<&mut crate::material::MaterialParams> {
        None
    }

    /// `Some(colour)` for a node that darkens everything drawn before it
    /// ([`Darkness2D`](crate::Darkness2D), v0.4 L3).
    fn darkness(&self) -> Option<ember_core::Color> {
        None
    }

    /// The light this node casts in that dark, in world space; `space`
    /// maps the node's own to it ([`Light2D`](crate::Light2D)).
    fn light(&self, _space: glam::Affine2) -> Option<ember_servers::Light> {
        None
    }

    /// `true` for a node that stops the light of a `Light2D` whose
    /// `shadows` are on (v0.4 L3, ADR-101): a `TileMap`'s colliding
    /// tiles, a `Shape2D` or a `CollisionShape2D` with `casts_shadow`,
    /// an `Occluder2D` (ADR-105).
    fn casts_shadow(&self) -> bool {
        false
    }

    /// The outlines (or edges) it stops `light` with, in world
    /// space, that may reach into its [`bounds`](ember_servers::Light::bounds);
    /// `space` maps the node's own to the world. Only asked of a node
    /// that [`casts_shadow`](Self::casts_shadow).
    fn occluders(
        &self,
        _space: glam::Affine2,
        _light: &ember_servers::Light,
        _out: &mut ember_servers::Outlines,
    ) {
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

    /// Whether [`process`](Self::process) does anything. A node that
    /// says `false` is passed over by the `process` pass, which then
    /// costs nothing for it (its script, if it has one, still runs).
    /// Read when the node joins the tree's pass list: the answer must
    /// not change while the node is in the tree. `true` unless a type
    /// knows better (v0.5: a big UI is thousands of nodes that never
    /// process).
    fn wants_process(&self) -> bool {
        true
    }

    /// As [`wants_process`](Self::wants_process), for
    /// [`physics_process`](Self::physics_process).
    fn wants_physics_process(&self) -> bool {
        true
    }

    // --- Lifecycle: all defaulted ---

    fn ready(&mut self, _ctx: &mut NodeContext) {}
    fn process(&mut self, _dt: f32, _ctx: &mut NodeContext) {}
    fn physics_process(&mut self, _fixed_dt: f32, _ctx: &mut NodeContext) {}
    /// A script set one of this node's properties during the pass
    /// (`node.texture = ...`): catch up now, so the frame drawn next
    /// shows it, rather than at this node's next `process`.
    fn catch_up(&mut self, _ctx: &mut NodeContext) {}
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
