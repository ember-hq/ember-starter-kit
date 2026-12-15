//! The Output panel (v0.3 E7, ADR-077): a strip over the bottom of the
//! preview with what the game printed, its script errors (red),
//! warnings (amber) and hot reloads (dim, U2), cleared on each Play.
//! An error that names a script's line (`scripts/x.luau:12: …`) has an
//! Open button that shows that line in the script view (U2). It opens by itself when an
//! error comes; Run > Output shows or hides it.

use super::style::{self, CHROME_BG, ROW_H, SEPARATOR};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, pin_panel, set_label, set_visible,
};
use crate::play::OutputLine;
use ember_core::Color;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The strip's height.
pub const OUTPUT_H: f32 = 160.0;
/// Lines kept; older ones go.
pub const OUTPUT_KEEP: usize = 500;

const WARNING: Color = Color::new(0.95, 0.75, 0.35, 1.0);

/// The strip's area, over the bottom of the preview.
pub fn output_rect(layout: &EditorLayout) -> Rect {
    let preview = layout.preview();
    let h = OUTPUT_H.min(preview.h * 0.6);
    Rect::new(preview.x, preview.y + preview.h - h, preview.w, h)
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorOutput"]
pub struct OutputPanel {
    pub name: String,
    pub panel: NodeId,
    pub count: NodeId,
    pub clear: NodeId,
    pub hide: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// One label (or row, for an error with a place) per line shown.
    pub labels: Vec<NodeId>,
    /// Each error's Open button and the script line it opens.
    pub links: Vec<(NodeId, String, usize)>,
    /// The lines the labels show (the panel's copy, to spot changes).
    pub shown: Vec<OutputLine>,
    /// Frames left to keep the last line in view (new lines are laid
    /// out a frame after they come).
    pub follow: u8,
}

impl OutputPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR))
                .with_padding(Margins::new(8.0, 4.0, 8.0, 6.0)),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(2.0)
                .with_anchors(Anchors::FULL_RECT),
        );
        let head = add(tree, column, HBox::new().with_spacing(6.0));
        add(
            tree,
            head,
            style::caption("Output").with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let count = add(
            tree,
            head,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H))
                .expanding(),
        );
        let small = |text: &str| {
            Button::new(text)
                .flat()
                .with_min_size(Vec2::new(0.0, ROW_H))
        };
        let clear = add(tree, head, small("Clear"));
        let hide = add(tree, head, small("×"));
        let scroll = add(
            tree,
            column,
            ScrollContainer::new()
                .with_min_size(Vec2::new(0.0, 40.0))
                .expanding(),
        );
        let list = add(tree, scroll, VBox::new().with_spacing(0.0));
        set_visible(tree, panel, false);
        let out = Self {
            name: "Output".into(),
            panel,
            count,
            clear,
            hide,
            scroll,
            list,
            labels: Vec::new(),
            links: Vec::new(),
            shown: Vec::new(),
            follow: 0,
        };
        out.place(tree, layout);
        out
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, output_rect(layout), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show `lines` (new ones appended; all again after a clear), kept
    /// scrolled to the last.
    pub fn sync(&mut self, ctx: &mut NodeContext, open: bool, lines: &[OutputLine]) {
        set_visible(ctx.tree(), self.panel, open);
        if self.follow > 0 {
            self.follow -= 1;
            if let Some(s) = ctx.tree().get_as_mut::<ScrollContainer>(self.scroll) {
                s.set_scroll(f32::MAX);
            }
        }
        if lines == self.shown.as_slice() {
            return;
        }
        self.follow = 3;
        let appended = lines.len() >= self.shown.len() && lines.starts_with(&self.shown);
        if !appended {
            for &l in &self.labels {
                ctx.despawn(l);
            }
            self.labels.clear();
            self.links.clear();
            self.shown.clear();
        }
        let theme = style::theme();
        for line in &lines[self.shown.len()..] {
            let (prefix, color) = match line {
                OutputLine::Print(_) => ("", theme.text),
                OutputLine::Error(_) => ("× ", style::ERROR),
                OutputLine::Warning(_) => ("△ ", WARNING),
                OutputLine::Info(_) => ("→ ", theme.text_dim),
            };
            let label = Label::new(format!("{prefix}{}", line.text()))
                .with_size(theme.font_size_small + 1.0)
                .with_color(color)
                .with_min_size(Vec2::new(0.0, ROW_H - 6.0));
            let place = match line {
                OutputLine::Error(m) => script_place(m),
                _ => None,
            };
            let Some((path, at)) = place else {
                let l = ctx.spawn_child(self.list, label);
                self.labels.push(l);
                continue;
            };
            let row = ctx.spawn_child(self.list, HBox::new().with_spacing(6.0));
            ctx.spawn_child(row, label.expanding());
            let open = ctx.spawn_child(
                row,
                Button::new("Open")
                    .flat()
                    .with_size(theme.font_size_small)
                    .with_hint(format!("line {at}"))
                    .with_min_size(Vec2::new(0.0, ROW_H - 6.0)),
            );
            self.labels.push(row);
            self.links.push((open, path, at));
        }
        self.shown = lines.to_vec();
        let errors = lines
            .iter()
            .filter(|l| matches!(l, OutputLine::Error(_)))
            .count();
        let text = match (lines.len(), errors) {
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
        if button == self.clear {
            Some(EditorCommand::ClearOutput)
        } else if button == self.hide {
            Some(EditorCommand::ToggleOutput)
        } else {
            self.links
                .iter()
                .find(|(b, ..)| *b == button)
                .map(|(_, path, line)| EditorCommand::OpenScriptAt(path.clone(), *line))
        }
    }
}

/// The script and line an error names: `scripts/x.luau:12: …` →
/// (`scripts/x.luau`, 12); a script named without a line opens at 1.
pub fn script_place(message: &str) -> Option<(String, usize)> {
    let (path, rest) = message.split_once(':')?;
    let path = path.trim();
    if !(path.ends_with(".luau") || path.ends_with(".lua")) || path.contains(' ') {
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
    }
}
