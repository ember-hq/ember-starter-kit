//! `Tween`: animates one property of one node (ADR-069, N3), on the
//! curves of [`crate::tween`] (ADR-057).

use crate::tween::{Ease, Repeat, Tween as Curve};
use crate::{Node, NodeContext, NodeId};
use ember_core::{Color, Variant, VariantValue};
use ember_macros::Node;
use glam::Vec2;

/// Emitted by a [`Tween`] node when a `Once` or `Yoyo` run ends; `node`
/// is the tween. Never for `Loop` / `PingPong`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TweenFinished {
    pub node: NodeId,
}

/// The value kinds a tween can move.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Running {
    Float(Curve<f32>),
    Vec2(Curve<Vec2>),
    Color(Curve<Color>),
}

impl Running {
    fn tick(&mut self, dt: f32) -> bool {
        match self {
            Self::Float(c) => c.tick(dt),
            Self::Vec2(c) => c.tick(dt),
            Self::Color(c) => c.tick(dt),
        }
    }

    fn value(&self) -> Variant {
        match self {
            Self::Float(c) => Variant::Float(f64::from(c.value())),
            Self::Vec2(c) => Variant::Vec2(c.value()),
            Self::Color(c) => Variant::Color(c.value()),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Float(c) => c.is_finished(),
            Self::Vec2(c) => c.is_finished(),
            Self::Color(c) => c.is_finished(),
        }
    }
}

/// Moves `property` of the node at `target` (a path from the tween,
/// `".."` its parent) from `from` to `to` over `duration` seconds, eased,
/// after `delay`. `from` left `Nil` starts from the property's value
/// when the tween starts. Floats (an `Int` counts), `Vec2`s and colours
/// tween; `from` and `to` must be the same kind.
///
/// `autostart` plays it after `ready`; else call [`play`](Self::play).
/// A missing target or property, or values that cannot tween, stop it
/// with one warning. Chains are several tweens linked by
/// [`TweenFinished`].
#[derive(Node, Debug, Clone)]
#[class_name = "Tween"]
pub struct Tween {
    name: String,
    #[export]
    pub target: String,
    #[export]
    pub property: String,
    #[export]
    pub from: Variant,
    #[export]
    pub to: Variant,
    #[export]
    pub duration: f32,
    #[export]
    pub delay: f32,
    #[export(
        enum = "Linear,QuadIn,QuadOut,QuadInOut,CubicIn,CubicOut,CubicInOut,SineIn,SineOut,SineInOut,Smoothstep,BackOut,ElasticOut,BounceOut"
    )]
    pub ease: Ease,
    #[export(enum = "Once,Yoyo,Loop,PingPong")]
    pub repeat: Repeat,
    #[export]
    pub autostart: bool,
    /// `play` was called: the curve is built on the next `process`, where
    /// the target can be read.
    starting: bool,
    running: Option<Running>,
    warned: bool,
}

impl Default for Tween {
    fn default() -> Self {
        Self {
            name: "Tween".into(),
            target: "..".into(),
            property: "position".into(),
            from: Variant::Nil,
            to: Variant::Nil,
            duration: 1.0,
            delay: 0.0,
            ease: Ease::Linear,
            repeat: Repeat::Once,
            autostart: true,
            starting: false,
            running: None,
            warned: false,
        }
    }
}

impl Tween {
    /// Tween `property` of the parent to `to` in `duration` seconds,
    /// from wherever it is, once, linear, autostarting.
    pub fn to(property: &str, to: impl VariantValue, duration: f32) -> Self {
        Self {
            property: property.into(),
            to: to.to_variant(),
            duration,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// Builder: the node to animate, as a path from the tween.
    pub fn on(mut self, target: &str) -> Self {
        self.target = target.into();
        self
    }

    /// Builder: start from `from` rather than the current value.
    pub fn from(mut self, from: impl VariantValue) -> Self {
        self.from = from.to_variant();
        self
    }

    pub fn eased(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    pub fn delayed(mut self, seconds: f32) -> Self {
        self.delay = seconds;
        self
    }

    pub fn repeating(mut self, repeat: Repeat) -> Self {
        self.repeat = repeat;
        self
    }

    /// Builder: wait for [`play`](Self::play).
    pub fn paused(mut self) -> Self {
        self.autostart = false;
        self
    }

    /// Start (or restart) from the beginning on the next `process`.
    pub fn play(&mut self) {
        self.starting = true;
        self.running = None;
    }

    /// Stop where it is; the property keeps its current value.
    pub fn stop(&mut self) {
        self.starting = false;
        self.running = None;
    }

    /// Playing (or about to): not stopped and not finished.
    pub fn is_running(&self) -> bool {
        self.starting || self.running.is_some_and(|r| !r.is_finished())
    }

    fn warn(&mut self, why: &str) {
        if !std::mem::replace(&mut self.warned, true) {
            eprintln!("⚠️  Tween {}: {why}; stopped", self.name);
        }
        self.stop();
    }

    /// Build the curve, reading the target's value for a `Nil` `from`.
    fn start(&mut self, target: NodeId, ctx: &mut NodeContext) -> Option<Running> {
        let from = match &self.from {
            Variant::Nil => ctx.tree().get(target)?.get_property(&self.property)?,
            v => v.clone(),
        };
        let curve = |r: Running| match r {
            Running::Float(c) => Running::Float(self.shape(c)),
            Running::Vec2(c) => Running::Vec2(self.shape(c)),
            Running::Color(c) => Running::Color(self.shape(c)),
        };
        let pair = match (kind(&from)?, kind(&self.to)?) {
            (Value::Float(a), Value::Float(b)) => Running::Float(Curve::new(a, b, self.duration)),
            (Value::Vec2(a), Value::Vec2(b)) => Running::Vec2(Curve::new(a, b, self.duration)),
            (Value::Color(a), Value::Color(b)) => Running::Color(Curve::new(a, b, self.duration)),
            _ => return None,
        };
        Some(curve(pair))
    }

    fn shape<T: crate::tween::Lerp>(&self, c: Curve<T>) -> Curve<T> {
        c.ease(self.ease).delay(self.delay).repeat(self.repeat)
    }
}

enum Value {
    Float(f32),
    Vec2(Vec2),
    Color(Color),
}

fn kind(v: &Variant) -> Option<Value> {
    match v {
        Variant::Float(f) => Some(Value::Float(*f as f32)),
        Variant::Int(i) => Some(Value::Float(*i as f32)),
        Variant::Vec2(v) => Some(Value::Vec2(*v)),
        Variant::Color(c) => Some(Value::Color(*c)),
        _ => None,
    }
}

impl Node for Tween {
    fn ready(&mut self, _ctx: &mut NodeContext) {
        if self.autostart && self.running.is_none() {
            self.play();
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        if !self.starting && self.running.is_none() {
            return;
        }
        let Some(target) = ctx.find(&self.target) else {
            let why = format!("no node at {:?}", self.target);
            return self.warn(&why);
        };
        if std::mem::take(&mut self.starting) {
            let Some(run) = self.start(target, ctx) else {
                let why = format!(
                    "cannot tween {:?} from {:?} to {:?}",
                    self.property, self.from, self.to
                );
                return self.warn(&why);
            };
            self.running = Some(run);
        }
        let Some(run) = self.running.as_mut() else {
            return;
        };
        if run.is_finished() {
            return;
        }
        let finished = run.tick(dt);
        let value = run.value();
        let written = ctx
            .tree()
            .get_mut(target)
            .is_some_and(|n| n.set_property(&self.property, &value));
        if !written {
            let why = format!("{:?} would not take {value:?}", self.property);
            return self.warn(&why);
        }
        if finished {
            ctx.emit(TweenFinished {
                node: ctx.current_id(),
            });
        }
    }
}
