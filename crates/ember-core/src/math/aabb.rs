//! Axis-aligned bounding box.

use glam::Vec2;

/// An axis-aligned box, from its `min` and `max` corners.
///
/// Convention:
/// - `min.x <= max.x`
/// - `min.y <= max.y`
/// - On screen (Y down), `min.y` is the **top** and `max.y` the **bottom**.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    /// An AABB from two corners, in any order: they are normalized
    /// (min and max swapped where needed).
    pub fn from_corners(a: Vec2, b: Vec2) -> Self {
        Self {
            min: Vec2::new(a.x.min(b.x), a.y.min(b.y)),
            max: Vec2::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// An AABB from its centre and half size.
    pub fn from_center_half(center: Vec2, half: Vec2) -> Self {
        Self {
            min: center - half,
            max: center + half,
        }
    }

    /// An AABB from its top-left corner and size.
    pub fn from_top_left_size(top_left: Vec2, size: Vec2) -> Self {
        Self {
            min: top_left,
            max: top_left + size,
        }
    }

    /// The centre.
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }

    /// The size (width, height).
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Half the size.
    pub fn half_size(&self) -> Vec2 {
        self.size() / 2.0
    }

    /// The width.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// The height.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// True if the point is strictly inside (edges excluded).
    pub fn contains_strict(&self, point: Vec2) -> bool {
        point.x > self.min.x && point.x < self.max.x && point.y > self.min.y && point.y < self.max.y
    }

    /// True if the point is inside or on an edge.
    pub fn contains(&self, point: Vec2) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    /// True if the two AABBs overlap (touching edges count).
    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
    }

    /// True if the two AABBs overlap strictly (touching edges do not count).
    pub fn overlaps_strict(&self, other: &Aabb) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }

    /// The penetration depth when the two AABBs overlap
    /// **strictly**.
    ///
    /// Unlike [`overlaps`](Self::overlaps), which counts touching edges,
    /// `penetration` is strict: touching edges give `None`. On purpose: a
    /// penetration of depth 0 means nothing to resolve.
    ///
    /// Returns `(axis, depth)`, where:
    /// - `axis` is a unit vector pointing **from `other` to `self`**
    ///   (to push `self` out of `other`: `self.pos += axis * depth`)
    /// - `depth` is the depth along that axis (always > 0)
    pub fn penetration(&self, other: &Aabb) -> Option<(Vec2, f32)> {
        let delta = self.center() - other.center();
        let dx = delta.x.abs();
        let dy = delta.y.abs();
        let half_sum = self.half_size() + other.half_size();

        let overlap_x = half_sum.x - dx;
        let overlap_y = half_sum.y - dy;

        if overlap_x <= 0.0 || overlap_y <= 0.0 {
            return None;
        }

        if overlap_x < overlap_y {
            let sign = if delta.x >= 0.0 { 1.0 } else { -1.0 };
            Some((Vec2::new(sign, 0.0), overlap_x))
        } else {
            let sign = if delta.y >= 0.0 { 1.0 } else { -1.0 };
            Some((Vec2::new(0.0, sign), overlap_y))
        }
    }

    /// The shortest distance from a point to the AABB (0 inside it).
    pub fn distance_to_point(&self, point: Vec2) -> f32 {
        let closest = self.closest_point(point);
        (point - closest).length()
    }

    /// The point of the AABB closest to `p` (on an edge, or `p` inside).
    pub fn closest_point(&self, point: Vec2) -> Vec2 {
        Vec2::new(
            point.x.clamp(self.min.x, self.max.x),
            point.y.clamp(self.min.y, self.max.y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_corners_normalizes() {
        let a = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(0.0, 0.0));
        assert_eq!(a.min, Vec2::ZERO);
        assert_eq!(a.max, Vec2::new(10.0, 10.0));
    }

    #[test]
    fn test_from_center_half() {
        let a = Aabb::from_center_half(Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0));
        assert_eq!(a.min, Vec2::ZERO);
        assert_eq!(a.max, Vec2::new(10.0, 10.0));
    }

    #[test]
    fn test_from_top_left_size() {
        let a = Aabb::from_top_left_size(Vec2::new(2.0, 3.0), Vec2::new(10.0, 20.0));
        assert_eq!(a.min, Vec2::new(2.0, 3.0));
        assert_eq!(a.max, Vec2::new(12.0, 23.0));
    }

    #[test]
    fn test_center_size_half() {
        let a = Aabb::from_top_left_size(Vec2::new(0.0, 0.0), Vec2::new(10.0, 20.0));
        assert_eq!(a.center(), Vec2::new(5.0, 10.0));
        assert_eq!(a.size(), Vec2::new(10.0, 20.0));
        assert_eq!(a.half_size(), Vec2::new(5.0, 10.0));
    }

    #[test]
    fn test_contains_strict_excludes_borders() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert!(a.contains_strict(Vec2::new(5.0, 5.0)));
        assert!(!a.contains_strict(Vec2::new(0.0, 5.0))); // bord gauche
        assert!(!a.contains_strict(Vec2::new(10.0, 5.0))); // bord droit
    }

    #[test]
    fn test_contains_includes_borders() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert!(a.contains(Vec2::new(5.0, 5.0)));
        assert!(a.contains(Vec2::new(0.0, 5.0)));
        assert!(a.contains(Vec2::new(10.0, 10.0)));
        assert!(!a.contains(Vec2::new(11.0, 5.0)));
    }

    #[test]
    fn test_overlaps() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(5.0, 5.0), Vec2::new(10.0, 10.0));
        let c = Aabb::from_top_left_size(Vec2::new(20.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(a.overlaps(&b));
        assert!(!a.overlaps(&c));
    }

    #[test]
    fn test_overlaps_touching_borders_is_true() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(a.overlaps(&b), "touching edges count as an overlap");
    }

    #[test]
    fn test_overlaps_strict_touching_borders_is_false() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(!a.overlaps_strict(&b));
    }

    #[test]
    fn test_penetration_horizontal() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(8.0, 0.0), Vec2::new(10.0, 10.0));
        let (axis, depth) = a.penetration(&b).expect("should overlap");
        // a is left of b → push a to the left
        assert_eq!(axis, Vec2::new(-1.0, 0.0));
        assert!((depth - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_penetration_is_signed_and_symmetric() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(8.0, 0.0), Vec2::new(10.0, 10.0));
        let (a_axis, a_depth) = a.penetration(&b).unwrap();
        let (b_axis, b_depth) = b.penetration(&a).unwrap();
        assert_eq!(a_axis, -b_axis);
        assert!((a_depth - b_depth).abs() < 1e-5);
    }

    #[test]
    fn test_penetration_none_on_touching_borders() {
        // As documented: touching edges → no penetration.
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(a.overlaps(&b)); // inclusif
        assert!(a.penetration(&b).is_none()); // strict
    }

    #[test]
    fn test_penetration_none_when_separate() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Aabb::from_top_left_size(Vec2::new(20.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(a.penetration(&b).is_none());
    }

    #[test]
    fn test_closest_point_inside() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert_eq!(a.closest_point(Vec2::new(5.0, 5.0)), Vec2::new(5.0, 5.0));
    }

    #[test]
    fn test_closest_point_outside() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        // To the right
        assert_eq!(a.closest_point(Vec2::new(20.0, 5.0)), Vec2::new(10.0, 5.0));
        // Top left
        assert_eq!(a.closest_point(Vec2::new(-5.0, -5.0)), Vec2::ZERO);
    }

    #[test]
    fn test_distance_to_point() {
        let a = Aabb::from_top_left_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert_eq!(a.distance_to_point(Vec2::new(5.0, 5.0)), 0.0);
        assert_eq!(a.distance_to_point(Vec2::new(15.0, 5.0)), 5.0);
    }
}
