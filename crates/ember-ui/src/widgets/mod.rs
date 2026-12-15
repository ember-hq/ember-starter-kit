//! Built-in widgets. `UiRoot::new` registers all of them.

mod button;
mod image;
mod label;
mod panel;
mod progress;
mod scroll;
mod text_edit;
mod text_input;

pub use button::{BUTTON_PADDING_H, BUTTON_PADDING_V, Button, ButtonState, ButtonStyle, HINT_GAP};
pub use image::{Image, ImageMode};
pub use label::{Alignment, Label};
pub use panel::Panel;
pub use progress::{FillDirection, PROGRESS_SIZE, ProgressBar};
pub use scroll::{SCROLL_STEP, SCROLLBAR_WIDTH, ScrollContainer};
pub use text_edit::{INDENT, TEXT_EDIT_PADDING, TextEdit, Token, next_indent, tokens};
pub use text_input::{TEXT_INPUT_PADDING, TEXT_INPUT_WIDTH, TextInput};

/// `Object` + `NodeName` for a built-in control with `name: String`
/// and `base: ControlBase` fields. `ember-ui` cannot use
/// `#[derive(Node)]` (`ember-macros` is not a dependency, see `xtask
/// check-layers`), so it writes the same impls.
///
/// With a list of its own properties (v0.3 U4), the control is scene
/// data: the list then [`props::BASE`](crate::props::BASE), read and
/// written through its `own_property` / `set_own_property` /
/// `own_hint`, then its `ControlBase`.
macro_rules! ui_object {
    ($t:ty, $class:literal) => {
        $crate::widgets::ui_object!($t, $class, []);

        impl $t {
            fn own_property(&self, _key: &str) -> Option<::ember_core::Variant> {
                None
            }
            fn set_own_property(&mut self, _key: &str, _value: &::ember_core::Variant) -> bool {
                false
            }
            fn own_hint(&self, _key: &str) -> ::ember_scene::PropertyHint {
                ::ember_scene::PropertyHint::None
            }
        }
    };
    ($t:ty, $class:literal, [$($p:literal),*]) => {
        impl ::ember_core::Object for $t {
            fn class_name() -> &'static str {
                $class
            }
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
                self
            }
        }

        impl ::ember_scene::NodeName for $t {
            fn name(&self) -> &str {
                &self.name
            }
            fn set_name(&mut self, name: ::std::string::String) {
                self.name = name;
            }
            fn property_list(&self) -> &'static [&'static str] {
                &[$($p,)* "anchors", "offset", "min_size", "expand", "visible"]
            }
            fn get_property(&self, key: &str) -> Option<::ember_core::Variant> {
                self.own_property(key)
                    .or_else(|| $crate::props::get_base(&self.base, key))
            }
            fn set_property(&mut self, key: &str, value: &::ember_core::Variant) -> bool {
                self.set_own_property(key, value)
                    || $crate::props::set_base(&mut self.base, key, value)
            }
            fn property_hint(&self, key: &str) -> ::ember_scene::PropertyHint {
                self.own_hint(key)
            }
        }
    };
}

pub(crate) use ui_object;
