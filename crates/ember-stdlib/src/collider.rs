//! Collision components and functions.
//!
//! Built on `ember_core::math::{Aabb, Circle}` for the geometric
//! primitives, it adds:
//! - `Collider`: a collision component (shape + enabled flag).
//! - `Contact`: contact data (normal + penetration).
//! - `collides`: a yes / no test.
//! - `collide_contact`: the detailed test (normal + depth).
//! - `swept_circle_vs_aabb` / `swept_circle_vs_obb`: continuous collision.

use ember_core::math::{Aabb, Circle};
use glam::Vec2;

// ============================================================================
// Components
// ============================================================================

/// A shape for collision detection.
///
/// Every shape is centred on the position passed to `collides` /
/// `collide_contact`. **There is no offset**: the caller passes the
/// collider's centre (typically `entity.position + entity.scale / 2`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// An axis-aligned box, from its half size.
    Aabb { half_size: Vec2 },
    /// A circle, from its radius.
    Circle { radius: f32 },
}

impl Shape {
    /// The shape as an `Aabb` centred on the origin.
    pub fn as_aabb(&self) -> Aabb {
        match self {
            Shape::Aabb { half_size } => Aabb::from_center_half(Vec2::ZERO, *half_size),
            Shape::Circle { radius } => Aabb::from_center_half(Vec2::ZERO, Vec2::splat(*radius)),
        }
    }

    /// The shape as a `Circle` (an approximation for a box).
    pub fn as_circle(&self) -> Circle {
        match self {
            Shape::Aabb { half_size } => Circle::new(Vec2::ZERO, half_size.min_element()),
            Shape::Circle { radius } => Circle::new(Vec2::ZERO, *radius),
        }
    }
}

/// A collision component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collider {
    pub shape: Shape,
    pub active: bool,
}

impl Collider {
    /// A new, enabled collider.
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            active: true,
        }
    }

    /// Enables or disables the collider.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }
}

/// Contact data between two shapes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// The contact normal, pointing from shape B to shape A.
    pub normal: Vec2,
    /// The penetration depth along the normal.
    pub penetration: f32,
}

// ============================================================================
// Collision detection
// ============================================================================

/// Whether two colliders collide.
///
/// `pos_a` et `pos_b` sont les **centres** des colliders.
pub fn collides(pos_a: Vec2, collider_a: &Collider, pos_b: Vec2, collider_b: &Collider) -> bool {
    collide_contact(pos_a, collider_a, pos_b, collider_b).is_some()
}

/// The detailed test: `Some(Contact)` on a collision, else `None`.
///
/// `pos_a` et `pos_b` sont les **centres** des colliders.
pub fn collide_contact(
    pos_a: Vec2,
    collider_a: &Collider,
    pos_b: Vec2,
    collider_b: &Collider,
) -> Option<Contact> {
    if !collider_a.active || !collider_b.active {
        return None;
    }

    match (collider_a.shape, collider_b.shape) {
        (Shape::Aabb { half_size: hs_a }, Shape::Aabb { half_size: hs_b }) => {
            aabb_vs_aabb_contact(pos_a, hs_a, pos_b, hs_b)
        }
        (Shape::Aabb { half_size: hs_a }, Shape::Circle { radius: r_b }) => {
            aabb_vs_circle_contact(pos_a, hs_a, pos_b, r_b)
        }
        (Shape::Circle { radius: r_a }, Shape::Aabb { half_size: hs_b }) => {
            // Swap: AABB vs circle, then flip the normal.
            aabb_vs_circle_contact(pos_b, hs_b, pos_a, r_a).map(|c| Contact {
                normal: -c.normal,
                penetration: c.penetration,
            })
        }
        (Shape::Circle { radius: r_a }, Shape::Circle { radius: r_b }) => {
            circle_vs_circle_contact(pos_a, r_a, pos_b, r_b)
        }
    }
}

/// AABB vs AABB: the normal and the smallest depth.
fn aabb_vs_aabb_contact(
    center_a: Vec2,
    half_a: Vec2,
    center_b: Vec2,
    half_b: Vec2,
) -> Option<Contact> {
    let a = Aabb::from_center_half(center_a, half_a);
    let b = Aabb::from_center_half(center_b, half_b);

    if !a.overlaps_strict(&b) {
        return None;
    }

    // `Aabb::penetration` returns an axis **already signed** from `b` to
    // `a`, as documented, so there is nothing to sign by hand: the old
    // `* dir` flipped the normal half the time.
    let (axis, depth) = a.penetration(&b)?;
    Some(Contact {
        normal: axis,
        penetration: depth,
    })
}

/// AABB vs circle: the normal points from the circle to the AABB.
fn aabb_vs_circle_contact(
    aabb_center: Vec2,
    aabb_half: Vec2,
    circle_center: Vec2,
    circle_radius: f32,
) -> Option<Contact> {
    let aabb = Aabb::from_center_half(aabb_center, aabb_half);
    let circle = Circle::new(circle_center, circle_radius);

    if !circle.overlaps_aabb(&aabb) {
        return None;
    }

    let closest = aabb.closest_point(circle_center);
    let diff = closest - circle_center;
    let dist_sq = diff.length_squared();

    if dist_sq < 1e-10 {
        // The circle's centre is inside the AABB: use the normal of the
        // nearest face.
        let to_left = (circle_center.x - aabb.min.x).abs();
        let to_right = (circle_center.x - aabb.max.x).abs();
        let to_top = (circle_center.y - aabb.min.y).abs();
        let to_bottom = (circle_center.y - aabb.max.y).abs();
        let min = to_left.min(to_right).min(to_top).min(to_bottom);
        let normal = if (min - to_left).abs() < 1e-5 {
            Vec2::new(-1.0, 0.0)
        } else if (min - to_right).abs() < 1e-5 {
            Vec2::new(1.0, 0.0)
        } else if (min - to_top).abs() < 1e-5 {
            Vec2::new(0.0, -1.0)
        } else {
            Vec2::new(0.0, 1.0)
        };
        return Some(Contact {
            normal,
            penetration: circle_radius + min,
        });
    }

    let dist = dist_sq.sqrt();
    let normal = diff / dist;
    let penetration = circle_radius - dist;
    Some(Contact {
        normal,
        penetration,
    })
}

/// Circle vs circle.
fn circle_vs_circle_contact(
    center_a: Vec2,
    radius_a: f32,
    center_b: Vec2,
    radius_b: f32,
) -> Option<Contact> {
    let diff = center_a - center_b; // B → A  (matches Contact.normal)
    let dist_sq = diff.length_squared();
    let radius_sum = radius_a + radius_b;

    if dist_sq > radius_sum * radius_sum {
        return None;
    }

    let dist = dist_sq.sqrt();
    let normal = if dist < 1e-10 {
        Vec2::new(1.0, 0.0)
    } else {
        diff / dist
    };
    let penetration = radius_sum - dist;
    Some(Contact {
        normal,
        penetration,
    })
}

// ============================================================================
// Swept collisions (continuous)
// ============================================================================

/// Swept collision: a moving circle against a static AABB.
///
/// Finds the **first** contact of a circle (pos, vel, radius) with an
/// AABB centred on the origin. `None` if there is none on `[0, 1]`.
///
/// `max_t`: how much of the move to consider (1.0 = the whole step).
///
/// # Method
/// The slab method: grow the AABB by the radius, then find the first
/// interval where the circle's centre is inside it.
pub fn swept_circle_vs_aabb(
    pos: Vec2,
    vel: Vec2,
    radius: f32,
    half: Vec2,
    max_t: f32,
) -> Option<Contact> {
    let expanded = half + Vec2::splat(radius);

    // Already touching?
    if pos.x.abs() < expanded.x && pos.y.abs() < expanded.y {
        let dx = expanded.x - pos.x.abs();
        let dy = expanded.y - pos.y.abs();
        let (normal, penetration) = if dx < dy {
            let sign = if pos.x < 0.0 { -1.0 } else { 1.0 };
            (Vec2::new(sign, 0.0), dx)
        } else {
            let sign = if pos.y < 0.0 { -1.0 } else { 1.0 };
            (Vec2::new(0.0, sign), dy)
        };
        return Some(Contact {
            normal,
            penetration,
        });
    }

    let inv_vx = if vel.x.abs() > 1e-8 {
        1.0 / vel.x
    } else {
        f32::INFINITY
    };
    let inv_vy = if vel.y.abs() > 1e-8 {
        1.0 / vel.y
    } else {
        f32::INFINITY
    };

    let tx1 = (-expanded.x - pos.x) * inv_vx;
    let tx2 = (expanded.x - pos.x) * inv_vx;
    let (tx_near, tx_far) = if tx1 < tx2 { (tx1, tx2) } else { (tx2, tx1) };

    let ty1 = (-expanded.y - pos.y) * inv_vy;
    let ty2 = (expanded.y - pos.y) * inv_vy;
    let (ty_near, ty_far) = if ty1 < ty2 { (ty1, ty2) } else { (ty2, ty1) };

    let t_near = tx_near.max(ty_near);
    let t_far = tx_far.min(ty_far);

    if t_near > t_far || t_far < 0.0 || t_near > max_t {
        return None;
    }

    let t = t_near.max(0.0);
    let normal = if tx_near > ty_near {
        Vec2::new(if vel.x > 0.0 { -1.0 } else { 1.0 }, 0.0)
    } else {
        Vec2::new(0.0, if vel.y > 0.0 { -1.0 } else { 1.0 })
    };

    Some(Contact {
        normal,
        penetration: t,
    })
}

/// Swept collision: a moving circle against an OBB (a rotated box).
///
/// Transforms into the OBB's local frame, runs the AABB test, then
/// turns the normal back into world space.
pub fn swept_circle_vs_obb(
    circle_pos: Vec2,
    circle_vel: Vec2,
    circle_radius: f32,
    obb_center: Vec2,
    obb_half: Vec2,
    obb_angle: f32,
    max_t: f32,
) -> Option<Contact> {
    let (s, c) = obb_angle.sin_cos();

    let rel = circle_pos - obb_center;
    let local_pos = Vec2::new(rel.x * c + rel.y * s, -rel.x * s + rel.y * c);
    let local_vel = Vec2::new(
        circle_vel.x * c + circle_vel.y * s,
        -circle_vel.x * s + circle_vel.y * c,
    );

    let contact_local = swept_circle_vs_aabb(local_pos, local_vel, circle_radius, obb_half, max_t)?;

    let world_normal = Vec2::new(
        contact_local.normal.x * c - contact_local.normal.y * s,
        contact_local.normal.x * s + contact_local.normal.y * c,
    );

    Some(Contact {
        normal: world_normal,
        penetration: contact_local.penetration,
    })
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // --- Helpers ---
    fn aabb_collider(w: f32, h: f32) -> Collider {
        Collider::new(Shape::Aabb {
            half_size: Vec2::new(w / 2.0, h / 2.0),
        })
    }
    fn circle_collider(r: f32) -> Collider {
        Collider::new(Shape::Circle { radius: r })
    }

    // --- AABB vs AABB ---
    #[test]
    fn test_aabb_vs_aabb_overlap() {
        let a = aabb_collider(10.0, 10.0);
        let b = aabb_collider(10.0, 10.0);
        assert!(collides(Vec2::ZERO, &a, Vec2::new(3.0, 3.0), &b));
    }

    #[test]
    fn test_aabb_vs_aabb_no_overlap() {
        let a = aabb_collider(10.0, 10.0);
        let b = aabb_collider(10.0, 10.0);
        assert!(!collides(Vec2::ZERO, &a, Vec2::new(15.0, 0.0), &b));
    }

    // --- AABB vs circle ---
    #[test]
    fn test_aabb_vs_circle_overlap() {
        let a = aabb_collider(10.0, 10.0);
        let b = circle_collider(2.0);
        assert!(collides(Vec2::ZERO, &a, Vec2::new(6.0, 0.0), &b));
    }

    #[test]
    fn test_aabb_vs_circle_no_overlap() {
        let a = aabb_collider(10.0, 10.0);
        let b = circle_collider(2.0);
        assert!(!collides(Vec2::ZERO, &a, Vec2::new(12.0, 0.0), &b));
    }

    // --- Circle vs circle ---
    #[test]
    fn test_circle_vs_circle_overlap() {
        let a = circle_collider(5.0);
        let b = circle_collider(5.0);
        assert!(collides(Vec2::ZERO, &a, Vec2::new(4.0, 0.0), &b));
    }

    #[test]
    fn test_circle_vs_circle_no_overlap() {
        let a = circle_collider(5.0);
        let b = circle_collider(5.0);
        assert!(!collides(Vec2::ZERO, &a, Vec2::new(12.0, 0.0), &b));
    }

    // --- Disabled ---
    #[test]
    fn test_collider_inactive() {
        let mut a = aabb_collider(10.0, 10.0);
        a.set_active(false);
        let b = circle_collider(1.0);
        assert!(!collides(Vec2::ZERO, &a, Vec2::ZERO, &b));
    }

    // --- Contact: normal ---
    #[test]
    fn test_contact_normal_points_from_b_to_a() {
        // A on the left, B on the right → the normal points left (-X),
        // since it goes from B to A.
        let a = aabb_collider(10.0, 10.0);
        let b = aabb_collider(10.0, 10.0);
        let c = collide_contact(Vec2::ZERO, &a, Vec2::new(3.0, 0.0), &b).unwrap();
        assert!(c.normal.x < 0.0, "normale doit pointer vers A (gauche)");
    }

    #[test]
    fn test_circle_vs_circle_normal_points_b_to_a() {
        // A at origin, B to the right. Normal must point B → A (−X).
        let a = circle_collider(5.0);
        let b = circle_collider(5.0);
        let c =
            collide_contact(Vec2::ZERO, &a, Vec2::new(4.0, 0.0), &b).expect("overlapping circles");
        assert!(
            c.normal.x < 0.0,
            "normal must point toward A, got {:?}",
            c.normal
        );
        assert!(
            (c.normal.length() - 1.0).abs() < 1e-5,
            "normal must be unit-length"
        );
        // Sanity: penetration = (r_a + r_b) − dist = 10 − 4 = 6.
        assert!((c.penetration - 6.0).abs() < 1e-5);
    }

    #[test]
    fn test_circle_vs_circle_normal_in_all_quadrants() {
        // Screen coords: +X right, +Y down.
        let a = circle_collider(5.0);
        let b = circle_collider(5.0);

        let c = collide_contact(Vec2::ZERO, &a, Vec2::new(4.0, 0.0), &b).unwrap();
        assert!(c.normal.x < 0.0, "B to the right → normal toward −X");

        let c = collide_contact(Vec2::ZERO, &a, Vec2::new(-4.0, 0.0), &b).unwrap();
        assert!(c.normal.x > 0.0, "B to the left → normal toward +X");

        let c = collide_contact(Vec2::ZERO, &a, Vec2::new(0.0, 4.0), &b).unwrap();
        assert!(c.normal.y < 0.0, "B below → normal toward −Y");

        let c = collide_contact(Vec2::ZERO, &a, Vec2::new(0.0, -4.0), &b).unwrap();
        assert!(c.normal.y > 0.0, "B above → normal toward +Y");
    }

    // --- Swept circle vs AABB ---
    #[test]
    fn test_swept_no_collision() {
        // A ball moving up, the AABB below it.
        let c = swept_circle_vs_aabb(
            Vec2::new(0.0, -100.0),
            Vec2::new(0.0, -100.0),
            5.0,
            Vec2::new(10.0, 10.0),
            1.0,
        );
        assert!(c.is_none());
    }

    #[test]
    fn test_swept_head_on_from_above() {
        // A ball above, moving down.
        let c = swept_circle_vs_aabb(
            Vec2::new(0.0, -30.0),
            Vec2::new(0.0, 100.0),
            5.0,
            Vec2::new(10.0, 10.0),
            1.0,
        )
        .expect("should collide");
        assert!(
            (c.normal.y + 1.0).abs() < 1e-3,
            "normale doit pointer vers le haut"
        );
    }

    #[test]
    fn test_swept_high_speed_no_tunnel() {
        // A ball fast enough to tunnel through a thin AABB with discrete steps.
        let c = swept_circle_vs_aabb(
            Vec2::new(0.0, -500.0),
            Vec2::new(0.0, 2000.0),
            5.0,
            Vec2::new(50.0, 5.0),
            1.0,
        )
        .expect("should not tunnel");
        assert!(c.penetration >= 0.0);
    }

    // --- Swept circle vs OBB ---
    #[test]
    fn test_swept_obb_rotated_45() {
        let c = swept_circle_vs_obb(
            Vec2::new(0.0, -100.0),
            Vec2::new(0.0, 200.0),
            5.0,
            Vec2::ZERO,
            Vec2::new(50.0, 10.0),
            std::f32::consts::FRAC_PI_4,
            1.0,
        )
        .expect("should collide");
        // The normal points roughly up.
        assert!(c.normal.y < 0.0);
    }
}
