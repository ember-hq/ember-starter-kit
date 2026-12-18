//! The `Control` trait and the state every control embeds.

use crate::{Anchors, Measure, Theme, UiDrawContext};
use ember_core::CursorIcon;
use ember_core::math::Rect;
use ember_input::{Key, MouseButton};
use ember_scene::{DrawContext, Node, NodeContext, NodeId, Signal};
use glam::Vec2;
use std::sync::Arc;

/// A signal a control asked to emit; `UiRoot` runs it with the control's
/// id after routing input (ADR-036).
pub(crate) type PendingSignal = Box<dyn FnOnce(&mut NodeContext<'_>, NodeId) + Send + Sync>;

/// State shared by every control. Embed one and return it from
/// [`Control::base`] / [`Control::base_mut`]; the trait's defaults read it.
///
/// `rect`, `theme`, `focused`, `hovered` and `pressed` are written by the
/// UI root each frame; the rest is the control's own configuration.
pub struct ControlBase {
    /// Final rect in screen pixels, set by the parent's layout.
    pub rect: Rect,
    /// Where the control sits in its parent when the parent does not
    /// arrange its children.
    pub anchors: Anchors,
    /// Pixel offset added to the anchored position.
    pub offset: Vec2,
    /// Smallest size the control accepts; also the size used when the
    /// anchors give zero width or height (e.g. `Anchors::TOP_LEFT`).
    pub min_size: Vec2,
    pub visible: bool,
    pub focused: bool,
    pub hovered: bool,
    /// The left mouse button went down on this control and has not been
    /// released yet; it still gets `on_mouse_up` if the pointer left.
    pub pressed: bool,
    /// Focused, and the focus came from the keyboard (Tab, the arrows, a
    /// gamepad) rather than a click: the control shows its focus ring
    /// even where the theme hides rings after a click (the web's
    /// `:focus-visible`). Written by the UI root.
    pub focus_visible: bool,
    /// The UI root's theme, handed down during layout.
    pub theme: Arc<Theme>,
    /// In a `VBox` / `HBox`: take a share of the room left on the main
    /// axis (to push the next children to the far end, or fill a row).
    pub expand: bool,
    /// The pointer stops here: controls drawn below this one (earlier in
    /// tree order, outside its subtree) do not see it while it is over
    /// this control. For popups, menus and dialogs.
    pub blocks_pointer: bool,
    /// Keyboard focus stays in this control's subtree while it shows:
    /// Tab and the arrows only move among its controls, a click outside
    /// does not take the focus, and a control outside that had it loses
    /// it. For a modal dialog. With several, the last in tree order wins.
    pub traps_focus: bool,
    /// Shown near the pointer once it rests on the control (empty: no
    /// tooltip). See [`crate::tooltip`].
    pub tooltip: String,
    /// The pointer's look over this control (and while dragging from
    /// it) instead of its own [`Control::cursor`]: a label that scrubs
    /// a number shows the left–right arrows. `None`: the control's own.
    pub cursor: Option<CursorIcon>,
    /// What the last layout pass placed it with ([`LayoutKey`]): a
    /// control moved or shown after it is laid out again before the
    /// frame is drawn.
    pub(crate) laid_out: Option<LayoutKey>,
    /// An [`OptionButton`](crate::OptionButton) was clicked: its root
    /// opens or closes its list after routing.
    pub(crate) popup_request: bool,
    outbox: Vec<PendingSignal>,
}

/// The settings a control's place comes from: anchors, offset, minimum
/// size and visibility.
pub(crate) type LayoutKey = (Anchors, Vec2, Vec2, bool);

impl ControlBase {
    /// Its [`LayoutKey`] now.
    pub(crate) fn layout_key(&self) -> LayoutKey {
        (self.anchors, self.offset, self.min_size, self.visible)
    }
}

impl Default for ControlBase {
    fn default() -> Self {
        Self {
            rect: Rect::default(),
            anchors: Anchors::TOP_LEFT,
            offset: Vec2::ZERO,
            min_size: Vec2::ZERO,
            visible: true,
            focused: false,
            hovered: false,
            pressed: false,
            focus_visible: false,
            theme: Arc::new(Theme::dark()),
            expand: false,
            blocks_pointer: false,
            traps_focus: false,
            tooltip: String::new(),
            cursor: None,
            laid_out: None,
            popup_request: false,
            outbox: Vec::new(),
        }
    }
}

/// Clones the configuration and state; queued signals are not cloned.
impl Clone for ControlBase {
    fn clone(&self) -> Self {
        Self {
            rect: self.rect,
            anchors: self.anchors,
            offset: self.offset,
            min_size: self.min_size,
            visible: self.visible,
            focused: self.focused,
            hovered: self.hovered,
            pressed: self.pressed,
            focus_visible: self.focus_visible,
            theme: Arc::clone(&self.theme),
            expand: self.expand,
            blocks_pointer: self.blocks_pointer,
            traps_focus: self.traps_focus,
            tooltip: self.tooltip.clone(),
            cursor: self.cursor,
            laid_out: self.laid_out,
            popup_request: false,
            outbox: Vec::new(),
        }
    }
}

impl std::fmt::Debug for ControlBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlBase")
            .field("rect", &self.rect)
            .field("anchors", &self.anchors)
            .field("offset", &self.offset)
            .field("min_size", &self.min_size)
            .field("visible", &self.visible)
            .field("focused", &self.focused)
            .field("hovered", &self.hovered)
            .field("pressed", &self.pressed)
            .field("tooltip", &self.tooltip)
            .field("cursor", &self.cursor)
            .field("queued_signals", &self.outbox.len())
            .finish()
    }
}

impl ControlBase {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_anchors(mut self, anchors: Anchors) -> Self {
        self.anchors = anchors;
        self
    }

    pub fn with_offset(mut self, offset: Vec2) -> Self {
        self.offset = offset;
        self
    }

    pub fn with_min_size(mut self, min_size: Vec2) -> Self {
        self.min_size = min_size;
        self
    }

    /// Queue a signal for `UiRoot` to emit after this frame's input
    /// routing. `make` receives the control's `NodeId` (ADR-036):
    /// `self.base.emit(|id| ButtonClicked { button: id })`.
    pub fn emit<T: Signal>(&mut self, make: impl FnOnce(NodeId) -> T + Send + Sync + 'static) {
        self.outbox
            .push(Box::new(move |ctx, id| ctx.emit(make(id))));
    }

    /// Number of signals waiting to be emitted.
    pub fn queued_signals(&self) -> usize {
        self.outbox.len()
    }

    pub(crate) fn take_signals(&mut self) -> Vec<PendingSignal> {
        std::mem::take(&mut self.outbox)
    }
}

/// What a parent sees of one child during layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChildLayout {
    pub id: NodeId,
    pub anchors: Anchors,
    pub offset: Vec2,
    pub min_size: Vec2,
    /// The child's desired size: its own `measure`, combined with its
    /// children's through `measure_children`, at least `min_size`.
    pub desired: Vec2,
    /// [`ControlBase::expand`].
    pub expand: bool,
}

impl ChildLayout {
    /// The rect anchors give inside `parent`, plus the offset; a zero
    /// width or height falls back to the desired size (at least
    /// `min_size`).
    pub fn anchored_rect(&self, parent: Rect) -> Rect {
        let r = self.anchors.compute_rect(parent);
        let size = self.desired.max(self.min_size);
        let w = if r.w > 0.0 { r.w } else { size.x };
        let h = if r.h > 0.0 { r.h } else { size.y };
        Rect::new(r.x + self.offset.x, r.y + self.offset.y, w, h)
    }
}

/// A UI element: a scene node with a rect, laid out by its parent.
///
/// Required: [`base`](Self::base), [`base_mut`](Self::base_mut),
/// [`draw_control`](Self::draw_control). Everything else has a default
/// built on [`ControlBase`]. Pair the impl with [`crate::control_node!`].
pub trait Control: Node {
    fn base(&self) -> &ControlBase;
    fn base_mut(&mut self) -> &mut ControlBase;

    /// Draw the control. Children are drawn afterwards by the tree.
    fn draw_control(&self, ui: &mut UiDrawContext<'_, '_>);

    /// The node entered the tree ([`Node::ready`](ember_scene::Node::ready),
    /// forwarded by [`control_node!`](crate::control_node)): load what
    /// the control's properties name (an `Image`'s texture, U4).
    fn control_ready(&mut self, _ctx: &mut ember_scene::NodeContext) {}

    /// Draw on top of the children (after the whole subtree drew).
    /// Runs outside [`clip_children`](Self::clip_children), so a
    /// scrollbar drawn here is not clipped (ADR-035).
    fn draw_overlay(&self, _ui: &mut UiDrawContext<'_, '_>) {}

    /// Clip the children's drawing to this rect (screen pixels). `None`
    /// (default) = no clip. Must not change between `draw` and
    /// `draw_overlay` of one frame (it is read in both).
    fn clip_children(&self) -> Option<Rect> {
        None
    }

    // --- Layout ---

    /// Desired size of the control itself (text, image…) given the space
    /// the parent offers. Default: `min_size()`.
    fn measure(&self, _available: Vec2, _m: &Measure) -> Vec2 {
        self.min_size()
    }

    /// [`Control::measure`] depends on the `available` size it is given.
    /// Default `false`: the size comes from the control's own content, so
    /// one layout pass measures it once and reuses the result at every
    /// level (most controls). A control whose size follows the space the
    /// parent offers returns `true`, and is measured again each time.
    fn measure_uses_available(&self) -> bool {
        false
    }

    /// Combine the control's own desired size with its children's
    /// (measured first, bottom-up). Containers override this; the default
    /// ignores children.
    fn measure_children(&self, own: Vec2, _children: &[Vec2]) -> Vec2 {
        own
    }

    fn rect(&self) -> Rect {
        self.base().rect
    }

    fn set_rect(&mut self, rect: Rect) {
        self.base_mut().rect = rect;
    }

    /// The area children are laid out in. Default: the whole rect.
    /// Containers with padding or a scroll offset override it.
    fn content_rect(&self) -> Rect {
        self.rect()
    }

    fn anchors(&self) -> Anchors {
        self.base().anchors
    }

    fn min_size(&self) -> Vec2 {
        self.base().min_size
    }

    /// Containers (`VBox`, `HBox`, …) return one rect per child, in
    /// child order. `None` (default) places each child by its anchors.
    fn arrange_children(&self, _content: Rect, _children: &[ChildLayout]) -> Option<Vec<Rect>> {
        None
    }

    /// Called after layout placed this control's children, with their
    /// final rects in child order. Lets a container remember what it
    /// holds (e.g. `ScrollContainer`'s content height).
    fn children_arranged(&mut self, _rects: &[Rect]) {}

    /// Hidden children take no room: they are left out when this
    /// control measures and arranges its children (a `VBox` or `HBox`
    /// [collapsing hidden](crate::VBox::collapsing_hidden) ones). Off by
    /// default: a hidden child keeps its place.
    fn collapses_hidden(&self) -> bool {
        false
    }

    // --- Input (routed by `UiRoot`, ADR-036) ---

    fn focusable(&self) -> bool {
        false
    }

    /// Is `pos` (screen pixels) over this control? Defaults to its rect;
    /// round or irregular controls narrow it. Routing (hover, clicks,
    /// wheel) uses it.
    fn hit_test(&self, pos: Vec2) -> bool {
        self.rect().contains(pos)
    }

    fn wants_mouse(&self) -> bool {
        true
    }

    fn on_mouse_enter(&mut self) {}
    fn on_mouse_leave(&mut self) {}
    fn on_mouse_down(&mut self, _button: MouseButton, _pos: Vec2) {}
    fn on_mouse_up(&mut self, _button: MouseButton, _pos: Vec2) {}
    /// The left button went down on this control and is still held:
    /// called every frame of the drag with the pointer's position
    /// (screen pixels), wherever it went, the frame of the press
    /// included. A splitter follows it.
    fn on_mouse_drag(&mut self, _pos: Vec2) {}
    /// A second left press close to the first one (in time and place,
    /// [`DOUBLE_CLICK_TIME`](crate::DOUBLE_CLICK_TIME)) while the
    /// pointer is over this control; sent after its `on_mouse_down`.
    fn on_double_click(&mut self, _pos: Vec2) {}
    /// The pointer's look while it is over this control, or dragging
    /// from it ([`CursorIcon::Default`] for most).
    fn cursor(&self) -> CursorIcon {
        CursorIcon::Default
    }
    /// The wheel moved over this control: `delta` screen points, up
    /// (away from the user) positive. A trackpad sends a little every
    /// frame, a mouse wheel [`NOTCH_POINTS`](ember_input::NOTCH_POINTS)
    /// a notch.
    fn on_mouse_wheel(&mut self, _delta: f32) {}
    /// The wheel moved over this control on both axes: `delta` screen
    /// points (x: a trackpad's sideways swipe or a tilting wheel,
    /// positive towards the left; y as [`on_mouse_wheel`](Self::on_mouse_wheel)),
    /// with the modifiers held (Shift turns a wheel sideways for a
    /// control that scrolls both ways). Default: the vertical part to
    /// `on_mouse_wheel`, which most controls implement.
    fn on_mouse_wheel_2d(&mut self, delta: Vec2, _mods: KeyMods) {
        self.on_mouse_wheel(delta.y);
    }
    fn on_key_press(&mut self, _key: Key) {}
    /// A key pressed while focused, with the modifiers held. Default:
    /// [`on_key_press`](Self::on_key_press), which most controls
    /// implement; a text field overrides this one for Shift to select
    /// and Cmd / Ctrl+A to select everything.
    fn on_key(&mut self, key: Key, _mods: KeyMods) {
        self.on_key_press(key);
    }
    /// Cmd / Ctrl+C (`cut` false) or +X (`cut` true) while focused: the
    /// text to put on the clipboard, if there is a selection (a cut also
    /// removes it). Default: nothing.
    fn copy_selection(&mut self, _cut: bool) -> Option<String> {
        None
    }
    /// Once a frame while the control shows, before input is routed:
    /// `dt` seconds passed. For small motions (a switch's knob sliding,
    /// a caret blinking); read `base().theme.reduce_motion` to skip them.
    fn animate(&mut self, _dt: f32) {}
    /// A typed character (from `Input::chars_typed`, control characters
    /// removed) while focused.
    fn on_text_input(&mut self, _ch: char) {}
    /// Text the player pasted (`Input::pasted`, ADR-093) while focused.
    /// By default each character but control ones is typed.
    fn on_paste(&mut self, text: &str) {
        for ch in text.chars().filter(|ch| !ch.is_control()) {
            self.on_text_input(ch);
        }
    }
    /// `true` for text entry: Space types a space instead of activating
    /// the control (Enter still activates).
    fn captures_text(&self) -> bool {
        false
    }
    /// `true` for a code editor: Tab and the arrows reach the control
    /// instead of moving focus (Escape still leaves it).
    fn captures_keys(&self) -> bool {
        false
    }
    /// Enter / Space / gamepad South while focused.
    fn on_activate(&mut self) {}
    fn on_focus(&mut self) {}
    fn on_blur(&mut self) {}
}

/// The modifier keys held with a key press. `command` is Cmd on macOS
/// or Ctrl elsewhere (either counts on every platform).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyMods {
    pub shift: bool,
    pub command: bool,
    pub alt: bool,
}

impl KeyMods {
    /// The modifiers `input` holds down.
    pub fn of(input: &ember_input::Input) -> Self {
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        Self {
            shift: down(&[Key::LeftShift, Key::RightShift]),
            command: down(&[
                Key::LeftSuper,
                Key::RightSuper,
                Key::LeftControl,
                Key::RightControl,
            ]),
            alt: down(&[Key::LeftAlt, Key::RightAlt]),
        }
    }
}

/// Builder helpers available on every control:
/// `Label::new("Play").with_anchors(Anchors::CENTER)`.
pub trait ControlExt: Control + Sized {
    fn with_anchors(mut self, anchors: Anchors) -> Self {
        self.base_mut().anchors = anchors;
        self
    }

    fn with_offset(mut self, offset: Vec2) -> Self {
        self.base_mut().offset = offset;
        self
    }

    fn with_min_size(mut self, min_size: Vec2) -> Self {
        self.base_mut().min_size = min_size;
        self
    }

    fn with_name(mut self, name: impl Into<String>) -> Self {
        self.set_name(name.into());
        self
    }

    fn hidden(mut self) -> Self {
        self.base_mut().visible = false;
        self
    }

    /// Take a share of the room a `VBox` / `HBox` has left
    /// ([`ControlBase::expand`]).
    fn expanding(mut self) -> Self {
        self.base_mut().expand = true;
        self
    }

    /// Stop the pointer from reaching controls below
    /// ([`ControlBase::blocks_pointer`]).
    fn blocking(mut self) -> Self {
        self.base_mut().blocks_pointer = true;
        self
    }

    /// Keep the keyboard focus inside this control's subtree while it
    /// shows ([`ControlBase::traps_focus`]): a modal dialog.
    fn trapping_focus(mut self) -> Self {
        self.base_mut().traps_focus = true;
        self
    }

    /// Show `text` near the pointer once it rests on the control
    /// ([`ControlBase::tooltip`]).
    fn with_tooltip(mut self, text: impl Into<String>) -> Self {
        self.base_mut().tooltip = text.into();
        self
    }

    /// Show the `icon` pointer over the control instead of its own
    /// ([`ControlBase::cursor`]).
    fn with_cursor(mut self, icon: CursorIcon) -> Self {
        self.base_mut().cursor = Some(icon);
        self
    }
}

impl<T: Control + Sized> ControlExt for T {}

/// `Node::draw` body for a control: wraps the context with the control's
/// theme and focus state, calls [`Control::draw_control`], then opens the
/// [`Control::clip_children`] clip for the subtree. Used by
/// [`crate::control_node!`].
pub fn draw_control_node<C: Control>(control: &C, ctx: &mut DrawContext<'_>) {
    let base = control.base();
    let theme = Arc::clone(&base.theme);
    {
        let mut ui = UiDrawContext::new(ctx, &theme, base.focused, base.hovered)
            .with_focus_visible(base.focus_visible);
        control.draw_control(&mut ui);
    }
    // Pushed on the raw server: `UiDrawContext` pops its own clips on drop.
    if let Some(clip) = control.clip_children() {
        ctx.render().push_clip_rect(clip);
    }
}

/// `Node::draw_after_children` body for a control: closes the
/// [`Control::clip_children`] clip, then calls
/// [`Control::draw_overlay`] (ADR-035).
pub fn draw_control_after_children<C: Control>(control: &C, ctx: &mut DrawContext<'_>) {
    if control.clip_children().is_some() {
        ctx.render().pop_clip_rect();
    }
    let base = control.base();
    let theme = Arc::clone(&base.theme);
    let mut ui = UiDrawContext::new(ctx, &theme, base.focused, base.hovered)
        .with_focus_visible(base.focus_visible);
    control.draw_overlay(&mut ui);
}
