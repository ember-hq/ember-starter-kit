//! Collision for the whole engine (ADR-066): one [`Shape`], one narrow
//! phase ([`contact`], [`overlaps`]), and the [`PhysicsServer`] trait with
//! its v0.1 backend, [`LinearPhysics`] (ADR-028), which answers with the
//! same tests.
//!
//! ## Handles, not NodeIds
//!
//! `register` returns an opaque `u64`, not a `NodeId`. `NodeId` lives in
//! `ember_scene` (L3); importing it here would violate the layer rule
//! (I1). The scene layer maps `NodeId ↔ u64` (ADR-017).

mod linear;
pub mod shape;

pub use linear::LinearPhysics;
pub use shape::{
    Collider, Contact, Shape, collide_contact, collides, contact, overlaps, segment_hit,
    swept_circle_vs_aabb, swept_circle_vs_obb,
};

use glam::Vec2;

#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct CollisionMask(pub u32);

impl CollisionMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(u32::MAX);

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    /// True when the two masks share at least one layer.
    pub const fn overlaps(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub point: Vec2,
    pub normal: Vec2,
    pub distance: f32,
}

/// Shapes registered at a centre, queried with the narrow phase in
/// [`shape`].
pub trait PhysicsServer {
    /// Add `shape` centred on `center`; the handle names it from now on.
    fn register(&mut self, shape: Shape, center: Vec2, mask: CollisionMask) -> u64;
    fn unregister(&mut self, handle: u64);
    /// Moves or reshapes a registered shape. Unknown handles are ignored.
    fn update(&mut self, handle: u64, shape: Shape, center: Vec2);
    /// The handles whose shapes overlap `shape` at `center` ([`overlaps`]).
    fn query_overlaps(&self, shape: &Shape, center: Vec2, mask: CollisionMask) -> Vec<u64>;
    /// Like [`query_overlaps`](Self::query_overlaps), with each hit's
    /// [`Contact`]: the normal points from the registered shape to
    /// `shape`, and the depth is how far `shape` must move along it to
    /// stop overlapping (ADR-070: `move_and_slide` pushes out with it).
    fn query_contacts(
        &self,
        shape: &Shape,
        center: Vec2,
        mask: CollisionMask,
    ) -> Vec<(u64, Contact)>;
    fn raycast(&self, from: Vec2, to: Vec2, mask: CollisionMask) -> Option<RayHit>;
    fn rebuild(&mut self);
}
