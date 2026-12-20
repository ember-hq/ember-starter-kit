//! The left dock, with two tabs:
//!
//! - **Scene**: a filter field ("Filter nodes": typing keeps the rows
//!   whose name or class matches, and their ancestors; Escape clears it),
//!   then the node tree, one 28 px row per node (v0.4 D7.5):
//!
//!   ```text
//!   ▾ [icon] Player              KinematicBody2D  👁  🔒
//!   ```
//!
//!   a fold arrow on a node with children (folds are kept per scene
//!   while the editor is open), the class's icon in its kind's colour,
//!   the name, the class dim on the right (on hover, or always in a wide
//!   dock), an **eye** that flips the node's `visible` (an undoable
//!   edit, dim until hovered, a closed eye while hidden; a hidden node's
//!   name dims), or, for a node that draws nothing (a `Tween`, a
//!   `Timer`, a player), a **pause** toggle in the eye's place: it sets
//!   the node's process mode to `disabled`, so it stops (in the game
//!   too) until switched back, lit while paused, its name dim (one
//!   undoable edit). Then a **lock**, shown on hover or while set: an
//!   editor-only flag ([`crate::locks`]) that keeps the node from being
//!   picked or dragged in the scene view (the tree still selects it).
//!
//!   Drag a row onto another to put it under that node, or between two
//!   rows (an accent line shows where) to move it there: one undoable
//!   `Reparent` each. A right click opens the row's menu: Rename,
//!   Duplicate, Delete, Copy, Paste, Add Child Node (the Add Node
//!   dialog, [`super::add_node`]), the four moves, Hide or Show (Pause
//!   or Resume for a node that draws nothing), Lock or Unlock.
//! - **Project** (E2, ADR-072; it replaces v0.2's Scenes picker; a file
//!   explorer since v0.4 D7): the game's folder as a tree with a filter,
//!   the selection in a card, and each file's actions in its menu
//!   ([`ProjectTab`]). A scene opens (a double click, or Open), or is
//!   placed as an instance (Place in scene, or dragged onto the preview,
//!   ADR-060). Nodes inside an instance show greyed in the Scene tab.
//!
//! While playing, the first tab is **Game** on a green strip, as the
//! status bar: the running tree, nodes the game made included and
//! freed ones gone ([`Outline::show_live`], D4). A click on a row shows
//! that running node in the live inspector.

use super::project_tab::{ClickResult, ProjectTab};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    CommandRequested, EditorApp, EditorCommand, EditorLayout, NodeSelected, TAB_H, add, node_mut,
    pin_panel, place, set_visible,
};
use crate::icons::{Icon, IconSheet, class_icon};
use crate::{Document, Shift};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::Key;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// The filter field's strip at the top of the Scene tab: the field
/// [`PANEL_PAD`](space::PANEL_PAD) under the tabs, as the inspector's
/// name field, and a small gap over the rows.
pub const FILTER_H: f32 = space::PANEL_PAD + CONTROL_H + space::XS;
/// Indent per tree level: the fold arrow's width, so a child's arrow
/// sits under its parent's icon.
pub const INDENT: f32 = space::LG;
/// A row's class icon: the grid size, so the 1× sheet draws pixel for pixel.
const ROW_ICON: f32 = 20.0;
/// The room above and below a row with an icon.
const ROW_ICON_PAD: f32 = space::XXS;
/// The fold arrow's column, and the eye's (or the pause's) and the lock's.
const FOLD_W: f32 = space::ICON;
const TOGGLE_W: f32 = space::XL;
/// Small icons: the fold arrow, the eye and the lock.
const SMALL_ICON: f32 = space::ICON;
/// A dock at least this wide shows every row's class.
pub const WIDE_DOCK: f32 = 320.0;
/// How far the pointer moves before a press on a row becomes a drag.
const DRAG_START: f32 = 6.0;
/// The row menu's width.
const MENU_W: f32 = 210.0;

/// The left dock's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockTab {
    #[default]
    Scene,
    Project,
}

/// What the Scene tab asks of the editor (v0.4 D7.5).
#[derive(Debug, Clone, PartialEq)]
pub enum OutlineCommand {
    /// Flip the node's `visible` (one undoable edit).
    ToggleVisible(NodeId),
    /// Pause a node that draws nothing (its process mode `Disabled`) or
    /// run it again (one undoable edit).
    TogglePaused(NodeId),
    /// Lock or unlock the node in the scene view (editor-only).
    ToggleLock(NodeId),
    /// Put `node` under `parent` at `index` among its other children
    /// (`None`: last): one undoable `Reparent`.
    Move {
        node: NodeId,
        parent: NodeId,
        index: Option<usize>,
    },
}

/// One scene node as the tree lists it, read from the document at the
/// last rebuild.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeEntry {
    pub node: NodeId,
    pub name: String,
    pub class: &'static str,
    /// The instance's scene file for an instance root.
    pub instance: Option<String>,
    pub depth: usize,
    /// Its parent and its place among the parent's children.
    pub parent: Option<NodeId>,
    pub index: usize,
    pub has_children: bool,
    /// `Player/Gun`, for the fold memory.
    pub path: String,
    /// It has a position (for a class without its own icon).
    pub placed: bool,
    /// Inside an instance (ADR-060): greyed, not editable.
    pub in_instance: bool,
    /// Its `visible`, if it has one.
    pub visible: Option<bool>,
    /// Whether it is paused (its process mode `Disabled`), for a node
    /// that draws nothing (no `visible`): its row has a pause toggle.
    pub paused: Option<bool>,
}

impl TreeEntry {
    /// Its name dims: hidden or paused.
    pub fn muted(&self) -> bool {
        self.visible == Some(false) || self.paused == Some(true)
    }
}

/// The widgets of one shown scene row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeRow {
    pub node: NodeId,
    /// Index in [`Outline::entries`].
    pub entry: usize,
    /// The row's background (selection, hover, drop target).
    pub panel: NodeId,
    /// The fold arrow (`None` without children).
    pub fold: Option<NodeId>,
    /// The name button (icon, name, class).
    pub button: NodeId,
    pub eye: Option<NodeId>,
    /// The pause toggle, in the eye's place, for a node that draws
    /// nothing.
    pub pause: Option<NodeId>,
    pub lock: Option<NodeId>,
}

/// How long a row takes to slide open or shut, in seconds.
pub const SLIDE_TIME: f32 = 0.14;

/// A row sliding open (`open`) or shut, `t` from 0 to 1 of the way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    pub panel: NodeId,
    pub open: bool,
    pub t: f32,
}

/// The share of a row's height shown `t` of the way through a slide.
fn slide_height(open: bool, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    if open { eased } else { 1.0 - eased }
}

/// Show or hide row `panel`, at `share` of its height.
fn place_row(tree: &mut NodeTree, panel: NodeId, shown: bool, share: f32) {
    if let Some(p) = node_mut::<Panel>(tree, panel) {
        let base = p.base_mut();
        base.visible = shown;
        base.min_size = Vec2::new(0.0, ROW_H * share);
    }
}

/// What the rows showed at the last [`Outline::refresh`]: when any of
/// it changes, every row is refreshed.
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshKey {
    revision: u64,
    selected: Option<NodeId>,
    hovered: Option<NodeId>,
    locked: Vec<NodeId>,
    drop: Option<Drop>,
    rows: usize,
    first: Option<NodeId>,
}

/// Where a dragged row would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drop {
    /// Before or after the row of this entry, in its parent.
    Before(usize),
    After(usize),
    /// Under this entry's node, last.
    Into(usize),
}

/// A press on a row, and the drag it may become.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowDrag {
    /// The entry pressed.
    pub entry: usize,
    pub from: Vec2,
    pub active: bool,
    pub drop: Option<Drop>,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorOutline"]
pub struct Outline {
    pub name: String,
    pub panel: NodeId,
    pub scene_tab: NodeId,
    /// The Scene tab's page: the filter strip and the scroll list.
    pub scene_page: NodeId,
    pub filter_bar: NodeId,
    /// The filter field, its magnifier inside it.
    pub filter_field: NodeId,
    /// The filter as typed (rows match it ignoring case).
    pub filter: String,
    pub scroll: NodeId,
    /// The row list, rebuilt after structural edits.
    pub list: NodeId,
    /// `(name button, scene node)` per shown row, in outline order.
    pub rows: Vec<(NodeId, NodeId)>,
    /// The scene's nodes as read at the last rebuild.
    /// Shared, so copying the panel (`with_panel`) stays cheap (v0.5).
    pub entries: Arc<Vec<TreeEntry>>,
    /// The widgets of each shown scene row (empty while playing).
    pub tree_rows: Vec<TreeRow>,
    /// The widgets of every scene row, one per entry, shown or folded
    /// away: a fold shows and hides rows, it builds none.
    pub all_rows: Vec<TreeRow>,
    /// Rows sliding open or shut after a fold.
    pub sliding: Vec<Slide>,
    /// Per row of `all_rows`: whether the folds and the filter show it
    /// (what its visibility would be without [`Self::cull`]).
    pub row_shown: Vec<bool>,
    /// The first row of the list, standing in for the shown rows
    /// scrolled far above the view (v0.5).
    pub spacer: NodeId,
    /// The shown rows not culled: `tree_rows[lo..hi]`.
    pub window: (usize, usize),
    /// The rows changed since the last cull.
    pub cull_dirty: bool,
    /// What the last [`Self::refresh`] showed.
    pub refresh_key: Option<RefreshKey>,
    /// Folded node paths, per scene file (kept while the editor is open).
    pub folded: BTreeMap<String, BTreeSet<String>>,
    /// The scene the entries are from.
    pub scene_key: String,
    /// Nodes locked in the scene view (from the editor's lock store).
    pub locked: HashSet<NodeId>,
    pub selected: Option<NodeId>,
    /// The row under the pointer.
    pub hovered: Option<NodeId>,
    /// The accent line where a dragged row would go.
    pub drop_line: NodeId,
    pub drag: Option<RowDrag>,
    /// The row menu (a right click), on the shared popup list, and the
    /// command of each of its items (separators have none).
    pub menu: PopupList,
    pub menu_items: Vec<Option<EditorCommand>>,
    /// The node the open menu is for.
    pub menu_for: Option<NodeId>,
    /// The dock's width, for the rows' class.
    pub width: f32,
    /// The tree has the keys: the last click was on its rows (Alt+↑ ↓
    /// move, Tab / Shift+Tab in and out, ↑ ↓ select, ← → fold).
    pub keys: bool,
    /// Fold (`true`) or unfold this node at the next frame (← →).
    pub fold_request: Option<(NodeId, bool)>,
    /// The Project tab's button and page.
    pub project_tab: NodeId,
    pub project: ProjectTab,
    pub ui_root: NodeId,
    pub tab: DockTab,
    /// The tab strip.
    pub strip: NodeId,
    /// "Running", at the strip's right while a game plays (D7.6): the
    /// rows show the running tree, or the scene's again.
    pub running: NodeId,
    /// The rows are the running game's nodes (D4).
    pub live: bool,
    /// The icon sheet, once loaded (D7.2).
    pub icons: Option<IconSheet>,
}

impl Outline {
    /// The dock. The Project tab lists `files_root` (the project
    /// folder, else the scene folder).
    pub fn build(
        tree: &mut NodeTree,
        ui_root: NodeId,
        files_root: Option<PathBuf>,
        layout: &EditorLayout,
    ) -> Self {
        let p = style::palette();
        let panel = add(tree, ui_root, Panel::new().with_border(1.0, Some(p.line)));
        // Tab strip.
        let strip = add(
            tree,
            panel,
            Panel::new()
                .with_background(p.chrome)
                .with_border(0.0, None)
                .with_anchors(Anchors::TOP_WIDE)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        let tabs = add(
            tree,
            strip,
            HBox::new()
                .with_padding(space::xy(space::STRIP_PAD, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let tab = |text: &str| {
            Button::new(text)
                .with_style(ButtonStyle::Tab)
                .with_min_size(Vec2::new(84.0, 0.0))
        };
        let scene_tab = add(tree, tabs, tab("Scene").with_selected(true));
        let project_tab = add(tree, tabs, tab("Project"));

        // Scene page: the filter, the rows, the drop line over them.
        let scene_page = add(tree, panel, Panel::transparent());
        let filter_bar = add(
            tree,
            scene_page,
            // The field takes the whole strip until Running shows.
            HBox::new()
                .with_spacing(space::INLINE_GAP)
                .with_padding(Margins::new(
                    space::PANEL_PAD,
                    space::PANEL_PAD,
                    space::PANEL_PAD,
                    space::XS,
                ))
                .collapsing_hidden(),
        );
        let filter_field = add(
            tree,
            filter_bar,
            TextInput::new()
                .with_placeholder("Filter nodes")
                // Narrow at least: the Running toggle shares the row (D7.6).
                .with_min_size(Vec2::new(60.0, CONTROL_H))
                .with_tooltip(
                    "Show the nodes whose name or class holds this text. Escape clears it.",
                )
                .expanding(),
        );
        // While a game plays here (D7.6): the running tree, or the scene's.
        let running = add(
            tree,
            filter_bar,
            Button::new("● Running")
                .with_text_color(p.playing_text)
                .with_padding(Vec2::new(space::SM, space::XS))
                .with_tooltip("Show the running game's nodes; again for the scene's")
                .with_min_size(Vec2::new(0.0, CONTROL_H))
                .hidden(),
        );
        let scroll = add(tree, scene_page, ScrollContainer::new());
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                // A row's fill reaches XS past the filter field's edges;
                // its arrow lines up with them.
                .with_padding(Margins::new(
                    space::PANEL_PAD - space::XS,
                    0.0,
                    space::PANEL_PAD - space::XS,
                    space::XS,
                ))
                .collapsing_hidden(),
        );
        // Rows scrolled out of view are hidden; this stands in for the
        // ones above (v0.5).
        let spacer = add(tree, list, Panel::transparent());
        let drop_line = add(
            tree,
            scene_page,
            Panel::new()
                .with_background(p.accent)
                .with_border(0.0, None)
                .with_corner_radius(1.0)
                .hidden(),
        );

        let project = ProjectTab::build(tree, panel, ui_root, files_root);

        // The row menu: over everything, raised when it opens.
        let mut menu = PopupList::build_with(tree, ui_root, style::popup());
        // A menu shows every item; only a long list of choices scrolls.
        menu.max_rows = usize::MAX;

        let mut outline = Self {
            name: "Outline".into(),
            panel,
            scene_tab,
            scene_page,
            filter_bar,
            filter_field,
            filter: String::new(),
            scroll,
            list,
            rows: Vec::new(),
            entries: Arc::default(),
            tree_rows: Vec::new(),
            all_rows: Vec::new(),
            sliding: Vec::new(),
            row_shown: Vec::new(),
            spacer,
            window: (0, 0),
            cull_dirty: false,
            refresh_key: None,
            folded: BTreeMap::new(),
            scene_key: String::new(),
            locked: HashSet::new(),
            selected: None,
            hovered: None,
            drop_line,
            drag: None,
            menu,
            menu_items: Vec::new(),
            menu_for: None,
            width: 0.0,
            keys: false,
            fold_request: None,
            project_tab,
            project,
            ui_root,
            tab: DockTab::Scene,
            strip,
            running,
            live: false,
            icons: None,
        };
        outline.place(tree, layout);
        outline
    }

    /// Show class icons from `sheet` on the rows from the next rebuild.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        if let Some(f) = node_mut::<TextInput>(tree, self.filter_field) {
            f.icon = Some(sheet.image(Icon::Search));
        }
        self.project.set_icons(tree, sheet);
    }

    /// Fit the dock and its pages to `layout`.
    pub fn place(&mut self, tree: &mut NodeTree, layout: &EditorLayout) {
        let r = layout.outline();
        self.width = r.w;
        pin_panel(tree, self.panel, r, layout.window);
        let page = Vec2::new(r.w, (r.h - TAB_H).max(0.0));
        place::<Panel>(tree, self.scene_page, Vec2::new(0.0, TAB_H), page);
        self.project.place(tree, TAB_H, page);
        place::<HBox>(
            tree,
            self.filter_bar,
            Vec2::ZERO,
            Vec2::new(page.x, FILTER_H),
        );
        let list = Vec2::new(page.x, (page.y - FILTER_H).max(0.0));
        place::<ScrollContainer>(tree, self.scroll, Vec2::new(0.0, FILTER_H), list);
    }

    /// Show the Scene or the Project tab.
    pub fn show_tab(&mut self, tree: &mut NodeTree, tab: DockTab) {
        self.tab = tab;
        set_visible(tree, self.scene_page, tab == DockTab::Scene);
        set_visible(tree, self.project.page, tab == DockTab::Project);
        for (b, on) in [
            (self.scene_tab, tab == DockTab::Scene),
            (self.project_tab, tab == DockTab::Project),
        ] {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(on);
            }
        }
    }

    /// Mark the scene being edited and the one armed for placing in
    /// the Project tab, and its selection.
    pub fn mark_scenes(
        &mut self,
        tree: &mut NodeTree,
        current: Option<&str>,
        placing: Option<&str>,
    ) {
        self.project.mark(tree, current, placing);
    }

    /// Read the scene's nodes from `doc` and show them. Ignored while
    /// the rows are the running game's.
    pub fn rebuild(&mut self, ctx: &mut NodeContext, doc: &Document, selected: Option<NodeId>) {
        if self.live {
            return;
        }
        self.selected = selected;
        self.scene_key = doc
            .path()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.entries = Arc::new(entries(doc));
        self.respawn(ctx);
    }

    /// Show the rows of [`Self::entries`] the folds and the filter let
    /// through, replacing the ones shown.
    pub fn respawn(&mut self, ctx: &mut NodeContext) {
        if self.live {
            return;
        }
        self.clear_rows(ctx);
        let wide = self.width >= WIDE_DOCK;
        for i in 0..self.entries.len() {
            let e = self.entries[i].clone();
            let row = self.spawn_row(ctx, i, &e, wide);
            self.all_rows.push(row);
        }
        // A row is spawned shown.
        self.row_shown = vec![true; self.all_rows.len()];
        self.hovered = None;
        self.show_rows(ctx.tree(), false);
    }

    /// Show the rows the folds and the filter let through and hide the
    /// others, sliding them open or shut when `slide`; the fold arrows
    /// follow.
    pub fn show_rows(&mut self, tree: &mut NodeTree, slide: bool) {
        let shown = self.shown_entries();
        let mut wanted = vec![false; self.all_rows.len()];
        for &i in &shown {
            if let Some(w) = wanted.get_mut(i) {
                *w = true;
            }
        }
        let filtering = !self.filter.trim().is_empty();
        let folded: Vec<bool> = self
            .entries
            .iter()
            .map(|e| !filtering && self.is_folded(&e.path))
            .collect();
        let p = style::palette();
        for (i, row) in self.all_rows.iter().enumerate() {
            let want = wanted[i];
            if let Some(fold) = row.fold
                && let Some(b) = node_mut::<Button>(tree, fold)
            {
                let f = folded.get(i).copied().unwrap_or(false);
                let text = if f { "Unfold" } else { "Fold" };
                if b.text != text {
                    b.set_text(text);
                }
                let icon = if f {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                };
                set_small_icon(
                    b,
                    self.icons,
                    icon,
                    p.text_secondary,
                    if f { ">" } else { "v" },
                );
            }
            // A row spawned this frame is not in the tree yet: it shows.
            if tree.get(row.panel).is_none() {
                continue;
            }
            let visible = self.row_shown.get(i).copied().unwrap_or(true);
            let at = self.sliding.iter().position(|s| s.panel == row.panel);
            let closing = at.is_some_and(|a| !self.sliding[a].open);
            if want == (visible && !closing) {
                continue;
            }
            if let Some(shown) = self.row_shown.get_mut(i) {
                *shown = want;
            }
            // Turning back mid-slide starts from where the row is.
            let t = at.map_or(0.0, |a| 1.0 - self.sliding.remove(a).t);
            if slide {
                self.sliding.push(Slide {
                    panel: row.panel,
                    open: want,
                    t,
                });
                place_row(tree, row.panel, true, slide_height(want, t));
            } else {
                place_row(tree, row.panel, want, 1.0);
            }
        }
        self.tree_rows = shown
            .iter()
            .filter_map(|&i| self.all_rows.get(i).copied())
            .collect();
        self.rows = self.tree_rows.iter().map(|r| (r.button, r.node)).collect();
        self.cull_dirty = true;
        self.cull(tree);
    }

    /// Hide the shown rows scrolled well out of the list's view, and
    /// show the ones coming into it (v0.5): a big scene's rows are
    /// thousands of controls, and every frame lays out, routes and
    /// draws the visible ones. The spacer takes the place of the rows
    /// above; the list keeps the height of all of them, so the
    /// scrollbar is the same. Nothing changes on screen.
    pub fn cull(&mut self, tree: &mut NodeTree) {
        let n = self.tree_rows.len();
        let view = tree
            .get_as::<ScrollContainer>(self.scroll)
            .map(|s| (s.scroll(), s.rect().h));
        // Some rows past each edge, so a scroll shows no gap while the
        // list catches up.
        const MARGIN: usize = 12;
        let (lo, hi) = match view {
            Some((top, h)) if h > 0.0 && !self.live => {
                let first = (top / ROW_H).floor().max(0.0) as usize;
                let last = ((top + h) / ROW_H).ceil().max(0.0) as usize;
                (first.saturating_sub(MARGIN).min(n), (last + MARGIN).min(n))
            }
            _ => (0, n),
        };
        if (lo, hi) == self.window && !self.cull_dirty {
            return;
        }
        self.cull_dirty = false;
        self.window = (lo, hi);
        // A row sliding far from the view stops at once: it would show
        // in the wrong place, next to the spacer.
        let first = self.tree_rows.get(lo).map_or(usize::MAX, |r| r.entry);
        let last = hi
            .checked_sub(1)
            .and_then(|k| self.tree_rows.get(k))
            .map_or(0, |r| r.entry);
        let entry_of = |panel: NodeId| self.all_rows.iter().position(|r| r.panel == panel);
        let far: Vec<Slide> = self
            .sliding
            .iter()
            .copied()
            .filter(|s| entry_of(s.panel).is_none_or(|i| i < first || i > last))
            .collect();
        for s in &far {
            place_row(tree, s.panel, s.open, 1.0);
        }
        self.sliding.retain(|s| !far.contains(s));
        for (k, row) in self.tree_rows.iter().enumerate() {
            if self.sliding.iter().any(|s| s.panel == row.panel) {
                continue;
            }
            let on = k >= lo && k < hi;
            match node_mut::<Panel>(tree, row.panel) {
                Some(p) => {
                    if p.base().visible != on {
                        p.base_mut().visible = on;
                    }
                }
                // Spawned this frame: culled once it is in the tree.
                None => self.cull_dirty = true,
            }
        }
        let above = Vec2::new(0.0, lo as f32 * ROW_H);
        if let Some(p) = node_mut::<Panel>(tree, self.spacer)
            && (p.base().min_size != above || p.base().visible != (lo > 0))
        {
            p.base_mut().min_size = above;
            p.base_mut().visible = lo > 0;
        }
        // The list as tall as all its shown rows (the padding below
        // them too).
        let floor = if hi < n {
            Vec2::new(0.0, n as f32 * ROW_H + space::XS)
        } else {
            Vec2::ZERO
        };
        if let Some(l) = node_mut::<VBox>(tree, self.list)
            && l.base().min_size != floor
        {
            l.base_mut().min_size = floor;
        }
    }

    /// The rect of a row's control `id` while its row shows (a row
    /// folded away or culled keeps its last rect).
    fn shown_rect(&self, tree: &NodeTree, row: &TreeRow, id: NodeId) -> Option<Rect> {
        tree.get(row.panel)
            .is_some_and(|n| n.visible())
            .then(|| rect_of(tree, id))
            .flatten()
    }

    /// Move the sliding rows on by `dt` seconds.
    pub fn slide(&mut self, tree: &mut NodeTree, dt: f32) {
        if self.sliding.is_empty() {
            return;
        }
        for s in &mut self.sliding {
            s.t = (s.t + dt / SLIDE_TIME).min(1.0);
            let done = s.t >= 1.0;
            let shown = s.open || !done;
            let share = if done { 1.0 } else { slide_height(s.open, s.t) };
            place_row(tree, s.panel, shown, share);
        }
        let before = self.sliding.len();
        self.sliding.retain(|s| s.t < 1.0);
        // A row done sliding open is culled again if out of view.
        self.cull_dirty |= self.sliding.len() != before;
    }

    fn clear_rows(&mut self, ctx: &mut NodeContext) {
        let panels: HashSet<NodeId> = self.all_rows.iter().map(|r| r.button).collect();
        for &(button, _) in &self.rows {
            if !panels.contains(&button) {
                ctx.despawn(button);
            }
        }
        for row in std::mem::take(&mut self.all_rows) {
            ctx.despawn(row.panel);
        }
        self.tree_rows.clear();
        self.sliding.clear();
        self.rows.clear();
    }

    /// The entries shown: every one under no folded node, or, with a
    /// filter, the ones that match and their ancestors.
    pub fn shown_entries(&self) -> Vec<usize> {
        let filter = self.filter.trim().to_lowercase();
        if !filter.is_empty() {
            let mut keep = vec![false; self.entries.len()];
            // Ancestors of entry i are the nearest earlier entries with a
            // smaller depth, one per level.
            for (i, e) in self.entries.iter().enumerate() {
                let hit = e.name.to_lowercase().contains(&filter)
                    || e.class.to_lowercase().contains(&filter);
                if !hit {
                    continue;
                }
                keep[i] = true;
                let mut depth = e.depth;
                for j in (0..i).rev() {
                    if depth == 0 {
                        break;
                    }
                    if self.entries[j].depth < depth {
                        keep[j] = true;
                        depth = self.entries[j].depth;
                    }
                }
            }
            return (0..self.entries.len()).filter(|&i| keep[i]).collect();
        }
        let folded = self.folded.get(&self.scene_key);
        let mut out = Vec::new();
        let mut hide_below: Option<usize> = None;
        for (i, e) in self.entries.iter().enumerate() {
            if let Some(d) = hide_below {
                if e.depth > d {
                    continue;
                }
                hide_below = None;
            }
            out.push(i);
            if e.has_children && folded.is_some_and(|f| f.contains(&e.path)) {
                hide_below = Some(e.depth);
            }
        }
        out
    }

    /// The node at `path` is folded in this scene.
    pub fn is_folded(&self, path: &str) -> bool {
        self.folded
            .get(&self.scene_key)
            .is_some_and(|f| f.contains(path))
    }

    /// Fold or unfold the node of entry `i`.
    pub fn toggle_fold(&mut self, ctx: &mut NodeContext, i: usize) {
        let Some(e) = self.entries.get(i) else { return };
        let set = self.folded.entry(self.scene_key.clone()).or_default();
        if !set.remove(&e.path) {
            set.insert(e.path.clone());
        }
        self.show_rows(ctx.tree(), true);
    }

    /// Show the rows matching `text`.
    pub fn set_filter(&mut self, ctx: &mut NodeContext, text: &str) {
        if self.filter == text {
            return;
        }
        self.filter = text.to_string();
        self.show_rows(ctx.tree(), false);
    }

    fn spawn_row(&self, ctx: &mut NodeContext, i: usize, e: &TreeEntry, wide: bool) -> TreeRow {
        let p = style::palette();
        let selected = self.selected == Some(e.node);
        let panel = ctx.spawn_child(
            self.list,
            Panel::new()
                .with_border(0.0, None)
                .clipping()
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        if let Some(pn) = node_mut::<Panel>(ctx.tree(), panel) {
            paint_panel(pn, selected, false, false);
        }
        // Held at the top at full height: a sliding row shows its top.
        let hbox = ctx.spawn_child(
            panel,
            HBox::new()
                .with_spacing(0.0)
                // XXS: the arrow's stroke sits inside its cell, so it
                // lines up with the field's edge (as the inspector's).
                .with_padding(Margins::new(
                    space::XXS + e.depth as f32 * INDENT,
                    0.0,
                    space::XS,
                    0.0,
                ))
                .with_anchors(Anchors::TOP_WIDE)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let fold = if e.has_children {
            let folded = self.is_folded(&e.path) && self.filter.trim().is_empty();
            let mut b = Button::new(if folded { "Unfold" } else { "Fold" })
                .flat()
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(FOLD_W, ROW_H));
            set_small_icon(
                &mut b,
                self.icons,
                if folded {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                p.text_secondary,
                if folded { ">" } else { "v" },
            );
            Some(ctx.spawn_child(hbox, b))
        } else {
            ctx.spawn_child(
                hbox,
                Panel::transparent().with_min_size(Vec2::new(FOLD_W, ROW_H)),
            );
            None
        };
        // An instance root shows its scene's file; what is inside an
        // instance is greyed (locked, ADR-060).
        let hint = match &e.instance {
            Some(path) => path.rsplit('/').next().unwrap_or(path).to_string(),
            None => e.class.to_string(),
        };
        let mut b = Button::new(e.name.as_str())
            .flat()
            .with_hint(if wide { hint } else { String::new() })
            .with_selected(selected)
            .with_min_size(Vec2::new(0.0, ROW_H))
            .expanding();
        if e.muted() {
            b.text_color = Some(p.text_disabled);
        }
        set_row_icon(
            &mut b,
            class_icon_for(self.icons, e.class, e.placed, !e.in_instance),
        );
        let b = if e.in_instance { b.disabled() } else { b };
        let button = ctx.spawn_child(hbox, b);
        let eye = (e.visible.is_some() && !e.in_instance).then(|| {
            let mut b = Button::new("Visible")
                .flat()
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(TOGGLE_W, ROW_H));
            paint_eye(&mut b, self.icons, e.visible == Some(true), false);
            ctx.spawn_child(hbox, b)
        });
        let pause = e.paused.filter(|_| !e.in_instance).map(|paused| {
            let mut b = Button::new("Pause")
                .flat()
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(TOGGLE_W, ROW_H));
            paint_pause(&mut b, self.icons, e.class, paused, false);
            ctx.spawn_child(hbox, b)
        });
        let lock = (e.parent.is_some() || e.visible.is_some()).then(|| {
            let mut b = Button::new("Lock")
                .flat()
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(TOGGLE_W, ROW_H))
                .with_tooltip("Lock: the scene view cannot pick or drag the node");
            paint_lock(&mut b, self.icons, self.locked.contains(&e.node), false);
            ctx.spawn_child(hbox, b)
        });
        TreeRow {
            node: e.node,
            entry: i,
            panel,
            fold,
            button,
            eye,
            pause,
            lock,
        }
    }

    /// Update the selection, names, eyes and locks in place. Ignored
    /// while the rows are the running game's.
    pub fn refresh(&mut self, tree: &mut NodeTree, doc: &Document, selected: Option<NodeId>) {
        if self.live {
            return;
        }
        self.selected = selected;
        let p = style::palette();
        let hovered = self.hovered;
        // Every row when anything a row shows may have changed (an
        // edit, undo, the selection, the hover, a lock, a drag); else
        // only the rows in view, which a frame can change in place
        // (v0.5: a big scene has thousands of rows).
        let mut locked: Vec<NodeId> = self.locked.iter().copied().collect();
        locked.sort_unstable();
        let key = RefreshKey {
            revision: doc.revision(),
            selected,
            hovered,
            locked,
            drop: self.drag.and_then(|d| d.drop),
            rows: self.tree_rows.len(),
            first: self.tree_rows.first().map(|r| r.panel),
        };
        let all = self.refresh_key.as_ref() != Some(&key);
        self.refresh_key = Some(key);
        let rows = if all {
            &self.tree_rows[..]
        } else {
            let (lo, hi) = self.window;
            self.tree_rows
                .get(lo.min(hi)..hi.min(self.tree_rows.len()))
                .unwrap_or(&[])
        };
        for row in rows {
            let node = doc.tree().get(row.node);
            let name = node.map_or_else(String::new, |n| n.name().to_string());
            let visible = node.and_then(|n| n.get_property("visible")?.as_bool());
            let paused = paused_of(doc.tree(), row.node, visible);
            let mut class = "";
            let mut muted = false;
            if let Some(e) = self.entries.get(row.entry) {
                // Written only when changed: the list is shared.
                if e.visible != visible || e.paused != paused || e.name != name {
                    let e = &mut Arc::make_mut(&mut self.entries)[row.entry];
                    e.visible = visible;
                    e.paused = paused;
                    e.name.clone_from(&name);
                }
                let e = &self.entries[row.entry];
                class = e.class;
                muted = e.muted();
            }
            let is_selected = selected == Some(row.node);
            let is_hovered = hovered == Some(row.node);
            if let Some(b) = node_mut::<Button>(tree, row.button) {
                if b.text != name {
                    b.set_text(name);
                }
                b.set_selected(is_selected);
                let colour = muted.then_some(p.text_disabled);
                if b.text_color != colour {
                    b.text_color = colour;
                }
            }
            if let Some(eye) = row.eye
                && let Some(b) = node_mut::<Button>(tree, eye)
            {
                paint_eye(b, self.icons, visible != Some(false), is_hovered);
            }
            if let Some(pause) = row.pause
                && let Some(b) = node_mut::<Button>(tree, pause)
            {
                paint_pause(b, self.icons, class, paused == Some(true), is_hovered);
            }
            if let Some(lock) = row.lock
                && let Some(b) = node_mut::<Button>(tree, lock)
            {
                paint_lock(b, self.icons, self.locked.contains(&row.node), is_hovered);
            }
            let target = self
                .drag
                .and_then(|d| d.drop)
                .is_some_and(|d| d == Drop::Into(row.entry));
            if let Some(pn) = node_mut::<Panel>(tree, row.panel) {
                paint_panel(pn, is_selected, is_hovered, target);
            }
        }
    }

    /// The row whose name button, eye, pause, lock or fold arrow is
    /// `button`.
    fn row_of(&self, button: NodeId) -> Option<&TreeRow> {
        self.tree_rows.iter().find(|r| {
            r.button == button
                || r.eye == Some(button)
                || r.pause == Some(button)
                || r.lock == Some(button)
                || r.fold == Some(button)
        })
    }

    /// `pos` is on the Scene tab's list.
    fn row_area(&self, tree: &NodeTree, pos: Vec2) -> bool {
        tree.get(self.scene_page).is_some_and(|n| n.visible())
            && rect_of(tree, self.scroll).is_some_and(|r| r.contains(pos))
    }

    /// The shown row under `pos` (its background's rect).
    fn row_at(&self, tree: &NodeTree, pos: Vec2) -> Option<TreeRow> {
        let view = tree.get_as::<ScrollContainer>(self.scroll)?.rect();
        // A dialog or popup over the list keeps the pointer from it.
        if !view.contains(pos)
            || !super::prop_row::reaches(tree, self.scroll, pos)
            || !tree.get(self.scene_page).is_some_and(|n| n.visible())
        {
            return None;
        }
        self.tree_rows
            .iter()
            .find(|r| {
                self.shown_rect(tree, r, r.panel)
                    .is_some_and(|rect| rect.contains(pos))
            })
            .copied()
    }

    /// The filter field has the keys, the row menu is open or a row is
    /// being dragged in the dock `id`, or the Project tab's filter, name
    /// field or menu takes it: Escape is the dock's, not a quit.
    pub fn takes_escape(tree: &mut NodeTree, id: NodeId) -> bool {
        // Not the whole Project tab cloned: it holds every file row.
        let Some((ui_root, field, dragging, menu, project)) =
            node_mut::<Outline>(tree, id).map(|o| {
                (
                    o.ui_root,
                    o.filter_field,
                    o.drag.is_some_and(|d| d.active),
                    o.menu.is_open(),
                    o.project.escape_state(),
                )
            })
        else {
            return false;
        };
        let focused = node_mut::<UiRoot>(tree, ui_root).and_then(|r| r.focused());
        focused == Some(field) || dragging || menu || project.takes_escape(tree)
    }

    /// The row menu of the dock `id` shows and covers `pos`.
    pub fn menu_covers_at(tree: &NodeTree, id: NodeId, pos: Vec2) -> bool {
        tree.get_as::<Outline>(id)
            .is_some_and(|o| o.menu_covers(tree, pos))
    }

    /// The row menu shows.
    pub fn menu_open(&self, _tree: &NodeTree) -> bool {
        self.menu.is_open()
    }

    /// The row menu (or the Project tab's) shows and covers `pos`.
    pub fn menu_covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.menu.covers(tree, pos) || self.project.menu_covers(tree, pos)
    }

    /// Open the row menu for `entry` at `at` (a window point).
    pub fn open_menu(&mut self, ctx: &mut NodeContext, entry: usize, at: Vec2) {
        self.close_menu(ctx);
        let Some(e) = self.entries.get(entry).cloned() else {
            return;
        };
        use EditorCommand as C;
        use OutlineCommand as O;
        let mut items: Vec<Option<(&str, String, EditorCommand)>> = vec![
            Some(("Rename", "F2".into(), C::FocusRename)),
            Some(("Duplicate", style::command_key("D"), C::Duplicate)),
            Some(("Delete", "Del".into(), C::Delete)),
            None,
            Some(("Copy", style::command_key("C"), C::Copy)),
            Some(("Paste", style::command_key("V"), C::Paste)),
            Some(("Add Child Node…", style::command_key("A"), C::OpenAddNode)),
            None,
            Some(("Move Up", style::alt_key("↑"), C::Shift(Shift::Up))),
            Some(("Move Down", style::alt_key("↓"), C::Shift(Shift::Down))),
            Some(("Move Into Node Above", "Tab".into(), C::Shift(Shift::In))),
            Some((
                "Move Out of Parent",
                super::zoom::shift_key("Tab"),
                C::Shift(Shift::Out),
            )),
            None,
        ];
        if let Some(v) = e.visible {
            let text = if v { "Hide" } else { "Show" };
            items.push(Some((
                text,
                String::new(),
                C::Outline(O::ToggleVisible(e.node)),
            )));
        }
        if let Some(paused) = e.paused {
            let text = if paused { "Resume" } else { "Pause" };
            items.push(Some((
                text,
                String::new(),
                C::Outline(O::TogglePaused(e.node)),
            )));
        }
        let text = if self.locked.contains(&e.node) {
            "Unlock"
        } else {
            "Lock"
        };
        items.push(Some((
            text,
            String::new(),
            C::Outline(O::ToggleLock(e.node)),
        )));
        let mut list = Vec::new();
        for item in items {
            match item {
                Some((text, key, command)) => {
                    let editable = !e.in_instance || matches!(command, C::Copy | C::FocusRename);
                    let root_move = e.parent.is_none()
                        && matches!(command, C::Shift(_) | C::Delete | C::Duplicate);
                    let item = PopupItem::new(text).with_hint(key);
                    list.push(if !editable || root_move {
                        item.disabled()
                    } else {
                        item
                    });
                    self.menu_items.push(Some(command));
                }
                None => {
                    list.push(PopupItem::separator());
                    self.menu_items.push(None);
                }
            }
        }
        let how = PopupOpen::menu(PopupPlace::At(at), None).with_min_width(MENU_W);
        self.menu.open_in(ctx, self.ui_root, &list, how);
        self.menu_for = Some(e.node);
    }

    /// Close the row menu.
    pub fn close_menu(&mut self, ctx: &mut NodeContext) {
        self.menu.close(ctx.tree());
        self.menu_items.clear();
        self.menu_for = None;
    }

    /// Where a row dragged to `pos` would land, if it may.
    fn drop_at(&self, tree: &NodeTree, from: usize, pos: Vec2) -> Option<Drop> {
        let row = self.row_at(tree, pos)?;
        let r = rect_of(tree, row.panel)?;
        let t = row.entry;
        let target = self.entries.get(t)?;
        // Never onto itself or under its own subtree.
        if self.is_within(t, from) || target.in_instance {
            return None;
        }
        let at = (pos.y - r.y) / r.h.max(1.0);
        let shown_children =
            target.has_children && !(self.is_folded(&target.path) && self.filter.trim().is_empty());
        let drop = if target.parent.is_none() {
            Drop::Into(t)
        } else if at < 0.3 {
            Drop::Before(t)
        } else if at > 0.7 && !shown_children {
            Drop::After(t)
        } else {
            Drop::Into(t)
        };
        Some(drop)
    }

    /// Entry `i` is entry `of` or under it.
    fn is_within(&self, i: usize, of: usize) -> bool {
        let Some(base) = self.entries.get(of) else {
            return false;
        };
        if i == of {
            return true;
        }
        i > of
            && self.entries[of + 1..=i]
                .iter()
                .all(|e| e.depth > base.depth)
    }

    /// The `Move` a drop of entry `from` asks for.
    pub fn move_for(&self, from: usize, drop: Drop) -> Option<OutlineCommand> {
        let source = self.entries.get(from)?;
        let (parent, index) = match drop {
            Drop::Into(t) => (self.entries.get(t)?.node, None),
            Drop::Before(t) | Drop::After(t) => {
                let target = self.entries.get(t)?;
                let parent = target.parent?;
                let mut index = target.index + usize::from(matches!(drop, Drop::After(_)));
                // Counted among the other children: the moved node leaves
                // its place first.
                if source.parent == Some(parent) && source.index < index {
                    index -= 1;
                }
                (parent, Some(index))
            }
        };
        Some(OutlineCommand::Move {
            node: source.node,
            parent,
            index,
        })
    }

    /// Show where the drag would land: a line between rows, or the
    /// target row outlined.
    fn show_drop(&self, tree: &mut NodeTree, drop: Option<Drop>) {
        let line = match drop {
            Some(Drop::Before(t) | Drop::After(t)) => {
                let after = matches!(drop, Some(Drop::After(_)));
                let row = self.tree_rows.iter().find(|r| r.entry == t);
                let page = rect_of(tree, self.scene_page);
                match (row.and_then(|r| rect_of(tree, r.panel)), page) {
                    (Some(r), Some(page)) => {
                        let depth = space::XXS + self.entries[t].depth as f32 * INDENT + FOLD_W;
                        let y = if after { r.y + r.h } else { r.y } - 1.0;
                        Some(Rect::new(
                            r.x + depth - page.x,
                            y - page.y,
                            (r.w - depth).max(8.0),
                            2.0,
                        ))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        match line {
            Some(r) => {
                place::<Panel>(
                    tree,
                    self.drop_line,
                    Vec2::new(r.x, r.y),
                    Vec2::new(r.w, r.h),
                );
                set_visible(tree, self.drop_line, true);
            }
            None => set_visible(tree, self.drop_line, false),
        }
        for row in &self.tree_rows {
            let target = drop == Some(Drop::Into(row.entry));
            let selected = self.selected == Some(row.node);
            let hovered = self.hovered == Some(row.node) && drop.is_none();
            if let Some(pn) = node_mut::<Panel>(tree, row.panel) {
                paint_panel(pn, selected, hovered, target);
            }
        }
    }

    /// Each frame: hover, drags, the row menu, Escape in the filter.
    fn frame(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        let input = ctx.input().clone();
        let pos = input.mouse_pos;
        // The row menu: a press outside closes it.
        if self.menu.is_open() {
            // The row under a moving pointer lights.
            let _ = self.menu.frame(ctx.tree(), pos);
            let outside = self.menu.press_outside(ctx.tree(), pos);
            if ((input.mouse_left_pressed || input.mouse_right_pressed) && outside)
                || input.is_key_pressed(Key::Escape)
            {
                self.close_menu(ctx);
            }
            return;
        }
        if self.live {
            self.keys = false;
            return;
        }
        if input.mouse_left_pressed || input.mouse_right_pressed {
            self.keys = self.row_area(ctx.tree(), pos);
        }
        if let Some((node, fold)) = self.fold_request.take()
            && let Some(i) = self.entries.iter().position(|e| e.node == node)
            && self.entries[i].has_children
            && self.is_folded(&self.entries[i].path) != fold
        {
            self.toggle_fold(ctx, i);
        }
        // Escape in the filter clears it.
        let focused = node_mut::<UiRoot>(ctx.tree(), self.ui_root).and_then(|r| r.focused());
        if focused == Some(self.filter_field) && input.is_key_pressed(Key::Escape) {
            if let Some(f) = node_mut::<TextInput>(ctx.tree(), self.filter_field) {
                f.set_text("");
            }
            if let Some(r) = node_mut::<UiRoot>(ctx.tree(), self.ui_root) {
                r.request_focus(None);
            }
            self.set_filter(ctx, "");
            return;
        }
        // Hover: the row under the pointer shows its class and lock.
        let under = self.row_at(ctx.tree(), pos).map(|r| r.node);
        if under != self.hovered {
            self.hovered = under;
            self.paint_hover(ctx.tree());
        }
        // A right click: select the row and open its menu.
        if input.mouse_right_pressed
            && let Some(row) = self.row_at(ctx.tree(), pos)
        {
            ctx.emit(NodeSelected {
                sender: me,
                node: row.node,
            });
            self.open_menu(ctx, row.entry, pos);
            return;
        }
        // Drags.
        if input.mouse_left_pressed {
            self.drag = self
                .tree_rows
                .iter()
                .find(|r| {
                    self.shown_rect(ctx.tree(), r, r.button)
                        .is_some_and(|b| b.contains(pos))
                })
                .filter(|r| {
                    self.entries
                        .get(r.entry)
                        .is_some_and(|e| e.parent.is_some() && !e.in_instance)
                })
                .map(|r| RowDrag {
                    entry: r.entry,
                    from: pos,
                    active: false,
                    drop: None,
                });
            return;
        }
        let Some(mut drag) = self.drag else { return };
        if input.is_key_pressed(Key::Escape) {
            self.drag = None;
            self.show_drop(ctx.tree(), None);
            return;
        }
        if input.mouse_left_down {
            if !drag.active && pos.distance(drag.from) >= DRAG_START {
                drag.active = true;
            }
            if drag.active {
                drag.drop = self.drop_at(ctx.tree(), drag.entry, pos);
                self.show_drop(ctx.tree(), drag.drop);
            }
            self.drag = Some(drag);
            return;
        }
        // Released.
        self.drag = None;
        self.show_drop(ctx.tree(), None);
        if let (true, Some(drop)) = (drag.active, drag.drop)
            && let Some(command) = self.move_for(drag.entry, drop)
        {
            ctx.emit(CommandRequested {
                sender: me,
                command: EditorCommand::Outline(command),
            });
        }
    }

    /// Show the hovered row's class, lock and bright eye (or pause); the
    /// others' back to rest.
    fn paint_hover(&self, tree: &mut NodeTree) {
        let wide = self.width >= WIDE_DOCK;
        for row in &self.tree_rows {
            let Some(e) = self.entries.get(row.entry) else {
                continue;
            };
            let on = self.hovered == Some(row.node);
            if let Some(b) = node_mut::<Button>(tree, row.button) {
                let hint = if on || wide {
                    match &e.instance {
                        Some(path) => path.rsplit('/').next().unwrap_or(path).to_string(),
                        None => e.class.to_string(),
                    }
                } else {
                    String::new()
                };
                if b.hint != hint {
                    b.set_hint(hint);
                }
            }
            if let Some(eye) = row.eye
                && let Some(b) = node_mut::<Button>(tree, eye)
            {
                paint_eye(b, self.icons, e.visible != Some(false), on);
            }
            if let Some(pause) = row.pause
                && let Some(b) = node_mut::<Button>(tree, pause)
            {
                paint_pause(b, self.icons, e.class, e.paused == Some(true), on);
            }
            if let Some(lock) = row.lock
                && let Some(b) = node_mut::<Button>(tree, lock)
            {
                paint_lock(b, self.icons, self.locked.contains(&row.node), on);
            }
            let selected = self.selected == Some(row.node);
            if let Some(pn) = node_mut::<Panel>(tree, row.panel) {
                paint_panel(pn, selected, on, false);
            }
        }
    }
}

/// The scene's nodes, depth first, with what the tree shows of each.
pub fn entries(doc: &Document) -> Vec<TreeEntry> {
    let tree = doc.tree();
    let mut names: Vec<String> = Vec::new();
    doc.outline()
        .into_iter()
        .map(|row| {
            names.truncate(row.depth);
            if row.depth > 0 {
                names.push(row.name.clone());
            }
            let parent = tree.parent(row.id);
            let index = parent.map_or(0, |p| {
                tree.children(p)
                    .iter()
                    .position(|&c| c == row.id)
                    .unwrap_or(0)
            });
            let node = tree.get(row.id);
            let visible = node
                .filter(|n| n.property_list().contains(&"visible"))
                .and_then(|n| n.get_property("visible")?.as_bool());
            let paused = paused_of(tree, row.id, visible);
            TreeEntry {
                node: row.id,
                name: row.name.clone(),
                class: row.class,
                instance: row.instance.clone(),
                depth: row.depth,
                parent,
                index,
                has_children: !tree.children(row.id).is_empty(),
                path: if names.is_empty() {
                    ".".into()
                } else {
                    names.join("/")
                },
                placed: node.is_some_and(|n| n.transform().is_some()),
                in_instance: row.locked,
                visible,
                paused,
            }
        })
        .collect()
}

/// A row's background: the selection, a hover, or a drop target's
/// accent border.
pub(super) fn paint_panel(p: &mut Panel, selected: bool, hovered: bool, target: bool) {
    let pal = style::palette();
    let bg = if selected {
        Some(pal.selection)
    } else if hovered {
        Some(pal.button_hover)
    } else {
        None
    };
    let transparent = bg.is_none() && !target;
    let border = if target { 1.0 } else { 0.0 };
    if p.transparent != transparent
        || p.background != bg
        || p.border_width != border
        || p.border_color != Some(pal.accent)
    {
        p.transparent = transparent;
        p.background = Some(bg.unwrap_or(Color::new(0.0, 0.0, 0.0, 0.0)));
        p.border_width = border;
        p.border_color = Some(pal.accent);
    }
}

/// The eye: open and dim while visible (bright when hovered), closed
/// and clear while hidden.
fn paint_eye(b: &mut Button, icons: Option<IconSheet>, visible: bool, hovered: bool) {
    let p = style::palette();
    let (icon, tint, text, tip) = if visible {
        // Dim at rest, but always there to see.
        let tint = if hovered { p.text } else { p.text_muted };
        (Icon::Eye, tint, "o", "Visible: click to hide it")
    } else {
        (Icon::EyeClosed, p.text, "-", "Hidden: click to show it")
    };
    set_small_icon(b, icons, icon, tint, text);
    if b.base().tooltip != tip {
        b.base_mut().tooltip = tip.to_string();
    }
}

/// Whether `id` is paused, for a node that draws nothing (no
/// `visible`); `None` for one that draws.
fn paused_of(tree: &NodeTree, id: NodeId, visible: Option<bool>) -> Option<bool> {
    visible
        .is_none()
        .then(|| tree.process_mode(id) == ember_scene::ProcessMode::Disabled)
}

/// The pause toggle of a node that draws nothing (`class`): a pause
/// sign, dim while it runs (bright when hovered), lit in the accent
/// while paused (a play sign on hover: a click runs it again).
fn paint_pause(b: &mut Button, icons: Option<IconSheet>, class: &str, paused: bool, hovered: bool) {
    let p = style::palette();
    let (icon, tint, text) = match (paused, hovered) {
        (false, false) => (Icon::Pause, p.text_muted, "="),
        (false, true) => (Icon::Pause, p.text, "="),
        (true, false) => (Icon::Pause, p.accent_fg, "="),
        (true, true) => (Icon::Play, p.accent_fg, ">"),
    };
    set_small_icon(b, icons, icon, tint, text);
    let tip = pause_tip(class, paused);
    if b.base().tooltip != tip {
        b.base_mut().tooltip = tip;
    }
}

/// The pause toggle's tooltip for a node of `class`.
pub fn pause_tip(class: &str, paused: bool) -> String {
    if paused {
        "Paused: click to run it again\nIt stays stopped in the game too".to_string()
    } else {
        format!(
            "Pause: stops this {class} until you switch it back\nDraws nothing: nothing to hide"
        )
    }
}

/// The lock: shown while set, else only on the hovered row.
fn paint_lock(b: &mut Button, icons: Option<IconSheet>, locked: bool, hovered: bool) {
    let p = style::palette();
    let (icon, tint, text) = if locked {
        (Icon::Lock, p.accent_fg, "L")
    } else if hovered {
        (Icon::LockOpen, p.text_muted, "l")
    } else {
        (Icon::LockOpen, Color::new(0.0, 0.0, 0.0, 0.0), "")
    };
    set_small_icon(b, icons, icon, tint, text);
}

/// Give `b` the small `icon` in `tint`, or `text` without a sheet.
pub(super) fn set_small_icon(
    b: &mut Button,
    icons: Option<IconSheet>,
    icon: Icon,
    tint: Color,
    text: &str,
) {
    match icons {
        Some(sheet) => {
            let want = ButtonIcon {
                size: SMALL_ICON,
                only: true,
                tint: Some(tint),
                ..ButtonIcon::new(sheet.image(icon))
            };
            if b.icon != Some(want) {
                b.set_icon(Some(want));
            }
            if b.align != Alignment::Center {
                b.align = Alignment::Center;
            }
        }
        None => {
            if b.text != text {
                b.set_text(text);
            }
            if b.align != Alignment::Center {
                b.align = Alignment::Center;
            }
            let colour = Some(tint);
            if b.text_color != colour {
                b.text_color = colour;
            }
        }
    }
}

/// The laid-out rect of control `id`.
pub(super) fn rect_of(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    let node = tree.get(id)?.as_any();
    node.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| node.downcast_ref::<Panel>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<ScrollContainer>().map(|p| p.rect()))
}

impl Outline {
    /// Show the running tree (`true`) or the scene's nodes again; the
    /// tab keeps its name and colours (D7.6). The caller fills the rows
    /// after.
    pub fn set_live(&mut self, tree: &mut NodeTree, live: bool) {
        self.live = live;
        self.drag = None;
        set_visible(tree, self.filter_field, !live);
    }

    /// The "Running" toggle: `shown` while a game plays here, lit while
    /// the rows are the running tree.
    pub fn set_running_toggle(&self, tree: &mut NodeTree, shown: bool, on: bool) {
        if let Some(b) = node_mut::<Button>(tree, self.running) {
            b.base_mut().visible = shown;
            b.set_selected(on);
        }
    }

    /// Replace the rows with the running tree's (`rows`), `more` rows
    /// left out past the cap.
    pub fn show_live(
        &mut self,
        ctx: &mut NodeContext,
        rows: &[crate::live::LiveRow],
        selected: Option<NodeId>,
        more: usize,
    ) {
        self.clear_rows(ctx);
        self.rows = rows
            .iter()
            .map(|row| {
                let hint = match row.origin {
                    Err(crate::live::NotKept::Spawned) => format!("{} · new", row.class),
                    _ => row.class.to_string(),
                };
                let mut b = Button::new(row.name.as_str())
                    .flat()
                    .with_hint(hint)
                    .with_indent(row.depth as f32 * INDENT)
                    .with_selected(selected == Some(row.id))
                    .with_min_size(Vec2::new(0.0, ROW_H));
                set_row_icon(&mut b, class_icon_for(self.icons, row.class, false, true));
                (ctx.spawn_child(self.list, b), row.id)
            })
            .collect();
        if more > 0 {
            let b = Button::new(format!("… {more} more nodes"))
                .flat()
                .disabled()
                .with_min_size(Vec2::new(0.0, ROW_H));
            let b = ctx.spawn_child(self.list, b);
            self.rows.push((b, NodeId::default()));
        }
    }

    /// Update the running rows' names and the selection in place.
    pub fn refresh_live(
        &self,
        tree: &mut NodeTree,
        rows: &[crate::live::LiveRow],
        selected: Option<NodeId>,
    ) {
        for (&(button, node), row) in self.rows.iter().zip(rows) {
            if let Some(b) = node_mut::<Button>(tree, button) {
                if b.text != row.name {
                    b.set_text(row.name.clone());
                }
                b.set_selected(selected == Some(node));
            }
        }
    }
}

/// A row's icon for `class` (`placed`: it has a position, for a class
/// without its own icon), in its kind's colour when `tinted`, else in
/// the row's text colour. `None` without a sheet.
fn class_icon_for(
    sheet: Option<IconSheet>,
    class: &str,
    placed: bool,
    tinted: bool,
) -> Option<ButtonIcon> {
    let icon = class_icon(class, placed);
    Some(ButtonIcon {
        size: ROW_ICON,
        tint: icon.kind().filter(|_| tinted).map(|k| k.color()),
        ..ButtonIcon::new(sheet?.image(icon))
    })
}

/// Put `icon` on a row, with less room above and below so the row
/// keeps its height with the 20-unit icon, and XS after the fold
/// arrow: the icon sits where the Project tab's does.
fn set_row_icon(b: &mut Button, icon: Option<ButtonIcon>) {
    if icon.is_some() {
        b.padding = Some(Vec2::new(space::XS, ROW_ICON_PAD));
    }
    b.set_icon(icon);
}

/// Store `outline` back as the dock node `me`.
fn store(ctx: &mut NodeContext, me: NodeId, outline: Outline) {
    if let Some(slot) = node_mut::<Outline>(ctx.tree(), me) {
        *slot = outline;
    }
}

impl ember_scene::Node for Outline {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<TextChanged>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut outline) = node_mut::<Outline>(ctx.tree(), me).cloned() else {
                return;
            };
            if ev.input == outline.filter_field {
                outline.set_filter(ctx, &ev.text);
            } else if ev.input == outline.project.filter_field {
                outline.project.set_filter(ctx, &ev.text);
            } else {
                return;
            }
            store(ctx, me, outline);
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut outline) = node_mut::<Outline>(ctx.tree(), me).cloned() else {
                return;
            };
            let command = outline.project.submit(ctx, ev.input);
            store(ctx, me, outline);
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut outline) = node_mut::<Outline>(ctx.tree(), me).cloned() else {
                return;
            };
            match outline.project.click(ctx, ev.button) {
                Some(ClickResult::Handled) => {
                    store(ctx, me, outline);
                    return;
                }
                Some(ClickResult::Send(command)) => {
                    store(ctx, me, outline);
                    ctx.emit(CommandRequested {
                        sender: me,
                        command,
                    });
                    return;
                }
                None => {}
            }
            let tab = [
                (outline.scene_tab, DockTab::Scene),
                (outline.project_tab, DockTab::Project),
            ]
            .into_iter()
            .find(|(b, _)| *b == ev.button);
            let mut send = None;
            if let Some((_, tab)) = tab {
                outline.show_tab(ctx.tree(), tab);
            } else if ev.button == outline.running {
                send = Some(EditorCommand::ToggleRunningTree);
            } else if let Some(i) = outline.menu.picked(ev.button) {
                send = outline.menu_items.get(i).cloned().flatten();
                outline.close_menu(ctx);
            } else if let Some(row) = outline.row_of(ev.button).copied() {
                if row.fold == Some(ev.button) {
                    outline.toggle_fold(ctx, row.entry);
                } else if row.eye == Some(ev.button) {
                    send = Some(EditorCommand::Outline(OutlineCommand::ToggleVisible(
                        row.node,
                    )));
                } else if row.pause == Some(ev.button) {
                    send = Some(EditorCommand::Outline(OutlineCommand::TogglePaused(
                        row.node,
                    )));
                } else if row.lock == Some(ev.button) {
                    send = Some(EditorCommand::Outline(OutlineCommand::ToggleLock(row.node)));
                } else if outline.drag.is_none_or(|d| !d.active) {
                    ctx.emit(NodeSelected {
                        sender: me,
                        node: row.node,
                    });
                }
            } else if let Some(&(_, node)) = outline.rows.iter().find(|(b, _)| *b == ev.button) {
                // A running node (D4).
                if outline.live && !node.is_null() {
                    super::live_view::ask(ctx, super::live_view::LiveAsk::Select(node));
                }
            }
            store(ctx, me, outline);
            if let Some(command) = send {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.slide(ctx.tree(), dt);
        self.frame(ctx);
        self.cull(ctx.tree());
        let me = ctx.current_id();
        for command in self.project.frame(ctx) {
            ctx.emit(CommandRequested {
                sender: me,
                command,
            });
        }
        self.project.materialize(ctx);
    }
}

// --- The editor's side ------------------------------------------------

impl EditorApp {
    /// Do what the Scene tab asked (v0.4 D7.5).
    pub fn outline_command(&mut self, command: OutlineCommand) {
        match command {
            OutlineCommand::ToggleVisible(id) => {
                let Some(on) = self
                    .doc
                    .tree()
                    .get(id)
                    .and_then(|n| n.get_property("visible")?.as_bool())
                else {
                    self.status = "This node has no visible".into();
                    return;
                };
                let r = self
                    .doc
                    .set_property(id, "visible", &ember_core::Variant::Bool(!on));
                let name = self.node_path(id);
                let what = if on { "Hid" } else { "Showed" };
                self.report(&format!("{what} {name} (Ctrl+Z to undo)"), r);
                self.inspector_stale = true;
            }
            OutlineCommand::TogglePaused(id) => {
                use ember_scene::ProcessMode;
                let paused = self.doc.tree().process_mode(id) == ProcessMode::Disabled;
                let mode = if paused {
                    ProcessMode::Inherit
                } else {
                    ProcessMode::Disabled
                };
                let r = self.doc.set_process_mode(id, mode);
                let name = self.node_path(id);
                let what = if paused {
                    format!("{name} runs again (Ctrl+Z to undo)")
                } else {
                    format!("Paused {name}: it stays still, in the game too (Ctrl+Z to undo)")
                };
                self.report(&what, r);
                self.inspector_stale = true;
            }
            OutlineCommand::ToggleLock(id) => {
                let on = self.toggle_lock(id);
                let name = self.node_path(id);
                self.status = if on {
                    format!("Locked {name}: the scene view will not pick or drag it")
                } else {
                    format!("Unlocked {name}")
                };
            }
            OutlineCommand::Move {
                node,
                parent,
                index,
            } => {
                let r = self.doc.reparent(node, parent, index);
                self.report("Moved (Ctrl+Z to undo)", r);
                self.outline_stale = true;
            }
        }
    }

    /// The tree's keys, while it has them (the last click was on its
    /// rows and nothing takes typing): ⌥↑ / ⌥↓ (Alt) move the selection
    /// up and down, Tab / ⇧Tab into the node above and out of its
    /// parent, ↑ / ↓ select the row above or below, ← / → fold and
    /// unfold, Enter renames, Backspace deletes. The keys used are kept
    /// from the panels' focus. `true` while the tree has the keys (the
    /// arrows do not nudge the selection then).
    pub(super) fn tree_keys(
        &mut self,
        input: &ember_input::Input,
        tree: &mut NodeTree,
        outline: NodeId,
        ui_root: NodeId,
    ) -> bool {
        let Some((on, shown)) = node_mut::<Outline>(tree, outline).map(|o| {
            let shown: Vec<NodeId> = o.tree_rows.iter().map(|r| r.node).collect();
            (o.keys && !o.live, shown)
        }) else {
            return false;
        };
        let focused = node_mut::<UiRoot>(tree, ui_root).and_then(|r| r.focused());
        let typing = focused.is_some_and(|f| {
            tree.get(f)
                .is_some_and(|n| n.as_any().is::<TextInput>() || n.as_any().is::<TextEdit>())
        });
        if !on || typing {
            return false;
        }
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let alt = down(&[Key::LeftAlt, Key::RightAlt]);
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let pressed = |k| input.is_key_pressed(k);
        let mut held = Vec::new();
        let mut take = |k: Key| {
            let p = pressed(k);
            if p {
                held.push(k);
            }
            p
        };
        let (up, dn, tab, left, right, enter) = (
            take(Key::Up),
            take(Key::Down),
            take(Key::Tab),
            take(Key::Left),
            take(Key::Right),
            take(Key::Enter),
        );
        if alt && up {
            self.shift_selected(Shift::Up);
        } else if alt && dn {
            self.shift_selected(Shift::Down);
        } else if up || dn {
            let at = self
                .selected
                .and_then(|s| shown.iter().position(|&n| n == s));
            let next = match (at, up) {
                (Some(i), true) => i.checked_sub(1),
                (Some(i), false) => (i + 1 < shown.len()).then_some(i + 1),
                (None, _) => (!shown.is_empty()).then_some(0),
            };
            if let Some(i) = next {
                self.select(Some(shown[i]));
            }
        }
        if tab {
            self.shift_selected(if shift { Shift::Out } else { Shift::In });
        }
        if (left || right)
            && let Some(id) = self.selected
            && let Some(o) = node_mut::<Outline>(tree, outline)
        {
            o.fold_request = Some((id, left));
        }
        if enter {
            self.pending
                .push(super::Request::Command(EditorCommand::FocusRename));
        }
        if pressed(Key::Backspace) {
            self.delete_selected();
        }
        if !held.is_empty()
            && let Some(r) = node_mut::<UiRoot>(tree, ui_root)
        {
            r.hold_keys(&held);
        }
        true
    }

    /// The scene file the locks are kept for.
    fn lock_scene(&self) -> String {
        self.doc
            .path()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    }

    /// The node is locked in the scene view (editor-only).
    pub fn is_edit_locked(&self, id: NodeId) -> bool {
        let scene = self.lock_scene();
        self.locks.is_locked(&scene, &self.node_path(id))
    }

    /// Lock or unlock `id` in the scene view, kept in the editor's
    /// data (never in the scene). `true` when it is locked now.
    pub fn toggle_lock(&mut self, id: NodeId) -> bool {
        let scene = self.lock_scene();
        let path = self.node_path(id);
        let on = self.locks.toggle(&scene, &path);
        if let Some(store) = &self.storage {
            self.locks.save(store);
        }
        on
    }

    /// The selection without the nodes locked in the scene view: what a
    /// drag there moves.
    pub fn unlocked_selection(&self) -> Vec<NodeId> {
        let locked = self.locked_nodes();
        self.selection()
            .into_iter()
            .filter(|id| !locked.contains(id))
            .collect()
    }

    /// The nodes of the open scene locked in the scene view.
    pub fn locked_nodes(&self) -> HashSet<NodeId> {
        let scene = self.lock_scene();
        self.locks
            .paths(&scene)
            .filter_map(|p| {
                if p == "." {
                    Some(self.doc.root())
                } else {
                    self.doc.find(p)
                }
            })
            .collect()
    }
}
