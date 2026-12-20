//! `Path2D` and `PathFollow2D`: a line of points, and a node that rides
//! it (ADR-069, N3). Patrols, moving platforms, conveyor items.

use crate::{DrawContext, Node, NodeContext, NodeId};
use ember_core::Color;
use ember_core::math::{Rect, Transform2D};
use ember_macros::Node;
use glam::Vec2;

/// Emitted by a [`PathFollow2D`] that is not `looping` when it reaches
/// either end of its path; `node` is the follower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathEnded {
    pub node: NodeId,
}

/// A polyline in the node's own space: `points` in order, back to the
/// first when `closed`. Draws nothing in the game unless `draw_in_game`
/// (a debug line `width` wide in `color`); the editor shows its box.
/// [`PathFollow2D`] children move along it.
#[derive(Node, Debug, Clone)]
#[class_name = "Path2D"]
pub struct Path2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    /// The path's points in order, in the node's own space. Followers ride from
    /// the first to the last.
    #[export]
    pub points: Vec<Vec2>,
    /// On: the path goes from the last point back to the first.
    #[export]
    pub closed: bool,
    /// On: the line shows in the game too, for testing. The editor always shows
    /// it.
    #[export]
    pub draw_in_game: bool,
    /// The line's colour, when draw_in_game is on.
    #[export]
    pub color: Color,
    /// The line's width in pixels, when draw_in_game is on.
    #[export]
    pub width: f32,
}

impl Default for Path2D {
    fn default() -> Self {
        Self {
            name: "Path2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            points: Vec::new(),
            closed: false,
            draw_in_game: false,
            color: Color::new(0.4, 0.8, 1.0, 1.0),
            width: 2.0,
        }
    }
}

impl Path2D {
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

    /// Builder: join the last point back to the first.
    pub fn closed(mut self) -> Self {
        self.closed = true;
        self
    }

    /// Each segment, in order (the closing one last when `closed`).
    fn segments(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        let n = self.points.len();
        let closing = (self.closed && n > 2).then(|| (self.points[n - 1], self.points[0]));
        self.points.windows(2).map(|w| (w[0], w[1])).chain(closing)
    }

    /// The path's length; `0` with fewer than two points.
    pub fn length(&self) -> f32 {
        self.segments().map(|(a, b)| a.distance(b)).sum()
    }

    /// The point `distance` along the path (clamped to it) and the
    /// direction of travel there, in radians (`0` = +X). One point: that
    /// point, angle 0. No points: `None`.
    pub fn sample(&self, distance: f32) -> Option<(Vec2, f32)> {
        let first = *self.points.first()?;
        let mut left = distance.max(0.0);
        let mut last = None;
        for (a, b) in self.segments() {
            let len = a.distance(b);
            if len <= f32::EPSILON {
                continue;
            }
            let angle = (b - a).to_angle();
            if left <= len {
                return Some((a + (b - a) * (left / len), angle));
            }
            left -= len;
            last = Some((b, angle));
        }
        Some(last.unwrap_or((first, 0.0)))
    }
}

impl Node for Path2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    fn local_bounds(&self) -> Option<Rect> {
        let first = *self.points.first()?;
        let (lo, hi) = self
            .points
            .iter()
            .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        Some(Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y))
    }

    fn draw(&self, ctx: &mut DrawContext) {
        if !self.draw_in_game {
            return;
        }
        for (a, b) in self.segments() {
            ctx.render().draw_line(a, b, self.width, self.color);
        }
    }
}

/// Rides its parent [`Path2D`]: each frame `progress` (pixels along the
/// path) grows by `speed` × dt and the node is placed there, turned to
/// the direction of travel when `rotates`. A `looping` follower wraps
/// around; otherwise it stops at an end (a negative speed runs back) and
/// emits [`PathEnded`] once. Children ride with it. Without a `Path2D`
/// parent it stays where it is.
#[derive(Node, Debug, Clone)]
#[class_name = "PathFollow2D"]
pub struct PathFollow2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// Off: hidden with everything under it, in the game and the editor.
    /// It still runs, moves and collides.
    #[export]
    pub visible: bool,
    /// How far along its path it is, in pixels from the first point.
    #[export]
    pub progress: f32,
    /// How fast it moves along the path, in pixels a second. Negative runs
    /// back.
    #[export]
    pub speed: f32,
    /// On: it turns to face the way it moves.
    #[export]
    pub rotates: bool,
    /// On: it starts over at the other end. Off: it stops at an end and emits
    /// path_ended.
    #[export]
    pub looping: bool,
    ended: bool,
}

impl Default for PathFollow2D {
    fn default() -> Self {
        Self {
            name: "PathFollow2D".into(),
            visible: true,
            transform: Transform2D::IDENTITY,
            progress: 0.0,
            speed: 0.0,
            rotates: true,
            looping: true,
            ended: false,
        }
    }
}

impl PathFollow2D {
    /// A looping follower moving `speed` pixels per second.
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// Builder: stop at the ends and emit [`PathEnded`].
    pub fn once(mut self) -> Self {
        self.looping = false;
        self
    }

    /// Builder: keep the rotation it has.
    pub fn upright(mut self) -> Self {
        self.rotates = false;
        self
    }

    /// `progress` as a share of `path`'s length, `0..=1`.
    pub fn progress_ratio(&self, path: &Path2D) -> f32 {
        let len = path.length();
        if len <= 0.0 {
            0.0
        } else {
            (self.progress / len).clamp(0.0, 1.0)
        }
    }

    /// Move `dt` along `path` and take the place there. `true` when it
    /// reached an end this step (not looping).
    pub fn advance(&mut self, dt: f32, path: &Path2D) -> bool {
        let len = path.length();
        let mut ended = false;
        if len > 0.0 {
            self.progress += self.speed * dt;
            if self.looping {
                self.progress = self.progress.rem_euclid(len);
            } else {
                self.progress = self.progress.clamp(0.0, len);
                let at_end = (self.speed > 0.0 && self.progress >= len)
                    || (self.speed < 0.0 && self.progress <= 0.0);
                // Once per arrival; turning back re-arms it.
                ended = at_end && !self.ended;
                self.ended = at_end;
            }
        }
        if let Some((pos, angle)) = path.sample(self.progress) {
            self.transform.position = pos;
            if self.rotates {
                self.transform.rotation = angle;
            }
        }
        ended
    }

    fn step(&mut self, dt: f32, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        let Some(parent) = ctx.tree().parent(me) else {
            return;
        };
        let Some(path) = ctx.tree().get_as::<Path2D>(parent) else {
            return;
        };
        let path = path.clone();
        if self.advance(dt, &path) {
            ctx.emit(PathEnded { node: me });
        }
    }
}

impl Node for PathFollow2D {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    fn ready(&mut self, ctx: &mut NodeContext) {
        self.step(0.0, ctx);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.step(dt, ctx);
    }
}
