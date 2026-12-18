//! Materials (v0.4 L2, ADR-097): a shader on a drawable node, or on the
//! whole screen ([`ScreenEffect`](crate::ScreenEffect)).
//!
//! A node names its shader in `material`: one built in (`outline`,
//! `flash`, `dissolve`, `water`, `crt`) or a project file
//! (`shaders/glow.eshader`); empty is none. `material_params` holds the
//! values the scene gives its parameters, by name; one not there takes
//! the shader's default, and only those set are saved.
//!
//! A file is loaded in `ready` (and again when `material` changes)
//! through the loop's `AssetServer`. One that does not parse or compile
//! is reported once, as an error the editor's Output shows, `path:line:
//! message`, and the node draws plainly. It is tried again when the file
//! changes. A file that breaks while the game runs keeps the shader
//! before it (the asset's hot reload says why).

use std::collections::BTreeMap;
use std::time::SystemTime;

use ember_assets::{Handle, Shader};
use ember_core::math::Rect;
use ember_core::{Variant, VariantValue};
use ember_servers::shader::MAX_PARAMS;
use ember_servers::{Builtin, Material, ShaderCode, ShaderRef};

use crate::NodeContext;

/// The property that names a node's shader.
pub const MATERIAL: &str = "material";
/// The property that holds its parameters' values.
pub const MATERIAL_PARAMS: &str = "material_params";

/// How a property path names one parameter of a node's material:
/// `material_params/progress`. A [`Tween`](crate::Tween) takes it as its
/// `property`.
pub const PARAM_PATH: &str = "material_params/";

/// The parameter a property path names: `Some("progress")` for
/// `material_params/progress`, `None` for a plain property.
pub fn param_of_path(property: &str) -> Option<&str> {
    property.strip_prefix(PARAM_PATH)
}

/// A parameter of `node`'s material: the value the scene set, else the
/// shader's default. `Ok(Variant::Nil)` while the shader is not known
/// yet (a file still to load). `Err` says why not: the node has no
/// material, or the shader has no parameter of that name.
pub fn material_param(node: &dyn crate::Node, name: &str) -> Result<Variant, String> {
    let Some(m) = node.material() else {
        return Err(format!("`{}` takes no material", node.name()));
    };
    if m.name.trim().is_empty() {
        return Err(format!("`{}` has no material", node.name()));
    }
    if let Some(v) = m.params.get(name) {
        return Ok(v.clone());
    }
    match m.code() {
        Some(code) => match code.param(name) {
            Some(p) => Ok(p.default.clone()),
            None => code.check(name, &Variant::Nil).map(|_| Variant::Nil),
        },
        None => Ok(Variant::Nil),
    }
}

/// Set a parameter of `node`'s material, checked against the shader
/// when it is known (kept as given while its file is still to load);
/// `Nil` puts back the shader's default. `Err` says why not.
pub fn set_material_param(
    node: &mut dyn crate::Node,
    name: &str,
    value: &Variant,
) -> Result<(), String> {
    let code = match node.material() {
        None => return Err(format!("`{}` takes no material", node.name())),
        Some(m) if m.name.trim().is_empty() => {
            return Err(format!("`{}` has no material", node.name()));
        }
        Some(m) => m.code(),
    };
    let value = match (value, code) {
        (Variant::Nil, _) => Variant::Nil,
        (v, Some(code)) => code.check(name, v)?,
        (v, None) => v.clone(),
    };
    let params = node
        .material_params_mut()
        .ok_or_else(|| "that node keeps no material parameters".to_string())?;
    if value == Variant::Nil {
        params.reset(name);
    } else {
        params.set(name, value);
    }
    Ok(())
}

/// The values a scene gives a shader's parameters, by name
/// (`material_params`). Saved as a map: `{"progress": Float(0.5)}`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MaterialParams(pub BTreeMap<String, Variant>);

impl MaterialParams {
    pub fn get(&self, name: &str) -> Option<&Variant> {
        self.0.get(name)
    }

    pub fn set(&mut self, name: &str, value: Variant) {
        self.0.insert(name.to_string(), value);
    }

    /// Back to the shader's default.
    pub fn reset(&mut self, name: &str) -> bool {
        self.0.remove(name).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl VariantValue for MaterialParams {
    fn to_variant(&self) -> Variant {
        Variant::Map(self.0.clone())
    }

    fn from_variant(v: &Variant) -> Option<Self> {
        match v {
            Variant::Map(m) => Some(Self(m.clone())),
            Variant::Nil => Some(Self::default()),
            _ => None,
        }
    }
}

/// What a `material` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialName<'a> {
    None,
    Builtin(Builtin),
    /// A project file, `….eshader`.
    File(&'a str),
    /// Neither: a mistake.
    Unknown,
}

impl<'a> MaterialName<'a> {
    pub fn of(name: &'a str) -> Self {
        let name = name.trim();
        if name.is_empty() {
            Self::None
        } else if let Some(b) = Builtin::named(name) {
            Self::Builtin(b)
        } else if name.to_ascii_lowercase().ends_with(".eshader") {
            Self::File(name)
        } else {
            Self::Unknown
        }
    }
}

/// How the tree draws a node through its material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shading {
    /// The node shades its own draws (a sprite: the shader sees its
    /// texture).
    Own,
    /// The tree draws the node on a layer, then lays it through the
    /// shader. `Some(rect)`: the node's box in its own space; `None`:
    /// the whole view.
    Layer(Option<Rect>),
    /// The shader reads what is drawn under it so far, over the whole
    /// view (a [`ScreenEffect`](crate::ScreenEffect)).
    Screen,
}

/// A node's material, as [`Node::material`](crate::Node::material)
/// gives it.
#[derive(Debug, Clone, Copy)]
pub struct MaterialRef<'a> {
    pub name: &'a str,
    pub params: &'a MaterialParams,
    pub slot: &'a MaterialSlot,
    pub shading: Shading,
}

impl MaterialRef<'_> {
    /// The material to draw with now, its values in `buf`; `None` draws
    /// plainly.
    pub fn resolve<'b>(
        &self,
        time: f64,
        buf: &'b mut [[f32; 4]; MAX_PARAMS],
    ) -> Option<Material<'b>> {
        self.slot.material(self.name, self.params, time, buf)
    }

    /// The shader's parameters, if it is known (built in, or loaded).
    pub fn code(&self) -> Option<ShaderCode> {
        self.slot.code(self.name)
    }
}

/// What a node's `material` loaded: the shader file, or why not. Not
/// saved; a node keeps it beside its properties.
#[derive(Debug, Clone, Default)]
pub struct MaterialSlot {
    /// The `material` it was loaded for.
    loaded: String,
    shader: Option<Handle<Shader>>,
    /// The last error told, and when the file had changed then.
    failed: Option<(String, Option<SystemTime>)>,
}

impl MaterialSlot {
    /// Load what `name` names, if it is not what is loaded (or a file
    /// that failed has changed since). Call it in `ready` and `process`;
    /// `node` names the node in an error.
    pub fn sync(&mut self, ctx: &mut NodeContext, node: &str, name: &str) {
        if self.loaded == name {
            let retry = match (&self.failed, MaterialName::of(name)) {
                (Some((_, at)), MaterialName::File(path)) => {
                    ctx.assets().and_then(|a| a.modified_at(path)) != *at
                }
                _ => false,
            };
            if !retry {
                return;
            }
        } else {
            self.failed = None;
        }
        self.loaded = name.to_string();
        self.shader = None;
        let error = match MaterialName::of(name) {
            MaterialName::None | MaterialName::Builtin(_) => None,
            MaterialName::Unknown => Some((
                format!(
                    "no material called `{name}` ({node}): use one built in ({}) or a shader \
                     file, `shaders/name.eshader`",
                    Builtin::NAMES.join(", ")
                ),
                None,
            )),
            MaterialName::File(path) => match ctx.assets() {
                None => Some((
                    format!("{path} ({node}): no project folder to load a shader from"),
                    None,
                )),
                Some(assets) => match assets.shader(path, ctx.render()) {
                    Ok(handle) => {
                        self.shader = Some(handle);
                        None
                    }
                    Err(e) => Some((format!("{e} ({node})"), assets.modified_at(path))),
                },
            },
        };
        if let Some((message, at)) = error {
            let repeated = self.failed.as_ref().is_some_and(|(m, _)| *m == message);
            if !repeated {
                ctx.tree().report_error(message.clone());
            }
            self.failed = Some((message, at));
        } else {
            self.failed = None;
        }
    }

    /// Why the material does not draw, if it does not.
    pub fn error(&self) -> Option<&str> {
        self.failed.as_ref().map(|(m, _)| m.as_str())
    }

    /// The material `name` draws with, its values in `buf`. `None`:
    /// plainly (none, a mistake, or a file not loaded).
    pub fn material<'b>(
        &self,
        name: &str,
        params: &MaterialParams,
        time: f64,
        buf: &'b mut [[f32; 4]; MAX_PARAMS],
    ) -> Option<Material<'b>> {
        let time = time as f32;
        match MaterialName::of(name) {
            MaterialName::Builtin(b) => {
                let n = b.code().values(&params.0, buf);
                Some(Material {
                    shader: ShaderRef::Builtin(b),
                    values: &buf[..n],
                    time,
                })
            }
            MaterialName::File(_) if self.loaded == name => {
                let shader = self.shader.as_ref()?.get();
                let n = shader.code.values(&params.0, buf);
                Some(Material {
                    shader: ShaderRef::Custom(shader.id),
                    values: &buf[..n],
                    time,
                })
            }
            _ => None,
        }
    }

    /// The parameters of what `name` names, when known: a built-in's,
    /// or the loaded file's.
    pub fn code(&self, name: &str) -> Option<ShaderCode> {
        match MaterialName::of(name) {
            MaterialName::Builtin(b) => Some(b.code().clone()),
            MaterialName::File(_) if self.loaded == name => {
                Some(self.shader.as_ref()?.get().code.clone())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read() {
        assert_eq!(MaterialName::of(""), MaterialName::None);
        assert_eq!(
            MaterialName::of("water"),
            MaterialName::Builtin(Builtin::Water)
        );
        assert_eq!(
            MaterialName::of("shaders/glow.eshader"),
            MaterialName::File("shaders/glow.eshader")
        );
        assert_eq!(MaterialName::of("glow"), MaterialName::Unknown);
    }

    #[test]
    fn a_built_in_draws_with_its_defaults_and_the_scenes_values() {
        let slot = MaterialSlot::default();
        let mut params = MaterialParams::default();
        params.set("progress", Variant::Float(0.25));
        let mut buf = [[0.0; 4]; MAX_PARAMS];
        let m = slot.material("dissolve", &params, 2.0, &mut buf).unwrap();
        assert_eq!(m.shader, ShaderRef::Builtin(Builtin::Dissolve));
        assert_eq!(m.values[0], [0.25, 0.0, 0.0, 0.0]);
        assert_eq!(m.values.len(), Builtin::Dissolve.code().params.len());
        assert_eq!(m.time, 2.0);
        assert!(slot.material("", &params, 0.0, &mut buf).is_none());
        assert!(
            slot.material("shaders/x.eshader", &params, 0.0, &mut buf)
                .is_none()
        );
    }

    #[test]
    fn params_round_trip_as_a_map() {
        let mut p = MaterialParams::default();
        p.set("speed", Variant::Float(3.0));
        let v = p.to_variant();
        assert_eq!(MaterialParams::from_variant(&v), Some(p));
        assert_eq!(
            MaterialParams::from_variant(&Variant::Nil),
            Some(MaterialParams::default())
        );
        assert_eq!(MaterialParams::from_variant(&Variant::Float(1.0)), None);
    }
}
