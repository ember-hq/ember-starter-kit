//! `StepInput`: input for fixed steps (v0.4 Q1, ADR-088).
//!
//! `Input` is a snapshot of one displayed frame, but `physics_process`
//! runs 0 to N times in one. Read straight from the frame, a press made
//! on a frame with no step (a display faster than 60 Hz) was never seen
//! in a step, and one made on a frame with two steps was seen twice.
//!
//! The loop gives every frame to [`StepInput::feed`] and reads
//! [`StepInput::input`] in its steps, calling [`StepInput::stepped`]
//! after each: what went down, came up, was typed or scrolled since the
//! last step is kept until one step has seen it, and seen by one only.
//! What is *held*, and where the pointer is, are always the latest.

use crate::Input;
use crate::touch::{TouchPhase, TouchPoint};
use glam::Vec2;

/// See the [module](self).
#[derive(Debug, Clone, Default)]
pub struct StepInput {
    input: Input,
}

impl StepInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the next step sees.
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// Take in a displayed frame's `input`.
    pub fn feed(&mut self, frame: &Input) {
        let held = std::mem::replace(&mut self.input, frame.clone());
        let now = &mut self.input;
        now.mouse_left_pressed |= held.mouse_left_pressed;
        now.mouse_left_released |= held.mouse_left_released;
        now.mouse_right_pressed |= held.mouse_right_pressed;
        now.mouse_right_released |= held.mouse_right_released;
        now.mouse_middle_pressed |= held.mouse_middle_pressed;
        now.mouse_middle_released |= held.mouse_middle_released;
        join(&mut now.keys_pressed, held.keys_pressed);
        join(&mut now.keys_released, held.keys_released);
        join(&mut now.gamepad_pressed, held.gamepad_pressed);
        join(&mut now.gamepad_released, held.gamepad_released);
        join(&mut now.actions.pressed, held.actions.pressed);
        join(&mut now.actions.released, held.actions.released);
        now.actions.swipe = now.actions.swipe.or(held.actions.swipe);
        now.touch_points = join_touches(held.touch_points, &now.touch_points);
        let typed = std::mem::take(&mut now.chars_typed);
        now.chars_typed = held.chars_typed;
        now.chars_typed.extend(typed);
        now.mouse_wheel += held.mouse_wheel;
        now.close_requested |= held.close_requested;
        now.pasted = match (held.pasted, now.pasted.take()) {
            (Some(first), Some(then)) => Some(first + &then),
            (first, then) => first.or(then),
        };
        let files = std::mem::take(&mut now.files);
        now.files = held.files;
        now.files.extend(files);
        now.exported = now.exported.take().or(held.exported);
    }

    /// A step has run: the next one sees nothing go down or up again.
    pub fn stepped(&mut self) {
        let i = &mut self.input;
        i.mouse_left_pressed = false;
        i.mouse_left_released = false;
        i.mouse_right_pressed = false;
        i.mouse_right_released = false;
        i.mouse_middle_pressed = false;
        i.mouse_middle_released = false;
        i.keys_pressed.clear();
        i.keys_released.clear();
        i.gamepad_pressed.clear();
        i.gamepad_released.clear();
        i.actions.pressed.clear();
        i.actions.released.clear();
        i.actions.swipe = None;
        i.chars_typed.clear();
        i.mouse_wheel = Vec2::ZERO;
        i.close_requested = false;
        i.pasted = None;
        i.files.clear();
        i.exported = None;
        i.touch_points
            .retain(|t| !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled));
        for t in &mut i.touch_points {
            if t.phase == TouchPhase::Started {
                t.phase = TouchPhase::Stationary;
            }
        }
    }
}

/// `held` then `now`, each once, in the order they happened.
fn join<T: PartialEq>(now: &mut Vec<T>, mut held: Vec<T>) {
    if held.is_empty() {
        return;
    }
    for item in now.drain(..) {
        if !held.contains(&item) {
            held.push(item);
        }
    }
    *now = held;
}

/// A finger that touched down since the last step still reads as
/// started; one that went up is kept until a step has seen it end.
fn join_touches(held: Vec<TouchPoint>, now: &[TouchPoint]) -> Vec<TouchPoint> {
    let ended = |t: &TouchPoint| matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled);
    let mut out: Vec<TouchPoint> = held
        .iter()
        .filter(|h| ended(h) && !now.iter().any(|t| t.id == h.id))
        .copied()
        .collect();
    for t in now {
        let mut t = *t;
        let started = held
            .iter()
            .any(|h| h.id == t.id && h.phase == TouchPhase::Started);
        if started && !ended(&t) {
            t.phase = TouchPhase::Started;
        }
        out.push(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    fn press(key: Key) -> Input {
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Default::default()
        }
    }

    #[test]
    fn a_press_waits_for_a_step_and_is_seen_once() {
        let mut s = StepInput::new();
        s.feed(&press(Key::Space));
        s.feed(&Input {
            keys_down: vec![Key::Space],
            ..Default::default()
        });
        assert!(s.input().is_key_pressed(Key::Space));
        s.stepped();
        assert!(!s.input().is_key_pressed(Key::Space));
        assert!(s.input().is_key_down(Key::Space), "still held");
    }

    #[test]
    fn a_tap_between_two_steps_is_a_press_and_a_release() {
        let mut s = StepInput::new();
        s.feed(&press(Key::A));
        s.feed(&Input {
            keys_released: vec![Key::A],
            ..Default::default()
        });
        assert!(s.input().is_key_pressed(Key::A) && s.input().is_key_released(Key::A));
        assert!(!s.input().is_key_down(Key::A));
    }

    #[test]
    fn typed_text_and_the_wheel_add_up_in_order() {
        let mut s = StepInput::new();
        for (c, y) in [('a', 1.0), ('b', 2.0)] {
            s.feed(&Input {
                chars_typed: vec![c],
                mouse_wheel: Vec2::new(0.0, y),
                ..Default::default()
            });
        }
        assert_eq!(s.input().typed_text(), "ab");
        assert_eq!(s.input().mouse_wheel.y, 3.0);
        s.stepped();
        assert!(s.input().chars_typed.is_empty() && !s.input().wheel_moved());
    }

    #[test]
    fn pasted_text_waits_for_a_step_and_adds_up() {
        let mut s = StepInput::new();
        for text in ["one", "two"] {
            s.feed(&Input {
                pasted: Some(text.into()),
                fullscreen: true,
                ..Default::default()
            });
        }
        s.feed(&Input {
            fullscreen: true,
            ..Default::default()
        });
        assert_eq!(s.input().pasted.as_deref(), Some("onetwo"));
        assert!(s.input().fullscreen);
        s.stepped();
        assert_eq!(s.input().pasted, None);
        assert!(s.input().fullscreen, "a state, not an event");
    }

    #[test]
    fn files_and_an_export_wait_for_a_step() {
        let file = |name: &str| crate::OpenedFile {
            name: name.into(),
            text: "x".into(),
        };
        let mut s = StepInput::new();
        s.feed(&Input {
            files: vec![file("a.txt")],
            exported: Some(Ok("/d/a.txt".into())),
            ..Default::default()
        });
        s.feed(&Input {
            files: vec![file("b.txt")],
            ..Default::default()
        });
        assert_eq!(s.input().files, [file("a.txt"), file("b.txt")]);
        assert_eq!(s.input().exported, Some(Ok("/d/a.txt".into())));
        s.stepped();
        assert!(s.input().files.is_empty() && s.input().exported.is_none());
    }

    fn touch(id: u64, phase: TouchPhase) -> Input {
        Input {
            touch_points: vec![TouchPoint {
                id,
                phase,
                position: Vec2::ZERO,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_finger_keeps_its_start_and_its_end_until_a_step() {
        let mut s = StepInput::new();
        s.feed(&touch(1, TouchPhase::Started));
        s.feed(&touch(1, TouchPhase::Moved));
        assert_eq!(s.input().touches_started().count(), 1);
        s.stepped();
        assert_eq!(s.input().touches_started().count(), 0);
        assert_eq!(s.input().touches_active().count(), 1);
        s.feed(&touch(1, TouchPhase::Ended));
        s.feed(&Input::default());
        assert_eq!(s.input().touch_points[0].phase, TouchPhase::Ended);
        s.stepped();
        assert!(s.input().touch_points.is_empty());
    }
}
