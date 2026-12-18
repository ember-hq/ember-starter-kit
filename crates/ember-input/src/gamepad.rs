//! Gamepad buttons and axes (ADR-095). Buttons are named by place, as on
//! an Xbox pad: `South` is A, Cross on a PlayStation, B on a Switch.
//! Axes are halves of a stick, or a trigger, each from 0 to 1, so an
//! action binds "left stick left" as it binds a key.

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum GamepadButton {
    /// The "confirm" button — South (Xbox A, PS Cross, Switch B).
    /// Part of `primary_action()` per ADR-010.
    South,
    /// The "cancel" button — East (Xbox B, PS Circle, Switch A).
    /// Part of `secondary_action()` per ADR-010.
    East,
    North,
    West,
    Start,
    Select,
    LeftBumper,
    RightBumper,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    /// The triggers, as buttons: pulled more than halfway.
    LeftTrigger,
    RightTrigger,
    /// Pressing a stick in.
    LeftThumb,
    RightThumb,
}

impl GamepadButton {
    /// Every button, in the order the editor lists them.
    pub const ALL: [Self; 16] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
        Self::LeftBumper,
        Self::RightBumper,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftThumb,
        Self::RightThumb,
        Self::Start,
        Self::Select,
    ];
}

/// Half of a stick, or a trigger: how far it is pushed that way, 0 to 1.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum GamepadAxis {
    LeftStickLeft,
    LeftStickRight,
    LeftStickUp,
    LeftStickDown,
    RightStickLeft,
    RightStickRight,
    RightStickUp,
    RightStickDown,
    LeftTrigger,
    RightTrigger,
}

impl GamepadAxis {
    /// Every axis, in the order the editor lists them.
    pub const ALL: [Self; 10] = [
        Self::LeftStickLeft,
        Self::LeftStickRight,
        Self::LeftStickUp,
        Self::LeftStickDown,
        Self::RightStickLeft,
        Self::RightStickRight,
        Self::RightStickUp,
        Self::RightStickDown,
        Self::LeftTrigger,
        Self::RightTrigger,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn south_and_east_are_distinct() {
        assert_ne!(GamepadButton::South, GamepadButton::East);
    }

    #[test]
    fn dpad_directions_are_distinct() {
        let all = [
            GamepadButton::DPadUp,
            GamepadButton::DPadDown,
            GamepadButton::DPadLeft,
            GamepadButton::DPadRight,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
