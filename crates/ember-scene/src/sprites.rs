//! `SpriteFrames` and the `AnimatedSprite` node (ADR-057).
//!
//! A `SpriteFrames` is a sprite sheet cut into a grid of equal frames,
//! numbered row-major from 0, plus named clips: a list of frame numbers,
//! a speed in frames per second, and whether the clip loops. It is a RON
//! file, `.esprites`. An `AnimatedSprite` plays one clip of a set at a
//! time and draws the current frame; without a texture it draws a plain
//! colour rectangle per clip (procedural art, tests), as `TileMap` does.

use crate::library::FilterWire;
use crate::material::{MaterialParams, MaterialRef, MaterialSlot, Shading};
use crate::{DrawContext, Node, NodeContext, NodeId, NodeName, PropertyHint, SceneError};
use ember_assets::{Asset, AssetError, AssetLoadContext, AssetServer, Handle, Texture};
use ember_core::math::{Rect, Transform2D};
use ember_core::{Color, Object, Variant, VariantValue};
use ember_servers::{BlendMode, RenderingServer, SpriteFx, TextureFilter, TextureId};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::sync::Arc;

/// One named animation: frames of the sheet played at `fps`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteClip {
    pub name: String,
    /// Sheet frame numbers, in play order (a frame may repeat).
    pub frames: Vec<u32>,
    /// Frames per second, `> 0`.
    pub fps: f32,
    /// Start again after the last frame; otherwise stop on it and finish.
    pub looping: bool,
    /// Fill of the fallback rectangle when the set has no texture.
    pub color: Color,
}

impl SpriteClip {
    /// A looping clip, white.
    pub fn new(name: &str, frames: impl Into<Vec<u32>>, fps: f32) -> Self {
        Self {
            name: name.into(),
            frames: frames.into(),
            fps,
            looping: true,
            color: Color::WHITE,
        }
    }

    /// Builder: play once, then stop on the last frame.
    pub fn once(mut self) -> Self {
        self.looping = false;
        self
    }

    /// Builder: the fallback rectangle's colour.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Seconds one frame stays on screen at speed 1.
    pub fn frame_duration(&self) -> f32 {
        1.0 / self.fps
    }

    /// Seconds for the whole clip at speed 1.
    pub fn duration(&self) -> f32 {
        self.frames.len() as f32 / self.fps
    }
}

/// A sprite sheet and the clips cut from it.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteFrames {
    /// The sheet, as an asset path (`"spirit.png"`); empty for none.
    pub texture: String,
    /// One frame's size in texture pixels; also the drawn size at
    /// `scale` 1 (and the fallback rectangle's size).
    pub frame_size: Vec2,
    /// Frames per sheet row (`>= 1`): frame `n` is at column
    /// `n % columns`, row `n / columns`.
    pub columns: u32,
    /// Gap between frames, and around them, in texture pixels.
    pub spacing: f32,
    pub margin: f32,
    pub clips: Vec<SpriteClip>,
    /// How the sheet is sampled when scaled; `Nearest` for pixel art.
    pub filter: TextureFilter,
    /// The loaded sheet: set by [`Self::load_texture`] or
    /// [`Self::with_texture_id`]. Never saved.
    pub texture_id: Option<TextureId>,
}

impl Default for SpriteFrames {
    fn default() -> Self {
        Self {
            texture: String::new(),
            frame_size: Vec2::splat(16.0),
            columns: 1,
            spacing: 0.0,
            margin: 0.0,
            clips: Vec::new(),
            filter: TextureFilter::Linear,
            texture_id: None,
        }
    }
}

// --- File format: plain tuples, as `glam` / `Color` have no serde. ---

fn white() -> (f32, f32, f32, f32) {
    (1.0, 1.0, 1.0, 1.0)
}
fn is_white(c: &(f32, f32, f32, f32)) -> bool {
    *c == white()
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}
fn one() -> u32 {
    1
}
fn is_one(n: &u32) -> bool {
    *n == 1
}

#[derive(Serialize, Deserialize)]
struct ClipWire {
    name: String,
    frames: Vec<u32>,
    fps: f32,
    #[serde(rename = "loop", default = "yes", skip_serializing_if = "is_true")]
    looping: bool,
    #[serde(default = "white", skip_serializing_if = "is_white")]
    color: (f32, f32, f32, f32),
}

#[derive(Serialize, Deserialize)]
struct SpriteFramesWire {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    texture: String,
    #[serde(default, skip_serializing_if = "FilterWire::is_linear")]
    filter: FilterWire,
    frame_size: (f32, f32),
    #[serde(default = "one", skip_serializing_if = "is_one")]
    columns: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    spacing: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    margin: f32,
    clips: Vec<ClipWire>,
}

impl SpriteFrames {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder: a sheet `texture` of `frame_size`-pixel frames,
    /// `columns` per row.
    pub fn with_sheet(mut self, texture: &str, frame_size: Vec2, columns: u32) -> Self {
        self.texture = texture.into();
        self.frame_size = frame_size;
        self.columns = columns;
        self
    }

    /// Builder: the frame size alone (no texture: colour rectangles).
    pub fn with_frame_size(mut self, frame_size: Vec2) -> Self {
        self.frame_size = frame_size;
        self
    }

    pub fn with_clip(mut self, clip: SpriteClip) -> Self {
        self.clips.push(clip);
        self
    }

    pub fn with_texture_id(mut self, id: TextureId) -> Self {
        self.texture_id = Some(id);
        self
    }

    /// The clip called `name`.
    pub fn clip(&self, name: &str) -> Option<&SpriteClip> {
        self.clips.iter().find(|c| c.name == name)
    }

    /// Where sheet frame `frame` sits in the texture, in pixels.
    pub fn region(&self, frame: u32) -> Rect {
        let columns = self.columns.max(1);
        let (col, row) = (frame % columns, frame / columns);
        let step = self.frame_size + Vec2::splat(self.spacing);
        Rect::new(
            self.margin + col as f32 * step.x,
            self.margin + row as f32 * step.y,
            self.frame_size.x,
            self.frame_size.y,
        )
    }

    /// A positive frame size, at least one column, and clips with a
    /// unique non-empty name, at least one frame and a positive finite
    /// `fps`.
    pub fn validate(&self) -> Result<(), SceneError> {
        let bad = |msg: String| Err(SceneError::Parse(msg));
        let size_ok = |v: f32| v.is_finite() && v > 0.0;
        if !size_ok(self.frame_size.x) || !size_ok(self.frame_size.y) {
            return bad(format!("frame_size {:?} must be positive", self.frame_size));
        }
        if self.columns == 0 {
            return bad("columns must be at least 1".into());
        }
        for (i, c) in self.clips.iter().enumerate() {
            if c.name.is_empty() {
                return bad(format!("clip {i} has no name"));
            }
            if self.clips[..i].iter().any(|d| d.name == c.name) {
                return bad(format!("clip `{}` is defined twice", c.name));
            }
            if c.frames.is_empty() {
                return bad(format!("clip `{}` has no frames", c.name));
            }
            if !(c.fps.is_finite() && c.fps > 0.0) {
                return bad(format!("clip `{}`: fps {} must be positive", c.name, c.fps));
            }
        }
        Ok(())
    }

    /// Parse a `.esprites` file:
    /// `(texture: "spirit.png", frame_size: (16.0, 16.0), columns: 4, clips: [(name: "idle", frames: [0, 1], fps: 4.0)])`.
    pub fn from_ron(text: &str) -> Result<Self, SceneError> {
        let w: SpriteFramesWire =
            ron::from_str(text).map_err(|e| SceneError::Parse(e.to_string()))?;
        let set = Self {
            texture: w.texture,
            filter: w.filter.into(),
            frame_size: Vec2::new(w.frame_size.0, w.frame_size.1),
            columns: w.columns,
            spacing: w.spacing,
            margin: w.margin,
            clips: w
                .clips
                .into_iter()
                .map(|c| SpriteClip {
                    name: c.name,
                    frames: c.frames,
                    fps: c.fps,
                    looping: c.looping,
                    color: Color::new(c.color.0, c.color.1, c.color.2, c.color.3),
                })
                .collect(),
            texture_id: None,
        };
        set.validate()?;
        Ok(set)
    }

    pub fn to_ron(&self) -> String {
        let w = SpriteFramesWire {
            texture: self.texture.clone(),
            filter: self.filter.into(),
            frame_size: (self.frame_size.x, self.frame_size.y),
            columns: self.columns,
            spacing: self.spacing,
            margin: self.margin,
            clips: self
                .clips
                .iter()
                .map(|c| ClipWire {
                    name: c.name.clone(),
                    frames: c.frames.clone(),
                    fps: c.fps,
                    looping: c.looping,
                    color: (c.color.r, c.color.g, c.color.b, c.color.a),
                })
                .collect(),
        };
        ron::ser::to_string_pretty(&w, ron::ser::PrettyConfig::default().new_line("\n".into()))
            .expect("sprite frames always serialize")
    }

    /// Load `texture` through `assets` and keep its id. A set with no
    /// texture is left as is.
    pub fn load_texture(
        &mut self,
        assets: &AssetServer,
        rendering: &mut dyn RenderingServer,
    ) -> Result<(), AssetError> {
        if !self.texture.is_empty() {
            let id = assets.texture(&self.texture, rendering)?.get().id;
            if self.filter == TextureFilter::Nearest {
                rendering.set_texture_filter(id, self.filter);
            }
            self.texture_id = Some(id);
        }
        Ok(())
    }
}

impl Asset for SpriteFrames {
    fn extensions() -> &'static [&'static str] {
        &["esprites"]
    }

    /// The data only; call [`SpriteFrames::load_texture`] for the sheet.
    fn load(bytes: &[u8], _ctx: &mut AssetLoadContext) -> Result<Self, AssetError> {
        let text = std::str::from_utf8(bytes).map_err(|e| AssetError::Parse(e.to_string()))?;
        Self::from_ron(text).map_err(|e| AssetError::Parse(e.to_string()))
    }
}

// --- AnimatedSprite --------------------------------------------------

/// Emitted by an [`AnimatedSprite`] when a clip that does not loop
/// shows its last frame for its full time. `node` is the sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationFinished {
    pub node: NodeId,
    pub clip: String,
}

/// Plays clips of a [`SpriteFrames`]. Draws the current frame with its
/// top-left at its local origin, `frame_size` big, through its
/// `transform` (ADR-064): `position` places the top-left in the parent's
/// space, `scale` and `rotation` turn and size it, and children follow.
///
/// Saved properties: `position`, `rotation`, `scale`, `frames` (the set's asset
/// path), `clip`, `frame`, `playing`, `speed_scale`, `flip_h`, `flip_v`,
/// `tint`, `centered`, `offset`, plus `visible` and `z` as the scene
/// entry's own fields.
///
/// `centered: true` puts the frame's centre on the origin, so `scale`,
/// `rotation` and flips turn it about its middle (v0.3 U3); the default,
/// `false`, keeps the top-left there, as before. `offset` moves the frame
/// from that point.
/// `playing: true` in a scene starts the clip on load (autoplay).
#[derive(Debug, Clone)]
pub struct AnimatedSprite {
    name: String,
    pub transform: Transform2D,
    /// Asset path of the frames, saved with the scene; the loaded set is
    /// given with [`Self::set_frames`].
    pub frames_path: String,
    /// Multiplies `dt`; 0 or negative holds the frame.
    pub speed_scale: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// Multiplies the sprite (or the fallback rectangle's colour).
    pub tint: Color,
    /// The frame's centre on the origin, not its top-left (U3).
    pub centered: bool,
    /// Moves the frame from the origin (or from centred).
    pub offset: Vec2,
    /// Painted over the picture; its alpha is how much (v0.4 L2).
    pub flash: Color,
    /// A one-pixel line around the picture; clear: none.
    pub outline: Color,
    /// How it is laid over what is there (v0.4 L1).
    pub blend: BlendMode,
    /// The shader it is drawn through (v0.4 L2, see [`crate::material`]).
    pub material: String,
    /// The values its parameters take, by name.
    pub material_params: MaterialParams,
    pub z: f32,
    pub visible: bool,
    frames: Option<Arc<SpriteFrames>>,
    /// The `frames_path` the set came from (empty: the game gave its own).
    attached_path: String,
    /// Keeps the sheet loaded in `ready` cached.
    texture_handle: Option<Handle<Texture>>,
    clip: String,
    frame: usize,
    /// Seconds the current frame has been shown.
    frame_time: f32,
    playing: bool,
    finished: bool,
    material_slot: MaterialSlot,
}

impl Default for AnimatedSprite {
    fn default() -> Self {
        Self {
            name: "AnimatedSprite".into(),
            transform: Transform2D::IDENTITY,
            frames_path: String::new(),
            speed_scale: 1.0,
            flip_h: false,
            flip_v: false,
            tint: Color::WHITE,
            centered: false,
            offset: Vec2::ZERO,
            flash: SpriteFx::NONE.flash,
            outline: SpriteFx::NONE.outline,
            blend: BlendMode::Alpha,
            material: String::new(),
            material_params: MaterialParams::default(),
            z: 0.0,
            visible: true,
            frames: None,
            attached_path: String::new(),
            texture_handle: None,
            clip: String::new(),
            frame: 0,
            frame_time: 0.0,
            playing: false,
            finished: false,
            material_slot: MaterialSlot::default(),
        }
    }
}

impl AnimatedSprite {
    /// A stopped sprite on `frames`, on its first clip.
    pub fn new(frames: Arc<SpriteFrames>) -> Self {
        Self::default().with_frames(frames)
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    pub fn with_frames(mut self, frames: Arc<SpriteFrames>) -> Self {
        self.frames = Some(frames);
        self
    }

    /// Builder: start `clip` playing (autoplay).
    pub fn playing(mut self, clip: &str) -> Self {
        self.play(clip);
        self
    }

    // --- Frames ---

    pub fn set_frames(&mut self, frames: Arc<SpriteFrames>) {
        self.frames = Some(frames);
        self.attached_path.clear();
    }

    /// The set named by `frames_path`, loaded.
    pub(crate) fn attach_frames(&mut self, frames: Arc<SpriteFrames>) {
        self.frames = Some(frames);
        self.attached_path = self.frames_path.clone();
    }

    /// `frames` was changed while the game runs: the set shown is not the
    /// one named any more. The next `process` loads it.
    fn is_stale(&self) -> bool {
        !self.attached_path.is_empty() && self.attached_path != self.frames_path
    }

    pub fn frames(&self) -> Option<&SpriteFrames> {
        self.frames.as_deref()
    }

    /// The clip being shown: the one named `clip`, or the set's first
    /// clip when `clip` is empty. `None` without a set or for a name the
    /// set lacks.
    pub fn current_clip(&self) -> Option<&SpriteClip> {
        let set = self.frames.as_deref()?;
        if self.clip.is_empty() {
            set.clips.first()
        } else {
            set.clip(&self.clip)
        }
    }

    // --- Playback ---

    /// Play `clip`. Another clip, or this one after it finished, starts
    /// from its first frame; this one paused resumes; this one playing
    /// goes on undisturbed. `false` (and no change) when the set is
    /// loaded and has no such clip; before the set is loaded any name is
    /// taken.
    pub fn play(&mut self, clip: &str) -> bool {
        if let Some(set) = self.frames.as_deref()
            && !self.is_stale()
            && set.clip(clip).is_none()
        {
            return false;
        }
        if self.clip != clip || self.finished {
            self.clip = clip.into();
            self.frame = 0;
            self.frame_time = 0.0;
        }
        self.playing = true;
        self.finished = false;
        true
    }

    /// The current clip again from its first frame, playing.
    pub fn restart(&mut self) {
        self.frame = 0;
        self.frame_time = 0.0;
        self.playing = true;
        self.finished = false;
    }

    /// Stop and go back to the first frame.
    pub fn stop(&mut self) {
        self.playing = false;
        self.finished = false;
        self.frame = 0;
        self.frame_time = 0.0;
    }

    /// Stop on the current frame; `play` resumes.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// The clip's name as set (empty: the set's first clip).
    pub fn clip(&self) -> &str {
        &self.clip
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// `true` once a clip that does not loop has run out, until the next
    /// `play`, `restart`, `stop` or `set_frame`. The pollable form of
    /// [`AnimationFinished`].
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// The position in the clip (0-based), not the sheet frame.
    pub fn frame(&self) -> usize {
        self.frame
    }

    /// Show the clip's `frame` (kept within the clip when drawn).
    pub fn set_frame(&mut self, frame: usize) {
        self.frame = frame;
        self.frame_time = 0.0;
        self.finished = false;
    }

    /// The sheet frame on screen.
    pub fn sheet_frame(&self) -> Option<u32> {
        let clip = self.current_clip()?;
        let last = clip.frames.len().checked_sub(1)?;
        Some(clip.frames[self.frame.min(last)])
    }

    /// Advance by `dt × speed_scale` seconds. Returns `true` on the call
    /// that finishes a clip that does not loop (it then stops on its last
    /// frame). Nothing moves without a set, a known clip, or while
    /// stopped. `process` calls this and emits [`AnimationFinished`].
    pub fn advance(&mut self, dt: f32) -> bool {
        if !self.playing || self.finished {
            return false;
        }
        let step = dt * self.speed_scale;
        if step.is_nan() || step <= 0.0 {
            return false;
        }
        let Some(clip) = self.current_clip() else {
            return false;
        };
        let (len, looping, duration) = (clip.frames.len(), clip.looping, clip.frame_duration());
        if len == 0 || duration.is_nan() || duration <= 0.0 {
            return false;
        }
        self.frame_time += step;
        if self.frame_time < duration {
            return false;
        }
        let steps = (self.frame_time / duration).floor();
        self.frame_time -= steps * duration;
        let steps = steps as usize; // saturates for absurd dt
        if looping {
            self.frame = (self.frame % len + steps % len) % len;
            false
        } else if self.frame.saturating_add(steps) >= len {
            self.frame = len - 1;
            self.frame_time = 0.0;
            self.playing = false;
            self.finished = true;
            true
        } else {
            self.frame += steps;
            false
        }
    }

    /// The drawn rectangle in the parent's space: top-left `position`,
    /// `frame_size × scale` (`None` without a set). Exact while the
    /// sprite is not rotated; its own space is [`Self::local_rect`].
    pub fn rect(&self) -> Option<Rect> {
        let size = self.frames.as_deref()?.frame_size * self.transform.scale;
        let p = self.transform.position;
        Some(Rect::new(p.x, p.y, size.x, size.y))
    }

    /// The drawn rectangle in the sprite's own space: `(0, 0)` to
    /// `frame_size` (`None` without a set).
    pub fn local_rect(&self) -> Option<Rect> {
        let size = self.frames.as_deref()?.frame_size;
        let mut corner = self.offset;
        if self.centered {
            corner -= size / 2.0;
        }
        Some(Rect::new(corner.x, corner.y, size.x, size.y))
    }
}

impl Object for AnimatedSprite {
    fn class_name() -> &'static str {
        "AnimatedSprite"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

const PROPERTIES: &[&str] = &[
    "position",
    "rotation",
    "scale",
    "frames",
    "clip",
    "frame",
    "playing",
    "speed_scale",
    "flip_h",
    "flip_v",
    "tint",
    "centered",
    "offset",
    "flash",
    "outline",
    "blend",
    "material",
    "material_params",
    "visible",
    "z",
];

impl NodeName for AnimatedSprite {
    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn property_list(&self) -> &'static [&'static str] {
        PROPERTIES
    }

    fn get_property(&self, key: &str) -> Option<Variant> {
        Some(match key {
            "position" => Variant::Vec2(self.transform.position),
            "rotation" => self.transform.rotation.to_variant(),
            "scale" => Variant::Vec2(self.transform.scale),
            "frames" => Variant::String(self.frames_path.clone()),
            "clip" => Variant::String(self.clip.clone()),
            "frame" => Variant::Int(self.frame as i64),
            "playing" => Variant::Bool(self.playing),
            "speed_scale" => Variant::Float(f64::from(self.speed_scale)),
            "flip_h" => Variant::Bool(self.flip_h),
            "flip_v" => Variant::Bool(self.flip_v),
            "tint" => Variant::Color(self.tint),
            "centered" => Variant::Bool(self.centered),
            "offset" => Variant::Vec2(self.offset),
            "flash" => Variant::Color(self.flash),
            "outline" => Variant::Color(self.outline),
            "blend" => self.blend.to_variant(),
            "material" => Variant::String(self.material.clone()),
            "material_params" => self.material_params.to_variant(),
            "visible" => Variant::Bool(self.visible),
            "z" => Variant::Float(f64::from(self.z)),
            _ => return None,
        })
    }

    /// `clip` here only names the clip (a new name starts at frame 0);
    /// it does not start it: `playing` does. Any order loads the same.
    fn set_property(&mut self, key: &str, value: &Variant) -> bool {
        match (key, value) {
            ("position", Variant::Vec2(v)) => self.transform.position = *v,
            ("rotation", v) if v.as_f64().is_some() => {
                self.transform.rotation = v.as_f64().unwrap_or_default() as f32
            }
            ("scale", Variant::Vec2(v)) => self.transform.scale = *v,
            ("frames", Variant::String(s)) => self.frames_path = s.clone(),
            ("clip", Variant::String(s)) => {
                if self.clip != *s {
                    self.clip = s.clone();
                    self.frame = 0;
                    self.frame_time = 0.0;
                    self.finished = false;
                }
            }
            ("frame", Variant::Int(i)) if *i >= 0 => self.set_frame(*i as usize),
            ("playing", Variant::Bool(b)) => {
                self.playing = *b;
                self.finished = false;
            }
            ("speed_scale", Variant::Float(f)) => self.speed_scale = *f as f32,
            ("speed_scale", Variant::Int(i)) => self.speed_scale = *i as f32,
            ("flip_h", Variant::Bool(b)) => self.flip_h = *b,
            ("flip_v", Variant::Bool(b)) => self.flip_v = *b,
            ("tint", Variant::Color(c)) => self.tint = *c,
            ("centered", Variant::Bool(b)) => self.centered = *b,
            ("offset", Variant::Vec2(v)) => self.offset = *v,
            ("flash", Variant::Color(c)) => self.flash = *c,
            ("outline", Variant::Color(c)) => self.outline = *c,
            ("blend", v) => match BlendMode::from_variant(v) {
                Some(blend) => self.blend = blend,
                None => return false,
            },
            ("visible", Variant::Bool(b)) => self.visible = *b,
            ("material", Variant::String(s)) => self.material = s.clone(),
            ("material_params", v) => match MaterialParams::from_variant(v) {
                Some(p) => self.material_params = p,
                None => return false,
            },
            ("z", Variant::Float(f)) => self.z = *f as f32,
            ("z", Variant::Int(i)) => self.z = *i as f32,
            _ => return false,
        }
        true
    }

    fn property_hint(&self, key: &str) -> PropertyHint {
        match key {
            "blend" => PropertyHint::Enum(&BlendMode::NAMES),
            _ => PropertyHint::None,
        }
    }

    fn property_doc(&self, key: &str) -> &'static str {
        match key {
            "frames" => "The sprite frames file (.esprites) with its clips.",
            "clip" => "The clip it shows, by name. A new clip starts at its first frame.",
            "frame" => "The frame of the clip it shows, from 0.",
            "playing" => "On: the clip plays. In a scene, it starts as soon as it loads.",
            "speed_scale" => "How fast the clip plays: 1 is its own speed, 2 twice as fast.",
            "flip_h" => "Mirrors the frame left to right.",
            "flip_v" => "Mirrors the frame top to bottom.",
            "tint" => "Tints the frame: white keeps its colours, and its alpha fades it.",
            "centered" => {
                "On: the frame is centred on the node, so it turns about its middle. \
                 Off: its top-left corner is there."
            }
            "offset" => "Moves the frame from the node's place, in pixels.",
            "flash" => {
                "Paints the frame in this colour, for a hit. Its alpha is how much: 0 is none."
            }
            "outline" => "Draws a one-pixel line of this colour around the frame. Clear: none.",
            _ => crate::common_property_doc(key),
        }
    }

    fn transform(&self) -> Option<&Transform2D> {
        Some(&self.transform)
    }

    fn transform_mut(&mut self) -> Option<&mut Transform2D> {
        Some(&mut self.transform)
    }
}

impl Node for AnimatedSprite {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn material(&self) -> Option<MaterialRef<'_>> {
        Some(MaterialRef {
            name: &self.material,
            params: &self.material_params,
            slot: &self.material_slot,
            shading: Shading::Own,
        })
    }

    fn material_params_mut(&mut self) -> Option<&mut MaterialParams> {
        Some(&mut self.material_params)
    }

    fn blend(&self) -> BlendMode {
        self.blend
    }

    fn local_bounds(&self) -> Option<Rect> {
        self.local_rect()
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    /// Load the set's sheet through the loop's `AssetServer` if it names
    /// one that is not loaded (ADR-069).
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        let Some(set) = &self.frames else { return };
        if set.texture_id.is_some() || set.texture.is_empty() {
            return;
        }
        let path = set.texture.clone();
        if let Some(handle) = crate::library::load_texture(ctx, &self.name, &path, set.filter) {
            let id = handle.get().id;
            Arc::make_mut(self.frames.as_mut().expect("checked above")).texture_id = Some(id);
            self.texture_handle = Some(handle);
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        if self.is_stale() {
            let path = self.frames_path.clone();
            self.attached_path = path.clone(); // one try, also when it fails
            if path.is_empty() {
                self.frames = None;
            } else if let Some(assets) = ctx.assets() {
                match assets.load::<SpriteFrames>(&path) {
                    Ok(set) => {
                        self.attach_frames(Arc::new(set.get().clone()));
                        self.ready(ctx);
                    }
                    Err(e) => ember_core::log_warn!("⚠️  {}: {path}: {e}", self.name),
                }
            }
        }
        if self.advance(dt) {
            ctx.emit(AnimationFinished {
                node: ctx.current_id(),
                clip: self
                    .current_clip()
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
            });
        }
    }

    /// The current frame: `draw_sprite` with the frame's sheet region
    /// (mirrored for `flip_h` / `flip_v`: a negative width / height)
    /// when the set has a texture, else `draw_rect` in the clip's colour
    /// times `tint`. Nothing without a set or a known clip.
    fn draw(&self, ctx: &mut DrawContext) {
        let (Some(set), Some(frame), Some(dst)) =
            (self.frames(), self.sheet_frame(), self.local_rect())
        else {
            return;
        };
        match set.texture_id {
            Some(tex) => {
                let mut src = set.region(frame);
                if self.flip_h {
                    src.x += src.w;
                    src.w = -src.w;
                }
                if self.flip_v {
                    src.y += src.h;
                    src.h = -src.h;
                }
                let fx = SpriteFx {
                    flash: self.flash,
                    outline: self.outline,
                };
                let material = self.material();
                crate::library::draw_sprite(ctx, tex, dst, src, self.tint, fx, material);
            }
            None => {
                let c = self.current_clip().map_or(Color::WHITE, |c| c.color);
                let t = self.tint;
                let fill = Color::new(c.r * t.r, c.g * t.g, c.b * t.b, c.a * t.a);
                ctx.render().draw_rect(dst, fill);
            }
        }
    }
}
