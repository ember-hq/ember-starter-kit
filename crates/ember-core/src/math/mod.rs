//! The engine's math primitives.
//!
//! Geometric types (`Aabb`, `Circle`, `Rect`) for collisions and
//! intersection tests, and `Transform2D` for the node hierarchy
//! (ADR-064). No graphics dependency.

pub mod aabb;
pub mod circle;
pub mod rect;
pub mod transform;
pub mod vec;

pub use aabb::Aabb;
pub use circle::Circle;
pub use rect::Rect;
pub use transform::Transform2D;
pub use vec::reflect;
