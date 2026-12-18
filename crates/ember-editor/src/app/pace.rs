//! How fast the editor draws: as fast as the display while something
//! moves, and [`REST_FPS`] once it has been calm for [`SETTLE`] seconds.
//!
//! An editor left open spends most of its time with nobody touching it.
//! Drawing 60 or 120 frames a second then only warms the laptop, so it
//! rests: still drawn often enough for the flame to breathe, a caret to
//! blink and a game in its own window to log, but a half or a quarter of
//! the work. Anything that moves wakes it at once for the next frame:
//! the pointer, a key, the wheel, a dropped file, a change from the
//! bridge or a new line of output; a game playing in the editor keeps
//! it awake. The window loop does the waiting
//! ([`ember_core::PlatformRequest::FrameCap`]).

use ember_input::Input;
use glam::Vec2;

/// Frames a second at rest.
pub const REST_FPS: u32 = 30;

/// Seconds of calm before resting.
pub const SETTLE: f32 = 0.5;

/// The editor's pace, stepped once a frame.
#[derive(Debug, Clone, Default)]
pub struct Pace {
    /// Seconds since something last moved.
    calm: f32,
    /// The pointer and the output's length last frame.
    last_mouse: Option<Vec2>,
    last_output: usize,
    /// Something outside the input moved this frame (the bridge).
    poked: bool,
    /// The cap last asked of the window.
    asked: Option<u32>,
}

impl Pace {
    /// Something moved that the input does not show: wake up.
    pub fn poke(&mut self) {
        self.poked = true;
    }

    /// Whether the editor rests now.
    pub fn resting(&self) -> bool {
        self.asked.is_some()
    }

    /// Step one frame of `dt` seconds. `busy`: something keeps the
    /// editor awake (a game playing in it). Returns the new cap to ask
    /// of the window when it changes.
    pub fn step(
        &mut self,
        dt: f32,
        input: &Input,
        output_len: usize,
        busy: bool,
    ) -> Option<Option<u32>> {
        let moved = self.last_mouse.is_some_and(|m| m != input.mouse_pos);
        let woke = busy
            || std::mem::take(&mut self.poked)
            || moved
            || output_len != self.last_output
            || active(input);
        self.last_mouse = Some(input.mouse_pos);
        self.last_output = output_len;
        self.calm = if woke { 0.0 } else { self.calm + dt.max(0.0) };
        let want = (self.calm >= SETTLE).then_some(REST_FPS);
        (want != self.asked).then(|| {
            self.asked = want;
            want
        })
    }
}

/// Whether the player did anything this frame (the pointer aside).
fn active(input: &Input) -> bool {
    input.mouse_left_down
        || input.mouse_right_down
        || input.mouse_middle_down
        || input.mouse_left_released
        || input.mouse_right_released
        || input.mouse_middle_released
        || input.mouse_wheel != Vec2::ZERO
        || !input.keys_down.is_empty()
        || !input.keys_pressed.is_empty()
        || !input.keys_released.is_empty()
        || !input.chars_typed.is_empty()
        || !input.ctrl_chars.is_empty()
        || !input.touch_points.is_empty()
        || !input.gamepad_down.is_empty()
        || !input.gamepad_pressed.is_empty()
        || input.pasted.is_some()
        || !input.files.is_empty()
        || input.exported.is_some()
        || input.close_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm_for(p: &mut Pace, seconds: f32, input: &Input) -> Vec<Option<u32>> {
        let frames = (seconds * 60.0).round() as usize;
        (0..frames)
            .filter_map(|_| p.step(1.0 / 60.0, input, 0, false))
            .collect()
    }

    #[test]
    fn it_rests_after_half_a_second_of_calm_and_asks_once() {
        let mut p = Pace::default();
        let still = Input::default();
        assert_eq!(calm_for(&mut p, 0.4, &still), vec![]);
        assert!(!p.resting());
        assert_eq!(calm_for(&mut p, 2.0, &still), vec![Some(REST_FPS)]);
        assert!(p.resting());
    }

    #[test]
    fn the_pointer_a_key_or_new_output_wakes_it_at_once() {
        let mut p = Pace::default();
        let still = Input::default();
        calm_for(&mut p, 1.0, &still);
        let moved = Input {
            mouse_pos: Vec2::new(4.0, 0.0),
            ..Input::default()
        };
        assert_eq!(p.step(0.033, &moved, 0, false), Some(None));
        calm_for(&mut p, 1.0, &moved);
        assert!(p.resting());
        let key = Input {
            mouse_pos: Vec2::new(4.0, 0.0),
            keys_pressed: vec![ember_input::Key::A],
            ..Input::default()
        };
        assert_eq!(p.step(0.033, &key, 0, false), Some(None));
        calm_for(&mut p, 1.0, &moved);
        assert_eq!(p.step(0.033, &moved, 3, false), Some(None), "a log line");
        calm_for(&mut p, 1.0, &moved);
        p.poke();
        assert_eq!(p.step(0.033, &moved, 3, false), Some(None), "the bridge");
    }

    #[test]
    fn a_game_playing_here_keeps_it_awake() {
        let mut p = Pace::default();
        let still = Input::default();
        for _ in 0..300 {
            assert_eq!(p.step(1.0 / 60.0, &still, 0, true), None);
        }
        assert!(!p.resting());
    }
}
