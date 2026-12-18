//! Per-frame `Input` snapshot built from macroquad's global state.
//! Needs a live macroquad context; only the pure helpers are tested.

use ember_input::{Input, Key, TouchPhase, TouchPoint};
use glam::Vec2;
use macroquad::input::{
    KeyCode, MouseButton, get_char_pressed, is_key_down, is_key_pressed, is_key_released,
    is_mouse_button_down, is_mouse_button_pressed, is_mouse_button_released, mouse_position,
    touches,
};
use macroquad::window::screen_dpi_scale;

const KEYS: &[(KeyCode, Key)] = &[
    (KeyCode::Space, Key::Space),
    (KeyCode::Enter, Key::Enter),
    (KeyCode::Escape, Key::Escape),
    (KeyCode::Tab, Key::Tab),
    (KeyCode::Backspace, Key::Backspace),
    (KeyCode::Delete, Key::Delete),
    (KeyCode::Home, Key::Home),
    (KeyCode::End, Key::End),
    (KeyCode::PageUp, Key::PageUp),
    (KeyCode::PageDown, Key::PageDown),
    (KeyCode::Up, Key::Up),
    (KeyCode::Down, Key::Down),
    (KeyCode::Left, Key::Left),
    (KeyCode::Right, Key::Right),
    (KeyCode::A, Key::A),
    (KeyCode::B, Key::B),
    (KeyCode::C, Key::C),
    (KeyCode::D, Key::D),
    (KeyCode::E, Key::E),
    (KeyCode::F, Key::F),
    (KeyCode::G, Key::G),
    (KeyCode::H, Key::H),
    (KeyCode::I, Key::I),
    (KeyCode::J, Key::J),
    (KeyCode::K, Key::K),
    (KeyCode::L, Key::L),
    (KeyCode::M, Key::M),
    (KeyCode::N, Key::N),
    (KeyCode::O, Key::O),
    (KeyCode::P, Key::P),
    (KeyCode::Q, Key::Q),
    (KeyCode::R, Key::R),
    (KeyCode::S, Key::S),
    (KeyCode::T, Key::T),
    (KeyCode::U, Key::U),
    (KeyCode::V, Key::V),
    (KeyCode::W, Key::W),
    (KeyCode::X, Key::X),
    (KeyCode::Y, Key::Y),
    (KeyCode::Z, Key::Z),
    (KeyCode::Key0, Key::Num0),
    (KeyCode::Key1, Key::Num1),
    (KeyCode::Key2, Key::Num2),
    (KeyCode::Key3, Key::Num3),
    (KeyCode::Key4, Key::Num4),
    (KeyCode::Key5, Key::Num5),
    (KeyCode::Key6, Key::Num6),
    (KeyCode::Key7, Key::Num7),
    (KeyCode::Key8, Key::Num8),
    (KeyCode::Key9, Key::Num9),
    (KeyCode::F1, Key::F1),
    (KeyCode::F2, Key::F2),
    (KeyCode::F3, Key::F3),
    (KeyCode::F4, Key::F4),
    (KeyCode::F5, Key::F5),
    (KeyCode::F6, Key::F6),
    (KeyCode::F7, Key::F7),
    (KeyCode::F8, Key::F8),
    (KeyCode::F9, Key::F9),
    (KeyCode::F10, Key::F10),
    (KeyCode::F11, Key::F11),
    (KeyCode::F12, Key::F12),
    (KeyCode::Semicolon, Key::Semicolon),
    (KeyCode::GraveAccent, Key::Backquote),
    (KeyCode::Equal, Key::Equal),
    (KeyCode::Minus, Key::Minus),
    (KeyCode::Comma, Key::Comma),
    (KeyCode::LeftShift, Key::LeftShift),
    (KeyCode::RightShift, Key::RightShift),
    (KeyCode::LeftControl, Key::LeftControl),
    (KeyCode::RightControl, Key::RightControl),
    (KeyCode::LeftSuper, Key::LeftSuper),
    (KeyCode::RightSuper, Key::RightSuper),
    (KeyCode::LeftAlt, Key::LeftAlt),
    (KeyCode::RightAlt, Key::RightAlt),
];

/// Build this frame's `Input` from macroquad. macroquad has no gamepad
/// support: the runner adds the pads (`gamepad.rs`, ADR-095).
pub fn poll_input() -> Input {
    let (mx, my) = mouse_position();
    let mut input = Input {
        mouse_pos: Vec2::new(mx, my),
        mouse_wheel: frame_wheel(),
        mouse_left_pressed: is_mouse_button_pressed(MouseButton::Left),
        mouse_left_down: is_mouse_button_down(MouseButton::Left),
        mouse_left_released: is_mouse_button_released(MouseButton::Left),
        mouse_right_pressed: is_mouse_button_pressed(MouseButton::Right),
        mouse_right_down: is_mouse_button_down(MouseButton::Right),
        mouse_right_released: is_mouse_button_released(MouseButton::Right),
        mouse_middle_pressed: is_mouse_button_pressed(MouseButton::Middle),
        mouse_middle_down: is_mouse_button_down(MouseButton::Middle),
        mouse_middle_released: is_mouse_button_released(MouseButton::Middle),
        ..Input::default()
    };
    for &(code, key) in KEYS {
        if is_key_pressed(code) {
            input.keys_pressed.push(key);
        }
        if is_key_down(code) {
            input.keys_down.push(key);
        }
        if is_key_released(code) {
            input.keys_released.push(key);
        }
    }
    // Drain macroquad's char queue: one call per typed char this frame.
    while let Some(c) = get_char_pressed() {
        if let Some(c) = typed(c) {
            input.chars_typed.push(c);
        } else if let Some(c) = ctrl_char(c) {
            input.ctrl_chars.push(c);
        }
    }
    // macroquad gives touches in the screen's own pixels, the mouse and
    // the window in logical ones: with `high_dpi` on a phone (2× or 3×)
    // a finger would land far from where it is.
    let dpi = screen_dpi_scale();
    input.touch_points = touches()
        .into_iter()
        .map(|t| TouchPoint::new(t.id, logical(t.position, dpi), phase(t.phase)))
        .collect();
    input
}

/// Adds up the wheel events it is shown.
#[derive(Default)]
struct WheelSum(Vec2);

impl macroquad::miniquad::EventHandler for WheelSum {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn mouse_wheel_event(&mut self, x: f32, y: f32) {
        self.0 += Vec2::new(x, y);
    }
}

/// Every wheel event since the last frame, added up. macroquad's own
/// `mouse_wheel()` keeps only the last one, and a trackpad sends
/// several a frame: scrolling would stutter and lose distance.
fn frame_wheel() -> Vec2 {
    use macroquad::input::utils::{register_input_subscriber, repeat_all_miniquad_input};
    static SUBSCRIBER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let id = *SUBSCRIBER.get_or_init(register_input_subscriber);
    let mut sum = WheelSum::default();
    repeat_all_miniquad_input(&mut sum, id);
    sum.0
}

/// A position in the screen's pixels, in logical pixels.
fn logical(position: Vec2, dpi_scale: f32) -> Vec2 {
    if dpi_scale > 0.0 {
        position / dpi_scale
    } else {
        position
    }
}

fn phase(p: macroquad::input::TouchPhase) -> TouchPhase {
    use macroquad::input::TouchPhase as Mq;
    match p {
        Mq::Started => TouchPhase::Started,
        Mq::Moved => TouchPhase::Moved,
        Mq::Stationary => TouchPhase::Stationary,
        Mq::Ended => TouchPhase::Ended,
        Mq::Cancelled => TouchPhase::Cancelled,
    }
}

/// A typed character that is text: not a control character, and not one
/// of the private-use characters macOS gives arrows and function keys
/// (`U+F700` to `U+F8FF`), which are keys.
fn typed(c: char) -> Option<char> {
    (!c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c)).then_some(c)
}

/// A control character a Ctrl chord made (`\u{1}` for Ctrl+A …), but not
/// Tab, Enter, Backspace or Escape, which arrive as keys.
fn ctrl_char(c: char) -> Option<char> {
    let keys = ['\t', '\n', '\r', '\u{8}', '\u{1b}'];
    (u32::from(c) < 0x20 && !keys.contains(&c)).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn text_keeps_letters_and_drops_controls_and_macos_function_keys() {
        assert_eq!(typed('a'), Some('a'));
        assert_eq!(typed('é'), Some('é'));
        assert_eq!(typed('\r'), None);
        // Up arrow and F1 on macOS.
        assert_eq!(typed('\u{F700}'), None);
        assert_eq!(typed('\u{F704}'), None);
    }

    #[test]
    fn ctrl_chords_are_kept_but_not_the_keys_with_control_codes() {
        assert_eq!(ctrl_char('\u{1}'), Some('\u{1}'));
        assert_eq!(ctrl_char('\u{1a}'), Some('\u{1a}'));
        for key in ['\t', '\r', '\n', '\u{8}', '\u{1b}', 'a', '\u{7f}'] {
            assert_eq!(ctrl_char(key), None, "{key:?}");
        }
    }

    #[test]
    fn a_touch_on_a_3x_screen_lands_where_the_mouse_would() {
        assert_eq!(
            logical(Vec2::new(900.0, 1500.0), 3.0),
            Vec2::new(300.0, 500.0)
        );
        assert_eq!(logical(Vec2::new(40.0, 80.0), 1.0), Vec2::new(40.0, 80.0));
        // A scale not known yet never turns it into infinity.
        assert_eq!(logical(Vec2::new(40.0, 80.0), 0.0), Vec2::new(40.0, 80.0));
    }

    #[test]
    fn each_key_is_mapped_once_with_equal_minus_comma_and_alt_among_them() {
        for key in [
            Key::Equal,
            Key::Minus,
            Key::Comma,
            Key::LeftAlt,
            Key::RightAlt,
        ] {
            assert_eq!(KEYS.iter().filter(|(_, k)| *k == key).count(), 1, "{key:?}");
        }
        for (i, (code, key)) in KEYS.iter().enumerate() {
            assert!(
                KEYS[i + 1..].iter().all(|(c, k)| c != code && k != key),
                "{key:?} twice"
            );
        }
    }
}
