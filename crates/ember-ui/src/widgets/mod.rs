//! Built-in widgets. `UiRoot::new` registers all of them.

mod button;
mod icon;
mod image;
mod keycap;
mod label;
mod option_button;
mod panel;
mod popup_list;
mod progress;
mod scroll;
mod segmented;
mod splitter;
mod switch;
mod text_edit;
mod text_input;

pub use button::{
    BADGE_PAD, BUTTON_PADDING_H, BUTTON_PADDING_V, Button, ButtonIcon, ButtonState, ButtonStyle,
    CHECK_INDENT, CHEVRON_W, HINT_GAP, Joined, MARK_SIZE,
};
pub use icon::{ICON_GAP, ICON_SIZE, Icon, IconImage};
pub use image::{Image, ImageMode};
pub use keycap::{KEYCAP_H, Keycap, KeycapClosed};
pub use label::{Alignment, Label};
pub(crate) use option_button::{ListFrame, OptionLists};
pub use option_button::{OptionButton, OptionPicked};
pub use panel::Panel;
pub use popup_list::{
    POPUP_GAP, POPUP_MIN_W, POPUP_PAD, POPUP_ROWS, PopupFrame, PopupItem, PopupList, PopupOpen,
    PopupPlace, SEPARATOR_H, place_popup, popup_place,
};
pub use progress::{FillDirection, PROGRESS_SIZE, ProgressBar};
pub use scroll::{SCROLL_STEP, SCROLLBAR_WIDTH, ScrollContainer};
pub use segmented::{SegmentPicked, Segmented};
pub use splitter::{
    GRIP_LENGTH, GRIP_THICKNESS, SPLITTER_GRAB, Splitter, SplitterEdge, SplitterMoved,
};
pub use switch::{SWITCH_SIZE, Switch, Toggled};
pub use text_edit::{INDENT, TEXT_EDIT_PADDING, TextEdit, Token, next_indent, tokens};
pub use text_input::{
    PREFIX_W, TEXT_INPUT_PADDING, TEXT_INPUT_PADDING_H, TEXT_INPUT_WIDTH, TextInput,
};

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
            fn property_doc(&self, key: &str) -> &'static str {
                $crate::props::property_doc($class, key)
            }
        }
    };
}

pub(crate) use ui_object;
