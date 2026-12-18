//! `Keycap`: a key or a button's name drawn as a key (v0.4 D7.7): a
//! small rounded face with a thicker bottom edge, for shortcut lists
//! and an input map's bindings.
//!
//! ```text
//!   ╭───────╮      ╭──────────╮      ╭─────────────────────────╮
//!   │ ⌘ B   │      │ Space  × │      │ ● Press a key…           │
//!   ╰━━━━━━━╯      ╰━━━━━━━━━━╯      ╰━━━━━━━━━━━━━━━━━━━━━━━━━╯
//!    plain          closable           with a dot, recoloured
//! ```
//!
//! A [closable](Keycap::closable) keycap draws a small × at its right;
//! a click on it emits [`KeycapClosed`] (removing the binding is the
//! owner's job). Colours come from `Theme::keycap_bg` and
//! `Theme::keycap_border` unless set on the keycap.

use crate::{Control, ControlBase, Measure, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::MouseButton;
use ember_scene::NodeId;
use glam::Vec2;

/// Room left and right of the text.
const PAD_X: f32 = 8.0;
/// The keycap's height in the default size.
pub const KEYCAP_H: f32 = 24.0;
/// The × of a closable keycap: its side, and the room before it.
const CLOSE: f32 = 9.0;
const CLOSE_GAP: f32 = 6.0;
/// The dot's side, and the room after it.
const DOT: f32 = 6.0;
const DOT_GAP: f32 = 6.0;

/// The × of a closable keycap was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeycapClosed {
    pub keycap: NodeId,
}

/// See the [module docs](self).
pub struct Keycap {
    name: String,
    base: ControlBase,
    pub text: String,
    /// `None` = `Theme::font_size_small`.
    pub size: Option<f32>,
    /// Draw an × that emits [`KeycapClosed`] when clicked.
    pub closable: bool,
    /// A dot before the text, in this colour (listening for a press).
    pub dot: Option<Color>,
    /// The face, edge and text colours instead of the theme's.
    pub fill: Option<Color>,
    pub border: Option<Color>,
    pub text_color: Option<Color>,
}

impl Keycap {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            name: "Keycap".into(),
            base: ControlBase::new(),
            text: text.into(),
            size: None,
            closable: false,
            dot: None,
            fill: None,
            border: None,
            text_color: None,
        }
    }

    pub fn with_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    pub fn closable(mut self) -> Self {
        self.closable = true;
        self
    }

    pub fn with_dot(mut self, color: Color) -> Self {
        self.dot = Some(color);
        self
    }

    /// Face, edge and text in these colours.
    pub fn with_colors(mut self, fill: Color, border: Color, text: Color) -> Self {
        self.fill = Some(fill);
        self.border = Some(border);
        self.text_color = Some(text);
        self
    }

    /// Where the × is drawn (and clicked), when closable.
    pub fn close_rect(&self) -> Option<Rect> {
        if !self.closable {
            return None;
        }
        let r = self.rect();
        // A little larger than the drawn ×, to be easy to hit.
        let hit = CLOSE + 6.0;
        Some(Rect::new(
            r.x + r.w - PAD_X - CLOSE - 3.0,
            r.y + (r.h - hit) / 2.0,
            hit,
            hit,
        ))
    }
}

impl Default for Keycap {
    fn default() -> Self {
        Self::new("")
    }
}

crate::widgets::ui_object!(Keycap, "Keycap");

impl Control for Keycap {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, m: &Measure) -> Vec2 {
        let size = self.size.unwrap_or(m.theme().font_size_small);
        let text = m.text(&self.text, size);
        let mut w = text.x + 2.0 * PAD_X;
        if self.closable {
            w += CLOSE_GAP + CLOSE;
        }
        if self.dot.is_some() {
            w += DOT + DOT_GAP;
        }
        Vec2::new(w, KEYCAP_H.max(text.y + 6.0)).max(self.min_size())
    }

    fn wants_mouse(&self) -> bool {
        self.closable
    }

    fn on_mouse_up(&mut self, button: MouseButton, pos: Vec2) {
        if button == MouseButton::Left
            && self.base.pressed
            && self.close_rect().is_some_and(|r| r.contains(pos))
        {
            self.base.emit(|keycap| KeycapClosed { keycap });
        }
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let theme = ui.theme().clone();
        let r = self.rect();
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let radius = theme.corner_radius;
        let border = self.border.unwrap_or(theme.keycap_border);
        let fill = self.fill.unwrap_or(theme.keycap_bg);
        // The edge, then the face 1 px in at the top and sides and 2 px
        // at the bottom: a key seen a little from above.
        ui.draw_background_rounded(r, radius, border);
        let face = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 3.0);
        ui.draw_background_rounded(face, (radius - 1.0).max(0.0), fill);
        let size = self.size.unwrap_or(theme.font_size_small);
        let color = self.text_color.unwrap_or(theme.text);
        let mut x = r.x + PAD_X;
        let mid = r.y + (r.h - 1.0) / 2.0;
        if let Some(dot) = self.dot {
            let d = Rect::new(x, mid - DOT / 2.0, DOT, DOT);
            ui.draw_background_rounded(d, DOT / 2.0, dot);
            x += DOT + DOT_GAP;
        }
        let m = ui.render().measure_line(None, &self.text, size);
        ui.draw_text(
            &self.text,
            Vec2::new(x, mid - m.height / 2.0 + m.offset_y),
            size,
            color,
        );
        if self.closable {
            let alpha = if ui.is_hovered() { 1.0 } else { 0.55 };
            let mut c = theme.text_dim;
            c.a *= alpha;
            let cx = r.x + r.w - PAD_X - CLOSE / 2.0;
            let half = CLOSE / 2.0 - 1.0;
            let render = ui.render();
            for sign in [1.0, -1.0] {
                render.draw_line(
                    Vec2::new(cx - half, mid - sign * half),
                    Vec2::new(cx + half, mid + sign * half),
                    1.5,
                    c,
                );
            }
        }
    }
}

crate::control_node!(Keycap);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_closable_keycap_takes_the_pointer_and_has_an_x() {
        let mut k = Keycap::new("Space");
        assert!(!k.wants_mouse());
        assert_eq!(k.close_rect(), None);
        k.closable = true;
        k.set_rect(Rect::new(0.0, 0.0, 80.0, 24.0));
        let x = k.close_rect().unwrap();
        assert!(x.x > 50.0 && x.x + x.w <= 80.0, "{x:?}");
        k.base_mut().pressed = true;
        k.on_mouse_up(MouseButton::Left, Vec2::new(10.0, 12.0));
        assert_eq!(k.base().queued_signals(), 0, "the face is not the ×");
        k.on_mouse_up(MouseButton::Left, Vec2::new(x.x + 4.0, 12.0));
        assert_eq!(k.base().queued_signals(), 1);
    }
}
