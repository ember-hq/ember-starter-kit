//! Easing curves and value tweens (ADR-057).
//!
//! [`Ease`] maps raw progress `t ∈ [0, 1]` to eased progress; every curve
//! starts at 0 and ends at 1. [`Tween<T>`] moves a value of any [`Lerp`]
//! type (`f32`, `Vec2`, `Color`) from `from` to `to` over `duration`
//! seconds, after an optional `delay`, once, looping, or back and forth.
//! Pure: no node, no server, no clock of its own — the caller ticks it.
//!
//! ```
//! use ember_scene::tween::{Ease, Tween};
//! use glam::Vec2;
//!
//! // A panel sliding in from the left.
//! let mut slide = Tween::new(Vec2::new(-300.0, 0.0), Vec2::ZERO, 0.25).ease(Ease::CubicOut);
//! // A number pop: 1.0 → 1.3 → 1.0 once.
//! let mut pop = Tween::new(1.0, 1.3, 0.08).ease(Ease::QuadOut).yoyo();
//! // A glow that never stops.
//! let glow = Tween::pulse(0.4, 1.0, 0.8);
//!
//! slide.tick(0.1);
//! pop.tick(0.2);
//! assert!(pop.is_finished());
//! assert_eq!(pop.value(), 1.0);
//! assert!(!glow.is_finished());
//! ```

use ember_core::Color;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

// --- Easing -----------------------------------------------------------

/// An easing curve. [`Ease::apply`] clamps its input to `[0, 1]` and
/// returns exactly 0 at 0 and 1 at 1. `BackOut`, `ElasticOut` overshoot
/// 1 on the way; every other curve stays in `[0, 1]` and is monotonic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Ease {
    /// `t`: constant speed.
    #[default]
    Linear,
    /// `t²`: starts slow.
    QuadIn,
    /// `1 − (1 − t)²`: starts fast, lands soft. Fades and appearances.
    QuadOut,
    QuadInOut,
    CubicIn,
    /// `1 − (1 − t)³`: a firmer landing than `QuadOut`. Panel slides.
    CubicOut,
    CubicInOut,
    SineIn,
    SineOut,
    /// Half a cosine: the softest in-out. Pulses and breathing.
    SineInOut,
    /// `t²(3 − 2t)`: smoothstep, jade-garden's swap curve.
    Smoothstep,
    /// Overshoots ≈ 10 % then settles. Pops and selections.
    BackOut,
    /// Springs past 1 and rings down (Penner).
    ElasticOut,
    /// Falls and bounces to rest (Penner); stays in `[0, 1]`.
    BounceOut,
}

impl Ease {
    /// Every curve, for pickers and tests.
    pub const ALL: [Ease; 14] = [
        Ease::Linear,
        Ease::QuadIn,
        Ease::QuadOut,
        Ease::QuadInOut,
        Ease::CubicIn,
        Ease::CubicOut,
        Ease::CubicInOut,
        Ease::SineIn,
        Ease::SineOut,
        Ease::SineInOut,
        Ease::Smoothstep,
        Ease::BackOut,
        Ease::ElasticOut,
        Ease::BounceOut,
    ];

    /// The eased progress at raw progress `t` (clamped to `[0, 1]`; NaN
    /// reads as 0).
    pub fn apply(self, t: f32) -> f32 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        if t == 0.0 || t == 1.0 {
            return t;
        }
        match self {
            Ease::Linear => t,
            Ease::QuadIn => t * t,
            Ease::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::QuadInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Ease::CubicIn => t * t * t,
            Ease::CubicOut => 1.0 - (1.0 - t).powi(3),
            Ease::CubicInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::SineIn => 1.0 - (t * PI / 2.0).cos(),
            Ease::SineOut => (t * PI / 2.0).sin(),
            Ease::SineInOut => -((PI * t).cos() - 1.0) / 2.0,
            Ease::Smoothstep => t * t * (3.0 - 2.0 * t),
            Ease::BackOut => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
            }
            Ease::ElasticOut => {
                const C4: f32 = 2.0 * PI / 3.0;
                2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * C4).sin() + 1.0
            }
            Ease::BounceOut => bounce_out(t),
        }
    }
}

fn bounce_out(t: f32) -> f32 {
    const N1: f32 = 7.5625;
    const D1: f32 = 2.75;
    if t < 1.0 / D1 {
        N1 * t * t
    } else if t < 2.0 / D1 {
        let t = t - 1.5 / D1;
        N1 * t * t + 0.75
    } else if t < 2.5 / D1 {
        let t = t - 2.25 / D1;
        N1 * t * t + 0.9375
    } else {
        let t = t - 2.625 / D1;
        N1 * t * t + 0.984375
    }
}

// --- Lerp -------------------------------------------------------------

/// A value a [`Tween`] can move: linear interpolation, `t` unclamped (so
/// an overshooting ease overshoots the value too).
pub trait Lerp: Copy {
    fn lerp(self, to: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

/// Per channel, alpha included; not clamped.
impl Lerp for Color {
    fn lerp(self, to: Self, t: f32) -> Self {
        Color::new(
            self.r.lerp(to.r, t),
            self.g.lerp(to.g, t),
            self.b.lerp(to.b, t),
            self.a.lerp(to.a, t),
        )
    }
}

/// `a` → `b` at `t` (unclamped): `lerp(0.0, 10.0, 0.25) == 2.5`.
pub fn lerp<T: Lerp>(a: T, b: T, t: f32) -> T {
    a.lerp(b, t)
}

/// `a` → `b` at `ease.apply(t)`: a one-off eased value with no state.
pub fn ease<T: Lerp>(a: T, b: T, t: f32, ease: Ease) -> T {
    a.lerp(b, ease.apply(t))
}

// Scene files and the inspector name curves and repeats by their Rust
// names (`"QuadOut"`, `"PingPong"`), as the `Tween` node exports them.
impl ember_core::VariantValue for Ease {
    fn to_variant(&self) -> ember_core::Variant {
        ember_core::Variant::String(format!("{self:?}"))
    }
    fn from_variant(v: &ember_core::Variant) -> Option<Self> {
        let name = v.as_str()?;
        Self::ALL.into_iter().find(|e| format!("{e:?}") == name)
    }
}

impl Repeat {
    pub const ALL: [Repeat; 4] = [Repeat::Once, Repeat::Yoyo, Repeat::Loop, Repeat::PingPong];
}

impl ember_core::VariantValue for Repeat {
    fn to_variant(&self) -> ember_core::Variant {
        ember_core::Variant::String(format!("{self:?}"))
    }
    fn from_variant(v: &ember_core::Variant) -> Option<Self> {
        let name = v.as_str()?;
        Self::ALL.into_iter().find(|r| format!("{r:?}") == name)
    }
}

// --- Tween ------------------------------------------------------------

/// What a tween does after reaching `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Repeat {
    /// Stop at `to`; finished.
    #[default]
    Once,
    /// There and back once (`from → to → from`), then finished at `from`.
    /// Number pops, button bumps.
    Yoyo,
    /// Jump back to `from` and go again, forever.
    Loop,
    /// `from → to → from → …` forever. Pulses, bobbing.
    PingPong,
}

/// Moves a value from `from` to `to` over `duration` seconds, eased.
///
/// Built with [`Tween::new`] plus the `ease` / `delay` / `yoyo` /
/// `looping` / `ping_pong` builders; driven by [`Tween::tick`]; read with
/// [`Tween::value`]. A delay holds `from`. Each leg of a `Yoyo` or
/// `PingPong` takes `duration` and is eased forward then mirrored, so the
/// way back retraces the way out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween<T: Lerp> {
    pub from: T,
    pub to: T,
    /// Seconds per leg (`>= 0`; 0 jumps).
    pub duration: f32,
    /// Seconds holding `from` before the first leg.
    pub delay: f32,
    pub ease: Ease,
    pub repeat: Repeat,
    /// Seconds ticked, delay included (wrapped for endless tweens).
    elapsed: f32,
}

impl<T: Lerp> Tween<T> {
    /// `from` → `to` in `duration` seconds, linear, once. A negative or
    /// non-finite `duration` is 0.
    pub fn new(from: T, to: T, duration: f32) -> Self {
        Self {
            from,
            to,
            duration: sanitize(duration),
            delay: 0.0,
            ease: Ease::Linear,
            repeat: Repeat::Once,
            elapsed: 0.0,
        }
    }

    /// A tween already finished at `value` (a resting state to retarget
    /// later).
    pub fn done(value: T) -> Self {
        Self::new(value, value, 0.0)
    }

    /// `lo` ↔ `hi` forever, `half_period` seconds each way, sine in-out:
    /// a glow or a breathing scale.
    pub fn pulse(lo: T, hi: T, half_period: f32) -> Self {
        Self::new(lo, hi, half_period)
            .ease(Ease::SineInOut)
            .ping_pong()
    }

    // --- Builders ---

    pub fn ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// Hold `from` for `seconds` first (negative is 0).
    pub fn delay(mut self, seconds: f32) -> Self {
        self.delay = sanitize(seconds);
        self
    }

    pub fn repeat(mut self, repeat: Repeat) -> Self {
        self.repeat = repeat;
        self
    }

    /// There and back once ([`Repeat::Yoyo`]).
    pub fn yoyo(self) -> Self {
        self.repeat(Repeat::Yoyo)
    }

    /// Restart from `from` forever ([`Repeat::Loop`]).
    pub fn looping(self) -> Self {
        self.repeat(Repeat::Loop)
    }

    /// Back and forth forever ([`Repeat::PingPong`]).
    pub fn ping_pong(self) -> Self {
        self.repeat(Repeat::PingPong)
    }

    // --- Driving ---

    /// Advance by `dt` seconds (negative or NaN: no change). Returns
    /// `true` on the one tick that finishes the tween; never for `Loop` /
    /// `PingPong`, nor for one that was already finished.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.is_finished() || dt.is_nan() || dt <= 0.0 {
            return false;
        }
        self.elapsed += dt;
        if let Some(cycle) = self.cycle().filter(|c| *c > 0.0) {
            let active = self.elapsed - self.delay;
            if active >= cycle {
                self.elapsed = self.delay + active % cycle;
            }
        }
        self.is_finished()
    }

    /// Back to the start: `from`, delay included.
    pub fn restart(&mut self) {
        self.elapsed = 0.0;
    }

    /// Jump to the end: `to` for `Once`, `from` for `Yoyo`. Endless
    /// tweens are left as they are.
    pub fn finish(&mut self) {
        if let Some(total) = self.total() {
            self.elapsed = total;
        }
    }

    /// Head for `to` from the current value, over `duration`, restarting
    /// the clock (no delay). For a value that changes target mid-way: a
    /// counter that keeps climbing, a panel reversed before it arrived.
    pub fn retarget(&mut self, to: T, duration: f32) {
        self.from = self.value();
        self.to = to;
        self.duration = sanitize(duration);
        self.delay = 0.0;
        self.elapsed = 0.0;
    }

    // --- Reading ---

    /// The current value.
    pub fn value(&self) -> T {
        self.from.lerp(self.to, self.ease.apply(self.progress()))
    }

    /// Raw (uneased) position on the `from → to` line, `[0, 1]`: 0 during
    /// the delay, rising on an outbound leg, falling on a way back.
    pub fn progress(&self) -> f32 {
        if self.is_finished() {
            return if self.repeat == Repeat::Once {
                1.0
            } else {
                0.0
            };
        }
        let active = self.elapsed - self.delay;
        if active <= 0.0 {
            return 0.0;
        }
        let d = self.duration;
        match self.repeat {
            Repeat::Once if d <= 0.0 => 1.0,
            Repeat::Once => (active / d).min(1.0),
            Repeat::Loop if d <= 0.0 => 1.0,
            Repeat::Loop => (active % d) / d,
            Repeat::Yoyo | Repeat::PingPong if d <= 0.0 => 0.0,
            Repeat::Yoyo if active >= 2.0 * d => 0.0,
            Repeat::Yoyo | Repeat::PingPong => {
                let c = active % (2.0 * d);
                if c <= d { c / d } else { 2.0 - c / d }
            }
        }
    }

    /// Seconds ticked so far, delay included (wraps for endless tweens).
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Delay plus every leg; `None` for `Loop` / `PingPong`.
    pub fn total(&self) -> Option<f32> {
        match self.repeat {
            Repeat::Once => Some(self.delay + self.duration),
            Repeat::Yoyo => Some(self.delay + 2.0 * self.duration),
            Repeat::Loop | Repeat::PingPong => None,
        }
    }

    /// `true` once a `Once` / `Yoyo` tween has run its course; never for
    /// `Loop` / `PingPong`.
    pub fn is_finished(&self) -> bool {
        self.total().is_some_and(|t| self.elapsed >= t)
    }

    /// Past the delay and not finished.
    pub fn is_running(&self) -> bool {
        self.elapsed >= self.delay && !self.is_finished()
    }

    /// The length of one repeating cycle (endless tweens only).
    fn cycle(&self) -> Option<f32> {
        match self.repeat {
            Repeat::Loop => Some(self.duration),
            Repeat::PingPong => Some(2.0 * self.duration),
            Repeat::Once | Repeat::Yoyo => None,
        }
    }
}

/// A tween at rest at the type's default (`0.0`, `Vec2::ZERO`, transparent).
impl<T: Lerp + Default> Default for Tween<T> {
    fn default() -> Self {
        Self::done(T::default())
    }
}

fn sanitize(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    }
}
