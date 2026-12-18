//! `Theme`: colours and sizes shared by every control under a `UiRoot`.

use crate::ButtonState;
use ember_core::Color;
use ember_servers::FontId;
use glam::Vec2;

/// Which of the theme's fonts a label or button draws its text in.
/// [`Body`](Self::Body), the default, is the renderer's default font, as
/// before there were roles; the others fall back to it while the theme
/// has no font for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontRole {
    #[default]
    Body,
    /// A heavier weight: titles, section headers, a main button.
    Strong,
    /// Fixed width: numbers that change in place, readouts.
    Mono,
}

/// A step of the type scale: the size, weight and colour a label takes
/// from the theme ([`Theme::text_style`]), so text stays consistent and
/// follows a theme change. A label's own size or colour, when set, wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// A dialog's or a page's title: large, strong, the strongest colour.
    Title,
    /// A row's or a group's name: body size, strong, the strongest colour.
    Heading,
    /// Body text.
    Body,
    /// What explains a heading: body size, the secondary colour.
    Secondary,
    /// Hints and small print: small, dim.
    Caption,
    /// A section's title over a group of rows: small, strong, dim
    /// (written in capitals by its maker).
    Section,
}

/// `Theme::default()` is [`Theme::dark`]. Loading a theme from
/// RON is deferred (ADR-034): `Color` has no serde support yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub font_size: f32,
    pub font_size_large: f32,
    /// Captions, hints, section titles.
    pub font_size_small: f32,
    /// Space around a button's text: horizontal, vertical.
    pub button_padding: Vec2,
    pub text: Color,
    pub text_dim: Color,
    pub panel_bg: Color,
    pub panel_border: Color,
    pub button_bg_normal: Color,
    pub button_bg_hover: Color,
    pub button_bg_pressed: Color,
    pub button_bg_disabled: Color,
    pub button_text_normal: Color,
    pub button_text_disabled: Color,
    pub focus_border: Color,
    pub scrollbar: Color,
    /// [`ButtonStyle::Accent`](crate::ButtonStyle) buttons, selected
    /// tabs' underline.
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_text: Color,
    /// The other label colour for an accent fill: a tinted accent
    /// button takes it when it reads better on the tint than
    /// `accent_text` ([`accent_text_on`](Self::accent_text_on)). The
    /// default themes set it to `accent_text`.
    pub accent_text_alt: Color,
    /// A selected flat button (a list row, a current tool).
    pub selection_bg: Color,
    /// A `TextInput`'s background.
    pub field_bg: Color,
    /// Draw the focus ring on a focused button. Off in mouse-first tools,
    /// where every clicked button would otherwise keep a ring; text
    /// inputs always show theirs.
    pub button_focus_ring: bool,
    /// The border of a `TextInput` or `TextEdit` that is not focused.
    pub field_border: Color,
    /// The text of a selected flat button (a list row).
    pub selection_text: Color,
    /// A selected [`ButtonStyle::Tab`](crate::ButtonStyle): its fill and
    /// its text.
    pub tab_selected_bg: Color,
    pub tab_selected_text: Color,
    /// Under a tooltip and a floating [`Panel`](crate::Panel): a soft
    /// shadow of this colour, when a radius rounds them. Clear: none.
    pub shadow: Color,
    /// Corner radius of buttons, fields, scroll bars and progress bars,
    /// in pixels. 0: square, as before v0.4's editor look.
    pub corner_radius: f32,
    /// Corner radius of a tab. Above 0 a tab is a chip a little inside
    /// its strip, with no underline.
    pub tab_radius: f32,
    /// Corner radius of a tooltip. Above 0 it is drawn over a soft
    /// shadow.
    pub tooltip_radius: f32,
    /// Corner radius of a floating `Panel` (a popup, a menu, a dialog).
    pub popup_radius: f32,
    /// A floating `Panel`'s fill and border, when it sets none of its
    /// own: a dropdown's list, a menu, a dialog. The default themes use
    /// `panel_bg` and `panel_border`; the editor a raised surface.
    pub popup_bg: Color,
    pub popup_border: Color,
    /// The 1 px line between groups of a menu ([`PopupItem::separator`](crate::PopupItem::separator)).
    pub separator: Color,
    /// The least height of a list's row: a dropdown's names, a menu's
    /// items. 0: as tall as the text and the button padding.
    pub row_height: f32,
    /// The font of [`FontRole::Strong`] text; `None`: the default font.
    pub font_strong: Option<FontId>,
    /// The font of [`FontRole::Mono`] text; `None`: the default font.
    pub font_mono: Option<FontId>,
    /// The round handle of a [`Switch`](crate::Switch).
    pub knob: Color,
    /// A [`Switch`](crate::Switch)'s track while off.
    pub switch_off: Color,
    /// A [`Keycap`](crate::Keycap)'s face and its edge (drawn thicker
    /// at the bottom).
    pub keycap_bg: Color,
    pub keycap_border: Color,
    /// The ring drawn just outside a focused control (2 px). The default
    /// themes keep it opaque, as their focus border was; the editor's is
    /// a soft, see-through accent.
    pub focus_ring: Color,
    /// The border of a field (a `TextInput`, a dropdown, a `Segmented`)
    /// under the pointer.
    pub field_border_hover: Color,
    /// A field's placeholder text, shown while it is empty.
    pub text_placeholder: Color,
    /// Behind selected text in a field.
    pub text_selection: Color,
    /// A field's caret.
    pub caret: Color,
    /// Titles and headings ([`TextRole::Title`], [`TextRole::Heading`]).
    pub text_strong: Color,
    /// Text that explains other text ([`TextRole::Secondary`]).
    pub text_secondary: Color,
    /// The accent as a mark or text on a surface (a list's check mark):
    /// the accent itself in the default themes, a lighter or darker one
    /// where the accent would not read.
    pub accent_fg: Color,
    /// Fewer moving things: a control that would slide or fade (a
    /// switch's knob, a segmented pill, a caret's blink) jumps to where
    /// it goes. Off by default; the editor sets it from its Reduce
    /// motion setting.
    pub reduce_motion: bool,
}

/// How long a control's small motions take, in seconds: a switch's knob
/// sliding, a segmented pill moving, a colour fading between states.
pub const MOTION_TIME: f32 = 0.14;

/// How long a field's caret shows, then hides, in seconds.
pub const CARET_BLINK: f32 = 0.53;

/// `current` stepped toward `target` (both 0 to 1) by `dt` seconds of a
/// [`MOTION_TIME`] motion: there at once with `reduce_motion`.
pub fn step_toward(current: f32, target: f32, dt: f32, reduce_motion: bool) -> f32 {
    if reduce_motion || dt >= MOTION_TIME {
        return target;
    }
    let step = dt.max(0.0) / MOTION_TIME;
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// A motion `t` of the way through (0 to 1), eased in and out (a cubic):
/// slow to start, quick in the middle, soft to land.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// `a` moved toward `b` by `t` (0 keeps `a`, 1 is `b`), alpha too.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Color::new(
        lerp(a.r, b.r),
        lerp(a.g, b.g),
        lerp(a.b, b.b),
        lerp(a.a, b.a),
    )
}

/// `c` at `alpha` (its own alpha times it).
pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * alpha)
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

impl Theme {
    /// Light text on dark slate panels; amber focus ring.
    pub fn dark() -> Self {
        Self {
            font_size: 20.0,
            font_size_large: 32.0,
            font_size_small: 16.0,
            button_padding: Vec2::new(16.0, 8.0),
            text: rgb(0xEC, 0xEF, 0xF4),
            text_dim: rgb(0x8F, 0x98, 0xA8),
            panel_bg: rgb(0x1E, 0x23, 0x2D),
            panel_border: rgb(0x3B, 0x42, 0x52),
            button_bg_normal: rgb(0x34, 0x3B, 0x4A),
            button_bg_hover: rgb(0x43, 0x4C, 0x5E),
            button_bg_pressed: rgb(0x2A, 0x30, 0x3C),
            button_bg_disabled: rgb(0x26, 0x2B, 0x34),
            button_text_normal: rgb(0xEC, 0xEF, 0xF4),
            button_text_disabled: rgb(0x6B, 0x72, 0x80),
            focus_border: rgb(0xF2, 0xB1, 0x34),
            scrollbar: rgb(0x5E, 0x67, 0x79),
            accent: rgb(0x2F, 0x6F, 0xDB),
            accent_hover: rgb(0x3D, 0x7F, 0xEB),
            accent_text: rgb(0xFF, 0xFF, 0xFF),
            accent_text_alt: rgb(0xFF, 0xFF, 0xFF),
            selection_bg: rgb(0x2C, 0x45, 0x6E),
            field_bg: rgb(0x1E, 0x23, 0x2D),
            button_focus_ring: true,
            field_border: rgb(0x3B, 0x42, 0x52),
            selection_text: rgb(0xEC, 0xEF, 0xF4),
            tab_selected_bg: rgb(0x1E, 0x23, 0x2D),
            tab_selected_text: rgb(0xEC, 0xEF, 0xF4),
            shadow: Color::new(0.0, 0.0, 0.0, 0.35),
            corner_radius: 0.0,
            tab_radius: 0.0,
            tooltip_radius: 0.0,
            popup_radius: 0.0,
            popup_bg: rgb(0x1E, 0x23, 0x2D),
            popup_border: rgb(0x3B, 0x42, 0x52),
            separator: rgb(0x3B, 0x42, 0x52),
            row_height: 0.0,
            font_strong: None,
            font_mono: None,
            knob: rgb(0xFF, 0xFF, 0xFF),
            switch_off: rgb(0x4A, 0x52, 0x63),
            keycap_bg: rgb(0x34, 0x3B, 0x4A),
            keycap_border: rgb(0x4A, 0x52, 0x63),
            focus_ring: rgb(0xF2, 0xB1, 0x34),
            field_border_hover: rgb(0x5E, 0x67, 0x79),
            text_placeholder: rgb(0x8F, 0x98, 0xA8),
            text_selection: Color::new(0.18, 0.44, 0.86, 0.45),
            caret: rgb(0xEC, 0xEF, 0xF4),
            accent_fg: rgb(0x2F, 0x6F, 0xDB),
            text_strong: rgb(0xFF, 0xFF, 0xFF),
            text_secondary: rgb(0xB8, 0xBF, 0xCC),
            reduce_motion: false,
        }
    }

    /// Dark text on light panels; blue focus ring.
    pub fn light() -> Self {
        Self {
            font_size: 20.0,
            font_size_large: 32.0,
            font_size_small: 16.0,
            button_padding: Vec2::new(16.0, 8.0),
            text: rgb(0x1F, 0x24, 0x2E),
            text_dim: rgb(0x5C, 0x64, 0x73),
            panel_bg: rgb(0xF4, 0xF5, 0xF7),
            panel_border: rgb(0xC9, 0xCE, 0xD6),
            button_bg_normal: rgb(0xE2, 0xE6, 0xEC),
            button_bg_hover: rgb(0xD3, 0xD9, 0xE2),
            button_bg_pressed: rgb(0xC2, 0xC9, 0xD4),
            button_bg_disabled: rgb(0xEC, 0xEE, 0xF1),
            button_text_normal: rgb(0x1F, 0x24, 0x2E),
            button_text_disabled: rgb(0xA0, 0xA7, 0xB3),
            focus_border: rgb(0x25, 0x63, 0xEB),
            scrollbar: rgb(0xA8, 0xB0, 0xBD),
            accent: rgb(0x25, 0x63, 0xEB),
            accent_hover: rgb(0x1D, 0x4E, 0xD8),
            accent_text: rgb(0xFF, 0xFF, 0xFF),
            accent_text_alt: rgb(0xFF, 0xFF, 0xFF),
            selection_bg: rgb(0xC7, 0xD8, 0xF8),
            field_bg: rgb(0xF4, 0xF5, 0xF7),
            button_focus_ring: true,
            field_border: rgb(0xC9, 0xCE, 0xD6),
            selection_text: rgb(0x1F, 0x24, 0x2E),
            tab_selected_bg: rgb(0xF4, 0xF5, 0xF7),
            tab_selected_text: rgb(0x1F, 0x24, 0x2E),
            shadow: Color::new(0.0, 0.0, 0.0, 0.15),
            corner_radius: 0.0,
            tab_radius: 0.0,
            tooltip_radius: 0.0,
            popup_radius: 0.0,
            popup_bg: rgb(0xF4, 0xF5, 0xF7),
            popup_border: rgb(0xC9, 0xCE, 0xD6),
            separator: rgb(0xC9, 0xCE, 0xD6),
            row_height: 0.0,
            font_strong: None,
            font_mono: None,
            knob: rgb(0xFF, 0xFF, 0xFF),
            switch_off: rgb(0xA8, 0xB0, 0xBD),
            keycap_bg: rgb(0xFF, 0xFF, 0xFF),
            keycap_border: rgb(0xC9, 0xCE, 0xD6),
            focus_ring: rgb(0x25, 0x63, 0xEB),
            field_border_hover: rgb(0xA8, 0xB0, 0xBD),
            text_placeholder: rgb(0x5C, 0x64, 0x73),
            text_selection: Color::new(0.15, 0.39, 0.92, 0.28),
            caret: rgb(0x1F, 0x24, 0x2E),
            accent_fg: rgb(0x25, 0x63, 0xEB),
            text_strong: rgb(0x0F, 0x12, 0x18),
            text_secondary: rgb(0x3E, 0x45, 0x52),
            reduce_motion: false,
        }
    }

    /// Button background for `state`.
    /// The font `role` draws in (`None`: the renderer's default).
    pub fn font(&self, role: FontRole) -> Option<FontId> {
        match role {
            FontRole::Body => None,
            FontRole::Strong => self.font_strong,
            FontRole::Mono => self.font_mono,
        }
    }

    /// The size, font and colour of `role` in this theme.
    pub fn text_style(&self, role: TextRole) -> (f32, FontRole, Color) {
        match role {
            TextRole::Title => (self.font_size_large, FontRole::Strong, self.text_strong),
            TextRole::Heading => (self.font_size, FontRole::Strong, self.text_strong),
            TextRole::Body => (self.font_size, FontRole::Body, self.text),
            TextRole::Secondary => (self.font_size, FontRole::Body, self.text_secondary),
            TextRole::Caption => (self.font_size_small, FontRole::Body, self.text_dim),
            TextRole::Section => (self.font_size_small, FontRole::Strong, self.text_dim),
        }
    }

    pub fn button_bg(&self, state: ButtonState) -> Color {
        match state {
            ButtonState::Normal => self.button_bg_normal,
            ButtonState::Hover => self.button_bg_hover,
            ButtonState::Pressed => self.button_bg_pressed,
            ButtonState::Disabled => self.button_bg_disabled,
        }
    }

    /// The label on an accent `fill`: `accent_text`, or
    /// `accent_text_alt` when it contrasts more with `fill`.
    pub fn accent_text_on(&self, fill: Color) -> Color {
        if contrast(self.accent_text_alt, fill) > contrast(self.accent_text, fill) {
            self.accent_text_alt
        } else {
            self.accent_text
        }
    }

    /// Button label colour for `state`.
    pub fn button_text(&self, state: ButtonState) -> Color {
        match state {
            ButtonState::Disabled => self.button_text_disabled,
            _ => self.button_text_normal,
        }
    }
}

/// WCAG relative luminance of `c`.
fn luminance(c: Color) -> f32 {
    let f = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

/// The WCAG contrast ratio of two colours, 1 to 21 (alpha ignored):
/// body text wants 4.5 or more.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accent_label_takes_the_colour_that_reads_better() {
        let mut t = Theme::dark();
        t.accent_text = rgb(0x1A, 0x12, 0x08);
        t.accent_text_alt = Color::WHITE;
        assert_eq!(t.accent_text_on(rgb(0xF2, 0x8C, 0x38)), t.accent_text);
        assert_eq!(t.accent_text_on(rgb(0xC2, 0x44, 0x3C)), Color::WHITE);
        assert!(contrast(Color::WHITE, Color::BLACK) > 20.9);
    }

    #[test]
    fn default_is_dark() {
        assert_eq!(Theme::default(), Theme::dark());
    }

    #[test]
    fn fields_keep_the_panel_colour_in_the_default_themes() {
        for t in [Theme::dark(), Theme::light()] {
            assert_eq!(t.field_bg, t.panel_bg);
        }
    }

    #[test]
    fn the_default_themes_keep_the_square_look() {
        for t in [Theme::dark(), Theme::light()] {
            assert_eq!(t.corner_radius, 0.0);
            assert_eq!(t.tab_radius, 0.0);
            assert_eq!(t.tooltip_radius, 0.0);
            assert_eq!(t.popup_radius, 0.0);
            assert_eq!(t.popup_bg, t.panel_bg);
            assert_eq!(t.popup_border, t.panel_border);
            assert_eq!(t.separator, t.panel_border);
            assert_eq!(t.row_height, 0.0);
            assert_eq!(t.field_border, t.panel_border);
            assert_eq!(t.selection_text, t.button_text_normal);
            assert_eq!(t.tab_selected_bg, t.panel_bg);
            assert_eq!(t.tab_selected_text, t.button_text_normal);
            assert_eq!(t.accent_text_alt, t.accent_text);
            assert_eq!(t.accent_text_on(rgb(0x2E, 0x9E, 0x5B)), t.accent_text);
        }
    }

    #[test]
    fn text_is_readable_on_panels_and_buttons() {
        for t in [Theme::dark(), Theme::light()] {
            assert!(contrast(t.text, t.panel_bg) >= 4.5);
            assert!(contrast(t.button_text_normal, t.button_bg_normal) >= 4.5);
            assert!(contrast(t.button_text_normal, t.button_bg_hover) >= 4.5);
            assert!(contrast(t.focus_border, t.panel_bg) >= 3.0);
            assert!(contrast(t.accent_text, t.accent) >= 4.5);
            assert!(contrast(t.text, t.selection_bg) >= 4.5);
        }
    }

    #[test]
    fn a_motion_steps_toward_its_end_and_jumps_with_reduce_motion() {
        let half = step_toward(0.0, 1.0, MOTION_TIME / 2.0, false);
        assert!((half - 0.5).abs() < 1e-5);
        assert_eq!(step_toward(half, 1.0, MOTION_TIME, false), 1.0);
        assert_eq!(step_toward(1.0, 0.0, MOTION_TIME / 4.0, false), 0.75);
        assert_eq!(step_toward(0.0, 1.0, 0.001, true), 1.0);
        assert_eq!(step_toward(0.3, 0.3, 0.1, false), 0.3);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(0.5), 0.5);
        assert!(ease(0.1) < 0.1 && ease(0.9) > 0.9, "slow at both ends");
    }

    #[test]
    fn the_default_themes_keep_their_focus_colour_and_full_motion() {
        for t in [Theme::dark(), Theme::light()] {
            assert_eq!(t.focus_ring, t.focus_border);
            assert_eq!(t.text_placeholder, t.text_dim);
            assert_eq!(t.accent_fg, t.accent);
            assert!(!t.reduce_motion);
            assert!(
                contrast(t.field_border_hover, t.panel_bg) > contrast(t.field_border, t.panel_bg)
            );
        }
    }

    #[test]
    fn the_type_scale_steps_down_and_reads() {
        for t in [Theme::dark(), Theme::light()] {
            let size = |r| t.text_style(r).0;
            assert!(size(TextRole::Title) > size(TextRole::Body));
            assert_eq!(size(TextRole::Heading), size(TextRole::Body));
            assert!(size(TextRole::Caption) < size(TextRole::Body));
            for r in [
                TextRole::Title,
                TextRole::Heading,
                TextRole::Body,
                TextRole::Secondary,
                TextRole::Caption,
            ] {
                assert!(contrast(t.text_style(r).2, t.panel_bg) >= 4.5, "{r:?}");
            }
        }
    }

    #[test]
    fn sizes_are_positive_and_ordered() {
        for t in [Theme::dark(), Theme::light()] {
            assert!(t.font_size > 0.0 && t.font_size_large > t.font_size);
            assert!(t.font_size_small > 0.0 && t.font_size_small < t.font_size);
        }
    }
}
