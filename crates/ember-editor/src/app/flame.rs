//! The living flame (v0.4 D7.6): Ember's logo, drawn from shapes, not
//! the icon sheet, so it stays crisp at any size and can move.
//!
//! Three nested flame outlines, each filled with a top-to-bottom
//! gradient, over a soft glow. The colours are the palette's
//! `flame_outer`, `flame_mid`, `flame_core` (each layer's deepest
//! colour; its top is the next layer's) and `flame_glow`.
//!
//! How it moves is [`FlameMotion`]: a slow, faint breath in the top bar
//! while editing, a gentle flicker there while a game plays, and the full
//! animation on
//! the start screen (layers swaying at their own speeds, a breathing
//! core, a pulsing glow and a spark now and then). With
//! `appearance.reduce_motion` on in the editor's settings it never moves.
//!
//! Moving costs next to nothing: four batches of about 200 triangles in
//! all, and the editor draws them anyway. What a moving flame could cost
//! is the frames themselves, and the editor draws fewer while nobody
//! touches it (`app::pace`): the breath then runs at 30 frames a second,
//! which its slow curves hide.
//!
//! The shapes are the approved logo's paths on a 20-unit grid, flattened
//! and cut into triangles once ([`layers`]); each frame only moves their
//! corners and hands them to `draw_triangles`, which blends the corner
//! colours into the gradients.

use super::atlas::editor_control;
use super::style::{self, mix};
use ember_core::Color;
use ember_core::math::Rect;
use ember_servers::ColorVertex;
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How the flame moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlameMotion {
    /// Not moving: the app icon, and everywhere with less motion asked.
    #[default]
    Still,
    /// A slow, faint breath: the top bar while editing. Alive, but never
    /// pulling the eye from the work.
    Breath,
    /// A small sway and breath, no sparks: the top bar while a game plays.
    Flicker,
    /// Everything: the start screen.
    Full,
}

/// One flame layer: its outline as triangles in the 20-unit grid, its
/// box, and its colours at the top and the bottom of that box.
#[derive(Debug, Clone)]
pub struct Layer {
    pub triangles: Vec<Vec2>,
    pub top: f32,
    pub bottom: f32,
    pub centre_x: f32,
}

/// A point on a cubic Bézier.
fn cubic(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t)
}

/// An outline from `start`: cubics `(c1, c2, end)` and, at `arc_after`,
/// the lower half of a circle about `arc` (centre, radius) from its right
/// end to its left one, flattened into points (the start not repeated).
fn outline(start: Vec2, before: &[[Vec2; 3]], arc: (Vec2, f32), after: &[[Vec2; 3]]) -> Vec<Vec2> {
    const STEPS: usize = 10;
    let mut pts = vec![start];
    let mut at = start;
    let curves = |pts: &mut Vec<Vec2>, at: &mut Vec2, list: &[[Vec2; 3]]| {
        for [c1, c2, end] in list {
            for i in 1..=STEPS {
                pts.push(cubic(*at, *c1, *c2, *end, i as f32 / STEPS as f32));
            }
            *at = *end;
        }
    };
    curves(&mut pts, &mut at, before);
    let (centre, r) = arc;
    const ARC: usize = 16;
    for i in 1..=ARC {
        // Right (angle 0) to left (π) through the bottom (y down).
        let a = std::f32::consts::PI * i as f32 / ARC as f32;
        pts.push(centre + Vec2::new(a.cos(), a.sin()) * r);
    }
    at = centre - Vec2::new(r, 0.0);
    curves(&mut pts, &mut at, after);
    // The last point closes onto the first.
    if pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) < 1e-3 {
        pts.pop();
    }
    pts
}

/// Twice the signed area (positive: counter-clockwise in y-up terms).
fn area2(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum()
}

fn cross(o: Vec2, a: Vec2, b: Vec2) -> f32 {
    (a - o).perp_dot(b - o)
}

fn inside_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// A simple polygon cut into triangles by clipping ears: three points a
/// triangle, all wound alike.
pub fn triangulate(points: &[Vec2]) -> Vec<Vec2> {
    let mut idx: Vec<usize> = (0..points.len()).collect();
    if area2(points) < 0.0 {
        idx.reverse();
    }
    let mut out = Vec::with_capacity(points.len().saturating_sub(2) * 3);
    let mut guard = 0;
    while idx.len() > 3 && guard < points.len() * points.len() {
        guard += 1;
        let n = idx.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (
                points[idx[(i + n - 1) % n]],
                points[idx[i]],
                points[idx[(i + 1) % n]],
            );
            if cross(a, b, c) <= 0.0 {
                return false;
            }
            idx.iter()
                .map(|&j| points[j])
                .filter(|&p| p != a && p != b && p != c)
                .all(|p| !inside_triangle(p, a, b, c))
        });
        // A degenerate corner: drop it rather than loop.
        let i = ear.unwrap_or(0);
        let n = idx.len();
        out.extend([
            points[idx[(i + n - 1) % n]],
            points[idx[i]],
            points[idx[(i + 1) % n]],
        ]);
        idx.remove(i);
    }
    if idx.len() == 3 {
        out.extend(idx.iter().map(|&j| points[j]));
    }
    out
}

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn layer(points: Vec<Vec2>) -> Layer {
    let (top, bottom) = points
        .iter()
        .fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
    let (l, r) = points
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, r), p| (l.min(p.x), r.max(p.x)));
    Layer {
        triangles: triangulate(&points),
        top,
        bottom,
        centre_x: (l + r) / 2.0,
    }
}

/// The three layers, outermost first, made once.
pub fn layers() -> &'static [Layer; 3] {
    static LAYERS: OnceLock<[Layer; 3]> = OnceLock::new();
    LAYERS.get_or_init(|| {
        let outer = outline(
            v(10.0, 1.4),
            &[[v(13.0, 4.8), v(16.4, 7.4), v(16.4, 11.8)]],
            (v(10.0, 11.8), 6.4),
            &[
                [v(3.6, 8.8), v(5.5, 7.1), v(7.0, 5.2)],
                [v(7.2, 7.2), v(8.0, 8.3), v(9.2, 8.7)],
                [v(9.0, 6.2), v(9.3, 3.7), v(10.0, 1.4)],
            ],
        );
        let mid = outline(
            v(10.2, 5.2),
            &[[v(12.2, 7.5), v(14.6, 9.3), v(14.6, 12.4)]],
            (v(10.0, 12.4), 4.6),
            &[
                [v(5.4, 10.3), v(6.7, 9.1), v(7.8, 7.8)],
                [v(8.0, 9.1), v(8.6, 9.8), v(9.4, 10.1)],
                [v(9.3, 8.4), v(9.6, 6.7), v(10.2, 5.2)],
            ],
        );
        let core = outline(
            v(10.1, 9.6),
            &[[v(11.6, 11.0), v(12.9, 12.2), v(12.9, 13.9)]],
            (v(10.0, 13.9), 2.9),
            &[[v(7.1, 12.4), v(8.6, 11.3), v(10.1, 9.6)]],
        );
        [layer(outer), layer(mid), layer(core)]
    })
}

/// One layer's pose: a skew (radians, as CSS `skewX`), a scale and an
/// opacity, about the bottom centre of its box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub skew: f32,
    pub scale: Vec2,
    pub alpha: f32,
}

impl Pose {
    pub const REST: Self = Self {
        skew: 0.0,
        scale: Vec2::ONE,
        alpha: 1.0,
    };
}

/// Smooth in and out between two keyframes, as CSS's `ease-in-out`.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The value at phase `p` (0..1) of `keys` `(at, value)`, eased between.
fn keyframes<const N: usize>(keys: &[(f32, [f32; N])], p: f32) -> [f32; N] {
    let p = p.rem_euclid(1.0);
    for w in keys.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if p >= a && p <= b {
            let t = if b > a { ease((p - a) / (b - a)) } else { 0.0 };
            let mut out = [0.0; N];
            for i in 0..N {
                out[i] = va[i] + (vb[i] - va[i]) * t;
            }
            return out;
        }
    }
    keys.last().map_or([0.0; N], |k| k.1)
}

/// The three layers' poses and the glow's strength at `time` seconds.
/// `amount` scales every movement: 1 for the full animation, less for a
/// flicker, 0 at rest.
pub fn poses(time: f32, amount: f32) -> ([Pose; 3], f32) {
    if amount <= 0.0 {
        return ([Pose::REST; 3], 1.0);
    }
    let deg = |d: f32| d.to_radians();
    // [skew°, scale x, scale y, opacity], the approved keyframes.
    let outer = keyframes(
        &[
            (0.0, [0.0, 1.0, 1.0, 1.0]),
            (0.20, [-3.0, 1.0, 1.03, 1.0]),
            (0.45, [2.5, 1.0, 0.98, 1.0]),
            (0.70, [-1.5, 1.0, 1.04, 1.0]),
            (1.0, [0.0, 1.0, 1.0, 1.0]),
        ],
        time / 2.6,
    );
    let mid = keyframes(
        &[
            (0.0, [0.0, 1.0, 1.0, 1.0]),
            (0.30, [4.0, 1.04, 0.96, 1.0]),
            (0.60, [-3.0, 0.97, 1.05, 1.0]),
            (1.0, [0.0, 1.0, 1.0, 1.0]),
        ],
        time / 1.9,
    );
    let core = keyframes(
        &[
            (0.0, [0.0, 1.0, 1.0, 1.0]),
            (0.35, [0.0, 0.92, 1.08, 0.92]),
            (0.65, [0.0, 1.06, 0.95, 1.0]),
            (1.0, [0.0, 1.0, 1.0, 1.0]),
        ],
        time / 1.3,
    );
    let pose = |k: [f32; 4]| Pose {
        skew: deg(k[0]) * amount,
        scale: Vec2::ONE + (Vec2::new(k[1], k[2]) - Vec2::ONE) * amount,
        alpha: 1.0 + (k[3] - 1.0) * amount,
    };
    let glow = keyframes(&[(0.0, [0.55]), (0.5, [0.8]), (1.0, [0.55])], time / 2.2)[0];
    let glow = 1.0 + (glow / 0.8 - 1.0) * amount;
    ([pose(outer), pose(mid), pose(core)], glow)
}

/// A spark: where it starts (grid units), how far it drifts sideways,
/// its size and its delay in the 2.4 s cycle.
const SPARKS: [(Vec2, f32, f32, f32); 3] = [
    (Vec2::new(9.8, 4.0), -1.0, 0.4, 0.2),
    (Vec2::new(11.2, 5.6), 1.2, 0.4, 1.1),
    (Vec2::new(9.0, 6.2), -0.4, 0.3, 1.8),
];
const SPARK_CYCLE: f32 = 2.4;

/// The sparks at `time`: centre, radius and opacity, in grid units.
pub fn sparks(time: f32) -> Vec<(Vec2, f32, f32)> {
    SPARKS
        .iter()
        .filter_map(|&(at, dx, size, delay)| {
            if time < delay {
                return None;
            }
            let p = ((time - delay) / SPARK_CYCLE).rem_euclid(1.0);
            // ease-out on the way up; fades in over the first tenth.
            let rise = 1.0 - (1.0 - p) * (1.0 - p);
            let alpha = if p < 0.1 {
                p / 0.1
            } else {
                1.0 - (p - 0.1) / 0.9
            };
            let scale = 1.0 - 0.7 * rise;
            Some((
                at + Vec2::new(dx * rise, -3.4 * rise),
                size * 0.5 * scale,
                alpha.clamp(0.0, 1.0),
            ))
        })
        .collect()
}

/// The flame's colours, top and bottom of each layer, from the palette.
/// Each layer is deeper at its tip and hotter at its base, so the flame
/// glows from its heart: a red-orange rim, a golden middle and a core
/// that turns almost white where it burns hottest.
pub fn layer_colors(p: &style::EditorTheme) -> [(Color, Color); 3] {
    [
        (p.flame_outer, mix(p.flame_outer, p.flame_mid, 0.75)),
        (
            mix(p.flame_mid, p.flame_outer, 0.15),
            mix(p.flame_mid, p.flame_core, 0.7),
        ),
        (p.flame_core, mix(p.flame_core, Color::WHITE, 0.8)),
    ]
}

/// Draw the flame in the 20-unit box `rect` (square or not: it is
/// centred, `rect`'s shorter side 20 units), posed as `motion` asks at
/// `time` seconds.
pub fn draw_flame(
    r: &mut dyn ember_servers::RenderingServer,
    rect: Rect,
    motion: FlameMotion,
    time: f32,
) {
    let side = rect.w.min(rect.h);
    if side <= 0.0 {
        return;
    }
    let k = side / 20.0;
    let origin = Vec2::new(
        rect.x + (rect.w - side) / 2.0,
        rect.y + (rect.h - side) / 2.0,
    );
    let at = |p: Vec2| origin + p * k;
    let p = style::palette();
    // How much it moves, and how fast (the breath a little slower).
    let (amount, speed) = match motion {
        FlameMotion::Still => (0.0, 1.0),
        FlameMotion::Breath => (0.4, 0.75),
        FlameMotion::Flicker => (0.55, 1.0),
        FlameMotion::Full => (1.0, 1.0),
    };
    let (poses, glow) = poses(time * speed, amount);

    // The glow: a warm halo round the flame's heart, bright in the
    // middle and fading smoothly to clear (a fan and one ring between).
    let mut tris = Vec::new();
    let centre = Vec2::new(10.0, 12.5);
    let radii = Vec2::new(9.0, 9.0);
    let g = mix(p.flame_glow, p.flame_outer, 0.25);
    let alpha = (p.flame_glow.a * glow).min(1.0);
    let shade = |a: f32| Color::new(g.r, g.g, g.b, a);
    let (inner, middle, rim) = (shade(alpha), shade(alpha * 0.45), shade(0.0));
    const RING: usize = 32;
    const MID: f32 = 0.5;
    for i in 0..RING {
        let a0 = std::f32::consts::TAU * i as f32 / RING as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / RING as f32;
        let e = |a: f32, f: f32| centre + Vec2::new(a.cos(), a.sin()) * radii * f;
        let (m0, m1, o0, o1) = (e(a0, MID), e(a1, MID), e(a0, 1.0), e(a1, 1.0));
        tris.extend([
            ColorVertex::new(at(centre), inner),
            ColorVertex::new(at(m0), middle),
            ColorVertex::new(at(m1), middle),
            ColorVertex::new(at(m0), middle),
            ColorVertex::new(at(o0), rim),
            ColorVertex::new(at(o1), rim),
            ColorVertex::new(at(m0), middle),
            ColorVertex::new(at(o1), rim),
            ColorVertex::new(at(m1), middle),
        ]);
    }
    r.draw_triangles(&tris);

    let colors = layer_colors(&p);
    for ((layer, pose), (top, bottom)) in layers().iter().zip(poses).zip(colors) {
        let pivot = Vec2::new(layer.centre_x, layer.bottom);
        let span = (layer.bottom - layer.top).max(1e-3);
        let tan = pose.skew.tan();
        let verts: Vec<ColorVertex> = layer
            .triangles
            .iter()
            .map(|&pt| {
                let t = ((pt.y - layer.top) / span).clamp(0.0, 1.0);
                let mut c = mix(top, bottom, t);
                c.a *= pose.alpha;
                let d = pt - pivot;
                let scaled = d * pose.scale;
                let moved = pivot + Vec2::new(scaled.x + tan * scaled.y, scaled.y);
                ColorVertex::new(at(moved), c)
            })
            .collect();
        r.draw_triangles(&verts);
    }

    // Sparks: all of them on the start screen; in the top bar now and
    // then one, fainter, on the breath's slower clock.
    let sparks_now = match motion {
        FlameMotion::Still => Vec::new(),
        FlameMotion::Full => sparks(time),
        FlameMotion::Breath | FlameMotion::Flicker => sparks(time * speed)
            .into_iter()
            .take(1)
            .map(|(c, radius, alpha)| (c, radius, alpha * 0.8))
            .collect(),
    };
    // Golden, so a small one reads as an ember and not a stray pixel.
    let spark = mix(p.flame_core, Color::WHITE, 0.15);
    for (c, radius, alpha) in sparks_now {
        let color = Color::new(spark.r, spark.g, spark.b, alpha);
        r.draw_circle(at(c), (radius * k).max(0.6), color);
    }
}

/// Seconds since the flame first drew: every flame moves on one clock.
fn now() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// `appearance.reduce_motion` in the settings of `dir`, read again at
/// most once a second, so a change in Editor Settings applies at once.
pub fn motion_reduced(dir: Option<&std::path::Path>) -> bool {
    type Seen = Option<(Instant, Option<PathBuf>, bool)>;
    static SEEN: Mutex<Seen> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = dir.map(std::path::Path::to_path_buf);
    if let Some((at, d, on)) = seen.as_ref()
        && at.elapsed() < Duration::from_secs(1)
        && *d == dir
    {
        return *on;
    }
    let on = dir
        .as_deref()
        .is_some_and(|d| crate::prefs::EditorSettings::load(d).reduce_motion());
    *seen = Some((Instant::now(), dir, on));
    on
}

/// The flame as a control: `size` square, posed by `motion` (still when
/// the settings in `prefs_dir` ask for less motion).
pub struct FlameMark {
    name: String,
    base: ControlBase,
    pub size: f32,
    pub motion: FlameMotion,
    pub prefs_dir: Option<PathBuf>,
}

impl FlameMark {
    pub fn new(size: f32) -> Self {
        Self {
            name: "FlameMark".into(),
            base: ControlBase::new(),
            size,
            motion: FlameMotion::Still,
            prefs_dir: None,
        }
    }

    pub fn with_motion(mut self, motion: FlameMotion) -> Self {
        self.motion = motion;
        self
    }

    /// Read `appearance.reduce_motion` from the settings in `dir`.
    pub fn with_prefs(mut self, dir: Option<PathBuf>) -> Self {
        self.prefs_dir = dir;
        self
    }

    /// The motion drawn now: none when the settings reduce it.
    pub fn shown_motion(&self) -> FlameMotion {
        if self.motion == FlameMotion::Still || motion_reduced(self.prefs_dir.as_deref()) {
            FlameMotion::Still
        } else {
            self.motion
        }
    }
}

editor_control!(FlameMark, "EditorFlameMark");

impl Control for FlameMark {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, _m: &Measure) -> Vec2 {
        Vec2::splat(self.size).max(self.min_size())
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let box_ = Rect::new(
            r.x + (r.w - self.size) / 2.0,
            r.y + (r.h - self.size) / 2.0,
            self.size,
            self.size,
        );
        draw_flame(ui.render(), box_, self.shown_motion(), now());
    }
}

ember_ui::control_node!(FlameMark);

#[cfg(test)]
mod tests {
    use super::*;
    use ember_servers::{MockRenderer, RecordedCall, RenderingServer};

    fn area(tris: &[Vec2]) -> f32 {
        tris.chunks(3)
            .map(|t| cross(t[0], t[1], t[2]).abs() / 2.0)
            .sum()
    }

    #[test]
    fn ear_clipping_covers_a_concave_polygon_once() {
        // An L: area 3.
        let l = [
            v(0.0, 0.0),
            v(2.0, 0.0),
            v(2.0, 1.0),
            v(1.0, 1.0),
            v(1.0, 2.0),
            v(0.0, 2.0),
        ];
        let tris = triangulate(&l);
        assert_eq!(tris.len(), 12);
        assert!((area(&tris) - 3.0).abs() < 1e-4);
        let mut back = l;
        back.reverse();
        assert!((area(&triangulate(&back)) - 3.0).abs() < 1e-4);
    }

    #[test]
    fn the_layers_nest_and_their_triangles_fill_their_outlines() {
        let [outer, mid, core] = layers();
        for l in layers() {
            assert!(l.triangles.len() >= 30 && l.triangles.len().is_multiple_of(3));
            assert!(l.triangles.iter().all(|p| (0.0..=20.0).contains(&p.x)));
        }
        assert!(outer.top < mid.top && mid.top < core.top);
        assert!(area(&outer.triangles) > area(&mid.triangles));
        assert!(area(&mid.triangles) > area(&core.triangles));
        // The outer flame is about 12.8 wide and 17 tall, with a notch.
        let a = area(&outer.triangles);
        assert!((80.0..140.0).contains(&a), "{a}");
    }

    #[test]
    fn at_rest_nothing_moves_and_the_animation_stays_small() {
        assert_eq!(poses(1.7, 0.0), ([Pose::REST; 3], 1.0));
        for i in 0..60 {
            let t = i as f32 * 0.1;
            let (full, glow) = poses(t, 1.0);
            let (flicker, _) = poses(t, 0.45);
            for (f, s) in full.iter().zip(&flicker) {
                assert!(f.skew.abs() <= 4.0f32.to_radians() + 1e-4);
                assert!(s.skew.abs() <= f.skew.abs() + 1e-6);
                assert!((0.9..=1.1).contains(&f.scale.x) && (0.9..=1.1).contains(&f.scale.y));
            }
            assert!((0.6..=1.01).contains(&glow), "{glow}");
        }
        assert!(sparks(0.0).is_empty(), "none before their delay");
        assert!(
            sparks(2.0)
                .iter()
                .all(|(c, _, a)| c.y < 7.0 && (0.0..=1.0).contains(a))
        );
    }

    #[test]
    fn the_breath_moves_less_than_the_flicker_and_never_rests_still() {
        let rect = Rect::new(0.0, 0.0, 40.0, 40.0);
        let corners = |motion, t| {
            let mut r = MockRenderer::new();
            r.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
            draw_flame(&mut r, rect, motion, t);
            r.take_calls()
                .into_iter()
                .filter_map(|c| match c {
                    RecordedCall::DrawTriangles { vertices, .. } => Some(vertices),
                    _ => None,
                })
                .skip(1)
                .flatten()
                .map(|v| v.pos)
                .collect::<Vec<_>>()
        };
        // The farthest any corner strays from rest over a few seconds.
        let stray = |motion| {
            let rest = corners(FlameMotion::Still, 0.0);
            (0..40)
                .map(|i| {
                    let posed = corners(motion, i as f32 * 0.1);
                    rest.iter()
                        .zip(&posed)
                        .map(|(a, b)| a.distance(*b))
                        .fold(0.0, f32::max)
                })
                .fold(0.0, f32::max)
        };
        let (breath, flicker) = (stray(FlameMotion::Breath), stray(FlameMotion::Flicker));
        assert!(breath > 0.1, "it moves: {breath}");
        assert!(breath < flicker, "{breath} < {flicker}");
        assert!(breath < 2.5, "gentle at 40 px: {breath}");
    }

    #[test]
    fn the_flame_draws_a_glow_three_layers_and_sparks_unless_still() {
        let rect = Rect::new(10.0, 20.0, 40.0, 40.0);
        let calls = |motion| {
            let mut r = MockRenderer::new();
            r.begin_frame(Rect::new(0.0, 0.0, 200.0, 200.0));
            draw_flame(&mut r, rect, motion, 2.0);
            r.take_calls()
        };
        let still = calls(FlameMotion::Still);
        let batches: Vec<_> = still
            .iter()
            .filter_map(|c| match c {
                RecordedCall::DrawTriangles { vertices, .. } => Some(vertices),
                _ => None,
            })
            .collect();
        assert_eq!(batches.len(), 4, "glow and three layers");
        // Inside the box (the glow may spill a little, as on the board).
        for b in &batches[1..] {
            assert!(b.iter().all(|v| rect.contains(v.pos)));
        }
        // Hot at the heart: each layer's base is lighter than its tip,
        // and the core's base lightest of all.
        let p = style::palette();
        let light = |c: Color| c.r + c.g + c.b;
        let colors = layer_colors(&p);
        for (top, bottom) in colors {
            assert!(light(bottom) > light(top));
        }
        assert!(light(colors[2].1) > light(colors[1].1));
        assert!(light(colors[1].1) > light(colors[0].1));
        assert!(
            !still
                .iter()
                .any(|c| matches!(c, RecordedCall::DrawCircle { .. }))
        );
        let full = calls(FlameMotion::Full);
        assert!(
            full.iter()
                .any(|c| matches!(c, RecordedCall::DrawCircle { .. }))
        );
    }

    #[test]
    fn reduce_motion_comes_from_the_settings_file() {
        let dir = std::env::temp_dir().join(format!("ember-flame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            crate::prefs::path_in(&dir),
            r#"{"appearance": {"reduce_motion": true}}"#,
        )
        .unwrap();
        let mark = FlameMark::new(16.0)
            .with_motion(FlameMotion::Full)
            .with_prefs(Some(dir.clone()));
        assert_eq!(mark.shown_motion(), FlameMotion::Still);
        let free = FlameMark::new(16.0).with_motion(FlameMotion::Flicker);
        assert_eq!(free.shown_motion(), FlameMotion::Flicker);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
