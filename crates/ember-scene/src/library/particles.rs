//! `Particles2D`: a pooled particle emitter (ADR-069, N3). Sparks,
//! smoke, embers, dust.

use super::canvas::canvas_item;
use crate::material::{MaterialParams, MaterialRef, MaterialSlot, Shading};
use crate::{DrawContext, Node, NodeContext, NodeId};
use ember_core::Color;
use ember_core::math::{Rect, Transform2D};
use ember_core::rng::Rng;
use ember_macros::Node;
use ember_servers::{BlendMode, Circle};
use glam::{Affine2, Vec2};

/// Emitted by a `one_shot` [`Particles2D`] when its last particle dies;
/// `node` is the emitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParticlesFinished {
    pub node: NodeId,
}

/// One live particle, in world space (or the node's, with
/// `local_coords`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    pub pos: Vec2,
    pub vel: Vec2,
    /// Seconds lived.
    pub age: f32,
}

/// Emits `rate` particles a second while `emitting`, never more than
/// `amount` alive at once (the pool is allocated once). Each leaves the
/// node's origin along `direction` (turned with the node), within
/// `spread` degrees either side, at `speed_min..speed_max`; then falls
/// with `gravity`, slows by `drag` per second, and fades from
/// `color_start` to `color_end` over `lifetime` seconds, drawn as a
/// circle of radius `size`.
///
/// Particles live in the world by default, so a moving emitter leaves a
/// trail; `local_coords` keeps them in the node's space instead.
/// A `one_shot` emitter fires all `amount` at once when it starts, then
/// stops, and emits [`ParticlesFinished`] when the last one dies. The
/// same `seed` gives the same particles.
#[derive(Node, Debug, Clone)]
#[class_name = "Particles2D"]
pub struct Particles2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// On: it sends out particles. Off: no new ones; those alive finish.
    #[export]
    pub emitting: bool,
    /// The most particles alive at once. A one-shot burst sends this many.
    #[export]
    pub amount: u32,
    /// How many particles it sends out a second.
    #[export]
    pub rate: f32,
    /// On: it sends one burst of amount particles, then stops and emits
    /// finished.
    #[export]
    pub one_shot: bool,
    /// How many seconds each particle lives.
    #[export]
    pub lifetime: f32,
    /// The way particles leave, turned with the node. (0, -1) is up.
    #[export]
    pub direction: Vec2,
    /// How far particles may stray from direction, in degrees either side.
    #[export]
    pub spread: f32,
    /// The slowest a particle leaves, in pixels a second.
    #[export]
    pub speed_min: f32,
    /// The fastest a particle leaves, in pixels a second.
    #[export]
    pub speed_max: f32,
    /// Pulls every particle, in pixels a second per second. (0, 98) falls down.
    #[export]
    pub gravity: Vec2,
    /// Slows particles down: the share of speed lost each second. 0 keeps their
    /// speed.
    #[export]
    pub drag: f32,
    /// Each particle's radius, in pixels.
    #[export]
    pub size: f32,
    /// A particle's colour when it is born.
    #[export]
    pub color_start: Color,
    /// A particle's colour when it dies. It fades there over its lifetime.
    #[export]
    pub color_end: Color,
    /// Picks the random pattern. The same seed gives the same particles each
    /// time.
    #[export]
    pub seed: u32,
    /// On: particles move with the node. Off: they stay in the world, so a
    /// moving emitter leaves a trail.
    #[export]
    pub local_coords: bool,
    #[export(enum = "Alpha,Add,Multiply,Screen")]
    pub blend: BlendMode,
    /// The shader it is drawn through: a built-in (outline, flash, dissolve,
    /// water, crt) or a project .eshader file. Empty: none.
    #[export]
    pub material: String,
    /// The values the scene gives the shader's parameters, by name. The others
    /// keep the shader's defaults.
    #[export]
    pub material_params: MaterialParams,
    #[export]
    pub visible: bool,
    #[export]
    pub z: f32,
    dots: Vec<Dot>,
    /// Fraction of a particle owed by the last frame.
    owed: f32,
    rng: Rng,
    /// A one-shot fired and is waiting for its last particle.
    shot: bool,
    material_slot: MaterialSlot,
}

impl Default for Particles2D {
    fn default() -> Self {
        Self {
            name: "Particles2D".into(),
            transform: Transform2D::IDENTITY,
            emitting: true,
            amount: 32,
            rate: 16.0,
            one_shot: false,
            lifetime: 1.0,
            direction: Vec2::NEG_Y,
            spread: 30.0,
            speed_min: 20.0,
            speed_max: 50.0,
            gravity: Vec2::ZERO,
            drag: 0.0,
            size: 2.0,
            color_start: Color::new(1.0, 0.8, 0.3, 1.0),
            color_end: Color::new(1.0, 0.3, 0.1, 0.0),
            seed: 1,
            local_coords: false,
            blend: BlendMode::Alpha,
            material: String::new(),
            material_params: MaterialParams::default(),
            visible: true,
            z: 0.0,
            dots: Vec::new(),
            owed: 0.0,
            rng: Rng::new(1),
            shot: false,
            material_slot: MaterialSlot::default(),
        }
    }
}

impl Particles2D {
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

    /// Builder: fire `amount` once, then stop.
    pub fn one_shot(mut self, amount: u32) -> Self {
        self.one_shot = true;
        self.amount = amount;
        self
    }

    /// Builder: up to `amount` alive, `rate` new ones a second.
    pub fn flowing(mut self, amount: u32, rate: f32) -> Self {
        self.amount = amount;
        self.rate = rate;
        self
    }

    /// The live particles.
    pub fn dots(&self) -> &[Dot] {
        &self.dots
    }

    pub fn alive(&self) -> usize {
        self.dots.len()
    }

    /// Clear every particle and start emitting again from `seed`.
    pub fn restart(&mut self) {
        self.dots.clear();
        self.owed = 0.0;
        self.rng = Rng::new(self.seed);
        self.shot = false;
        self.emitting = true;
    }

    /// Advance the particles `dt` seconds and emit new ones from `origin`
    /// (affine: the node's place in the space particles live in). `true`
    /// when a one-shot's last particle died in it.
    pub fn advance(&mut self, dt: f32, origin: Affine2) -> bool {
        let dt = dt.max(0.0);
        let damp = (1.0 - self.drag * dt).max(0.0);
        let life = self.lifetime.max(0.0);
        for d in &mut self.dots {
            d.age += dt;
            d.vel = (d.vel + self.gravity * dt) * damp;
            d.pos += d.vel * dt;
        }
        self.dots.retain(|d| d.age < life);

        let cap = self.amount as usize;
        if self.dots.capacity() < cap {
            self.dots.reserve_exact(cap - self.dots.len());
        }
        if self.emitting {
            let count = if self.one_shot {
                self.emitting = false;
                self.shot = true;
                cap
            } else {
                self.owed += self.rate.max(0.0) * dt;
                // A hair of slack, so 60 × (5 / 60) makes 5, not 4.9999.
                let whole = (self.owed + 1e-4).floor();
                self.owed = self.owed.max(whole);
                self.owed -= whole;
                whole as usize
            };
            for _ in 0..count.min(cap.saturating_sub(self.dots.len())) {
                let dot = self.spawn(origin);
                self.dots.push(dot);
            }
        }
        if self.shot && self.dots.is_empty() {
            self.shot = false;
            return true;
        }
        false
    }

    fn spawn(&mut self, origin: Affine2) -> Dot {
        let half = self.spread.to_radians() / 2.0;
        let turn = self.rng.next_f32_range(-half, half);
        let dir = origin
            .transform_vector2(self.direction)
            .try_normalize()
            .unwrap_or(Vec2::NEG_Y);
        let (lo, hi) = (
            self.speed_min.min(self.speed_max),
            self.speed_max.max(self.speed_min),
        );
        let speed = self.rng.next_f32_range(lo, hi);
        Dot {
            pos: origin.translation,
            vel: Vec2::from_angle(turn).rotate(dir) * speed,
            age: 0.0,
        }
    }

    /// The colour of a particle `age` seconds old.
    pub fn color_at(&self, age: f32) -> Color {
        let t = if self.lifetime > 0.0 {
            (age / self.lifetime).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let (a, b) = (self.color_start, self.color_end);
        if t >= 1.0 {
            return b;
        }
        Color::new(
            a.r + (b.r - a.r) * t,
            a.g + (b.g - a.g) * t,
            a.b + (b.b - a.b) * t,
            a.a + (b.a - a.a) * t,
        )
    }
}

impl Node for Particles2D {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn material(&self) -> Option<MaterialRef<'_>> {
        Some(MaterialRef {
            name: &self.material,
            params: &self.material_params,
            slot: &self.material_slot,
            shading: Shading::Layer(None),
        })
    }

    fn material_params_mut(&mut self) -> Option<&mut MaterialParams> {
        Some(&mut self.material_params)
    }

    fn blend(&self) -> BlendMode {
        self.blend
    }

    fn ready(&mut self, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        self.rng = Rng::new(self.seed);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        let origin = if self.local_coords {
            Affine2::IDENTITY
        } else {
            // Checked out while it runs: its place is its parent's plus
            // its own, by hand.
            let me = ctx.current_id();
            ctx.tree().parent_transform(me) * self.transform.to_affine()
        };
        if self.advance(dt, origin) {
            ctx.emit(ParticlesFinished {
                node: ctx.current_id(),
            });
        }
    }

    fn local_bounds(&self) -> Option<Rect> {
        let r = self.size.max(4.0);
        Some(Rect::new(-r, -r, r * 2.0, r * 2.0))
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn draw(&self, ctx: &mut DrawContext) {
        if self.dots.is_empty() {
            return;
        }
        let r = ctx.render();
        // World-space particles: undo the node's transform for them.
        let world = !self.local_coords;
        if world {
            let back = r.transform().inverse();
            r.push_transform(back);
        }
        // One batch for the whole emitter (v0.3 U5).
        let circles: Vec<Circle> = self
            .dots
            .iter()
            .map(|d| Circle::new(d.pos, self.size, self.color_at(d.age)))
            .collect();
        r.draw_circles(&circles);
        if world {
            r.pop_transform();
        }
    }
}

canvas_item!(Particles2D, color_start);
