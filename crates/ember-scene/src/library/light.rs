//! `Darkness2D`, `Light2D` and `Occluder2D`: rooms in the dark, and
//! shadows (v0.4 L3, ADR-090, ADR-101, ADR-105).

use crate::{DrawContext, Node};
use ember_core::Color;
use ember_core::math::{Rect, Transform2D};
use ember_macros::Node;
use ember_servers::{Light, Outlines};
use glam::{Affine2, Vec2};

/// Darkens everything drawn before it, down to `color`, except where a
/// [`Light2D`] shines: one per scene is enough.
///
/// What it darkens is a question of `z`: nodes of the world with a lower
/// `z` (and those before it in the tree at the same one) are in the dark;
/// nodes above it, and `CanvasLayer`s (a HUD), stay bright. White changes
/// nothing, black hides what no light reaches.
#[derive(Node, Debug, Clone)]
#[class_name = "Darkness2D"]
pub struct Darkness2D {
    name: String,
    /// What no light reaches turns this colour. White changes nothing,
    /// black hides it.
    #[export]
    pub color: Color,
    #[export]
    pub visible: bool,
    #[export]
    pub z: f32,
}

impl Default for Darkness2D {
    fn default() -> Self {
        Self {
            name: "Darkness2D".into(),
            color: Color::rgb(0.2, 0.22, 0.4),
            visible: true,
            z: 50.0,
        }
    }
}

impl Darkness2D {
    pub fn new(color: Color) -> Self {
        Self {
            color,
            ..Self::default()
        }
    }
}

impl Node for Darkness2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn darkness(&self) -> Option<Color> {
        Some(self.color)
    }
}

/// A light in a room darkened by a [`Darkness2D`]; without one it shows
/// nothing.
///
/// It fades from its origin to `radius`, in `color`. `energy` 1 shows the
/// picture as painted at the centre; more makes the bright part wider.
/// `spread` is how wide it shines, in degrees: 360 all around, less for a
/// beam along the node's +x (turn it with `rotation`), whose sides fade
/// over `softness` (0 to 1) of its width. A negative place in `z` does
/// not matter: a light shines on everything the darkness covers.
///
/// With `shadows` on, what casts a shadow stops it (ADR-101): a
/// `TileMap`'s colliding tiles, a `Shape2D` or `CollisionShape2D` with
/// `casts_shadow`, and an [`Occluder2D`] (ADR-105). Each costs a little,
/// so it is off until asked for; `tree.set_shadows(false)` turns every
/// one off at once. `shadow_blur` softens their edges (ADR-105): how big
/// the lamp looks to what casts the shadow, in units. 0, the default,
/// gives sharp edges; with more, each edge is a soft band that widens
/// away from the caster.
#[derive(Node, Debug, Clone)]
#[class_name = "Light2D"]
pub struct Light2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// The colour of the light.
    #[export]
    pub color: Color,
    /// How bright it is. 1 shows things as painted at the centre; more
    /// makes the bright part wider.
    #[export]
    pub energy: f32,
    /// How far it reaches, in pixels, fading to nothing at the edge.
    #[export]
    pub radius: f32,
    /// How wide it shines, in degrees: 360 all around, less for a beam
    /// along the node's +x. Turn the beam with `rotation`.
    #[export]
    pub spread: f32,
    /// How much of a beam's width fades at its sides, from 0 (a hard
    /// edge) to 1.
    #[export]
    pub softness: f32,
    /// On, walls, shapes and occluders that cast a shadow stop this
    /// light. Off until asked for: each shadow costs a little.
    #[export]
    pub shadows: bool,
    /// Softens the shadows' edges: how big the lamp looks, in pixels.
    /// 0 gives sharp edges.
    #[export]
    pub shadow_blur: f32,
    #[export]
    pub visible: bool,
}

impl Default for Light2D {
    fn default() -> Self {
        Self {
            name: "Light2D".into(),
            transform: Transform2D::IDENTITY,
            color: Color::WHITE,
            energy: 1.0,
            radius: 64.0,
            spread: 360.0,
            softness: 0.3,
            shadows: false,
            shadow_blur: 0.0,
            visible: true,
        }
    }
}

impl Light2D {
    pub fn new(radius: f32, color: Color) -> Self {
        Self {
            radius,
            color,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// The light in world space, `space` being the node's own.
    fn shine(&self, space: Affine2) -> Light {
        let m = space.matrix2;
        let scale = m.x_axis.length().max(m.y_axis.length());
        Light {
            center: space.translation,
            radius: self.radius * scale,
            color: self.color,
            energy: self.energy * self.color.a,
            direction: m.x_axis.y.atan2(m.x_axis.x),
            spread: self.spread.to_radians(),
            softness: self.softness,
            shadows: self.shadows,
            blur: self.shadow_blur.max(0.0) * scale,
        }
    }
}

impl Node for Light2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    /// A small square on the origin, so the light can be picked in the
    /// editor without covering what it shines on.
    fn local_bounds(&self) -> Option<Rect> {
        Some(Rect::new(-8.0, -8.0, 16.0, 16.0))
    }

    fn light(&self, space: Affine2) -> Option<Light> {
        Some(self.shine(space))
    }

    fn draw(&self, _ctx: &mut DrawContext) {}
}

/// A shape that only stops light (v0.4 L3b, ADR-105): a closed polygon
/// of `points` in the node's own space, moved, turned and scaled by its
/// `transform`. The game does not draw it; the editor shows its outline
/// and lets its points be dragged. For a shadow no sprite or shape gives:
/// a roof's edge, a slanted beam, a rock drawn on the background.
///
/// The points may go round either way and need not make a convex shape,
/// but the outline must not cross itself. Fewer than three points, or
/// points in a line, cast nothing. Like a wall, it is lit on the faces
/// that look at a light and dark behind; a light inside it casts nothing
/// from it. Hide it (`visible`) to let the light through.
#[derive(Node, Debug, Clone)]
#[class_name = "Occluder2D"]
pub struct Occluder2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// The corners of the shape that stops light, in the node's own
    /// space. The outline must not cross itself.
    #[export]
    pub points: Vec<Vec2>,
    #[export]
    pub visible: bool,
}

impl Default for Occluder2D {
    /// A 32-unit square round its origin, so a new one shows and casts.
    fn default() -> Self {
        Self {
            name: "Occluder2D".into(),
            transform: Transform2D::IDENTITY,
            points: vec![
                Vec2::new(-16.0, -16.0),
                Vec2::new(16.0, -16.0),
                Vec2::new(16.0, 16.0),
                Vec2::new(-16.0, 16.0),
            ],
            visible: true,
        }
    }
}

impl Occluder2D {
    pub fn new(points: Vec<Vec2>) -> Self {
        Self {
            points,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }
}

impl Node for Occluder2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    fn casts_shadow(&self) -> bool {
        self.points.len() >= 3
    }

    fn occluders(&self, space: Affine2, light: &Light, out: &mut Outlines) {
        let corners: Vec<Vec2> = self
            .points
            .iter()
            .map(|p| space.transform_point2(*p))
            .collect();
        push_within(&corners, light.bounds(), out);
    }

    /// The points' box, for picking and the selection's outline.
    fn local_bounds(&self) -> Option<Rect> {
        let first = *self.points.first()?;
        let (lo, hi) = self
            .points
            .iter()
            .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        Some(Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y))
    }

    fn draw(&self, _ctx: &mut DrawContext) {}
}

/// Add `rect` (in the space `space` maps to the world) to `out` if it
/// may reach into `area`.
pub(crate) fn rect_occluder(space: Affine2, rect: Rect, area: Rect, out: &mut Outlines) {
    let corners = [
        Vec2::new(rect.x, rect.y),
        Vec2::new(rect.x + rect.w, rect.y),
        Vec2::new(rect.x + rect.w, rect.y + rect.h),
        Vec2::new(rect.x, rect.y + rect.h),
    ]
    .map(|p| space.transform_point2(p));
    push_within(&corners, area, out);
}

/// Add a polygon of `sides` corners on a circle of `radius` round the
/// origin, the first at `start` radians, if it may reach into `area`.
pub(crate) fn round_occluder(
    space: Affine2,
    radius: f32,
    sides: u32,
    start: f32,
    area: Rect,
    out: &mut Outlines,
) {
    let sides = sides.clamp(3, 64);
    let corners: Vec<Vec2> = (0..sides)
        .map(|i| {
            let angle = start + std::f32::consts::TAU * i as f32 / sides as f32;
            space.transform_point2(Vec2::from_angle(angle) * radius)
        })
        .collect();
    push_within(&corners, area, out);
}

/// How many sides a circle's shadow takes: enough that its edge looks
/// round.
pub(crate) const CIRCLE_SIDES: u32 = 24;

fn push_within(corners: &[Vec2], area: Rect, out: &mut Outlines) {
    let (min, max) = corners.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    );
    let apart =
        max.x < area.x || max.y < area.y || min.x > area.x + area.w || min.y > area.y + area.h;
    if !apart {
        out.push(corners.iter().copied());
    }
}
