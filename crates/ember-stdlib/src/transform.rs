use ember_core::math::Aabb;
use glam::Vec2;

/// A 2D transform: position, rotation (radians), scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl Transform {
    /// A new transform.
    pub fn new(position: Vec2, rotation: f32, scale: Vec2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// The identity: position (0, 0), rotation 0, scale (1, 1).
    pub fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Moves the position.
    pub fn translate(&mut self, delta: Vec2) {
        self.position += delta;
    }

    /// Adds an angle to the rotation.
    pub fn rotate(&mut self, angle: f32) {
        self.rotation += angle;
    }

    /// Replaces the scale.
    pub fn set_scale(&mut self, scale: Vec2) {
        self.scale = scale;
    }

    /// The centre: `position + scale / 2.0`.
    ///
    /// Assumes the top-left convention (a game that keeps `position` as the
    /// centre does not use this method).
    pub fn center(&self) -> Vec2 {
        self.position + self.scale / 2.0
    }

    /// The AABB in world coordinates, assuming the top-left convention
    /// (`min = position`, `max = position + scale`).
    ///
    /// Games use one of two conventions:
    /// - top-left: `position` is the top-left corner (the default)
    /// - centre: `position` is the centre (do not use `aabb()`)
    pub fn aabb(&self) -> Aabb {
        Aabb::from_top_left_size(self.position, self.scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_transform() {
        let t = Transform::identity();
        assert_eq!(t.position, Vec2::ZERO);
        assert_eq!(t.rotation, 0.0);
        assert_eq!(t.scale, Vec2::ONE);
    }

    #[test]
    fn test_translate_modifies_position() {
        let mut t = Transform::identity();
        t.translate(Vec2::new(5.0, 3.0));
        assert_eq!(t.position, Vec2::new(5.0, 3.0));
    }

    #[test]
    fn test_rotate_modifies_rotation() {
        let mut t = Transform::identity();
        t.rotate(1.2);
        assert_eq!(t.rotation, 1.2);
    }

    #[test]
    fn test_set_scale_modifies_scale() {
        let mut t = Transform::identity();
        t.set_scale(Vec2::new(2.0, 0.5));
        assert_eq!(t.scale, Vec2::new(2.0, 0.5));
    }

    #[test]
    fn test_new_transform() {
        let t = Transform::new(Vec2::new(10.0, 20.0), 0.5, Vec2::new(2.0, 2.0));
        assert_eq!(t.position, Vec2::new(10.0, 20.0));
        assert_eq!(t.rotation, 0.5);
        assert_eq!(t.scale, Vec2::new(2.0, 2.0));
    }

    #[test]
    fn test_center_top_left_convention() {
        let t = Transform::new(Vec2::new(100.0, 200.0), 0.0, Vec2::new(20.0, 80.0));
        assert_eq!(t.center(), Vec2::new(110.0, 240.0));
    }

    #[test]
    fn test_center_identity() {
        let t = Transform::identity();
        assert_eq!(t.center(), Vec2::new(0.5, 0.5));
    }

    #[test]
    fn test_aabb_top_left_convention() {
        let t = Transform::new(Vec2::new(10.0, 20.0), 0.0, Vec2::new(20.0, 40.0));
        let aabb = t.aabb();
        assert_eq!(aabb.min, Vec2::new(10.0, 20.0));
        assert_eq!(aabb.max, Vec2::new(30.0, 60.0));
    }
}
