//! Keys named by the letter they type (v0.4.2): what an app's shortcuts
//! want, where a game wants the physical key.
//!
//! [`Key`] is the physical key: `Key::W` is the key right of Tab, which
//! types `z` on a French AZERTY keyboard. A game wants that (its four
//! movement keys stay under the left hand); an app's shortcut does not
//! (Cmd+Z is the key that types `z`). The layout is learned from typing:
//! a frame with one letter key pressed and one character typed tells
//! which letter that key types. A shortcut press teaches its own key
//! (Cmd+Z on macOS types `z`, Ctrl+Z elsewhere types `\u{1a}`), so the
//! first press is already right.

use crate::{Input, Key};
use std::collections::HashMap;

/// What each physical key types, as learned ([`learn`](Self::learn)).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeyLayout {
    typed: HashMap<Key, Key>,
}

/// The physical keys of a frame whose keys were renamed by a
/// [`KeyLayout`], for whatever wants them back (a game played inside
/// an app): [`Input::physical_keys`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhysicalKeys {
    pub pressed: Vec<Key>,
    pub down: Vec<Key>,
    pub released: Vec<Key>,
}

impl KeyLayout {
    pub fn new() -> Self {
        Self::default()
    }

    /// The key named by what `key` types: itself until learned.
    pub fn letter(&self, key: Key) -> Key {
        self.typed.get(&key).copied().unwrap_or(key)
    }

    /// Learn from a frame: one key a letter or a mark can come from,
    /// pressed with one character typed.
    pub fn learn(&mut self, input: &Input) {
        let mut keys = input.keys_pressed.iter().filter(|k| learnable(**k));
        let (Some(&key), None) = (keys.next(), keys.next()) else {
            return;
        };
        let typed: Vec<Key> = input
            .chars_typed
            .iter()
            .chain(&input.ctrl_chars)
            .filter_map(|&c| key_for(c))
            .collect();
        if let [named] = typed[..] {
            if named == key {
                self.typed.remove(&key);
            } else {
                self.typed.insert(key, named);
            }
        }
    }

    /// Learn from `input`, then rename its keys by what they type. The
    /// physical ones are kept in [`Input::physical`].
    pub fn apply(&mut self, input: &mut Input) {
        self.learn(input);
        if self.typed.is_empty() {
            return;
        }
        let rename = |keys: &[Key]| keys.iter().map(|&k| self.letter(k)).collect::<Vec<_>>();
        let physical = PhysicalKeys {
            pressed: std::mem::take(&mut input.keys_pressed),
            down: std::mem::take(&mut input.keys_down),
            released: std::mem::take(&mut input.keys_released),
        };
        input.keys_pressed = rename(&physical.pressed);
        input.keys_down = rename(&physical.down);
        input.keys_released = rename(&physical.released);
        input.physical = Some(Box::new(physical));
    }
}

/// Keys that type a letter or a mark on some layout.
fn learnable(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        A | B
            | C
            | D
            | E
            | F
            | G
            | H
            | I
            | J
            | K
            | L
            | M
            | N
            | O
            | P
            | Q
            | R
            | S
            | T
            | U
            | V
            | W
            | X
            | Y
            | Z
            | Num0
            | Num1
            | Num2
            | Num3
            | Num4
            | Num5
            | Num6
            | Num7
            | Num8
            | Num9
            | Semicolon
            | Comma
            | Minus
            | Equal
    )
}

/// The key a typed character names: a letter in either case, a control
/// character (`\u{1}` is Ctrl+A), or a mark the shortcuts use.
fn key_for(c: char) -> Option<Key> {
    use Key::*;
    const LETTERS: [Key; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    let c = match c as u32 {
        1..=26 => char::from(b'a' + (c as u8) - 1),
        _ => c.to_ascii_lowercase(),
    };
    match c {
        'a'..='z' => Some(LETTERS[(c as u8 - b'a') as usize]),
        ',' => Some(Comma),
        ';' => Some(Semicolon),
        '-' => Some(Minus),
        '=' => Some(Equal),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(pressed: &[Key], chars: &[char], ctrl: &[char]) -> Input {
        Input {
            keys_pressed: pressed.to_vec(),
            keys_down: pressed.to_vec(),
            chars_typed: chars.to_vec(),
            ctrl_chars: ctrl.to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn a_shortcut_follows_the_letter_its_key_types() {
        let mut layout = KeyLayout::new();
        // AZERTY on macOS: Cmd + the key right of Tab types `z`.
        let mut cmd_z = frame(&[Key::LeftSuper, Key::W], &['z'], &[]);
        cmd_z.keys_down.insert(0, Key::LeftSuper);
        layout.apply(&mut cmd_z);
        assert!(cmd_z.is_key_pressed(Key::Z) && !cmd_z.is_key_pressed(Key::W));
        assert!(cmd_z.is_key_down(Key::LeftSuper), "modifiers stay");
        let physical = cmd_z.physical.as_ref().unwrap();
        assert!(physical.pressed.contains(&Key::W));
        // Windows: Ctrl+Z types a control character.
        let mut layout = KeyLayout::new();
        let mut ctrl_a = frame(&[Key::LeftControl, Key::Q], &[], &['\u{1}']);
        layout.apply(&mut ctrl_a);
        assert!(ctrl_a.is_key_pressed(Key::A));
    }

    #[test]
    fn what_was_learned_holds_until_typing_says_otherwise() {
        let mut layout = KeyLayout::new();
        layout.learn(&frame(&[Key::Q], &['a'], &[]));
        layout.learn(&frame(&[Key::Semicolon], &['m'], &[]));
        layout.learn(&frame(&[Key::M], &[','], &[]));
        let mut later = frame(&[Key::Q], &[], &[]);
        layout.apply(&mut later);
        assert!(later.is_key_pressed(Key::A), "no character this time");
        assert_eq!(layout.letter(Key::Semicolon), Key::M);
        assert_eq!(layout.letter(Key::M), Key::Comma);
        assert_eq!(layout.letter(Key::F5), Key::F5);
        // The user switched to a US layout.
        layout.learn(&frame(&[Key::Q], &['q'], &[]));
        assert_eq!(layout.letter(Key::Q), Key::Q);
    }

    #[test]
    fn an_unclear_frame_teaches_nothing() {
        let mut layout = KeyLayout::new();
        layout.learn(&frame(&[Key::Q, Key::W], &['a'], &[]));
        layout.learn(&frame(&[Key::Q], &['a', 'z'], &[]));
        layout.learn(&frame(&[Key::Num1], &['&'], &[]));
        assert_eq!(layout, KeyLayout::new());
        let mut plain = frame(&[Key::W], &[], &[]);
        layout.apply(&mut plain);
        assert!(plain.physical.is_none(), "nothing learned, nothing renamed");
    }
}
