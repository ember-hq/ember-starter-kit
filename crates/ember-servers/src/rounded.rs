//! Rounded rectangles (v0.4 D7.1): the triangles that fill or stroke a
//! rectangle with round corners, shared by
//! [`RenderingServer::draw_rect_rounded`](crate::RenderingServer::draw_rect_rounded)'s
//! default and the backends.
//!
//! The shape is cut into triangles that never overlap, so a translucent
//! colour is laid down once everywhere (no darker seams). With a
//! `feather` above 0, a band that fades to clear runs along the edge,
//! half inside and half outside it: the corners come out smooth without
//! multisampling, and an edge on a pixel boundary stays as sharp as a
//! plain rectangle's.

use ember_core::math::Rect;
use glam::Vec2;
use std::f32::consts::{FRAC_PI_2, PI};

/// The most straight pieces in one corner.
pub const MAX_CORNER_SEGMENTS: usize = 8;

/// How far, in pixels, a corner's piece may cut inside the true curve.
const TOLERANCE: f32 = 0.25;

/// `radius`, kept between 0 and half the shorter side of `rect`. 0 for
/// a radius that is not a number.
pub fn clamp_radius(rect: Rect, radius: f32) -> f32 {
    if radius.is_nan() || radius <= 0.0 {
        return 0.0;
    }
    radius.min(rect.w.min(rect.h).max(0.0) * 0.5)
}

/// Straight pieces in a corner of `radius_px` screen pixels: the fewest
/// that keep the curve within a quarter pixel, 1 to
/// [`MAX_CORNER_SEGMENTS`].
pub fn corner_segments(radius_px: f32) -> usize {
    if radius_px.is_nan() || radius_px <= TOLERANCE * 2.0 {
        return 1;
    }
    // A regular polygon's side cuts in by r (1 - cos(π / n)) on a full
    // circle of n sides; a corner is a quarter of it.
    let full = (PI / (1.0 - TOLERANCE / radius_px).acos()).ceil();
    ((full / 4.0).ceil() as usize).clamp(1, MAX_CORNER_SEGMENTS)
}

/// Triangles with a fade per point: what a backend draws. `alphas[i]`
/// multiplies the colour's alpha at `points[i]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoundedMesh {
    pub points: Vec<Vec2>,
    pub alphas: Vec<f32>,
    pub indices: Vec<u16>,
}

impl RoundedMesh {
    /// The mesh of `rect` with corners of `radius` (clamped), filled when
    /// `stroke` is `None`, else a band `stroke` thick inside the edge.
    /// `segments` pieces per corner; `feather` is the width of the fade
    /// on each side of an edge (0: none), in the same units as `rect`.
    pub fn new(
        rect: Rect,
        radius: f32,
        stroke: Option<f32>,
        feather: f32,
        segments: usize,
    ) -> Self {
        let mut mesh = Self::default();
        mesh.build(rect, radius, stroke, feather, segments);
        mesh
    }

    /// [`new`](Self::new) into this mesh, reusing its buffers.
    pub fn build(
        &mut self,
        rect: Rect,
        radius: f32,
        stroke: Option<f32>,
        feather: f32,
        segments: usize,
    ) {
        self.points.clear();
        self.alphas.clear();
        self.indices.clear();
        if !(rect.w > 0.0 && rect.h > 0.0) {
            return;
        }
        let r = clamp_radius(rect, radius);
        let n = segments.clamp(1, MAX_CORNER_SEGMENTS);
        let f = if feather.is_nan() {
            0.0
        } else {
            feather.max(0.0)
        };
        match stroke {
            None => {
                let core = self.contour(rect, r, -f, n, 1.0);
                self.fan(core, rect, n);
                if f > 0.0 {
                    let edge = self.contour(rect, r, f, n, 0.0);
                    self.ring(core, edge, n);
                }
            }
            Some(t) => {
                let t = if t.is_nan() { 0.0 } else { t.max(0.0) };
                if t <= 0.0 {
                    return;
                }
                if f <= 0.0 {
                    let outer = self.contour(rect, r, 0.0, n, 1.0);
                    let inner = self.contour(rect, r, -t, n, 1.0);
                    self.ring(outer, inner, n);
                } else if t >= 2.0 * f {
                    let outer = self.contour(rect, r, -f, n, 1.0);
                    let inner = self.contour(rect, r, -t + f, n, 1.0);
                    self.ring(outer, inner, n);
                    let out_fade = self.contour(rect, r, f, n, 0.0);
                    self.ring(outer, out_fade, n);
                    let in_fade = self.contour(rect, r, -t - f, n, 0.0);
                    self.ring(inner, in_fade, n);
                } else {
                    // Thinner than the fade: a line at the band's middle,
                    // as strong as the band is thick.
                    let mid = -t / 2.0;
                    let line = self.contour(rect, r, mid, n, t / (2.0 * f));
                    let out_fade = self.contour(rect, r, mid + f, n, 0.0);
                    self.ring(line, out_fade, n);
                    let in_fade = self.contour(rect, r, mid - f, n, 0.0);
                    self.ring(line, in_fade, n);
                }
            }
        }
    }

    /// Triangles as point triples, with their fades: what a backend
    /// with only a triangle call draws. Triangles with no area are left
    /// out.
    pub fn triangles(&self) -> impl Iterator<Item = ([Vec2; 3], [f32; 3])> + '_ {
        self.indices.as_chunks::<3>().0.iter().filter_map(|tri| {
            let [a, b, c] = tri.map(usize::from);
            let p = [self.points[a], self.points[b], self.points[c]];
            let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
            (area.abs() > 1e-6).then_some((p, [self.alphas[a], self.alphas[b], self.alphas[c]]))
        })
    }

    /// The edge moved out by `by` (in when negative), as points from
    /// index returned on, clockwise on screen from the top of the left
    /// edge. `4 * (n + 1)` points.
    fn contour(&mut self, rect: Rect, radius: f32, by: f32, n: usize, alpha: f32) -> u16 {
        let start = self.points.len() as u16;
        // Grown (or shrunk, never past the middle) with the corners'
        // centres kept where they are.
        let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let x0 = (rect.x - by).min(cx);
        let y0 = (rect.y - by).min(cy);
        let x1 = (rect.x + rect.w + by).max(cx);
        let y1 = (rect.y + rect.h + by).max(cy);
        let r = (radius + by).max(0.0).min((x1 - x0).min(y1 - y0) * 0.5);
        let corners = [
            (Vec2::new(x0 + r, y0 + r), PI),
            (Vec2::new(x1 - r, y0 + r), PI + FRAC_PI_2),
            (Vec2::new(x1 - r, y1 - r), 0.0),
            (Vec2::new(x0 + r, y1 - r), FRAC_PI_2),
        ];
        for (centre, from) in corners {
            for i in 0..=n {
                let a = from + FRAC_PI_2 * i as f32 / n as f32;
                let (s, c) = a.sin_cos();
                self.points.push(centre + Vec2::new(c, s) * r);
                self.alphas.push(alpha);
            }
        }
        start
    }

    /// A fan from the middle of `rect` over the contour at `edge`.
    fn fan(&mut self, edge: u16, rect: Rect, n: usize) {
        let count = 4 * (n as u16 + 1);
        let centre = self.points.len() as u16;
        self.points
            .push(Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        self.alphas.push(self.alphas[edge as usize]);
        for i in 0..count {
            let next = (i + 1) % count;
            self.indices
                .extend_from_slice(&[centre, edge + i, edge + next]);
        }
    }

    /// The band between two contours of `n` pieces per corner.
    fn ring(&mut self, a: u16, b: u16, n: usize) {
        let count = 4 * (n as u16 + 1);
        for i in 0..count {
            let next = (i + 1) % count;
            let (a0, a1, b0, b1) = (a + i, a + next, b + i, b + next);
            self.indices.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(mesh: &RoundedMesh, alpha: f32) -> f32 {
        mesh.triangles()
            .filter(|(_, a)| a.iter().all(|v| (*v - alpha).abs() < 1e-6))
            .map(|(p, _)| (p[1] - p[0]).perp_dot(p[2] - p[0]).abs() / 2.0)
            .sum()
    }

    #[test]
    fn the_radius_is_kept_to_half_the_shorter_side() {
        let r = Rect::new(0.0, 0.0, 40.0, 10.0);
        assert_eq!(clamp_radius(r, 6.0), 5.0);
        assert_eq!(clamp_radius(r, 3.0), 3.0);
        assert_eq!(clamp_radius(r, -1.0), 0.0);
        assert_eq!(clamp_radius(r, f32::NAN), 0.0);
    }

    #[test]
    fn corners_get_more_pieces_as_they_grow() {
        assert_eq!(corner_segments(0.2), 1);
        assert!(corner_segments(6.0) >= 2);
        assert!(corner_segments(20.0) >= corner_segments(6.0));
        assert_eq!(corner_segments(10_000.0), MAX_CORNER_SEGMENTS);
    }

    #[test]
    fn a_fill_covers_the_rect_less_its_corners_once() {
        let rect = Rect::new(10.0, 20.0, 100.0, 40.0);
        let mesh = RoundedMesh::new(rect, 8.0, None, 0.0, 8);
        let expected = 100.0 * 40.0 - (4.0 - PI) * 64.0;
        // The pieces cut a little inside the curve.
        let got = area(&mesh, 1.0);
        assert!(got <= expected + 0.01 && got > expected - 2.0, "{got}");
        for p in &mesh.points {
            assert!(p.x >= 10.0 - 1e-4 && p.x <= 110.0 + 1e-4);
            assert!(p.y >= 20.0 - 1e-4 && p.y <= 60.0 + 1e-4);
        }
    }

    #[test]
    fn radius_zero_is_the_plain_rect() {
        let rect = Rect::new(0.0, 0.0, 30.0, 20.0);
        let mesh = RoundedMesh::new(rect, 0.0, None, 0.0, 4);
        assert!((area(&mesh, 1.0) - 600.0).abs() < 1e-3);
    }

    #[test]
    fn a_stroke_is_a_band_inside_the_edge() {
        let rect = Rect::new(0.0, 0.0, 50.0, 30.0);
        let mesh = RoundedMesh::new(rect, 0.0, Some(2.0), 0.0, 1);
        assert!((area(&mesh, 1.0) - (1500.0 - 46.0 * 26.0)).abs() < 1e-3);
        // Rounded: still inside, and thinner than the rect.
        let mesh = RoundedMesh::new(rect, 6.0, Some(1.0), 0.0, 4);
        let band = area(&mesh, 1.0);
        assert!(band > 0.0 && band < 2.0 * (50.0 + 30.0));
    }

    #[test]
    fn a_feather_fades_out_past_the_edge_and_keeps_the_area() {
        let rect = Rect::new(0.0, 0.0, 40.0, 40.0);
        let sharp = RoundedMesh::new(rect, 10.0, None, 0.0, 8);
        let soft = RoundedMesh::new(rect, 10.0, None, 0.5, 8);
        let outside = soft
            .points
            .iter()
            .zip(&soft.alphas)
            .filter(|(p, _)| p.x < 0.0 || p.y < 0.0 || p.x > 40.0 || p.y > 40.0);
        for (_, a) in outside {
            assert_eq!(*a, 0.0);
        }
        // The fade takes as much as it gives: the solid core and half the
        // band add up to the sharp shape.
        let core = area(&soft, 1.0);
        let band: f32 = soft
            .triangles()
            .filter(|(_, a)| a.contains(&0.0))
            .map(|(p, _)| (p[1] - p[0]).perp_dot(p[2] - p[0]).abs() / 2.0)
            .sum();
        assert!((core + band / 2.0 - area(&sharp, 1.0)).abs() < 1.0);
    }

    #[test]
    fn a_thin_feathered_stroke_is_one_faint_line() {
        let rect = Rect::new(0.0, 0.0, 20.0, 20.0);
        let mesh = RoundedMesh::new(rect, 4.0, Some(0.5), 0.5, 3);
        let strongest = mesh.alphas.iter().copied().fold(0.0, f32::max);
        assert!((strongest - 0.5).abs() < 1e-6);
    }

    #[test]
    fn nothing_for_an_empty_rect_or_stroke() {
        let empty = Rect::new(0.0, 0.0, 0.0, 10.0);
        assert!(
            RoundedMesh::new(empty, 4.0, None, 0.5, 4)
                .indices
                .is_empty()
        );
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(
            RoundedMesh::new(rect, 4.0, Some(0.0), 0.5, 4)
                .indices
                .is_empty()
        );
    }

    #[test]
    fn a_stroke_wider_than_the_rect_stays_inside_it() {
        let rect = Rect::new(0.0, 0.0, 10.0, 6.0);
        let mesh = RoundedMesh::new(rect, 3.0, Some(8.0), 0.0, 4);
        for p in &mesh.points {
            assert!(p.x >= -1e-4 && p.x <= 10.0 + 1e-4);
            assert!(p.y >= -1e-4 && p.y <= 6.0 + 1e-4);
        }
    }
}
