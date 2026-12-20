//! Physics nodes (ADR-070, round N2): collision shapes, areas that
//! report what enters them, and static bodies, on the loop's
//! `PhysicsServer`.
//!
//! - A [`CollisionShape2D`] gives its **parent** a shape: a rectangle or
//!   a circle centred on the shape node's origin. A shape whose parent
//!   is not a collision object is ignored (one warning).
//! - A body's shapes ([`StaticBody2D`], [`KinematicBody2D`]) are registered with the
//!   `PhysicsServer`, at their global place, on the body's
//!   `collision_layer`. The tree keeps them in step before and after
//!   each `physics_process` pass (`NodeTree::physics_process`).
//! - An [`Area2D`] is not registered: after the pass it asks the server
//!   what its shapes overlap, on its `collision_mask`, and emits
//!   [`BodyEntered`] / [`BodyExited`] for the bodies that came or went
//!   (a body that leaves the tree counts as gone).
//!
//! Shapes stay axis-aligned: a rotated shape keeps its unrotated box.
//! Scale scales them (a circle by its larger axis).

use crate::{Node, NodeId};
use ember_core::math::{Rect, Transform2D};
use ember_core::{Variant, VariantValue};
use ember_macros::Node;
use ember_servers::physics::Shape;
use glam::{Affine2, Vec2};

/// Emitted when a body's shape starts overlapping one of `area`'s
/// shapes. `area` and `body` are node ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyEntered {
    pub area: NodeId,
    pub body: NodeId,
}

/// Emitted when a body that was in `area` no longer overlaps it, or
/// left the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyExited {
    pub area: NodeId,
    pub body: NodeId,
}

/// A node that collision shapes attach to: it sits on the layers in
/// `collision_layer` and looks at the layers in `collision_mask` (bit
/// `n` is layer `n + 1`).
pub trait CollisionObject2D: Node {
    fn collision_layer(&self) -> u32;
    fn collision_mask(&self) -> u32;
    fn set_collision_layer(&mut self, layer: u32);
    fn set_collision_mask(&mut self, mask: u32);
}

macro_rules! collision_object {
    ($t:ty) => {
        impl CollisionObject2D for $t {
            fn collision_layer(&self) -> u32 {
                self.collision_layer
            }
            fn collision_mask(&self) -> u32 {
                self.collision_mask
            }
            fn set_collision_layer(&mut self, layer: u32) {
                self.collision_layer = layer;
            }
            fn set_collision_mask(&mut self, mask: u32) {
                self.collision_mask = mask;
            }
        }
    };
}

/// The shape a [`CollisionShape2D`] gives its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollisionShapeKind {
    #[default]
    Rect,
    Circle,
}

impl CollisionShapeKind {
    pub const NAMES: [&'static str; 2] = ["Rect", "Circle"];
}

impl VariantValue for CollisionShapeKind {
    fn to_variant(&self) -> Variant {
        Variant::String(Self::NAMES[*self as usize].into())
    }

    fn from_variant(v: &Variant) -> Option<Self> {
        match v.as_str()? {
            "Rect" => Some(Self::Rect),
            "Circle" => Some(Self::Circle),
            _ => None,
        }
    }
}

/// A rectangle (`size`) or circle (`radius`) centred on the node's
/// origin, given to its parent [`Area2D`] or body. `disabled` takes it
/// out of every test. Draws nothing in the game; the editor outlines it.
/// With `casts_shadow`, it stops the light of a `Light2D` whose `shadows`
/// are on (v0.4 L3), as it stops bodies: scaled, never rotated, and
/// whether `disabled` or not.
#[derive(Node, Debug, Clone)]
#[class_name = "CollisionShape2D"]
pub struct CollisionShape2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    /// Rect uses size, Circle uses radius. It gives its parent area or body
    /// this shape.
    #[export(enum = "Rect,Circle")]
    pub shape: CollisionShapeKind,
    /// The rectangle's width and height, in pixels, centred on the node.
    #[export]
    pub size: Vec2,
    /// The circle's radius, in pixels.
    #[export]
    pub radius: f32,
    /// On: the shape takes no part in collisions or areas.
    #[export]
    pub disabled: bool,
    #[export]
    pub casts_shadow: bool,
}

impl Default for CollisionShape2D {
    fn default() -> Self {
        Self {
            name: "CollisionShape2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            shape: CollisionShapeKind::Rect,
            size: Vec2::splat(32.0),
            radius: 16.0,
            disabled: false,
            casts_shadow: false,
        }
    }
}

impl CollisionShape2D {
    /// A `size` rectangle.
    pub fn rect(size: Vec2) -> Self {
        Self {
            shape: CollisionShapeKind::Rect,
            size,
            ..Self::default()
        }
    }

    /// A circle of `radius`.
    pub fn circle(radius: f32) -> Self {
        Self {
            shape: CollisionShapeKind::Circle,
            radius,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// The shape in world space under `global` (the node's global
    /// transform), and its centre: scaled, never rotated.
    pub fn world_shape(&self, global: Affine2) -> (Shape, Vec2) {
        let scale = Vec2::new(
            global.matrix2.x_axis.length(),
            global.matrix2.y_axis.length(),
        );
        let shape = match self.shape {
            CollisionShapeKind::Rect => Shape::Aabb {
                half_size: (self.size * scale / 2.0).abs(),
            },
            CollisionShapeKind::Circle => Shape::Circle {
                radius: self.radius.abs() * scale.max_element(),
            },
        };
        (shape, global.translation)
    }
}

impl Node for CollisionShape2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    fn casts_shadow(&self) -> bool {
        self.casts_shadow
    }

    fn occluders(
        &self,
        space: Affine2,
        light: &ember_servers::Light,
        out: &mut ember_servers::Outlines,
    ) {
        let area = light.bounds();
        let at = Affine2::from_translation(space.translation);
        match self.world_shape(space).0 {
            Shape::Aabb { half_size } => {
                let rect = Rect::new(
                    -half_size.x,
                    -half_size.y,
                    half_size.x * 2.0,
                    half_size.y * 2.0,
                );
                super::light::rect_occluder(at, rect, area, out);
            }
            Shape::Circle { radius } => {
                super::light::round_occluder(
                    at,
                    radius,
                    super::light::CIRCLE_SIDES,
                    0.0,
                    area,
                    out,
                );
            }
        }
    }

    fn local_bounds(&self) -> Option<Rect> {
        Some(match self.shape {
            CollisionShapeKind::Rect => Rect::new(
                -self.size.x / 2.0,
                -self.size.y / 2.0,
                self.size.x,
                self.size.y,
            ),
            CollisionShapeKind::Circle => {
                let r = self.radius;
                Rect::new(-r, -r, 2.0 * r, 2.0 * r)
            }
        })
    }
}

/// A region that reports the bodies in it: [`BodyEntered`] when one
/// starts overlapping its shapes, [`BodyExited`] when it stops. It sees
/// bodies on the layers in `collision_mask`; turning `monitoring` off
/// lets every body out. Bodies pass through it.
#[derive(Node, Debug, Clone)]
#[class_name = "Area2D"]
pub struct Area2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    #[export]
    pub collision_layer: u32,
    #[export]
    pub collision_mask: u32,
    /// On: it reports bodies coming in and going out. Off: every body counts as
    /// gone.
    #[export]
    pub monitoring: bool,
    overlapping: Vec<NodeId>,
}

impl Default for Area2D {
    fn default() -> Self {
        Self {
            name: "Area2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            collision_layer: 1,
            collision_mask: 1,
            monitoring: true,
            overlapping: Vec::new(),
        }
    }
}

impl Area2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Builder: look at the layers in `mask`.
    pub fn with_mask(mut self, mask: u32) -> Self {
        self.collision_mask = mask;
        self
    }

    /// The bodies in the area after the last physics step, sorted.
    pub fn overlapping_bodies(&self) -> &[NodeId] {
        &self.overlapping
    }

    pub fn overlaps_body(&self, body: NodeId) -> bool {
        self.overlapping.binary_search(&body).is_ok()
    }

    pub(crate) fn set_overlapping(&mut self, bodies: Vec<NodeId>) {
        self.overlapping = bodies;
    }
}

impl Node for Area2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }
}
collision_object!(Area2D);

/// A body that does not move by itself: walls, floors, crates. Its
/// shapes are registered with the `PhysicsServer` on `collision_layer`,
/// so areas, raycasts and (in N2 session 2) moving bodies meet it.
/// Moving it (its transform) moves its shapes at the next step.
#[derive(Node, Debug, Clone)]
#[class_name = "StaticBody2D"]
pub struct StaticBody2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    #[export]
    pub collision_layer: u32,
    #[export]
    pub collision_mask: u32,
}

impl Default for StaticBody2D {
    fn default() -> Self {
        Self {
            name: "StaticBody2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            collision_layer: 1,
            collision_mask: 0,
        }
    }
}

impl StaticBody2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Builder: sit on the layers in `layer`.
    pub fn on_layer(mut self, layer: u32) -> Self {
        self.collision_layer = layer;
        self
    }
}

impl Node for StaticBody2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }
}
collision_object!(StaticBody2D);

/// One surface a [`KinematicBody2D`] met in its last `move_and_slide`:
/// the body or tile map it hit (`NodeId::default()` for a shape the game
/// registered itself), and the surface normal, pointing out of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideCollision {
    pub collider: NodeId,
    pub normal: Vec2,
}

/// A body moved by code: set `velocity`, then call
/// [`Self::move_and_slide`] from its own callback, or
/// `NodeContext::move_and_slide(body)` from another node, once per
/// physics step. It moves by `velocity × dt`, stops against the bodies
/// and solid tiles on the layers in `collision_mask`, and slides along
/// them: the part of `velocity` going into a surface is removed.
///
/// Surfaces are told apart against `up_direction` (`-Y`, up the
/// screen): a surface whose normal is within `floor_max_angle` degrees
/// of up is a floor ([`Self::is_on_floor`]), within that of down a
/// ceiling, anything else a wall. A body only touching a floor is not on
/// it: apply gravity so it presses down each step, as in Godot.
///
/// Its own shapes are registered on `collision_layer`, so areas and
/// other bodies meet it. It pushes nothing: only itself moves.
#[derive(Node, Debug, Clone)]
#[class_name = "KinematicBody2D"]
pub struct KinematicBody2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    #[export]
    pub collision_layer: u32,
    #[export]
    pub collision_mask: u32,
    /// How it moves, in pixels a second. Call move_and_slide each physics step
    /// to move by it.
    #[export]
    pub velocity: Vec2,
    /// Which way is up, to tell floors from walls and ceilings. (0, -1) is up
    /// the screen.
    #[export]
    pub up_direction: Vec2,
    /// How steep a slope can be and still count as a floor, in degrees from up.
    #[export]
    pub floor_max_angle: f32,
    /// How many surfaces it may slide along in one move. 4 is plenty.
    #[export]
    pub max_slides: u32,
    pub(crate) on_floor: bool,
    pub(crate) on_wall: bool,
    pub(crate) on_ceiling: bool,
    pub(crate) floor_normal: Vec2,
    pub(crate) collisions: Vec<SlideCollision>,
}

impl Default for KinematicBody2D {
    fn default() -> Self {
        Self {
            name: "KinematicBody2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            collision_layer: 1,
            collision_mask: 1,
            velocity: Vec2::ZERO,
            up_direction: Vec2::NEG_Y,
            floor_max_angle: 45.0,
            max_slides: 4,
            on_floor: false,
            on_wall: false,
            on_ceiling: false,
            floor_normal: Vec2::ZERO,
            collisions: Vec::new(),
        }
    }
}

impl KinematicBody2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Move by `velocity × dt` (the step's `dt`) and slide; `true` if it
    /// hit anything. Call it from this body's own callback (a script
    /// attached to it); from another node use
    /// `NodeContext::move_and_slide`.
    pub fn move_and_slide(&mut self, ctx: &mut crate::NodeContext) -> bool {
        let id = ctx.current_id();
        ctx.slide_body(id, self)
    }

    /// On a floor after the last `move_and_slide`.
    pub fn is_on_floor(&self) -> bool {
        self.on_floor
    }

    pub fn is_on_wall(&self) -> bool {
        self.on_wall
    }

    pub fn is_on_ceiling(&self) -> bool {
        self.on_ceiling
    }

    /// The floor's normal while [`Self::is_on_floor`], else zero.
    pub fn floor_normal(&self) -> Vec2 {
        self.floor_normal
    }

    /// The surfaces met in the last `move_and_slide`, in order.
    pub fn slide_collisions(&self) -> &[SlideCollision] {
        &self.collisions
    }
}

impl Node for KinematicBody2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }
}
collision_object!(KinematicBody2D);

/// What a shape's parent is to the physics step.
pub(crate) enum ShapeOwner {
    /// Registered with the server on `layer`.
    Body { layer: u32 },
    /// Queries the server on `mask` (when `monitoring`).
    Area,
}

/// `node` as a shape owner, if it is a collision object.
pub(crate) fn shape_owner(node: &dyn Node) -> Option<ShapeOwner> {
    let any = node.as_any();
    if let Some(body) = any.downcast_ref::<StaticBody2D>() {
        return Some(ShapeOwner::Body {
            layer: body.collision_layer,
        });
    }
    if let Some(body) = any.downcast_ref::<KinematicBody2D>() {
        return Some(ShapeOwner::Body {
            layer: body.collision_layer,
        });
    }
    if any.is::<Area2D>() {
        return Some(ShapeOwner::Area);
    }
    None
}
