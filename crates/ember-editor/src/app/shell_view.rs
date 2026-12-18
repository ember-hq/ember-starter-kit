//! The Shell panel (D1, ADR-096): the user's own shell over the bottom
//! of the preview, a tab beside Output.
//!
//! ```text
//!  [Output] [Shell] │ [1 zsh ×] [2 zsh ×] [+]                     [×]
//!  ~/games/butterpaws $ ls
//!  game.eproject  scenes  scripts  sprites
//!  ~/games/butterpaws $ █
//! ```
//!
//! The terminals are held by `EditorApp` (`crate::shell`); this panel
//! shows the current one's [`Screen`] in a [`TerminalView`] and turns
//! clicks into `CommandRequested`. Keys, the wheel and drags are read by
//! `EditorApp` while the view has focus.
//!
//! The terminal is part of the pane (D7): no box around it, the text at
//! the pane's own padding, its default colours the theme's (the dock
//! behind, the theme's text), and on a light theme the sixteen named
//! colours swapped for darker ones that read there ([`TermColors`]).
//! Focus shows in the cursor: a solid accent block while the keys are
//! the shell's, a thin outline otherwise.

use std::sync::Mutex;

use super::atlas::editor_control;
use super::docks::{BottomTab, DockPlace};
use super::style::{self, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, TAB_H, add, is_shown, node_mut, pin_panel,
    set_label, set_visible,
};
use crate::icons::{Icon, IconSheet};
use crate::shell::{Screen, Size, default_rgb};
use ember_core::Color;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_servers::FontId;
use ember_ui::prelude::*;
use glam::Vec2;

/// The terminal's text size.
pub const SHELL_FONT_SIZE: f32 = 13.0;

/// The panel's area: the bottom dock.
pub fn shell_rect(layout: &EditorLayout) -> Rect {
    bottom_rect(layout)
}

/// The tab row: each shell's title, and which one is shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShellTabs {
    pub titles: Vec<String>,
    pub current: usize,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorShell"]
pub struct ShellPanel {
    pub name: String,
    pub panel: NodeId,
    /// The dock's chips.
    pub tabs: StripTabs,
    pub tab_row: NodeId,
    pub add_tab: NodeId,
    pub note: NodeId,
    pub hide: NodeId,
    pub view: NodeId,
    /// Each shell's button and its ×.
    pub shell_tabs: Vec<(NodeId, NodeId)>,
    entries: Vec<NodeId>,
    shown: ShellTabs,
    /// The current shell's tab is to be scrolled into view.
    reveal: bool,
}

impl ShellPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let frame = dock_frame(tree, ui_root, BottomTab::Shell);
        let row = frame.tabs_row;
        style::separator(tree, row, true);
        let tab_row = add(tree, row, HBox::new().with_spacing(space::XXS));
        let add_tab = head_button(tree, row, "+", "Start another shell");
        let note = frame.note;
        let hide = frame.hide;
        let view = add(tree, frame.column, TerminalView::new().expanding());
        let out = Self {
            name: "Shell".into(),
            panel: frame.panel,
            tabs: frame.tabs,
            tab_row,
            add_tab,
            note,
            hide,
            view,
            shell_tabs: Vec::new(),
            entries: Vec::new(),
            shown: ShellTabs::default(),
            reveal: false,
        };
        out.place(tree, layout);
        out
    }

    /// The head buttons' icons.
    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        head_icons(tree, sheet, &[(self.hide, Icon::Close)]);
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, shell_rect(layout), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show or hide the strip; rebuild the tab row when the shells or
    /// their titles changed; the view shows `screen`.
    pub fn sync(
        &mut self,
        ctx: &mut NodeContext,
        open: bool,
        tabs: &ShellTabs,
        note: &str,
        screen: Option<Screen>,
        font: Option<FontId>,
    ) {
        set_visible(ctx.tree(), self.panel, open);
        set_label(ctx.tree(), self.note, note);
        if let Some(v) = ctx.tree().get_as_mut::<TerminalView>(self.view) {
            v.screen = screen;
            v.font = font;
        }
        self.reveal_current(ctx.tree());
        if *tabs == self.shown {
            return;
        }
        for &e in &self.entries {
            ctx.despawn(e);
        }
        self.entries.clear();
        self.shell_tabs.clear();
        for (i, title) in tabs.titles.iter().enumerate() {
            let entry = ctx.spawn_child(self.tab_row, HBox::new());
            let tab = ctx.spawn_child(
                entry,
                Button::new(title.clone())
                    .with_style(ButtonStyle::Tab)
                    .with_selected(i == tabs.current)
                    .with_padding(Vec2::new(space::MD, 0.0)),
            );
            // As tall as the row the dock's chips sit in.
            let slot = ctx.spawn_child(
                entry,
                Panel::transparent().with_min_size(Vec2::new(CLOSE + space::XS, 0.0)),
            );
            let mut x = Button::new("×")
                .flat()
                .with_size(style::theme().font_size_small)
                .with_align(Alignment::Center)
                .with_padding(Vec2::ZERO)
                .with_anchors(Anchors::CENTER)
                .with_min_size(Vec2::splat(CLOSE))
                .with_tooltip("Close this shell");
            x.base_mut().offset = -Vec2::splat(CLOSE) / 2.0;
            let close = ctx.spawn_child(slot, x);
            self.entries.push(entry);
            self.shell_tabs.push((tab, close));
        }
        self.shown = tabs.clone();
        self.reveal = true;
    }

    /// Once the shells' tabs are laid out after a change, scroll the
    /// head so the current one shows whole, its × too.
    fn reveal_current(&mut self, tree: &mut NodeTree) {
        if !self.reveal {
            return;
        }
        let Some(&(tab, close)) = self.shell_tabs.get(self.shown.current) else {
            self.reveal = false;
            return;
        };
        let rect = |id| tree.get_as::<Button>(id).map(|b| b.rect());
        let (Some(t), Some(c)) = (rect(tab), rect(close)) else {
            return;
        };
        if t.w <= 0.0 {
            return; // not laid out yet
        }
        if let Some(clip) = tree
            .parent(self.tab_row)
            .and_then(|r| tree.parent(r))
            .and_then(|b| tree.get_as_mut::<ClipBox>(b))
        {
            clip.show_span(t.x, c.x + c.w);
        }
        self.reveal = false;
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(i) = self.shell_tabs.iter().position(|(t, _)| *t == button) {
            return Some(C::ShellTab(i));
        }
        if let Some(i) = self.shell_tabs.iter().position(|(_, c)| *c == button) {
            return Some(C::CloseShell(i));
        }
        if let Some(c) = self.tabs.command(button) {
            return Some(c);
        }
        [
            (self.add_tab, C::NewShell),
            (self.hide, C::ToggleDock(super::DockSide::Bottom)),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

/// The bottom dock's tab chips, at the head of each of its panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripTabs {
    pub output: NodeId,
    pub console: NodeId,
    pub shell: NodeId,
    pub profiler: NodeId,
}

impl StripTabs {
    /// A click on a chip: show the dock on that tab.
    pub fn command(&self, button: NodeId) -> Option<EditorCommand> {
        [
            (self.output, BottomTab::Output),
            (self.console, BottomTab::Console),
            (self.shell, BottomTab::Shell),
            (self.profiler, BottomTab::Profiler),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, t)| EditorCommand::OpenDock(DockPlace::Bottom(t)))
    }
}

/// One panel of the bottom dock: the dock's surface, a chrome strip
/// [`TAB_H`] high, and the panel's column under it.
///
/// ```text
///  [Output] [Console] [Shell] [Profiler] ·tabs_row·  note ·actions· │ ×
///  column
/// ```
///
/// The strip ([`DockHead`]) holds the tab chips at the left
/// (`tabs_row`: cut at its edge when the dock is too narrow, never
/// pushing what follows out), a note, the panel's own actions at the
/// right (`actions`: icon buttons with tooltips) and the dock's close
/// button last, always inside the dock. Nothing a panel holds
/// draws outside the dock: the dock and its body clip their children,
/// so a short dock never spills under the status bar.
pub struct DockFrame {
    pub panel: NodeId,
    /// The strip's row: tab chips, actions, close.
    pub head: NodeId,
    /// The tab chips' row; a panel may add its own (the shells).
    pub tabs_row: NodeId,
    /// A dim note before the actions (a count, the console's mode):
    /// it takes the room the chips leave and is cut short with "…".
    pub note: NodeId,
    /// The panel's own buttons, right-aligned before the close button.
    pub actions: NodeId,
    /// Hide the dock (×).
    pub hide: NodeId,
    pub column: NodeId,
    pub tabs: StripTabs,
}

/// Room around the strip's row: its ends as the docks' tab strips'
/// ([`space::STRIP_PAD`], so the chips line up with the scene view's
/// tabs above), above and below.
/// A shell tab's ×: a small square, not the strip's height.
const CLOSE: f32 = 18.0;

pub const HEAD_PAD: Margins = Margins {
    left: space::STRIP_PAD,
    top: space::XXS,
    right: space::STRIP_PAD,
    bottom: space::XXS,
};

/// Room around a bottom dock panel's column: [`space::PANEL_PAD`] at
/// the sides, as the side docks' content, and a smaller gap under the
/// strip and over the dock's foot.
pub const BODY_PAD: Margins = Margins {
    left: space::PANEL_PAD,
    top: TAB_H + space::SM,
    right: space::PANEL_PAD,
    bottom: space::SM,
};

/// The frame of a bottom dock panel under `ui_root`, `shown` the chip
/// lit; hidden until synced.
pub fn dock_frame(tree: &mut NodeTree, ui_root: NodeId, shown: BottomTab) -> DockFrame {
    let p = style::palette();
    let panel = add(
        tree,
        ui_root,
        Panel::new()
            .with_background(p.dock)
            .with_border(1.0, Some(p.line))
            .clipping(),
    );
    let strip = add(
        tree,
        panel,
        Panel::new()
            .with_background(p.chrome)
            .with_border(0.0, None)
            .with_anchors(Anchors::TOP_WIDE)
            .with_min_size(Vec2::new(0.0, TAB_H))
            // Always TAB_H: what the head holds never makes it taller.
            .clipping(),
    );
    let head = add(
        tree,
        strip,
        DockHead::new()
            .with_spacing(space::INLINE_GAP)
            .with_padding(HEAD_PAD)
            .with_anchors(Anchors::FULL_RECT),
    );
    let tabs_box = add(tree, head, ClipBox::new());
    // As wide as its chips (the box cuts it), as tall as the strip.
    let tabs_row = add(
        tree,
        tabs_box,
        HBox::new()
            .with_spacing(space::XXS)
            .with_anchors(Anchors::new(0.0, 0.0, 0.0, 1.0)),
    );
    let tabs = bottom_tabs(tree, tabs_row, shown);
    let note = add(
        tree,
        head,
        Label::new("")
            .with_size(style::theme().font_size_small + 1.0)
            .with_color(style::palette().text_muted)
            .with_align(Alignment::Right)
            .with_ellipsis()
            .expanding(),
    );
    let actions = add(
        tree,
        head,
        HBox::new().with_spacing(space::XXS).collapsing_hidden(),
    );
    style::separator(tree, head, true);
    let hide = head_button(tree, head, "×", "Hide the bottom dock (Cmd+J)");
    let body = add(
        tree,
        panel,
        Panel::transparent()
            .with_padding(BODY_PAD)
            .with_anchors(Anchors::FULL_RECT)
            .clipping(),
    );
    let column = add(
        tree,
        body,
        VBox::new()
            .with_spacing(space::ROW_GAP)
            .with_anchors(Anchors::FULL_RECT),
    );
    set_visible(tree, panel, false);
    DockFrame {
        panel,
        head,
        tabs_row,
        note,
        actions,
        hide,
        column,
        tabs,
    }
}

/// The dock's chips, Output, Console, Shell, Profiler, `shown` lit:
/// each as wide as its name and some room.
pub fn bottom_tabs(tree: &mut NodeTree, row: NodeId, shown: BottomTab) -> StripTabs {
    let tab = |t: BottomTab| {
        Button::new(t.title())
            .with_style(ButtonStyle::Tab)
            .with_selected(t == shown)
            .with_padding(Vec2::new(space::MD, 0.0))
    };
    StripTabs {
        output: add(tree, row, tab(BottomTab::Output)),
        console: add(tree, row, tab(BottomTab::Console)),
        shell: add(tree, row, tab(BottomTab::Shell)),
        profiler: add(tree, row, tab(BottomTab::Profiler)),
    }
}

/// A small icon button at the right of a dock head: its words are its
/// name until the icon sheet comes ([`head_icons`]); `tip` is its
/// tooltip.
pub fn head_button(tree: &mut NodeTree, head: NodeId, text: &str, tip: &str) -> NodeId {
    add(
        tree,
        head,
        Button::new(text)
            .flat()
            .with_align(Alignment::Center)
            .with_padding(Vec2::new(space::XS, space::XXS))
            .with_min_size(Vec2::new(space::XL, 0.0))
            .with_tooltip(tip),
    )
}

/// Give the head buttons their icons from `sheet`.
pub fn head_icons(tree: &mut NodeTree, sheet: IconSheet, buttons: &[(NodeId, Icon)]) {
    for &(id, icon) in buttons {
        if let Some(b) = node_mut::<Button>(tree, id) {
            b.set_icon(Some(ButtonIcon {
                size: 16.0,
                only: true,
                ..ButtonIcon::new(sheet.image(icon))
            }));
        }
    }
}

/// A dock's head row: its first child (the tab chips) at the left,
/// the others packed at the right at their own width, and the first one
/// cut to the room they leave. The children marked expanding (a note)
/// share what the chips do not need. So a narrow dock cuts its chips,
/// never its actions or its close button.
pub struct DockHead {
    name: String,
    base: ControlBase,
    pub spacing: f32,
    pub padding: Margins,
}

impl DockHead {
    pub fn new() -> Self {
        Self {
            name: "DockHead".into(),
            base: ControlBase::new(),
            spacing: 0.0,
            padding: Margins::ZERO,
        }
    }

    pub fn with_spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn with_padding(mut self, padding: Margins) -> Self {
        self.padding = padding;
        self
    }
}

impl Default for DockHead {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(DockHead, "EditorDockHead");

/// The widths of a [`DockHead`]'s children in `room` points with
/// `spacing` between them, and the gap after the first: the first gets
/// its desired width or what the others leave, the expanding ones share
/// the rest, and the rest is the gap.
pub fn dock_head_widths(room: f32, spacing: f32, children: &[(f32, bool)]) -> (Vec<f32>, f32) {
    let Some((&(first, _), rest)) = children.split_first() else {
        return (Vec::new(), 0.0);
    };
    let gaps = spacing * rest.len() as f32;
    let fixed: f32 = rest.iter().filter(|c| !c.1).map(|c| c.0).sum();
    let left = (room - gaps - fixed).max(0.0);
    let first = first.min(left);
    let spare = left - first;
    let expanding = rest.iter().filter(|c| c.1).count();
    let share = if expanding > 0 {
        spare / expanding as f32
    } else {
        0.0
    };
    let mut widths = vec![first];
    widths.extend(rest.iter().map(|&(w, e)| if e { share } else { w }));
    (widths, if expanding > 0 { 0.0 } else { spare })
}

impl Control for DockHead {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn draw_control(&self, _ui: &mut UiDrawContext) {}

    fn content_rect(&self) -> Rect {
        self.padding.shrink(self.rect())
    }

    fn measure_children(&self, own: Vec2, children: &[Vec2]) -> Vec2 {
        let h = children.iter().fold(0.0_f32, |a, c| a.max(c.y));
        own.max(self.padding.grow(Vec2::new(0.0, h)))
    }

    fn arrange_children(&self, content: Rect, children: &[ChildLayout]) -> Option<Vec<Rect>> {
        let sizes: Vec<(f32, bool)> = children.iter().map(|c| (c.desired.x, c.expand)).collect();
        let (widths, gap) = dock_head_widths(content.w, self.spacing, &sizes);
        let mut x = content.x;
        Some(
            widths
                .iter()
                .enumerate()
                .map(|(i, &w)| {
                    let r = Rect::new(x, content.y, w, content.h);
                    x += w + self.spacing + if i == 0 { gap } else { 0.0 };
                    r
                })
                .collect(),
        )
    }
}

ember_ui::control_node!(DockHead);

/// As wide as its children want, which are cut at its edges when it is
/// given less, the cut fading into the strip: the dock head's tab chips.
/// Cut, it scrolls sideways under the wheel (either way it turns) or a
/// trackpad's swipe.
pub struct ClipBox {
    name: String,
    base: ControlBase,
    /// Its children were given less than they want: the right edge cuts
    /// them.
    pub cut: bool,
    /// Points scrolled from the left; the left edge cuts them when not 0.
    scroll: f32,
    /// How wide its children are, at the last layout.
    content_w: f32,
}

/// The fade over a [`ClipBox`]'s cut edge.
const FADE_W: f32 = 18.0;

impl ClipBox {
    pub fn new() -> Self {
        Self {
            name: "ClipBox".into(),
            base: ControlBase::new(),
            cut: false,
            scroll: 0.0,
            content_w: 0.0,
        }
    }

    /// Points scrolled from the left.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// How far it can scroll: what its children want past its width.
    pub fn max_scroll(&self) -> f32 {
        (self.content_w - self.rect().w).max(0.0)
    }

    /// Scroll to `x` points from the left, kept to its children.
    pub fn set_scroll(&mut self, x: f32) {
        self.scroll = x.clamp(0.0, self.max_scroll());
    }

    /// Scroll just enough for the span `left..right` (screen points, at
    /// the last layout) to show whole, clear of the fades.
    pub fn show_span(&mut self, left: f32, right: f32) {
        let r = self.rect();
        let room = FADE_W.min(r.w / 4.0);
        if right > r.x + r.w - room {
            self.set_scroll(self.scroll + right - (r.x + r.w - room));
        } else if left < r.x + room && self.scroll > 0.0 {
            self.set_scroll(self.scroll - (r.x + room - left));
        }
    }
}

impl Default for ClipBox {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(ClipBox, "EditorClipBox");

impl Control for ClipBox {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    /// Hovered for the wheel; its chips under it still get the pointer.
    fn wants_mouse(&self) -> bool {
        true
    }
    fn draw_control(&self, _ui: &mut UiDrawContext) {}

    fn measure_children(&self, own: Vec2, children: &[Vec2]) -> Vec2 {
        children.iter().fold(own, |a, c| a.max(*c))
    }

    fn clip_children(&self) -> Option<Rect> {
        Some(self.rect())
    }

    /// Each child at its own width and the full height, moved left by
    /// the scroll.
    fn arrange_children(&self, content: Rect, children: &[ChildLayout]) -> Option<Vec<Rect>> {
        Some(
            children
                .iter()
                .map(|c| {
                    let w = c.desired.x.max(c.min_size.x);
                    Rect::new(content.x - self.scroll, content.y, w, content.h)
                })
                .collect(),
        )
    }

    fn children_arranged(&mut self, rects: &[Rect]) {
        let r = self.rect();
        let right = rects.iter().fold(r.x, |a, c| a.max(c.x + c.w));
        self.content_w = right + self.scroll - r.x;
        // Kept to the children (fewer of them, or a wider dock): the
        // next layout places them there.
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        self.cut = right > r.x + r.w + 0.5;
    }

    /// Sideways: a trackpad's swipe as it goes, a wheel's turn (down
    /// goes right), so a plain mouse reaches every chip.
    fn on_mouse_wheel_2d(&mut self, delta: Vec2, _mods: KeyMods) {
        let d = if delta.x != 0.0 { delta.x } else { delta.y };
        self.set_scroll(self.scroll - d);
    }

    /// A cut edge fades into the strip, so a chip cut short reads as
    /// "more this way" rather than broken.
    fn draw_overlay(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let steps = FADE_W.min(r.w).floor() as usize;
        let strip = style::palette().chrome;
        // One point wide bands, side by side, more opaque at the edge.
        let band = |ui: &mut UiDrawContext, x: f32, i: usize| {
            let t = ((i + 1) as f32 / steps as f32).powf(1.5);
            ui.draw_background(
                Rect::new(x, r.y, 1.0, r.h),
                Color::new(strip.r, strip.g, strip.b, t),
            );
        };
        if self.cut {
            let end = (r.x + r.w).ceil();
            for i in 0..steps {
                band(ui, end - (steps - i) as f32, i);
            }
        }
        if self.scroll > 0.5 {
            let start = r.x.floor();
            for i in 0..steps {
                band(ui, start + (steps - 1 - i) as f32, i);
            }
        }
    }
}

ember_ui::control_node!(ClipBox);

/// The bottom dock's area: each of its panels fills it.
pub fn bottom_rect(layout: &EditorLayout) -> Rect {
    layout.bottom_dock()
}

/// Put the unseen errors' count on the Output chip of the bottom dock
/// panel `id` (any of the four).
pub fn badge_output_tab(tree: &mut NodeTree, id: NodeId, errors: usize) {
    let chip = tree.get(id).and_then(|n| {
        let any = n.as_any();
        any.downcast_ref::<super::OutputPanel>()
            .map(|p| p.tabs.output)
            .or_else(|| any.downcast_ref::<ShellPanel>().map(|p| p.tabs.output))
            .or_else(|| {
                any.downcast_ref::<super::ConsolePanel>()
                    .map(|p| p.tabs.output)
            })
            .or_else(|| {
                any.downcast_ref::<super::ProfilerPanel>()
                    .map(|p| p.tabs.output)
            })
    });
    if let Some(b) = chip.and_then(|c| node_mut::<Button>(tree, c)) {
        super::docks::set_badge(b, errors);
    }
}

impl ember_scene::Node for ShellPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<ShellPanel>(me)
                .and_then(|p| p.on_click(ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }
}

/// A grid's cell size and where it starts, measured as it is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Metrics {
    pub cell: Vec2,
    pub origin: Vec2,
    /// The room for cells.
    pub area: Vec2,
}

impl Metrics {
    /// How many cells fit.
    pub fn grid(&self) -> Option<Size> {
        if self.cell.x <= 0.0 || self.cell.y <= 0.0 {
            return None;
        }
        Some(Size {
            cols: (self.area.x / self.cell.x).floor().max(2.0) as usize,
            rows: (self.area.y / self.cell.y).floor().max(1.0) as usize,
        })
    }

    /// The cell under `pos`, held inside the grid.
    pub fn cell_at(&self, pos: Vec2) -> Option<(usize, usize)> {
        let size = self.grid()?;
        let at = (pos - self.origin) / self.cell;
        let col = (at.x.max(0.0) as usize).min(size.cols - 1);
        let row = (at.y.max(0.0) as usize).min(size.rows - 1);
        Some((col, row))
    }
}

/// Draws a terminal's [`Screen`] in a monospace font. Focusable, and
/// takes every key while focused.
pub struct TerminalView {
    name: String,
    base: ControlBase,
    pub screen: Option<Screen>,
    pub font: Option<FontId>,
    metrics: Mutex<Metrics>,
}

impl TerminalView {
    pub fn new() -> Self {
        Self {
            name: "TerminalView".into(),
            base: ControlBase::new(),
            screen: None,
            font: None,
            metrics: Mutex::new(Metrics::default()),
        }
    }

    /// The cell size and grid area of the last frame drawn.
    pub fn metrics(&self) -> Metrics {
        *self.metrics.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for TerminalView {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(TerminalView, "EditorTerminalView");

fn rgb(i: usize) -> Color {
    let c = default_rgb(i);
    Color::new(
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        1.0,
    )
}

/// A colour as bytes, to tell the palette's colours apart exactly.
fn bytes(c: Color) -> [u8; 3] {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [b(c.r), b(c.g), b(c.b)]
}

/// The sixteen named colours on a light theme: darker, so each reads on
/// a light dock; white and bright white become greys.
const LIGHT_BASE: [(u8, u8, u8); 16] = [
    (0x2A, 0x2C, 0x31),
    (0xB4, 0x2B, 0x33),
    (0x2F, 0x7A, 0x27),
    (0x8A, 0x5E, 0x00),
    (0x1F, 0x63, 0xC0),
    (0x8E, 0x3A, 0xB0),
    (0x0B, 0x77, 0x85),
    (0x5F, 0x65, 0x6E),
    (0x6E, 0x74, 0x7D),
    (0xC8, 0x3A, 0x44),
    (0x2D, 0x8A, 0x3C),
    (0x9A, 0x6B, 0x00),
    (0x24, 0x70, 0xD6),
    (0x9E, 0x45, 0xC2),
    (0x10, 0x86, 0x95),
    (0x3E, 0x42, 0x49),
];

/// How a terminal's colours sit in the editor's theme. Its own
/// background is the dock behind it (nothing is drawn), its own text the
/// theme's text; on a light theme (a light dock) the sixteen named
/// colours and their dim forms are swapped for [`LIGHT_BASE`]. Other
/// colours (the 256-colour cube, true colour) stay as the program asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermColors {
    pub light: bool,
    pub text: Color,
    pub surface: Color,
}

impl TermColors {
    /// For the editor's theme now.
    pub fn now() -> Self {
        let p = style::palette();
        Self::for_theme(p.text, p.dock)
    }

    /// For `text` on a pane of `surface`: light when the surface is.
    pub fn for_theme(text: Color, surface: Color) -> Self {
        let luma = 0.2126 * surface.r + 0.7152 * surface.g + 0.0722 * surface.b;
        Self {
            light: luma > 0.5,
            text,
            surface,
        }
    }

    /// `c` as one of the sixteen (`Some(i)`) or their dim forms
    /// (`Some(16 + i)`).
    fn named(c: Color) -> Option<usize> {
        use alacritty_terminal::vte::ansi::NamedColor;
        let k = bytes(c);
        if let Some(i) = (0..16).find(|&i| bytes(rgb(i)) == k) {
            return Some(i);
        }
        (0..8)
            .find(|&i| bytes(rgb(NamedColor::DimBlack as usize + i)) == k)
            .map(|i| 16 + i)
    }

    /// The light theme's form of the named colour `n` (see [`Self::named`]).
    fn light_named(&self, n: usize) -> Color {
        let (r, g, b) = LIGHT_BASE[n % 16];
        let c = Color::new(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            1.0,
        );
        if n >= 16 {
            style::mix(c, self.surface, 0.35)
        } else {
            c
        }
    }

    /// The colour to draw a cell's text in.
    pub fn fg(&self, c: Color) -> Color {
        use alacritty_terminal::vte::ansi::NamedColor;
        let k = bytes(c);
        if k == bytes(rgb(NamedColor::Foreground as usize)) {
            return self.text;
        }
        if k == bytes(rgb(NamedColor::Background as usize)) {
            // Reverse video: the text takes the pane's colour.
            return self.surface;
        }
        match Self::named(c) {
            Some(n) if self.light => self.light_named(n),
            _ => c,
        }
    }

    /// The colour to draw text of colour `fg` in over a cell of colour
    /// `bg`: [`fg`](Self::fg), unless on a light theme that would not
    /// read on the cell's own fill (bright white on blue) and the
    /// program's colour reads better.
    pub fn fg_on(&self, fg: Color, bg: Color) -> Color {
        let ink = self.fg(fg);
        if !self.light {
            return ink;
        }
        let under = self.bg(bg).unwrap_or(self.surface);
        let (mine, theirs) = (
            ember_ui::contrast(ink, under),
            ember_ui::contrast(fg, under),
        );
        if mine < 3.0 && theirs > mine { fg } else { ink }
    }

    /// The colour to fill a cell's background with; `None` for the
    /// terminal's own background (the pane shows through).
    pub fn bg(&self, c: Color) -> Option<Color> {
        use alacritty_terminal::vte::ansi::NamedColor;
        let k = bytes(c);
        if k == bytes(rgb(NamedColor::Background as usize)) {
            return None;
        }
        if k == bytes(rgb(NamedColor::Foreground as usize)) {
            return Some(self.text);
        }
        Some(match Self::named(c) {
            Some(n) if self.light => self.light_named(n),
            _ => c,
        })
    }
}

impl Control for TerminalView {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn focusable(&self) -> bool {
        true
    }
    fn captures_text(&self) -> bool {
        true
    }
    fn captures_keys(&self) -> bool {
        true
    }

    /// No box: the grid on the pane, at the pane's padding, in the
    /// theme's colours ([`TermColors`]). Focus shows in the cursor.
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        let p = style::palette();
        let colors = TermColors::now();
        let focused = ui.is_focused();
        let Some(font) = self.font else { return };
        let size = SHELL_FONT_SIZE;
        // The average advance of many glyphs: what a run of text takes.
        let probe = "0".repeat(64);
        let width = ui.render().measure_text_with_font(font, &probe, size).width / 64.0;
        let line = ui.render().measure_text_with_font(font, "Mgy|", size);
        let cell = Vec2::new(width, (size * 1.3).round());
        let baseline = ((cell.y - line.height) / 2.0 + line.offset_y).round();
        let origin = Vec2::new(rect.x, rect.y);
        let metrics = Metrics {
            cell,
            origin,
            area: Vec2::new(rect.w, rect.h),
        };
        *self.metrics.lock().unwrap_or_else(|e| e.into_inner()) = metrics;
        let Some(screen) = &self.screen else { return };
        ui.push_clip(rect);
        let cols = screen.size.cols;
        // The accent, faint enough for any text colour over it.
        let selection = style::accent_alpha(0.35);
        for row in 0..screen.size.rows {
            let y = origin.y + row as f32 * cell.y;
            let cells = &screen.cells[row * cols..(row + 1) * cols];
            // Backgrounds, in runs of one colour.
            let mut col = 0;
            while col < cols {
                let (bg, sel) = (cells[col].bg, cells[col].selected);
                let start = col;
                while col < cols && cells[col].bg == bg && cells[col].selected == sel {
                    col += 1;
                }
                let r = Rect::new(
                    origin.x + start as f32 * cell.x,
                    y,
                    (col - start) as f32 * cell.x,
                    cell.y,
                );
                if let Some(bg) = colors.bg(bg) {
                    ui.draw_background(r, bg);
                }
                if sel {
                    ui.draw_background(r, selection);
                }
            }
            // Text, in runs of one colour on one fill (spaces cut at
            // both ends).
            let mut col = 0;
            while col < cols {
                let (fg, bg) = (cells[col].fg, cells[col].bg);
                let start = col;
                let mut text = String::new();
                while col < cols && cells[col].fg == fg && cells[col].bg == bg {
                    text.push(cells[col].c);
                    col += 1;
                }
                let lead = text.len() - text.trim_start_matches(' ').len();
                let text = text.trim();
                if !text.is_empty() {
                    let x = origin.x + (start + lead) as f32 * cell.x;
                    ui.render().draw_text_with_font(
                        font,
                        text,
                        Vec2::new(x, y + baseline),
                        size,
                        colors.fg_on(fg, bg),
                    );
                }
            }
            for (c, cl) in cells.iter().enumerate() {
                if cl.underline {
                    let x = origin.x + c as f32 * cell.x;
                    ui.draw_background(
                        Rect::new(x, y + cell.y - 2.0, cell.x, 1.0),
                        colors.fg_on(cl.fg, cl.bg),
                    );
                }
            }
        }
        if let Some((col, row)) = screen.cursor
            && screen.scrolled == 0
        {
            let r = Rect::new(
                origin.x + col as f32 * cell.x,
                origin.y + row as f32 * cell.y,
                cell.x,
                cell.y,
            );
            if focused {
                // The keys are the shell's: a solid block, its letter
                // in the colour that reads on the accent.
                ui.draw_background(r, p.accent);
                if let Some(c) = screen.cell(col, row).filter(|c| c.c != ' ') {
                    let mut buf = [0u8; 4];
                    ui.render().draw_text_with_font(
                        font,
                        c.c.encode_utf8(&mut buf),
                        Vec2::new(r.x, r.y + baseline),
                        size,
                        p.accent_text,
                    );
                }
            } else {
                ui.draw_border(r, 1.0, p.text_muted);
            }
        }
        if screen.scrolled > 0 {
            let text = format!("↑ {} lines back", screen.scrolled);
            let theme = ui.theme().clone();
            let w = ui.render().measure_text(&text, theme.font_size_small).width;
            let tag = Rect::new(rect.x + rect.w - w - 16.0, rect.y + 2.0, w + 12.0, 18.0);
            ui.draw_background_rounded(tag, 6.0, p.chrome);
            ui.draw_border_rounded(tag, 6.0, 1.0, p.line);
            ui.draw_text(
                &text,
                Vec2::new(tag.x + 6.0, tag.y + 13.0),
                theme.font_size_small,
                p.text_muted,
            );
        }
        ui.pop_clip();
    }
}

ember_ui::control_node!(TerminalView);

/// A shell open in a tab.
pub struct OpenShell {
    pub shell: crate::shell::Shell,
    /// Its number in the tab row (1, 2, …; not reused while open).
    pub number: usize,
    /// The program's name (`zsh`), until it sets a title.
    pub program: String,
}

impl OpenShell {
    /// `1 zsh`: the number and the program's name. (The title a shell
    /// sets is the running command or `user@host:path`: not kept.)
    pub fn tab_title(&self) -> String {
        format!("{} {}", self.number, self.program)
    }
}

/// How long a key is held before the shell repeats it, then how often.
const REPEAT_DELAY: f32 = 0.45;
const REPEAT_EVERY: f32 = 0.035;
/// Lines per wheel step.
const WHEEL_LINES: f32 = 3.0;

impl super::EditorApp {
    /// The shell strip is on screen.
    pub fn shell_shown(&self) -> bool {
        self.layout.docks.bottom_on(super::BottomTab::Shell) && !self.shells.is_empty()
    }

    /// The folder a new shell opens in: the game's.
    fn shell_folder(&self) -> std::path::PathBuf {
        self.project
            .as_ref()
            .map(|(dir, _)| dir.clone())
            .or_else(|| self.scene_root.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    }

    /// Starts a shell in a new tab, in front.
    pub(super) fn open_shell(&mut self) {
        let dir = self.shell_folder();
        match crate::shell::Shell::spawn(&dir, Size { cols: 80, rows: 16 }) {
            Ok(shell) => {
                self.shell_count += 1;
                self.shells.push(OpenShell {
                    shell,
                    number: self.shell_count,
                    program: default_program(),
                });
                self.shell_current = self.shells.len() - 1;
                self.shell_note.clear();
            }
            Err(e) => {
                self.shell_note = format!("Cannot start a shell: {e}");
                self.status = self.shell_note.clone();
            }
        }
    }

    pub(super) fn shell_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        match command {
            C::ToggleShell if self.layout.docks.bottom_on(super::BottomTab::Shell) => {
                self.layout.docks.set_shown(super::DockSide::Bottom, false);
                return;
            }
            C::ToggleShell => {
                self.open_dock(super::DockPlace::Bottom(super::BottomTab::Shell), ctx);
                return;
            }
            C::ShowOutput => {
                self.open_dock(super::DockPlace::Bottom(super::BottomTab::Output), ctx);
                return;
            }
            C::NewShell => self.open_shell(),
            C::ShellTab(i) if i < self.shells.len() => self.shell_current = i,
            C::CloseShell(i) if i < self.shells.len() => {
                self.shells.remove(i);
                self.shell_current = self.shell_current.min(self.shells.len().saturating_sub(1));
            }
            _ => return,
        }
        self.shell_repeat = None;
        self.shell_selecting = false;
        self.focus_shell(ctx);
    }

    /// Typing goes to the shell shown.
    pub(super) fn focus_shell(&self, ctx: &mut NodeContext) {
        let Some(panels) = self.panels else { return };
        let tree = ctx.tree();
        let view = super::node_mut::<ShellPanel>(tree, panels.shell).map(|p| p.view);
        if self.shell_shown()
            && let Some(view) = view
            && let Some(root) = super::node_mut::<UiRoot>(tree, panels.ui_root)
        {
            root.request_focus(Some(view));
        }
    }

    /// The terminal view has focus (its keys are the shell's).
    pub(super) fn shell_focused(&self, tree: &mut NodeTree) -> bool {
        let Some(panels) = self.panels else {
            return false;
        };
        if !self.shell_shown() {
            return false;
        }
        let view = super::node_mut::<ShellPanel>(tree, panels.shell).map(|p| p.view);
        let focused = super::node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        view.is_some() && view == focused
    }

    /// Every frame, playing or not: takes what the shells said and drops
    /// the ones that ended.
    pub(super) fn poll_shells(&mut self) {
        for s in &mut self.shells {
            s.shell.poll();
        }
        let before = self.shells.len();
        self.shells.retain(|s| !s.shell.exited);
        if self.shells.len() != before {
            self.shell_current = self.shell_current.min(self.shells.len().saturating_sub(1));
            if self.shells.is_empty() {
                if self.layout.docks.bottom_on(super::BottomTab::Shell) {
                    self.layout.docks.set_shown(super::DockSide::Bottom, false);
                }
                self.status = "The shell ended".into();
            }
        }
    }

    /// The shown shell's frame: its size follows the panel, the wheel
    /// scrolls it, a drag selects, and while `focused` the keys, typed
    /// text and pastes go to it.
    pub(super) fn shell_frame(
        &mut self,
        dt: f32,
        input: &ember_input::Input,
        ctx: &mut NodeContext,
        focused: bool,
    ) {
        use ember_input::Key;
        if !self.shell_shown() {
            self.shell_repeat = None;
            self.shell_selecting = false;
            return;
        }
        let Some(panels) = self.panels else { return };
        if self.shell_font.is_none() {
            self.shell_font = crate::font::create_mono_font(ctx.render());
        }
        let view = super::node_mut::<ShellPanel>(ctx.tree(), panels.shell).map(|p| p.view);
        let reaches = view.is_none_or(|v| super::prop_row::reaches(ctx.tree(), v, input.mouse_pos));
        let Some((metrics, rect)) = view
            .and_then(|v| ctx.tree().get_as::<TerminalView>(v))
            .map(|v| (v.metrics(), v.rect()))
        else {
            return;
        };
        let Some(open) = self.shells.get_mut(self.shell_current) else {
            return;
        };
        let shell = &mut open.shell;
        if let Some(size) = metrics.grid() {
            shell.resize(size);
        }
        // `reaches`: no dialog or popup over the shell takes the pointer.
        let over = reaches && rect.contains(input.mouse_pos);
        if over && input.mouse_wheel.y != 0.0 {
            let notches = input.wheel_points().y / ember_input::NOTCH_POINTS;
            self.shell_wheel += notches * WHEEL_LINES;
            let lines = self.shell_wheel.trunc();
            self.shell_wheel -= lines;
            shell.scroll(lines as i32);
        }
        if over
            && input.mouse_left_pressed
            && let Some((col, row)) = metrics.cell_at(input.mouse_pos)
        {
            shell.select_from(col, row);
            self.shell_selecting = true;
        } else if self.shell_selecting
            && input.mouse_left_down
            && let Some((col, row)) = metrics.cell_at(input.mouse_pos)
        {
            shell.select_to(col, row);
        }
        if !input.mouse_left_down {
            self.shell_selecting = false;
        }
        if !focused {
            self.shell_repeat = None;
            return;
        }
        // A quick Ctrl+C can press and let go of Ctrl inside one frame
        // (as Cmd+V, ADR-093), so "held" is down, pressed or released.
        let down = |keys: &[Key]| {
            keys.iter().any(|&k| {
                input.is_key_down(k) || input.is_key_pressed(k) || input.is_key_released(k)
            })
        };
        let ctrl = down(&[Key::LeftControl, Key::RightControl]);
        let command = down(&[Key::LeftSuper, Key::RightSuper]);
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let mods = crate::shell::Mods { shift, ctrl };
        let pressed = |k| input.is_key_pressed(k);
        // Copy: Cmd+C on macOS; elsewhere Ctrl+Shift+C, or Ctrl+C while
        // text is selected (Ctrl+C alone interrupts).
        let selected = shell.selected_text();
        let copy = if cfg!(target_os = "macos") {
            command && pressed(Key::C)
        } else {
            ctrl && pressed(Key::C) && (shift || selected.is_some())
        };
        if copy {
            if let Some(text) = selected {
                ctx.copy_text(text);
                shell.clear_selection();
                self.status = "Copied from the shell".into();
            }
            return;
        }
        if let Some(text) = &input.pasted {
            shell.paste(text);
        }
        if !command {
            let typed: String = input
                .chars_typed
                .iter()
                .filter(|c| !c.is_control())
                .collect();
            if !typed.is_empty() {
                shell.write(typed.as_bytes());
            }
            // Ctrl+letter as the layout made it (AZERTY's Ctrl+A is ^A).
            let controls: String = input.ctrl_chars.iter().collect();
            shell.write(controls.as_bytes());
        }
        let layout_ctrl = !input.ctrl_chars.is_empty();
        let app_cursor = shell.app_cursor();
        for &key in &input.keys_pressed {
            if command
                || (input.pasted.is_some() && key == Key::V)
                || (layout_ctrl && crate::shell::is_letter(key))
            {
                continue;
            }
            if let Some(bytes) = crate::shell::key_bytes(key, mods, app_cursor) {
                shell.write(&bytes);
                self.shell_repeat = crate::shell::repeats(key).then_some((key, 0.0));
            }
        }
        // The shell's own key repeat (the window sends a held key once).
        if let Some((key, held)) = &mut self.shell_repeat {
            if input.is_key_down(*key) && !input.is_key_pressed(*key) {
                *held += dt;
                while *held > REPEAT_DELAY {
                    if let Some(bytes) = crate::shell::key_bytes(*key, mods, app_cursor) {
                        shell.write(&bytes);
                    }
                    *held -= REPEAT_EVERY;
                }
            } else if !input.is_key_down(*key) {
                self.shell_repeat = None;
            }
        }
    }
}

/// The shell's name for the first tab: `$SHELL`'s file name.
fn default_program() -> String {
    std::env::var("SHELL")
        .ok()
        .and_then(|s| s.rsplit('/').next().map(str::to_string))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(windows) {
                "powershell".into()
            } else {
                "sh".into()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_what_fits_and_a_point_finds_its_cell() {
        let m = Metrics {
            cell: Vec2::new(8.0, 16.0),
            origin: Vec2::new(10.0, 20.0),
            area: Vec2::new(805.0, 330.0),
        };
        assert_eq!(
            m.grid(),
            Some(Size {
                cols: 100,
                rows: 20
            })
        );
        assert_eq!(m.cell_at(Vec2::new(10.0, 20.0)), Some((0, 0)));
        assert_eq!(m.cell_at(Vec2::new(27.0, 37.0)), Some((2, 1)));
        // Outside the grid: held to its edge.
        assert_eq!(m.cell_at(Vec2::new(5000.0, 5000.0)), Some((99, 19)));
        assert_eq!(Metrics::default().grid(), None);
    }

    #[test]
    fn the_terminal_takes_the_theme_s_colours() {
        use alacritty_terminal::vte::ansi::NamedColor;
        let (bg, fg) = (
            rgb(NamedColor::Background as usize),
            rgb(NamedColor::Foreground as usize),
        );
        for theme in [
            style::EditorTheme::ember_dark(),
            style::EditorTheme::ember_light(),
        ] {
            let c = TermColors::for_theme(theme.text, theme.dock);
            // Its own background is the pane; its own text the theme's.
            assert_eq!(c.bg(bg), None);
            assert_eq!(c.fg(fg), theme.text);
            // Reverse video: the theme's text as the fill, the pane's
            // colour as the text.
            assert_eq!(c.bg(fg), Some(theme.text));
            assert_eq!(c.fg(bg), theme.dock);
        }
        let dark = TermColors::for_theme(Color::WHITE, rgb(NamedColor::Background as usize));
        let p = style::EditorTheme::ember_light();
        let light = TermColors::for_theme(p.text, p.dock);
        assert!(!dark.light && light.light);
        // Dark: the sixteen as they are. Light: darker ones that read.
        for i in 0..16 {
            assert_eq!(dark.fg(rgb(i)), rgb(i));
            if i != 0 && i != 8 {
                let c = ember_ui::contrast(light.fg(rgb(i)), p.dock);
                assert!(c >= 3.0, "colour {i}: {c:.2} on the light dock");
            }
        }
        // Dim forms too, and the cube stays as asked.
        let dim = rgb(NamedColor::DimRed as usize);
        assert_ne!(light.fg(dim), dim);
        assert_eq!(light.fg(rgb(196)), rgb(196));
        // Bright white on blue keeps the program's white: the light
        // grey would not read there.
        let (white, blue) = (rgb(15), rgb(4));
        let on_blue = light.fg_on(white, blue);
        let fill = light.bg(blue).unwrap();
        assert!(ember_ui::contrast(on_blue, fill) >= 4.0);
        // On the pane, the darker grey.
        assert_eq!(light.fg_on(white, bg), light.fg(white));
    }
}
