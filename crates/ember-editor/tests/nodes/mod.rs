//! The editor's v0.2 demo classes, kept for the tests (ADR-069: the
//! editor itself now opens with the built-in node library): `Player`,
//! `Block` (a coloured rectangle with an enum export) and the `hit`
//! receiver. Positions are top-left corners, as v0.2 games write them.
#![allow(dead_code)]

use ember_core::{ClassDB, Color};
use ember_macros::Node;
use ember_scene::{ClassDbNodes, DrawContext};
use glam::Vec2;

/// A character root. Draws a small marker at `position`.
#[derive(Node, Default)]
#[class_name = "Player"]
pub struct Player {
    pub name: String,
    #[export]
    pub position: Vec2,
    #[export]
    pub speed: f32,
    #[export]
    pub max_hp: f32,
    /// Hits taken, counted by `on_hit` (not saved).
    pub hits: u32,
}

/// The `hit` signal of the fixture scene's `Hitbox → Player` connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit;

impl Player {
    /// Receiver of the scene-declared `hit` connection.
    pub fn on_hit(&mut self, _: &Hit) {
        self.hits += 1;
    }
}

impl ember_scene::Node for Player {
    fn draw(&self, ctx: &mut DrawContext) {
        ctx.render()
            .draw_circle_outline(self.position, 6.0, 2.0, Color::WHITE);
    }
}

/// How a sprite would fit its texture into `size` (an enum export,
/// ADR-049; the POC preview draws every fit the same).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Stretch,
    Tile,
    Keep,
}

impl Fit {
    pub const NAMES: [&'static str; 3] = ["Stretch", "Tile", "Keep"];
}

impl ember_core::VariantValue for Fit {
    fn to_variant(&self) -> ember_core::Variant {
        ember_core::Variant::String(Self::NAMES[*self as usize].into())
    }
    fn from_variant(v: &ember_core::Variant) -> Option<Self> {
        match v.as_str()? {
            "Stretch" => Some(Self::Stretch),
            "Tile" => Some(Self::Tile),
            "Keep" => Some(Self::Keep),
            _ => None,
        }
    }
}

/// A coloured rectangle standing in for a texture. `texture` is the
/// asset path; it is not loaded.
#[derive(Node)]
#[class_name = "Block"]
pub struct Block {
    pub name: String,
    #[export]
    pub texture: String,
    #[export]
    pub position: Vec2,
    #[export]
    pub size: Vec2,
    #[export]
    pub color: Color,
    #[export]
    pub visible: bool,
    #[export]
    pub z: f32,
    #[export(enum = "Stretch,Tile,Keep")]
    pub fit: Fit,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            name: "Block".into(),
            texture: String::new(),
            position: Vec2::ZERO,
            size: Vec2::new(32.0, 32.0),
            color: Color::new(0.4, 0.7, 1.0, 1.0),
            visible: true,
            z: 0.0,
            fit: Fit::Stretch,
        }
    }
}

impl ember_scene::Node for Block {
    fn z(&self) -> f32 {
        self.z
    }
    fn visible(&self) -> bool {
        self.visible
    }
    fn draw(&self, ctx: &mut DrawContext) {
        let r =
            ember_core::math::Rect::new(self.position.x, self.position.y, self.size.x, self.size.y);
        let render = ctx.render();
        render.draw_rect(r, self.color);
        render.draw_rect_outline(r, 1.0, Color::new(1.0, 1.0, 1.0, 0.4));
    }
}

/// Register the demo classes, then the built-in node library (as the
/// editor does for a game's classes).
pub fn register(classes: &mut ClassDB) {
    classes.register_node::<Player>();
    classes.register_node::<Block>();
    classes.register_receiver::<Player, Hit>("hit", "on_hit", Player::on_hit);
    ember_scene::register_builtin(classes);
}

/// A `ClassDB` with the demo and built-in classes.
pub fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    register(&mut db);
    db
}
