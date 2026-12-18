//! `Label`: one line of text.

use crate::{Control, ControlBase, Measure, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use glam::Vec2;

/// Where content of a given size sits inside a rect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    TopLeft,
    Top,
    TopRight,
    /// Left edge, vertically centred (the usual label alignment).
    #[default]
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Alignment {
    /// Top-left corner of a `size` box aligned inside `rect`.
    pub fn place(self, rect: Rect, size: Vec2) -> Vec2 {
        let (fx, fy) = match self {
            Self::TopLeft => (0.0, 0.0),
            Self::Top => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::Left => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::Right => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::Bottom => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        };
        Vec2::new(
            rect.x + (rect.w - size.x) * fx,
            rect.y + (rect.h - size.y) * fy,
        )
    }
}

/// Text in the theme's font size and colour unless overridden.
pub struct Label {
    name: String,
    base: ControlBase,
    pub text: String,
    /// `None` = `Theme::font_size`.
    pub size: Option<f32>,
    /// `None` = `Theme::text`.
    pub color: Option<Color>,
    pub align: Alignment,
    /// Text wider than the label is cut short with "…", and the label
    /// does not ask for its text's width (only its minimum): a status
    /// line in a row that must not push its neighbours.
    pub ellipsis: bool,
    /// Which of the theme's fonts the text is in.
    pub font: crate::FontRole,
    /// A step of the theme's type scale: the size, font and colour
    /// unless `size`, `font` or `color` say otherwise. Read at each
    /// layout and draw, so it follows a theme change.
    pub role: Option<crate::TextRole>,
}

impl Label {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            name: "Label".into(),
            base: ControlBase::new(),
            text: text.into(),
            size: None,
            color: None,
            align: Alignment::Left,
            ellipsis: false,
            font: crate::FontRole::Body,
            role: None,
        }
    }

    /// Text in the theme's `role` ([`role`](Self::role)).
    pub fn with_role(mut self, role: crate::TextRole) -> Self {
        self.role = Some(role);
        self
    }

    /// The size, font and colour it is drawn in under `theme`.
    pub fn style(&self, theme: &crate::Theme) -> (f32, Option<ember_servers::FontId>, Color) {
        let (size, font, color) = match self.role {
            Some(role) => theme.text_style(role),
            None => (theme.font_size, crate::FontRole::Body, theme.text),
        };
        let font = if self.font == crate::FontRole::Body {
            font
        } else {
            self.font
        };
        (
            self.size.unwrap_or(size),
            theme.font(font),
            self.color.unwrap_or(color),
        )
    }

    /// Cut long text with "…" ([`ellipsis`](Self::ellipsis)).
    pub fn with_ellipsis(mut self) -> Self {
        self.ellipsis = true;
        self
    }

    /// `text` as drawn `width` wide: whole if it fits, else as many
    /// characters as fit followed by "…" (just "…", or nothing, when
    /// even that is too wide).
    pub fn fitted(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
        if measure(text) <= width {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let cut: String = chars[..mid]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_string()
                + "…";
            if measure(&cut) <= width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let cut = chars[..lo]
            .iter()
            .collect::<String>()
            .trim_end()
            .to_string()
            + "…";
        if measure(&cut) <= width {
            cut
        } else {
            String::new()
        }
    }

    pub fn with_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn with_align(mut self, align: Alignment) -> Self {
        self.align = align;
        self
    }

    /// Draw the text in the theme's font for `role`.
    pub fn with_font(mut self, role: crate::FontRole) -> Self {
        self.font = role;
        self
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }
}

impl Default for Label {
    fn default() -> Self {
        Self::new("")
    }
}

crate::widgets::ui_object!(Label, "Label", ["text", "size", "color", "align"]);

impl Label {
    fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
        use crate::props::*;
        Some(match key {
            "text" => ember_core::Variant::String(self.text.clone()),
            "size" => opt_float(self.size),
            "color" => opt_color(self.color),
            "align" => named(self.align, ALIGNMENTS),
            _ => return None,
        })
    }
    fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
        use crate::props::*;
        match key {
            "text" => put_string(&mut self.text, v),
            "size" => put_opt_float(&mut self.size, v),
            "color" => put_opt_color(&mut self.color, v),
            "align" => put_named(&mut self.align, v, ALIGNMENTS),
            _ => false,
        }
    }
    fn own_hint(&self, key: &str) -> ember_scene::PropertyHint {
        match key {
            "align" => ember_scene::PropertyHint::Enum(crate::props::ALIGN_NAMES),
            _ => ember_scene::PropertyHint::None,
        }
    }
}

impl Control for Label {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, m: &Measure) -> Vec2 {
        let (size, font, _) = self.style(m.theme());
        let text = m.text_in(&self.text, size, font);
        if self.ellipsis {
            return Vec2::new(0.0, text.y).max(self.min_size());
        }
        text.max(self.min_size())
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        if self.text.is_empty() {
            return;
        }
        let (size, font, color) = self.style(ui.theme());
        let mut metrics = ui.render().measure_line(font, &self.text, size);
        let shown = if self.ellipsis && metrics.width > self.rect().w {
            let r = ui.render();
            let cut = Self::fitted(&self.text, self.rect().w, |t| {
                r.measure_line(font, t, size).width
            });
            metrics = ui.render().measure_line(font, &cut, size);
            cut
        } else {
            self.text.clone()
        };
        if shown.is_empty() {
            return;
        }
        let top_left = self
            .align
            .place(self.rect(), Vec2::new(metrics.width, metrics.height));
        // `draw_text` takes the baseline; `offset_y` is its distance from
        // the top of the text box.
        let baseline = Vec2::new(top_left.x, top_left.y + metrics.offset_y);
        ui.draw_text_in(font, &shown, baseline, size, color);
    }
}

crate::control_node!(Label);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_with_an_ellipsis() {
        let w = |t: &str| t.chars().count() as f32 * 10.0;
        assert_eq!(Label::fitted("16.4 ms", 100.0, w), "16.4 ms");
        assert_eq!(Label::fitted("16.4 ms · 61 fps", 80.0, w), "16.4 ms…");
        assert_eq!(Label::fitted("16.4 ms · 61 fps", 60.0, w), "16.4…");
        assert_eq!(Label::fitted("abc", 10.0, w), "…");
        assert_eq!(Label::fitted("abc", 5.0, w), "");
    }

    #[test]
    fn a_role_takes_the_themes_style_unless_the_label_says_otherwise() {
        let t = crate::Theme::dark();
        let title = Label::new("Settings").with_role(crate::TextRole::Title);
        assert_eq!(
            title.style(&t),
            (t.font_size_large, t.font_strong, t.text_strong)
        );
        let own = Label::new("x")
            .with_role(crate::TextRole::Caption)
            .with_color(Color::RED);
        assert_eq!(own.style(&t), (t.font_size_small, None, Color::RED));
        assert_eq!(Label::new("y").style(&t), (t.font_size, None, t.text));
    }

    #[test]
    fn alignment_places_inside_the_rect() {
        let r = Rect::new(10.0, 20.0, 100.0, 40.0);
        let s = Vec2::new(30.0, 10.0);
        assert_eq!(Alignment::TopLeft.place(r, s), Vec2::new(10.0, 20.0));
        assert_eq!(Alignment::Center.place(r, s), Vec2::new(45.0, 35.0));
        assert_eq!(Alignment::BottomRight.place(r, s), Vec2::new(80.0, 50.0));
        assert_eq!(Alignment::Left.place(r, s), Vec2::new(10.0, 35.0));
    }
}
