//! One row of a settings card (v0.4 D7.7): its title, its description
//! wrapped under it, and its control at the right.
//!
//! ```text
//! │ Name                                         [ field          ] │
//! │ Shown in the window's title and the                             │
//! │ export's file name.                                             │
//! ```
//!
//! The row lays itself out, so the words get all the room the control
//! leaves: the control (its one child, a box the dialog fills) sits at
//! the right at its own width, or at [`SettingRow::control_w`] for a
//! field (shrunk on a narrow dialog), and the description wraps to what
//! is left. It wraps when it is measured, at the [`width`](SettingRow::width)
//! the dialog gives it, so the row asks for the height its lines take.

use super::atlas::editor_control;
use super::style::space;
use ember_core::math::Rect;
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::Mutex;

/// Room inside the row, left and right, and above and below.
pub const PAD_X: f32 = space::LG;
pub const PAD_Y: f32 = space::MD;
/// Between the words and the control.
pub const GAP: f32 = space::XXL;
/// Between the title and the description.
pub const DESC_GAP: f32 = space::STACK_GAP;
/// The description's line height (a type metric, off the spacing
/// scale: 13 px text needs more than 16).
pub const LINE_H: f32 = 18.0;
/// The title's and the description's steps of the theme's type scale.
pub const TITLE_ROLE: TextRole = TextRole::Heading;
pub const DESCRIPTION_ROLE: TextRole = TextRole::Secondary;
/// The least room the words keep: a wide control gives up width first.
const MIN_TEXT_W: f32 = 160.0;

/// The words' sizes, from the last measure.
#[derive(Debug, Clone, Default)]
struct Words {
    title_h: f32,
    space: f32,
    widths: Vec<f32>,
}

/// See the [module docs](self).
pub struct SettingRow {
    name: String,
    base: ControlBase,
    pub title: String,
    pub description: String,
    /// The width the row is laid out at (its card's), set by the dialog
    /// when it is placed; until then the room its parent offers.
    pub width: f32,
    /// The width a field-like control takes (a text field, two size
    /// fields), less when the row is narrow; `None`: the control's own.
    pub control_w: Option<f32>,
    /// The control at the top of the row, not in the middle.
    pub top: bool,
    words: Mutex<Words>,
    /// The control's rect, as last arranged.
    control: Rect,
}

impl SettingRow {
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: "SettingRow".into(),
            base: ControlBase::new(),
            title: title.into(),
            description: description.into(),
            width: 0.0,
            control_w: None,
            top: false,
            words: Mutex::new(Words::default()),
            control: Rect::default(),
        }
    }

    /// The control's width in a row `width` wide, when it wants `own`.
    pub fn control_width(&self, width: f32, own: f32) -> f32 {
        match self.control_w {
            Some(want) => {
                let room = (width - 2.0 * PAD_X - GAP - MIN_TEXT_W).max(0.0);
                want.min(room).max(own.min(want))
            }
            None => own,
        }
    }

    /// The room the words have in a row `width` wide whose control is
    /// `control` wide.
    pub fn text_width(width: f32, control: f32) -> f32 {
        let gap = if control > 0.0 { GAP } else { 0.0 };
        (width - 2.0 * PAD_X - gap - control).max(0.0)
    }

    /// The description cut into lines no wider than `max`, the words
    /// measured by `measure` (`space`: a space's width).
    pub fn lines(text: &str, max: f32, space: f32, measure: impl Fn(&str) -> f32) -> Vec<&str> {
        let mut lines = Vec::new();
        let mut start: Option<usize> = None;
        let mut end = 0;
        let mut width = 0.0;
        for (at, word) in word_spans(text) {
            let w = measure(word);
            match start {
                None => {
                    start = Some(at);
                    width = w;
                }
                Some(s) if width + space + w > max => {
                    lines.push(&text[s..end]);
                    start = Some(at);
                    width = w;
                }
                Some(_) => width += space + w,
            }
            end = at + word.len();
        }
        if let Some(s) = start {
            lines.push(&text[s..end]);
        }
        lines
    }

    /// How many lines the description takes at `max`, from the sizes of
    /// the last measure.
    fn line_count(&self, max: f32) -> usize {
        let words = self.words.lock().map(|w| w.clone()).unwrap_or_default();
        let mut iter = words.widths.iter();
        let Some(&first) = iter.next() else { return 0 };
        let mut n = 1;
        let mut width = first;
        for &w in iter {
            if width + words.space + w > max {
                n += 1;
                width = w;
            } else {
                width += words.space + w;
            }
        }
        n
    }

    /// The words' height: the title, and the description's lines.
    fn text_height(title_h: f32, lines: usize) -> f32 {
        if lines == 0 {
            title_h
        } else {
            title_h + DESC_GAP + lines as f32 * LINE_H
        }
    }

    /// Where the words start, in a row whose control is `control` high.
    fn text_top(&self, rect: Rect, text_h: f32, control_h: f32) -> f32 {
        let inner = rect.h - 2.0 * PAD_Y;
        // Beside a tall control (a grid of cards) the words stay at the
        // top; beside a field or a switch, in the middle.
        if self.top || control_h > text_h + space::LG {
            rect.y + PAD_Y
        } else {
            rect.y + PAD_Y + ((inner - text_h) * 0.5).max(0.0)
        }
    }
}

/// Each word of `text` with its byte offset.
fn word_spans(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(' ')
        .scan(0usize, |at, word| {
            let start = *at;
            *at += word.len() + 1;
            Some((start, word))
        })
        .filter(|(_, w)| !w.is_empty())
}

editor_control!(SettingRow, "EditorSettingRow");

impl Control for SettingRow {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    /// Measures the words (kept for [`measure_children`](Self::measure_children),
    /// which knows the control's width).
    fn measure(&self, available: Vec2, m: &Measure) -> Vec2 {
        let (title_size, title_font, _) = m.theme().text_style(TITLE_ROLE);
        let (size, font, _) = m.theme().text_style(DESCRIPTION_ROLE);
        let (strong, body) = (m.theme().font(title_font), m.theme().font(font));
        let title_h = m.text_in(&self.title, title_size, strong).y;
        let space = m.text_in("a a", size, body).x - m.text_in("aa", size, body).x;
        let widths = word_spans(&self.description)
            .map(|(_, w)| m.text_in(w, size, body).x)
            .collect();
        if let Ok(mut words) = self.words.lock() {
            *words = Words {
                title_h,
                space,
                widths,
            };
        }
        let width = if self.width > 0.0 {
            self.width
        } else {
            available.x
        };
        Vec2::new(width, 0.0).max(self.min_size())
    }

    fn measure_uses_available(&self) -> bool {
        self.width <= 0.0
    }

    fn measure_children(&self, own: Vec2, children: &[Vec2]) -> Vec2 {
        let width = own.x;
        let control = children.first().copied().unwrap_or(Vec2::ZERO);
        let cw = self.control_width(width, control.x);
        let lines = self.line_count(Self::text_width(width, cw));
        let title_h = self.words.lock().map(|w| w.title_h).unwrap_or(0.0);
        let h = Self::text_height(title_h, lines).max(control.y) + 2.0 * PAD_Y;
        Vec2::new(width, h).max(own)
    }

    fn arrange_children(&self, content: Rect, children: &[ChildLayout]) -> Option<Vec<Rect>> {
        Some(
            children
                .iter()
                .map(|c| {
                    let w = self.control_width(content.w, c.desired.x);
                    let h = c.desired.y.min(content.h - 2.0 * PAD_Y).max(0.0);
                    let x = content.x + content.w - PAD_X - w;
                    let y = if self.top {
                        content.y + PAD_Y
                    } else {
                        content.y + ((content.h - h) * 0.5).max(0.0)
                    };
                    Rect::new(x, y, w, h)
                })
                .collect(),
        )
    }

    fn children_arranged(&mut self, rects: &[Rect]) {
        self.control = rects.first().copied().unwrap_or_default();
    }

    fn wants_mouse(&self) -> bool {
        false
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let (title_size, title_font, title_color) = ui.theme().text_style(TITLE_ROLE);
        let (size, font, color) = ui.theme().text_style(DESCRIPTION_ROLE);
        let (strong, body) = (ui.theme().font(title_font), ui.theme().font(font));
        let control_w = if self.control.w > 0.0 {
            rect.x + rect.w - PAD_X - self.control.x
        } else {
            0.0
        };
        let max = Self::text_width(rect.w, control_w);
        let r = ui.render();
        let space =
            r.measure_line(body, "a a", size).width - r.measure_line(body, "aa", size).width;
        let lines = Self::lines(&self.description, max, space, |w| {
            r.measure_line(body, w, size).width
        });
        let title = r.measure_line(strong, &self.title, title_size);
        let line = r.measure_line(body, "Mg", size);
        let text_h = Self::text_height(title.height, lines.len());
        let x = rect.x + PAD_X;
        let mut y = self.text_top(rect, text_h, self.control.h);
        ui.draw_text_in(
            strong,
            &self.title,
            Vec2::new(x, y + title.offset_y),
            title_size,
            title_color,
        );
        y += title.height + DESC_GAP;
        let lead = ((LINE_H - line.height) * 0.5).max(0.0);
        for l in lines {
            ui.draw_text_in(body, l, Vec2::new(x, y + lead + line.offset_y), size, color);
            y += LINE_H;
        }
    }
}

ember_ui::control_node!(SettingRow);

#[cfg(test)]
mod tests {
    use super::*;

    fn ten(t: &str) -> f32 {
        t.chars().count() as f32 * 10.0
    }

    #[test]
    fn the_description_wraps_to_the_room_it_has() {
        let text = "Shown in the window's title";
        assert_eq!(SettingRow::lines(text, 1000.0, 10.0, ten), [text]);
        assert_eq!(
            SettingRow::lines(text, 120.0, 10.0, ten),
            ["Shown in the", "window's", "title"]
        );
        assert_eq!(
            SettingRow::lines(text, 160.0, 10.0, ten),
            ["Shown in the", "window's title"]
        );
        assert!(SettingRow::lines("", 100.0, 10.0, ten).is_empty());
        assert_eq!(
            SettingRow::lines("averyverylongword x", 50.0, 10.0, ten),
            ["averyverylongword", "x"]
        );
    }

    #[test]
    fn a_field_takes_its_width_until_the_words_need_the_room() {
        let mut row = SettingRow::new("Name", "");
        assert_eq!(row.control_width(800.0, 44.0), 44.0, "its own width");
        row.control_w = Some(320.0);
        assert_eq!(row.control_width(800.0, 120.0), 320.0);
        // 500 wide: 500 - 32 - 32 - 160 leaves 276 for the field.
        assert_eq!(row.control_width(500.0, 120.0), 276.0);
        // Never below what it needs.
        assert_eq!(row.control_width(300.0, 120.0), 120.0);
        assert_eq!(
            SettingRow::text_width(800.0, 320.0),
            800.0 - 32.0 - 32.0 - 320.0
        );
        assert_eq!(SettingRow::text_width(800.0, 0.0), 768.0);
    }
}
