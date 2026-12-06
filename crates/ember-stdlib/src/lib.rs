//! Ember stdlib: reusable game bricks on the engine's types
//! (`ember_core`). No macroquad dependency (ADR-033).
//!
//! It re-exports `ember_core` for shorter imports in games. It holds
//! game components (Transform, Sprite, Collider, config) and reusable
//! bricks (grid, fx, layout, clock, music, persistence, text, tween, storage).
//!
//! Nothing specific to one game belongs here (a `Level`, `BrickData`…).

pub use ember_core::*;

pub mod transform;
pub use transform::Transform;

pub mod sprite;
pub use sprite::Sprite;

pub mod collider;
pub use collider::{Collider, Shape, collides};

pub mod config;
pub mod layout;

pub mod grid;
pub use grid::Grid;

// Engine-typed juice, drawn through a RenderingServer (ADR-046).
pub mod fx;

pub mod clock;

pub mod persistence;

// Key/value saves: files on native, localStorage on web (ADR-058).
pub mod storage;

pub mod music;

// Aligned, shadowed and bold text on a RenderingServer.
pub mod text;

// Easing curves and value tweens (ADR-057).
pub mod tween;
pub use tween::{Ease, Tween};
