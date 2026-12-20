//! Retained-mode UI on top of the scene tree: `Control` nodes, anchors,
//! themes and a `UiRoot` that lays its subtree out once per frame.
//!
//! ADR-034 maps the UI onto `ember_scene`:
//!
//! - every control embeds a [`ControlBase`] and implements [`Control`];
//! - [`control_node!`] writes its `impl Node` (z, visibility, draw);
//! - [`UiRoot`] owns the [`Theme`] and a [`ControlRegistry`] that turns
//!   tree nodes back into controls for layout and input;
//! - [`UiRoot`] also routes input, moves focus and emits control signals
//!   such as [`ButtonClicked`] (ADR-036).
//!
//! ```ignore
//! #[derive(Node)]
//! #[class_name = "Badge"]
//! struct Badge { name: String, base: ControlBase }
//!
//! impl Control for Badge {
//!     fn base(&self) -> &ControlBase { &self.base }
//!     fn base_mut(&mut self) -> &mut ControlBase { &mut self.base }
//!     fn draw_control(&self, ui: &mut UiDrawContext) {
//!         let bg = ui.theme().panel_bg;
//!         ui.draw_background(self.rect(), bg);
//!     }
//! }
//! ember_ui::control_node!(Badge);
//! ```

mod classes;
mod control;
mod draw;
mod focus;
pub mod layout;
mod measure;
pub mod props;
mod registry;
mod root;
mod route;
mod signals;
pub mod text;
mod theme;
pub mod tooltip;
pub mod widgets;

pub use classes::{UI_CLASSES, register_classes};
pub use control::{
    ChildLayout, Control, ControlBase, ControlExt, KeyMods, draw_control_after_children,
    draw_control_node,
};
pub use draw::{FOCUS_RING, SHADOW_DROP, SHADOW_SPREAD, UiDrawContext, draw_shadow};
pub use focus::FocusManager;
pub use layout::{Anchors, HBox, Margins, Stretch, StretchMode, VBox};
pub use measure::Measure;
pub use registry::ControlRegistry;
pub use root::UiRoot;
pub use route::{DOUBLE_CLICK_SLOP, DOUBLE_CLICK_TIME, collect_controls};
pub use signals::{
    ButtonClicked, FocusChanged, TextChanged, TextSubmitted, ValueChanged, register_script_signals,
};
pub use theme::{
    CARET_BLINK, FontRole, MOTION_TIME, TextRole, Theme, contrast, ease, mix, step_toward,
    with_alpha,
};
pub use tooltip::{TOOLTIP_DELAY, Tooltip};
pub use widgets::{
    Alignment, Button, ButtonIcon, ButtonState, ButtonStyle, FillDirection, Icon, IconImage, Image,
    ImageMode, Joined, Keycap, KeycapClosed, Label, OptionButton, OptionPicked, Panel, PopupFrame,
    PopupItem, PopupList, PopupOpen, PopupPlace, ProgressBar, ScrollContainer, SegmentPicked,
    Segmented, Splitter, SplitterEdge, SplitterMoved, Switch, TextEdit, TextInput, Toggled,
};

/// Draw layer of every UI node: above the game world.
pub const UI_Z: f32 = 100.0;

/// Paths used by [`control_node!`]; not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use ember_core::math::Rect;
    pub use ember_scene::{DrawContext, Node, NodeContext};
}

/// Implement `ember_scene::Node` for a control: UI z-layer, visibility from
/// [`ControlBase::visible`], `draw` forwarding to
/// [`Control::draw_control`] and `draw_after_children` to
/// [`Control::draw_overlay`] (closing the children clip, ADR-035). Use
/// it instead of writing `impl Node` by hand (games extend
/// `Control`, not `Node`).
#[macro_export]
macro_rules! control_node {
    ($t:ty) => {
        impl $crate::__private::Node for $t {
            fn z(&self) -> f32 {
                $crate::UI_Z
            }
            fn visible(&self) -> bool {
                $crate::Control::base(self).visible
            }
            fn draw(&self, ctx: &mut $crate::__private::DrawContext) {
                $crate::draw_control_node(self, ctx);
            }
            fn draw_after_children(&self, ctx: &mut $crate::__private::DrawContext) {
                $crate::draw_control_after_children(self, ctx);
            }
            fn draws_with_children(&self) -> bool {
                true
            }
            fn is_ui(&self) -> bool {
                true
            }
            // A control has no `process`: the passes skip it (v0.5).
            fn wants_process(&self) -> bool {
                false
            }
            fn wants_physics_process(&self) -> bool {
                false
            }
            fn ready(&mut self, ctx: &mut $crate::__private::NodeContext) {
                $crate::Control::control_ready(self, ctx);
            }
            /// Its laid-out rect: what the editor picks and outlines.
            fn local_bounds(&self) -> Option<$crate::__private::Rect> {
                let r = $crate::Control::base(self).rect;
                (r.w > 0.0 || r.h > 0.0).then_some(r)
            }
        }
    };
}

pub mod prelude {
    pub use crate::{
        Alignment, Anchors, Button, ButtonClicked, ButtonIcon, ButtonState, ButtonStyle,
        ChildLayout, Control, ControlBase, ControlExt, ControlRegistry, FillDirection,
        FocusChanged, FocusManager, FontRole, HBox, Icon, IconImage, Image, ImageMode, Joined,
        KeyMods, Keycap, KeycapClosed, Label, Margins, Measure, OptionButton, OptionPicked, Panel,
        PopupItem, PopupList, PopupOpen, PopupPlace, ProgressBar, ScrollContainer, SegmentPicked,
        Segmented, Splitter, SplitterEdge, SplitterMoved, Stretch, StretchMode, Switch,
        TextChanged, TextEdit, TextInput, TextRole, TextSubmitted, Theme, Toggled, UI_Z,
        UiDrawContext, UiRoot, VBox, ValueChanged, control_node,
    };
}
