//! Per-frame input snapshot.
//!
//! The backend produces one `Input` at the start of each frame.
//! Every node reads the same snapshot for the whole frame, so "was Space
//! pressed this frame?" has one answer regardless of when in the frame
//! a node asks.
//!
//! Games construct `Input` directly as a test fixture:
//! ```
//! # use ember_input::Input;
//! # use ember_input::Key;
//! # use glam::Vec2;
//! let input = Input {
//!     mouse_pos: Vec2::new(100.0, 50.0),
//!     mouse_left_pressed: true,
//!     ..Default::default()
//! };
//! ```
//! The struct is intentionally **not** `#[non_exhaustive]` — see
//! ADR-018. Games construct it as a fixture.

use crate::action::{ActionState, Swipe};
use crate::gamepad::{GamepadAxis, GamepadButton};
use crate::key::Key;
use crate::mouse::MouseButton;
use crate::touch::TouchPoint;
use glam::Vec2;

/// A complete snapshot of input state for one frame.
///
/// Every field is a delta since the previous frame (`pressed`, `released`)
/// or the persistent state at the moment of capture (`down`). A key that
/// was pressed on frame N is in `keys_pressed` on frame N, in `keys_down`
/// on frames N, N+1, ..., and in `keys_released` on frame N+K.
/// A text file the player gave the game (ADR-093): dropped on the
/// window, or picked on the web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedFile {
    /// The file's name, without its folder.
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub mouse_pos: Vec2,
    pub mouse_left_pressed: bool,
    pub mouse_left_down: bool,
    pub mouse_left_released: bool,
    pub mouse_right_pressed: bool,
    pub mouse_right_down: bool,
    pub mouse_right_released: bool,
    pub mouse_middle_pressed: bool,
    pub mouse_middle_down: bool,
    pub mouse_middle_released: bool,
    pub keys_pressed: Vec<Key>,
    pub keys_down: Vec<Key>,
    pub keys_released: Vec<Key>,
    pub gamepad_pressed: Vec<GamepadButton>,
    pub gamepad_down: Vec<GamepadButton>,
    pub gamepad_released: Vec<GamepadButton>,
    /// The left stick, each part -1 to 1, `y` down like the screen
    /// (ADR-095). With several pads, the one pushed furthest.
    pub gamepad_left_stick: Vec2,
    pub gamepad_right_stick: Vec2,
    /// How far each trigger is pulled, 0 to 1.
    pub gamepad_left_trigger: f32,
    pub gamepad_right_trigger: f32,
    /// The names of the pads plugged in, oldest first. Every pad drives
    /// the same buttons and sticks: one player.
    pub gamepads: Vec<String>,
    pub touch_points: Vec<TouchPoint>,
    /// Text typed this frame, in order, as produced by the OS keyboard
    /// layout (so `é`, `Q` on AZERTY, shifted symbols are already right).
    /// Control characters (Backspace, Enter, Tab, Escape…) are excluded:
    /// read those through `keys_pressed`. ADR-032.
    pub chars_typed: Vec<char>,
    /// Control characters typed this frame, as the keyboard layout made
    /// them: Ctrl+A is `\u{1}` … Ctrl+Z `\u{1a}`, whatever key carries
    /// the letter (on AZERTY, A sits where QWERTY has Q). Tab, Enter,
    /// Backspace and Escape are left out (they are keys). The editor's
    /// shell sends them (D1, ADR-096); a game reads `keys_pressed`.
    pub ctrl_chars: Vec<char>,
    /// Mouse-wheel movement this frame (every event of the frame added
    /// up), in the backend's own units: see [`wheel_points`] for screen
    /// points. `y > 0` means the wheel moved up (away from the user); `x`
    /// is horizontal scrolling. `Vec2::ZERO` when the wheel did not move.
    pub mouse_wheel: Vec2,
    /// The window's close button was pressed this frame. Only reported
    /// when the window was opened with `WindowConfig::confirm_close`;
    /// otherwise the window just closes (ADR-045).
    pub close_requested: bool,
    /// The window is fullscreen (ADR-093). Natively, the mode last asked
    /// for; on the web, what the page is (Escape leaves fullscreen).
    pub fullscreen: bool,
    /// Text the player pasted this frame: Cmd or Ctrl+V natively, the
    /// browser's paste on the web (ADR-093). A focused text field takes it.
    pub pasted: Option<String>,
    /// Text files dropped on the window or picked this frame (ADR-093).
    pub files: Vec<OpenedFile>,
    /// Where the last `SaveFile` request went (a path natively, the
    /// name on the web), or why it failed (ADR-093).
    pub exported: Option<Result<String, String>>,
    /// This frame's named actions (ADR-052), filled by an
    /// `ActionResolver` (`SceneLoop::with_action_map`). Empty otherwise,
    /// and every `action*` query is then `false` / `0.0`.
    pub actions: ActionState,
    /// The physical keys, when a [`KeyLayout`](crate::KeyLayout) renamed
    /// `keys_*` by the letters they type (an app's shortcuts, v0.4.2).
    pub physical: Option<Box<crate::layout::PhysicalKeys>>,
}

impl Input {
    /// This frame with its physical keys back, if a
    /// [`KeyLayout`](crate::KeyLayout) renamed them: what a game played
    /// inside an app reads.
    pub fn with_physical_keys(mut self) -> Self {
        if let Some(keys) = self.physical.take() {
            self.keys_pressed = keys.pressed;
            self.keys_down = keys.down;
            self.keys_released = keys.released;
        }
        self
    }

    // --- Key queries ---

    /// True if `key` was pressed **this frame**.
    pub fn is_key_pressed(&self, key: Key) -> bool {
        self.keys_pressed.contains(&key)
    }

    /// True if `key` is currently held down.
    pub fn is_key_down(&self, key: Key) -> bool {
        self.keys_down.contains(&key)
    }

    /// True if `key` was released **this frame**.
    pub fn is_key_released(&self, key: Key) -> bool {
        self.keys_released.contains(&key)
    }

    /// Convenience: pressed-or-held. Used for "sticky" keys (R for
    /// restart) where holding the key is as valid as pressing it.
    pub fn pressed_or_down(&self, key: Key) -> bool {
        self.is_key_pressed(key) || self.is_key_down(key)
    }

    // --- Mouse queries ---

    /// True if `button` was pressed this frame.
    pub fn is_mouse_pressed(&self, button: MouseButton) -> bool {
        match button {
            MouseButton::Left => self.mouse_left_pressed,
            MouseButton::Right => self.mouse_right_pressed,
            MouseButton::Middle => self.mouse_middle_pressed,
        }
    }

    pub fn is_mouse_down(&self, button: MouseButton) -> bool {
        match button {
            MouseButton::Left => self.mouse_left_down,
            MouseButton::Right => self.mouse_right_down,
            MouseButton::Middle => self.mouse_middle_down,
        }
    }

    pub fn is_mouse_released(&self, button: MouseButton) -> bool {
        match button {
            MouseButton::Left => self.mouse_left_released,
            MouseButton::Right => self.mouse_right_released,
            MouseButton::Middle => self.mouse_middle_released,
        }
    }

    // --- Gamepad queries ---

    pub fn is_gamepad_pressed(&self, button: GamepadButton) -> bool {
        self.gamepad_pressed.contains(&button)
    }

    pub fn is_gamepad_down(&self, button: GamepadButton) -> bool {
        self.gamepad_down.contains(&button)
    }

    pub fn is_gamepad_released(&self, button: GamepadButton) -> bool {
        self.gamepad_released.contains(&button)
    }

    /// How far `axis` is pushed, 0 to 1, with no dead zone.
    pub fn gamepad_axis(&self, axis: GamepadAxis) -> f32 {
        let (l, r) = (self.gamepad_left_stick, self.gamepad_right_stick);
        let v = match axis {
            GamepadAxis::LeftStickLeft => -l.x,
            GamepadAxis::LeftStickRight => l.x,
            GamepadAxis::LeftStickUp => -l.y,
            GamepadAxis::LeftStickDown => l.y,
            GamepadAxis::RightStickLeft => -r.x,
            GamepadAxis::RightStickRight => r.x,
            GamepadAxis::RightStickUp => -r.y,
            GamepadAxis::RightStickDown => r.y,
            GamepadAxis::LeftTrigger => self.gamepad_left_trigger,
            GamepadAxis::RightTrigger => self.gamepad_right_trigger,
        };
        v.clamp(0.0, 1.0)
    }

    // --- Text and wheel (ADR-032) ---

    /// This frame's typed text as a `String` (empty when nothing was typed).
    pub fn typed_text(&self) -> String {
        self.chars_typed.iter().collect()
    }

    /// True if the mouse wheel moved this frame, on either axis.
    pub fn wheel_moved(&self) -> bool {
        self.mouse_wheel != Vec2::ZERO
    }

    /// The wheel's movement this frame in screen points
    /// ([`wheel_points`]): what a list scrolls by.
    pub fn wheel_points(&self) -> Vec2 {
        wheel_points(self.mouse_wheel)
    }

    // --- Touch queries ---

    /// Iterate every touch point that started **this frame**.
    pub fn touches_started(&self) -> impl Iterator<Item = &TouchPoint> {
        self.touch_points
            .iter()
            .filter(|t| t.phase == crate::touch::TouchPhase::Started)
    }

    /// Iterate every active (non-ended, non-cancelled) touch point.
    pub fn touches_active(&self) -> impl Iterator<Item = &TouchPoint> {
        self.touch_points.iter().filter(|t| {
            matches!(
                t.phase,
                crate::touch::TouchPhase::Started
                    | crate::touch::TouchPhase::Moved
                    | crate::touch::TouchPhase::Stationary
            )
        })
    }

    // --- Named actions (ADR-052) ---

    /// True while `name` is held: any of its bindings is down. `false`
    /// for an action the map does not define.
    pub fn action(&self, name: &str) -> bool {
        self.actions.down.iter().any(|a| a == name)
    }

    /// True on the frame `name` went down.
    pub fn action_pressed(&self, name: &str) -> bool {
        self.actions.pressed.iter().any(|a| a == name)
    }

    /// True on the frame `name` came back up.
    pub fn action_released(&self, name: &str) -> bool {
        self.actions.released.iter().any(|a| a == name)
    }

    /// How strongly `name` is held, 0 to 1: 1 for a key or a button, how
    /// far a bound stick is pushed past the dead zone (ADR-095). An action
    /// in `actions.down` with no strength given (a test's fixture) is 1.
    pub fn action_strength(&self, name: &str) -> f32 {
        match self.actions.strength.iter().find(|(a, _)| a == name) {
            Some((_, s)) => *s,
            None => f32::from(u8::from(self.action(name))),
        }
    }

    /// `positive`'s strength less `negative`'s: `+1.0` or `-1.0` from
    /// keys, anything in between from a stick.
    pub fn action_axis(&self, negative: &str, positive: &str) -> f32 {
        self.action_strength(positive) - self.action_strength(negative)
    }

    /// Two axes at once, in screen space (`y` grows downwards), never
    /// longer than 1 (a diagonal of keys is scaled to 1; a stick half
    /// pushed stays half).
    pub fn action_vector(&self, left: &str, right: &str, up: &str, down: &str) -> Vec2 {
        Vec2::new(self.action_axis(left, right), self.action_axis(up, down)).clamp_length_max(1.0)
    }

    /// The swipe recognised this frame, whether or not an action binds it.
    pub fn swipe(&self) -> Option<Swipe> {
        self.actions.swipe
    }

    // --- Convenience actions (ADR-010) ---

    /// True if the player pressed the game's primary "confirm" action.
    ///
    /// Any of:
    /// - Space / Enter (keyboard)
    /// - Left mouse button
    /// - Gamepad South (Xbox A, PS Cross, Switch B)
    /// - Any touch point that started this frame
    ///
    /// See ADR-010.
    pub fn primary_action(&self) -> bool {
        self.is_key_pressed(Key::Space)
            || self.is_key_pressed(Key::Enter)
            || self.mouse_left_pressed
            || self.is_gamepad_pressed(GamepadButton::South)
            || self.touches_started().next().is_some()
    }

    /// True if the player pressed the game's secondary "cancel" action.
    ///
    /// Any of:
    /// - Escape / Backspace (keyboard)
    /// - Right mouse button
    /// - Gamepad East (Xbox B, PS Circle, Switch A)
    ///
    /// See ADR-010.
    pub fn secondary_action(&self) -> bool {
        self.is_key_pressed(Key::Escape)
            || self.is_key_pressed(Key::Backspace)
            || self.mouse_right_pressed
            || self.is_gamepad_pressed(GamepadButton::East)
    }
}

/// Implemented by anything a runner feeds a fresh `Input` snapshot to
/// once per frame, before `process`.
pub trait InputSink {
    fn set_input(&mut self, input: Input);
}

/// Points one wheel notch moves: three lines of text.
pub const NOTCH_POINTS: f32 = 40.0;

/// The wheel's movement `wheel` (in the backend's units) in screen
/// points. macOS and the web report points already (a trackpad exactly,
/// a macOS mouse wheel as lines × 10), Windows 120ths of a notch, X11
/// whole notches.
pub fn wheel_points(wheel: Vec2) -> Vec2 {
    if cfg!(any(target_os = "macos", target_arch = "wasm32")) {
        wheel
    } else if cfg!(windows) {
        wheel / 120.0 * NOTCH_POINTS
    } else {
        wheel * NOTCH_POINTS
    }
}
