//! Signals emitted by built-in controls (through `UiRoot`, ADR-036).
//!
//! Signals are broadcast: every handler of the type runs, so handlers
//! check which control sent it.
//!
//! ```ignore
//! let play = ui.add(Button::new("Play"));           // NodeId
//! ctx.connect::<ButtonClicked>(menu_id, move |ctx, ev| {
//!     if ev.button == play {
//!         ctx.emit(StartGame);
//!     }
//! });
//! ```

use ember_scene::NodeId;

/// A `Button` was clicked or activated from the keyboard / gamepad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonClicked {
    pub button: NodeId,
}

/// Keyboard focus moved. `None` means nothing is focused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusChanged {
    pub from: Option<NodeId>,
    pub to: Option<NodeId>,
}

/// A `TextInput`'s text changed (typing, Backspace, Delete).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChanged {
    pub input: NodeId,
    pub text: String,
}

/// A `ProgressBar`'s value moved (`set_value`, clamped).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueChanged {
    pub bar: NodeId,
    pub value: f32,
}

/// Enter was pressed in a focused `TextInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSubmitted {
    pub input: NodeId,
    pub text: String,
}

/// Let scripts connect to the controls' signals by name (ADR-068):
/// `clicked`, `text_changed` (text), `text_submitted` (text),
/// `value_changed` (value) and `option_picked` (index from 0, name).
/// The game's script host calls it once.
pub fn register_script_signals() {
    use ember_core::Variant;
    use ember_scene::{ScriptArg, register_signal};
    register_signal::<ButtonClicked>("clicked", |s| s.button, |_| Vec::new());
    register_signal::<TextChanged>(
        "text_changed",
        |s| s.input,
        |s| vec![ScriptArg::Value(Variant::String(s.text.clone()))],
    );
    register_signal::<TextSubmitted>(
        "text_submitted",
        |s| s.input,
        |s| vec![ScriptArg::Value(Variant::String(s.text.clone()))],
    );
    register_signal::<ValueChanged>(
        "value_changed",
        |s| s.bar,
        |s| vec![ScriptArg::Value(Variant::Float(f64::from(s.value)))],
    );
    register_signal::<crate::OptionPicked>(
        "option_picked",
        |s| s.control,
        |s| {
            vec![
                ScriptArg::Value(Variant::Int(s.index as i64)),
                ScriptArg::Value(Variant::String(s.text.clone())),
            ]
        },
    );
}
