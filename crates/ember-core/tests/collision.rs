//! Integration tests for AABB collisions.
//!
//! Written for the old `aabb_collision` (8 floats), now on
//! `Aabb::overlaps`.

use ember_core::math::Aabb;
use glam::Vec2;

#[test]
fn test_aabb_overlap_cases() {
    let a = Aabb::from_top_left_size(Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0));

    // Partial overlap
    let b = Aabb::from_top_left_size(Vec2::new(5.0, 5.0), Vec2::new(10.0, 10.0));
    assert!(a.overlaps(&b));

    // Apart horizontally
    let c = Aabb::from_top_left_size(Vec2::new(15.0, 0.0), Vec2::new(10.0, 10.0));
    assert!(!a.overlaps(&c));

    // Apart vertically
    let d = Aabb::from_top_left_size(Vec2::new(0.0, 15.0), Vec2::new(10.0, 10.0));
    assert!(!a.overlaps(&d));

    // Touching edges (counts as overlap)
    let e = Aabb::from_top_left_size(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0));
    assert!(a.overlaps(&e));
}
