//! The gizmo's tools, floating in the edit view's top-left corner
//! (v0.4 D7, the Editing board):
//!
//! ```text
//!   ┌────┐
//!   │ ✥  │  Move (W)
//!   │ ⟳  │  Rotate (E)
//!   │ ⤡  │  Scale (R)
//!   └────┘
//! ```
//!
//! One icon button per [`Mode`], the current one lit; the keys still
//! work, and each button's tooltip names its key. It shows with the
//! zoom control: only while the Scene tab is in front. Without the icon
//! sheet the buttons show letters.

use super::gizmo::Mode;
use super::style::{self, CONTROL_H, space};
use super::{CommandRequested, EditorCommand, add, is_shown, node_mut, place, set_visible};
use crate::icons::{Icon, IconSheet};
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// A button's side, the strip's padding, and its distance from the
/// view's edges.
const BUTTON: f32 = CONTROL_H;
const PAD: f32 = space::XS;
const GAP: f32 = space::XXS;
const INSET: f32 = space::PANEL_PAD;

const MODES: [(Mode, Icon, &str); 3] = [
    (Mode::Move, Icon::Move, "W"),
    (Mode::Rotate, Icon::Rotate, "E"),
    (Mode::Scale, Icon::Scale, "R"),
];

#[derive(Node, Clone, Debug)]
#[class_name = "EditorToolStrip"]
pub struct ToolStrip {
    pub name: String,
    pub panel: NodeId,
    pub buttons: Vec<(NodeId, Mode)>,
}

impl ToolStrip {
    /// The strip's size.
    pub fn size() -> Vec2 {
        let n = MODES.len() as f32;
        Vec2::new(BUTTON + 2.0 * PAD, n * BUTTON + (n - 1.0) * GAP + 2.0 * PAD)
    }

    /// The strip under `ui_root`, hidden until the first
    /// [`sync`](Self::sync).
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        let panel = add(
            tree,
            ui_root,
            style::popup()
                .with_min_size(Self::size())
                .blocking()
                .hidden(),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(GAP)
                .with_padding(Margins::all(PAD))
                .with_anchors(Anchors::FULL_RECT),
        );
        let buttons = MODES
            .iter()
            .map(|&(mode, _, key)| {
                let b = add(
                    tree,
                    column,
                    Button::new(key)
                        .flat()
                        .with_align(Alignment::Center)
                        .with_padding(Vec2::splat(space::XXS))
                        .with_min_size(Vec2::splat(BUTTON))
                        .with_tooltip(mode.label().to_string()),
                );
                (b, mode)
            })
            .collect();
        Self {
            name: "ToolStrip".into(),
            panel,
            buttons,
        }
    }

    /// The buttons' icons from `sheet`.
    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        for (&(id, _), &(_, icon, _)) in self.buttons.iter().zip(MODES.iter()) {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_icon(Some(ButtonIcon {
                    size: 16.0,
                    only: true,
                    ..ButtonIcon::new(sheet.image(icon))
                }));
            }
        }
    }

    /// Where the strip goes in `area` (the part of the edit view no dock
    /// covers): its top-left corner.
    pub fn rect_in(area: Rect) -> Rect {
        let s = Self::size();
        Rect::new(area.x + INSET, area.y + INSET, s.x, s.y)
    }

    /// Show it in `area` (or hide it), `mode` lit.
    pub fn sync(&self, tree: &mut NodeTree, shown: bool, area: Rect, mode: Mode) {
        let s = Self::size();
        // No room for it in a tiny view.
        let shown = shown && area.w >= s.x + 2.0 * INSET && area.h >= s.y + 2.0 * INSET;
        set_visible(tree, self.panel, shown);
        if !shown {
            return;
        }
        let r = Self::rect_in(area);
        place::<Panel>(tree, self.panel, Vec2::new(r.x, r.y), s);
        for &(id, m) in &self.buttons {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_selected(m == mode);
            }
        }
    }

    /// `pos` is on the strip: the edit view must not take the click.
    pub fn covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        is_shown(tree, self.panel)
            && tree
                .get(self.panel)
                .and_then(|n| n.as_any().downcast_ref::<Panel>())
                .is_some_and(|p| p.rect().contains(pos))
    }

    /// The tool a click on `button` picks.
    pub fn on_click(&self, button: NodeId) -> Option<Mode> {
        self.buttons
            .iter()
            .find(|(b, _)| *b == button)
            .map(|&(_, m)| m)
    }
}

impl ember_scene::Node for ToolStrip {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mode) =
                node_mut::<ToolStrip>(ctx.tree(), me).and_then(|s| s.on_click(ev.button))
            else {
                return;
            };
            ctx.emit(CommandRequested {
                sender: me,
                command: EditorCommand::Mode(mode),
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_sits_in_the_view_corner() {
        let r = ToolStrip::rect_in(Rect::new(250.0, 90.0, 600.0, 400.0));
        assert_eq!((r.x, r.y), (262.0, 102.0));
        assert_eq!(r.w, BUTTON + 2.0 * PAD);
    }
}
