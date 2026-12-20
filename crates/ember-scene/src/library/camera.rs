//! `Camera2D` and the world view it gives the tree (ADR-069).

use crate::fx::ScreenShake;
use crate::{Node, NodeContext};
use ember_core::math::{Rect, Transform2D};
use ember_macros::Node;
use ember_servers::Camera2d;
use glam::Vec2;

/// What the world looks like through a [`Camera2D`]: the world point at
/// the centre of the canvas, the zoom, the area the view keeps to, and a
/// shake offset. [`NodeTree::draw`](crate::NodeTree::draw) turns it into
/// a [`Camera2d`] for the canvas being drawn ([`Self::camera`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldView {
    pub center: Vec2,
    /// Canvas pixels per world unit, `> 0`.
    pub zoom: f32,
    /// The world rect the view stays inside, if any.
    pub limits: Option<Rect>,
    /// Added after the limits, in world units.
    pub shake: Vec2,
}

impl WorldView {
    pub fn centered_on(center: Vec2) -> Self {
        Self {
            center,
            zoom: 1.0,
            limits: None,
            shake: Vec2::ZERO,
        }
    }

    /// The centre after the limits: on each axis, kept far enough inside
    /// them that the view shows nothing beyond, or in their middle when
    /// they are smaller than the view.
    pub fn clamped_center(&self, canvas: Vec2) -> Vec2 {
        let Some(l) = self.limits else {
            return self.center;
        };
        let half = canvas / self.zoom.max(f32::MIN_POSITIVE) / 2.0;
        let axis = |c: f32, min: f32, len: f32, half: f32| {
            if len <= half * 2.0 {
                min + len / 2.0
            } else {
                c.clamp(min + half, min + len - half)
            }
        };
        Vec2::new(
            axis(self.center.x, l.x, l.w, half.x),
            axis(self.center.y, l.y, l.h, half.y),
        )
    }

    /// The camera that shows this view on a `canvas`-sized canvas.
    pub fn camera(&self, canvas: Vec2) -> Camera2d {
        let zoom = self.zoom.max(f32::MIN_POSITIVE);
        let center = self.clamped_center(canvas) + self.shake;
        Camera2d::at(center - canvas / zoom / 2.0).with_zoom(zoom)
    }
}

/// Moves the world view. Each frame it looks at its target — the node at
/// `follow` (a path from the camera, such as `"../Player"`), or its own
/// place when `follow` is empty — gliding there at `smoothing` (per
/// second; `0` snaps), and shows it at the centre of the canvas,
/// `zoom` times bigger, moved by `offset`. With `limits` on, the view
/// stays inside `limit_min`..`limit_max`. [`Self::shake`] shakes it.
///
/// Only a camera with `current` on moves the view (the last one to run
/// wins). The UI is not moved: `UiRoot` draws in screen space. Without a
/// current camera the world is drawn as before, unmoved.
#[derive(Node, Debug, Clone)]
#[class_name = "Camera2D"]
pub struct Camera2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// On: this camera moves the view. Only one camera should be current.
    #[export]
    pub current: bool,
    /// How much bigger the world looks: 1 is normal, 2 is twice as big.
    #[export]
    pub zoom: f32,
    /// Moves the view from what it follows, in world pixels.
    #[export]
    pub offset: Vec2,
    /// The node to keep in the middle, as a path from the camera (../Player).
    /// Empty: the camera's own place.
    #[export]
    pub follow: String,
    /// How fast the view glides to its target, per second. 0 snaps at once;
    /// around 5 is a soft follow.
    #[export]
    pub smoothing: f32,
    /// On: the view stays inside limit_min and limit_max.
    #[export]
    pub limits: bool,
    /// The top-left corner the view may show, in world pixels, when limits is
    /// on.
    #[export]
    pub limit_min: Vec2,
    /// The bottom-right corner the view may show, in world pixels, when limits
    /// is on.
    #[export]
    pub limit_max: Vec2,
    center: Option<Vec2>,
    shake: ScreenShake,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            name: "Camera2D".into(),
            transform: Transform2D::IDENTITY,
            current: true,
            zoom: 1.0,
            offset: Vec2::ZERO,
            follow: String::new(),
            smoothing: 0.0,
            limits: false,
            limit_min: Vec2::ZERO,
            limit_max: Vec2::new(1024.0, 1024.0),
            center: None,
            shake: ScreenShake::new(),
        }
    }
}

impl Camera2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Builder: follow the node at `path` (from the camera).
    pub fn following(mut self, path: &str) -> Self {
        self.follow = path.into();
        self
    }

    /// Builder: keep the view inside `min`..`max`.
    pub fn limited(mut self, min: Vec2, max: Vec2) -> Self {
        self.limits = true;
        self.limit_min = min;
        self.limit_max = max;
        self
    }

    /// Shake the view up to `intensity` world units, fading over
    /// `duration` seconds, unless a stronger shake is running.
    pub fn shake(&mut self, intensity: f32, duration: f32) {
        self.shake.trigger(intensity, duration);
    }

    pub fn is_shaking(&self) -> bool {
        self.shake.is_active()
    }

    /// The world point the camera looks at (before limits and shake),
    /// once it has run.
    pub fn center(&self) -> Option<Vec2> {
        self.center
    }

    /// The view this camera gives, before limits and shake are applied
    /// by the canvas size.
    pub fn view(&self) -> Option<WorldView> {
        let center = self.center? + self.offset;
        let limits = self.limits.then(|| {
            let (a, b) = (self.limit_min, self.limit_max);
            Rect::new(a.x, a.y, (b.x - a.x).max(0.0), (b.y - a.y).max(0.0))
        });
        Some(WorldView {
            center,
            zoom: self.zoom,
            limits,
            shake: Vec2::ZERO,
        })
    }

    /// The world point the camera aims at this frame.
    fn target(&self, ctx: &mut NodeContext) -> Vec2 {
        if !self.follow.is_empty()
            && let Some(id) = ctx.find(&self.follow)
        {
            return ctx.tree().global_position(id);
        }
        // The camera is checked out of the tree while it runs: its own
        // transform is added to its parent's by hand.
        let me = ctx.current_id();
        ctx.tree()
            .parent_transform(me)
            .transform_point2(self.transform.position)
    }

    fn publish(&mut self, ctx: &mut NodeContext) {
        if !self.current {
            return;
        }
        let shake = self.shake.offset();
        if let Some(mut view) = self.view() {
            view.shake = shake;
            ctx.tree().set_view(Some(view));
        }
    }
}

impl Node for Camera2D {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.center = Some(self.target(ctx));
        self.publish(ctx);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let target = self.target(ctx);
        let center = match self.center {
            Some(c) if self.smoothing > 0.0 => {
                c + (target - c) * (1.0 - (-self.smoothing * dt).exp())
            }
            _ => target,
        };
        self.center = Some(center);
        self.shake.tick(dt);
        self.publish(ctx);
    }
}
