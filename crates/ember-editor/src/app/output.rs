//! The Output panel (v0.3 E7, ADR-077): a tab of the bottom dock with
//! what the game printed, its script errors (red), warnings (amber),
//! and what the editor did (dim: Play, Stop, a pick, a save, a hot
//! reload, U2, D7.3), each line stamped with the time it came
//! (`12:44:02`).
//!
//! ```text
//!  [Output] [Console] [Shell] [Profiler]   12 lines  Clear on play (o) 🗑 │ ×
//!  ── ▶ Playing main.escene · 14:39 ─────────────────────────────
//!  14:39:48  coin ready
//!  14:41:50  Stopped
//!  ── ▶ Playing main.escene · 14:42 ─────────────────────────────
//! ```
//!
//! The lines stay from one Play to the next: each Play starts with a
//! muted rule naming it ([`OutputLine::Divider`]). **Clear on play**
//! (`general.clear_output_on_play`, off unless turned on) wipes them
//! instead; the trash button clears them now. Long lines scroll
//! sideways.
//!
//! An error that names a script's line (`scripts/x.luau:12: …`) has an
//! Open button that shows that line in the script view (U2). Errors do
//! not open the dock: they are counted on the Output tab until seen
//! (D7.3, a quieter Play). Run > Output shows or hides it.

use super::shell_view::{StripTabs, bottom_rect, dock_frame, head_button, head_icons};
use super::style::{self, ROW_H, space};
use super::{
    BottomTab, CommandRequested, EditorCommand, EditorLayout, is_shown, pin_panel, set_label,
    set_visible,
};
use crate::icons::{Icon, IconSheet};
use crate::play::OutputLine;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// Lines kept; older ones go.
pub const OUTPUT_KEEP: usize = 500;
/// The time stamp's column.
const STAMP_W: f32 = 58.0;

/// The panel's area: the bottom dock.
pub fn output_rect(layout: &EditorLayout) -> Rect {
    bottom_rect(layout)
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorOutput"]
pub struct OutputPanel {
    pub name: String,
    pub panel: NodeId,
    /// The dock's chips.
    pub tabs: StripTabs,
    pub count: NodeId,
    /// Clear on play: the switch, and its name (a click on it flips it).
    pub clear_on_play: NodeId,
    pub clear_on_play_label: NodeId,
    pub clear: NodeId,
    pub hide: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// While there are no lines: a quiet page, and its icon.
    pub empty: NodeId,
    pub empty_icon: NodeId,
    /// One row per line shown.
    pub labels: Vec<NodeId>,
    /// Each error's Open button and the script line it opens.
    pub links: Vec<(NodeId, String, usize)>,
    /// The lines the rows show (the panel's copy, to spot changes), and
    /// when each came.
    pub shown: Vec<OutputLine>,
    pub stamps: Vec<String>,
    /// Frames left to keep the last line in view (new lines are laid
    /// out a frame after they come).
    pub follow: u8,
    /// Clear on play, as last shown.
    pub clearing: bool,
}

impl OutputPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let frame = dock_frame(tree, ui_root, BottomTab::Output);
        let actions = frame.actions;
        let count = frame.note;
        let tip = "Clear the output each time Play starts (otherwise each Play adds a divider)";
        let clear_on_play_label = super::add(
            tree,
            actions,
            Button::new("Clear on play")
                .flat()
                .with_size(style::theme().font_size_small + 1.0)
                .with_text_color(style::palette().text_secondary)
                .with_padding(Vec2::new(space::XS, 0.0))
                .with_tooltip(tip),
        );
        let clear_on_play = super::add(
            tree,
            actions,
            Switch::new(false)
                .with_min_size(Vec2::new(
                    ember_ui::widgets::SWITCH_SIZE.x + space::XXS,
                    0.0,
                ))
                .with_tooltip(tip),
        );
        style::separator(tree, actions, true);
        let clear = head_button(tree, actions, "Clear", "Clear the output");
        let hide = frame.hide;
        // The lines, or a quiet line while there are none.
        let room = super::add(tree, frame.column, Panel::transparent().expanding());
        let empty = super::add(
            tree,
            room,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        style::spacer(tree, empty);
        let empty_icon = super::add(
            tree,
            empty,
            ember_ui::Icon::default()
                .with_size(28.0)
                .with_tint(style::palette().text_disabled)
                .with_min_size(Vec2::new(0.0, 36.0)),
        );
        super::add(
            tree,
            empty,
            Label::new("Nothing printed yet")
                .with_align(Alignment::Center)
                .with_color(style::palette().text_secondary),
        );
        super::add(
            tree,
            empty,
            Label::new("What the game prints, its warnings and its errors come here")
                .with_align(Alignment::Center)
                .with_size(style::theme().font_size_small + 1.0)
                .with_color(style::palette().text_muted),
        );
        style::spacer(tree, empty);
        let scroll = super::add(
            tree,
            room,
            ScrollContainer::new()
                .horizontal()
                .with_anchors(Anchors::FULL_RECT),
        );
        set_visible(tree, scroll, false);
        let list = super::add(tree, scroll, VBox::new().with_spacing(0.0));
        let out = Self {
            name: "Output".into(),
            panel: frame.panel,
            tabs: frame.tabs,
            count,
            clear_on_play,
            clear_on_play_label,
            clear,
            hide,
            scroll,
            list,
            empty,
            empty_icon,
            labels: Vec::new(),
            links: Vec::new(),
            shown: Vec::new(),
            stamps: Vec::new(),
            follow: 0,
            clearing: false,
        };
        out.place(tree, layout);
        out
    }

    /// The head buttons' icons.
    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        head_icons(
            tree,
            sheet,
            &[(self.clear, Icon::Delete), (self.hide, Icon::Close)],
        );
        if let Some(i) = super::node_mut::<ember_ui::Icon>(tree, self.empty_icon) {
            i.image = sheet.image(Icon::Output);
        }
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, output_rect(layout), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show `lines` (new ones appended and stamped now; all again after
    /// a clear), kept scrolled to the last; `clearing`: Clear on play is
    /// on.
    pub fn sync(
        &mut self,
        ctx: &mut NodeContext,
        open: bool,
        lines: &[OutputLine],
        clearing: bool,
    ) {
        set_visible(ctx.tree(), self.panel, open);
        if clearing != self.clearing {
            self.clearing = clearing;
            if let Some(s) = ctx.tree().get_as_mut::<Switch>(self.clear_on_play) {
                s.set_on(clearing);
            }
        }
        if self.follow > 0 {
            self.follow -= 1;
            if let Some(s) = ctx.tree().get_as_mut::<ScrollContainer>(self.scroll) {
                s.set_scroll(f32::MAX);
            }
        }
        if lines == self.shown.as_slice() {
            return;
        }
        set_visible(ctx.tree(), self.empty, lines.is_empty());
        set_visible(ctx.tree(), self.scroll, !lines.is_empty());
        self.follow = 3;
        let appended = lines.len() >= self.shown.len() && lines.starts_with(&self.shown);
        if !appended {
            // The oldest lines went (only so many are kept): the rest
            // keep their times.
            let kept = (0..self.shown.len())
                .find(|&k| lines.starts_with(&self.shown[k..]))
                .unwrap_or(self.shown.len());
            let stamps = self.stamps.split_off(kept.min(self.stamps.len()));
            for &l in &self.labels {
                ctx.despawn(l);
            }
            self.labels.clear();
            self.links.clear();
            self.shown.clear();
            self.stamps = stamps;
        }
        let now = crate::clock::now_hms();
        let theme = style::theme();
        let small = theme.font_size_small + 1.0;
        for (i, line) in lines.iter().enumerate().skip(self.shown.len()) {
            if self.stamps.len() <= i {
                self.stamps.push(now.clone());
            }
            if let OutputLine::Divider(text) = line {
                self.labels.push(divider(ctx, self.list, text));
                continue;
            }
            let (prefix, color) = match line {
                OutputLine::Error(_) => ("× ", style::palette().error),
                OutputLine::Warning(_) => ("△ ", style::palette().warning),
                OutputLine::Info(_) => ("", style::palette().text_secondary),
                OutputLine::Print(_) | OutputLine::Divider(_) => ("", theme.text),
            };
            let row = ctx.spawn_child(self.list, HBox::new().with_spacing(space::SM));
            ctx.spawn_child(
                row,
                Label::new(self.stamps[i].clone())
                    .with_font(FontRole::Mono)
                    .with_size(theme.font_size_small)
                    .with_color(style::palette().text_disabled)
                    .with_min_size(Vec2::new(STAMP_W, ROW_H - 6.0)),
            );
            ctx.spawn_child(
                row,
                Label::new(format!("{prefix}{}", line.text()))
                    .with_size(small)
                    .with_color(color)
                    .with_min_size(Vec2::new(0.0, ROW_H - 6.0))
                    .expanding(),
            );
            self.labels.push(row);
            let place = match line {
                OutputLine::Error(m) => script_place(m),
                _ => None,
            };
            if let Some((path, at)) = place {
                let open = ctx.spawn_child(
                    row,
                    Button::new("Open")
                        .flat()
                        .with_size(theme.font_size_small)
                        .with_hint(format!("line {at}"))
                        .with_min_size(Vec2::new(0.0, ROW_H - 6.0)),
                );
                self.links.push((open, path, at));
            }
        }
        self.stamps.truncate(lines.len());
        self.shown = lines.to_vec();
        let errors = lines
            .iter()
            .filter(|l| matches!(l, OutputLine::Error(_)))
            .count();
        let said = lines
            .iter()
            .filter(|l| !matches!(l, OutputLine::Divider(_)))
            .count();
        let text = match (said, errors) {
            (0, _) => String::new(),
            (n, 0) => format!("{n} line{}", if n == 1 { "" } else { "s" }),
            (n, e) => format!(
                "{n} line{} · {e} error{}",
                if n == 1 { "" } else { "s" },
                if e == 1 { "" } else { "s" }
            ),
        };
        set_label(ctx.tree(), self.count, text);
    }

    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        if button == self.clear_on_play_label {
            Some(EditorCommand::ClearOutputOnPlay(!self.clearing))
        } else if button == self.clear {
            Some(EditorCommand::ClearOutput)
        } else if button == self.hide {
            Some(EditorCommand::ToggleDock(super::DockSide::Bottom))
        } else if let Some(c) = self.tabs.command(button) {
            Some(c)
        } else {
            self.links
                .iter()
                .find(|(b, ..)| *b == button)
                .map(|(_, path, line)| EditorCommand::OpenScriptAt(path.clone(), *line))
        }
    }
}

/// The rule a Play starts with, under `list`: a short line, `▶` and
/// `text` in the muted colour, then a line to the end.
///
/// ```text
///  ── ▶ Playing main.escene · 14:39 ─────────────────────────────
/// ```
fn divider(ctx: &mut NodeContext, list: NodeId, text: &str) -> NodeId {
    let p = style::palette();
    let theme = style::theme();
    let row = ctx.spawn_child(
        list,
        HBox::new()
            .with_spacing(space::SM)
            .with_min_size(Vec2::new(0.0, ROW_H)),
    );
    let rule = |ctx: &mut NodeContext, w: f32, expand: bool| {
        let mut slot = Panel::transparent().with_min_size(Vec2::new(w, 0.0));
        if expand {
            slot = slot.expanding();
        }
        let slot = ctx.spawn_child(row, slot);
        ctx.spawn_child(
            slot,
            Panel::new()
                .with_background(p.line)
                .with_border(0.0, None)
                .with_anchors(Anchors::new(0.0, 0.5, 1.0, 0.5))
                .with_min_size(Vec2::new(0.0, 1.0)),
        );
    };
    rule(ctx, space::LG, false);
    ctx.spawn_child(
        row,
        Label::new(format!("▶  {text}"))
            .with_size(theme.font_size_small)
            .with_color(p.text_muted),
    );
    rule(ctx, space::XL, true);
    row
}

/// The script and line an error names: `scripts/x.luau:12: …` →
/// (`scripts/x.luau`, 12); a script named without a line opens at 1.
pub fn script_place(message: &str) -> Option<(String, usize)> {
    let (path, rest) = message.split_once(':')?;
    let path = path.trim();
    let text = path.ends_with(".luau") || path.ends_with(".lua") || path.ends_with(".eshader");
    if !text || path.contains(' ') {
        return None;
    }
    let line = rest
        .split_once(':')
        .and_then(|(n, _)| n.trim().parse().ok())
        .unwrap_or(1);
    Some((path.to_string(), line))
}

impl ember_scene::Node for OutputPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<OutputPanel>(me)
                .and_then(|o| o.on_click(ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<Toggled>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = ctx
                .tree()
                .get_as::<OutputPanel>(me)
                .is_some_and(|o| o.clear_on_play == ev.switch);
            if ours {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::ClearOutputOnPlay(ev.on),
                });
            }
        });
    }
}
