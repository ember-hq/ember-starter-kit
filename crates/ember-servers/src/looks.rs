//! What v0.4 adds to a draw call: blend modes, sprite effects, off-screen
//! pictures, lights and their shadows (rounds L1 to L3, ADR-090,
//! ADR-101).
//!
//! Every method that takes one of these has a default in
//! [`RenderingServer`](crate::RenderingServer) that draws plainly, so a
//! backend without them still shows the game.

use ember_core::Color;
use ember_core::math::Rect;
use glam::Vec2;

/// How a draw is laid over what is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    /// Over it, by its alpha.
    #[default]
    Alpha,
    /// Added to it: glows, sparks, beams of light.
    Add,
    /// Multiplied with it: shade, tinted glass.
    Multiply,
    /// The inverse of multiply: it only lightens. Mist, lantern haze, a
    /// soft glow that never burns to white as Add can (v0.4.2).
    Screen,
}

impl BlendMode {
    /// The names a scene file uses (`#[export(enum)]`).
    pub const NAMES: [&'static str; 4] = ["Alpha", "Add", "Multiply", "Screen"];
}

impl ember_core::VariantValue for BlendMode {
    fn to_variant(&self) -> ember_core::Variant {
        ember_core::Variant::String(Self::NAMES[*self as usize].into())
    }

    fn from_variant(v: &ember_core::Variant) -> Option<Self> {
        match v.as_str()? {
            "Alpha" => Some(Self::Alpha),
            "Add" => Some(Self::Add),
            "Multiply" => Some(Self::Multiply),
            "Screen" => Some(Self::Screen),
            _ => None,
        }
    }
}

/// What [`draw_sprite_fx`](crate::RenderingServer::draw_sprite_fx) does
/// to a texture. [`SpriteFx::NONE`] is a plain sprite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteFx {
    /// Painted over the picture; its alpha is how much (1: a silhouette).
    pub flash: Color,
    /// A line one texture pixel wide around the picture; clear: none.
    pub outline: Color,
}

impl SpriteFx {
    pub const NONE: Self = Self {
        flash: Color::rgba(1.0, 1.0, 1.0, 0.0),
        outline: Color::rgba(1.0, 1.0, 1.0, 0.0),
    };

    pub fn is_none(&self) -> bool {
        self.flash.a <= 0.0 && self.outline.a <= 0.0
    }
}

impl Default for SpriteFx {
    fn default() -> Self {
        Self::NONE
    }
}

/// Which off-screen picture: a backend keeps one of each, and makes it
/// again when its size changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picture {
    /// The game's canvas, one picture pixel per canvas unit (sharp
    /// pixels, L1).
    Canvas,
}

/// One light, in world (camera) space, drawn on the dark of
/// [`draw_lights`](crate::RenderingServer::draw_lights).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub center: Vec2,
    /// Where the light has faded to nothing.
    pub radius: f32,
    pub color: Color,
    /// 1 shows the picture as painted at the centre; more makes the
    /// bright middle wider.
    pub energy: f32,
    /// The way a beam points, in radians (0 is +x, clockwise on screen).
    pub direction: f32,
    /// The beam's width in radians; a full turn or more is a round light.
    pub spread: f32,
    /// How much of the beam's width fades at its edges, 0..1.
    pub softness: f32,
    /// Whether what casts a shadow stops it (ADR-101).
    pub shadows: bool,
    /// How big the light looks to what casts its shadows, in world
    /// units: 0 gives sharp edges, more a soft edge that widens away
    /// from the caster ([`Outlines::penumbrae`], ADR-105).
    pub blur: f32,
}

impl Light {
    /// True for a light that shines all around.
    pub fn is_round(&self) -> bool {
        self.spread >= std::f32::consts::TAU - 1e-3
    }

    /// The square it can reach.
    pub fn bounds(&self) -> Rect {
        let r = self.radius.max(0.0);
        Rect::new(self.center.x - r, self.center.y - r, r * 2.0, r * 2.0)
    }

    /// The fan that draws it: around the centre, each direction (radians)
    /// and how strong the light is that way (0..1). Neighbours make one
    /// triangle with the centre. Empty for a light that shows nothing.
    pub fn fan(&self) -> Vec<(f32, f32)> {
        if self.radius <= 0.0 || self.energy <= 0.0 || self.spread <= 0.0 {
            return Vec::new();
        }
        if self.is_round() {
            const SIDES: usize = 32;
            return (0..=SIDES)
                .map(|i| (std::f32::consts::TAU * i as f32 / SIDES as f32, 1.0))
                .collect();
        }
        let half = self.spread / 2.0;
        let soft = half * self.softness.clamp(0.0, 1.0);
        let from = self.direction - half;
        let mut out = Vec::new();
        if soft > 0.0 {
            out.push((from, 0.0));
        }
        let full = self.spread - soft * 2.0;
        let steps = ((full / 0.2).ceil() as usize).max(1);
        for i in 0..=steps {
            out.push((from + soft + full * i as f32 / steps as f32, 1.0));
        }
        if soft > 0.0 {
            out.push((from + self.spread, 0.0));
        }
        out
    }
}

/// Outlines in world space: what casts a light's shadows, given with
/// each light to [`draw_lights`](crate::RenderingServer::draw_lights),
/// and the shadows themselves ([`Outlines::shadows`], ADR-101), which
/// are always convex. Kept in one list, so a map of a thousand tiles is
/// two vectors, not a thousand.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outlines {
    points: Vec<Vec2>,
    /// Where each outline ends in `points`.
    ends: Vec<u32>,
}

impl Outlines {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a closed outline, its corners in order either way round:
    /// convex or not (an `Occluder2D`, ADR-105), but not crossing itself.
    /// Fewer than three corners, or no area, adds nothing.
    pub fn push(&mut self, corners: impl IntoIterator<Item = Vec2>) {
        let start = self.points.len();
        self.points.extend(corners);
        let new = &mut self.points[start..];
        let area: f32 = (0..new.len())
            .map(|i| new[i].perp_dot(new[(i + 1) % new.len()]))
            .sum();
        if new.len() < 3 || !area.is_finite() || area.abs() < 1e-6 {
            self.points.truncate(start);
            return;
        }
        // One way round for all: the inside is where `(b - a).perp_dot(p
        // - a)` is positive, clockwise on a screen whose y points down.
        if area < 0.0 {
            new.reverse();
        }
        self.ends.push(self.points.len() as u32);
    }

    /// Add one edge of something solid, the solid side on its right as
    /// seen on the screen (where `(b - a).perp_dot(p - a)` is positive):
    /// the face of a wall of tiles, whose cells inside give none.
    pub fn push_edge(&mut self, a: Vec2, b: Vec2) {
        if a != b && a.is_finite() && b.is_finite() {
            self.points.extend([a, b]);
            self.ends.push(self.points.len() as u32);
        }
    }

    /// How many outlines (and edges).
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.ends.clear();
    }

    /// Each outline's corners; two for an edge alone.
    pub fn iter(&self) -> impl Iterator<Item = &[Vec2]> + '_ {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        starts
            .zip(self.ends.iter().copied())
            .map(|(a, b)| &self.points[a as usize..b as usize])
    }

    /// The shadows these outlines cast from a light at `center` that
    /// reaches `radius`: one convex piece behind each edge that faces
    /// away from it, out past `radius`. An outline is lit on the side
    /// that faces the light, as a wall is, and dark behind; one with the
    /// light inside it casts nothing (a lamp set in a wall). An outline
    /// that is not convex casts right too: whatever is behind it is
    /// behind the last face a ray from the light leaves it through.
    pub fn shadows(&self, center: Vec2, radius: f32) -> Outlines {
        let mut out = Outlines::new();
        if radius <= 0.0 {
            return out;
        }
        for outline in self.iter() {
            let n = outline.len();
            // An edge alone is not closed: it has one side.
            let count = if n == 2 { 1 } else { n };
            let edges = (0..count).map(|i| (outline[i], outline[(i + 1) % n]));
            if n > 2 && inside(outline, center) {
                continue;
            }
            for (a, b) in edges {
                if (b - a).perp_dot(center - a) <= 0.0 || segment_distance(center, a, b) >= radius {
                    continue;
                }
                cast(center, radius, a, b, &mut out);
            }
        }
        out
    }
}

/// The widest a shadow's soft edge opens, in radians (about 34°).
pub const MAX_BLUR: f32 = 0.6;

impl Outlines {
    /// The soft edges of the shadows from a light at `center` that
    /// reaches `radius` and looks `size` units big (ADR-105): one thin
    /// wedge outside each side of a shadow, from the corner that casts
    /// it, `[corner, on the hard edge, out in the light]`. Across a
    /// wedge the light goes from none at the hard edge to all at the
    /// outer side, so the edge widens with distance from the caster, as
    /// under a lamp that is not a point. A wedge's angle is
    /// `atan(size / distance)` from the light to the corner, at most
    /// [`MAX_BLUR`].
    ///
    /// A closed outline gives wedges only at its silhouette, the corners
    /// between a face that casts and one that does not; an edge alone
    /// (a wall's face) gives one at each end, and where it meets another
    /// face that casts, that face's shadow covers it. Empty for a sharp
    /// light.
    pub fn penumbrae(&self, center: Vec2, radius: f32, size: f32) -> Vec<[Vec2; 3]> {
        let mut out = Vec::new();
        if radius <= 0.0 || size.is_nan() || size <= 0.0 {
            return out;
        }
        // The light is on the face's inner side: the face turns away
        // from it, as in `shadows`.
        let away = |a: Vec2, b: Vec2| (b - a).perp_dot(center - a) > 0.0;
        let casts = |a: Vec2, b: Vec2| away(a, b) && segment_distance(center, a, b) < radius;
        for outline in self.iter() {
            let n = outline.len();
            if n == 2 {
                let (a, b) = (outline[0], outline[1]);
                if casts(a, b) {
                    wedges(center, radius, size, (a, true), (b, true), &mut out);
                }
                continue;
            }
            if inside(outline, center) {
                continue;
            }
            for i in 0..n {
                let (a, b) = (outline[i], outline[(i + 1) % n]);
                if !casts(a, b) {
                    continue;
                }
                let before = outline[(i + n - 1) % n];
                let after = outline[(i + 2) % n];
                let ends = ((a, !away(before, a)), (b, !away(b, after)));
                wedges(center, radius, size, ends.0, ends.1, &mut out);
            }
        }
        out
    }
}

/// The wedges at the ends of the casting edge `a`–`b` that are asked
/// for, each turned away from the edge's shadow.
fn wedges(
    center: Vec2,
    radius: f32,
    size: f32,
    (a, at_a): (Vec2, bool),
    (b, at_b): (Vec2, bool),
    out: &mut Vec<[Vec2; 3]>,
) {
    let (da, db) = (a - center, b - center);
    // Turning from a's ray towards b's goes into the shadow.
    let into = if da.perp_dot(db) >= 0.0 { 1.0 } else { -1.0 };
    for (corner, ray, turn, wanted) in [(a, da, -into, at_a), (b, db, into, at_b)] {
        let distance = ray.length();
        if !wanted || distance <= 1e-6 {
            continue;
        }
        let angle = (size / distance).atan().min(MAX_BLUR);
        // Every lit point is within `radius + distance` of the corner:
        // the wedge's far side is out past that, even at its middle.
        let far = (radius + distance) / (angle / 2.0).cos() + 1.0;
        let dir = ray / distance;
        let outer = Vec2::from_angle(turn * angle).rotate(dir);
        out.push([corner, corner + dir * far, corner + outer * far]);
    }
}

/// True if `p` is inside the closed outline, convex or not: a ray
/// from it crosses the outline an odd number of times.
fn inside(outline: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    let mut j = outline.len() - 1;
    for (i, a) in outline.iter().enumerate() {
        let b = outline[j];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// How far `p` is from the segment `a`–`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// The shadow of the edge `a`–`b` from `center`: the edge, then points
/// on the rays through its ends, far enough out that the piece covers
/// all the light reaches behind it. Steps of at most a quarter turn keep
/// the far side outside the light's circle.
fn cast(center: Vec2, radius: f32, a: Vec2, b: Vec2, out: &mut Outlines) {
    let (da, db) = (a - center, b - center);
    let far = 2.0 * radius.max(da.length()).max(db.length());
    let from = db.y.atan2(db.x);
    let turn = db.perp_dot(da).atan2(db.dot(da));
    let steps = ((turn.abs() / std::f32::consts::FRAC_PI_2).ceil() as usize).max(1);
    let rim = (0..=steps).map(|i| {
        let angle = from + turn * i as f32 / steps as f32;
        center + Vec2::from_angle(angle) * far
    });
    out.push([a, b].into_iter().chain(rim));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_core::VariantValue;

    #[test]
    fn every_blend_reads_back_from_its_name() {
        for (i, name) in BlendMode::NAMES.iter().enumerate() {
            let mode = BlendMode::from_variant(&ember_core::Variant::String((*name).into()))
                .unwrap_or_else(|| panic!("{name}"));
            assert_eq!(mode as usize, i);
            assert_eq!(
                mode.to_variant(),
                ember_core::Variant::String((*name).into())
            );
        }
        assert_eq!(BlendMode::NAMES[3], "Screen");
    }

    fn beam(spread: f32, softness: f32) -> Light {
        Light {
            center: Vec2::ZERO,
            radius: 10.0,
            color: Color::WHITE,
            energy: 1.0,
            direction: 1.0,
            spread,
            softness,
            shadows: false,
            blur: 0.0,
        }
    }

    fn square(x: f32, y: f32, size: f32) -> [Vec2; 4] {
        [
            Vec2::new(x, y),
            Vec2::new(x, y + size),
            Vec2::new(x + size, y + size),
            Vec2::new(x + size, y),
        ]
    }

    /// True if `p` is inside one of `pieces` (convex, one way round).
    fn shaded(pieces: &Outlines, p: Vec2) -> bool {
        pieces
            .iter()
            .any(|o| (0..o.len()).all(|i| (o[(i + 1) % o.len()] - o[i]).perp_dot(p - o[i]) >= 0.0))
    }

    #[test]
    fn outlines_turn_one_way_and_drop_what_has_no_area() {
        let mut o = Outlines::new();
        o.push(square(0.0, 0.0, 1.0));
        o.push([Vec2::ZERO, Vec2::X]);
        o.push([Vec2::ZERO, Vec2::X, Vec2::X * 2.0]);
        assert_eq!(o.len(), 1);
        let first = o.iter().next().unwrap();
        assert_eq!(first.len(), 4);
        assert!((first[1] - first[0]).perp_dot(Vec2::splat(0.5) - first[0]) > 0.0);
    }

    #[test]
    fn a_box_shades_what_is_behind_it_and_not_its_own_face() {
        let mut o = Outlines::new();
        o.push(square(10.0, -1.0, 2.0));
        let pieces = o.shadows(Vec2::ZERO, 30.0);
        assert!(!pieces.is_empty());
        assert!(shaded(&pieces, Vec2::new(20.0, 0.0)), "behind it");
        assert!(shaded(&pieces, Vec2::new(29.0, 0.5)), "out to the radius");
        assert!(!shaded(&pieces, Vec2::new(5.0, 0.0)), "before it");
        assert!(!shaded(&pieces, Vec2::new(10.5, 0.0)), "its lit face");
        assert!(!shaded(&pieces, Vec2::new(20.0, 10.0)), "beside its shadow");
        assert!(shaded(
            &o.shadows(Vec2::new(11.0, 10.0), 30.0),
            Vec2::new(11.0, -10.0)
        ));
    }

    #[test]
    fn a_light_close_to_a_long_wall_is_stopped_all_along_it() {
        let mut o = Outlines::new();
        o.push([
            Vec2::new(-100.0, 1.0),
            Vec2::new(100.0, 1.0),
            Vec2::new(100.0, 2.0),
            Vec2::new(-100.0, 2.0),
        ]);
        let pieces = o.shadows(Vec2::ZERO, 50.0);
        for x in [-45.0, -10.0, 0.0, 10.0, 45.0] {
            assert!(shaded(&pieces, Vec2::new(x, 4.0)), "under the wall at {x}");
        }
        assert!(!shaded(&pieces, Vec2::new(0.0, -10.0)));
    }

    #[test]
    fn an_edge_alone_casts_only_from_its_solid_side() {
        let mut o = Outlines::new();
        o.push_edge(Vec2::new(-5.0, 10.0), Vec2::new(5.0, 10.0));
        o.push_edge(Vec2::ZERO, Vec2::ZERO);
        assert_eq!(o.len(), 1);
        assert!(
            o.shadows(Vec2::ZERO, 30.0).is_empty(),
            "the light is on its open side"
        );
        let pieces = o.shadows(Vec2::new(0.0, 20.0), 30.0);
        assert!(shaded(&pieces, Vec2::new(0.0, 5.0)));
        assert!(!shaded(&pieces, Vec2::new(0.0, 15.0)));
    }

    #[test]
    fn a_light_inside_an_outline_or_out_of_reach_casts_nothing() {
        let mut o = Outlines::new();
        o.push(square(-1.0, -1.0, 2.0));
        assert!(o.shadows(Vec2::ZERO, 30.0).is_empty(), "a lamp in a wall");
        assert!(o.shadows(Vec2::new(100.0, 0.0), 30.0).is_empty(), "too far");
        assert!(o.shadows(Vec2::new(5.0, 0.0), 0.0).is_empty(), "no light");
    }

    #[test]
    fn an_outline_that_is_not_convex_casts_from_its_far_faces() {
        // An L: the arm along the top, the leg down the left.
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(30.0, 0.0),
            Vec2::new(30.0, 10.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(10.0, 30.0),
            Vec2::new(0.0, 30.0),
        ];
        let mut o = Outlines::new();
        o.push(l);
        let first = o.iter().next().unwrap().to_vec();
        assert_eq!(first.len(), 6, "kept whole");
        // A lamp in the notch: the arm shades above, the leg to the left.
        let lamp = Vec2::new(20.0, 20.0);
        let pieces = o.shadows(lamp, 60.0);
        assert!(shaded(&pieces, Vec2::new(20.0, -10.0)), "above the arm");
        assert!(shaded(&pieces, Vec2::new(-10.0, 20.0)), "left of the leg");
        assert!(!shaded(&pieces, Vec2::new(40.0, 40.0)), "the open side");
        assert!(!shaded(&pieces, Vec2::new(15.0, 15.0)), "the notch itself");
        assert!(!shaded(&pieces, Vec2::new(25.0, 5.0)), "the arm's lit face");
        // A lamp inside the L, in the arm or the leg, casts nothing.
        assert!(o.shadows(Vec2::new(25.0, 5.0), 60.0).is_empty());
        assert!(o.shadows(Vec2::new(5.0, 25.0), 60.0).is_empty());
        // In the notch, it is outside even if the box around it is not.
        assert!(!inside(&first, lamp));
    }

    /// How much light the wedge lets through at `p`, as the renderer
    /// works it out: its uv is (0, 0) at the corner, (0, 1) on the hard
    /// edge and (1, 1) out in the light, and the light is `u / v`.
    fn through(w: &[Vec2; 3], p: Vec2) -> Option<f32> {
        let [c, hard, soft] = *w;
        let det = (hard - c).perp_dot(soft - c);
        let s = (p - c).perp_dot(soft - c) / det;
        let t = (hard - c).perp_dot(p - c) / det;
        (s >= 0.0 && t >= 0.0 && s + t <= 1.0).then(|| t / (s + t))
    }

    #[test]
    fn a_box_gets_a_soft_edge_outside_each_side_of_its_shadow() {
        let mut o = Outlines::new();
        o.push(square(10.0, -1.0, 2.0));
        let center = Vec2::ZERO;
        let wedges = o.penumbrae(center, 30.0, 2.0);
        assert_eq!(wedges.len(), 2, "one each side: {wedges:?}");
        let hard = o.shadows(center, 30.0);
        for w in &wedges {
            // From a corner of the box, along the hard edge, out of it.
            assert!(o.iter().next().unwrap().contains(&w[0]));
            assert!((w[1] - w[0]).perp_dot(w[0] - center).abs() < 1e-3);
            let mid_out = w[0] + (w[2] - w[0]) * 0.5;
            assert!(!shaded(&hard, mid_out), "the soft side is in the light");
            // Just across its hard side, the hard shadow goes on.
            let mid_hard = w[0] + (w[1] - w[0]) * 0.5;
            let across = mid_hard + (mid_hard - mid_out).normalize() * 0.5;
            assert!(shaded(&hard, across), "{w:?}");
            // None of the light on the hard side, all on the soft one.
            let near = |a: Vec2, b: Vec2| w[0] + (a - w[0]) * 0.5 * 0.99 + (b - w[0]) * 0.5 * 0.01;
            assert!(through(w, near(w[1], w[2])).unwrap() < 0.02);
            assert!(through(w, near(w[2], w[1])).unwrap() > 0.98);
            // It reaches past the light, and its angle is atan(2 / 10).
            assert!(w[1].distance(center) > 30.0 && w[2].distance(center) > 30.0);
            let angle = (w[1] - w[0]).angle_between(w[2] - w[0]).abs();
            let expect = (2.0 / w[0].length()).atan();
            assert!((angle - expect).abs() < 1e-3, "{angle} {expect}");
        }
        // The two wedges turn opposite ways, away from each other.
        assert!(wedges[0][2].y * wedges[1][2].y < 0.0);
        assert!(o.penumbrae(center, 30.0, 0.0).is_empty(), "a sharp light");
        assert!(
            o.penumbrae(Vec2::new(11.0, 0.0), 30.0, 2.0).is_empty(),
            "inside"
        );
    }

    #[test]
    fn a_soft_edge_opens_no_wider_than_its_limit_and_walls_get_both_ends() {
        let mut o = Outlines::new();
        o.push_edge(Vec2::new(5.0, 1.0), Vec2::new(-5.0, 1.0));
        let wedges = o.penumbrae(Vec2::ZERO, 30.0, 100.0);
        assert_eq!(wedges.len(), 2, "both ends of a lone face");
        for w in &wedges {
            let angle = (w[1] - w[0]).angle_between(w[2] - w[0]).abs();
            assert!((angle - MAX_BLUR).abs() < 1e-4, "{angle}");
        }
        assert!(
            o.penumbrae(Vec2::new(0.0, 5.0), 30.0, 2.0).is_empty(),
            "its open side"
        );
        assert!(
            o.penumbrae(Vec2::new(0.0, -100.0), 30.0, 2.0).is_empty(),
            "too far"
        );
    }

    #[test]
    fn a_beam_fans_around_its_direction_and_fades_at_its_edges() {
        let fan = beam(1.0, 0.5).fan();
        let (first, last) = (fan[0], *fan.last().unwrap());
        assert!((first.0 - 0.5).abs() < 1e-5 && first.1 == 0.0);
        assert!((last.0 - 1.5).abs() < 1e-5 && last.1 == 0.0);
        assert!(fan.windows(2).all(|w| w[1].0 >= w[0].0));
        assert!(fan.iter().any(|(_, s)| *s == 1.0));
    }

    #[test]
    fn a_round_light_closes_and_a_dead_one_draws_nothing() {
        let fan = beam(std::f32::consts::TAU, 0.0).fan();
        assert!((fan.last().unwrap().0 - fan[0].0 - std::f32::consts::TAU).abs() < 1e-4);
        assert!(beam(0.0, 0.0).fan().is_empty());
        let mut off = beam(1.0, 0.0);
        off.energy = 0.0;
        assert!(off.fan().is_empty());
    }
}
