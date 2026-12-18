//! `Splitter`: the edge between two areas, dragged to resize one of them
//! (a tool's side panel, a bottom panel).
//!
//! ```text
//!   panel │ rest          the control is the grab area, `GRAB` wide,
//!         ┃ ← grip        centred on the edge; it draws a 1 px line
//!         │               and a short grip mark at its middle
//! ```
//!
//! The splitter owns a size (the area's width or height) between a
//! minimum and a maximum. Dragging it moves that size with the pointer;
//! a double click puts the default back. Each change emits
//! [`SplitterMoved`]: the owner reads the size and lays its areas out
//! again (the splitter does not move other controls). While the pointer
//! is on it, or dragging from it, it asks for the resize pointer
//! ([`Control::cursor`]).

use crate::{Control, ControlBase, UiDrawContext};
use ember_core::Color;
use ember_core::CursorIcon;
use ember_core::math::Rect;
use ember_input::MouseButton;
use ember_scene::NodeId;
use glam::Vec2;

/// The grab area's thickness across the edge, in pixels.
pub const SPLITTER_GRAB: f32 = 6.0;
/// The grip mark's length along the edge, and its thickness.
pub const GRIP_LENGTH: f32 = 24.0;
pub const GRIP_THICKNESS: f32 = 3.0;

/// Which edge of the resized area the splitter sits on. Dragging away
/// from the area grows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitterEdge {
    /// The area's right edge (a left side panel): dragging right grows it.
    Right,
    /// The area's left edge (a right side panel): dragging left grows it.
    Left,
    /// The area's top edge (a bottom panel): dragging up grows it.
    Top,
    /// The area's bottom edge (a top panel): dragging down grows it.
    Bottom,
}

impl SplitterEdge {
    /// The edge runs top to bottom: the pointer resizes sideways.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// How a pointer move of `delta` changes the size.
    fn grow(self, delta: Vec2) -> f32 {
        match self {
            Self::Right => delta.x,
            Self::Left => -delta.x,
            Self::Top => -delta.y,
            Self::Bottom => delta.y,
        }
    }
}

/// A splitter's size changed: by a drag (each frame it moved) or a
/// double click (back to the default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitterMoved {
    pub splitter: NodeId,
    pub size: f32,
}

/// See the [module docs](self).
pub struct Splitter {
    name: String,
    base: ControlBase,
    pub edge: SplitterEdge,
    size: f32,
    /// What a double click puts back.
    pub default_size: f32,
    pub min: f32,
    pub max: f32,
    /// The line's colour; `None` = `Theme::panel_border`.
    pub line: Option<Color>,
    /// While dragging: the pointer and the size when it went down.
    drag: Option<(Vec2, f32)>,
}

impl Splitter {
    /// A splitter on `edge` of an area `size` big, `default_size` after
    /// a double click, kept between `min` and `max`.
    pub fn new(edge: SplitterEdge, size: f32, default_size: f32, min: f32, max: f32) -> Self {
        let mut s = Self {
            name: "Splitter".into(),
            base: ControlBase::new(),
            edge,
            size: 0.0,
            default_size,
            min,
            max,
            line: None,
            drag: None,
        };
        s.size = s.clamp(size);
        s
    }

    /// The line drawn in `color` instead of the theme's border.
    pub fn with_line(mut self, color: Color) -> Self {
        self.line = Some(color);
        self
    }

    /// The size it holds now.
    pub fn size(&self) -> f32 {
        self.size
    }

    /// Being dragged.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Set the size from outside (clamped), without a signal: the owner
    /// telling it the size it laid out. Ignored while dragging, so the
    /// drag keeps its own.
    pub fn set_size(&mut self, size: f32) {
        if self.drag.is_none() {
            self.size = self.clamp(size);
        }
    }

    /// New limits (the window changed); the size is clamped to them.
    pub fn set_limits(&mut self, min: f32, max: f32) {
        self.min = min;
        self.max = max;
        self.size = self.clamp(self.size);
    }

    /// `size` between `min` and `max` (`min` wins if they cross); a
    /// size that is not a number keeps the current one.
    pub fn clamp(&self, size: f32) -> f32 {
        if !size.is_finite() {
            return self.size;
        }
        size.min(self.max).max(self.min)
    }

    fn change(&mut self, size: f32) {
        let size = self.clamp(size);
        if size != self.size {
            self.size = size;
            self.base
                .emit(move |splitter| SplitterMoved { splitter, size });
        }
    }

    /// The 1 px line along the edge, in the middle of the grab area.
    pub fn line_rect(&self) -> Rect {
        let r = self.rect();
        if self.edge.is_vertical() {
            Rect::new((r.x + r.w / 2.0).floor(), r.y, 1.0, r.h)
        } else {
            Rect::new(r.x, (r.y + r.h / 2.0).floor(), r.w, 1.0)
        }
    }

    /// The grip mark at the middle of the line.
    pub fn grip_rect(&self) -> Rect {
        let r = self.rect();
        let c = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        if self.edge.is_vertical() {
            let len = GRIP_LENGTH.min(r.h);
            Rect::new(
                c.x - GRIP_THICKNESS / 2.0,
                c.y - len / 2.0,
                GRIP_THICKNESS,
                len,
            )
        } else {
            let len = GRIP_LENGTH.min(r.w);
            Rect::new(
                c.x - len / 2.0,
                c.y - GRIP_THICKNESS / 2.0,
                len,
                GRIP_THICKNESS,
            )
        }
    }
}

impl Default for Splitter {
    fn default() -> Self {
        Self::new(SplitterEdge::Right, 200.0, 200.0, 0.0, f32::MAX)
    }
}

crate::widgets::ui_object!(Splitter, "Splitter");

impl Control for Splitter {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button == MouseButton::Left {
            self.drag = Some((pos, self.size));
        }
    }

    fn on_mouse_drag(&mut self, pos: Vec2) {
        if let Some((from, size)) = self.drag {
            self.change(size + self.edge.grow(pos - from));
        }
    }

    fn on_mouse_up(&mut self, button: MouseButton, _pos: Vec2) {
        if button == MouseButton::Left {
            self.drag = None;
        }
    }

    fn on_double_click(&mut self, _pos: Vec2) {
        self.drag = None;
        self.change(self.default_size);
    }

    fn cursor(&self) -> CursorIcon {
        if self.edge.is_vertical() {
            CursorIcon::ResizeEw
        } else {
            CursorIcon::ResizeNs
        }
    }

    /// The line in the border colour; the grip dim, lit by the pointer,
    /// in the accent while dragging.
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let theme = ui.theme();
        let border = self.line.unwrap_or(theme.panel_border);
        let (line, grip) = if self.drag.is_some() {
            (theme.accent, theme.accent)
        } else if ui.is_hovered() {
            (border, theme.text_dim)
        } else {
            (border, theme.scrollbar)
        };
        let radius = GRIP_THICKNESS / 2.0;
        ui.draw_background(self.line_rect(), line);
        ui.draw_background_rounded(self.grip_rect(), radius, grip);
    }
}

crate::control_node!(Splitter);
