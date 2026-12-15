//! `CanvasItem`: what every drawn library node shares (ADR-069).

use crate::Node;
use ember_core::Color;

/// A node that draws: it can be shown or hidden, layered, and tinted.
/// An abstract base, so a trait: `Sprite`, `Shape2D`, `Label2D`,
/// `AnimatedSprite` and `TileMap` implement it, and code that only
/// fades or hides things takes any of them.
///
/// `visible` hides the node and its whole subtree; `z` is its draw
/// layer ([`Node::z`]); `modulate` multiplies the node's own colours
/// (not its children's).
pub trait CanvasItem: Node {
    fn modulate(&self) -> Color;
    fn set_modulate(&mut self, color: Color);
    fn set_visible(&mut self, visible: bool);
    fn set_z(&mut self, z: f32);
}

/// `a × b`, channel by channel.
pub(crate) fn tint(a: Color, b: Color) -> Color {
    Color::new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a)
}

/// `impl CanvasItem` for a node with `visible`, `z` and a colour field.
macro_rules! canvas_item {
    ($node:ty, $modulate:ident) => {
        impl $crate::library::CanvasItem for $node {
            fn modulate(&self) -> ::ember_core::Color {
                self.$modulate
            }
            fn set_modulate(&mut self, color: ::ember_core::Color) {
                self.$modulate = color;
            }
            fn set_visible(&mut self, visible: bool) {
                self.visible = visible;
            }
            fn set_z(&mut self, z: f32) {
                self.z = z;
            }
        }
    };
}
pub(crate) use canvas_item;

canvas_item!(crate::AnimatedSprite, tint);
canvas_item!(crate::TileMap, modulate);
