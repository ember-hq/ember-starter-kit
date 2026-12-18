//! The Profiler panel (D3, ADR-099): a tab of the bottom dock that
//! shows, while the game plays, where its frames' time goes.
//!
//! ```text
//!  [Output] [Console] [Shell] [Profiler]                          ⏸ │ ×
//!  (11.2 ms frame) (89 fps) (116 draws) (19 nodes) (15.3 ms peak)   Live
//!  ┌──────────────────────────────────────────────────────────────────┐
//!  │ 16.7 ms · 60 fps - - - - - - - - - - - - - - - - - - - - - ▂▃▂█▂▃ │
//!  └──────────────────────────────────────────────────────────────────┘
//!  PART       MS    SHARE                  SLOWEST SCRIPTS      MS  CALLS
//!  ● Scripts  3.10  ━━━━━━━              scripts/slow.luau   2.80     1
//!  ● Physics  0.40  ━                    scripts/player.luau 0.21     2
//!  …
//! ```
//!
//! While it is open the game is profiled (the tree's profiler, which
//! Luau's `perf` reads too); the numbers change four times a second so
//! they can be read. The bars are each part's share of the frame (of a
//! 60 fps frame, 16.7 ms, or of the frame when it took longer). Before
//! a Play the tab is quiet: a line says how to fill it.
//!
//! The graph (ADR-106) shows the last frames ([`HISTORY_FRAMES`], about
//! five seconds), each a bar stacked by part, under the 16.7 ms line.
//! Hovering a bar shows that frame's numbers; a click picks it and
//! pauses the graph, so a spike can be read; the head's Pause button
//! (Resume while held) goes on with the latest frames. The history is
//! kept by the editor ([`FrameHistory`]), only while the tab is open:
//! the profiler's cost when off is unchanged.
//!
//! A short or narrow dock scrolls the page, both ways.

use super::atlas::editor_control;
use super::shell_view::{StripTabs, bottom_rect, dock_frame, head_button, head_icons};
use super::style::{self, ROW_H, space};
use super::{
    BottomTab, CommandRequested, EditorCommand, EditorLayout, add, node_mut, pin_panel, set_button,
    set_label, set_visible,
};
use crate::icons::{Icon, IconSheet};
use ember_core::Color;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{FrameProfile, NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::VecDeque;

/// Frames the history keeps: about five seconds at 60 fps.
pub const HISTORY_FRAMES: usize = 300;
/// The graph's height.
const GRAPH_H: f32 = 64.0;
/// The page's narrowest: a narrower dock scrolls it sideways.
pub const PAGE_MIN_W: f32 = 500.0;
/// The tables' columns: a part's name, a time, a count.
const NAME_W: f32 = 64.0;
const MS_W: f32 = 56.0;
const CALLS_W: f32 = 44.0;
/// A table row's height.
const LINE_H: f32 = ROW_H - space::SM;
/// Scripts listed.
pub const SCRIPT_ROWS: usize = 5;
/// Frames between two refreshes of the numbers.
const REFRESH: u8 = 15;
/// A 60 fps frame, in milliseconds: the bars' scale.
const FRAME_MS: f64 = 1000.0 / 60.0;

/// The panel's area: the bottom dock.
pub fn profiler_rect(layout: &EditorLayout) -> Rect {
    bottom_rect(layout)
}

/// The parts of a frame, as the rows name them.
pub const PARTS: [&str; 5] = ["Scripts", "Physics", "Process", "UI", "Draw"];

/// Each part's colour, in the graph and the legend: the theme's
/// `profile_*` tokens (D7.3).
pub fn part_colours() -> [Color; 5] {
    let p = style::palette();
    [
        p.profile_scripts,
        p.profile_physics,
        p.profile_process,
        p.profile_ui,
        p.profile_draw,
    ]
}

/// The rest of a frame (the time no part names: in the editor mostly
/// the wait for the screen), a faint ghost on top of a bar so the parts
/// stand out.
fn other_colour() -> Color {
    let o = style::palette().profile_other;
    Color::new(o.r, o.g, o.b, o.a * 0.22)
}

/// The budget line's name.
pub const BUDGET_LABEL: &str = "16.7 ms · 60 fps";
/// The head's stat chips: what each value is, and its tooltip.
pub const CHIPS: [(&str, &str); 5] = [
    (
        "frame",
        "The frame's time, from its first pass to the end of its draw",
    ),
    ("fps", "Frames per second, waiting for the screen included"),
    ("draws", "Draw requests the frame sent to the renderer"),
    ("nodes", "Nodes in the running tree"),
    ("peak", "The slowest frame of the last five seconds"),
];

/// A part's bar this short still shows (two pixels), so a frame's
/// parts never vanish into the ghost.
const MIN_PART_PX: f32 = 2.0;
/// The graph's corners.
const GRAPH_RADIUS: f32 = 6.0;

fn parts(f: &FrameProfile) -> [f64; 5] {
    [f.scripts_ms, f.physics_ms, f.process_ms, f.ui_ms, f.draw_ms]
}

/// The last frames of a Play, for the graph (ADR-106): kept by the
/// editor while the Profiler tab is open, at most [`HISTORY_FRAMES`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameHistory {
    frames: VecDeque<FrameProfile>,
    /// No frame is added: the graph holds still to be read.
    pub paused: bool,
    /// The frame picked by a click (its number), shown instead of the
    /// latest.
    pub picked: Option<u64>,
    /// The Play session the frames are from.
    session: u64,
}

impl FrameHistory {
    /// Add the frame the game closed last, unless paused or already in.
    pub fn push(&mut self, f: &FrameProfile) {
        if self.paused || f.frame == 0 || self.frames.back().is_some_and(|b| b.frame >= f.frame) {
            return;
        }
        if self.frames.len() == HISTORY_FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back(f.clone());
    }

    /// Start over for Play session `session` (a new Play).
    pub fn begin(&mut self, session: u64) {
        if self.session != session {
            *self = Self {
                session,
                ..Self::default()
            };
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Oldest first.
    pub fn frames(&self) -> impl Iterator<Item = &FrameProfile> {
        self.frames.iter()
    }

    pub fn get(&self, index: usize) -> Option<&FrameProfile> {
        self.frames.get(index)
    }

    /// The frame numbered `frame`, if still kept.
    pub fn find(&self, frame: u64) -> Option<&FrameProfile> {
        self.frames.iter().find(|f| f.frame == frame)
    }

    /// What the numbers show: the frame picked, else the latest.
    pub fn shown(&self) -> Option<&FrameProfile> {
        self.picked
            .and_then(|p| self.find(p))
            .or_else(|| self.frames.back())
    }

    /// The slowest frame kept, in ms.
    pub fn peak_ms(&self) -> f64 {
        self.frames.iter().map(|f| f.total_ms).fold(0.0, f64::max)
    }
}

/// The history as bars, newest at the right: each frame's parts, its
/// total, and which one is lit (hovered or picked).
pub struct FrameGraph {
    name: String,
    base: ControlBase,
    /// Per frame: its parts in ms and its total.
    pub bars: Vec<([f32; 5], f32)>,
    /// The bar lit, an index into `bars`.
    pub lit: Option<usize>,
    /// The milliseconds the graph's height stands for.
    pub scale_ms: f32,
}

impl FrameGraph {
    pub fn new() -> Self {
        Self {
            name: "FrameGraph".into(),
            base: ControlBase::new(),
            bars: Vec::new(),
            lit: None,
            scale_ms: 2.0 * FRAME_MS as f32,
        }
    }

    /// The width of one frame's slot.
    fn slot(&self) -> f32 {
        (self.rect().w - 2.0).max(0.0) / HISTORY_FRAMES as f32
    }

    /// The bar under the window point `at`, if any.
    pub fn bar_at(&self, at: Vec2) -> Option<usize> {
        let r = self.rect();
        if !r.contains(at) || self.bars.is_empty() {
            return None;
        }
        let right = r.x + r.w - 1.0;
        if at.x >= right {
            return self.bars.len().checked_sub(1);
        }
        let from_right = ((right - at.x) / self.slot()).floor() as usize;
        self.bars.len().checked_sub(from_right + 1)
    }

    /// The middle of bar `i`, in window points: where a pointer reads it.
    pub fn bar_centre(&self, i: usize) -> Option<Vec2> {
        let r = self.rect();
        let from_right = self.bars.len().checked_sub(i + 1)?;
        let x = r.x + r.w - 1.0 - (from_right as f32 + 0.5) * self.slot();
        Some(Vec2::new(x, r.y + r.h / 2.0))
    }
}

impl Default for FrameGraph {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(FrameGraph, "EditorFrameGraph");

impl Control for FrameGraph {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn wants_mouse(&self) -> bool {
        false
    }
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let outer = self.rect();
        let p = style::palette();
        ui.draw_background_rounded(outer, GRAPH_RADIUS, p.scene_view);
        ui.draw_border_rounded(outer, GRAPH_RADIUS, 1.0, p.line);
        // The bars stand inside the frame, clear of its rounded corners.
        let r = Rect::new(
            outer.x + 1.0,
            outer.y + 4.0,
            (outer.w - 2.0).max(0.0),
            (outer.h - 5.0).max(0.0),
        );
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let px = r.h / self.scale_ms.max(1.0);
        let slot = r.w / HISTORY_FRAMES as f32;
        let w = (slot - 1.0).max(1.0).min(slot);
        let n = self.bars.len();
        for (i, (parts, total)) in self.bars.iter().enumerate() {
            let x = r.x + r.w - (n - i) as f32 * slot;
            let mut y = r.y + r.h;
            let mut sum = 0.0;
            for (ms, colour) in parts.iter().zip(part_colours()) {
                let h = if *ms > 0.0 {
                    (ms * px).max(MIN_PART_PX)
                } else {
                    0.0
                }
                .min(y - r.y);
                if h > 0.0 {
                    y -= h;
                    ui.draw_background(Rect::new(x, y, w, h), colour);
                }
                sum += ms;
            }
            let h = ((total - sum).max(0.0) * px).min(y - r.y);
            if h > 0.0 {
                y -= h;
                ui.draw_background(Rect::new(x, y, w, h), other_colour());
            }
            if self.lit == Some(i) {
                let top = (r.y + r.h - total * px).max(r.y);
                ui.draw_border(
                    Rect::new(x - 1.0, top - 1.0, w + 2.0, r.y + r.h - top + 1.0),
                    1.0,
                    p.text,
                );
            }
        }
        // The 60 fps budget: a soft dashed line, named at its left where
        // the history starts and bars are fewest.
        let line = (r.y + r.h - FRAME_MS as f32 * px).round();
        if line > r.y {
            let muted = p.text_muted;
            let dash = Color::new(muted.r, muted.g, muted.b, muted.a * 0.45);
            let mut x = r.x + 4.0;
            while x < r.x + r.w - 4.0 {
                let len = 4.0_f32.min(r.x + r.w - 4.0 - x);
                ui.draw_background(Rect::new(x, line, len, 1.0), dash);
                x += 7.0;
            }
            let size = style::theme().font_size_small - 1.0;
            let m = ui.render().measure_line(None, BUDGET_LABEL, size);
            let chip = Rect::new(
                r.x + 6.0,
                (line - m.height - 3.0).max(r.y),
                m.width + 8.0,
                m.height + 2.0,
            );
            ui.draw_background_rounded(chip, 3.0, p.scene_view);
            ui.draw_text(
                BUDGET_LABEL,
                Vec2::new(chip.x + 4.0, chip.y + 1.0 + m.offset_y),
                size,
                muted,
            );
        }
    }
}

ember_ui::control_node!(FrameGraph);

/// A part's share of the frame: a slim rounded track, filled in the
/// part's colour (the theme's, read as it draws).
pub struct ShareBar {
    name: String,
    base: ControlBase,
    /// Which of [`PARTS`].
    pub part: usize,
    pub value: f32,
    pub max: f32,
}

/// The share bar's thickness.
const SHARE_H: f32 = 6.0;

impl ShareBar {
    pub fn new(part: usize) -> Self {
        Self {
            name: "ShareBar".into(),
            base: ControlBase::new(),
            part,
            value: 0.0,
            max: FRAME_MS as f32,
        }
    }

    /// The share filled, 0 to 1.
    pub fn ratio(&self) -> f32 {
        if self.max > 0.0 {
            (self.value / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

editor_control!(ShareBar, "EditorShareBar");

impl Control for ShareBar {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn wants_mouse(&self) -> bool {
        false
    }
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let h = SHARE_H.min(r.h);
        let track = Rect::new(r.x, r.y + (r.h - h) / 2.0, r.w, h);
        let p = style::palette();
        ui.draw_background_rounded(track, h / 2.0, p.line);
        if self.value > 0.0 {
            // At least a dot, so a part that took a little shows.
            let w = (track.w * self.ratio()).max(h).min(track.w);
            let colour = part_colours()[self.part.min(PARTS.len() - 1)];
            ui.draw_background_rounded(Rect::new(track.x, track.y, w, h), h / 2.0, colour);
        }
    }
}

ember_ui::control_node!(ShareBar);

#[derive(Node, Clone, Debug)]
#[class_name = "EditorProfiler"]
pub struct ProfilerPanel {
    pub name: String,
    pub panel: NodeId,
    /// The dock's chips.
    pub tabs: StripTabs,
    /// What the page shows, at the right of the stat chips: `Live`,
    /// `Paused`, `Frame 1234`.
    pub summary: NodeId,
    /// The stat chips' values, as [`CHIPS`] lists them.
    pub chips: Vec<NodeId>,
    /// Pause, or Resume while the graph holds still (ADR-106): an icon
    /// button in the head, shown while there are frames.
    pub pause: NodeId,
    pub hide: NodeId,
    /// Before a Play: the quiet page, its icon, line and hint.
    pub empty: NodeId,
    pub empty_icon: NodeId,
    pub empty_title: NodeId,
    pub empty_hint: NodeId,
    /// The page of numbers, scrolled both ways when the dock is small.
    pub page: NodeId,
    /// The last frames' graph.
    pub graph: NodeId,
    /// The bar under the pointer, and the frame the numbers show.
    pub hovered: Option<u64>,
    /// The graph as last filled: newest frame, count, lit bar.
    pub drawn: (u64, usize, Option<usize>),
    /// A bar clicked this frame: the editor picks its frame.
    pub clicked: Option<u64>,
    /// Per part: its time and its bar.
    pub values: Vec<NodeId>,
    pub bars: Vec<NodeId>,
    /// The slowest scripts' rows: path, time, calls.
    pub scripts: Vec<NodeId>,
    pub script_ms: Vec<NodeId>,
    pub script_calls: Vec<NodeId>,
    /// The frame shown, and frames to the next refresh.
    pub shown: u64,
    pub wait: u8,
    /// The icons, once loaded, and whether Pause shows Resume.
    pub sheet: Option<IconSheet>,
    pub paused_icon: Option<bool>,
}

/// A rounded chip of the head strip: its value (returned), then what it
/// is, dim. `tip` says more.
fn stat_chip(tree: &mut NodeTree, row: NodeId, caption: &str, tip: &str) -> NodeId {
    let p = style::palette();
    let theme = style::theme();
    let chip = add(
        tree,
        row,
        Panel::new()
            .with_background(p.chrome)
            .with_border(1.0, Some(p.line))
            .with_corner_radius(6.0)
            .with_padding(space::xy(space::SM, 0.0))
            .with_tooltip(tip),
    );
    let line = add(
        tree,
        chip,
        HBox::new()
            .with_spacing(space::XS)
            .with_anchors(Anchors::FULL_RECT),
    );
    let value = add(
        tree,
        line,
        Label::new("–")
            .with_font(FontRole::Mono)
            .with_size(theme.font_size_small + 1.0)
            .with_color(p.text_strong),
    );
    add(
        tree,
        line,
        Label::new(caption)
            .with_size(theme.font_size_small)
            .with_color(p.text_muted),
    );
    value
}

/// A box `size` big, centred in a slot `slot_w` wide (0: as wide as
/// the box) of a row: a legend dot.
fn centred(tree: &mut NodeTree, row: NodeId, slot_w: f32, size: Vec2, node: Panel) -> NodeId {
    let slot = add(
        tree,
        row,
        Panel::transparent().with_min_size(Vec2::new(slot_w.max(size.x), 0.0)),
    );
    let mut node = node.with_anchors(Anchors::CENTER).with_min_size(size);
    node.base_mut().offset = -size / 2.0;
    add(tree, slot, node)
}

/// A table's small heading, `w` wide (cut short, never widening its
/// column).
fn heading(text: &str, w: f32, align: Alignment) -> Label {
    style::caption(text)
        .with_align(align)
        .with_ellipsis()
        .with_min_size(Vec2::new(w, LINE_H))
}

/// A table's number, right-aligned in a column `w` wide.
fn number(w: f32) -> Label {
    Label::new("")
        .with_font(FontRole::Mono)
        .with_size(style::theme().font_size_small + 1.0)
        .with_color(style::palette().text_secondary)
        .with_align(Alignment::Right)
        .with_min_size(Vec2::new(w, LINE_H))
}

impl ProfilerPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let p = style::palette();
        let frame = dock_frame(tree, ui_root, BottomTab::Profiler);
        let (panel, column) = (frame.panel, frame.column);
        let pause = head_button(
            tree,
            frame.actions,
            "Pause",
            "Pause the graph to read a frame",
        );
        let hide = frame.hide;
        // The quiet page and the page of numbers share the room; one
        // shows.
        let room = add(tree, column, Panel::transparent().expanding());
        let empty = add(
            tree,
            room,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        style::spacer(tree, empty);
        let empty_icon = add(
            tree,
            empty,
            ember_ui::Icon::default()
                .with_size(28.0)
                .with_tint(p.text_disabled)
                .with_min_size(Vec2::new(0.0, 36.0)),
        );
        let empty_title = add(
            tree,
            empty,
            Label::new("")
                .with_align(Alignment::Center)
                .with_color(p.text_secondary),
        );
        let empty_hint = add(
            tree,
            empty,
            Label::new("")
                .with_align(Alignment::Center)
                .with_size(theme.font_size_small + 1.0)
                .with_color(p.text_muted),
        );
        style::spacer(tree, empty);
        let page = add(
            tree,
            room,
            ScrollContainer::new()
                .horizontal()
                .with_anchors(Anchors::FULL_RECT),
        );
        let sheet = add(
            tree,
            page,
            VBox::new()
                .with_spacing(space::SECTION_GAP)
                .with_padding(Margins::new(0.0, 0.0, 0.0, space::XS))
                .with_min_size(Vec2::new(PAGE_MIN_W, 0.0)),
        );
        // The head: the stat chips, and what is shown at the right.
        let head = add(
            tree,
            sheet,
            HBox::new()
                .with_spacing(space::SM)
                .with_min_size(Vec2::new(0.0, space::XL)),
        );
        let chips = CHIPS
            .iter()
            .map(|(caption, tip)| stat_chip(tree, head, caption, tip))
            .collect();
        // Cut short rather than widen the page: the graph keeps still.
        let summary = add(
            tree,
            head,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(p.text_muted)
                .with_align(Alignment::Right)
                .with_ellipsis()
                .with_min_size(Vec2::new(40.0, 0.0))
                .expanding(),
        );
        let graph = add(
            tree,
            sheet,
            FrameGraph::new().with_min_size(Vec2::new(0.0, GRAPH_H)),
        );
        let body = add(tree, sheet, HBox::new().with_spacing(space::XL));
        // The frame's parts: dot, name, time, share.
        let parts_box = add(tree, body, VBox::new().with_spacing(0.0).expanding());
        let row = add(tree, parts_box, HBox::new().with_spacing(space::SM));
        add(tree, row, heading("", space::SM, Alignment::Left));
        add(tree, row, heading("Part", NAME_W, Alignment::Left));
        add(tree, row, heading("ms", MS_W, Alignment::Right));
        add(
            tree,
            row,
            heading("Share", 0.0, Alignment::Left).expanding(),
        );
        let small = theme.font_size_small + 1.0;
        let (mut values, mut bars) = (Vec::new(), Vec::new());
        for (i, (part, colour)) in PARTS.into_iter().zip(part_colours()).enumerate() {
            let row = add(tree, parts_box, HBox::new().with_spacing(space::SM));
            centred(
                tree,
                row,
                space::SM,
                Vec2::splat(space::SM),
                Panel::new()
                    .with_background(colour)
                    .with_border(0.0, None)
                    .with_corner_radius(4.0),
            );
            add(
                tree,
                row,
                Label::new(part)
                    .with_size(small)
                    .with_color(p.text)
                    .with_min_size(Vec2::new(NAME_W, LINE_H)),
            );
            values.push(add(tree, row, number(MS_W)));
            bars.push(add(
                tree,
                row,
                ShareBar::new(i)
                    .with_min_size(Vec2::new(96.0, LINE_H))
                    .expanding(),
            ));
        }
        // The slowest scripts: path, time, calls.
        let scripts_box = add(tree, body, VBox::new().with_spacing(0.0).expanding());
        let row = add(tree, scripts_box, HBox::new().with_spacing(space::SM));
        add(
            tree,
            row,
            heading("Slowest scripts", 0.0, Alignment::Left).expanding(),
        );
        add(tree, row, heading("ms", MS_W, Alignment::Right));
        add(tree, row, heading("Calls", CALLS_W, Alignment::Right));
        let (mut scripts, mut script_ms, mut script_calls) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..SCRIPT_ROWS {
            let row = add(tree, scripts_box, HBox::new().with_spacing(space::SM));
            scripts.push(add(
                tree,
                row,
                Label::new("")
                    .with_size(small)
                    .with_color(p.text)
                    .with_ellipsis()
                    .with_min_size(Vec2::new(120.0, LINE_H))
                    .expanding(),
            ));
            script_ms.push(add(tree, row, number(MS_W)));
            script_calls.push(add(tree, row, number(CALLS_W)));
        }
        let out = Self {
            name: "Profiler".into(),
            panel,
            tabs: frame.tabs,
            summary,
            chips,
            pause,
            hide,
            empty,
            empty_icon,
            empty_title,
            empty_hint,
            page,
            graph,
            hovered: None,
            drawn: (0, 0, None),
            clicked: None,
            values,
            bars,
            scripts,
            script_ms,
            script_calls,
            shown: u64::MAX,
            wait: 0,
            sheet: None,
            paused_icon: None,
        };
        out.place(tree, layout);
        out
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, profiler_rect(layout), layout.window);
    }

    /// The head buttons' icons.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        head_icons(tree, sheet, &[(self.hide, Icon::Close)]);
        if let Some(i) = node_mut::<ember_ui::Icon>(tree, self.empty_icon) {
            i.image = sheet.image(Icon::Profiler);
        }
        self.sheet = Some(sheet);
        self.paused_icon = None;
    }

    /// Show or hide the strip; draw the graph of `history` and read the
    /// pointer over it (a hover shows that frame, a click picks it);
    /// every few frames show the latest frame's numbers, or at once the
    /// frame hovered or picked. `playing`: a game runs.
    pub fn sync(
        &mut self,
        ctx: &mut NodeContext,
        open: bool,
        playing: bool,
        history: &FrameHistory,
    ) {
        set_visible(ctx.tree(), self.panel, open);
        if !open {
            self.hovered = None;
            return;
        }
        let input = ctx.input().clone();
        let reaches = super::prop_row::reaches(ctx.tree(), self.graph, input.mouse_pos);
        let bar = ctx
            .tree()
            .get_as::<FrameGraph>(self.graph)
            .filter(|_| reaches)
            .and_then(|g| g.bar_at(input.mouse_pos));
        self.hovered = bar.and_then(|i| history.get(i)).map(|f| f.frame);
        if input.mouse_left_pressed && self.hovered.is_some() {
            self.clicked = self.hovered;
        }
        self.sync_pause(ctx.tree(), !history.is_empty(), history.paused);
        self.fill_graph(ctx.tree(), history);
        if history.is_empty() {
            let state = if playing { u64::MAX - 2 } else { u64::MAX - 1 };
            if self.shown != state {
                self.shown = state;
                self.quiet(ctx.tree(), playing);
            }
            return;
        }
        // A hovered or picked frame shows at once; the latest waits.
        let fixed = self
            .hovered
            .or(history.picked.filter(|&p| history.find(p).is_some()));
        let f = match fixed.and_then(|p| history.find(p)) {
            Some(f) => f,
            None => {
                if self.wait > 0 && self.shown < u64::MAX - 2 {
                    self.wait -= 1;
                    return;
                }
                match history.shown() {
                    Some(f) => f,
                    None => return,
                }
            }
        };
        if f.frame == self.shown {
            return;
        }
        self.wait = REFRESH;
        self.shown = f.frame;
        let state = match (fixed.is_some(), history.paused) {
            (true, true) => format!("Frame {} · paused", f.frame),
            (true, false) => format!("Frame {}", f.frame),
            (false, true) => "Paused".into(),
            (false, false) => "Live".into(),
        };
        self.show(ctx.tree(), f, history.peak_ms(), &state);
    }

    /// The Pause button: shown while there are frames, its icon and tip
    /// saying what a click does.
    fn sync_pause(&mut self, tree: &mut NodeTree, frames: bool, paused: bool) {
        set_visible(tree, self.pause, frames);
        set_button(tree, self.pause, if paused { "Resume" } else { "Pause" });
        if self.paused_icon == Some(paused) {
            return;
        }
        self.paused_icon = Some(paused);
        if let Some(b) = node_mut::<Button>(tree, self.pause) {
            b.base_mut().tooltip = if paused {
                "Resume: show the latest frames again".into()
            } else {
                "Pause the graph to read a frame".into()
            };
        }
        if let Some(sheet) = self.sheet {
            let icon = if paused { Icon::Play } else { Icon::Pause };
            head_icons(tree, sheet, &[(self.pause, icon)]);
        }
    }

    /// Give the graph the history's bars, when they changed.
    fn fill_graph(&mut self, tree: &mut NodeTree, history: &FrameHistory) {
        let lit_frame = self.hovered.or(history.picked);
        let lit = lit_frame.and_then(|p| history.frames().position(|f| f.frame == p));
        let newest = history.frames().last().map_or(0, |f| f.frame);
        let drawn = (newest, history.len(), lit);
        if drawn == self.drawn {
            return;
        }
        self.drawn = drawn;
        let Some(g) = tree.get_as_mut::<FrameGraph>(self.graph) else {
            return;
        };
        g.bars = history
            .frames()
            .map(|f| (parts(f).map(|ms| ms as f32), f.total_ms as f32))
            .collect();
        g.lit = lit;
        g.scale_ms = (history.peak_ms() as f32 * 1.1).max(2.0 * FRAME_MS as f32);
    }

    /// No frames: the quiet page, saying how to fill it.
    fn quiet(&self, tree: &mut NodeTree, playing: bool) {
        set_visible(tree, self.empty, true);
        set_visible(tree, self.page, false);
        let (title, hint) = if playing {
            ("Timing the game's frames…", "")
        } else {
            (
                "Play the game to see where each frame's time goes",
                "F5 plays it. While this tab is open, each frame is timed: scripts, physics, UI and drawing.",
            )
        };
        set_label(tree, self.empty_title, title);
        set_label(tree, self.empty_hint, hint);
    }

    /// The numbers of frame `f`, the history's slowest frame `peak` ms,
    /// and what is shown (`state`).
    fn show(&self, tree: &mut NodeTree, f: &FrameProfile, peak: f64, state: &str) {
        set_visible(tree, self.empty, false);
        set_visible(tree, self.page, true);
        set_label(tree, self.summary, state);
        let p = style::palette();
        let slow = f.total_ms > FRAME_MS * 1.05;
        let chips = [
            (format!("{:.1} ms", f.total_ms), slow),
            (format!("{:.0}", f.fps), f.fps > 0.0 && f.fps < 57.0),
            (f.draw_calls.to_string(), false),
            (f.nodes.to_string(), false),
            (format!("{peak:.1} ms"), peak > FRAME_MS * 1.05),
        ];
        for (&id, (text, warn)) in self.chips.iter().zip(chips) {
            if let Some(l) = node_mut::<Label>(tree, id) {
                l.set_text(text);
                l.color = Some(if warn { p.warning } else { p.text_strong });
            }
        }
        let scale = f.total_ms.max(FRAME_MS) as f32;
        for ((&v, &b), ms) in self.values.iter().zip(&self.bars).zip(parts(f)) {
            set_label(tree, v, format!("{ms:.2}"));
            if let Some(bar) = node_mut::<ShareBar>(tree, b) {
                bar.max = scale;
                bar.value = ms as f32;
            }
        }
        for (i, &row) in self.scripts.iter().enumerate() {
            let (path, ms, calls) = match f.scripts.get(i) {
                Some(s) => (s.path.clone(), format!("{:.2}", s.ms), s.calls.to_string()),
                None if i == 0 => (
                    "No script ran in this frame".into(),
                    String::new(),
                    String::new(),
                ),
                None => Default::default(),
            };
            let quiet = f.scripts.is_empty();
            if let Some(l) = node_mut::<Label>(tree, row) {
                l.set_text(path);
                l.color = Some(if quiet { p.text_muted } else { p.text });
            }
            set_label(tree, self.script_ms[i], ms);
            set_label(tree, self.script_calls[i], calls);
        }
    }

    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(c) = self.tabs.command(button) {
            return Some(c);
        }
        [
            (self.pause, C::PauseProfiler),
            (self.hide, C::ToggleDock(super::DockSide::Bottom)),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

/// The head line: `16.4 ms · 61 fps · 42 draws · 120 nodes`.
pub fn summary(f: &FrameProfile) -> String {
    format!(
        "{:.1} ms · {:.0} fps · {} draw{} · {} nodes",
        f.total_ms,
        f.fps,
        f.draw_calls,
        if f.draw_calls == 1 { "" } else { "s" },
        f.nodes
    )
}

impl ember_scene::Node for ProfilerPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<ProfilerPanel>(me)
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

/// Marks a window's profiling session apart from the editor's Plays'
/// serials.
const WINDOW_SESSION: u64 = 1 << 63;

impl super::EditorApp {
    /// The last frames of the Play, as the Profiler tab's graph shows
    /// them (ADR-106). Kept only while the tab is open.
    pub fn profiler_history(&self) -> &FrameHistory {
        &self.profile_history
    }

    /// Hold the graph still (`true`), or go on with the latest frames,
    /// which also lets go of a picked frame.
    pub fn pause_profiler(&mut self, paused: bool) {
        self.profile_history.paused = paused;
        if !paused {
            self.profile_history.picked = None;
        }
    }

    /// Show frame `frame`'s numbers (`None`: the latest again). Picking
    /// one pauses the graph, so it stays to be read.
    pub fn pick_profiler_frame(&mut self, frame: Option<u64>) {
        self.profile_history.picked = frame;
        if frame.is_some() {
            self.profile_history.paused = true;
        }
    }

    /// After a Play frame: keep it in the history while the tab is open.
    pub(super) fn record_profile(&mut self) {
        if !self.profiler_shown() {
            return;
        }
        let Some(play) = self.play.as_ref() else {
            return;
        };
        if play.tree().profiling() {
            self.profile_history.begin(play.serial());
            self.profile_history.push(play.profile());
        }
    }

    /// While the game has its own window: the frames it sent, kept as a
    /// Play's are (their session told apart by the process).
    pub(super) fn record_window_profiles(&mut self) {
        let Some(window) = self.play_window.as_mut() else {
            return;
        };
        let frames = window.take_profiles();
        let session = WINDOW_SESSION | u64::from(window.id());
        if frames.is_empty() || !self.profiler_shown() {
            return;
        }
        self.profile_history.begin(session);
        for f in &frames {
            self.profile_history.push(f);
        }
    }

    /// The profiler strip is on screen.
    pub fn profiler_shown(&self) -> bool {
        self.layout.docks.bottom_on(super::BottomTab::Profiler)
    }

    /// While the Profiler tab is open, the game is profiled; closing it
    /// stops what it started (a script's `perf` keeps its own).
    pub(super) fn sync_profiling(&mut self) {
        let want = self.profiler_shown();
        // A game in its own window is asked over its stdin.
        if let Some(window) = self.play_window.as_mut() {
            window.set_profiling(want);
        }
        let Some(play) = self.play.as_mut() else {
            self.profiling_by_tab = false;
            return;
        };
        if want && !play.tree().profiling() {
            play.set_profiling(true);
            self.profiling_by_tab = true;
        } else if !want && self.profiling_by_tab {
            play.set_profiling(false);
            self.profiling_by_tab = false;
        }
    }
}
