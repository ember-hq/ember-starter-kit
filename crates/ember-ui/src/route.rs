//! Input routing for one `UiRoot` (ADR-036).

use crate::{ControlRegistry, FocusChanged, FocusManager, KeyMods, control::PendingSignal};
use ember_core::CursorIcon;
use ember_core::math::Rect;
use ember_input::{GamepadButton, Input, Key, MouseButton};
use ember_scene::{NodeId, NodeTree};
use glam::Vec2;

/// Two left presses this close in time (seconds) make a double click.
pub const DOUBLE_CLICK_TIME: f64 = 0.4;
/// … and this close in place (pixels, each way).
pub const DOUBLE_CLICK_SLOP: f32 = 4.0;

/// The UI root's clock and its last left press, to spot double clicks.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clicks {
    /// Seconds since the root started.
    pub now: f64,
    /// Seconds this frame lasted: how far controls' motions step.
    pub dt: f32,
    /// When and where the last left press was; cleared by a double
    /// click so a third press starts over.
    pub last: Option<(f64, Vec2)>,
    /// The modifiers held this frame even when the root keeps the keys
    /// from its controls (a game has them): Shift still turns the wheel
    /// sideways.
    pub wheel_mods: KeyMods,
}

impl Clicks {
    /// A left press at `pos` now: `true` when it makes a double click.
    pub fn press(&mut self, pos: Vec2) -> bool {
        let double = self.last.is_some_and(|(t, at)| {
            self.now - t <= DOUBLE_CLICK_TIME
                && (pos.x - at.x).abs() <= DOUBLE_CLICK_SLOP
                && (pos.y - at.y).abs() <= DOUBLE_CLICK_SLOP
        });
        self.last = if double { None } else { Some((self.now, pos)) };
        double
    }
}

/// Keys that move focus instead of reaching the focused control.
const NEXT_KEYS: [Key; 2] = [Key::Tab, Key::Down];
const PREV_KEYS: [Key; 1] = [Key::Up];
/// Keys that activate the focused control (also gamepad South).
const ACTIVATE_KEYS: [Key; 2] = [Key::Enter, Key::Space];

/// Visible controls under `root`, depth first in tree order, each with
/// the clip its ancestors' [`Control::clip_children`](crate::Control::clip_children)
/// put on it (`None` = unclipped). A hidden or unregistered node hides
/// its whole subtree.
pub fn collect_controls(
    tree: &NodeTree,
    registry: &ControlRegistry,
    root: NodeId,
) -> Vec<(NodeId, Option<Rect>)> {
    fn walk(
        tree: &NodeTree,
        registry: &ControlRegistry,
        id: NodeId,
        clip: Option<Rect>,
        out: &mut Vec<(NodeId, Option<Rect>)>,
    ) {
        for &kid in tree.children(id) {
            let Some(c) = tree.get(kid).and_then(|n| registry.cast(n)) else {
                continue;
            };
            if !c.base().visible {
                continue;
            }
            out.push((kid, clip));
            let inner = match (clip, c.clip_children()) {
                (Some(outer), Some(own)) => Some(
                    outer
                        .intersect(&own)
                        .unwrap_or(Rect::new(own.x, own.y, 0.0, 0.0)),
                ),
                (outer, own) => own.or(outer),
            };
            walk(tree, registry, kid, inner, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, registry, root, None, &mut out);
    out
}

/// `id` is `ancestor` or under it.
fn is_within(tree: &NodeTree, id: NodeId, ancestor: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(n) = at {
        if n == ancestor {
            return true;
        }
        at = tree.parent(n);
    }
    false
}

/// What a routing pass produced: signals to emit, in order.
pub struct Routed {
    pub signals: Vec<(NodeId, PendingSignal)>,
    /// The deepest control under the pointer that has a tooltip.
    pub tooltip: Option<NodeId>,
    /// The pointer's look: what the control being dragged from asks,
    /// else the topmost control under the pointer.
    pub cursor: CursorIcon,
    /// Text the focused field gave for the clipboard (Cmd / Ctrl+C or X).
    pub copied: Option<String>,
    /// Option buttons clicked or activated: their lists open or close.
    pub popups: Vec<NodeId>,
}

/// Keys that only modify others: pressing one alone is not "using the
/// keyboard" for focus rings.
const MODIFIERS: [Key; 8] = [
    Key::LeftShift,
    Key::RightShift,
    Key::LeftControl,
    Key::RightControl,
    Key::LeftSuper,
    Key::RightSuper,
    Key::LeftAlt,
    Key::RightAlt,
];

/// Route one frame of `input` to the controls under `root`:
///
/// 0. motion: [`animate`](crate::Control::animate) on every visible
///    control, with the clock's `dt`;
/// 1. hover: `on_mouse_enter` / `on_mouse_leave` as the pointer moves;
/// 2. mouse buttons: `on_mouse_down` to every hovered control (a left
///    press also focuses the deepest hovered focusable control and marks
///    controls `pressed`), `on_mouse_up` to hovered or pressed ones;
/// 3. wheel: `on_mouse_wheel_2d(points, mods)` (by default
///    `on_mouse_wheel(y)`), in screen points, to hovered controls;
/// 4. focus: `request` first, then a left click, then Tab / Down /
///    D-pad down (next), Up / D-pad up (previous);
/// 5. Enter / Space / gamepad South: `on_activate` on the focused control
///    (not Space if it [captures text](crate::Control::captures_text));
///    typed characters: `on_text_input`; pasted text: `on_paste`; then
///    every other pressed key: [`on_key`](crate::Control::on_key) (which
///    defaults to `on_key_press`), and Cmd / Ctrl+C or X asks a text
///    field for its selection ([`Routed::copied`]).
///
/// A press of the pointer puts focus rings away; a key or a gamepad
/// button brings them back ([`ControlBase::focus_visible`](crate::ControlBase::focus_visible)).
///
/// While the left button is held after a press on a control, that
/// control gets `on_mouse_drag` each frame; a second press close to the
/// first (`clicks`) is also an `on_double_click` to the hovered controls.
///
/// The pointer only reaches a control inside its ancestors'
/// `clip_children` rects (a `ScrollContainer` hides what is scrolled out),
/// and not a control below one that [blocks it](crate::ControlBase::blocks_pointer).
///
/// v0.1 does not consume events: every control under the pointer gets
/// them.
pub fn route(
    tree: &mut NodeTree,
    registry: &ControlRegistry,
    focus: &mut FocusManager,
    root: NodeId,
    input: &Input,
    request: Option<Option<NodeId>>,
    clicks: &mut Clicks,
) -> Routed {
    let visible = collect_controls(tree, registry, root);
    let order: Vec<NodeId> = visible.iter().map(|&(id, _)| id).collect();
    let before = focus.focused();
    let pos = input.mouse_pos;

    // 0. Motion
    for &id in &order {
        if let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n)) {
            c.animate(clicks.dt);
        }
    }
    if input.mouse_left_pressed || input.mouse_right_pressed || input.mouse_middle_pressed {
        focus.set_keyboard(false);
    }
    if input.keys_pressed.iter().any(|k| !MODIFIERS.contains(k))
        || !input.gamepad_pressed.is_empty()
    {
        focus.set_keyboard(true);
    }

    // 1. Hover. The last control in draw order that blocks the pointer
    // and is under it hides the pointer from every control before it.
    let blocker = visible
        .iter()
        .rposition(|&(id, clip)| {
            tree.get(id)
                .and_then(|n| registry.cast(n))
                .is_some_and(|c| {
                    c.base().blocks_pointer
                        && c.hit_test(pos)
                        && clip.is_none_or(|r| r.contains(pos))
                })
        })
        .unwrap_or(0);
    for (index, &(id, clip)) in visible.iter().enumerate() {
        let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n)) else {
            continue;
        };
        let inside = index >= blocker
            && c.wants_mouse()
            && c.hit_test(pos)
            && clip.is_none_or(|r| r.contains(pos));
        if inside != c.base().hovered {
            c.base_mut().hovered = inside;
            if inside {
                c.on_mouse_enter();
            } else {
                c.on_mouse_leave();
            }
        }
    }

    let tooltip = order.iter().rev().copied().find(|&id| {
        tree.get(id)
            .and_then(|n| registry.cast(n))
            .is_some_and(|c| c.base().hovered && !c.base().tooltip.is_empty())
    });

    // 2. Buttons
    let buttons = [
        (
            MouseButton::Left,
            input.mouse_left_pressed,
            input.mouse_left_released,
        ),
        (
            MouseButton::Right,
            input.mouse_right_pressed,
            input.mouse_right_released,
        ),
        (
            MouseButton::Middle,
            input.mouse_middle_pressed,
            input.mouse_middle_released,
        ),
    ];
    let mut click_focus = None;
    let double = input.mouse_left_pressed && clicks.press(pos);
    for (button, pressed, released) in buttons {
        let left = button == MouseButton::Left;
        for &id in &order {
            let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n)) else {
                continue;
            };
            let hovered = c.base().hovered;
            if pressed && hovered {
                if left {
                    c.base_mut().pressed = true;
                    if c.focusable() {
                        click_focus = Some(id); // deepest wins: later in DFS order
                    }
                }
                c.on_mouse_down(button, pos);
                if left && double {
                    c.on_double_click(pos);
                }
            }
            if released && (hovered || (left && c.base().pressed)) {
                c.on_mouse_up(button, pos);
                if left {
                    c.base_mut().pressed = false;
                }
            }
        }
    }

    // Drags: the controls the left button went down on follow it.
    if input.mouse_left_down {
        for &id in &order {
            if let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n))
                && c.base().pressed
            {
                c.on_mouse_drag(pos);
            }
        }
    }
    let cast = |id: &NodeId| tree.get(*id).and_then(|n| registry.cast(n));
    let look = |c: &dyn crate::Control| c.base().cursor.unwrap_or_else(|| c.cursor());
    let dragged = order
        .iter()
        .filter_map(cast)
        .map(|c| (c.base().pressed, look(c)))
        .find(|&(pressed, icon)| pressed && icon != CursorIcon::Default)
        .map(|(_, icon)| icon);
    let hovered = order
        .iter()
        .rev()
        .filter_map(cast)
        .find(|c| c.base().hovered)
        .map(look);
    let cursor = dragged.or(hovered).unwrap_or_default();

    // 3. Wheel
    if input.wheel_moved() {
        let held = KeyMods::of(input);
        let mods = KeyMods {
            shift: held.shift || clicks.wheel_mods.shift,
            command: held.command || clicks.wheel_mods.command,
            alt: held.alt || clicks.wheel_mods.alt,
        };
        let delta = input.wheel_points();
        for &id in &order {
            if let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n))
                && c.base().hovered
            {
                c.on_mouse_wheel_2d(delta, mods);
            }
        }
    }

    // 4. Focus, kept inside the last control that traps it (a modal
    // dialog), if one shows.
    let trap = order.iter().rev().copied().find(|&id| {
        tree.get(id)
            .and_then(|n| registry.cast(n))
            .is_some_and(|c| c.base().traps_focus)
    });
    let inside = |id: NodeId| trap.is_none_or(|t| is_within(tree, id, t));
    if click_focus.is_some_and(|id| !inside(id)) {
        click_focus = None;
    }
    let focusables: Vec<NodeId> = order
        .iter()
        .copied()
        .filter(|&id| {
            inside(id)
                && tree
                    .get(id)
                    .and_then(|n| registry.cast(n))
                    .is_some_and(|c| c.focusable())
        })
        .collect();
    focus.validate(&focusables);
    if let Some(target) = request {
        let target = target.filter(|t| focusables.contains(t));
        focus.set(tree, registry, target);
    }
    if click_focus.is_some() {
        focus.set(tree, registry, click_focus);
    }
    if !focusables.is_empty() {
        for (button, forward) in [
            (GamepadButton::DPadDown, true),
            (GamepadButton::DPadUp, false),
        ] {
            if input.is_gamepad_pressed(button) {
                let target = focus.neighbour(&focusables, forward);
                focus.set(tree, registry, target);
            }
        }
    }
    let mut keys_for_control = Vec::new();
    let keys_captured = focus
        .focused()
        .and_then(|id| tree.get(id))
        .and_then(|n| registry.cast(n))
        .is_some_and(|c| c.captures_keys());
    for &key in &input.keys_pressed {
        if keys_captured {
            keys_for_control.push(key);
            continue;
        }
        let step = if NEXT_KEYS.contains(&key) {
            Some(true)
        } else if PREV_KEYS.contains(&key) {
            Some(false)
        } else {
            None
        };
        match step {
            Some(forward) if !focusables.is_empty() => {
                let target = focus.neighbour(&focusables, forward);
                focus.set(tree, registry, target);
            }
            _ => keys_for_control.push(key),
        }
    }

    // 5. Activation and keys for the focused control
    let mut copied = None;
    if let Some(id) = focus.focused()
        && let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n))
    {
        c.base_mut().focus_visible = focus.keyboard();
        let mods = KeyMods::of(input);
        // A text field types Space instead of activating on it.
        let captures = c.captures_text();
        let activates = |k: &Key| {
            ACTIVATE_KEYS.contains(k) && !(captures && *k == Key::Space) && !keys_captured
        };
        let gamepad = input.is_gamepad_pressed(GamepadButton::South);
        if gamepad || keys_for_control.iter().any(activates) {
            c.on_activate();
        }
        // Text first: "type, then Backspace" in one frame erases the
        // typed character, not the one before it.
        for &ch in input.chars_typed.iter().filter(|ch| !ch.is_control()) {
            c.on_text_input(ch);
        }
        if let Some(text) = &input.pasted {
            c.on_paste(text);
        }
        for key in keys_for_control.iter().filter(|k| !activates(k)) {
            if mods.command && captures && matches!(key, Key::C | Key::X) {
                copied = c.copy_selection(*key == Key::X).or(copied);
            }
            c.on_key(*key, mods);
        }
    }

    // Collect queued signals, in tree order, after the focus change.
    let mut signals: Vec<(NodeId, PendingSignal)> = Vec::new();
    let after = focus.focused();
    if after != before {
        signals.push((
            root,
            Box::new(move |ctx, _| {
                ctx.emit(FocusChanged {
                    from: before,
                    to: after,
                })
            }),
        ));
    }
    let mut popups = Vec::new();
    for &id in &order {
        if let Some(c) = tree.get_mut(id).and_then(|n| registry.cast_mut(n)) {
            for s in c.base_mut().take_signals() {
                signals.push((id, s));
            }
            if std::mem::take(&mut c.base_mut().popup_request) {
                popups.push(id);
            }
        }
    }
    Routed {
        signals,
        tooltip,
        cursor,
        copied,
        popups,
    }
}
