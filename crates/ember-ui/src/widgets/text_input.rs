//! `TextInput`: a single-line text field.

use crate::theme::{CARET_BLINK, mix};
use crate::widgets::icon::{ICON_GAP, ICON_SIZE, IconImage};
use crate::{Control, ControlBase, KeyMods, Measure, TextChanged, TextSubmitted, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::{Key, MouseButton};
use glam::Vec2;
use std::sync::Mutex;

/// Padding inside the field, in pixels (above and below the text).
pub const TEXT_INPUT_PADDING: f32 = 6.0;
/// Padding left and right of the text, in pixels.
pub const TEXT_INPUT_PADDING_H: f32 = 8.0;
/// Default width when no `min_size` is set.
pub const TEXT_INPUT_WIDTH: f32 = 200.0;
/// The caret's width.
const CARET_W: f32 = 1.5;
/// The room a [prefix](TextInput::prefix) takes at the field's left
/// edge: its tag is centred in it and the text starts after it. A
/// control laid over that strip (a handle that scrubs the value) can
/// count on it.
pub const PREFIX_W: f32 = 20.0;
/// Between a [suffix](TextInput::suffix) and the field's right edge,
/// and between the text and the suffix.
const SUFFIX_GAP: f32 = 4.0;

/// Focus it (click, Tab, `request_focus`), then type. Left / Right /
/// Home / End move the caret (Alt: a word; Cmd on macOS, Ctrl elsewhere:
/// the whole line on macOS, a word elsewhere), with Shift they select;
/// Cmd / Ctrl+A selects everything. Backspace / Delete erase (Alt: a
/// word); Enter emits [`TextSubmitted`]. Every edit emits
/// [`TextChanged`]. Space types a space (the field
/// [captures text](Control::captures_text)).
///
/// A leading icon ([`with_icon`](Self::with_icon), a search field's
/// magnifier) sits inside the field at its left, centred on the text's
/// line, in the placeholder's colour (the text's while focused); the
/// text starts after it.
///
/// The pointer places the caret, a drag selects, a double click selects
/// a word. Focused from the keyboard or by its owner
/// (`UiRoot::request_focus`), the whole text is selected, so typing
/// replaces it; a click keeps the caret where it lands. Typing or a
/// paste replaces the selection; Cmd / Ctrl+C copies it and +X cuts it
/// (the `UiRoot` puts it on the clipboard).
///
/// Pasted text (Cmd or Ctrl+V, ADR-093) goes in at the caret as one
/// edit, without its line breaks and other control characters.
///
/// The caret is a character index and blinks (not with
/// `Theme::reduce_motion`). No IME.
///
/// A [prefix](Self::prefix) is a short tag drawn inside the field
/// before the text, in its own colour (a vector's coloured `X`), in a
/// strip [`PREFIX_W`] wide; a [suffix](Self::suffix) is a unit drawn
/// dimmed inside its right edge (`°`, `px`). Neither is part of the
/// text: they show the same while it is typed in.
pub struct TextInput {
    name: String,
    base: ControlBase,
    text: String,
    caret: usize,
    /// The other end of the selection (the caret is one end); `None` or
    /// equal to the caret: nothing selected.
    anchor: Option<usize>,
    /// Shown dimmed while the text is empty.
    pub placeholder: String,
    /// Maximum number of characters; `None` = unlimited.
    pub max_len: Option<usize>,
    /// `None` = `Theme::font_size`.
    pub size: Option<f32>,
    /// The border's colour when not focused, instead of the theme's (a
    /// value changed while a game plays). `None` = `Theme::field_border`.
    pub border_color: Option<Color>,
    /// A tag inside the field before the text (empty: none).
    pub prefix: String,
    /// The prefix's colour. `None` = `Theme::text_secondary`.
    pub prefix_color: Option<Color>,
    /// A unit inside the field's right edge, dimmed (empty: none).
    pub suffix: String,
    /// A leading icon inside the field, drawn [`ICON_SIZE`] square.
    pub icon: Option<IconImage>,
    disabled: bool,
    /// Seconds since the caret last moved: it shows, then hides, each
    /// [`CARET_BLINK`].
    blink: f32,
    /// Where each character boundary was drawn last frame (screen x),
    /// for the pointer to place the caret.
    xs: Mutex<Vec<f32>>,
}

impl TextInput {
    pub fn new() -> Self {
        Self {
            name: "TextInput".into(),
            base: ControlBase::new(),
            text: String::new(),
            caret: 0,
            anchor: None,
            placeholder: String::new(),
            max_len: None,
            size: None,
            border_color: None,
            prefix: String::new(),
            prefix_color: None,
            suffix: String::new(),
            icon: None,
            disabled: false,
            blink: 0.0,
            xs: Mutex::new(Vec::new()),
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.set_text(text);
        self
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// A leading icon inside the field (a search field's magnifier).
    pub fn with_icon(mut self, icon: IconImage) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The room the leading icon takes before the text (none without
    /// one).
    fn icon_room(&self) -> f32 {
        if self.icon.is_some() {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        }
    }

    /// Draw the border in `color` while not focused.
    pub fn with_border_color(mut self, color: Color) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Show `tag` inside the field before the text, in `color`
    /// (`None`: the theme's secondary text colour).
    pub fn with_prefix(mut self, tag: impl Into<String>, color: Option<Color>) -> Self {
        self.prefix = tag.into();
        self.prefix_color = color;
        self
    }

    /// Show `unit` dimmed inside the field's right edge.
    pub fn with_suffix(mut self, unit: impl Into<String>) -> Self {
        self.suffix = unit.into();
        self
    }

    pub fn with_max_len(mut self, max_len: usize) -> Self {
        self.max_len = Some(max_len);
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the text and put the caret at the end (nothing selected).
    /// Emits nothing.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        if let Some(max) = self.max_len {
            self.text = self.text.chars().take(max).collect();
        }
        self.caret = self.len();
        self.anchor = None;
    }

    /// Caret position, in characters from the start.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The selected characters, start to end; `None`: nothing selected.
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let a = self.anchor?;
        (a != self.caret).then(|| a.min(self.caret)..a.max(self.caret))
    }

    /// The selected text ("" when nothing is).
    pub fn selected_text(&self) -> &str {
        match self.selection() {
            Some(r) => &self.text[self.byte(r.start)..self.byte(r.end)],
            None => "",
        }
    }

    /// Select everything, the caret at the end.
    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.len();
        self.blink = 0.0;
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// A disabled field is drawn faded, cannot take focus and ignores
    /// typing.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Byte offset of character index `i`.
    fn byte(&self, i: usize) -> usize {
        self.text
            .char_indices()
            .nth(i)
            .map_or(self.text.len(), |(b, _)| b)
    }

    fn changed(&mut self) {
        self.blink = 0.0;
        let text = self.text.clone();
        self.base.emit(move |input| TextChanged { input, text });
    }

    /// Remove the selection, if any; the caret goes where it was.
    /// `true` when something was removed (nothing is emitted).
    fn erase_selection(&mut self) -> bool {
        let Some(r) = self.selection() else {
            self.anchor = None;
            return false;
        };
        let (a, b) = (self.byte(r.start), self.byte(r.end));
        self.text.replace_range(a..b, "");
        self.caret = r.start;
        self.anchor = None;
        true
    }

    /// Put the caret at `to`; with `extend` the selection grows from
    /// where it started, else it goes.
    fn move_to(&mut self, to: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = to.min(self.len());
        self.blink = 0.0;
    }

    /// The start of the word before character `i` (or of the spaces
    /// before it).
    fn word_left(&self, i: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut at = i.min(chars.len());
        while at > 0 && chars[at - 1].is_whitespace() {
            at -= 1;
        }
        while at > 0 && !chars[at - 1].is_whitespace() {
            at -= 1;
        }
        at
    }

    /// The end of the word after character `i`.
    fn word_right(&self, i: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut at = i.min(chars.len());
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        while at < chars.len() && !chars[at].is_whitespace() {
            at += 1;
        }
        at
    }

    /// The character boundary nearest screen `x`, from where the text was
    /// drawn last; the end when it was never drawn.
    fn index_at(&self, x: f32) -> usize {
        let xs = self.xs.lock().unwrap_or_else(|e| e.into_inner());
        if xs.is_empty() {
            return self.len();
        }
        let mut best = 0;
        for (i, &bx) in xs.iter().enumerate() {
            if (bx - x).abs() < (xs[best] - x).abs() {
                best = i;
            }
        }
        best.min(self.len())
    }

    /// Where the text goes: inside the padding, after the leading icon
    /// and the prefix's strip, and before a suffix `suffix_w` wide.
    fn inner(&self, suffix_w: f32) -> Rect {
        let r = self.rect();
        let left = if self.prefix.is_empty() {
            TEXT_INPUT_PADDING_H
        } else {
            PREFIX_W
        } + self.icon_room();
        let right = if self.suffix.is_empty() {
            TEXT_INPUT_PADDING_H
        } else {
            SUFFIX_GAP + suffix_w + TEXT_INPUT_PADDING_H
        };
        Rect::new(
            r.x + left,
            r.y + TEXT_INPUT_PADDING,
            (r.w - left - right).max(0.0),
            (r.h - 2.0 * TEXT_INPUT_PADDING).max(0.0),
        )
    }

    /// Where the leading icon is drawn: [`ICON_SIZE`] square, at the
    /// field's left padding, centred on its height.
    pub fn icon_rect(&self) -> Option<Rect> {
        self.icon?;
        let r = self.rect();
        let centre = Vec2::new(
            r.x + TEXT_INPUT_PADDING_H + ICON_SIZE / 2.0,
            r.y + r.h / 2.0,
        );
        Some(IconImage::place(centre, ICON_SIZE))
    }
}

impl Default for TextInput {
    fn default() -> Self {
        Self::new()
    }
}

crate::widgets::ui_object!(
    TextInput,
    "TextInput",
    ["text", "placeholder", "max_len", "size"]
);

impl TextInput {
    fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
        use crate::props::*;
        use ember_core::Variant;
        Some(match key {
            "text" => Variant::String(self.text.clone()),
            "placeholder" => Variant::String(self.placeholder.clone()),
            "max_len" => Variant::Int(self.max_len.map_or(0, |n| n as i64)),
            "size" => opt_float(self.size),
            _ => return None,
        })
    }
    fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
        use crate::props::*;
        use ember_core::Variant;
        match (key, v) {
            ("text", Variant::String(s)) => {
                self.set_text(s.clone());
                true
            }
            ("placeholder", _) => put_string(&mut self.placeholder, v),
            ("max_len", Variant::Int(n)) if *n >= 0 => {
                self.max_len = (*n > 0).then_some(*n as usize);
                true
            }
            ("size", _) => put_opt_float(&mut self.size, v),
            _ => false,
        }
    }
    fn own_hint(&self, _key: &str) -> ember_scene::PropertyHint {
        ember_scene::PropertyHint::None
    }
}

impl Control for TextInput {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, m: &Measure) -> Vec2 {
        let size = self.size.unwrap_or(m.theme().font_size);
        let line = m.text("Mg", size).y;
        let min = self.min_size();
        // A set `min_size` width replaces the default (narrow fields).
        let width = if min.x > 0.0 {
            min.x
        } else {
            TEXT_INPUT_WIDTH + self.icon_room()
        };
        Vec2::new(width, (line + 2.0 * TEXT_INPUT_PADDING).max(min.y))
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn captures_text(&self) -> bool {
        true
    }

    fn cursor(&self) -> ember_core::CursorIcon {
        if self.disabled {
            ember_core::CursorIcon::Default
        } else {
            ember_core::CursorIcon::Text
        }
    }

    fn on_text_input(&mut self, ch: char) {
        if self.disabled {
            return;
        }
        let erased = self.erase_selection();
        if self.max_len.is_some_and(|max| self.len() >= max) {
            if erased {
                self.changed();
            }
            return;
        }
        let at = self.byte(self.caret);
        self.text.insert(at, ch);
        self.caret += 1;
        self.changed();
    }

    fn on_paste(&mut self, text: &str) {
        if self.disabled {
            return;
        }
        let erased = self.erase_selection();
        let room = self
            .max_len
            .map_or(usize::MAX, |max| max.saturating_sub(self.len()));
        let text: String = text
            .chars()
            .filter(|ch| !ch.is_control())
            .take(room)
            .collect();
        if text.is_empty() {
            if erased {
                self.changed();
            }
            return;
        }
        let at = self.byte(self.caret);
        self.text.insert_str(at, &text);
        self.caret += text.chars().count();
        self.changed();
    }

    fn on_key_press(&mut self, key: Key) {
        self.on_key(key, KeyMods::default());
    }

    fn on_key(&mut self, key: Key, mods: KeyMods) {
        if self.disabled {
            return;
        }
        let mac = cfg!(target_os = "macos");
        // Alt jumps a word; Cmd the whole line on macOS, Ctrl a word
        // elsewhere.
        let word = mods.alt || (mods.command && !mac);
        let line = mods.command && mac;
        let sel = self.selection();
        let extend = mods.shift;
        match key {
            Key::A if mods.command => self.select_all(),
            Key::Left => {
                let to = match (&sel, extend) {
                    (Some(r), false) if !word && !line => r.start,
                    _ if line => 0,
                    _ if word => self.word_left(self.caret),
                    _ => self.caret.saturating_sub(1),
                };
                self.move_to(to, extend);
            }
            Key::Right => {
                let to = match (&sel, extend) {
                    (Some(r), false) if !word && !line => r.end,
                    _ if line => self.len(),
                    _ if word => self.word_right(self.caret),
                    _ => self.caret + 1,
                };
                self.move_to(to, extend);
            }
            Key::Home => self.move_to(0, extend),
            Key::End => self.move_to(self.len(), extend),
            Key::Backspace => {
                if self.erase_selection() {
                    self.changed();
                } else if self.caret > 0 {
                    let from = if line {
                        0
                    } else if word {
                        self.word_left(self.caret)
                    } else {
                        self.caret - 1
                    };
                    let (a, b) = (self.byte(from), self.byte(self.caret));
                    self.text.replace_range(a..b, "");
                    self.caret = from;
                    self.changed();
                }
            }
            Key::Delete => {
                if self.erase_selection() {
                    self.changed();
                } else if self.caret < self.len() {
                    let to = if word {
                        self.word_right(self.caret)
                    } else {
                        self.caret + 1
                    };
                    let (a, b) = (self.byte(self.caret), self.byte(to));
                    self.text.replace_range(a..b, "");
                    self.changed();
                }
            }
            _ => {}
        }
    }

    fn copy_selection(&mut self, cut: bool) -> Option<String> {
        let text = self.selected_text().to_string();
        if text.is_empty() {
            return None;
        }
        if cut && !self.disabled && self.erase_selection() {
            self.changed();
        }
        Some(text)
    }

    /// Enter (Space types instead, see `captures_text`).
    fn on_activate(&mut self) {
        let text = self.text.clone();
        self.base.emit(move |input| TextSubmitted { input, text });
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left || self.disabled {
            return;
        }
        let at = self.index_at(pos.x);
        self.caret = at;
        self.anchor = Some(at);
        self.blink = 0.0;
    }

    fn on_mouse_drag(&mut self, pos: Vec2) {
        if self.disabled || self.anchor.is_none() {
            return;
        }
        let at = self.index_at(pos.x);
        if at != self.caret {
            self.caret = at;
            self.blink = 0.0;
        }
    }

    fn on_mouse_up(&mut self, button: MouseButton, _pos: Vec2) {
        if button == MouseButton::Left && self.selection().is_none() {
            self.anchor = None;
        }
    }

    /// A double click selects the word under the pointer.
    fn on_double_click(&mut self, pos: Vec2) {
        if self.disabled {
            return;
        }
        let at = self.index_at(pos.x);
        let chars: Vec<char> = self.text.chars().collect();
        let on_space = chars.get(at).is_some_and(|c| c.is_whitespace());
        let (from, to) = if on_space {
            (at, at)
        } else {
            let start = if at > 0 && !chars[at - 1].is_whitespace() {
                self.word_left(at)
            } else {
                at
            };
            (start, self.word_right(at))
        };
        self.anchor = Some(from);
        self.caret = to;
    }

    /// Focus from the keyboard or the owner selects the whole text; a
    /// click (the button is down) leaves the caret where it landed.
    fn on_focus(&mut self) {
        if !self.base.pressed {
            self.select_all();
        }
        self.blink = 0.0;
    }

    fn on_blur(&mut self) {
        self.anchor = None;
    }

    fn animate(&mut self, dt: f32) {
        if self.base.focused {
            self.blink = (self.blink + dt.max(0.0)) % (2.0 * CARET_BLINK);
        }
    }

    /// The field colour inside a border that lightens under the pointer;
    /// focused, the border takes the focus colour with a soft ring just
    /// outside. The selection is drawn behind the text, the caret after
    /// it.
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let theme = ui.theme().clone();
        let focused = ui.is_focused() && !self.disabled;
        let radius = theme.corner_radius;
        let border = if focused {
            theme.focus_border
        } else if let Some(c) = self.border_color {
            c
        } else if ui.is_hovered() && !self.disabled {
            theme.field_border_hover
        } else {
            theme.field_border
        };
        let bg = if self.disabled {
            mix(theme.field_bg, theme.button_bg_disabled, 0.6)
        } else {
            theme.field_bg
        };
        let size = self.size.unwrap_or(theme.font_size);
        let (shown, color) = if self.text.is_empty() {
            (self.placeholder.as_str(), theme.text_placeholder)
        } else if self.disabled {
            (self.text.as_str(), theme.button_text_disabled)
        } else {
            (self.text.as_str(), theme.text)
        };
        if focused {
            ui.draw_focus_ring(rect, radius);
        }
        ui.draw_background_rounded(rect, radius, bg);
        ui.draw_border_rounded(rect, radius, 1.0, border);
        if let (Some(icon), Some(at)) = (self.icon, self.icon_rect()) {
            let tint = if focused {
                theme.text_secondary
            } else {
                theme.text_placeholder
            };
            let centre = Vec2::new(at.x + at.w / 2.0, at.y + at.h / 2.0);
            icon.draw(ui, centre, ICON_SIZE, tint);
        }

        let affix_size = theme.font_size_small;
        let suffix_w = if self.suffix.is_empty() {
            0.0
        } else {
            ui.render().measure_text(&self.suffix, affix_size).width
        };
        let inner = self.inner(suffix_w);
        let full = ui.render().measure_line(None, shown, size);
        // Each character boundary's x from the text's start.
        let mut xs = Vec::with_capacity(self.len() + 1);
        xs.push(0.0);
        for (b, ch) in self.text.char_indices() {
            let end = b + ch.len_utf8();
            xs.push(ui.render().measure_text(&self.text[..end], size).width);
        }
        let caret_x = xs.get(self.caret).copied().unwrap_or(0.0);
        // Scroll the text left so the caret stays inside the field; not
        // focused, it shows from its start.
        let shift = if focused {
            (caret_x - inner.w + CARET_W).max(0.0)
        } else {
            0.0
        };
        let left = inner.x - shift;
        *self.xs.lock().unwrap_or_else(|e| e.into_inner()) = xs.iter().map(|x| left + x).collect();
        let top = inner.y + (inner.h - full.height) * 0.5;
        let line_h = full.height.max(size);
        ui.push_clip(Rect::new(
            rect.x + 1.0,
            rect.y,
            (rect.w - 2.0).max(0.0),
            rect.h,
        ));
        if focused && let Some(r) = self.selection() {
            let (a, b) = (xs[r.start], xs[r.end]);
            let band = Rect::new(left + a, top - 1.0, b - a, line_h + 2.0);
            ui.draw_background_rounded(band, 2.0, theme.text_selection);
        }
        if !shown.is_empty() {
            let baseline = Vec2::new(left, top + full.offset_y);
            ui.draw_text(shown, baseline, size, color);
        }
        let lit = theme.reduce_motion || self.blink < CARET_BLINK;
        if focused && lit && self.selection().is_none() {
            // On a half unit, so its edges stay sharp on a 2x screen.
            let x = ((left + caret_x) * 2.0).round() / 2.0;
            let caret = Rect::new(x, top - 1.0, CARET_W, line_h + 2.0);
            ui.draw_background(caret, theme.caret);
        }
        ui.pop_clip();
        // The tag and the unit, outside the text's clip.
        if !self.prefix.is_empty() {
            let m = ui
                .render()
                .measure_line(theme.font_strong, &self.prefix, affix_size);
            let x = rect.x + (PREFIX_W - m.width) * 0.5;
            let y = rect.y + (rect.h - m.height) * 0.5 + m.offset_y;
            let colour = if self.disabled {
                theme.button_text_disabled
            } else {
                self.prefix_color.unwrap_or(theme.text_secondary)
            };
            ui.draw_text_in(
                theme.font_strong,
                &self.prefix,
                Vec2::new(x, y),
                affix_size,
                colour,
            );
        }
        if !self.suffix.is_empty() {
            let m = ui.render().measure_line(None, &self.suffix, affix_size);
            let x = rect.x + rect.w - TEXT_INPUT_PADDING_H - suffix_w;
            let y = rect.y + (rect.h - m.height) * 0.5 + m.offset_y;
            ui.draw_text(
                &self.suffix,
                Vec2::new(x, y),
                affix_size,
                theme.text_placeholder,
            );
        }
    }
}

crate::control_node!(TextInput);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leading_icon_sits_inside_centred_and_moves_the_text() {
        let icon = IconImage::new(
            ember_servers::TextureId::new(1),
            Rect::new(0.0, 0.0, 16.0, 16.0),
        );
        let mut t = TextInput::new();
        t.set_rect(Rect::new(10.0, 20.0, 300.0, 36.0));
        assert_eq!(t.icon_rect(), None);
        let plain = t.inner(0.0);
        let mut t = t.with_icon(icon);
        t.set_rect(Rect::new(10.0, 20.0, 300.0, 36.0));
        let at = t.icon_rect().unwrap();
        assert_eq!(at, Rect::new(18.0, 30.0, ICON_SIZE, ICON_SIZE));
        assert_eq!(t.inner(0.0).x, plain.x + ICON_SIZE + ICON_GAP);
        assert_eq!(t.inner(0.0).x + t.inner(0.0).w, plain.x + plain.w);
    }

    fn typed(s: &str) -> TextInput {
        let mut t = TextInput::new();
        for ch in s.chars() {
            t.on_text_input(ch);
        }
        t
    }

    #[test]
    fn typing_inserts_at_the_caret_and_queues_changes() {
        let mut t = typed("hllo");
        assert_eq!(t.base().queued_signals(), 4);
        t.on_key_press(Key::Home);
        t.on_key_press(Key::Right);
        t.on_text_input('e');
        assert_eq!(t.text(), "hello");
        assert_eq!(t.caret(), 2);
    }

    #[test]
    fn backspace_and_delete_handle_multibyte_chars() {
        let mut t = typed("aé€b");
        t.on_key_press(Key::Left);
        t.on_key_press(Key::Backspace);
        assert_eq!(t.text(), "aéb");
        t.on_key_press(Key::Home);
        t.on_key_press(Key::Delete);
        assert_eq!(t.text(), "éb");
        t.on_key_press(Key::End);
        t.on_key_press(Key::Delete);
        assert_eq!(t.text(), "éb", "Delete at the end does nothing");
        assert_eq!(t.caret(), 2);
    }

    #[test]
    fn caret_stays_in_bounds() {
        let mut t = typed("ab");
        t.on_key_press(Key::Right);
        assert_eq!(t.caret(), 2);
        t.on_key_press(Key::Home);
        t.on_key_press(Key::Left);
        t.on_key_press(Key::Backspace);
        assert_eq!((t.caret(), t.text()), (0, "ab"));
    }

    const SHIFT: KeyMods = KeyMods {
        shift: true,
        command: false,
        alt: false,
    };
    const COMMAND: KeyMods = KeyMods {
        shift: false,
        command: true,
        alt: false,
    };
    const ALT: KeyMods = KeyMods {
        shift: false,
        command: false,
        alt: true,
    };

    #[test]
    fn shift_selects_and_typing_replaces_the_selection() {
        let mut t = typed("hello world");
        t.on_key(Key::Left, SHIFT);
        t.on_key(Key::Left, SHIFT);
        assert_eq!(t.selected_text(), "ld");
        assert_eq!(t.selection(), Some(9..11));
        t.on_text_input('X');
        assert_eq!(t.text(), "hello worX");
        assert_eq!(t.selection(), None);
        // Left with a selection goes to its start.
        t.on_key(Key::Home, SHIFT);
        t.on_key(Key::Right, KeyMods::default());
        assert_eq!(t.caret(), 10);
        t.on_key(Key::Home, KeyMods::default());
        t.on_key(Key::End, SHIFT);
        t.on_key(Key::Left, KeyMods::default());
        assert_eq!((t.caret(), t.selection()), (0, None));
    }

    #[test]
    fn select_all_then_backspace_clears_in_one_edit() {
        let mut t = typed("abc");
        let before = t.base().queued_signals();
        t.on_key(Key::A, COMMAND);
        assert_eq!(t.selected_text(), "abc");
        t.on_key(Key::Backspace, KeyMods::default());
        assert_eq!(t.text(), "");
        assert_eq!(t.base().queued_signals(), before + 1);
    }

    #[test]
    fn alt_jumps_and_erases_words() {
        let mut t = typed("one two  three");
        t.on_key(Key::Left, ALT);
        assert_eq!(t.caret(), 9);
        t.on_key(Key::Left, ALT);
        assert_eq!(t.caret(), 4);
        t.on_key(Key::Right, ALT);
        assert_eq!(t.caret(), 7);
        t.on_key(Key::End, KeyMods::default());
        t.on_key(Key::Backspace, ALT);
        assert_eq!(t.text(), "one two  ");
    }

    #[test]
    fn copy_gives_the_selection_and_cut_removes_it() {
        let mut t = typed("copy me");
        assert_eq!(t.copy_selection(false), None, "nothing selected");
        t.on_key(Key::Left, SHIFT);
        t.on_key(Key::Left, SHIFT);
        assert_eq!(t.copy_selection(false).as_deref(), Some("me"));
        assert_eq!(t.text(), "copy me");
        assert_eq!(t.copy_selection(true).as_deref(), Some("me"));
        assert_eq!(t.text(), "copy ");
    }

    #[test]
    fn a_paste_replaces_the_selection() {
        let mut t = typed("red car");
        t.on_key(Key::Home, KeyMods::default());
        t.on_key(Key::Right, SHIFT);
        t.on_key(Key::Right, SHIFT);
        t.on_key(Key::Right, SHIFT);
        t.on_paste("blue");
        assert_eq!(t.text(), "blue car");
        assert_eq!(t.caret(), 4);
    }

    #[test]
    fn the_pointer_places_the_caret_drags_a_selection_and_double_clicks_a_word() {
        let mut t = typed("ab cd");
        // As drawn: each character 10 wide from x = 100.
        *t.xs.lock().unwrap() = (0..=5).map(|i| 100.0 + 10.0 * i as f32).collect();
        t.on_mouse_down(MouseButton::Left, Vec2::new(112.0, 5.0));
        assert_eq!((t.caret(), t.selection()), (1, None));
        t.on_mouse_drag(Vec2::new(139.0, 5.0));
        assert_eq!(t.selected_text(), "b c");
        t.on_mouse_up(MouseButton::Left, Vec2::new(139.0, 5.0));
        assert_eq!(t.selected_text(), "b c", "kept after the release");
        t.on_double_click(Vec2::new(141.0, 5.0));
        assert_eq!(t.selected_text(), "cd");
    }

    #[test]
    fn focus_from_the_keyboard_selects_all_but_a_click_does_not() {
        let mut t = TextInput::new().with_text("name");
        t.on_focus();
        assert_eq!(t.selected_text(), "name");
        t.on_blur();
        assert_eq!(t.selection(), None);
        t.base_mut().pressed = true;
        t.on_focus();
        assert_eq!(t.selection(), None);
    }

    #[test]
    fn a_disabled_field_takes_no_focus_and_no_typing() {
        let mut t = TextInput::new().with_text("fixed").disabled();
        assert!(!t.focusable());
        t.on_text_input('x');
        t.on_key(Key::Backspace, KeyMods::default());
        assert_eq!(t.text(), "fixed");
    }

    #[test]
    fn the_caret_blinks_while_focused() {
        let mut t = TextInput::new();
        t.base_mut().focused = true;
        t.animate(CARET_BLINK + 0.01);
        assert!(t.blink >= CARET_BLINK, "hidden half");
        t.on_text_input('a');
        assert_eq!(t.blink, 0.0, "typing shows it again");
    }

    #[test]
    fn max_len_stops_typing() {
        let mut t = TextInput::new().with_max_len(3);
        for ch in "abcdef".chars() {
            t.on_text_input(ch);
        }
        assert_eq!(t.text(), "abc");
        assert_eq!(
            TextInput::new().with_max_len(2).with_text("xyz").text(),
            "xy"
        );
    }

    #[test]
    fn a_paste_is_one_edit_on_one_line_within_max_len() {
        let mut t = typed("ab").with_max_len(8);
        t.on_key_press(Key::Left);
        let before = t.base().queued_signals();
        t.on_paste("x\r\ny\tzé€!");
        assert_eq!(t.text(), "axyzé€!b");
        assert_eq!(t.caret(), 7);
        assert_eq!(t.base().queued_signals(), before + 1, "one TextChanged");
        t.on_paste("more");
        assert_eq!(t.text(), "axyzé€!b", "full");
    }
}
