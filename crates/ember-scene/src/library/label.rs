//! `Label2D`: text in the world (ADR-069).

use super::canvas::canvas_item;
use crate::material::{MaterialParams, MaterialRef, MaterialSlot, Shading};
use crate::{DrawContext, Node, NodeContext};
use ember_assets::{Font, Handle};
use ember_core::math::{Rect, Transform2D};
use ember_core::{Color, Variant, VariantValue};
use ember_macros::Node;
use ember_servers::{FontId, TextMetrics};
use glam::Vec2;

/// Where a [`Label2D`]'s text sits against its origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const NAMES: [&'static str; 3] = ["Left", "Center", "Right"];
}

impl VariantValue for TextAlign {
    fn to_variant(&self) -> Variant {
        Variant::String(Self::NAMES[*self as usize].into())
    }

    fn from_variant(v: &Variant) -> Option<Self> {
        match v.as_str()? {
            "Left" => Some(Self::Left),
            "Center" => Some(Self::Center),
            "Right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Text drawn in the world, through its `transform` (it moves, turns
/// and scales with its parent; for screen-space text use the UI's
/// `Label`). The origin is the top of the first line: its left end,
/// middle or right end by `align`, and every line lines up the same way.
/// Labels at the same height share a baseline, whatever their letters.
/// A line break (`\n`) starts a new line; a `wrap_width` also breaks
/// lines at spaces (v0.4.2).
///
/// `font` is an asset path (`.ttf` / `.otf`) loaded in `ready` through
/// the loop's `AssetServer`; empty uses the renderer's default font.
/// A `material` draws it through a shader (v0.4 L2).
#[derive(Node, Debug, Clone)]
#[class_name = "Label2D"]
pub struct Label2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    /// The text it draws. A line break starts a new line.
    #[export]
    pub text: String,
    /// Lines wider than this break at a space, in pixels. 0: lines break
    /// only where the text has a line break.
    #[export]
    pub wrap_width: f32,
    /// How far apart lines are, times the font size.
    #[export]
    pub line_spacing: f32,
    /// The font file it uses (.ttf or .otf, from the project). Empty: the
    /// default font.
    #[export]
    pub font: String,
    /// How tall the letters are, in pixels.
    #[export]
    pub font_size: f32,
    /// Where the text sits against the node's place: Left starts there, Center
    /// is centred on it, Right ends there.
    #[export(enum = "Left,Center,Right")]
    pub align: TextAlign,
    /// The colour of the text.
    #[export]
    pub color: Color,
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
    font_id: Option<FontId>,
    font_handle: Option<Handle<Font>>,
    /// The `font` path `font_id` came from (empty after `set_font`).
    loaded_path: String,
    material_slot: MaterialSlot,
}

impl Default for Label2D {
    fn default() -> Self {
        Self {
            name: "Label2D".into(),
            transform: Transform2D::IDENTITY,
            text: String::new(),
            wrap_width: 0.0,
            line_spacing: 1.25,
            font: String::new(),
            font_size: 16.0,
            align: TextAlign::Left,
            color: Color::WHITE,
            material: String::new(),
            material_params: MaterialParams::default(),
            visible: true,
            z: 0.0,
            font_id: None,
            font_handle: None,
            loaded_path: String::new(),
            material_slot: MaterialSlot::default(),
        }
    }
}

impl Label2D {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    pub fn aligned(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Use a loaded font (a game without an `AssetServer`).
    pub fn set_font(&mut self, font: Option<FontId>) {
        self.font_id = font;
    }

    pub fn font_id(&self) -> Option<FontId> {
        self.font_id
    }

    /// Lines wider than `width` break at spaces.
    pub fn wrapped(mut self, width: f32) -> Self {
        self.wrap_width = width;
        self
    }

    /// The lines it draws: the text's lines, each broken at spaces where
    /// it is wider than `wrap_width` by `width` (a word wider than that
    /// keeps a line of its own).
    pub fn lines(&self, width: impl Fn(&str) -> f32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in self.text.split('\n') {
            let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
            if self.wrap_width <= 0.0 {
                lines.push(paragraph.to_string());
                continue;
            }
            let mut line = String::new();
            for word in paragraph.split(' ').filter(|w| !w.is_empty()) {
                if line.is_empty() {
                    line.push_str(word);
                    continue;
                }
                let longer = format!("{line} {word}");
                if width(&longer) > self.wrap_width {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// From one line's top to the next's.
    pub fn line_step(&self) -> f32 {
        self.font_size * self.line_spacing.max(0.0)
    }

    /// One line's box in the label's own space, from `metrics`.
    pub fn local_rect(&self, metrics: TextMetrics) -> Rect {
        let x = match self.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -metrics.width / 2.0,
            TextAlign::Right => -metrics.width,
        };
        Rect::new(x, 0.0, metrics.width, metrics.height)
    }
}

impl Node for Label2D {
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

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
    }

    /// A `font` a script set loads before the frame is drawn.
    fn catch_up(&mut self, ctx: &mut NodeContext) {
        self.ready(ctx);
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn ready(&mut self, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        // Run again after `font` changed (the editor asks): load the new
        // path, or drop what the old one loaded. A font the game set
        // itself stays.
        let set_by_game = self.font_id.is_some() && self.loaded_path.is_empty();
        if set_by_game || self.font == self.loaded_path {
            return;
        }
        let path = self.font.clone();
        self.loaded_path = path.clone();
        self.font_id = None;
        self.font_handle = None;
        if path.is_empty() {
            return;
        }
        if let Some(handle) = super::load_font(ctx, &self.name, &path) {
            self.font_id = Some(handle.get().id);
            self.font_handle = Some(handle);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        if self.text.is_empty() {
            return;
        }
        let r = ctx.render();
        let (font, size) = (self.font_id, self.font_size);
        let lines = self.lines(|s| r.measure_line(font, s, size).width);
        for (i, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let metrics = r.measure_line(font, line, size);
            let rect = self.local_rect(metrics);
            // `draw_text` takes the baseline, `offset_y` below the top.
            let top = i as f32 * self.line_step();
            let baseline = Vec2::new(rect.x, top + metrics.offset_y);
            match font {
                Some(font) => r.draw_text_with_font(font, line, baseline, size, self.color),
                None => r.draw_text(line, baseline, size, self.color),
            }
        }
    }
}

canvas_item!(Label2D, color);
