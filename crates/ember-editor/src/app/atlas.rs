//! The texture view the file editors share (v0.3 F1, F2): an atlas
//! image fitted into its rectangle, cut into cells (sprite frames, tile
//! cells), each cell outlined with a label, some marked. A click on a
//! cell emits [`CellPicked`].

use super::style;
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::MouseButton;
use ember_scene::NodeId;
use ember_servers::TextureId;
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::Mutex;

/// `Object` + `NodeName` for the editor's own controls (as
/// `ember-ui`'s built-in ones write them).
macro_rules! editor_control {
    ($t:ty, $class:literal) => {
        impl ember_core::Object for $t {
            fn class_name() -> &'static str {
                $class
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }

        impl ember_scene::NodeName for $t {
            fn name(&self) -> &str {
                &self.name
            }
            fn set_name(&mut self, name: String) {
                self.name = name;
            }
        }
    };
}

pub(crate) use editor_control;

/// A cell of an [`AtlasView`] was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPicked {
    pub view: NodeId,
    pub cell: usize,
}

/// Where an image sits on screen: its top-left and pixels per texel.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fit {
    pub origin: Vec2,
    pub scale: f32,
}

/// Fit `size` into `rect`, centred: whole-number zoom when it fits.
pub fn fit(rect: Rect, size: Vec2, pad: f32) -> Fit {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Fit::default();
    }
    let room = Vec2::new((rect.w - 2.0 * pad).max(1.0), (rect.h - 2.0 * pad).max(1.0));
    let s = (room.x / size.x).min(room.y / size.y);
    let scale = if s >= 1.0 { s.floor() } else { s };
    let drawn = size * scale;
    Fit {
        origin: Vec2::new(
            (rect.x + (rect.w - drawn.x) / 2.0).round(),
            (rect.y + (rect.h - drawn.y) / 2.0).round(),
        ),
        scale,
    }
}

/// An atlas texture cut into cells.
pub struct AtlasView {
    name: String,
    base: ControlBase,
    /// The texture and its size in pixels.
    pub texture: Option<(TextureId, Vec2)>,
    /// The cells, in texture pixels.
    pub cells: Vec<Rect>,
    /// Each cell's label, top-left (frame number, tile symbol).
    pub labels: Vec<String>,
    /// Marked cells and the text at their foot (`#1`, `edge 6`).
    pub marks: Vec<(usize, String)>,
    /// Said when there is no texture.
    pub empty: String,
    fit: Mutex<Fit>,
}

impl AtlasView {
    pub fn new() -> Self {
        Self {
            name: "AtlasView".into(),
            base: ControlBase::new(),
            texture: None,
            cells: Vec::new(),
            labels: Vec::new(),
            marks: Vec::new(),
            empty: "No texture: type its path in Texture".into(),
            fit: Mutex::new(Fit::default()),
        }
    }

    fn placed(&self) -> Fit {
        *self.fit.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The cell under `pos` (screen pixels), if any.
    pub fn cell_at(&self, pos: Vec2) -> Option<usize> {
        let f = self.placed();
        if f.scale <= 0.0 {
            return None;
        }
        let p = (pos - f.origin) / f.scale;
        self.cells.iter().position(|r| r.contains(p))
    }

    /// Cell `i`'s rectangle on screen (tests click it).
    pub fn cell_rect(&self, i: usize) -> Rect {
        let f = self.placed();
        let r = self.cells.get(i).copied().unwrap_or_default();
        Rect::new(
            f.origin.x + r.x * f.scale,
            f.origin.y + r.y * f.scale,
            r.w * f.scale,
            r.h * f.scale,
        )
    }
}

impl Default for AtlasView {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(AtlasView, "EditorAtlasView");

impl Control for AtlasView {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        if let Some(cell) = self.cell_at(pos) {
            self.base.emit(move |view| CellPicked { view, cell });
        }
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let theme = ui.theme().clone();
        ui.draw_background(rect, style::palette().scene_view);
        ui.draw_border(rect, 1.0, style::palette().line);
        let Some((texture, size)) = self.texture else {
            ui.draw_text(
                &self.empty,
                Vec2::new(rect.x + 12.0, rect.y + 24.0),
                theme.font_size,
                theme.text_dim,
            );
            return;
        };
        let f = fit(rect, size, 16.0);
        *self.fit.lock().unwrap_or_else(|e| e.into_inner()) = f;
        ui.push_clip(rect);
        let dst = Rect::new(f.origin.x, f.origin.y, size.x * f.scale, size.y * f.scale);
        ui.draw_background(dst, Color::new(0.2, 0.2, 0.22, 1.0));
        ui.render().draw_sprite(texture, dst, None, Color::WHITE);
        let small = theme.font_size_small;
        for i in 0..self.cells.len() {
            let r = self.cell_rect(i);
            let marks: Vec<&str> = self
                .marks
                .iter()
                .filter(|(c, _)| *c == i)
                .map(|(_, t)| t.as_str())
                .collect();
            if marks.is_empty() {
                ui.draw_border(r, 1.0, Color::new(1.0, 1.0, 1.0, 0.18));
            } else {
                ui.draw_background(
                    r,
                    Color::new(
                        style::palette().accent.r,
                        style::palette().accent.g,
                        style::palette().accent.b,
                        0.22,
                    ),
                );
                ui.draw_border(r, 2.0, style::palette().accent);
                ui.draw_text(
                    &marks.join(" "),
                    Vec2::new(r.x + 3.0, r.y + r.h - 4.0),
                    small,
                    style::palette().accent,
                );
            }
            if let Some(label) = self.labels.get(i).filter(|l| !l.is_empty())
                && r.w >= 18.0
            {
                ui.draw_text(
                    label,
                    Vec2::new(r.x + 3.0, r.y + small + 1.0),
                    small,
                    theme.text_dim,
                );
            }
        }
        ui.pop_clip();
    }
}

ember_ui::control_node!(AtlasView);
