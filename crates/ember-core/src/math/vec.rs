//! Small vector helpers glam lacks.

use glam::Vec2;

/// The mirror reflection of `v` about the normal `n`.
///
/// The usual formula, `v' = v − 2·(v·n)·n`. `n` **must be a unit
/// vector**: normalize it first, or the result has no geometric
/// meaning.
///
/// Like glam's `Vec3::reflect`, which `Vec2` does not have.
pub fn reflect(v: Vec2, n: Vec2) -> Vec2 {
    v - 2.0 * v.dot(n) * n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflect_horizontal_normal() {
        let v = Vec2::new(-100.0, 50.0);
        let n = Vec2::new(1.0, 0.0);
        assert_eq!(reflect(v, n), Vec2::new(100.0, 50.0));
    }

    #[test]
    fn reflect_vertical_normal() {
        let v = Vec2::new(100.0, -50.0);
        let n = Vec2::new(0.0, 1.0);
        assert_eq!(reflect(v, n), Vec2::new(100.0, 50.0));
    }

    #[test]
    fn reflect_preserves_tangential() {
        // The tangential part (here y) is kept, the normal part flips.
        let v = Vec2::new(-100.0, 50.0);
        let n = Vec2::new(1.0, 0.0);
        let r = reflect(v, n);
        assert_eq!(r.y, v.y);
        assert_eq!(r.x, -v.x);
    }

    #[test]
    fn reflect_is_involution() {
        // Reflecting twice gives the vector back.
        let v = Vec2::new(3.0, -4.0);
        let n = Vec2::new(1.0, 1.0).normalize();
        let r = reflect(reflect(v, n), n);
        assert!((r - v).length() < 1e-5);
    }

    #[test]
    fn reflect_parallel_to_normal_flips() {
        let v = Vec2::new(5.0, 0.0);
        let n = Vec2::new(-1.0, 0.0);
        assert_eq!(reflect(v, n), Vec2::new(-5.0, 0.0));
    }

    #[test]
    fn reflect_perpendicular_to_normal_is_noop() {
        let v = Vec2::new(0.0, 5.0);
        let n = Vec2::new(1.0, 0.0);
        assert_eq!(reflect(v, n), v);
    }
}
