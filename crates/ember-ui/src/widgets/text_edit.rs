//! `TextEdit`: a multi-line text editor for code (v0.3 E5, ADR-075).
//!
//! Line numbers in a gutter, Luau colouring (keywords, strings,
//! numbers, comments), a caret moved by arrows, Home / End, Page Up /
//! Down and clicks, auto-indent on Enter (one level more after `then`,
//! `do`, `function …(…)`, `else`, `repeat` and an open `{`), Tab and
//! Shift-free outdent with Backspace over an indent, undo / redo, find,
//! and lines underlined with an error.
//!
//! The editor [captures keys](Control::captures_keys): Tab, the arrows
//! and Enter reach it instead of moving focus. Every edit emits
//! [`TextChanged`] with the whole text.

use crate::{Control, ControlBase, Measure, TextChanged, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::{Key, MouseButton};
use glam::Vec2;
use std::sync::Mutex;

/// Space between the gutter and the text, and around the edges.
pub const TEXT_EDIT_PADDING: f32 = 6.0;
/// One indent level.
pub const INDENT: &str = "  ";

const KEYWORDS: &[&str] = &[
    "and", "break", "continue", "do", "else", "elseif", "end", "false", "for", "function", "if",
    "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// What a span of a line is, for colouring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Plain,
    Keyword,
    Str,
    Number,
    Comment,
}

/// Split one Luau line into coloured spans (byte ranges). A string
/// left open at the end of the line ends there; long strings and block
/// comments are coloured line by line as plain text after `--[[`.
pub fn tokens(line: &str) -> Vec<(Token, std::ops::Range<usize>)> {
    let bytes = line.as_bytes();
    let mut out: Vec<(Token, std::ops::Range<usize>)> = Vec::new();
    let mut push = |t: Token, r: std::ops::Range<usize>| {
        if r.is_empty() {
            return;
        }
        match out.last_mut() {
            Some((last, range)) if *last == t && range.end == r.start => range.end = r.end,
            _ => out.push((t, r)),
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'-' && bytes.get(i + 1) == Some(&b'-') {
            push(Token::Comment, i..bytes.len());
            break;
        }
        if c == b'"' || c == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != c {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(bytes.len());
            push(Token::Str, start..i);
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            push(Token::Number, start..i);
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let t = if KEYWORDS.contains(&word) {
                Token::Keyword
            } else {
                Token::Plain
            };
            push(t, start..i);
            continue;
        }
        // One character (a multi-byte one whole).
        let len = line[i..].chars().next().map_or(1, char::len_utf8);
        push(Token::Plain, i..i + len);
        i += len;
    }
    out
}

/// The indent Enter gives the line after `line`.
pub fn next_indent(line: &str) -> String {
    let lead: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let code = line.split("--").next().unwrap_or("").trim_end();
    let words: Vec<&str> = code
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let last = words.last().copied().unwrap_or("");
    let opens = matches!(last, "then" | "do" | "else" | "repeat")
        || code.ends_with('{')
        || code.ends_with('(')
        || (words.contains(&"function") && code.ends_with(')') && !words.contains(&"end"));
    if opens {
        format!("{lead}{INDENT}")
    } else {
        lead
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    lines: Vec<String>,
    caret: (usize, usize),
}

/// What draw measured, for clicks: the first line shown, the line
/// height, the text's left edge, and each shown line's character x
/// positions.
#[derive(Default)]
struct Layout {
    top: usize,
    line_h: f32,
    text_y: f32,
    xs: Vec<Vec<f32>>,
}

pub struct TextEdit {
    name: String,
    base: ControlBase,
    lines: Vec<String>,
    /// `(line, column in characters)`.
    caret: (usize, usize),
    /// The first line shown.
    pub scroll: usize,
    /// Wheel points not yet a whole line.
    wheel: f32,
    /// Lines with an error, and its message: underlined in red.
    pub errors: Vec<(usize, String)>,
    /// `None` = `Theme::font_size`.
    pub size: Option<f32>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The last edit was typing on this line: keep adding to its undo
    /// step.
    typing: Option<usize>,
    /// Lines that fit, from the last draw.
    visible_lines: Mutex<usize>,
    layout: Mutex<Layout>,
}

impl TextEdit {
    pub fn new() -> Self {
        Self {
            name: "TextEdit".into(),
            base: ControlBase::new(),
            lines: vec![String::new()],
            caret: (0, 0),
            scroll: 0,
            wheel: 0.0,
            errors: Vec::new(),
            size: None,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            visible_lines: Mutex::new(20),
            layout: Mutex::new(Layout::default()),
        }
    }

    pub fn with_text(mut self, text: &str) -> Self {
        self.set_text(text);
        self
    }

    /// The whole text, lines joined with `\n`.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// Replace the text (a file opened or reloaded): caret at the top,
    /// undo history cleared. Emits nothing.
    pub fn set_text(&mut self, text: &str) {
        self.lines = text.split('\n').map(str::to_string).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.caret = (0, 0);
        self.scroll = 0;
        self.undo.clear();
        self.redo.clear();
        self.typing = None;
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// `(line, column)`, both from 0, the column in characters.
    pub fn caret(&self) -> (usize, usize) {
        self.caret
    }

    /// Put the caret at `(line, column)` (clamped) and show it.
    pub fn set_caret(&mut self, line: usize, col: usize) {
        let line = line.min(self.lines.len() - 1);
        self.caret = (line, col.min(char_len(&self.lines[line])));
        self.typing = None;
        self.show_caret();
    }

    /// Find `needle` after the caret (wrapping round): the caret moves
    /// to the end of the match. `false` when the text has none.
    pub fn find_next(&mut self, needle: &str) -> bool {
        if needle.is_empty() {
            return false;
        }
        let n = self.lines.len();
        let (line, col) = self.caret;
        for step in 0..=n {
            let l = (line + step) % n;
            let text = &self.lines[l];
            let from = if step == 0 { byte_at(text, col) } else { 0 };
            let hit = text
                .get(from..)
                .and_then(|rest| rest.find(needle))
                .map(|at| at + from)
                .or_else(|| (step == n).then(|| text.find(needle)).flatten());
            if let Some(at) = hit {
                let end = text[..at + needle.len()].chars().count();
                self.set_caret(l, end);
                return true;
            }
        }
        false
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(s);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(s);
        true
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            caret: self.caret,
        }
    }

    fn restore(&mut self, s: Snapshot) {
        self.lines = s.lines;
        self.caret = s.caret;
        self.typing = None;
        self.show_caret();
        self.changed();
    }

    /// Save an undo step before an edit (typing on one line is one step).
    fn before_edit(&mut self, typing: bool) {
        if !(typing && self.typing == Some(self.caret.0)) {
            self.undo.push(self.snapshot());
            if self.undo.len() > 500 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing = typing.then_some(self.caret.0);
    }

    fn changed(&mut self) {
        let text = self.text();
        self.base.emit(move |input| TextChanged { input, text });
    }

    fn line(&self) -> &String {
        &self.lines[self.caret.0]
    }

    fn insert(&mut self, s: &str) {
        let (l, c) = self.caret;
        let at = byte_at(&self.lines[l], c);
        self.lines[l].insert_str(at, s);
        self.caret.1 += s.chars().count();
    }

    fn newline(&mut self) {
        self.before_edit(false);
        let (l, c) = self.caret;
        let at = byte_at(&self.lines[l], c);
        let rest = self.lines[l].split_off(at);
        let indent = next_indent(&self.lines[l]);
        let rest = rest.trim_start_matches([' ', '\t']).to_string();
        // Closing a block on its own line: one level less.
        let indent = if rest.starts_with("end") || rest.starts_with('}') || rest.starts_with("else")
        {
            indent.strip_suffix(INDENT).unwrap_or(&indent).to_string()
        } else {
            indent
        };
        self.lines.insert(l + 1, format!("{indent}{rest}"));
        self.caret = (l + 1, indent.chars().count());
        self.changed();
    }

    fn backspace(&mut self) {
        let (l, c) = self.caret;
        if c == 0 && l == 0 {
            return;
        }
        self.before_edit(false);
        if c == 0 {
            let line = self.lines.remove(l);
            let prev = char_len(&self.lines[l - 1]);
            self.lines[l - 1].push_str(&line);
            self.caret = (l - 1, prev);
        } else {
            // Over an indent: back one level.
            let lead = &self.lines[l][..byte_at(&self.lines[l], c)];
            let n = if lead.chars().all(|ch| ch == ' ') && c >= INDENT.len() {
                INDENT.len()
                    - (c % INDENT.len()).min(INDENT.len() - 1) * usize::from(c % INDENT.len() != 0)
            } else {
                1
            };
            let n = n.clamp(1, c);
            let from = byte_at(&self.lines[l], c - n);
            let to = byte_at(&self.lines[l], c);
            self.lines[l].replace_range(from..to, "");
            self.caret.1 = c - n;
        }
        self.changed();
    }

    fn delete(&mut self) {
        let (l, c) = self.caret;
        let len = char_len(&self.lines[l]);
        if c == len && l + 1 == self.lines.len() {
            return;
        }
        self.before_edit(false);
        if c == len {
            let next = self.lines.remove(l + 1);
            self.lines[l].push_str(&next);
        } else {
            let from = byte_at(&self.lines[l], c);
            let to = byte_at(&self.lines[l], c + 1);
            self.lines[l].replace_range(from..to, "");
        }
        self.changed();
    }

    fn move_caret(&mut self, line: isize, col: isize) {
        let (l, c) = self.caret;
        if line != 0 {
            let l = (l as isize + line).clamp(0, self.lines.len() as isize - 1) as usize;
            self.caret = (l, c.min(char_len(&self.lines[l])));
        } else if col < 0 && c == 0 && l > 0 {
            self.caret = (l - 1, char_len(&self.lines[l - 1]));
        } else if col > 0 && c == char_len(self.line()) && l + 1 < self.lines.len() {
            self.caret = (l + 1, 0);
        } else {
            let len = char_len(self.line()) as isize;
            self.caret.1 = (c as isize + col).clamp(0, len) as usize;
        }
        self.typing = None;
        self.show_caret();
    }

    /// Scroll so the caret's line is shown.
    fn show_caret(&mut self) {
        let shown = (*self.visible_lines.lock().unwrap_or_else(|e| e.into_inner())).max(1);
        let l = self.caret.0;
        if l < self.scroll {
            self.scroll = l;
        } else if l >= self.scroll + shown {
            self.scroll = l + 1 - shown;
        }
    }
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map_or(s.len(), |(b, _)| b)
}

impl Default for TextEdit {
    fn default() -> Self {
        Self::new()
    }
}

crate::widgets::ui_object!(TextEdit, "TextEdit", ["text", "size"]);

impl TextEdit {
    fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
        Some(match key {
            "text" => ember_core::Variant::String(self.text()),
            "size" => crate::props::opt_float(self.size),
            _ => return None,
        })
    }
    fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
        match (key, v) {
            ("text", ember_core::Variant::String(s)) => {
                self.set_text(s);
                true
            }
            ("size", _) => crate::props::put_opt_float(&mut self.size, v),
            _ => false,
        }
    }
    fn own_hint(&self, _key: &str) -> ember_scene::PropertyHint {
        ember_scene::PropertyHint::None
    }
}

const KEYWORD: Color = Color::new(0.80, 0.55, 0.95, 1.0);
const STRING: Color = Color::new(0.60, 0.85, 0.50, 1.0);
const NUMBER: Color = Color::new(0.95, 0.70, 0.40, 1.0);
const COMMENT: Color = Color::new(0.50, 0.55, 0.60, 1.0);
const ERROR: Color = Color::new(0.95, 0.35, 0.30, 1.0);

impl Control for TextEdit {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, _m: &Measure) -> Vec2 {
        self.min_size()
    }

    fn focusable(&self) -> bool {
        true
    }

    fn captures_text(&self) -> bool {
        true
    }

    fn captures_keys(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, ch: char) {
        self.before_edit(true);
        self.insert(&ch.to_string());
        self.show_caret();
        self.changed();
    }

    /// Pasted text goes in as it is, line breaks included, as one undo
    /// step (no indent is added).
    fn on_paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text: String = text
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect();
        if text.is_empty() {
            return;
        }
        self.before_edit(false);
        let (l, c) = self.caret;
        let at = byte_at(&self.lines[l], c);
        let rest = self.lines[l].split_off(at);
        let mut parts = text.split('\n');
        self.lines[l].push_str(parts.next().unwrap_or_default());
        let mut line = l;
        for part in parts {
            line += 1;
            self.lines.insert(line, part.to_string());
        }
        self.caret = (line, self.lines[line].chars().count());
        self.lines[line].push_str(&rest);
        self.show_caret();
        self.changed();
    }

    fn on_activate(&mut self) {
        self.newline();
        self.show_caret();
    }

    fn on_key_press(&mut self, key: Key) {
        let page = (*self.visible_lines.lock().unwrap_or_else(|e| e.into_inner())).max(1) as isize;
        match key {
            Key::Left => self.move_caret(0, -1),
            Key::Right => self.move_caret(0, 1),
            Key::Up => self.move_caret(-1, 0),
            Key::Down => self.move_caret(1, 0),
            Key::PageUp => self.move_caret(-page, 0),
            Key::PageDown => self.move_caret(page, 0),
            Key::Home => {
                // First to the code, then to the very start.
                let lead = self
                    .line()
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .count();
                self.caret.1 = if self.caret.1 == lead { 0 } else { lead };
                self.typing = None;
            }
            Key::End => {
                self.caret.1 = char_len(self.line());
                self.typing = None;
            }
            Key::Enter => {
                self.newline();
                self.show_caret();
            }
            Key::Tab => {
                self.before_edit(false);
                self.insert(INDENT);
                self.changed();
            }
            Key::Backspace => self.backspace(),
            Key::Delete => self.delete(),
            _ => {}
        }
    }

    /// Three lines a wheel notch; a trackpad's points add up to lines.
    fn on_mouse_wheel(&mut self, delta: f32) {
        self.wheel += delta / (ember_input::NOTCH_POINTS / 3.0);
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        let last = self.lines.len().saturating_sub(1);
        let to = self.scroll as f32 - lines;
        self.scroll = (to.max(0.0) as usize).min(last);
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        let (line, col) = {
            let l = self.layout.lock().unwrap_or_else(|e| e.into_inner());
            if l.line_h <= 0.0 {
                return;
            }
            let row = ((pos.y - l.text_y) / l.line_h).floor().max(0.0) as usize;
            let line = (l.top + row).min(self.lines.len() - 1);
            let col =
                l.xs.get(row)
                    .map(|xs| {
                        xs.windows(2)
                            .position(|w| pos.x < (w[0] + w[1]) / 2.0)
                            .unwrap_or(xs.len().saturating_sub(1))
                    })
                    .unwrap_or(0);
            (line, col)
        };
        self.caret = (line, col.min(char_len(&self.lines[line])));
        self.typing = None;
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let theme = ui.theme().clone();
        let size = self.size.unwrap_or(theme.font_size);
        let radius = theme.corner_radius;
        ui.draw_background_rounded(rect, radius, theme.field_bg);
        let focused = ui.is_focused();
        ui.draw_border_rounded(
            rect,
            radius,
            if focused { 2.0 } else { 1.0 },
            if focused {
                theme.focus_border
            } else {
                theme.field_border
            },
        );
        let m = ui.render().measure_text("Mg", size);
        let line_h = (m.height * 1.35).max(size * 1.2);
        let digits = self.lines.len().to_string().len().max(2);
        let gutter =
            ui.render().measure_text(&"0".repeat(digits), size).width + 2.0 * TEXT_EDIT_PADDING;
        let inner_h = (rect.h - 2.0 * TEXT_EDIT_PADDING).max(0.0);
        let shown = ((inner_h / line_h).floor() as usize).max(1);
        *self.visible_lines.lock().unwrap_or_else(|e| e.into_inner()) = shown;
        let text_x = rect.x + gutter + TEXT_EDIT_PADDING;
        let text_y = rect.y + TEXT_EDIT_PADDING;
        // Inside the border, so rounded with what is left of its corner.
        ui.draw_background_rounded(
            Rect::new(rect.x + 1.0, rect.y + 1.0, gutter, (rect.h - 2.0).max(0.0)),
            (radius - 1.0).max(0.0),
            Color::new(0.0, 0.0, 0.0, 0.18),
        );
        ui.push_clip(Rect::new(rect.x, rect.y, rect.w, rect.h));
        let mut xs_all = Vec::new();
        for (row, l) in (self.scroll..self.lines.len()).take(shown).enumerate() {
            let y = text_y + row as f32 * line_h;
            let text = &self.lines[l];
            let baseline = y + (line_h - m.height) / 2.0 + m.offset_y;
            // Line number, right-aligned.
            let num = (l + 1).to_string();
            let w = ui.render().measure_text(&num, size).width;
            let error = self.errors.iter().any(|(e, _)| *e == l);
            let colour = if error {
                ERROR
            } else if l == self.caret.0 {
                theme.text
            } else {
                theme.text_dim
            };
            ui.draw_text(
                &num,
                Vec2::new(rect.x + gutter - TEXT_EDIT_PADDING - w, baseline),
                size,
                colour,
            );
            if l == self.caret.0 && focused {
                ui.draw_background(
                    Rect::new(
                        text_x - 2.0,
                        y,
                        (rect.w - gutter - TEXT_EDIT_PADDING).max(0.0),
                        line_h,
                    ),
                    Color::new(1.0, 1.0, 1.0, 0.04),
                );
            }
            // Character positions (for the caret and clicks). Inside a
            // word, each is the width of the word up to it, as the font
            // draws it (kerning included); a space is a fixed width. Words
            // are drawn one by one at these positions, so a coloured span
            // never drifts from the text around it.
            let space_w = m.width / 4.0;
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let mut xs = Vec::with_capacity(chars.len() + 1);
            xs.push(text_x);
            let mut x = text_x;
            let mut word: Option<(usize, f32)> = None; // (byte start, x)
            for &(at, ch) in &chars {
                if ch == ' ' || ch == '\t' {
                    word = None;
                    x += space_w;
                } else {
                    let (start, x0) = *word.get_or_insert((at, x));
                    let end = at + ch.len_utf8();
                    x = x0 + ui.render().measure_text(&text[start..end], size).width;
                }
                xs.push(x);
            }
            for (token, range) in tokens(text) {
                let colour = match token {
                    Token::Plain => theme.text,
                    Token::Keyword => KEYWORD,
                    Token::Str => STRING,
                    Token::Number => NUMBER,
                    Token::Comment => COMMENT,
                };
                let mut i = text[..range.start].chars().count();
                for piece in text[range].split_inclusive([' ', '\t']) {
                    let run = piece.trim_end_matches([' ', '\t']);
                    if !run.is_empty() {
                        ui.draw_text(run, Vec2::new(xs[i], baseline), size, colour);
                    }
                    i += piece.chars().count();
                }
            }
            if error {
                let end = *xs.last().unwrap_or(&text_x);
                ui.draw_background(
                    Rect::new(text_x, y + line_h - 2.0, (end - text_x).max(8.0), 1.5),
                    ERROR,
                );
            }
            if focused && l == self.caret.0 {
                let cx = xs.get(self.caret.1).copied().unwrap_or(x);
                ui.draw_background(Rect::new(cx, y + 2.0, 1.5, line_h - 4.0), theme.text);
            }
            xs_all.push(xs);
        }
        *self.layout.lock().unwrap_or_else(|e| e.into_inner()) = Layout {
            top: self.scroll,
            line_h,
            text_y,
            xs: xs_all,
        };
    }
}

crate::control_node!(TextEdit);

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(e: &mut TextEdit, s: &str) {
        for ch in s.chars() {
            if ch == '\n' {
                e.on_key_press(Key::Enter);
            } else {
                e.on_text_input(ch);
            }
        }
    }

    #[test]
    fn a_paste_keeps_its_lines_as_one_undo_step() {
        let mut e = TextEdit::new().with_text("if x then end");
        e.set_caret(0, 10);
        e.on_paste("print(1)\r\n  print(2)\n");
        assert_eq!(e.text(), "if x then print(1)\n  print(2)\nend");
        assert_eq!(e.caret(), (2, 0));
        assert!(e.undo());
        assert_eq!(e.text(), "if x then end");
    }

    #[test]
    fn typing_lines_and_auto_indent() {
        let mut e = TextEdit::new();
        typed(&mut e, "function ready(self)\nprint(1)\nend");
        assert_eq!(e.text(), "function ready(self)\n  print(1)\n  end");
        // `end` typed then Enter on a fresh line before it outdents.
        let mut e = TextEdit::new().with_text("if x then");
        e.set_caret(0, 9);
        e.on_key_press(Key::Enter);
        assert_eq!(e.text(), "if x then\n  ");
        assert_eq!(e.caret(), (1, 2));
        e.on_key_press(Key::Backspace);
        assert_eq!(e.caret(), (1, 0), "Backspace over an indent takes a level");
        let mut e = TextEdit::new().with_text("if x then end");
        e.set_caret(0, 10);
        e.on_key_press(Key::Enter);
        assert_eq!(e.text(), "if x then \nend");
    }

    #[test]
    fn caret_moves_and_joins_lines() {
        let mut e = TextEdit::new().with_text("ab\ncd");
        e.set_caret(1, 0);
        e.on_key_press(Key::Left);
        assert_eq!(e.caret(), (0, 2));
        e.on_key_press(Key::Delete);
        assert_eq!(e.text(), "abcd");
        e.on_key_press(Key::Backspace);
        assert_eq!(e.text(), "acd");
        e.on_key_press(Key::End);
        e.on_key_press(Key::Right);
        assert_eq!(e.caret(), (0, 3), "end of the text");
        let mut e = TextEdit::new().with_text("  x = 1");
        e.on_key_press(Key::End);
        e.on_key_press(Key::Home);
        assert_eq!(e.caret(), (0, 2), "to the code first");
        e.on_key_press(Key::Home);
        assert_eq!(e.caret(), (0, 0));
    }

    #[test]
    fn undo_groups_typing_on_a_line() {
        let mut e = TextEdit::new();
        typed(&mut e, "abc");
        e.on_key_press(Key::Enter);
        typed(&mut e, "de");
        assert!(e.undo());
        assert_eq!(e.text(), "abc\n");
        assert!(e.undo());
        assert_eq!(e.text(), "abc");
        assert!(e.undo());
        assert_eq!(e.text(), "");
        assert!(!e.undo());
        assert!(e.redo());
        assert_eq!(e.text(), "abc");
        assert_eq!(e.base().queued_signals(), 10, "every edit and undo says so");
    }

    #[test]
    fn find_wraps_round() {
        let mut e = TextEdit::new().with_text("speed = 1\nlocal speed\nx");
        assert!(e.find_next("speed"));
        assert_eq!(e.caret(), (0, 5));
        assert!(e.find_next("speed"));
        assert_eq!(e.caret(), (1, 11));
        assert!(e.find_next("speed"));
        assert_eq!(e.caret(), (0, 5), "wrapped");
        assert!(!e.find_next("nope"));
    }

    #[test]
    fn luau_tokens() {
        let t = tokens("local x = \"a -- b\" + 12 -- note");
        let kinds: Vec<_> = t.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            kinds,
            [
                Token::Keyword,
                Token::Plain,
                Token::Str,
                Token::Plain,
                Token::Number,
                Token::Plain,
                Token::Comment
            ]
        );
        assert_eq!(
            &"local x = \"a -- b\" + 12 -- note"[t[2].1.clone()],
            "\"a -- b\""
        );
        assert_eq!(next_indent("  for i = 1, 3 do"), "    ");
        assert_eq!(next_indent("  local t = {"), "    ");
        assert_eq!(next_indent("  x = 1 -- then"), "  ");
        assert_eq!(next_indent("function M.go(a)"), "  ");
        assert_eq!(next_indent("local f = function() end"), "");
    }
}
