//! Opaque handle types and capability enums.
//!
//! All IDs are backend-allocated and opaque to game code. Comparing two
//! textures for equality is `id1 == id2`; nothing else is meaningful.

/// A handle to a GPU texture, allocated by the rendering backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureId(u64);

impl TextureId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// A handle to a loaded font, allocated by the rendering backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(u64);

impl FontId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// A handle to a live playback instance returned by `AudioServer::play`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoundId(u64);

impl SoundId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// A handle to a loaded audio clip, allocated by the audio backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioClipId(u64);

impl AudioClipId {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Metrics returned by `RenderingServer::measure_text`.
///
/// `offset_y` is the baseline offset the backend applies when drawing at
/// a given Y. Matches macroquad's `TextDimensions` shape so the adapter
/// is a direct field copy.
///
/// From `measure_text`, the height is the ink of the letters measured;
/// from `measure_line`, it is a full line's.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub offset_y: f32,
}

/// Rendering capability flags, probed with `RenderingServer::supports`.
///
/// A game that queries a feature the backend lacks takes a fallback path
///. New variants are added over time; match
/// arms must include `_`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderFeature {
    AlphaBlending,
    CustomShaders,
    TextureArray,
    Instancing,
    /// [`BlendMode`](crate::BlendMode)s other than `Alpha` (v0.4 L1).
    BlendModes,
    /// Off-screen [`Picture`](crate::Picture)s (v0.4 L1).
    Pictures,
    /// [`draw_lights`](crate::RenderingServer::draw_lights) (v0.4 L3).
    Lights,
    /// Shadows in `draw_lights`: without it, lights are drawn as if
    /// nothing stood in their way (v0.4 L3, ADR-101).
    Shadows,
}

/// How a texture is sampled when drawn larger or smaller than its
/// pixels (ADR-048). New textures are `Linear`; pixel art wants
/// `Nearest`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextureFilter {
    #[default]
    Linear,
    Nearest,
}

impl TextureFilter {
    /// The names a scene or resource file uses (`#[export(enum)]`).
    pub const NAMES: [&'static str; 2] = ["Linear", "Nearest"];
}

impl ember_core::VariantValue for TextureFilter {
    fn to_variant(&self) -> ember_core::Variant {
        ember_core::Variant::String(Self::NAMES[*self as usize].into())
    }

    fn from_variant(v: &ember_core::Variant) -> Option<Self> {
        match v.as_str()? {
            "Linear" => Some(Self::Linear),
            "Nearest" => Some(Self::Nearest),
            _ => None,
        }
    }
}

/// Audio capability flags, probed with `AudioServer::supports`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioFeature {
    PitchShift,
    Streaming,
    PositionalAudio,
}

/// One corner of a [`draw_triangles`](crate::RenderingServer::draw_triangles)
/// triangle: where it is and its colour. The colour blends across the
/// triangle from corner to corner (a gradient, a glow that fades out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorVertex {
    pub pos: glam::Vec2,
    pub color: ember_core::Color,
}

impl ColorVertex {
    pub fn new(pos: glam::Vec2, color: ember_core::Color) -> Self {
        Self { pos, color }
    }
}

/// The plain average of `colors` (alpha too): what a backend without
/// blended corners fills a triangle with.
pub fn average_color(colors: &[ember_core::Color]) -> ember_core::Color {
    if colors.is_empty() {
        return ember_core::Color::new(0.0, 0.0, 0.0, 0.0);
    }
    let n = colors.len() as f32;
    let sum = colors.iter().fold([0.0f32; 4], |s, c| {
        [s[0] + c.r, s[1] + c.g, s[2] + c.b, s[3] + c.a]
    });
    ember_core::Color::new(sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n)
}

/// One filled circle of a [`draw_circles`](crate::RenderingServer::draw_circles)
/// batch: particles, sparks, dots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub center: glam::Vec2,
    pub radius: f32,
    pub color: ember_core::Color,
}

impl Circle {
    pub fn new(center: glam::Vec2, radius: f32, color: ember_core::Color) -> Self {
        Self {
            center,
            radius,
            color,
        }
    }
}
