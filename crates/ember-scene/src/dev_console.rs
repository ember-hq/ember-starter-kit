//! The player's dev console (v0.4 D2, ADR-098): Luau typed into the
//! running game, over it, in a run of `ember-player` (and in an export
//! whose `game.eproject` turns it on).
//!
//! [`SceneLoop::with_dev_console`](crate::SceneLoop::with_dev_console)
//! gives the loop one. The key under Escape (`` ` `` on a US layout,
//! `²` on a French PC) or F1 opens and closes it; while it is open the
//! keys are its own, never the game's: Enter runs the line
//! ([`NodeTree::run_console`](crate::NodeTree::run_console)), Up and
//! Down go through the lines typed before, Escape closes it.

use crate::ConsoleReply;
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::{Input, Key};
use ember_servers::{Camera2d, RenderingServer};
use glam::Vec2;

/// Lines kept on screen and in the history.
const KEEP: usize = 200;
const HISTORY: usize = 100;
/// The text's size and line height, in window pixels.
const SIZE: f32 = 16.0;
const LINE: f32 = 20.0;
/// The part of the window it covers, from the top.
const COVER: f32 = 0.45;

const BACK: Color = Color::new(0.05, 0.06, 0.08, 0.88);
const TEXT: Color = Color::new(0.9, 0.9, 0.92, 1.0);
const DIM: Color = Color::new(0.6, 0.62, 0.68, 1.0);
const VALUE: Color = Color::new(0.62, 0.82, 0.98, 1.0);
const ERROR: Color = Color::new(1.0, 0.45, 0.4, 1.0);
const PROMPT: Color = Color::new(1.0, 0.6, 0.25, 1.0);

/// The dev console's state: open or not, the line being typed, what
/// came before.
#[derive(Debug, Clone, Default)]
pub struct DevConsole {
    pub open: bool,
    /// The line being typed, and the caret in characters.
    pub line: String,
    caret: usize,
    /// Lines typed, oldest first.
    pub history: Vec<String>,
    /// The history line shown (from the newest) and the typing it hid.
    browsing: Option<(usize, String)>,
    /// What is shown above the line, oldest first.
    pub lines: Vec<(String, Color)>,
}

impl DevConsole {
    pub fn new() -> Self {
        Self {
            lines: vec![(
                "Dev console: Luau in the running game. help() lists the helpers; Escape closes."
                    .into(),
                DIM,
            )],
            ..Self::default()
        }
    }

    /// Read this frame's keys: the toggle key opens or closes it; while
    /// open, typing, editing and Enter go to it, and `input` keeps no
    /// keys, text or pad buttons for the game. Returns the lines to run.
    pub fn take_input(&mut self, input: &mut Input) -> Vec<String> {
        let toggle = input.is_key_pressed(Key::Backquote) || input.is_key_pressed(Key::F1);
        if toggle {
            self.open = !self.open;
            clear_keys(input);
            return Vec::new();
        }
        if !self.open {
            return Vec::new();
        }
        let mut run = Vec::new();
        for ch in input.chars_typed.iter().filter(|c| !c.is_control()) {
            self.insert(&ch.to_string());
        }
        if let Some(text) = &input.pasted {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            self.insert(&text);
        }
        for &key in &input.keys_pressed {
            match key {
                Key::Escape => self.open = false,
                Key::Enter => {
                    let line = std::mem::take(&mut self.line);
                    self.caret = 0;
                    self.browsing = None;
                    if !line.trim().is_empty() {
                        run.push(line.trim().to_string());
                    }
                }
                Key::Backspace if self.caret > 0 => {
                    self.caret -= 1;
                    let at = self.byte(self.caret);
                    self.line.remove(at);
                }
                Key::Delete if self.caret < self.len() => {
                    let at = self.byte(self.caret);
                    self.line.remove(at);
                }
                Key::Left => self.caret = self.caret.saturating_sub(1),
                Key::Right => self.caret = (self.caret + 1).min(self.len()),
                Key::Home => self.caret = 0,
                Key::End => self.caret = self.len(),
                Key::Up => self.browse(true),
                Key::Down => self.browse(false),
                _ => {}
            }
        }
        clear_keys(input);
        run
    }

    /// Note `line` and what it gave.
    pub fn record(&mut self, line: &str, reply: &ConsoleReply) {
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
        self.lines.push((format!("› {line}"), TEXT));
        self.lines
            .extend(reply.printed.iter().map(|p| (format!("  {p}"), DIM)));
        self.lines
            .extend(reply.value.iter().map(|v| (format!("  {v}"), VALUE)));
        self.lines
            .extend(reply.error.iter().map(|e| (format!("  × {e}"), ERROR)));
        if self.lines.len() > KEEP {
            let extra = self.lines.len() - KEEP;
            self.lines.drain(..extra);
        }
    }

    /// Draw it over the top of a `window`-sized screen, in window
    /// pixels, if it is open.
    pub fn draw(&self, r: &mut dyn RenderingServer, window: Vec2) {
        if !self.open {
            return;
        }
        r.set_camera(Camera2d::IDENTITY);
        let h = (window.y * COVER).max(LINE * 3.0).min(window.y);
        r.draw_rect(Rect::new(0.0, 0.0, window.x, h), BACK);
        r.draw_rect(Rect::new(0.0, h - 1.0, window.x, 1.0), PROMPT);
        let pad = 10.0;
        let prompt_y = h - pad - 4.0;
        r.draw_text("›", Vec2::new(pad, prompt_y), SIZE, PROMPT);
        let x = pad + 16.0;
        r.draw_text(&self.line, Vec2::new(x, prompt_y), SIZE, TEXT);
        let before: String = self.line.chars().take(self.caret).collect();
        let caret_x = x + r.measure_text(&before, SIZE).width;
        r.draw_rect(
            Rect::new(caret_x, prompt_y - SIZE + 2.0, 1.5, SIZE + 2.0),
            TEXT,
        );
        let mut y = prompt_y - LINE - 4.0;
        for (text, color) in self.lines.iter().rev() {
            if y < SIZE {
                break;
            }
            r.draw_text(text, Vec2::new(pad, y), SIZE, *color);
            y -= LINE;
        }
    }

    fn len(&self) -> usize {
        self.line.chars().count()
    }

    fn byte(&self, i: usize) -> usize {
        self.line
            .char_indices()
            .nth(i)
            .map_or(self.line.len(), |(b, _)| b)
    }

    fn insert(&mut self, text: &str) {
        let at = self.byte(self.caret);
        self.line.insert_str(at, text);
        self.caret += text.chars().count();
    }

    fn browse(&mut self, older: bool) {
        let n = self.history.len();
        if n == 0 {
            return;
        }
        let at = match (&self.browsing, older) {
            (None, true) => Some(0),
            (None, false) => return,
            (Some((i, _)), true) => Some((*i + 1).min(n - 1)),
            (Some((0, _)), false) => None,
            (Some((i, _)), false) => Some(i - 1),
        };
        let typed = match self.browsing.take() {
            Some((_, typed)) => typed,
            None => self.line.clone(),
        };
        match at {
            Some(i) => {
                self.line = self.history[n - 1 - i].clone();
                self.browsing = Some((i, typed));
            }
            None => self.line = typed,
        }
        self.caret = self.len();
    }
}

/// `input` with no keys, typed text or pad buttons left for the game.
fn clear_keys(input: &mut Input) {
    input.keys_pressed.clear();
    input.keys_down.clear();
    input.keys_released.clear();
    input.chars_typed.clear();
    input.ctrl_chars.clear();
    input.pasted = None;
    input.gamepad_pressed.clear();
    input.gamepad_down.clear();
    input.gamepad_released.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(keys: &[Key]) -> Input {
        Input {
            keys_pressed: keys.to_vec(),
            keys_down: keys.to_vec(),
            ..Input::default()
        }
    }

    #[test]
    fn the_key_opens_it_and_then_the_keys_are_its_own() {
        let mut c = DevConsole::new();
        let mut i = keys(&[Key::Space]);
        assert!(c.take_input(&mut i).is_empty());
        assert_eq!(i.keys_pressed, [Key::Space], "closed: the game's keys");
        let mut i = keys(&[Key::Backquote]);
        i.chars_typed = vec!['`'];
        c.take_input(&mut i);
        assert!(c.open);
        assert!(i.chars_typed.is_empty() && c.line.is_empty());
        let mut i = keys(&[Key::Space]);
        i.chars_typed = "1 + 1".chars().collect();
        assert!(c.take_input(&mut i).is_empty());
        assert!(i.keys_pressed.is_empty(), "open: none for the game");
        assert_eq!(c.line, "1 + 1");
        let mut i = keys(&[Key::Backspace, Key::Enter]);
        assert_eq!(c.take_input(&mut i), ["1 +"]);
        assert!(c.line.is_empty());
        c.record("1 +", &ConsoleReply::failed("console:1: oops"));
        let mut i = keys(&[Key::Up]);
        c.take_input(&mut i);
        assert_eq!(c.line, "1 +");
        let mut i = keys(&[Key::Escape]);
        c.take_input(&mut i);
        assert!(!c.open);
    }
}
