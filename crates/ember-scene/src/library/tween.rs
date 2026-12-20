//! `Tween`: animates one property of one node (ADR-069, N3), on the
//! curves of [`crate::tween`] (ADR-057).

use crate::material::{PARAM_PATH, material_param, param_of_path};
use crate::tween::{Ease, Repeat, Tween as Curve};
use crate::{Node, NodeContext, NodeId};
use ember_core::{Color, Variant, VariantValue};
use ember_macros::Node;
use ember_servers::shader::ParamKind;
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
/// `property` may also name one parameter of the target's material
/// (ADR-097): `material_params/progress` moves the `progress` of a
/// `dissolve`. A `Nil` `from` then starts from the value the scene set,
/// else the shader's default. The shader must have the parameter, as a
/// float, a `vec2` or a colour (`vec3`, `vec4`). Reloading the shader
/// while the tween runs does not stop it.
///
/// `autostart` plays it after `ready`; else call [`play`](Self::play).
/// A missing target or property, or values that cannot tween, stop it
/// with one warning. Chains are several tweens linked by
/// [`TweenFinished`].
#[derive(Node, Debug, Clone)]
#[class_name = "Tween"]
pub struct Tween {
    name: String,
    /// The node it moves, as a path from the tween (.. is its parent).
    #[export]
    pub target: String,
    /// The property it moves: a number, a Vec2 or a colour.
    /// material_params/<name> moves a shader parameter.
    #[export]
    pub property: String,
    /// The value it starts from. Empty (Nil): the property's value when it
    /// starts.
    #[export]
    pub from: Variant,
    /// The value it ends at. The same kind as from.
    #[export]
    pub to: Variant,
    /// Seconds from start to end, after the delay.
    #[export]
    pub duration: f32,
    /// Seconds it waits before it moves.
    #[export]
    pub delay: f32,
    /// How the speed changes on the way. Linear is steady; Out ends softly; In
    /// starts slowly.
    #[export(
        enum = "Linear,QuadIn,QuadOut,QuadInOut,CubicIn,CubicOut,CubicInOut,SineIn,SineOut,SineInOut,Smoothstep,BackOut,ElasticOut,BounceOut"
    )]
    pub ease: Ease,
    /// Once stops at to. Yoyo goes there and back once. Loop starts over
    /// forever. PingPong goes back and forth forever.
    #[export(enum = "Once,Yoyo,Loop,PingPong")]
    pub repeat: Repeat,
    /// Plays as soon as the node enters the tree. Off: a script calls play.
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
            ember_core::log_warn!("⚠️  Tween {}: {why}; stopped", self.name);
        }
        self.stop();
    }

    /// Builder: tween the parameter `name` of the target's material
    /// (`property` becomes `material_params/name`).
    pub fn material_param(mut self, name: &str) -> Self {
        self.property = format!("{PARAM_PATH}{name}");
        self
    }

    /// Build the curve, reading the target's value for a `Nil` `from`.
    /// `Err` says why it cannot.
    fn start(&mut self, target: NodeId, ctx: &mut NodeContext) -> Result<Running, String> {
        let cannot = || {
            format!(
                "cannot tween {:?} from {:?} to {:?}",
                self.property, self.from, self.to
            )
        };
        let node = ctx
            .tree()
            .get(target)
            .ok_or_else(|| format!("no node at {:?}", self.target))?;
        let from = match &self.from {
            Variant::Nil => read(node, &self.property)?,
            v => v.clone(),
        };
        if let Some(name) = param_of_path(&self.property) {
            // A material that has the parameter (when its shader is known).
            material_param(node, name)?;
            check_param(node, name, &from)?;
            check_param(node, name, &self.to)?;
        }
        let curve = |r: Running| match r {
            Running::Float(c) => Running::Float(self.shape(c)),
            Running::Vec2(c) => Running::Vec2(self.shape(c)),
            Running::Color(c) => Running::Color(self.shape(c)),
        };
        let pair = match (kind(&from), kind(&self.to)) {
            (Some(Value::Float(a)), Some(Value::Float(b))) => {
                Running::Float(Curve::new(a, b, self.duration))
            }
            (Some(Value::Vec2(a)), Some(Value::Vec2(b))) => {
                Running::Vec2(Curve::new(a, b, self.duration))
            }
            (Some(Value::Color(a)), Some(Value::Color(b))) => {
                Running::Color(Curve::new(a, b, self.duration))
            }
            _ => return Err(cannot()),
        };
        Ok(curve(pair))
    }

    fn shape<T: crate::tween::Lerp>(&self, c: Curve<T>) -> Curve<T> {
        c.ease(self.ease).delay(self.delay).repeat(self.repeat)
    }
}

/// The value of `property` (or of a material parameter, by its path)
/// on `node`.
fn read(node: &dyn Node, property: &str) -> Result<Variant, String> {
    match param_of_path(property) {
        Some(name) => match material_param(node, name)? {
            Variant::Nil => Err(format!(
                "{property:?}: the shader is not loaded, so there is no value to start from; \
                 give `from`"
            )),
            v => Ok(v),
        },
        None => node
            .get_property(property)
            .ok_or_else(|| format!("`{}` has no property {property:?}", node.name())),
    }
}

/// Write `value` to `property` (or to a material parameter, unchecked:
/// it was checked at the start, and a shader reloaded since keeps it).
fn write(node: &mut dyn Node, property: &str, value: &Variant) -> bool {
    match param_of_path(property) {
        Some(name) => match node.material_params_mut() {
            Some(params) => {
                params.set(name, value.clone());
                true
            }
            None => false,
        },
        None => node.set_property(property, value),
    }
}

/// `value` suits the parameter `name` of `node`'s shader, when it is
/// known, and that parameter can tween (a float, a `vec2`, a colour).
fn check_param(node: &dyn Node, name: &str, value: &Variant) -> Result<(), String> {
    let Some(code) = node.material().and_then(|m| m.code()) else {
        return Ok(());
    };
    code.check(name, value)?;
    match code.param(name).map(|p| p.kind) {
        Some(ParamKind::Int | ParamKind::Bool) => Err(format!(
            "{}'s `{name}` is {}, which does not tween",
            code.label,
            code.param(name).map_or("", |p| p.kind.glsl())
        )),
        _ => Ok(()),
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
    fn wants_physics_process(&self) -> bool {
        false
    }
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
            match self.start(target, ctx) {
                Ok(run) => self.running = Some(run),
                Err(why) => return self.warn(&why),
            }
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
            .is_some_and(|n| write(n, &self.property, &value));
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
