//! Keys as a demo writes them (`"cmd+s"`, `"enter"`, `"shift+f5"`) and
//! as its key chip shows them (`⌘ S` on macOS, `Ctrl + S` elsewhere).

use ember_input::Key;

/// A key with the modifiers held for it. `key` is `None` for modifiers
/// alone (a click's `"cmd"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub mods: Vec<Key>,
    pub key: Option<Key>,
}

/// The key `cmd` stands for: Cmd on macOS, Ctrl elsewhere, as the
/// editor's shortcuts read it.
pub fn command_key() -> Key {
    if cfg!(target_os = "macos") {
        Key::LeftSuper
    } else {
        Key::LeftControl
    }
}

fn modifier(name: &str) -> Option<Key> {
    Some(match name {
        "cmd" | "command" | "⌘" | "mod" => command_key(),
        "ctrl" | "control" => Key::LeftControl,
        "shift" | "⇧" => Key::LeftShift,
        "alt" | "option" | "opt" | "⌥" => Key::LeftAlt,
        "super" | "meta" | "win" => Key::LeftSuper,
        _ => return None,
    })
}

/// The names `demo.key` takes, for its error.
pub const KEY_NAMES: &str = "a–z, 0–9, f1–f12, enter, escape, tab, space, backspace, delete, \
     home, end, pageup, pagedown, up, down, left, right, =, -, `,`, ;, `";

fn key(name: &str) -> Option<Key> {
    let k = match name {
        "enter" | "return" => Key::Enter,
        "escape" | "esc" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "page_up" => Key::PageUp,
        "pagedown" | "page_down" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "=" | "equal" | "plus" => Key::Equal,
        "-" | "minus" => Key::Minus,
        "," | "comma" => Key::Comma,
        ";" | "semicolon" => Key::Semicolon,
        "`" | "backquote" => Key::Backquote,
        _ => {
            let mut chars = name.chars();
            let (Some(c), None) = (chars.next(), chars.clone().next()) else {
                return function_key(name);
            };
            return letter_or_digit(c);
        }
    };
    Some(k)
}

fn function_key(name: &str) -> Option<Key> {
    let n: u8 = name.strip_prefix('f')?.parse().ok()?;
    const F: [Key; 12] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    F.get(usize::from(n).checked_sub(1)?).copied()
}

fn letter_or_digit(c: char) -> Option<Key> {
    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    const DIGITS: [Key; 10] = [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    match c {
        'a'..='z' => Some(LETTERS[(c as u8 - b'a') as usize]),
        '0'..='9' => Some(DIGITS[(c as u8 - b'0') as usize]),
        _ => None,
    }
}

/// `"cmd+shift+z"` → Cmd/Ctrl and Shift held, Z pressed. A `+` alone at
/// the end is the `=` key (`"cmd++"` zooms in).
pub fn parse(text: &str) -> Result<Chord, String> {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return Err("no key given".into());
    }
    let lower = match lower.strip_suffix("++") {
        Some(head) => format!("{head}+="),
        None if lower == "+" => "=".into(),
        None => lower,
    };
    let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
    let (last, held) = parts.split_last().ok_or("no key given")?;
    let mut mods = Vec::new();
    for m in held {
        match modifier(m) {
            Some(k) if !mods.contains(&k) => mods.push(k),
            Some(_) => {}
            None => {
                return Err(format!(
                    "{m:?} in {text:?} is not a modifier (cmd, ctrl, shift, alt)"
                ));
            }
        }
    }
    if let Some(k) = modifier(last) {
        if !mods.contains(&k) {
            mods.push(k);
        }
        return Ok(Chord { mods, key: None });
    }
    match key(last) {
        Some(k) => Ok(Chord { mods, key: Some(k) }),
        None => Err(format!("{last:?} is not a key; keys: {KEY_NAMES}")),
    }
}

/// Modifiers alone (a click's `"cmd+shift"`).
pub fn parse_mods(text: &str) -> Result<Vec<Key>, String> {
    let chord = parse(text)?;
    if chord.key.is_some() {
        return Err(format!(
            "{text:?}: a click holds modifiers only (cmd, ctrl, shift, alt)"
        ));
    }
    Ok(chord.mods)
}

fn key_label(k: Key) -> String {
    let named = match k {
        Key::Enter => "Enter",
        Key::Escape => "Esc",
        Key::Tab => "Tab",
        Key::Space => "Space",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "Page Up",
        Key::PageDown => "Page Down",
        Key::Up => "↑",
        Key::Down => "↓",
        Key::Left => "←",
        Key::Right => "→",
        Key::Equal => "=",
        Key::Minus => "-",
        Key::Comma => ",",
        Key::Semicolon => ";",
        Key::Backquote => "`",
        other => return format!("{other:?}").replace("Num", ""),
    };
    named.to_string()
}

/// How the key chip shows `chord`: `⌘ S`, `⇧ F5` on macOS; `Ctrl + S`
/// elsewhere.
pub fn label(chord: &Chord) -> String {
    let mac = cfg!(target_os = "macos");
    let order = [
        Key::LeftControl,
        Key::LeftAlt,
        Key::LeftShift,
        Key::LeftSuper,
    ];
    let mut parts: Vec<String> = Vec::new();
    for m in order {
        if !chord.mods.contains(&m) {
            continue;
        }
        parts.push(
            match (m, mac) {
                (Key::LeftControl, _) => "Ctrl",
                (Key::LeftAlt, true) => "⌥",
                (Key::LeftAlt, false) => "Alt",
                (Key::LeftShift, true) => "⇧",
                (Key::LeftShift, false) => "Shift",
                (_, true) => "⌘",
                (_, false) => "Win",
            }
            .to_string(),
        );
    }
    if let Some(k) = chord.key {
        parts.push(key_label(k));
    }
    parts.join(if mac { " " } else { " + " })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_parse() {
        let c = parse("cmd+s").unwrap();
        assert_eq!(c.mods, [command_key()]);
        assert_eq!(c.key, Some(Key::S));
        assert_eq!(parse("Enter").unwrap().key, Some(Key::Enter));
        assert_eq!(parse("shift+F5").unwrap().mods, [Key::LeftShift]);
        assert_eq!(parse("cmd++").unwrap().key, Some(Key::Equal));
        assert_eq!(parse("cmd+,").unwrap().key, Some(Key::Comma));
        assert_eq!(parse("1").unwrap().key, Some(Key::Num1));
        assert!(parse("cmd+hello").unwrap_err().contains("not a key"));
        assert!(parse("hyper+s").unwrap_err().contains("not a modifier"));
        assert_eq!(parse_mods("cmd+shift").unwrap().len(), 2);
        assert!(parse_mods("cmd+s").is_err());
    }

    #[test]
    fn labels_read_like_the_menus() {
        let s = label(&parse("cmd+s").unwrap());
        let shift = label(&parse("shift+f5").unwrap());
        if cfg!(target_os = "macos") {
            assert_eq!(s, "⌘ S");
            assert_eq!(shift, "⇧ F5");
        } else {
            assert_eq!(s, "Ctrl + S");
            assert_eq!(shift, "Shift + F5");
        }
        assert_eq!(label(&parse("escape").unwrap()), "Esc");
        assert_eq!(label(&parse("7").unwrap()), "7");
    }
}
