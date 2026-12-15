//! `Transform2D`: a node's place relative to its parent (ADR-064).

use glam::{Affine2, Vec2};

/// Position, rotation (radians) and per-axis scale. Applied as scale,
/// then rotate, then translate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    /// Position `(0, 0)`, rotation `0`, scale `(1, 1)`.
    pub const IDENTITY: Self = Self {
        position: Vec2::ZERO,
        rotation: 0.0,
        scale: Vec2::ONE,
    };

    /// A transform that only moves.
    pub const fn at(position: Vec2) -> Self {
        Self {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    pub const fn with_rotation(self, rotation: f32) -> Self {
        Self { rotation, ..self }
    }

    pub const fn with_scale(self, scale: Vec2) -> Self {
        Self { scale, ..self }
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    /// The affine map from this node's space to its parent's.
    pub fn to_affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// A local point in the parent's space.
    pub fn apply(&self, local: Vec2) -> Vec2 {
        self.to_affine().transform_point2(local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn test_identity_maps_points_to_themselves() {
        let p = Vec2::new(3.0, -7.0);
        assert!(Transform2D::IDENTITY.is_identity());
        assert_eq!(Transform2D::default().apply(p), p);
    }

    #[test]
    fn test_scale_then_rotate_then_translate() {
        let t = Transform2D::at(Vec2::new(10.0, 20.0))
            .with_rotation(std::f32::consts::FRAC_PI_2)
            .with_scale(Vec2::new(2.0, 1.0));
        // (1, 0) → scale (2, 0) → rotate 90° (0, 2) → translate (10, 22).
        assert!(close(t.apply(Vec2::X), Vec2::new(10.0, 22.0)));
        assert!(!t.is_identity());
    }

    #[test]
    fn test_parent_times_child_composes() {
        let parent = Transform2D::at(Vec2::new(100.0, 0.0)).with_scale(Vec2::splat(2.0));
        let child = Transform2D::at(Vec2::new(5.0, 5.0));
        let global = parent.to_affine() * child.to_affine();
        assert!(close(
            global.transform_point2(Vec2::ZERO),
            Vec2::new(110.0, 10.0)
        ));
    }
}
