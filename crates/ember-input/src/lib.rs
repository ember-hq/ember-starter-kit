//! Backend-agnostic input snapshot.
//!
//! The `Input` struct is produced once per frame by the backend
//! and consumed everywhere (`NodeContext`, game systems, `ember::run`).
//!
//! Two APIs cover the common cases:
//!
//! - [`Input::primary_action`] — "did the player confirm?" (Space / Enter /
//!   Left click / Gamepad South / touch). One line replaces three.
//! - [`Input::secondary_action`] — "did the player cancel?" (Escape /
//!   Backspace / Right click / Gamepad East).
//!
//! Named actions (ADR-052): an [`ActionMap`] run by an [`ActionResolver`]
//! fills [`Input::actions`]; read it with [`Input::action_pressed`],
//! [`Input::action`], [`Input::action_axis`].
//!
//! In fixed steps, [`StepInput`] keeps a press until a step has seen it.
//!
//! Everything else is a direct query: [`Input::is_key_pressed`],
//! [`Input::is_mouse_pressed`], [`Input::is_gamepad_pressed`], plus
//! iteration over [`TouchPoint`]s.

pub mod action;
pub mod gamepad;
pub mod input;
pub mod key;
pub mod layout;
pub mod mouse;
pub mod prelude;
pub mod step;
pub mod touch;

pub use action::{Action, ActionMap, ActionMapError, ActionResolver, ActionState, Swipe};
pub use gamepad::{GamepadAxis, GamepadButton};
pub use input::{Input, InputSink, NOTCH_POINTS, OpenedFile, wheel_points};
pub use key::Key;
pub use layout::{KeyLayout, PhysicalKeys};
pub use mouse::MouseButton;
pub use step::StepInput;
pub use touch::{TouchPhase, TouchPoint};
