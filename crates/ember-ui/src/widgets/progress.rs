//! `ProgressBar`: a value between `min` and `max`, drawn as a filled
//! bar (ADR-069, N3). Health, loading, cooldowns.

use crate::{Control, ControlBase, UiDrawContext, ValueChanged};
use ember_core::Color;
use ember_core::math::Rect;
use glam::Vec2;

/// Which way a [`ProgressBar`] fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    BottomToTop,
    TopToBottom,
}

/// The default size, before anchors or a parent stretch it.
pub const PROGRESS_SIZE: Vec2 = Vec2::new(200.0, 16.0);

/// A background rect, then a fill rect covering [`ratio`](Self::ratio)
/// of it, then an optional `"42%"` in the middle. Not focusable.
/// [`set_value`](Self::set_value) clamps and emits [`ValueChanged`] when
/// the value moves.
pub struct ProgressBar {
    name: String,
    base: ControlBase,
    pub min: f32,
    pub max: f32,
    value: f32,
    /// `None` = `Theme::accent`.
    pub fill: Option<Color>,
    /// `None` = `Theme::field_bg`.
    pub background: Option<Color>,
    pub direction: FillDirection,
    /// Draw the percentage, centred, in `Theme::text`.
    pub show_percent: bool,
}

impl ProgressBar {
    /// A bar from `min` to `max`, at `min`.
    pub fn new(min: f32, max: f32) -> Self {
        let mut base = ControlBase::new();
        base.min_size = PROGRESS_SIZE;
        Self {
            name: "ProgressBar".into(),
            base,
            min,
            max,
            value: min,
            fill: None,
            background: None,
            direction: FillDirection::LeftToRight,
            show_percent: false,
        }
    }

    pub fn with_value(mut self, value: f32) -> Self {
        self.value = self.clamp(value);
        self
    }

    pub fn with_fill(mut self, color: Color) -> Self {
        self.fill = Some(color);
        self
    }

    pub fn with_background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn with_direction(mut self, direction: FillDirection) -> Self {
        self.direction = direction;
        self
    }

    pub fn with_percent(mut self) -> Self {
        self.show_percent = true;
        self
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Set the value, clamped to `min..=max`. Emits [`ValueChanged`] if
    /// it moved.
    pub fn set_value(&mut self, value: f32) {
        let value = self.clamp(value);
        if value != self.value {
            self.value = value;
            self.base.emit(move |bar| ValueChanged { bar, value });
        }
    }

    /// How full the bar is, `0..=1`; `0` when `min == max`.
    pub fn ratio(&self) -> f32 {
        let span = self.max - self.min;
        if span.abs() <= f32::EPSILON || !span.is_finite() {
            return 0.0;
        }
        ((self.value - self.min) / span).clamp(0.0, 1.0)
    }

    /// The filled part of `rect`.
    pub fn fill_rect(&self, rect: Rect) -> Rect {
        let t = self.ratio();
        let (w, h) = (rect.w * t, rect.h * t);
        match self.direction {
            FillDirection::LeftToRight => Rect::new(rect.x, rect.y, w, rect.h),
            FillDirection::RightToLeft => Rect::new(rect.x + rect.w - w, rect.y, w, rect.h),
            FillDirection::TopToBottom => Rect::new(rect.x, rect.y, rect.w, h),
            FillDirection::BottomToTop => Rect::new(rect.x, rect.y + rect.h - h, rect.w, h),
        }
    }

    fn clamp(&self, value: f32) -> f32 {
        let (lo, hi) = if self.min <= self.max {
            (self.min, self.max)
        } else {
            (self.max, self.min)
        };
        if value.is_nan() {
            return self.value;
        }
        value.clamp(lo, hi)
    }
}

impl Default for ProgressBar {
    fn default() -> Self {
        Self::new(0.0, 100.0)
    }
}

crate::widgets::ui_object!(
    ProgressBar,
    "ProgressBar",
    [
        "value",
        "min",
        "max",
        "fill",
        "background",
        "direction",
        "show_percent"
    ]
);

const DIRECTIONS: &[(&str, FillDirection)] = &[
    ("left_to_right", FillDirection::LeftToRight),
    ("right_to_left", FillDirection::RightToLeft),
    ("bottom_to_top", FillDirection::BottomToTop),
    ("top_to_bottom", FillDirection::TopToBottom),
];

impl ProgressBar {
    fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
        use crate::props::*;
        use ember_core::Variant;
        Some(match key {
            "value" => Variant::Float(f64::from(self.value)),
            "min" => Variant::Float(f64::from(self.min)),
            "max" => Variant::Float(f64::from(self.max)),
            "fill" => opt_color(self.fill),
            "background" => opt_color(self.background),
            "direction" => named(self.direction, DIRECTIONS),
            "show_percent" => Variant::Bool(self.show_percent),
            _ => return None,
        })
    }
    fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
        use crate::props::*;
        match key {
            "value" => float(v).map(|x| self.set_value(x)).is_some(),
            "min" => put_float(&mut self.min, v),
            "max" => put_float(&mut self.max, v),
            "fill" => put_opt_color(&mut self.fill, v),
            "background" => put_opt_color(&mut self.background, v),
            "direction" => put_named(&mut self.direction, v, DIRECTIONS),
            "show_percent" => put_bool(&mut self.show_percent, v),
            _ => false,
        }
    }
    fn own_hint(&self, key: &str) -> ember_scene::PropertyHint {
        match key {
            "direction" => ember_scene::PropertyHint::Enum(&[
                "left_to_right",
                "right_to_left",
                "bottom_to_top",
                "top_to_bottom",
            ]),
            _ => ember_scene::PropertyHint::None,
        }
    }
}

impl Control for ProgressBar {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let bg = self.background.unwrap_or(ui.theme().field_bg);
        let radius = ui.theme().corner_radius;
        ui.draw_background_rounded(rect, radius, bg);
        let fill = self.fill_rect(rect);
        if fill.w > 0.0 && fill.h > 0.0 {
            let color = self.fill.unwrap_or(ui.theme().accent);
            ui.draw_background_rounded(fill, radius, color);
        }
        if self.show_percent {
            let text = format!("{}%", (self.ratio() * 100.0).round() as i32);
            let size = ui.theme().font_size_small;
            let color = ui.theme().text;
            let m = ui.render().measure_line(None, &text, size);
            let x = rect.x + (rect.w - m.width) / 2.0;
            let y = rect.y + (rect.h - m.height) / 2.0 + m.offset_y;
            ui.draw_text(&text, Vec2::new(x, y), size, color);
        }
    }
}

crate::control_node!(ProgressBar);
