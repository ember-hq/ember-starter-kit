//! `UiRoot`: the node every UI subtree hangs from.

use crate::layout::layout_children;
use crate::route::route;
use crate::{Control, ControlRegistry, FocusManager, Theme, UI_Z};
use ember_core::Object;
use ember_scene::{DrawContext, Node, NodeContext, NodeId, NodeName};
use std::any::Any;
use std::sync::Arc;

/// Owns the theme, the control registry and the focus. Each `process`:
///
/// 1. lays out its whole subtree inside the viewport (one pass)
///    and hands the theme to every control;
/// 2. routes the frame's input to its controls and moves focus;
/// 3. emits the signals controls queued, such as
///    [`ButtonClicked`](crate::ButtonClicked) (ADR-036).
///
/// Draws nothing itself; sits at [`UI_Z`] so the UI is above the world,
/// and in screen space: a `Camera2D` moving the world does not move it
/// (ADR-069).
///
/// With the keyboard off ([`set_keyboard`](Self::set_keyboard)), keys,
/// typed text and gamepad buttons do not reach its controls (focus does
/// not move, nothing is activated); the pointer still does. For a HUD
/// over play, where the keys belong to the game (the editor's Play,
/// ADR-056).
pub struct UiRoot {
    name: String,
    theme: Arc<Theme>,
    registry: ControlRegistry,
    focus: FocusManager,
    focus_request: Option<Option<NodeId>>,
    keyboard: bool,
}

impl UiRoot {
    pub fn new(theme: Theme) -> Self {
        Self {
            name: "UiRoot".into(),
            theme: Arc::new(theme),
            registry: ControlRegistry::with_builtins(),
            focus: FocusManager::new(),
            focus_request: None,
            keyboard: true,
        }
    }

    /// Let keys, typed text and gamepad buttons reach the controls
    /// (`true`, the default) or not.
    pub fn set_keyboard(&mut self, on: bool) {
        self.keyboard = on;
    }

    pub fn keyboard(&self) -> bool {
        self.keyboard
    }

    /// Make a custom control type visible to layout and input. Built-in
    /// widgets are already registered.
    pub fn register<T: Control>(mut self) -> Self {
        self.registry.register::<T>();
        self
    }

    pub fn registry(&self) -> &ControlRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut ControlRegistry {
        &mut self.registry
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The focused control, if any.
    pub fn focused(&self) -> Option<NodeId> {
        self.focus.focused()
    }

    /// Focus `id` (or clear focus with `None`) at the next `process`.
    /// Ignored if `id` is not a visible, focusable control by then.
    pub fn request_focus(&mut self, id: Option<NodeId>) {
        self.focus_request = Some(id);
    }

    /// Replace the theme; controls pick it up at the next layout.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = Arc::new(theme);
    }
}

impl Default for UiRoot {
    fn default() -> Self {
        Self::new(Theme::dark())
    }
}

impl Object for UiRoot {
    fn class_name() -> &'static str {
        "UiRoot"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl NodeName for UiRoot {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    /// Saved (U4): `theme` (`"dark"` or `"light"`) and `keyboard`.
    fn property_list(&self) -> &'static [&'static str] {
        &["theme", "keyboard"]
    }

    fn get_property(&self, key: &str) -> Option<ember_core::Variant> {
        use ember_core::Variant;
        Some(match key {
            "theme" => Variant::String(
                if *self.theme == Theme::light() {
                    "light"
                } else {
                    "dark"
                }
                .into(),
            ),
            "keyboard" => Variant::Bool(self.keyboard),
            _ => return None,
        })
    }

    fn set_property(&mut self, key: &str, value: &ember_core::Variant) -> bool {
        use ember_core::Variant;
        match (key, value) {
            ("theme", Variant::String(s)) if s == "dark" => self.set_theme(Theme::dark()),
            ("theme", Variant::String(s)) if s == "light" => self.set_theme(Theme::light()),
            ("keyboard", Variant::Bool(b)) => self.keyboard = *b,
            _ => return false,
        }
        true
    }

    fn property_hint(&self, key: &str) -> ember_scene::PropertyHint {
        match key {
            "theme" => ember_scene::PropertyHint::Enum(&["dark", "light"]),
            _ => ember_scene::PropertyHint::None,
        }
    }
}

impl Node for UiRoot {
    fn z(&self) -> f32 {
        UI_Z
    }

    fn draw(&self, ctx: &mut DrawContext) {
        ctx.enter_screen_space();
    }

    fn draw_after_children(&self, ctx: &mut DrawContext) {
        ctx.leave_screen_space();
    }

    fn draws_with_children(&self) -> bool {
        true
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        let viewport = ctx.render().viewport();
        let me = ctx.current_id();
        let mut input = ctx.input().clone();
        if !self.keyboard {
            input.keys_pressed.clear();
            input.keys_down.clear();
            input.keys_released.clear();
            input.chars_typed.clear();
            input.gamepad_pressed.clear();
            input.gamepad_down.clear();
            input.gamepad_released.clear();
        }
        let (tree, render) = ctx.tree_and_render();
        layout_children(tree, &self.registry, render, me, viewport, &self.theme);
        let request = self.focus_request.take();
        let routed = route(tree, &self.registry, &mut self.focus, me, &input, request);
        for (id, signal) in routed.signals {
            signal(ctx, id);
        }
    }
}
