//! The three docks around the scene view (v0.4 D7.3): their sizes,
//! which are shown and on which tab, and the controls at their edges.
//!
//! ```text
//! ┌──────────── toolbar ─────────────────── [▌][▂][▐] ┐  dock buttons
//! │ left dock  ┃ scene view                 ┃ right   │
//! │ Scene      ┃                            ┃ dock    │  ┃ splitters
//! │ Project    ┃                            ┃ Insp.   │
//! │            ┣━━━━━━━━━━━━━━━━━━━━━━━━━━━━┫ Signals │
//! │            ┃ bottom dock: Output │ Console │ Shell │ Profiler
//! └──────────────────── status bar ───────────────────┘
//! ```
//!
//! - **Resize:** each shown dock has a [`Splitter`] on its inner edge
//!   (the bottom dock on its top edge); a double click puts the default
//!   size back.
//! - **Hide and show:** the toolbar's dock buttons, View menu items and
//!   shortcuts (Cmd+B left, Opt+Cmd+B right, Cmd+J bottom, Shift+Cmd+F
//!   the scene alone; Ctrl for Cmd off macOS). A hidden side dock leaves
//!   a [`RAIL_W`] rail of its tabs' icons, a hidden bottom dock a
//!   [`STRIP_H`] strip of its tabs' names: a click shows the dock on
//!   that tab.
//! - **Saved per user** ([`DockLayout`]), in the editor's own
//!   `settings.json` (`crate::prefs`), never in the game.

use super::style::{self, space};
use super::{CommandRequested, EditorCommand, EditorLayout, add, node_mut, pin_panel, set_visible};
use crate::icons::{Icon, IconSheet};
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;
use serde_json::{Map, Value};

/// A hidden side dock's rail, and a hidden bottom dock's strip.
pub const RAIL_W: f32 = 44.0;
pub const STRIP_H: f32 = 28.0;
/// The left dock: default, smallest and largest width.
pub const LEFT_W: f32 = 250.0;
pub const LEFT_MIN: f32 = 180.0;
pub const LEFT_MAX: f32 = 560.0;
/// The right dock.
pub const RIGHT_W: f32 = 300.0;
pub const RIGHT_MIN: f32 = 220.0;
pub const RIGHT_MAX: f32 = 640.0;
/// The bottom dock's height.
pub const BOTTOM_H: f32 = 240.0;
pub const BOTTOM_MIN: f32 = 110.0;
pub const BOTTOM_MAX: f32 = 900.0;

/// The left dock's tabs, as saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftTab {
    #[default]
    Scene,
    Project,
}

/// The right dock's tabs, as saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightTab {
    #[default]
    Inspector,
    Signals,
}

/// The bottom dock's tabs, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomTab {
    #[default]
    Output,
    Console,
    Shell,
    Profiler,
}

impl LeftTab {
    pub const ALL: [Self; 2] = [Self::Scene, Self::Project];
    pub fn name(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Project => "project",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Scene => "Scene",
            Self::Project => "Project",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Self::Scene => Icon::SceneTree,
            Self::Project => Icon::FolderOpen,
        }
    }
}

impl RightTab {
    pub const ALL: [Self; 2] = [Self::Inspector, Self::Signals];
    pub fn name(self) -> &'static str {
        match self {
            Self::Inspector => "inspector",
            Self::Signals => "signals",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Inspector => "Inspector",
            Self::Signals => "Signals",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Self::Inspector => Icon::Inspector,
            Self::Signals => Icon::Signals,
        }
    }
}

impl BottomTab {
    pub const ALL: [Self; 4] = [Self::Output, Self::Console, Self::Shell, Self::Profiler];
    pub fn name(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Console => "console",
            Self::Shell => "shell",
            Self::Profiler => "profiler",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Output => "Output",
            Self::Console => "Console",
            Self::Shell => "Shell",
            Self::Profiler => "Profiler",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Self::Output => Icon::Output,
            Self::Console => Icon::Console,
            Self::Shell => Icon::Shell,
            Self::Profiler => Icon::Profiler,
        }
    }
}

/// One of the three docks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    Left,
    Right,
    Bottom,
}

/// A dock and one of its tabs: where a rail or strip click goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPlace {
    Left(LeftTab),
    Right(RightTab),
    Bottom(BottomTab),
}

/// How the user arranged the docks: saved per user under `"layout"`
/// in the editor's `settings.json`, never in the game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockLayout {
    pub left_w: f32,
    pub right_w: f32,
    pub bottom_h: f32,
    pub left_shown: bool,
    pub right_shown: bool,
    pub bottom_shown: bool,
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub bottom_tab: BottomTab,
    /// Shift+Cmd+F hid the docks: which were shown, for the next press
    /// to bring back. Not saved.
    pub scene_only: Option<[bool; 3]>,
}

impl Default for DockLayout {
    /// Both side docks shown, the bottom dock folded to its strip.
    fn default() -> Self {
        Self {
            left_w: LEFT_W,
            right_w: RIGHT_W,
            bottom_h: BOTTOM_H,
            left_shown: true,
            right_shown: true,
            bottom_shown: false,
            left_tab: LeftTab::Scene,
            right_tab: RightTab::Inspector,
            bottom_tab: BottomTab::Output,
            scene_only: None,
        }
    }
}

/// `v` as a size between `min` and `max`, or `fallback` when it is not
/// a finite number.
fn size(v: Option<&Value>, fallback: f32, min: f32, max: f32) -> f32 {
    v.and_then(Value::as_f64)
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
        .map_or(fallback, |n| n.clamp(min, max))
}

fn named<T: Copy>(v: Option<&Value>, all: &[T], name: fn(T) -> &'static str, fallback: T) -> T {
    v.and_then(Value::as_str)
        .and_then(|s| all.iter().copied().find(|t| name(*t) == s))
        .unwrap_or(fallback)
}

impl DockLayout {
    /// Read leniently from `json` (the `"layout"` object): a missing or
    /// bad value takes its default, sizes are clamped to their limits.
    pub fn from_json(json: &Value) -> Self {
        let d = Self::default();
        let get = |k: &str| json.get(k);
        let flag = |k: &str, fallback: bool| get(k).and_then(Value::as_bool).unwrap_or(fallback);
        Self {
            left_w: size(get("left_width"), d.left_w, LEFT_MIN, LEFT_MAX),
            right_w: size(get("right_width"), d.right_w, RIGHT_MIN, RIGHT_MAX),
            bottom_h: size(get("bottom_height"), d.bottom_h, BOTTOM_MIN, BOTTOM_MAX),
            left_shown: flag("left_shown", d.left_shown),
            right_shown: flag("right_shown", d.right_shown),
            bottom_shown: flag("bottom_shown", d.bottom_shown),
            left_tab: named(get("left_tab"), &LeftTab::ALL, LeftTab::name, d.left_tab),
            right_tab: named(
                get("right_tab"),
                &RightTab::ALL,
                RightTab::name,
                d.right_tab,
            ),
            bottom_tab: named(
                get("bottom_tab"),
                &BottomTab::ALL,
                BottomTab::name,
                d.bottom_tab,
            ),
            scene_only: None,
        }
    }

    /// As the `"layout"` object. While the scene is shown alone, the
    /// docks it hid are saved as shown.
    pub fn to_json(&self) -> Value {
        let shown =
            self.scene_only
                .unwrap_or([self.left_shown, self.right_shown, self.bottom_shown]);
        let mut m = Map::new();
        let round = |v: f32| Value::from((v.round() as i64).max(0));
        m.insert("left_width".into(), round(self.left_w));
        m.insert("right_width".into(), round(self.right_w));
        m.insert("bottom_height".into(), round(self.bottom_h));
        m.insert("left_shown".into(), shown[0].into());
        m.insert("right_shown".into(), shown[1].into());
        m.insert("bottom_shown".into(), shown[2].into());
        m.insert("left_tab".into(), self.left_tab.name().into());
        m.insert("right_tab".into(), self.right_tab.name().into());
        m.insert("bottom_tab".into(), self.bottom_tab.name().into());
        Value::Object(m)
    }

    pub fn shown(&self, side: DockSide) -> bool {
        match side {
            DockSide::Left => self.left_shown,
            DockSide::Right => self.right_shown,
            DockSide::Bottom => self.bottom_shown,
        }
    }

    pub fn set_shown(&mut self, side: DockSide, on: bool) {
        self.scene_only = None;
        match side {
            DockSide::Left => self.left_shown = on,
            DockSide::Right => self.right_shown = on,
            DockSide::Bottom => self.bottom_shown = on,
        }
    }

    /// Show or hide one dock (Cmd+B, Opt+Cmd+B, Cmd+J).
    pub fn toggle(&mut self, side: DockSide) {
        let on = !self.shown(side);
        self.set_shown(side, on);
    }

    /// Shift+Cmd+F: hide every dock; again, bring back those it hid.
    /// With every dock already hidden, it shows them all.
    pub fn toggle_scene_only(&mut self) {
        match self.scene_only.take() {
            Some([l, r, b]) => {
                (self.left_shown, self.right_shown, self.bottom_shown) = (l, r, b);
            }
            None => {
                let was = [self.left_shown, self.right_shown, self.bottom_shown];
                if was == [false; 3] {
                    (self.left_shown, self.right_shown) = (true, true);
                    return;
                }
                (self.left_shown, self.right_shown, self.bottom_shown) = (false, false, false);
                self.scene_only = Some(was);
            }
        }
    }

    /// Show the dock of `place` on its tab.
    pub fn open(&mut self, place: DockPlace) {
        match place {
            DockPlace::Left(t) => {
                self.left_tab = t;
                self.set_shown(DockSide::Left, true);
            }
            DockPlace::Right(t) => {
                self.right_tab = t;
                self.set_shown(DockSide::Right, true);
            }
            DockPlace::Bottom(t) => {
                self.bottom_tab = t;
                self.set_shown(DockSide::Bottom, true);
            }
        }
    }

    /// The size a dock asks for (its width, or the bottom's height),
    /// clamped to its limits.
    pub fn set_size(&mut self, side: DockSide, v: f32) {
        if !v.is_finite() {
            return;
        }
        match side {
            DockSide::Left => self.left_w = v.clamp(LEFT_MIN, LEFT_MAX),
            DockSide::Right => self.right_w = v.clamp(RIGHT_MIN, RIGHT_MAX),
            DockSide::Bottom => self.bottom_h = v.clamp(BOTTOM_MIN, BOTTOM_MAX),
        }
    }

    /// The bottom dock shows `tab`.
    pub fn bottom_on(&self, tab: BottomTab) -> bool {
        self.bottom_shown && self.bottom_tab == tab
    }

    /// What is saved: the same file content means nothing to write.
    pub fn saved(&self) -> Value {
        self.to_json()
    }
}

/// The controls at the docks' edges: the three splitters, the rails of
/// the hidden side docks and the strip of the hidden bottom dock.
#[derive(Node, Clone, Debug)]
#[class_name = "EditorDocks"]
pub struct Docks {
    pub name: String,
    pub left_split: NodeId,
    pub right_split: NodeId,
    pub bottom_split: NodeId,
    pub left_rail: NodeId,
    pub right_rail: NodeId,
    pub bottom_strip: NodeId,
    /// Each rail or strip button and the dock tab it opens.
    pub buttons: Vec<(NodeId, DockPlace)>,
    /// The icon sheet, once loaded.
    pub icons: Option<IconSheet>,
}

fn rail_button(title: &str) -> Button {
    Button::new(title)
        .flat()
        .with_align(Alignment::Center)
        .with_padding(Vec2::splat(space::XS))
        .with_min_size(Vec2::new(RAIL_W - 2.0 * space::XS, RAIL_W - space::MD))
}

impl Docks {
    /// The rails and the strip, then the splitters (on top of the docks'
    /// edges), under `ui_root`.
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let p = style::palette();
        let rail = |tree: &mut NodeTree| {
            add(
                tree,
                ui_root,
                Panel::new()
                    .with_background(p.dock)
                    .with_border(1.0, Some(p.line)),
            )
        };
        let mut buttons = Vec::new();
        let left_rail = rail(tree);
        let column = add(
            tree,
            left_rail,
            VBox::new()
                .with_spacing(space::XXS)
                .with_padding(space::xy(space::XS, space::SM))
                .with_anchors(Anchors::FULL_RECT),
        );
        for t in LeftTab::ALL {
            let b = rail_button(&t.title()[..1]).with_tooltip(format!("Show {}", t.title()));
            buttons.push((add(tree, column, b), DockPlace::Left(t)));
        }
        let right_rail = rail(tree);
        let column = add(
            tree,
            right_rail,
            VBox::new()
                .with_spacing(space::XXS)
                .with_padding(space::xy(space::XS, space::SM))
                .with_anchors(Anchors::FULL_RECT),
        );
        for t in RightTab::ALL {
            let b = rail_button(&t.title()[..1]).with_tooltip(format!("Show {}", t.title()));
            buttons.push((add(tree, column, b), DockPlace::Right(t)));
        }
        let bottom_strip = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(p.chrome)
                .with_border(1.0, Some(p.line)),
        );
        let row = add(
            tree,
            bottom_strip,
            HBox::new()
                .with_spacing(space::XXS)
                .with_padding(space::xy(space::XS, space::XXS))
                .with_anchors(Anchors::FULL_RECT),
        );
        for t in BottomTab::ALL {
            let b = Button::new(t.title())
                .flat()
                .with_size(style::theme().font_size_small + 1.0)
                .with_padding(Vec2::new(space::SM, space::XXS))
                .with_min_size(Vec2::new(0.0, STRIP_H - 2.0 * space::XXS))
                .with_tooltip(format!("Open {}", t.title()));
            buttons.push((add(tree, row, b), DockPlace::Bottom(t)));
        }
        let d = layout.docks;
        let split = |tree: &mut NodeTree, edge, v, default, min, max| {
            add(
                tree,
                ui_root,
                Splitter::new(edge, v, default, min, max).with_line(p.line),
            )
        };
        let left_split = split(
            tree,
            SplitterEdge::Right,
            d.left_w,
            LEFT_W,
            LEFT_MIN,
            LEFT_MAX,
        );
        let right_split = split(
            tree,
            SplitterEdge::Left,
            d.right_w,
            RIGHT_W,
            RIGHT_MIN,
            RIGHT_MAX,
        );
        let bottom_split = split(
            tree,
            SplitterEdge::Top,
            d.bottom_h,
            BOTTOM_H,
            BOTTOM_MIN,
            BOTTOM_MAX,
        );
        let docks = Self {
            name: "Docks".into(),
            left_split,
            right_split,
            bottom_split,
            left_rail,
            right_rail,
            bottom_strip,
            buttons,
            icons: None,
        };
        docks.place(tree, layout);
        docks
    }

    /// Rails and strip icons from `sheet`.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        for (id, place) in &self.buttons {
            let icon = match place {
                DockPlace::Left(t) => t.icon(),
                DockPlace::Right(t) => t.icon(),
                DockPlace::Bottom(_) => continue,
            };
            if let Some(b) = node_mut::<Button>(tree, *id) {
                b.set_icon(Some(ButtonIcon {
                    size: 20.0,
                    only: true,
                    ..ButtonIcon::new(sheet.image(icon))
                }));
            }
        }
    }

    /// Fit the rails, the strip and the splitters to `layout`: each shows
    /// only while its dock is hidden (a rail, the strip) or shown (a
    /// splitter).
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let d = layout.docks;
        let w = layout.window;
        pin_panel(tree, self.left_rail, layout.left_rail(), w);
        pin_panel(tree, self.right_rail, layout.right_rail(), w);
        pin_panel(tree, self.bottom_strip, layout.bottom_strip(), w);
        set_visible(tree, self.left_rail, !d.left_shown);
        set_visible(tree, self.right_rail, !d.right_shown);
        set_visible(tree, self.bottom_strip, !d.bottom_shown);
        let limits = layout.splitter_limits();
        for (id, rect, shown, size, (min, max)) in [
            (
                self.left_split,
                layout.left_splitter(),
                d.left_shown,
                layout.outline_w(),
                limits[0],
            ),
            (
                self.right_split,
                layout.right_splitter(),
                d.right_shown,
                layout.inspector_w(),
                limits[1],
            ),
            (
                self.bottom_split,
                layout.bottom_splitter(),
                d.bottom_shown,
                layout.bottom_dock().h,
                limits[2],
            ),
        ] {
            if let Some(s) = node_mut::<Splitter>(tree, id) {
                s.base_mut().visible = shown && rect.w > 0.0 && rect.h > 0.0;
                s.base_mut().offset = Vec2::new(rect.x, rect.y);
                s.base_mut().min_size = Vec2::new(rect.w, rect.h);
                s.set_limits(min, max);
                s.set_size(size);
            }
        }
    }

    /// Light the strip's and rails' buttons of the tabs in front; the
    /// strip's Output carries the count of unseen errors.
    pub fn sync(&self, tree: &mut NodeTree, d: &DockLayout, errors: usize) {
        for (id, place) in &self.buttons {
            let on = match place {
                DockPlace::Left(t) => *t == d.left_tab,
                DockPlace::Right(t) => *t == d.right_tab,
                DockPlace::Bottom(t) => *t == d.bottom_tab,
            };
            if let Some(b) = node_mut::<Button>(tree, *id) {
                b.set_selected(on);
                if *place == DockPlace::Bottom(BottomTab::Output) {
                    set_badge(b, errors);
                }
            }
        }
    }

    /// The splitter dragged, as a dock.
    pub fn side_of(&self, splitter: NodeId) -> Option<DockSide> {
        [
            (self.left_split, DockSide::Left),
            (self.right_split, DockSide::Right),
            (self.bottom_split, DockSide::Bottom),
        ]
        .into_iter()
        .find(|(id, _)| *id == splitter)
        .map(|(_, s)| s)
    }

    /// A splitter is being dragged.
    pub fn dragging(&self, tree: &NodeTree) -> bool {
        [self.left_split, self.right_split, self.bottom_split]
            .iter()
            .any(|&id| {
                tree.get(id)
                    .and_then(|n| n.as_any().downcast_ref::<Splitter>())
                    .is_some_and(Splitter::is_dragging)
            })
    }

    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        self.buttons
            .iter()
            .find(|(b, _)| *b == button)
            .map(|(_, place)| EditorCommand::OpenDock(*place))
    }
}

/// The unseen errors' count on an Output tab: a red pill, or nothing.
pub(crate) fn set_badge(b: &mut Button, errors: usize) {
    let hint = if errors == 0 {
        String::new()
    } else if errors > 99 {
        "99+".into()
    } else {
        errors.to_string()
    };
    if b.hint != hint {
        b.set_hint(hint);
    }
    b.hint_badge = (errors > 0).then(|| style::palette().error);
}

/// A rect never negative.
pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w.max(0.0), h.max(0.0))
}

/// `wants` shrunk to fit `room`: as they are when they fit, else by one
/// ratio down to their `mins`, then the minimums by one ratio.
pub fn fit_widths(wants: &[f32], mins: &[f32], room: f32) -> Vec<f32> {
    let room = room.max(0.0);
    let total: f32 = wants.iter().sum();
    if total <= room {
        return wants.to_vec();
    }
    let mins: Vec<f32> = wants.iter().zip(mins).map(|(w, m)| w.min(*m)).collect();
    let min_total: f32 = mins.iter().sum();
    if min_total >= room {
        let k = if min_total > 0.0 {
            room / min_total
        } else {
            0.0
        };
        return mins.iter().map(|m| m * k).collect();
    }
    // Shrink by one ratio; a dock that reaches its minimum stays there
    // and the others share what is left.
    let mut fixed = vec![false; wants.len()];
    loop {
        let free_room = room
            - mins
                .iter()
                .zip(&fixed)
                .filter(|(_, f)| **f)
                .map(|(m, _)| m)
                .sum::<f32>();
        let free_want: f32 = wants
            .iter()
            .zip(&fixed)
            .filter(|(_, f)| !**f)
            .map(|(w, _)| w)
            .sum();
        let k = if free_want > 0.0 {
            free_room / free_want
        } else {
            0.0
        };
        let mut changed = false;
        for i in 0..wants.len() {
            if !fixed[i] && wants[i] * k < mins[i] {
                fixed[i] = true;
                changed = true;
            }
        }
        if !changed {
            return (0..wants.len())
                .map(|i| if fixed[i] { mins[i] } else { wants[i] * k })
                .collect();
        }
    }
}

impl ember_scene::Node for Docks {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<Docks>(me)
                .and_then(|d| d.on_click(ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<SplitterMoved>(me, |ctx, ev| {
            let me = ctx.current_id();
            let side = ctx
                .tree()
                .get_as::<Docks>(me)
                .and_then(|d| d.side_of(ev.splitter));
            if let Some(side) = side {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::ResizeDock(side, ev.size),
                });
            }
        });
    }
}

impl super::EditorApp {
    /// How the docks are arranged now.
    pub fn docks(&self) -> &DockLayout {
        &self.layout.docks
    }

    /// The Output tab is on screen.
    pub fn output_shown(&self) -> bool {
        self.layout.docks.bottom_on(BottomTab::Output)
    }

    /// Errors in the Output panel not seen yet: the count on its tab.
    pub fn unseen_errors(&self) -> usize {
        let errors = self
            .output
            .iter()
            .filter(|l| matches!(l, crate::play::OutputLine::Error(_)))
            .count();
        errors.saturating_sub(self.output_errors_seen)
    }

    /// The editor's settings folder: the store's, when one is set (a
    /// test's temporary folder, or the editor's config folder).
    pub(super) fn prefs_dir(&self) -> Option<std::path::PathBuf> {
        self.storage.as_ref().map(|s| s.dir().to_path_buf())
    }

    /// Read the docks' arrangement from the settings in the store's
    /// folder (defaults when there is none).
    pub(super) fn load_layout(&mut self) {
        let Some(dir) = self.prefs_dir() else { return };
        let settings = crate::prefs::EditorSettings::load(&dir);
        // Editor Settings › Remember the layout off: the default docks.
        let docks = if settings.remember_layout() {
            settings.layout()
        } else {
            DockLayout::default()
        };
        self.layout = self.layout.with_docks(docks);
        self.layout_saved = Some(docks.saved());
    }

    /// Write the arrangement when it changed and no splitter is held.
    pub(super) fn save_layout(&mut self, dragging: bool) {
        let now = self.layout.docks.saved();
        if dragging || self.layout_saved.as_ref() == Some(&now) {
            return;
        }
        let Some(dir) = self.prefs_dir() else {
            self.layout_saved = Some(now);
            return;
        };
        if !crate::prefs::EditorSettings::load(&dir).remember_layout() {
            self.layout_saved = Some(now);
            return;
        }
        match crate::prefs::save_layout(&dir, &self.layout.docks) {
            Ok(()) => self.layout_saved = Some(now),
            Err(e) => {
                self.status = format!("Cannot save the layout: {e}");
                // Not again every frame.
                self.layout_saved = Some(now);
            }
        }
    }

    /// Show a dock on a tab, with what that tab needs: the console's
    /// line takes the keys, a shell starts if none runs.
    pub(super) fn open_dock(&mut self, place: DockPlace, ctx: &mut NodeContext) {
        self.layout.docks.open(place);
        match place {
            DockPlace::Left(t) => self.show_dock(ctx, t.into()),
            DockPlace::Right(t) => self.show_right(ctx, t),
            DockPlace::Bottom(BottomTab::Console) => self.focus_console(ctx, true),
            DockPlace::Bottom(BottomTab::Shell) => {
                if self.shells.is_empty() {
                    self.open_shell();
                }
                self.focus_shell(ctx);
            }
            DockPlace::Bottom(_) => {}
        }
        self.sync_profiling();
    }

    /// Show the right dock's page for `tab`.
    pub(super) fn show_right(&mut self, ctx: &mut NodeContext, tab: RightTab) {
        self.layout.docks.right_tab = tab;
        if let Some(p) = self.panels {
            let page = tab.into();
            with_panel_mut::<super::Inspector>(ctx, p.inspector, |i, tree| i.show_page(tree, page));
        }
    }

    /// The dock commands: show, hide, resize, the scene alone, reset.
    pub(super) fn dock_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        match command {
            C::ToggleDock(side) => {
                self.layout.docks.toggle(side);
                if side == DockSide::Bottom && self.layout.docks.bottom_shown {
                    let tab = self.layout.docks.bottom_tab;
                    self.open_dock(DockPlace::Bottom(tab), ctx);
                }
            }
            C::OpenDock(place) => self.open_dock(place, ctx),
            C::ResizeDock(side, size) => self.layout.docks.set_size(side, size),
            C::SceneOnly => self.layout.docks.toggle_scene_only(),
            C::ResetLayout => {
                let tabs = self.layout.docks;
                self.layout.docks = DockLayout {
                    left_tab: tabs.left_tab,
                    right_tab: tabs.right_tab,
                    bottom_tab: tabs.bottom_tab,
                    ..DockLayout::default()
                };
                self.status = "The docks are back as they were at first".into();
            }
            C::ToggleOutput if self.output_shown() => {
                self.layout.docks.set_shown(DockSide::Bottom, false);
            }
            C::ToggleOutput => self.open_dock(DockPlace::Bottom(BottomTab::Output), ctx),
            C::ToggleProfiler if self.profiler_shown() => {
                self.layout.docks.set_shown(DockSide::Bottom, false);
            }
            C::ToggleProfiler => self.open_dock(DockPlace::Bottom(BottomTab::Profiler), ctx),
            _ => {}
        }
        self.sync_profiling();
    }

    /// The dock shortcuts in this frame's keys: Cmd+B (left), Opt+Cmd+B
    /// (right), Cmd+J (bottom), Shift+Cmd+F (the scene alone); Ctrl for
    /// Cmd off macOS. Heard while playing too; not while the shell has
    /// the keys.
    pub(super) fn dock_keys(
        &self,
        input: &ember_input::Input,
        shelling: bool,
    ) -> Vec<EditorCommand> {
        use ember_input::Key;
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let command = down(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        if !command || shelling {
            return Vec::new();
        }
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let alt = down(&[Key::LeftAlt, Key::RightAlt]);
        let mut out = Vec::new();
        if input.is_key_pressed(Key::B) && !shift {
            out.push(EditorCommand::ToggleDock(if alt {
                DockSide::Right
            } else {
                DockSide::Left
            }));
        }
        if input.is_key_pressed(Key::J) && !shift && !alt {
            out.push(EditorCommand::ToggleDock(DockSide::Bottom));
        }
        if input.is_key_pressed(Key::F) && shift && !alt {
            out.push(EditorCommand::SceneOnly);
        }
        out
    }

    /// Put every panel where `self.layout` says, when it moved since the
    /// last time (the window, the palette or the docks).
    pub(super) fn place_all(&mut self, tree: &mut NodeTree, panels: super::Panels) {
        let geometry = self.layout.geometry();
        if self.placed == Some(geometry) {
            return;
        }
        self.placed = Some(geometry);
        let layout = self.layout;
        use super::*;
        if let Some(mut o) = node_mut::<Outline>(tree, panels.outline).cloned() {
            o.place(tree, &layout);
            if let Some(slot) = node_mut::<Outline>(tree, panels.outline) {
                *slot = o;
            }
        }
        if let Some(i) = node_mut::<Inspector>(tree, panels.inspector).cloned() {
            i.place(tree, &layout);
            if let Some(slot) = node_mut::<Inspector>(tree, panels.inspector) {
                slot.layout = layout;
            }
        }
        if let Some(l) = self
            .live
            .panel
            .and_then(|id| node_mut::<LiveInspector>(tree, id).cloned())
        {
            l.place(tree, &layout);
        }
        macro_rules! re_place {
            ($($t:ty => $id:expr),* $(,)?) => {$(
                if let Some(p) = node_mut::<$t>(tree, $id).cloned() {
                    p.place(tree, &layout);
                }
            )*};
        }
        re_place!(
            Toolbar => panels.toolbar,
            MenuBar => panels.menu,
            Palette => panels.palette,
            ScriptPanel => panels.script,
            SettingsPanel => panels.settings,
            UnsavedAlert => panels.alert,
            EditorSettingsPanel => panels.editor_settings,
            AddNodeDialog => panels.add_node,
            OutputPanel => panels.output,
            ShellPanel => panels.shell,
            ConsolePanel => panels.console,
            ProfilerPanel => panels.profiler,
            SpritePanel => panels.sprites,
            TilePanel => panels.tiles,
            Docks => panels.docks,
        );
        if let Some(c) = node_mut::<ConsolePanel>(tree, panels.console) {
            c.cols = console_view::columns(&layout);
        }
    }

    /// Each frame: follow the tabs the docks' own strips picked, show
    /// and hide the docks' panels, light the toolbar's dock buttons and
    /// the rails, and save the arrangement once it settles.
    pub(super) fn sync_docks(&mut self, ctx: &mut NodeContext) {
        use super::*;
        let Some(p) = self.panels else { return };
        let tree = ctx.tree();
        if let Some(tab) = node_mut::<Outline>(tree, p.outline).map(|o| o.tab) {
            self.layout.docks.left_tab = tab.into();
        }
        if let Some(page) = node_mut::<Inspector>(tree, p.inspector).map(|i| i.page) {
            self.layout.docks.right_tab = page.into();
        }
        self.place_all(tree, p);
        let d = self.layout.docks;
        let live = self.live.is_on();
        if let Some(o) = node_mut::<Outline>(tree, p.outline).map(|o| o.panel) {
            set_visible(tree, o, d.left_shown);
        }
        if let Some(i) = node_mut::<Inspector>(tree, p.inspector).map(|i| i.panel) {
            set_visible(tree, i, d.right_shown && !live);
        }
        if let Some(l) = self
            .live
            .panel
            .and_then(|id| node_mut::<LiveInspector>(tree, id).map(|l| l.panel))
        {
            set_visible(tree, l, d.right_shown && live);
        }
        if let Some(t) = node_mut::<Toolbar>(tree, p.toolbar).cloned() {
            t.sync_docks(tree, &d);
        }
        let dragging = node_mut::<Docks>(tree, p.docks)
            .cloned()
            .is_some_and(|docks| {
                docks.sync(tree, &d, self.unseen_errors_after(d));
                docks.dragging(tree)
            });
        self.save_layout(dragging);
    }

    /// The unseen errors once this frame's Output shows (none while it
    /// is on screen); marks them seen then.
    fn unseen_errors_after(&mut self, d: DockLayout) -> usize {
        if d.bottom_on(BottomTab::Output) {
            self.output_errors_seen = self
                .output
                .iter()
                .filter(|l| matches!(l, crate::play::OutputLine::Error(_)))
                .count();
        }
        self.output_errors_seen = self.output_errors_seen.min(
            self.output
                .iter()
                .filter(|l| matches!(l, crate::play::OutputLine::Error(_)))
                .count(),
        );
        self.unseen_errors()
    }
}

/// Run `f` on a copy of the panel node `id`, then put it back.
fn with_panel_mut<P: Clone + 'static>(
    ctx: &mut NodeContext,
    id: NodeId,
    f: impl FnOnce(&mut P, &mut NodeTree),
) {
    let tree = ctx.tree();
    if let Some(mut p) = node_mut::<P>(tree, id).cloned() {
        f(&mut p, tree);
        if let Some(slot) = node_mut::<P>(tree, id) {
            *slot = p;
        }
    }
}

impl From<super::DockTab> for LeftTab {
    fn from(t: super::DockTab) -> Self {
        match t {
            super::DockTab::Scene => Self::Scene,
            super::DockTab::Project => Self::Project,
        }
    }
}

impl From<LeftTab> for super::DockTab {
    fn from(t: LeftTab) -> Self {
        match t {
            LeftTab::Scene => Self::Scene,
            LeftTab::Project => Self::Project,
        }
    }
}

impl From<super::inspector::Page> for RightTab {
    fn from(p: super::inspector::Page) -> Self {
        match p {
            super::inspector::Page::Signals => Self::Signals,
            _ => Self::Inspector,
        }
    }
}

impl From<RightTab> for super::inspector::Page {
    fn from(t: RightTab) -> Self {
        match t {
            RightTab::Inspector => Self::Properties,
            RightTab::Signals => Self::Signals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_that_fit_are_kept() {
        assert_eq!(
            fit_widths(&[250.0, 300.0], &[180.0, 220.0], 600.0),
            [250.0, 300.0]
        );
    }

    #[test]
    fn widths_shrink_by_one_ratio_then_stop_at_their_minimums() {
        let w = fit_widths(&[250.0, 300.0], &[180.0, 220.0], 500.0);
        assert!((w[0] + w[1] - 500.0).abs() < 0.01);
        assert!((w[0] / w[1] - 250.0 / 300.0).abs() < 0.01, "{w:?}");
        // 250 × k < 180 first: the left stays at 180, the right takes the rest.
        let w = fit_widths(&[250.0, 600.0], &[180.0, 220.0], 500.0);
        assert_eq!(w[0], 180.0);
        assert!((w[1] - 320.0).abs() < 0.01);
        // Below both minimums: the minimums shrink together.
        let w = fit_widths(&[250.0, 300.0], &[180.0, 220.0], 200.0);
        assert!((w[0] + w[1] - 200.0).abs() < 0.01);
        assert!((w[0] / w[1] - 180.0 / 220.0).abs() < 0.01);
        assert_eq!(fit_widths(&[250.0], &[180.0], -5.0), [0.0]);
    }

    #[test]
    fn the_layout_reads_back_what_it_wrote() {
        let d = DockLayout {
            left_w: 320.0,
            right_w: 260.0,
            bottom_h: 300.0,
            left_shown: false,
            bottom_shown: true,
            left_tab: LeftTab::Project,
            right_tab: RightTab::Signals,
            bottom_tab: BottomTab::Profiler,
            ..DockLayout::default()
        };
        assert_eq!(DockLayout::from_json(&d.to_json()), d);
    }

    #[test]
    fn bad_values_fall_back_one_by_one() {
        let json: Value = serde_json::from_str(
            r#"{"left_width": "wide", "right_width": 99999, "bottom_height": -4,
                "left_shown": 3, "bottom_shown": true, "left_tab": "nope",
                "bottom_tab": "console", "future": 1}"#,
        )
        .unwrap();
        let d = DockLayout::from_json(&json);
        assert_eq!(d.left_w, LEFT_W);
        assert_eq!(d.right_w, RIGHT_MAX);
        assert_eq!(d.bottom_h, BOTTOM_MIN);
        assert!(d.left_shown && d.bottom_shown);
        assert_eq!(d.left_tab, LeftTab::Scene);
        assert_eq!(d.bottom_tab, BottomTab::Console);
        assert_eq!(DockLayout::from_json(&Value::Null), DockLayout::default());
    }

    #[test]
    fn scene_only_hides_all_and_brings_back_what_it_hid() {
        let mut d = DockLayout {
            bottom_shown: true,
            right_shown: false,
            ..DockLayout::default()
        };
        d.toggle_scene_only();
        assert!(!d.left_shown && !d.right_shown && !d.bottom_shown);
        assert_eq!(d.to_json()["left_shown"], true, "saved as it was");
        d.toggle_scene_only();
        assert!(d.left_shown && !d.right_shown && d.bottom_shown);
        // Showing one dock in between forgets what to bring back.
        d.toggle_scene_only();
        d.toggle(DockSide::Left);
        d.toggle_scene_only();
        assert!(!d.left_shown && !d.right_shown && !d.bottom_shown);
    }
}
