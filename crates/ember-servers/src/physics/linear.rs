//! `LinearPhysics`: O(n) queries over a flat list of shapes (ADR-028),
//! answered by the shared narrow phase (ADR-066).
//! Fine below ~300 shapes; spatial indexing is v0.2.

use super::{CollisionMask, Contact, PhysicsServer, RayHit, Shape, contact, overlaps, segment_hit};
use glam::Vec2;

#[derive(Default)]
pub struct LinearPhysics {
    next: u64,
    shapes: Vec<(u64, Shape, Vec2, CollisionMask)>,
}

impl LinearPhysics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.shapes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }
}

impl PhysicsServer for LinearPhysics {
    fn register(&mut self, shape: Shape, center: Vec2, mask: CollisionMask) -> u64 {
        self.next += 1;
        self.shapes.push((self.next, shape, center, mask));
        self.next
    }

    fn unregister(&mut self, handle: u64) {
        self.shapes.retain(|(h, ..)| *h != handle);
    }

    fn update(&mut self, handle: u64, shape: Shape, center: Vec2) {
        if let Some(entry) = self.shapes.iter_mut().find(|(h, ..)| *h == handle) {
            entry.1 = shape;
            entry.2 = center;
        }
    }

    fn query_overlaps(&self, shape: &Shape, center: Vec2, mask: CollisionMask) -> Vec<u64> {
        self.shapes
            .iter()
            .filter(|(_, s, c, m)| m.overlaps(mask) && overlaps(*c, s, center, shape))
            .map(|(h, ..)| *h)
            .collect()
    }

    fn query_contacts(
        &self,
        shape: &Shape,
        center: Vec2,
        mask: CollisionMask,
    ) -> Vec<(u64, Contact)> {
        self.shapes
            .iter()
            .filter(|(.., m)| m.overlaps(mask))
            .filter_map(|(h, s, c, _)| Some((*h, contact(center, shape, *c, s)?)))
            .collect()
    }

    fn raycast(&self, from: Vec2, to: Vec2, mask: CollisionMask) -> Option<RayHit> {
        let d = to - from;
        let length = d.length();
        self.shapes
            .iter()
            .filter(|(.., m)| m.overlaps(mask))
            .filter_map(|(_, s, c, _)| segment_hit(from, d, s, *c))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(t, normal)| RayHit {
                point: from + d * t,
                normal,
                distance: t * length,
            })
    }

    /// Nothing to rebuild: there is no index.
    fn rebuild(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_contacts_gives_the_push_out_of_each_hit() {
        let mut p = LinearPhysics::new();
        let floor = p.register(
            Shape::Aabb {
                half_size: Vec2::new(50.0, 5.0),
            },
            Vec2::new(0.0, 10.0),
            CollisionMask(1),
        );
        p.register(
            Shape::Aabb {
                half_size: Vec2::splat(5.0),
            },
            Vec2::new(0.0, 10.0),
            CollisionMask(2),
        );
        // A box sinking 2 units into the floor's top (y = 5).
        let probe = Shape::Aabb {
            half_size: Vec2::splat(4.0),
        };
        let hits = p.query_contacts(&probe, Vec2::new(0.0, 3.0), CollisionMask(1));
        assert_eq!(hits.len(), 1);
        let (handle, c) = hits[0];
        assert_eq!(handle, floor);
        assert_eq!(c.normal, Vec2::new(0.0, -1.0), "out of the floor: up");
        assert!((c.penetration - 2.0).abs() < 1e-5, "{}", c.penetration);
        assert!(
            p.query_contacts(&probe, Vec2::new(0.0, -20.0), CollisionMask::ALL)
                .is_empty()
        );
    }

    /// A shape and its centre.
    fn bx(x: f32, y: f32, hx: f32, hy: f32) -> (Shape, Vec2) {
        (
            Shape::Aabb {
                half_size: Vec2::new(hx, hy),
            },
            Vec2::new(x, y),
        )
    }

    fn circle(x: f32, y: f32, r: f32) -> (Shape, Vec2) {
        (Shape::Circle { radius: r }, Vec2::new(x, y))
    }

    fn reg(p: &mut LinearPhysics, (s, c): (Shape, Vec2), mask: CollisionMask) -> u64 {
        p.register(s, c, mask)
    }

    fn query(p: &LinearPhysics, (s, c): (Shape, Vec2), mask: CollisionMask) -> Vec<u64> {
        p.query_overlaps(&s, c, mask)
    }

    #[test]
    fn overlap_pairs_and_masks() {
        let mut p = LinearPhysics::new();
        let wall = reg(
            &mut p,
            bx(10.0, 0.0, 1.0, 5.0),
            CollisionMask::from_bits(0b01),
        );
        let ball = reg(
            &mut p,
            circle(0.0, 0.0, 2.0),
            CollisionMask::from_bits(0b10),
        );
        assert_eq!(query(&p, circle(9.0, 0.0, 0.5), CollisionMask::ALL), [wall]);
        assert_eq!(
            query(&p, bx(1.0, 1.0, 0.5, 0.5), CollisionMask::ALL),
            [ball]
        );
        assert!(query(&p, bx(1.0, 1.0, 0.5, 0.5), CollisionMask::from_bits(0b01)).is_empty());
        assert!(query(&p, circle(100.0, 0.0, 1.0), CollisionMask::ALL).is_empty());
    }

    #[test]
    fn unregister_and_update() {
        let mut p = LinearPhysics::new();
        let h = reg(&mut p, circle(0.0, 0.0, 1.0), CollisionMask::ALL);
        let probe = circle(10.0, 0.0, 1.0);
        assert!(query(&p, probe, CollisionMask::ALL).is_empty());
        let (s, c) = circle(10.0, 0.0, 1.0);
        p.update(h, s, c);
        assert_eq!(query(&p, probe, CollisionMask::ALL), [h]);
        p.unregister(h);
        assert!(p.is_empty());
        let (s, c) = circle(0.0, 0.0, 1.0);
        p.update(h, s, c);
        assert!(p.is_empty());
    }

    #[test]
    fn raycast_hits_nearest_with_normal() {
        let mut p = LinearPhysics::new();
        let far = reg(&mut p, bx(20.0, 0.0, 1.0, 1.0), CollisionMask::ALL);
        let near = reg(&mut p, circle(10.0, 0.0, 2.0), CollisionMask::ALL);
        let _ = (far, near);
        let hit = p
            .raycast(Vec2::ZERO, Vec2::new(30.0, 0.0), CollisionMask::ALL)
            .unwrap();
        assert!((hit.distance - 8.0).abs() < 1e-4);
        assert!((hit.normal - Vec2::NEG_X).length() < 1e-4);

        let hit = p
            .raycast(
                Vec2::new(15.0, 0.0),
                Vec2::new(30.0, 0.0),
                CollisionMask::ALL,
            )
            .unwrap();
        assert!((hit.point.x - 19.0).abs() < 1e-4);
        assert_eq!(hit.normal, Vec2::NEG_X);
    }

    #[test]
    fn raycast_misses_and_respects_mask_and_range() {
        let mut p = LinearPhysics::new();
        reg(
            &mut p,
            bx(10.0, 0.0, 1.0, 1.0),
            CollisionMask::from_bits(0b1),
        );
        assert!(
            p.raycast(Vec2::ZERO, Vec2::new(5.0, 0.0), CollisionMask::ALL)
                .is_none()
        );
        assert!(
            p.raycast(Vec2::ZERO, Vec2::new(0.0, 10.0), CollisionMask::ALL)
                .is_none()
        );
        assert!(
            p.raycast(
                Vec2::ZERO,
                Vec2::new(20.0, 0.0),
                CollisionMask::from_bits(0b10)
            )
            .is_none()
        );
    }

    #[test]
    fn queries_agree_with_collides_on_the_edge_cases() {
        use crate::physics::{Collider, collides};
        let mut p = LinearPhysics::new();
        let probe = bx(0.0, 0.0, 1.0, 1.0);
        let cases = [
            bx(2.0, 0.0, 1.0, 1.0), // boxes touching: not an overlap
            bx(1.9, 0.0, 1.0, 1.0), // boxes overlapping
            circle(2.0, 0.0, 1.0),  // circle touching a box: counts
            circle(3.5, 0.0, 1.0),  // apart
        ];
        for case in cases {
            let h = reg(&mut p, case, CollisionMask::ALL);
            let hit = query(&p, probe, CollisionMask::ALL).contains(&h);
            let direct = collides(
                probe.1,
                &Collider::new(probe.0),
                case.1,
                &Collider::new(case.0),
            );
            assert_eq!(hit, direct, "{case:?}");
            p.unregister(h);
        }
        let touching = reg(&mut p, bx(2.0, 0.0, 1.0, 1.0), CollisionMask::ALL);
        assert!(!query(&p, probe, CollisionMask::ALL).contains(&touching));
    }
}
