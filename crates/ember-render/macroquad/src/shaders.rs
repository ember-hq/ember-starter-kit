//! Shaders on macroquad (v0.4 L2, ADR-097): the built-in and custom
//! `.eshader`s, compiled as macroquad materials when first drawn with.
//!
//! A shader is one GLSL program, built as a few pipelines: one per
//! blend it is drawn in, and one that reads the screen (a screen
//! effect). Each is made the first time it is needed. macroquad has 32
//! pipelines in all and panics past them, so shaders get at most
//! [`MOST`]; past that a shader draws plainly and says so once.

use std::collections::HashMap;

use ember_servers::{
    BlendMode, Material as Use, ParamKind, ServerError, ShaderCode, ShaderError, ShaderId,
    ShaderRef, ShaderTarget, shader,
};
use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, Equation, PipelineParams, UniformDesc, UniformType,
};
use macroquad::prelude::*;

/// The most pipelines shaders take, of macroquad's 32 (4 are its own,
/// up to 5 are `Looks`').
pub const MOST: usize = 16;

/// How a shader's output is laid down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Lay {
    /// Over what is there, in a blend.
    Blend(BlendMode),
    /// In its place (a screen effect), keeping the alpha there.
    Replace,
}

type Key = (ShaderRef, ShaderTarget, Lay);

#[derive(Default)]
pub struct Shaders {
    custom: HashMap<ShaderId, ShaderCode>,
    next: u64,
    /// `None`: it did not compile, said once.
    compiled: HashMap<Key, Option<Material>>,
    /// Pipelines let go of, kept until the frame that may draw with them
    /// is drawn (macroquad panics on a draw whose pipeline is gone).
    dying: Vec<Material>,
    /// Said once: too many shaders.
    full_said: bool,
}

/// What a draw tells the shader besides its parameters.
pub struct Frame {
    /// The box in `UV`: `x0, y0, x1, y1`.
    pub bounds: [f32; 4],
    /// One pixel right and down in `UV`, and the box's size in pixels.
    pub texel: [f32; 4],
    /// Whether the picture is premultiplied by its alpha (a layer).
    pub premultiplied: bool,
}

impl Shaders {
    /// Compile `code` now, so its error is told when it loads.
    pub fn create(&mut self, code: &ShaderCode) -> Result<ShaderId, ServerError> {
        self.next += 1;
        let id = ShaderId::new(self.next);
        let key = (
            ShaderRef::Custom(id),
            ShaderTarget::Picture,
            Lay::Blend(BlendMode::Alpha),
        );
        if self.live() >= MOST {
            return Err(ShaderError {
                label: code.label.clone(),
                line: None,
                message: format!("too many shaders at once (at most {MOST} with their blends)"),
            }
            .into());
        }
        let material = compile(code, ShaderTarget::Picture, key.2).map_err(ServerError::from)?;
        self.custom.insert(id, code.clone());
        self.compiled.insert(key, Some(material));
        Ok(id)
    }

    /// Forget `id`; its pipelines go at the next [`Self::new_frame`].
    pub fn destroy(&mut self, id: ShaderId) {
        self.custom.remove(&id);
        let keys: Vec<Key> = self
            .compiled
            .keys()
            .filter(|k| k.0 == ShaderRef::Custom(id))
            .copied()
            .collect();
        for key in keys {
            if let Some(Some(m)) = self.compiled.remove(&key) {
                self.dying.push(m);
            }
        }
    }

    /// The last frame is drawn: what was let go of can go.
    pub fn new_frame(&mut self) {
        self.dying.clear();
    }

    fn live(&self) -> usize {
        self.compiled.values().filter(|m| m.is_some()).count() + self.dying.len()
    }

    /// The material for `shader` read as `target`, laid in `blend` (or
    /// in place: `None`). `None` when it cannot be drawn.
    fn material(&mut self, shader: ShaderRef, target: ShaderTarget, lay: Lay) -> Option<Material> {
        let key = (shader, target, lay);
        if let Some(m) = self.compiled.get(&key) {
            return m.clone();
        }
        let code = match shader {
            ShaderRef::Builtin(b) => b.code(),
            ShaderRef::Custom(id) => self.custom.get(&id)?,
        };
        if self.live() >= MOST {
            if !self.full_said {
                self.full_said = true;
                ember_core::log_warn!(
                    "⚠️  {}: too many shaders at once (at most {MOST} with their blends): drawn plainly",
                    code.label
                );
            }
            return None;
        }
        let made = compile(code, target, lay)
            .map_err(|e| ember_core::log_warn!("⚠️  shader {e}: drawn plainly"))
            .ok();
        self.compiled.insert(key, made.clone());
        made
    }

    /// Make `use_` the material of the next draws, with its uniforms
    /// set; `false` when it cannot be drawn (then draw plainly).
    pub fn apply(
        &mut self,
        use_: &Use,
        target: ShaderTarget,
        blend: Option<BlendMode>,
        frame: &Frame,
    ) -> bool {
        let lay = blend.map_or(Lay::Replace, Lay::Blend);
        let Some(material) = self.material(use_.shader, target, lay) else {
            return false;
        };
        let code = match use_.shader {
            ShaderRef::Builtin(b) => b.code(),
            ShaderRef::Custom(id) => match self.custom.get(&id) {
                Some(code) => code,
                None => return false,
            },
        };
        material.set_uniform("ember_bounds", frame.bounds);
        material.set_uniform("ember_texel", frame.texel);
        let premultiplied = if frame.premultiplied { 1.0f32 } else { 0.0 };
        material.set_uniform("ember_info", [use_.time, premultiplied, 0.0, 0.0]);
        for (param, v) in code.params.iter().zip(use_.values) {
            let name = param.name.as_str();
            match param.kind {
                ParamKind::Float => material.set_uniform(name, v[0]),
                ParamKind::Vec2 => material.set_uniform(name, [v[0], v[1]]),
                ParamKind::Vec3 => material.set_uniform(name, [v[0], v[1], v[2]]),
                ParamKind::Vec4 => material.set_uniform(name, *v),
                ParamKind::Int | ParamKind::Bool => material.set_uniform(name, v[0].round() as i32),
            }
        }
        gl_use_material(&material);
        true
    }
}

/// Built-in shaders are compiled with the engine's tests elsewhere; a
/// failure here is a driver's, said and drawn plainly.
fn compile(code: &ShaderCode, target: ShaderTarget, lay: Lay) -> Result<Material, ShaderError> {
    let mut fragment = code.glsl(target);
    let define = match lay {
        Lay::Blend(BlendMode::Multiply) => Some("EMBER_MULTIPLY"),
        Lay::Blend(BlendMode::Screen) => Some("EMBER_SCREEN"),
        _ => None,
    };
    if let Some(name) = define {
        fragment = fragment.replacen(
            "#version 100\n",
            &format!("#version 100\n#define {name}\n"),
            1,
        );
    }
    let mut uniforms: Vec<UniformDesc> = shader::ENGINE_UNIFORMS
        .iter()
        .map(|n| UniformDesc::new(n, UniformType::Float4))
        .collect();
    uniforms.extend(code.params.iter().map(|p| {
        let kind = match p.kind {
            ParamKind::Float => UniformType::Float1,
            ParamKind::Vec2 => UniformType::Float2,
            ParamKind::Vec3 => UniformType::Float3,
            ParamKind::Vec4 => UniformType::Float4,
            ParamKind::Int | ParamKind::Bool => UniformType::Int1,
        };
        UniformDesc::new(&p.name, kind)
    }));
    let source = BlendFactor::Value(BlendValue::SourceAlpha);
    let over = BlendFactor::OneMinusValue(BlendValue::SourceAlpha);
    // Alpha adds up as "over" does, so a layer's alpha is right; on an
    // opaque screen it stays 1.
    let alpha_over = BlendState::new(Equation::Add, BlendFactor::One, over);
    let (color, alpha) = match lay {
        Lay::Blend(BlendMode::Alpha) => (BlendState::new(Equation::Add, source, over), alpha_over),
        Lay::Blend(BlendMode::Add) => (
            BlendState::new(Equation::Add, source, BlendFactor::One),
            BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::One),
        ),
        // The shader gives `mix(1, colour, alpha)` (`EMBER_MULTIPLY`).
        Lay::Blend(BlendMode::Multiply) => (
            BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::DestinationColor),
                BlendFactor::Zero,
            ),
            BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One),
        ),
        // The shader gives the colour times its alpha (`EMBER_SCREEN`).
        Lay::Blend(BlendMode::Screen) => (
            BlendState::new(
                Equation::Add,
                BlendFactor::One,
                BlendFactor::OneMinusValue(BlendValue::SourceColor),
            ),
            alpha_over,
        ),
        // The screen is opaque after a screen effect: its alpha too.
        Lay::Replace => (
            BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::Zero),
            BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::Zero),
        ),
    };
    load_material(
        ShaderSource::Glsl {
            vertex: shader::VERTEX,
            fragment: &fragment,
        },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(color),
                alpha_blend: Some(alpha),
                ..Default::default()
            },
            uniforms,
            textures: Vec::new(),
        },
    )
    .map_err(|e| match e {
        macroquad::Error::ShaderError(e) => {
            let log = match e {
                macroquad::miniquad::ShaderError::CompilationError { error_message, .. } => {
                    error_message
                }
                other => other.to_string(),
            };
            code.compile_error(target, &log)
        }
        other => ShaderError {
            label: code.label.clone(),
            line: None,
            message: other.to_string(),
        },
    })
}
