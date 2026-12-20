//! `UiRoot`: the node every UI subtree hangs from.

use crate::layout::{layout_children, needs_layout};
use crate::route::{Clicks, route};
use crate::tooltip::{Tooltip, TooltipFrame, TooltipState};
use crate::widgets::{ListFrame, OptionLists};
use crate::{Control, ControlRegistry, FocusManager, PopupList, Theme, UI_Z};
use ember_core::CursorIcon;
use ember_core::Object;
use ember_scene::{DrawContext, Node, NodeContext, NodeId, NodeName};
use std::any::Any;
use std::sync::Arc;

/// Owns the theme, the control registry and the focus. Each `process`:
///
/// 1. lays out its whole subtree inside the viewport (one pass)
///    and hands the theme to every control;
/// 2. routes the frame's input to its controls and moves focus;
/// 3. opens, routes and closes the list of its
///    [`OptionButton`](crate::OptionButton)s (one at a time), then
///    emits the signals controls queued, such as
///    [`ButtonClicked`](crate::ButtonClicked) (ADR-036) and
///    [`OptionPicked`](crate::OptionPicked);
/// 4. shows the tooltip of the control the pointer rests on
///    ([`crate::tooltip`]), drawn after every control;
/// 5. at the end of the pass, after every node's `process`, lays out
///    again if a control was moved or shown since step 1 (a dropdown
///    opened by a click), so nothing is drawn a frame at its old place;
/// 6. puts the text a field copied (Cmd / Ctrl+C or X) on the
///    clipboard;
/// 7. asks for the pointer's shape ([`Control::cursor`]) with
///    `NodeContext::set_cursor`, only when it changes: a UI whose
///    controls never ask for another shape never asks. An app that
///    picks the pointer itself turns this off
///    ([`set_drives_cursor`](Self::set_drives_cursor)) and reads
///    [`cursor`](Self::cursor) instead.
///
/// Draws nothing else itself; sits at [`UI_Z`] so the UI is above the world,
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
    /// Keys the app took this frame: not routed at the next `process`.
    held: Vec<ember_input::Key>,
    tooltip: TooltipState,
    /// The clock and last press, for double clicks.
    clicks: Clicks,
    /// The shape the controls want this frame (`Default` until one
    /// asks), and whether it is sent to the window.
    cursor: CursorIcon,
    drives_cursor: bool,
    /// Its option buttons' list, and the buttons whose list opens on
    /// the next frame ([`open_option_list`](Self::open_option_list)).
    options: OptionLists,
    options_asked: Vec<NodeId>,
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
            held: Vec::new(),
            tooltip: TooltipState::default(),
            clicks: Clicks::default(),
            cursor: CursorIcon::Default,
            drives_cursor: true,
            options: OptionLists::default(),
            options_asked: Vec::new(),
        }
    }

    /// The list of one of its option buttons, while it is open.
    pub fn option_list(&self) -> Option<&PopupList> {
        self.options.list()
    }

    /// Open the list of the option button `control` on the next frame,
    /// as a click on it would (a gamepad's button, a dev aid); close it
    /// when it is the one open.
    pub fn open_option_list(&mut self, control: NodeId) {
        self.options_asked.push(control);
    }

    /// The option button whose list is open.
    pub fn option_list_owner(&self) -> Option<NodeId> {
        self.options.list().and(self.options.owner())
    }

    /// Close the option list of the root `ui_root` of `tree`, if one is
    /// open (its owner's rows were rebuilt, a dialog opened).
    pub fn close_option_list(tree: &mut ember_scene::NodeTree, ui_root: NodeId) {
        let Some(root) = tree.get_as_mut::<UiRoot>(ui_root) else {
            return;
        };
        if root.options.list().is_none() {
            return;
        }
        let mut lists = std::mem::take(&mut root.options);
        lists.close(tree);
        if let Some(root) = tree.get_as_mut::<UiRoot>(ui_root) {
            root.options = lists;
        }
    }

    /// The pointer's shape the controls want now: a pressed control's
    /// (a splitter being dragged), else the hovered one's.
    pub fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    /// Send the controls' pointer shape to the window (`true`, the
    /// default) or leave it to the app, which reads
    /// [`cursor`](Self::cursor) and decides (the editor, whose scene view
    /// has shapes of its own).
    pub fn set_drives_cursor(&mut self, on: bool) {
        self.drives_cursor = on;
    }

    /// Let keys, typed text and gamepad buttons reach the controls
    /// (`true`, the default) or not.
    pub fn set_keyboard(&mut self, on: bool) {
        self.keyboard = on;
    }

    pub fn keyboard(&self) -> bool {
        self.keyboard
    }

    /// Keep `keys` from the controls at the next `process` only: the app
    /// handled them itself this frame (a tree's Tab moves a node instead
    /// of the focus).
    pub fn hold_keys(&mut self, keys: &[ember_input::Key]) {
        self.held.extend_from_slice(keys);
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

    /// The pointer at `pos` reaches `target`, a control under this root
    /// (`me`): no control drawn after it that blocks the pointer (a
    /// dialog's scrim, a menu, a popup list) covers `pos`. Worked out
    /// now, not at the last routing, so a press on the first frame the
    /// pointer is there is judged right too. For code that reads the
    /// raw mouse instead of hover (a list's rows, a drag area).
    pub fn reaches(
        &self,
        tree: &ember_scene::NodeTree,
        me: NodeId,
        target: NodeId,
        pos: glam::Vec2,
    ) -> bool {
        let visible = crate::route::collect_controls(tree, &self.registry, me);
        let Some(at) = visible.iter().position(|&(id, _)| id == target) else {
            return true;
        };
        let inside = |mut id: NodeId| loop {
            match tree.parent(id) {
                Some(p) if p == target => return true,
                Some(p) => id = p,
                None => return false,
            }
        };
        !visible[at + 1..].iter().any(|&(id, clip)| {
            !inside(id)
                && tree
                    .get(id)
                    .and_then(|n| self.registry.cast(n))
                    .is_some_and(|c| {
                        c.base().blocks_pointer
                            && c.hit_test(pos)
                            && clip.is_none_or(|r| r.contains(pos))
                    })
        })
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

    /// The tooltip on screen, if one is.
    pub fn tooltip(&self) -> Option<&Tooltip> {
        self.tooltip.shown()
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

    fn property_doc(&self, key: &str) -> &'static str {
        crate::props::property_doc("UiRoot", key)
    }
}

impl Node for UiRoot {
    fn z(&self) -> f32 {
        UI_Z
    }

    fn wants_physics_process(&self) -> bool {
        false
    }

    fn is_ui(&self) -> bool {
        true
    }

    fn draw(&self, ctx: &mut DrawContext) {
        ctx.enter_screen_space();
    }

    fn draw_after_children(&self, ctx: &mut DrawContext) {
        self.tooltip.draw(ctx.render(), &self.theme);
        ctx.leave_screen_space();
    }

    fn draws_with_children(&self) -> bool {
        true
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let viewport = ctx.render().viewport();
        let me = ctx.current_id();
        let mut input = ctx.input().clone();
        self.clicks.wheel_mods = crate::KeyMods::of(&input);
        if !self.keyboard {
            input.keys_pressed.clear();
            input.keys_down.clear();
            input.keys_released.clear();
            input.chars_typed.clear();
            input.gamepad_pressed.clear();
            input.gamepad_down.clear();
            input.gamepad_released.clear();
        }
        let held = std::mem::take(&mut self.held);
        if !held.is_empty() {
            input.keys_pressed.retain(|k| !held.contains(k));
            input.keys_down.retain(|k| !held.contains(k));
        }
        let (tree, render) = ctx.tree_and_render();
        layout_children(tree, &self.registry, render, me, viewport, &self.theme);
        let request = self.focus_request.take();
        self.clicks.now += f64::from(dt.max(0.0));
        self.clicks.dt = dt.max(0.0);
        let mut routed = route(
            tree,
            &self.registry,
            &mut self.focus,
            me,
            &input,
            request,
            &mut self.clicks,
        );
        routed.popups.append(&mut self.options_asked);
        self.options.frame(ListFrame {
            tree,
            render,
            theme: &self.theme,
            root: me,
            window: viewport,
            input: &input,
            asked: &routed.popups,
            signals: &mut routed.signals,
        });
        let new_cursor = (routed.cursor != self.cursor).then_some(routed.cursor);
        self.cursor = routed.cursor;
        let target = routed.tooltip.and_then(|id| {
            let c = tree.get(id).and_then(|n| self.registry.cast(n))?;
            Some((id, c.base().tooltip.as_str()))
        });
        let pressed = input.mouse_left_pressed
            || input.mouse_right_pressed
            || input.mouse_middle_pressed
            || input.wheel_moved()
            || !input.keys_pressed.is_empty();
        let frame = TooltipFrame {
            target,
            pointer: input.mouse_pos,
            pressed,
            dt,
            viewport,
        };
        self.tooltip.update(frame, render, &self.theme);
        if let Some(icon) = new_cursor.filter(|_| self.drives_cursor) {
            ctx.set_cursor(icon);
        }
        if let Some(text) = routed.copied {
            ctx.copy_text(text);
        }
        for (id, signal) in routed.signals {
            signal(ctx, id);
        }
        // After every node's `process`: lay out again if a control was
        // moved or shown since (a menu opened by a click), so it is never
        // drawn for a frame at its old place.
        ctx.emit_deferred(LayoutCheck { root: me });
    }

    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<LayoutCheck>(me, |ctx, ev| {
            let me = ctx.current_id();
            if ev.root != me {
                return;
            }
            let Some((registry, theme)) = ctx
                .tree()
                .get_as_mut::<UiRoot>(me)
                .map(|r| (r.registry.clone(), Arc::clone(&r.theme)))
            else {
                return;
            };
            let viewport = ctx.render().viewport();
            let (tree, render) = ctx.tree_and_render();
            if needs_layout(tree, &registry, me) {
                layout_children(tree, &registry, render, me, viewport, &theme);
            }
        });
    }
}

/// Sent by a `UiRoot` to itself for the end of the pass: lay out again
/// if a control moved since its `process`.
#[derive(Debug, Clone, Copy)]
struct LayoutCheck {
    root: NodeId,
}
