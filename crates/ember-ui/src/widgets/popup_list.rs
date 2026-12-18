//! `PopupList`: a floating list of items under a control that opened
//! it (or at a point), for a dropdown's choices and a small menu (v0.4
//! D7).
//!
//! ```text
//!   [ Rect            ▾ ]      the opener
//!   ┌───────────────────┐
//!   │ ✓ Rect            │      the current one, checked and lit
//!   │   Circle          │
//!   │   Polygon         │
//!   │ ───────────────── │      a separator
//!   │   Play this scene   F6   a hint at the right (a shortcut)
//!   └───────────────────┘
//! ```
//!
//! - It opens under its opener, at least as wide, or above it when it
//!   does not fit below and there is more room above
//!   ([`popup_place`]); it stays inside the window.
//! - Past [`POPUP_ROWS`] items it scrolls.
//! - The highlighted row is lit ([`Button::selected`]). Only a pointer
//!   that moves takes the highlight: one resting where the list opens
//!   does not take it from the current item.
//! - While it is open, a [dropdown](Button::dropdown) opener (or an
//!   [`OptionButton`](crate::OptionButton)) keeps the keys for it: ↑ ↓
//!   Home End move the highlight past separators and disabled items,
//!   Enter or Space picks, a letter jumps to the next item starting
//!   with it, Escape or Tab closes.
//! - Its rows go into the tree at once, not at the end of the frame, so
//!   it is laid out before it is first drawn: it never shows a frame
//!   empty or at its old place.
//!
//! It is not a control: its owner builds it under a `UiRoot`, opens it,
//! calls [`frame`](PopupList::frame) each frame while it is open, and
//! turns a click on one of its rows ([`picked`](PopupList::picked)) or
//! a pick from the keys into what the item does. An `OptionButton`'s
//! list is driven by its `UiRoot`, so a game needs no code for it.
//!
//! The panel is a floating [`Panel`]: `Theme::popup_bg`, `popup_border`
//! and `popup_radius`, over the theme's shadow. A row is at least
//! `Theme::row_height` tall.

use super::{CHECK_INDENT, SCROLLBAR_WIDTH};
use crate::{
    Anchors, Button, ButtonIcon, Control, ControlExt, ControlRegistry, Margins, Measure,
    OptionButton, Panel, ScrollContainer, Theme, UiRoot, VBox,
};
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{NodeContext, NodeId, NodeTree};
use glam::Vec2;
use std::sync::LazyLock;

/// Rows a list shows before it scrolls.
pub const POPUP_ROWS: usize = 10;
/// Room inside the list's edge, around its rows.
pub const POPUP_PAD: f32 = 4.0;
/// Between the opener and the list, and the list and the window's edge.
pub const POPUP_GAP: f32 = 4.0;
/// The narrowest a list opens.
pub const POPUP_MIN_W: f32 = 120.0;
/// Room around a separator's line: sideways, and above and below.
const SEPARATOR_PAD: Vec2 = Vec2::new(8.0, 4.0);
/// A separator's height: its line and the room around it.
pub const SEPARATOR_H: f32 = 2.0 * SEPARATOR_PAD.y + 1.0;

/// One item of a [`PopupList`]: a name, or a [separator](Self::separator).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PopupItem {
    pub text: String,
    /// Dim text at the right edge: a shortcut, a detail.
    pub hint: String,
    /// Shown once the pointer rests on the row.
    pub tooltip: String,
    /// Drawn before the text.
    pub icon: Option<ButtonIcon>,
    /// The current one: a check at the left (in a list that
    /// [has checks](PopupOpen::checks)).
    pub checked: bool,
    /// Greyed out: no click, no highlight.
    pub disabled: bool,
    /// The text's colour (an item that deletes, in red). `None`: the
    /// theme's.
    pub color: Option<Color>,
    /// A thin line between groups of items, not an item.
    pub separator: bool,
}

impl PopupItem {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// A line between groups of items.
    pub fn separator() -> Self {
        Self {
            separator: true,
            ..Self::default()
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = tooltip.into();
        self
    }

    pub fn with_icon(mut self, icon: ButtonIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// It can be highlighted and picked.
    pub fn pickable(&self) -> bool {
        !self.separator && !self.disabled
    }
}

/// Where a list opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupPlace {
    /// Under this rect (its opener), at least as wide, left edges lined
    /// up; above it when it does not fit below and there is more room
    /// above ([`popup_place`]).
    Under(Rect),
    /// Above this rect, right edges lined up; under it when it does not
    /// fit above (a menu from a button at the bottom of a panel).
    OverEnd(Rect),
    /// Its top-left corner here (a menu at the pointer), moved in to
    /// stay inside the window.
    At(Vec2),
}

/// How a list opens ([`PopupList::open`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupOpen {
    pub place: PopupPlace,
    /// The control it opens from: it is shown open (`selected`), keeps
    /// the keys for the list while it is a dropdown, and a press on it
    /// is not a press outside.
    pub opener: Option<NodeId>,
    /// The item lit as it opens (the current one).
    pub current: Option<usize>,
    /// Leave room for a check at the left of every row, so the texts
    /// line up whichever item is checked.
    pub checks: bool,
    /// The narrowest it opens.
    pub min_width: f32,
}

impl PopupOpen {
    /// Under `opener`'s rect `at`, room for checks, `current` lit.
    pub fn under(opener: NodeId, at: Rect, current: Option<usize>) -> Self {
        Self {
            place: PopupPlace::Under(at),
            opener: Some(opener),
            current,
            checks: true,
            min_width: POPUP_MIN_W,
        }
    }

    /// A menu at `place`: no checks, nothing lit.
    pub fn menu(place: PopupPlace, opener: Option<NodeId>) -> Self {
        Self {
            place,
            opener,
            current: None,
            checks: false,
            min_width: POPUP_MIN_W,
        }
    }

    pub fn with_min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }
}

/// Where a popup of `size` goes for the field at `at` in `window`: under
/// it, or above it when it does not fit below and there is more room
/// above; kept inside the window.
pub fn popup_place(at: Rect, size: Vec2, window: Rect) -> Vec2 {
    let below = at.y + at.h + POPUP_GAP;
    let room_below = window.y + window.h - POPUP_GAP - below;
    let room_above = at.y - POPUP_GAP - (window.y + POPUP_GAP);
    let y = if size.y > room_below && room_above > room_below {
        (at.y - POPUP_GAP - size.y).max(window.y + POPUP_GAP)
    } else {
        below.min(window.y + window.h - POPUP_GAP - size.y)
    };
    Vec2::new(inside_x(at.x, size.x, window), y)
}

/// `x` moved in so `w` fits inside `window`.
fn inside_x(x: f32, w: f32, window: Rect) -> f32 {
    x.min(window.x + window.w - POPUP_GAP - w)
        .max(window.x + POPUP_GAP)
}

/// Where a popup of `size` goes for `place` in `window`.
pub fn place_popup(place: PopupPlace, size: Vec2, window: Rect) -> Vec2 {
    match place {
        PopupPlace::Under(at) => popup_place(at, size, window),
        PopupPlace::OverEnd(at) => {
            let x = inside_x(at.x + at.w - size.x, size.x, window);
            let above = at.y - POPUP_GAP - size.y;
            let y = if above >= window.y {
                above
            } else {
                (at.y + at.h + POPUP_GAP).min(window.y + window.h - size.y)
            };
            Vec2::new(x, y.max(window.y))
        }
        PopupPlace::At(at) => {
            let x = at.x.min(window.x + window.w - size.x).max(window.x);
            let y = at.y.min(window.y + window.h - size.y).max(window.y);
            Vec2::new(x, y)
        }
    }
}

/// One row of an open list.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Its button, or a separator's box.
    node: NodeId,
    text: String,
    /// From the top of the list's content, and its height.
    top: f32,
    height: f32,
    pickable: bool,
}

/// What an open list asked for this frame ([`PopupList::frame`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopupFrame {
    /// Enter or Space: the lit item.
    pub pick: Option<usize>,
    /// Escape or Tab.
    pub close: bool,
}

/// See the [module docs](self).
#[derive(Clone, Debug, PartialEq)]
pub struct PopupList {
    pub panel: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    rows: Vec<Row>,
    /// The control it opened from.
    pub opener: Option<NodeId>,
    open: bool,
    /// The lit item.
    highlight: Option<usize>,
    /// Where the pointer was last frame: only a pointer that moves
    /// lights the row under it.
    pointer: Option<Vec2>,
    /// Items shown before it scrolls.
    pub max_rows: usize,
}

/// The built-in controls, to find an opener's rect.
static BUILTINS: LazyLock<ControlRegistry> = LazyLock::new(ControlRegistry::with_builtins);

/// The laid-out rect of the built-in control `id`.
fn rect_of(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    BUILTINS.cast(tree.get(id)?).map(|c| c.rect())
}

/// Do `f` with the opener's button, a dropdown or an option button's.
fn with_opener<R>(tree: &mut NodeTree, id: NodeId, f: impl FnOnce(&mut Button) -> R) -> Option<R> {
    let node = tree.get_mut(id)?.as_any_mut();
    if node.is::<OptionButton>() {
        return node
            .downcast_mut::<OptionButton>()
            .map(|o| f(o.button_mut()));
    }
    node.downcast_mut::<Button>().map(f)
}

impl PopupList {
    /// Build it hidden under `ui_root`, on a floating [`Panel`] in the
    /// theme's popup colours.
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        Self::build_with(tree, ui_root, Panel::new().floating())
    }

    /// Build it on `panel` (its colours, border and corners), hidden
    /// under `ui_root`.
    pub fn build_with(tree: &mut NodeTree, ui_root: NodeId, panel: Panel) -> Self {
        let panel = add(
            tree,
            ui_root,
            panel
                .with_anchors(Anchors::TOP_LEFT)
                .with_padding(Margins::ZERO)
                .blocking()
                .hidden(),
        );
        let scroll = add(
            tree,
            panel,
            ScrollContainer::new().with_anchors(Anchors::FULL_RECT),
        );
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::all(POPUP_PAD)),
        );
        Self {
            panel,
            scroll,
            list,
            rows: Vec::new(),
            opener: None,
            open: false,
            highlight: None,
            pointer: None,
            max_rows: POPUP_ROWS,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The lit item.
    pub fn highlight(&self) -> Option<usize> {
        self.highlight
    }

    /// Item `index`'s row: its button, or a separator's box.
    pub fn row(&self, index: usize) -> Option<NodeId> {
        self.rows.get(index).map(|r| r.node)
    }

    /// Every row, in order.
    pub fn rows(&self) -> Vec<NodeId> {
        self.rows.iter().map(|r| r.node).collect()
    }

    /// The items' texts, in order (a separator's is empty).
    pub fn texts(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.text.as_str()).collect()
    }

    /// Open with `items` (closing it first if open). See [`PopupOpen`].
    pub fn open(
        &mut self,
        tree: &mut NodeTree,
        m: &Measure,
        ui_root: NodeId,
        window: Rect,
        items: &[PopupItem],
        how: PopupOpen,
    ) {
        self.close(tree);
        let theme = m.theme();
        self.highlight = how
            .current
            .filter(|&i| items.get(i).is_some_and(PopupItem::pickable));
        let mut top = POPUP_PAD;
        let mut widest: f32 = 0.0;
        for (i, item) in items.iter().enumerate() {
            let (node, height) = if item.separator {
                let gap = add(
                    tree,
                    self.list,
                    VBox::new()
                        .with_padding(Margins::new(
                            SEPARATOR_PAD.x,
                            SEPARATOR_PAD.y,
                            SEPARATOR_PAD.x,
                            SEPARATOR_PAD.y,
                        ))
                        .with_min_size(Vec2::new(0.0, SEPARATOR_H)),
                );
                add(
                    tree,
                    gap,
                    Panel::new()
                        .with_background(theme.separator)
                        .with_border(0.0, None)
                        .with_min_size(Vec2::new(0.0, 1.0)),
                );
                (gap, SEPARATOR_H)
            } else {
                let b = row_button(item, how.checks, Some(i) == self.highlight, theme);
                let size = b.measure(Vec2::ZERO, m);
                widest = widest.max(size.x);
                (add(tree, self.list, b), size.y)
            };
            self.rows.push(Row {
                node,
                text: item.text.clone(),
                top,
                height,
                pickable: item.pickable(),
            });
            top += height;
        }
        let shown: f32 = self.rows.iter().take(self.max_rows).map(|r| r.height).sum();
        let scrolls = self.rows.len() > self.max_rows;
        let h = shown + 2.0 * POPUP_PAD;
        let bar = if scrolls { SCROLLBAR_WIDTH } else { 0.0 };
        let opener_w = match how.place {
            PopupPlace::Under(at) => at.w,
            _ => 0.0,
        };
        let w = opener_w
            .max(widest + 2.0 * POPUP_PAD + bar)
            .max(how.min_width);
        let size = Vec2::new(w, h);
        let pos = place_popup(how.place, size, window);
        if let Some(p) = tree.get_as_mut::<Panel>(self.panel) {
            let base = p.base_mut();
            base.offset = pos;
            base.min_size = size;
            base.visible = true;
        }
        if let Some(s) = tree.get_as_mut::<ScrollContainer>(self.scroll) {
            s.set_scroll(0.0);
        }
        // The last child of the root draws last, over every panel.
        let _ = tree.detach(self.panel);
        let _ = tree.attach(self.panel, ui_root);
        if let Some(o) = how.opener {
            with_opener(tree, o, |b| b.set_selected(true));
            if let Some(r) = tree.get_as_mut::<UiRoot>(ui_root) {
                r.request_focus(Some(o));
            }
        }
        self.opener = how.opener;
        self.open = true;
        self.pointer = None;
        self.reveal(tree);
    }

    /// [`open`](Self::open) from a node's callback: the theme is
    /// `ui_root`'s, the window the viewport.
    pub fn open_in(
        &mut self,
        ctx: &mut NodeContext,
        ui_root: NodeId,
        items: &[PopupItem],
        how: PopupOpen,
    ) {
        let window = ctx.viewport();
        let (tree, render) = ctx.tree_and_render();
        let theme = tree
            .get_as::<UiRoot>(ui_root)
            .map(|r| r.theme().clone())
            .unwrap_or_default();
        let m = Measure::new(render, &theme);
        self.open(tree, &m, ui_root, window, items, how);
    }

    /// Close it: its rows go, its opener shows closed.
    pub fn close(&mut self, tree: &mut NodeTree) {
        for row in std::mem::take(&mut self.rows) {
            let _ = tree.remove(row.node);
        }
        if let Some(o) = self.opener.take() {
            with_opener(tree, o, |b| {
                b.set_selected(false);
                let _ = b.take_list_keys();
            });
        }
        if let Some(p) = tree.get_as_mut::<Panel>(self.panel) {
            p.base_mut().visible = false;
        }
        self.open = false;
        self.highlight = None;
    }

    /// The item a click on `button` picks (not a separator's, not a
    /// disabled one's).
    pub fn picked(&self, button: NodeId) -> Option<usize> {
        if !self.open {
            return None;
        }
        self.rows
            .iter()
            .position(|r| r.node == button)
            .filter(|&i| self.rows[i].pickable)
    }

    /// Light item `index` (and scroll it into view); a separator or a
    /// disabled item is not lit.
    pub fn light(&mut self, tree: &mut NodeTree, index: usize) {
        if !self.rows.get(index).is_some_and(|r| r.pickable) || Some(index) == self.highlight {
            return;
        }
        self.highlight = Some(index);
        for (i, row) in self.rows.iter().enumerate() {
            if let Some(b) = tree.get_as_mut::<Button>(row.node)
                && b.selected != (i == index)
            {
                b.set_selected(i == index);
            }
        }
        self.reveal(tree);
    }

    /// Scroll the lit row into view.
    fn reveal(&self, tree: &mut NodeTree) {
        let Some(row) = self.highlight.and_then(|i| self.rows.get(i)) else {
            return;
        };
        if let Some(s) = tree.get_as_mut::<ScrollContainer>(self.scroll) {
            s.reveal(row.top - POPUP_PAD, row.height + 2.0 * POPUP_PAD);
        }
    }

    /// The next pickable item from the lit one, `step` at a time (the
    /// first or last when none is lit), staying at the ends.
    fn next(&self, forward: bool) -> Option<usize> {
        let n = self.rows.len();
        let pickable = |i: &usize| self.rows[*i].pickable;
        match (self.highlight, forward) {
            (None, true) => (0..n).find(pickable),
            (None, false) => (0..n).rev().find(pickable),
            (Some(h), true) => (h + 1..n).find(pickable).or(Some(h)),
            (Some(h), false) => (0..h).rev().find(pickable).or(Some(h)),
        }
    }

    /// The item a letter `ch` jumps to: the next one after the lit item
    /// whose text starts with it, round to the top.
    pub fn row_for_letter(&self, ch: char) -> Option<usize> {
        let n = self.rows.len();
        let lower = ch.to_lowercase().next()?;
        let from = self.highlight.unwrap_or(n.saturating_sub(1));
        (1..=n).map(|k| (from + k) % n).find(|&i| {
            self.rows[i].pickable
                && self.rows[i]
                    .text
                    .chars()
                    .next()
                    .and_then(|c| c.to_lowercase().next())
                    == Some(lower)
        })
    }

    /// One frame of an open list, the pointer at `pos`: a pointer that
    /// moved lights the row under it; the keys its opener kept move the
    /// light, pick or close.
    pub fn frame(&mut self, tree: &mut NodeTree, pos: Vec2) -> PopupFrame {
        let mut out = PopupFrame::default();
        if !self.open {
            return out;
        }
        let moved = self.pointer.is_some_and(|p| p != pos);
        self.pointer = Some(pos);
        if moved
            && let Some(i) = self.rows.iter().position(|r| {
                r.pickable
                    && tree
                        .get_as::<Button>(r.node)
                        .is_some_and(|b| b.base().hovered)
            })
        {
            self.light(tree, i);
        }
        let (keys, typed) = self
            .opener
            .and_then(|o| with_opener(tree, o, Button::take_list_keys))
            .unwrap_or_default();
        for key in keys {
            use ember_input::Key as K;
            let first = (0..self.rows.len()).find(|&i| self.rows[i].pickable);
            let last = (0..self.rows.len()).rev().find(|&i| self.rows[i].pickable);
            let to = match key {
                K::Down => self.next(true),
                K::Up => self.next(false),
                K::Home | K::PageUp => first,
                K::End | K::PageDown => last,
                K::Enter | K::Space => {
                    out.pick = self.highlight;
                    None
                }
                K::Escape | K::Tab => {
                    out.close = true;
                    None
                }
                _ => None,
            };
            if let Some(i) = to {
                self.light(tree, i);
            }
        }
        for ch in typed.chars() {
            if let Some(i) = self.row_for_letter(ch) {
                self.light(tree, i);
            }
        }
        out
    }

    /// Its rect on screen while it is open.
    pub fn rect(&self, tree: &NodeTree) -> Option<Rect> {
        self.open
            .then(|| tree.get_as::<Panel>(self.panel).map(|p| p.rect()))
            .flatten()
    }

    /// It is open and covers `pos`.
    pub fn covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.rect(tree).is_some_and(|r| r.contains(pos))
    }

    /// A press at `pos` is outside the list and its opener: it closes
    /// the list.
    pub fn press_outside(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.open
            && !self.covers(tree, pos)
            && !self
                .opener
                .and_then(|o| rect_of(tree, o))
                .is_some_and(|r| r.contains(pos))
    }
}

/// An item's row: a flat button, room for a check when the list has
/// them, at least the theme's row height.
fn row_button(item: &PopupItem, checks: bool, lit: bool, theme: &Theme) -> Button {
    let mut b = Button::new(item.text.as_str())
        .flat()
        .with_checked(item.checked)
        .with_selected(lit)
        .with_min_size(Vec2::new(0.0, theme.row_height));
    if checks {
        b = b.with_indent(CHECK_INDENT);
    }
    if !item.hint.is_empty() {
        b = b.with_hint(item.hint.as_str());
    }
    if !item.tooltip.is_empty() {
        b = b.with_tooltip(item.tooltip.as_str());
    }
    if let Some(c) = item.color {
        b = b.with_text_color(c);
    }
    if item.disabled {
        b = b.disabled();
    }
    if let Some(icon) = item.icon {
        b.set_icon(Some(icon));
    }
    b
}

fn add(tree: &mut NodeTree, parent: NodeId, node: impl ember_scene::Node) -> NodeId {
    let id = tree.insert(node);
    let _ = tree.attach(id, parent);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_opens_under_its_field_or_above_it_near_the_bottom() {
        let window = Rect::new(0.0, 0.0, 800.0, 600.0);
        let size = Vec2::new(160.0, 120.0);
        // Room below: under the field, 4 apart.
        let at = Rect::new(100.0, 100.0, 140.0, 28.0);
        assert_eq!(popup_place(at, size, window), Vec2::new(100.0, 132.0));
        // Near the bottom: above it.
        let at = Rect::new(100.0, 520.0, 140.0, 28.0);
        assert_eq!(popup_place(at, size, window), Vec2::new(100.0, 396.0));
        // Near the right edge: moved in.
        let at = Rect::new(700.0, 100.0, 90.0, 28.0);
        assert_eq!(popup_place(at, size, window).x, 800.0 - 4.0 - 160.0);
        // Too tall for either side: below, kept inside the window.
        let tall = Vec2::new(160.0, 590.0);
        let at = Rect::new(100.0, 10.0, 140.0, 28.0);
        assert_eq!(popup_place(at, tall, window).y, 6.0);
    }

    #[test]
    fn a_menu_opens_over_its_button_or_at_the_pointer_inside_the_window() {
        let window = Rect::new(0.0, 0.0, 800.0, 600.0);
        let size = Vec2::new(200.0, 100.0);
        // Over the button, right edges lined up.
        let at = Rect::new(500.0, 400.0, 28.0, 28.0);
        let place = PopupPlace::OverEnd(at);
        assert_eq!(place_popup(place, size, window), Vec2::new(328.0, 296.0));
        // No room above: under it.
        let at = Rect::new(500.0, 40.0, 28.0, 28.0);
        let place = PopupPlace::OverEnd(at);
        assert_eq!(place_popup(place, size, window).y, 72.0);
        // At the pointer, moved in from the corner.
        let place = PopupPlace::At(Vec2::new(750.0, 580.0));
        assert_eq!(place_popup(place, size, window), Vec2::new(600.0, 500.0));
    }

    #[test]
    fn items_build_with_their_parts() {
        let item = PopupItem::new("Delete")
            .with_hint("⌫")
            .with_tooltip("Move it to the bin")
            .with_color(Color::new(1.0, 0.0, 0.0, 1.0));
        assert!(item.pickable());
        assert!(!PopupItem::separator().pickable());
        assert!(!PopupItem::new("x").disabled().pickable());
        let b = row_button(&item, true, true, &Theme::dark());
        assert_eq!(b.hint, "⌫");
        assert_eq!(b.indent, CHECK_INDENT);
        assert!(b.selected);
        assert_eq!(b.base().tooltip, "Move it to the bin");
        let plain = row_button(&PopupItem::new("Open"), false, false, &Theme::dark());
        assert_eq!(plain.indent, 0.0);
    }
}
