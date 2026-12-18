//! Gamepads (ADR-095): gilrs natively, the page's Gamepad API on the web
//! (through `web/ember_platform.js`). Every pad plugged in drives the same
//! buttons and sticks, as one player; a pad pulled out lets go of what it
//! held, so its buttons come up.

use ember_input::{GamepadButton, Input};
use glam::Vec2;

/// One pad, as the platform reads it this frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pad {
    pub name: String,
    pub down: Vec<GamepadButton>,
    /// `y` down, like the screen.
    pub left: Vec2,
    pub right: Vec2,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

/// The pads, frame after frame.
pub struct Gamepads {
    sys: sys::Pads,
    was_down: Vec<GamepadButton>,
}

impl Default for Gamepads {
    fn default() -> Self {
        Self::new()
    }
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            sys: sys::Pads::new(),
            was_down: Vec::new(),
        }
    }

    /// Fills `input`'s gamepad fields from the pads plugged in now.
    pub fn fill(&mut self, input: &mut Input) {
        let pads = self.sys.read();
        merge(&pads, &mut self.was_down, input);
    }
}

/// All `pads` into `input`, with the edges from what was down before.
pub fn merge(pads: &[Pad], was_down: &mut Vec<GamepadButton>, input: &mut Input) {
    let mut down: Vec<GamepadButton> = Vec::new();
    let furthest = |a: Vec2, b: Vec2| {
        if b.length_squared() > a.length_squared() {
            b
        } else {
            a
        }
    };
    let (mut left, mut right, mut lt, mut rt) = (Vec2::ZERO, Vec2::ZERO, 0.0f32, 0.0f32);
    for pad in pads {
        for b in &pad.down {
            if !down.contains(b) {
                down.push(*b);
            }
        }
        left = furthest(left, pad.left.clamp(Vec2::splat(-1.0), Vec2::ONE));
        right = furthest(right, pad.right.clamp(Vec2::splat(-1.0), Vec2::ONE));
        lt = lt.max(pad.left_trigger.clamp(0.0, 1.0));
        rt = rt.max(pad.right_trigger.clamp(0.0, 1.0));
    }
    for (pulled, button) in [
        (lt, GamepadButton::LeftTrigger),
        (rt, GamepadButton::RightTrigger),
    ] {
        if pulled > 0.5 && !down.contains(&button) {
            down.push(button);
        }
    }
    // In the editor's order, so a frame reads the same whatever the pad.
    down.sort_by_key(|b| GamepadButton::ALL.iter().position(|a| a == b));
    input.gamepad_pressed = down
        .iter()
        .filter(|b| !was_down.contains(b))
        .copied()
        .collect();
    input.gamepad_released = was_down
        .iter()
        .filter(|b| !down.contains(b))
        .copied()
        .collect();
    input.gamepad_down = down.clone();
    input.gamepad_left_stick = left;
    input.gamepad_right_stick = right;
    input.gamepad_left_trigger = lt;
    input.gamepad_right_trigger = rt;
    input.gamepads = pads.iter().map(|p| p.name.clone()).collect();
    *was_down = down;
}

/// The W3C "standard" layout's buttons, by index.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const STANDARD: [Option<GamepadButton>; 16] = {
    use GamepadButton as B;
    [
        Some(B::South),
        Some(B::East),
        Some(B::West),
        Some(B::North),
        Some(B::LeftBumper),
        Some(B::RightBumper),
        Some(B::LeftTrigger),
        Some(B::RightTrigger),
        Some(B::Select),
        Some(B::Start),
        Some(B::LeftThumb),
        Some(B::RightThumb),
        Some(B::DPadUp),
        Some(B::DPadDown),
        Some(B::DPadLeft),
        Some(B::DPadRight),
    ]
};

/// The buttons set in a standard-layout mask (bit `i` is button `i`).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn standard_buttons(mask: u32) -> Vec<GamepadButton> {
    STANDARD
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .filter_map(|(_, b)| *b)
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
mod sys {
    use super::Pad;
    use ember_input::GamepadButton as B;
    use gilrs::{Axis, Button, Gilrs};
    use glam::Vec2;

    const BUTTONS: [(Button, B); 16] = [
        (Button::South, B::South),
        (Button::East, B::East),
        (Button::West, B::West),
        (Button::North, B::North),
        (Button::LeftTrigger, B::LeftBumper),
        (Button::RightTrigger, B::RightBumper),
        (Button::LeftTrigger2, B::LeftTrigger),
        (Button::RightTrigger2, B::RightTrigger),
        (Button::Select, B::Select),
        (Button::Start, B::Start),
        (Button::LeftThumb, B::LeftThumb),
        (Button::RightThumb, B::RightThumb),
        (Button::DPadUp, B::DPadUp),
        (Button::DPadDown, B::DPadDown),
        (Button::DPadLeft, B::DPadLeft),
        (Button::DPadRight, B::DPadRight),
    ];

    pub struct Pads {
        /// `None` when the system's gamepad service could not be opened:
        /// the game plays without pads.
        gilrs: Option<Gilrs>,
    }

    impl Pads {
        pub fn new() -> Self {
            let gilrs = match Gilrs::new() {
                Ok(g) => Some(g),
                Err(gilrs::Error::NotImplemented(g)) => Some(g),
                Err(e) => {
                    eprintln!("ember: no gamepads: {e}");
                    None
                }
            };
            Self { gilrs }
        }

        pub fn read(&mut self) -> Vec<Pad> {
            let Some(gilrs) = &mut self.gilrs else {
                return Vec::new();
            };
            // The events keep gilrs's state of each pad current.
            while gilrs.next_event().is_some() {}
            gilrs
                .gamepads()
                .filter(|(_, pad)| pad.is_connected())
                .map(|(_, pad)| {
                    let trigger = |b| pad.button_data(b).map_or(0.0, |d| d.value());
                    Pad {
                        name: pad.name().to_string(),
                        down: BUTTONS
                            .iter()
                            .filter(|(b, _)| pad.is_pressed(*b))
                            .map(|(_, e)| *e)
                            .collect(),
                        // gilrs's `y` goes up; the screen's goes down.
                        left: Vec2::new(pad.value(Axis::LeftStickX), -pad.value(Axis::LeftStickY)),
                        right: Vec2::new(
                            pad.value(Axis::RightStickX),
                            -pad.value(Axis::RightStickY),
                        ),
                        left_trigger: trigger(Button::LeftTrigger2),
                        right_trigger: trigger(Button::RightTrigger2),
                    }
                })
                .collect()
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod sys {
    use super::{Pad, standard_buttons};
    use glam::Vec2;

    /// Bytes per pad: a button mask, then six `f32` (left x, y, right x,
    /// y, left trigger, right trigger), little-endian.
    const PAD_BYTES: usize = 28;
    const MAX_PADS: usize = 4;

    // Provided by `web/ember_platform.js`.
    unsafe extern "C" {
        fn ember_platform_pads(out: *mut u8, max: usize) -> i32;
        fn ember_platform_pad_names(out: *mut u8, out_len: usize) -> i32;
    }

    pub struct Pads;

    impl Pads {
        pub fn new() -> Self {
            Self
        }

        pub fn read(&mut self) -> Vec<Pad> {
            let mut buf = [0u8; PAD_BYTES * MAX_PADS];
            let n = unsafe { ember_platform_pads(buf.as_mut_ptr(), MAX_PADS) }.clamp(0, 4) as usize;
            let mut names = vec![0u8; 1024];
            let len = unsafe { ember_platform_pad_names(names.as_mut_ptr(), names.len()) };
            names.truncate(len.clamp(0, 1024) as usize);
            let names = String::from_utf8_lossy(&names).into_owned();
            let mut names = names.split('\n');
            (0..n)
                .map(|i| {
                    let pad = &buf[i * PAD_BYTES..(i + 1) * PAD_BYTES];
                    let word = |k: usize| [pad[k], pad[k + 1], pad[k + 2], pad[k + 3]];
                    let f = |k: usize| f32::from_le_bytes(word(4 + 4 * k));
                    Pad {
                        name: names.next().unwrap_or_default().to_string(),
                        down: standard_buttons(u32::from_le_bytes(word(0))),
                        left: Vec2::new(f(0), f(1)),
                        right: Vec2::new(f(2), f(3)),
                        left_trigger: f(4),
                        right_trigger: f(5),
                    }
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton as B;

    fn pad(down: &[B], left: Vec2) -> Pad {
        Pad {
            name: "Pad".into(),
            down: down.to_vec(),
            left,
            ..Default::default()
        }
    }

    #[test]
    fn two_pads_are_one_player_and_edges_come_from_the_last_frame() {
        let mut was = Vec::new();
        let mut input = Input::default();
        let pads = [
            pad(&[B::South], Vec2::new(0.2, 0.0)),
            pad(&[B::East, B::South], Vec2::new(-0.9, 0.1)),
        ];
        merge(&pads, &mut was, &mut input);
        assert_eq!(input.gamepad_pressed, [B::South, B::East]);
        assert_eq!(input.gamepad_left_stick, Vec2::new(-0.9, 0.1));
        assert_eq!(input.gamepads.len(), 2);
        merge(&pads[..1], &mut was, &mut input);
        assert!(input.gamepad_pressed.is_empty());
        assert_eq!(input.gamepad_down, [B::South]);
        assert_eq!(input.gamepad_released, [B::East]);
    }

    #[test]
    fn a_pad_pulled_out_lets_go_of_everything() {
        let mut was = Vec::new();
        let mut input = Input::default();
        merge(
            &[pad(&[B::Start, B::DPadLeft], Vec2::X)],
            &mut was,
            &mut input,
        );
        merge(&[], &mut was, &mut input);
        assert_eq!(input.gamepad_released, [B::DPadLeft, B::Start]);
        assert!(input.gamepad_down.is_empty() && input.gamepads.is_empty());
        assert_eq!(input.gamepad_left_stick, Vec2::ZERO);
    }

    #[test]
    fn a_trigger_pulled_past_half_is_also_its_button() {
        let mut was = Vec::new();
        let mut input = Input::default();
        let p = Pad {
            right_trigger: 0.7,
            left_trigger: 0.3,
            ..Default::default()
        };
        merge(&[p], &mut was, &mut input);
        assert_eq!(input.gamepad_down, [B::RightTrigger]);
        assert_eq!(input.gamepad_left_trigger, 0.3);
    }

    #[test]
    fn the_standard_web_layout_maps_by_index() {
        assert_eq!(standard_buttons(0b1), [B::South]);
        assert_eq!(standard_buttons(1 << 9 | 1 << 14), [B::Start, B::DPadLeft]);
        // Button 16 (the logo button) is not a game's.
        assert!(standard_buttons(1 << 16).is_empty());
    }
}
