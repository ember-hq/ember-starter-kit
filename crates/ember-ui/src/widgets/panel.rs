//! `Panel`: a background with an optional border, laid out like a
//! container with padding.

use crate::{Control, ControlBase, Margins, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use glam::Vec2;

/// Children are placed by their own anchors inside the padded rect.
pub struct Panel {
    name: String,
    base: ControlBase,
    /// `None` = `Theme::panel_bg` (`Theme::popup_bg` when
    /// [`floating`](Self::floating)).
    pub background: Option<Color>,
    /// Border thickness in pixels; `0.0` = no border.
    pub border_width: f32,
    /// `None` = `Theme::panel_border` (`Theme::popup_border` when
    /// [`floating`](Self::floating)).
    pub border_color: Option<Color>,
    pub padding: Margins,
    /// Draws nothing (no fill, no border): a layout box, a spacer, or an
    /// invisible area that [blocks the pointer](crate::ControlBase::blocks_pointer).
    pub transparent: bool,
    /// Corner radius in pixels. `None`: square, or
    /// `Theme::popup_radius` when [`floating`](Self::floating).
    pub corner_radius: Option<f32>,
    /// A popup, a menu or a dialog: rounded by `Theme::popup_radius`
    /// (unless `corner_radius` says otherwise) and, when rounded, drawn
    /// over the theme's soft shadow.
    pub floating: bool,
    /// Its own size only, whatever its children need, and they are
    /// clipped to it: a row that slides open or shut as its minimum
    /// height changes.
    pub clip: bool,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            name: "Panel".into(),
            base: ControlBase::new(),
            background: None,
            border_width: 1.0,
            border_color: None,
            padding: Margins::ZERO,
            transparent: false,
            corner_radius: None,
            floating: false,
            clip: false,
        }
    }

    /// A panel that draws nothing ([`Panel::transparent`](Self::transparent)).
    pub fn transparent() -> Self {
        Self {
            transparent: true,
            ..Self::new()
        }
    }

    pub fn with_background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn with_border(mut self, width: f32, color: Option<Color>) -> Self {
        self.border_width = width;
        self.border_color = color;
        self
    }

    pub fn with_padding(mut self, padding: Margins) -> Self {
        self.padding = padding;
        self
    }

    /// Corners rounded to `radius` pixels.
    pub fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = Some(radius);
        self
    }

    /// A [floating](Self::floating) panel: a popup, a menu, a dialog.
    /// Sized by its own minimum size, its children clipped to it
    /// ([`clip`](Self::clip)).
    pub fn clipping(mut self) -> Self {
        self.clip = true;
        self
    }

    pub fn floating(mut self) -> Self {
        self.floating = true;
        self
    }

    /// A scrim: a full-window veil of `color` behind a modal dialog
    /// (v0.4 D7.7). It covers its parent, takes every pointer event
    /// over what is below and [keeps the focus](crate::ControlBase::traps_focus)
    /// among its children (the dialog it holds). Hidden until shown.
    pub fn scrim(color: Color) -> Self {
        let mut p = Self::new().with_background(color).with_border(0.0, None);
        let base = &mut p.base;
        base.anchors = crate::Anchors::FULL_RECT;
        base.blocks_pointer = true;
        base.traps_focus = true;
        base.visible = false;
        p
    }

    /// The corner radius it is drawn with under `theme`.
    pub fn radius(&self, theme: &crate::Theme) -> f32 {
        match (self.corner_radius, self.floating) {
            (Some(r), _) => r.max(0.0),
            (None, true) => theme.popup_radius,
            (None, false) => 0.0,
        }
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

crate::widgets::ui_object!(
    Panel,
    "Panel",
    [
        "background",
        "border_width",
        "border_color",
        "padding",
        "transparent",
        "clip"
    ]
);

impl Panel {
    fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
        use crate::props::*;
        use ember_core::Variant;
        Some(match key {
            "background" => opt_color(self.background),
            "border_width" => Variant::Float(f64::from(self.border_width)),
            "border_color" => opt_color(self.border_color),
            "padding" => margins_value(self.padding),
            "transparent" => Variant::Bool(self.transparent),
            "clip" => Variant::Bool(self.clip),
            _ => return None,
        })
    }
    fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
        use crate::props::*;
        match key {
            "background" => put_opt_color(&mut self.background, v),
            "border_width" => put_float(&mut self.border_width, v),
            "border_color" => put_opt_color(&mut self.border_color, v),
            "padding" => margins_from(v).map(|m| self.padding = m).is_some(),
            "transparent" => put_bool(&mut self.transparent, v),
            "clip" => put_bool(&mut self.clip, v),
            _ => false,
        }
    }
    fn own_hint(&self, _key: &str) -> ember_scene::PropertyHint {
        ember_scene::PropertyHint::None
    }
}

impl Control for Panel {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn content_rect(&self) -> Rect {
        self.padding.shrink(self.rect())
    }

    fn measure_children(&self, own: Vec2, children: &[Vec2]) -> Vec2 {
        if self.clip {
            return own;
        }
        let largest = children.iter().fold(Vec2::ZERO, |acc, size| acc.max(*size));
        own.max(self.padding.grow(largest))
    }

    fn clip_children(&self) -> Option<Rect> {
        self.clip.then(|| self.rect())
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        if self.transparent {
            return;
        }
        let rect = self.rect();
        let radius = self.radius(ui.theme());
        if self.floating && radius > 0.0 {
            ui.draw_shadow(rect, radius);
        }
        let theme = ui.theme();
        let (bg, line) = if self.floating {
            (theme.popup_bg, theme.popup_border)
        } else {
            (theme.panel_bg, theme.panel_border)
        };
        let bg = self.background.unwrap_or(bg);
        ui.draw_background_rounded(rect, radius, bg);
        if self.border_width > 0.0 {
            let color = self.border_color.unwrap_or(line);
            ui.draw_border_rounded(rect, radius, self.border_width, color);
        }
    }
}

crate::control_node!(Panel);
