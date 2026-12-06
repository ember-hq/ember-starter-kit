//! The engine's math primitives.
//!
//! Geometric types (`Aabb`, `Circle`, `Rect`) for collisions and
//! intersection tests. No graphics dependency.

pub mod aabb;
pub mod circle;
pub mod rect;
pub mod vec;

pub use aabb::Aabb;
pub use circle::Circle;
pub use rect::Rect;
pub use vec::reflect;
