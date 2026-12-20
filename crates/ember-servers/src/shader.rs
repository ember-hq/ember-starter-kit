//! Shaders (v0.4 L2, ADR-097): the `.eshader` language, the five built
//! in, and what a draw needs to use one.
//!
//! A shader is a piece of GLSL ES 1.00 fragment code with a
//! `vec4 fragment()` function that returns each pixel's colour. Its
//! `uniform`s are its parameters: they show in the inspector, are saved
//! in the scene and set from Luau. A default may follow the name
//! (`uniform float speed = 2.0;`), which plain GLSL does not allow: it
//! is read here and taken out before the code is compiled.
//!
//! Ember gives the code:
//!
//! | name | what |
//! |---|---|
//! | `pick(at)` | the picture at `at` (a `UV`), as drawn; clear outside the node's box |
//! | `UV` | where this pixel is in the picture |
//! | `LOCAL` | where it is in the node's box, 0..1 from the top-left |
//! | `SIZE` | the box's size, in pixels |
//! | `PIXEL_SIZE` | one pixel right and down, in `UV` |
//! | `TIME` | seconds on the scene's clock |
//! | `COLOR` | the node's tint |
//! | `uv_at(local)` | the `UV` of a place in the box |
//!
//! A pixel is a texture pixel on a sprite, and a canvas unit elsewhere.
//!
//! ## Describing a parameter
//!
//! A comment says what a parameter does; the inspector shows it when the
//! pointer rests on the parameter, and `ember-editor classes` lists it.
//! Write it after the `uniform` on its line, or on `///` lines just above
//! it (both together are joined, the lines above first). A comment that
//! starts with `[min, max]` gives the range the value is meant to stay
//! in; the inspector shows it, keeps a drag inside it, and nothing else
//! clamps the value. A range is for a float, an int or a vec2; one written
//! wrong (`[0 1]`, `[1, 0]`) stays plain text and `ember-editor check`
//! says so.
//!
//! ```glsl
//! /// How far it has burnt away.
//! uniform float progress = 0.5; // [0, 1] 0: whole, 1: gone
//! uniform vec4 edge_color = vec4(1.0, 0.55, 0.1, 1.0); // the burning edge
//! ```

use crate::ServerError;
use ember_core::{Color, Variant};
use glam::Vec2;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

/// How far a shader may draw outside its node, in pixels: an outline
/// or a wave reaches this far, no further.
pub const MARGIN: f32 = 4.0;

/// The most parameters a shader may have.
pub const MAX_PARAMS: usize = 16;

/// A compiled shader, allocated by the rendering backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderId(u64);

impl ShaderId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// The shaders that come with the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// A line around the picture.
    Outline,
    /// The picture painted in one colour (a hit).
    Flash,
    /// Eaten away by noise, with a glowing edge.
    Dissolve,
    /// Waves that move with time.
    Water,
    /// An old screen: scanlines, a slight curve, dark corners.
    Crt,
}

impl Builtin {
    pub const ALL: [Builtin; 5] = [
        Builtin::Outline,
        Builtin::Flash,
        Builtin::Dissolve,
        Builtin::Water,
        Builtin::Crt,
    ];

    /// The names a `material` property uses.
    pub const NAMES: [&'static str; 5] = ["outline", "flash", "dissolve", "water", "crt"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// The built-in called `name`, if one is.
    pub fn named(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|n| *n == name)
            .map(|i| Self::ALL[i])
    }

    /// Its source, in the `.eshader` language.
    pub fn source(self) -> &'static str {
        match self {
            Builtin::Outline => include_str!("shaders/outline.eshader"),
            Builtin::Flash => include_str!("shaders/flash.eshader"),
            Builtin::Dissolve => include_str!("shaders/dissolve.eshader"),
            Builtin::Water => include_str!("shaders/water.eshader"),
            Builtin::Crt => include_str!("shaders/crt.eshader"),
        }
    }

    /// Its parsed code, read once.
    pub fn code(self) -> &'static ShaderCode {
        static CODES: OnceLock<Vec<ShaderCode>> = OnceLock::new();
        let codes = CODES.get_or_init(|| {
            Builtin::ALL
                .iter()
                .map(|b| {
                    ShaderCode::parse(b.name(), b.source())
                        .unwrap_or_else(|e| panic!("built-in shader {e}"))
                })
                .collect()
        });
        &codes[self as usize]
    }
}

/// Which shader a draw uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShaderRef {
    Builtin(Builtin),
    Custom(ShaderId),
}

/// A shader and the values of its parameters, for one draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material<'a> {
    pub shader: ShaderRef,
    /// One per parameter, in the order the shader declares them:
    /// `[x, y, z, w]`, a colour as `[r, g, b, a]`, a `bool` as 0 or 1.
    pub values: &'a [[f32; 4]],
    /// Seconds on the scene's clock (`TIME`).
    pub time: f32,
}

/// The type of a shader parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParamKind {
    Float,
    Int,
    Bool,
    Vec2,
    /// A colour without its alpha.
    Vec3,
    /// A colour.
    Vec4,
}

impl ParamKind {
    pub fn glsl(self) -> &'static str {
        match self {
            ParamKind::Float => "float",
            ParamKind::Int => "int",
            ParamKind::Bool => "bool",
            ParamKind::Vec2 => "vec2",
            ParamKind::Vec3 => "vec3",
            ParamKind::Vec4 => "vec4",
        }
    }

    fn from_glsl(word: &str) -> Option<Self> {
        Some(match word {
            "float" => ParamKind::Float,
            "int" => ParamKind::Int,
            "bool" => ParamKind::Bool,
            "vec2" => ParamKind::Vec2,
            "vec3" => ParamKind::Vec3,
            "vec4" => ParamKind::Vec4,
            _ => return None,
        })
    }

    /// What a value of this kind is, for an error: "a number".
    pub fn expected(self) -> &'static str {
        match self {
            ParamKind::Float => "a number",
            ParamKind::Int => "a whole number",
            ParamKind::Bool => "true or false",
            ParamKind::Vec2 => "a Vec2",
            ParamKind::Vec3 | ParamKind::Vec4 => "a Color",
        }
    }

    /// The zero of this kind, as a value.
    fn zero(self) -> Variant {
        match self {
            ParamKind::Float => Variant::Float(0.0),
            ParamKind::Int => Variant::Int(0),
            ParamKind::Bool => Variant::Bool(false),
            ParamKind::Vec2 => Variant::Vec2(Vec2::ZERO),
            ParamKind::Vec3 => Variant::Color(Color::rgba(0.0, 0.0, 0.0, 1.0)),
            ParamKind::Vec4 => Variant::Color(Color::rgba(0.0, 0.0, 0.0, 0.0)),
        }
    }

    /// `value` as this kind, if it can be: a whole number is a number,
    /// a number is a whole number when it has no fraction.
    pub fn coerce(self, value: &Variant) -> Option<Variant> {
        Some(match (self, value) {
            (ParamKind::Float, Variant::Float(f)) => Variant::Float(*f),
            (ParamKind::Float, Variant::Int(i)) => Variant::Float(*i as f64),
            (ParamKind::Int, Variant::Int(i)) => Variant::Int(*i),
            (ParamKind::Int, Variant::Float(f)) if f.fract() == 0.0 => Variant::Int(*f as i64),
            (ParamKind::Bool, Variant::Bool(b)) => Variant::Bool(*b),
            (ParamKind::Vec2, Variant::Vec2(v)) => Variant::Vec2(*v),
            (ParamKind::Vec3 | ParamKind::Vec4, Variant::Color(c)) => Variant::Color(*c),
            _ => return None,
        })
    }

    /// `value` as the four numbers a draw sends (`None`: not this kind).
    pub fn floats(self, value: &Variant) -> Option<[f32; 4]> {
        Some(match self.coerce(value)? {
            Variant::Float(f) => [f as f32, 0.0, 0.0, 0.0],
            Variant::Int(i) => [i as f32, 0.0, 0.0, 0.0],
            Variant::Bool(b) => [f32::from(u8::from(b)), 0.0, 0.0, 0.0],
            Variant::Vec2(v) => [v.x, v.y, 0.0, 0.0],
            Variant::Color(c) => [c.r, c.g, c.b, c.a],
            _ => return None,
        })
    }
}

/// One parameter: a `uniform` of the shader.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderParam {
    pub name: String,
    pub kind: ParamKind,
    /// The value it has when the scene sets none.
    pub default: Variant,
    /// What it does: its `///` lines above and the comment after it on
    /// its line, the range taken out ("" without any).
    pub doc: String,
    /// The range its value is meant to stay in, from a comment that
    /// starts with `[min, max]`. Only a hint: nothing clamps the value.
    pub range: Option<[f32; 2]>,
}

impl ShaderParam {
    /// What the inspector's tooltip says: the description, the range and
    /// the default, each a sentence ("From 0 to 1. Default 0.5.").
    pub fn tooltip(&self) -> String {
        let mut chars = self.doc.chars();
        let mut out: String = match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        };
        if !out.is_empty() && !out.ends_with(['.', '!', '?']) {
            out.push('.');
        }
        let mut add = |sentence: String| {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&sentence);
        };
        if let Some([lo, hi]) = self.range {
            add(format!("From {lo} to {hi}."));
        }
        add(format!("Default {}.", default_text(&self.default)));
        out
    }
}

/// A default as the tooltip writes it: `0.5`, `true`, `(1, 2)`,
/// `rgba(1, 0.8, 0.2, 1)`.
fn default_text(v: &Variant) -> String {
    match v {
        Variant::Float(f) => format!("{f}"),
        Variant::Int(i) => i.to_string(),
        Variant::Bool(b) => b.to_string(),
        Variant::Vec2(v) => format!("({}, {})", v.x, v.y),
        Variant::Color(c) => format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, c.a),
        other => format!("{other:?}"),
    }
}

/// A shader that does not parse or compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderError {
    /// The file (`shaders/glow.eshader`) or the built-in's name.
    pub label: String,
    /// The line in that file, when known.
    pub line: Option<u32>,
    pub message: String,
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}:{line}: {}", self.label, self.message),
            None => write!(f, "{}: {}", self.label, self.message),
        }
    }
}

impl std::error::Error for ShaderError {}

impl From<ShaderError> for ServerError {
    fn from(e: ShaderError) -> Self {
        ServerError::Backend(e.to_string())
    }
}

/// Names the engine gives the code; a parameter may not take one.
const RESERVED: &[&str] = &[
    "pick",
    "uv_at",
    "fragment",
    "main",
    "UV",
    "LOCAL",
    "SIZE",
    "PIXEL_SIZE",
    "TIME",
    "COLOR",
    "Texture",
];

/// What the shader reads: the drawn picture (`Texture`), or the screen
/// under it (`_ScreenTexture`, a screen effect).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShaderTarget {
    Picture,
    Screen,
}

/// A parsed `.eshader`: its parameters and its code, ready to compile.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderCode {
    /// The file or the built-in's name, for errors.
    pub label: String,
    pub params: Vec<ShaderParam>,
    /// Descriptions that could not be read as meant: a range written
    /// wrong, or one on a parameter it does nothing for. The shader works
    /// (the comment stays plain text); `ember-editor check` tells them.
    pub warnings: Vec<ShaderError>,
    /// The code as written, defaults taken out, line for line.
    body: String,
}

/// The vertex shader every material draws with: its varyings are the
/// ones [`ShaderCode::glsl`] reads.
pub const VERTEX: &str = "#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying highp vec2 ember_uv;
varying lowp vec4 ember_color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    ember_color = color0 / 255.0;
    ember_uv = texcoord;
}";

/// The uniforms every shader gets, besides its parameters: the box in
/// `UV` (`x0, y0, x1, y1`), one pixel in `UV` and the box's size in
/// pixels, and the time with whether the picture's colour is
/// premultiplied by its alpha (a layer is, a texture is not).
pub const ENGINE_UNIFORMS: [&str; 3] = ["ember_bounds", "ember_texel", "ember_info"];

impl ShaderCode {
    /// Read `text`, a shader named `label` (its path, for errors).
    pub fn parse(label: &str, text: &str) -> Result<Self, ShaderError> {
        let error = |line: usize, message: String| ShaderError {
            label: label.to_string(),
            line: Some(line as u32 + 1),
            message,
        };
        let mut params: Vec<ShaderParam> = Vec::new();
        let mut warnings = Vec::new();
        let mut body = String::with_capacity(text.len());
        let mut depth = 0i32;
        // `///` lines since the last line of code: the next uniform's.
        let mut above: Vec<&str> = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let (code, comment) = split_comment(raw);
            let trimmed = code.trim();
            if trimmed.is_empty() && raw.trim_start().starts_with("///") {
                above.push(raw.trim_start()[3..].trim());
                body.push_str(raw);
                body.push('\n');
                continue;
            }
            let above_doc = std::mem::take(&mut above).join(" ");
            if trimmed.starts_with("#version") {
                // The engine writes its own; the line stays, empty.
                body.push('\n');
                continue;
            }
            if depth == 0 && starts_with_word(trimmed, "uniform") {
                let (param, line, notes) =
                    parse_uniform(trimmed, &above_doc, comment).map_err(|m| error(i, m))?;
                warnings.extend(notes.into_iter().map(|m| error(i, m)));
                if params.iter().any(|p| p.name == param.name) {
                    return Err(error(i, format!("`{}` is declared twice", param.name)));
                }
                if params.len() == MAX_PARAMS {
                    return Err(error(
                        i,
                        format!("a shader has at most {MAX_PARAMS} parameters"),
                    ));
                }
                params.push(param);
                body.push_str(&line);
                body.push('\n');
                continue;
            }
            depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
            body.push_str(raw);
            body.push('\n');
        }
        if !has_fragment(text) {
            return Err(ShaderError {
                label: label.to_string(),
                line: None,
                message: "no `vec4 fragment()` function: it returns each pixel's colour, \
                          for example `vec4 fragment() { return pick(UV); }`"
                    .into(),
            });
        }
        Ok(Self {
            label: label.to_string(),
            params,
            warnings,
            body,
        })
    }

    /// The parameter called `name`.
    pub fn param(&self, name: &str) -> Option<&ShaderParam> {
        self.params.iter().find(|p| p.name == name)
    }

    /// The names of its parameters, joined: "progress, edge_color".
    pub fn param_names(&self) -> String {
        let names: Vec<&str> = self.params.iter().map(|p| p.name.as_str()).collect();
        if names.is_empty() {
            "none".into()
        } else {
            names.join(", ")
        }
    }

    /// The lines the engine writes before the code (see [`Self::glsl`]).
    fn prelude(target: ShaderTarget) -> String {
        // The screen is opaque: what its alpha holds (edges drawn over
        // it leave less than 1) is no part of the picture.
        let (texture, opaque) = match target {
            ShaderTarget::Picture => ("Texture", ""),
            ShaderTarget::Screen => ("_ScreenTexture", " c.a = inside.x * inside.y;"),
        };
        format!(
            "#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying highp vec2 ember_uv;
varying lowp vec4 ember_color;
uniform sampler2D {texture};
uniform highp vec4 ember_bounds;
uniform highp vec4 ember_texel;
uniform highp vec4 ember_info;
#define UV ember_uv
#define COLOR ember_color
#define TIME ember_info.x
#define PIXEL_SIZE ember_texel.xy
#define SIZE ember_texel.zw
vec2 LOCAL;
vec4 pick(vec2 at) {{
    vec2 lo = min(ember_bounds.xy, ember_bounds.zw);
    vec2 hi = max(ember_bounds.xy, ember_bounds.zw);
    vec2 inside = step(lo, at) * step(at, hi);
    vec4 c = texture2D({texture}, at) * (inside.x * inside.y);{opaque}
    if (ember_info.y > 0.5) {{ c.rgb /= max(c.a, 0.0001); }}
    return c * COLOR;
}}
vec2 uv_at(vec2 local) {{ return mix(ember_bounds.xy, ember_bounds.zw, local); }}
"
        )
    }

    /// How many lines the engine writes before the file's first, in
    /// [`glsl`](Self::glsl): a compiler's line minus this is the file's.
    pub fn lines_before(target: ShaderTarget) -> u32 {
        Self::prelude(target).lines().count() as u32
    }

    /// The whole fragment shader, GLSL ES 1.00 (WebGL 1, and desktop GL
    /// through macroquad's `#version 100`).
    pub fn glsl(&self, target: ShaderTarget) -> String {
        let mut out = Self::prelude(target);
        out.push_str(&self.body);
        out.push_str(
            "void main() {
    LOCAL = (ember_uv - ember_bounds.xy) / (ember_bounds.zw - ember_bounds.xy);
    vec4 c = fragment();
#ifdef EMBER_MULTIPLY
    c = vec4(mix(vec3(1.0), c.rgb, c.a), 1.0);
#endif
#ifdef EMBER_SCREEN
    c = vec4(c.rgb * c.a, c.a);
#endif
    gl_FragColor = c;
}
",
        );
        out
    }

    /// A compiler's message about [`glsl`](Self::glsl), told about this
    /// file: its first error, at the file's own line when the message
    /// names one.
    pub fn compile_error(&self, target: ShaderTarget, log: &str) -> ShaderError {
        let offset = Self::lines_before(target);
        let body_lines = self.body.lines().count() as u32;
        // The first line that names a line, else the first that says
        // "error" ("Fragment shader error:" is miniquad's own heading).
        let lines = || log.lines().map(str::trim).filter(|l| !l.is_empty());
        let first = lines()
            .find(|l| glsl_line(l).is_some())
            .or_else(|| lines().find(|l| l.to_ascii_lowercase().contains("error")))
            .or_else(|| lines().next())
            .unwrap_or("does not compile");
        let (line, message) = match glsl_line(first) {
            Some((n, rest)) if n > offset && n <= offset + body_lines => (Some(n - offset), rest),
            Some((_, rest)) => (None, rest),
            None => (None, first.to_string()),
        };
        ShaderError {
            label: self.label.clone(),
            line,
            message: if message.is_empty() {
                "does not compile".into()
            } else {
                message
            },
        }
    }

    /// The four numbers each parameter sends, from `set` (by name) or
    /// its default, into `out`. Returns how many were written.
    pub fn values(&self, set: &BTreeMap<String, Variant>, out: &mut [[f32; 4]]) -> usize {
        let mut n = 0;
        for (param, slot) in self.params.iter().zip(out.iter_mut()) {
            *slot = set
                .get(&param.name)
                .and_then(|v| param.kind.floats(v))
                .or_else(|| param.kind.floats(&param.default))
                .unwrap_or([0.0; 4]);
            n += 1;
        }
        n
    }

    /// Check `value` for parameter `name`: what it is as that kind, or
    /// a sentence saying what is wrong.
    pub fn check(&self, name: &str, value: &Variant) -> Result<Variant, String> {
        let Some(param) = self.param(name) else {
            return Err(format!(
                "{} has no parameter `{name}` (it has: {})",
                self.label,
                self.param_names()
            ));
        };
        param.kind.coerce(value).ok_or_else(|| {
            format!(
                "{}'s `{name}` is {}, not {value:?}",
                self.label,
                param.kind.expected()
            )
        })
    }
}

/// `(code, comment)`: a line cut at `//`.
fn split_comment(line: &str) -> (&str, &str) {
    match line.find("//") {
        Some(at) => (&line[..at], line[at + 2..].trim()),
        None => (line, ""),
    }
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

fn is_name(word: &str) -> bool {
    let mut chars = word.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A description, and the range at the start of the comment it came
/// from: `"[0, 1] how much"` is `("how much", Some([0, 1]))`.
fn split_range(comment: &str) -> (&str, Option<[f32; 2]>) {
    let range = comment.strip_prefix('[').and_then(|rest| {
        let (inside, after) = rest.split_once(']')?;
        let (lo, hi) = inside.split_once(',')?;
        let lo: f32 = lo.trim().parse().ok()?;
        let hi: f32 = hi.trim().parse().ok()?;
        Some(([lo, hi], after.trim()))
    });
    match range {
        Some((range, after)) => (after, Some(range)),
        None => (comment, None),
    }
}

/// Why a comment that starts like a range is not one: `[0 1]`,
/// `[0, 1, 2]`, `[0, 1` (only digits, signs, points and commas inside the
/// brackets; `[not a range]` is plain text).
fn malformed_range(comment: &str) -> Option<String> {
    let rest = comment.strip_prefix('[')?;
    let numberish = |c: char| c.is_ascii_digit() || " \t.,-+eE".contains(c);
    // Without a `]`, the numbers it starts with.
    let (inside, closed) = match rest.split_once(']') {
        Some((inside, _)) => (inside, true),
        None => (rest.split(|c| !numberish(c)).next().unwrap_or(""), false),
    };
    let numeric = inside.chars().any(|c| c.is_ascii_digit()) && inside.chars().all(numberish);
    if !numeric || split_range(comment).1.is_some() {
        return None;
    }
    let shown = format!("[{}{}", inside.trim_end(), if closed { "]" } else { "" });
    Some(format!(
        "`{shown}` is not a range: write `[min, max]` at the start of the comment, \
         for example `[0, 1]`"
    ))
}

/// One `uniform` line, with the `///` lines above it and its own
/// comment: the parameter, the line as GLSL takes it, and what is wrong
/// with its description (see [`ShaderCode::warnings`]).
fn parse_uniform(
    code: &str,
    above: &str,
    comment: &str,
) -> Result<(ShaderParam, String, Vec<String>), String> {
    let Some(decl) = code.strip_suffix(';').map(str::trim) else {
        return Err("a `uniform` ends with `;` on its own line".into());
    };
    let (decl, default) = match decl.split_once('=') {
        Some((d, v)) => (d.trim(), Some(v.trim())),
        None => (decl, None),
    };
    let mut words: Vec<&str> = decl.split_whitespace().skip(1).collect();
    if matches!(words.first(), Some(&("lowp" | "mediump" | "highp"))) {
        words.remove(0);
    }
    let [ty, name] = words[..] else {
        return Err("write a parameter as `uniform float name = 1.0;`, one to a line".into());
    };
    if ty.starts_with("sampler") {
        return Err("a picture as a parameter is not supported yet".into());
    }
    let Some(kind) = ParamKind::from_glsl(ty) else {
        return Err(format!(
            "`{ty}` cannot be a parameter: use float, int, bool, vec2, vec3 or vec4"
        ));
    };
    if !is_name(name) || name.contains("__") {
        return Err(format!("`{name}` is not a name a parameter can have"));
    }
    if RESERVED.contains(&name) || name.starts_with("ember_") || name.starts_with("gl_") {
        return Err(format!(
            "`{name}` is a name Ember gives the code: choose another"
        ));
    }
    let default = match default {
        Some(text) => parse_value(kind, text)
            .ok_or_else(|| format!("`{text}` is not {} for `{name}`", kind.expected()))?,
        None => kind.zero(),
    };
    let mut notes: Vec<String> = [above, comment]
        .into_iter()
        .filter_map(malformed_range)
        .collect();
    let (above, range_above) = split_range(above);
    let (after, range_after) = split_range(comment);
    let range = range_after.or(range_above);
    if let Some([lo, hi]) = range {
        if matches!(kind, ParamKind::Bool | ParamKind::Vec3 | ParamKind::Vec4) {
            notes.push(format!(
                "`{name}` is a {}: a range does nothing for it",
                match kind {
                    ParamKind::Bool => "bool",
                    _ => "colour",
                }
            ));
        } else if lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) {
            notes.push(format!(
                "the range `[{lo}, {hi}]` of `{name}` must go up: write the smaller end first"
            ));
        }
    }
    let doc = match (above.is_empty(), after.is_empty()) {
        (false, false) => format!("{above} {after}"),
        (false, true) => above.to_string(),
        _ => after.to_string(),
    };
    let param = ShaderParam {
        name: name.to_string(),
        kind,
        default,
        doc,
        range,
    };
    Ok((param, format!("uniform {} {name};", kind.glsl()), notes))
}

/// A default as written in GLSL: `0.5`, `3`, `true`, `vec2(1.0, 2.0)`,
/// `vec4(1.0)`.
fn parse_value(kind: ParamKind, text: &str) -> Option<Variant> {
    let number = |t: &str| t.trim().trim_end_matches('f').parse::<f64>().ok();
    let parts = |name: &str, n: usize| -> Option<Vec<f32>> {
        let inner = text
            .strip_prefix(name)?
            .trim()
            .strip_prefix('(')?
            .strip_suffix(')')?;
        let values: Option<Vec<f32>> = inner
            .split(',')
            .map(|p| number(p).map(|v| v as f32))
            .collect();
        let values = values?;
        match values.len() {
            1 => Some(vec![values[0]; n]),
            len if len == n => Some(values),
            _ => None,
        }
    };
    Some(match kind {
        ParamKind::Float => Variant::Float(number(text)?),
        ParamKind::Int => Variant::Int(text.trim().parse().ok()?),
        ParamKind::Bool => Variant::Bool(match text.trim() {
            "true" => true,
            "false" => false,
            _ => return None,
        }),
        ParamKind::Vec2 => {
            let v = parts("vec2", 2)?;
            Variant::Vec2(Vec2::new(v[0], v[1]))
        }
        ParamKind::Vec3 => {
            let v = parts("vec3", 3)?;
            Variant::Color(Color::rgba(v[0], v[1], v[2], 1.0))
        }
        ParamKind::Vec4 => {
            let v = parts("vec4", 4)?;
            Variant::Color(Color::rgba(v[0], v[1], v[2], v[3]))
        }
    })
}

/// True when `text` defines `vec4 fragment()`.
fn has_fragment(text: &str) -> bool {
    let flat: String = text
        .lines()
        .map(|l| split_comment(l).0)
        .collect::<Vec<_>>()
        .join(" ");
    let words: String = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    [
        "vec4 fragment()",
        "vec4 fragment ()",
        "vec4 fragment(void)",
        "vec4 fragment (void)",
    ]
    .iter()
    .any(|f| words.contains(f))
}

/// The line a GLSL compiler's message names, and the message after it.
/// Knows `ERROR: 0:12: …` (Apple, ANGLE, WebGL), `0:12(5): error: …`
/// (Mesa) and `0(12) : error …` (NVIDIA).
fn glsl_line(message: &str) -> Option<(u32, String)> {
    let digits = |s: &str| -> Option<(u32, usize)> {
        let n: String = s.chars().take_while(char::is_ascii_digit).collect();
        Some((n.parse().ok()?, n.len()))
    };
    for (at, _) in message.match_indices('0') {
        let rest = &message[at + 1..];
        let before_ok = at == 0 || !message.as_bytes()[at - 1].is_ascii_digit();
        if !before_ok {
            continue;
        }
        let (line, after) = if let Some(r) = rest.strip_prefix(':') {
            let (n, len) = digits(r)?;
            (n, &r[len..])
        } else if let Some(r) = rest.strip_prefix('(') {
            let (n, len) = digits(r)?;
            (n, r[len..].strip_prefix(')')?)
        } else {
            continue;
        };
        // `(5)` after the line is a column (Mesa).
        let after = match after.strip_prefix('(') {
            Some(r) => r.split_once(')').map_or(r, |(_, t)| t),
            None => after,
        };
        let text = after
            .trim_start_matches([':', ' '])
            .trim_start_matches("error:")
            .trim_start_matches("error")
            .trim();
        return Some((line, text.to_string()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOW: &str = "// A soft pulse.
uniform float speed = 2.0; // how fast it pulses
uniform vec4 glow = vec4(1.0, 0.8, 0.2, 1.0);
uniform bool on;

vec4 fragment() {
    vec4 c = pick(UV);
    float k = 0.5 + 0.5 * sin(TIME * speed);
    return vec4(mix(c.rgb, glow.rgb, k * glow.a), c.a);
}
";

    #[test]
    fn a_shader_can_lay_its_colour_as_multiply_or_screen() {
        let code = ShaderCode::parse("shaders/glow.eshader", GLOW).unwrap();
        let glsl = code.glsl(ShaderTarget::Picture);
        assert!(glsl.contains("#ifdef EMBER_MULTIPLY"));
        assert!(glsl.contains("#ifdef EMBER_SCREEN\n    c = vec4(c.rgb * c.a, c.a);"));
    }

    #[test]
    fn parameters_are_read_with_their_defaults_and_comments() {
        let code = ShaderCode::parse("shaders/glow.eshader", GLOW).unwrap();
        let names: Vec<_> = code.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["speed", "glow", "on"]);
        assert_eq!(code.params[0].default, Variant::Float(2.0));
        assert_eq!(code.params[0].doc, "how fast it pulses");
        assert_eq!(
            code.params[1].default,
            Variant::Color(Color::rgba(1.0, 0.8, 0.2, 1.0))
        );
        assert_eq!(code.params[2].default, Variant::Bool(false));
    }

    #[test]
    fn a_comment_above_and_a_range_describe_a_parameter() {
        let text = "/// How far it has burnt away.
/// Tween it from 0 to 1.
uniform float progress = 0.5; // [0, 1] 0: whole, 1: gone
uniform float edge = 0.1; // [0, 0.5]
/// Not a parameter's: code follows.
float k = 1.0;
uniform bool on;
vec4 fragment() { return pick(UV); }
";
        let code = ShaderCode::parse("burn", text).unwrap();
        let p = &code.params[0];
        assert_eq!(
            p.doc,
            "How far it has burnt away. Tween it from 0 to 1. 0: whole, 1: gone"
        );
        assert_eq!(p.range, Some([0.0, 1.0]));
        assert_eq!(
            p.tooltip(),
            "How far it has burnt away. Tween it from 0 to 1. 0: whole, 1: gone. \
             From 0 to 1. Default 0.5."
        );
        assert_eq!(code.params[1].doc, "");
        assert_eq!(code.params[1].range, Some([0.0, 0.5]));
        assert_eq!(code.params[1].tooltip(), "From 0 to 0.5. Default 0.1.");
        assert_eq!(code.params[2].doc, "", "the comment above went to the code");
        assert_eq!(code.params[2].tooltip(), "Default false.");
        // A comment that only looks like a range stays as written.
        let code = ShaderCode::parse(
            "x",
            "uniform float a; // [not a range] text\nvec4 fragment() { return pick(UV); }",
        )
        .unwrap();
        assert_eq!(code.params[0].doc, "[not a range] text");
        assert_eq!(code.params[0].range, None);
        // The lines are kept for the compiler's messages.
        let glsl = ShaderCode::parse("burn", text)
            .unwrap()
            .glsl(ShaderTarget::Picture);
        let prelude = ShaderCode::prelude(ShaderTarget::Picture).lines().count();
        assert_eq!(
            glsl.lines().nth(prelude + 2),
            Some("uniform float progress;")
        );
    }

    #[test]
    fn a_range_written_wrong_is_a_warning_and_stays_text() {
        let text = "uniform float a = 0.5; // [0 1] how much
/// [0, 1, 2] how far
uniform float b;
uniform float c; // [1, 0] backwards
uniform float d; // [2, 2] no room
uniform bool on; // [0, 1] a switch
uniform vec4 tint = vec4(1.0); // [0, 1] a colour
uniform float e; // [0, 1 how far
uniform float f; // [not a range] fine
uniform int g; // [-2, 3] fine
uniform vec2 h; // [0, 10] fine
vec4 fragment() { return pick(UV); }
";
        let code = ShaderCode::parse("shaders/odd.eshader", text).unwrap();
        let said: Vec<String> = code.warnings.iter().map(ToString::to_string).collect();
        assert_eq!(
            said,
            [
                "shaders/odd.eshader:1: `[0 1]` is not a range: write `[min, max]` at the \
                 start of the comment, for example `[0, 1]`",
                "shaders/odd.eshader:3: `[0, 1, 2]` is not a range: write `[min, max]` at \
                 the start of the comment, for example `[0, 1]`",
                "shaders/odd.eshader:4: the range `[1, 0]` of `c` must go up: write the \
                 smaller end first",
                "shaders/odd.eshader:5: the range `[2, 2]` of `d` must go up: write the \
                 smaller end first",
                "shaders/odd.eshader:6: `on` is a bool: a range does nothing for it",
                "shaders/odd.eshader:7: `tint` is a colour: a range does nothing for it",
                "shaders/odd.eshader:8: `[0, 1` is not a range: write `[min, max]` at the \
                 start of the comment, for example `[0, 1]`",
            ]
        );
        // The shader still works; the comments stay as written.
        assert_eq!(code.params[0].doc, "[0 1] how much");
        assert_eq!(code.params[0].range, None);
        assert_eq!(code.params[1].doc, "[0, 1, 2] how far");
        assert_eq!(code.params[8].range, Some([-2.0, 3.0]));
    }

    #[test]
    fn the_built_ins_have_no_warnings() {
        for b in Builtin::ALL {
            assert_eq!(b.code().warnings, [], "{}", b.name());
        }
    }

    #[test]
    fn every_built_in_parameter_is_described() {
        for b in Builtin::ALL {
            for p in &b.code().params {
                assert!(
                    !p.doc.is_empty(),
                    "{}.{} has no description",
                    b.name(),
                    p.name
                );
            }
        }
    }

    #[test]
    fn the_glsl_has_no_defaults_and_keeps_the_lines() {
        let code = ShaderCode::parse("glow", GLOW).unwrap();
        let glsl = code.glsl(ShaderTarget::Picture);
        assert!(glsl.contains("uniform float speed;"));
        assert!(!glsl.contains("= 2.0"));
        assert!(glsl.starts_with("#version 100"));
        let prelude = ShaderCode::prelude(ShaderTarget::Picture).lines().count();
        let line = glsl.lines().nth(prelude + 6).unwrap();
        assert_eq!(line.trim(), "vec4 c = pick(UV);", "line 7 of the file");
        assert!(
            code.glsl(ShaderTarget::Screen)
                .contains("uniform sampler2D _ScreenTexture;")
        );
    }

    #[test]
    fn mistakes_name_their_line() {
        let bad = |text: &str| ShaderCode::parse("shaders/x.eshader", text).unwrap_err();
        let e = bad("uniform mat4 m;\nvec4 fragment() { return pick(UV); }");
        assert_eq!(e.line, Some(1));
        assert!(e.to_string().starts_with("shaders/x.eshader:1: `mat4`"));
        let e = bad("\nuniform float TIME;\nvec4 fragment() { return pick(UV); }");
        assert_eq!(e.line, Some(2));
        let e = bad("uniform float a = red;\nvec4 fragment() { return pick(UV); }");
        assert!(e.message.contains("not a number"), "{e}");
        let e = bad("void main() {}");
        assert_eq!(e.line, None);
        assert!(e.message.contains("vec4 fragment()"));
    }

    #[test]
    fn a_compiler_error_is_told_at_the_files_line() {
        let code = ShaderCode::parse("shaders/glow.eshader", GLOW).unwrap();
        let offset = ShaderCode::prelude(ShaderTarget::Picture).lines().count() as u32;
        for log in [
            format!(
                "ERROR: 0:{}: 'pick2' : no matching overloaded function found",
                offset + 7
            ),
            format!("0:{}(12): error: `pick2' undeclared", offset + 7),
            format!(
                "0({}) : error C1008: undefined variable \"pick2\"",
                offset + 7
            ),
        ] {
            let e = code.compile_error(
                ShaderTarget::Picture,
                &format!("Fragment shader error:\n{log}"),
            );
            assert_eq!(e.line, Some(7), "{log}");
            assert!(e.message.contains("pick2"), "{}", e.message);
        }
        let e = code.compile_error(ShaderTarget::Picture, "something odd");
        assert_eq!(e.line, None);
    }

    #[test]
    fn values_come_from_the_scene_or_the_defaults() {
        let code = ShaderCode::parse("glow", GLOW).unwrap();
        let mut set = BTreeMap::new();
        set.insert("speed".to_string(), Variant::Int(4));
        set.insert("on".to_string(), Variant::Bool(true));
        let mut out = [[9.0; 4]; MAX_PARAMS];
        assert_eq!(code.values(&set, &mut out), 3);
        assert_eq!(out[0], [4.0, 0.0, 0.0, 0.0]);
        assert_eq!(out[1], [1.0, 0.8, 0.2, 1.0]);
        assert_eq!(out[2], [1.0, 0.0, 0.0, 0.0]);
        assert!(code.check("speed", &Variant::Float(1.5)).is_ok());
        let e = code.check("sped", &Variant::Float(1.5)).unwrap_err();
        assert!(e.contains("speed, glow, on"), "{e}");
        assert!(code.check("glow", &Variant::Float(1.0)).is_err());
    }

    #[test]
    fn the_built_ins_parse() {
        for b in Builtin::ALL {
            let code = b.code();
            assert_eq!(code.label, b.name());
            assert_eq!(Builtin::named(b.name()), Some(b));
            assert!(!code.params.is_empty(), "{}", b.name());
        }
        assert_eq!(Builtin::named("shaders/x.eshader"), None);
    }
}
