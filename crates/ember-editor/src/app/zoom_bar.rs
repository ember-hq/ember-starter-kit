//! The zoom control floating in the edit view's bottom-right corner
//! (v0.4 D7.4):
//!
//! ```text
//!   ┌────────────────────────────┐
//!   │ (-) │ 150 % (v) │ (+) │ [ ] │
//!   └────────────────────────────┘
//! ```
//!
//! The zoom-out and zoom-in icons step the zoom, the fit icon fits the
//! game's screen (lit while fit mode is on), and the percentage or its
//! chevron opens a short menu: Fit, 50 %, 100 %, 200 %, 400 %. It shows
//! only while the Scene tab is in front, inside the edit view (above
//! the bottom dock, D7.3). Without the icon sheet the buttons show
//! words.

use super::style::{self, CONTROL_H, ROW_H, space};
use super::zoom::{MENU_ZOOMS, ViewCommand, percent, shift_key};
use super::{CommandRequested, EditorCommand, add, is_shown, node_mut, place, set_visible};
use crate::icons::{Icon, IconSheet};
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The control's size and its distance from the view's edges: its
/// buttons are controls, XS inside the bar, as the tool strip's, and
/// it sits PANEL_PAD from the corner as the strip does.
pub const BAR_W: f32 = 174.0;
pub const BAR_H: f32 = CONTROL_H + 2.0 * space::XS;
const INSET: f32 = space::PANEL_PAD;
const MENU_W: f32 = 110.0;

#[derive(Node, Clone, Debug)]
#[class_name = "EditorZoomBar"]
pub struct ZoomBar {
    pub name: String,
    pub panel: NodeId,
    pub zoom_out: NodeId,
    /// The percentage and its chevron: open the menu.
    pub level: NodeId,
    pub chevron: NodeId,
    pub zoom_in: NodeId,
    pub fit: NodeId,
    /// The percentage's menu and its items.
    pub menu: NodeId,
    pub items: Vec<(NodeId, ViewCommand)>,
}

fn small_button(text: &str, width: f32, tip: String) -> Button {
    Button::new(text)
        .flat()
        .with_align(Alignment::Center)
        .with_padding(Vec2::new(space::XS, space::XXS))
        .with_min_size(Vec2::new(width, CONTROL_H))
        .with_tooltip(tip)
}

impl ZoomBar {
    /// The control and its menu under `ui_root`, hidden until the first
    /// [`sync`](Self::sync).
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        let cmd = style::command_key;
        let panel = add(
            tree,
            ui_root,
            style::popup()
                .with_min_size(Vec2::new(BAR_W, BAR_H))
                .blocking()
                .hidden(),
        );
        let row = add(
            tree,
            panel,
            HBox::new()
                .with_spacing(space::XXS)
                .with_padding(Margins::all(space::XS))
                .with_anchors(Anchors::FULL_RECT),
        );
        let zoom_out = add(
            tree,
            row,
            small_button("–", 26.0, format!("Zoom out ({}).", cmd("-"))),
        );
        let pick = "Pick a zoom. Cmd or Ctrl+scroll zooms about the pointer.";
        let level = add(tree, row, small_button("100 %", 54.0, pick.into()));
        let chevron = add(tree, row, small_button("▼", 18.0, pick.into()));
        let zoom_in = add(
            tree,
            row,
            small_button("+", 26.0, format!("Zoom in ({}).", cmd("="))),
        );
        style::separator(tree, row, true);
        let fit = add(
            tree,
            row,
            small_button(
                "Fit",
                30.0,
                format!(
                    "Fit the game's screen in the view ({}); it follows the view's size.",
                    cmd("0")
                ),
            ),
        );
        let menu = add(
            tree,
            ui_root,
            style::popup()
                .with_padding(Margins::all(space::XS))
                .with_min_size(Vec2::new(MENU_W, 0.0))
                .blocking()
                .hidden(),
        );
        let list = add(
            tree,
            menu,
            VBox::new()
                .with_spacing(0.0)
                .with_anchors(Anchors::FULL_RECT),
        );
        let entries = std::iter::once(("Fit".to_string(), cmd("0"), ViewCommand::Fit)).chain(
            MENU_ZOOMS.iter().map(|&z| {
                let hint = if z == 1.0 {
                    shift_key("1")
                } else {
                    String::new()
                };
                (percent(z), hint, ViewCommand::ZoomTo(z))
            }),
        );
        let items = entries
            .map(|(text, hint, command)| {
                let b = add(
                    tree,
                    list,
                    Button::new(text)
                        .flat()
                        .with_hint(hint)
                        .with_min_size(Vec2::new(0.0, ROW_H)),
                );
                (b, command)
            })
            .collect();
        Self {
            name: "ZoomBar".into(),
            panel,
            zoom_out,
            level,
            chevron,
            zoom_in,
            fit,
            menu,
            items,
        }
    }

    /// The buttons' icons from `sheet`: zoom out, the chevron, zoom in,
    /// fit; the percentage stays words.
    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        for (id, icon, size) in [
            (self.zoom_out, Icon::ZoomOut, 16.0),
            (self.chevron, Icon::ChevronDown, 12.0),
            (self.zoom_in, Icon::ZoomIn, 16.0),
            (self.fit, Icon::Fit, 16.0),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_icon(Some(ButtonIcon {
                    size,
                    only: true,
                    ..ButtonIcon::new(sheet.image(icon))
                }));
            }
        }
    }

    /// The menu's height with its items.
    fn menu_h(&self) -> f32 {
        self.items.len() as f32 * ROW_H + 2.0 * space::XS
    }

    /// Where the control goes in `area` (the part of the edit view no
    /// strip covers): its bottom-right corner.
    pub fn rect_in(area: Rect) -> Rect {
        Rect::new(
            area.x + area.w - BAR_W - INSET,
            area.y + area.h - BAR_H - INSET,
            BAR_W,
            BAR_H,
        )
    }

    /// Show it in `area` (or hide it, and its menu), reading `zoom`, Fit
    /// lit while `fitted`.
    pub fn sync(&self, tree: &mut NodeTree, shown: bool, area: Rect, zoom: f32, fitted: bool) {
        // No room for it in a tiny view.
        let shown = shown && area.w >= BAR_W + 2.0 * INSET && area.h >= BAR_H + 2.0 * INSET;
        set_visible(tree, self.panel, shown);
        if !shown {
            set_visible(tree, self.menu, false);
            return;
        }
        let r = Self::rect_in(area);
        place::<Panel>(tree, self.panel, Vec2::new(r.x, r.y), Vec2::new(r.w, r.h));
        let menu_at = Vec2::new(r.x + r.w - MENU_W, r.y - self.menu_h() - space::XS);
        place::<Panel>(tree, self.menu, menu_at, Vec2::new(MENU_W, 0.0));
        let text = percent(zoom);
        if let Some(b) = node_mut::<Button>(tree, self.level)
            && b.text != text
        {
            b.set_text(text);
        }
        if let Some(b) = node_mut::<Button>(tree, self.fit) {
            b.set_selected(fitted);
        }
        for (b, command) in &self.items {
            let on = match command {
                ViewCommand::Fit => fitted,
                ViewCommand::ZoomTo(z) => !fitted && (z - zoom).abs() < 1e-4,
                _ => false,
            };
            if let Some(b) = node_mut::<Button>(tree, *b) {
                b.set_selected(on);
            }
        }
    }

    /// The menu is open.
    pub fn menu_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.menu)
    }

    /// `pos` is on the control, or its menu is open (a click anywhere
    /// then only closes it): the edit view must not take the click.
    pub fn covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        let on_bar = is_shown(tree, self.panel)
            && tree
                .get(self.panel)
                .and_then(|n| n.as_any().downcast_ref::<Panel>())
                .is_some_and(|p| p.rect().contains(pos));
        on_bar || self.menu_open(tree)
    }

    /// What a click on `button` does: open or close the menu (`None`),
    /// or a view command (the menu closes).
    pub fn on_click(&self, tree: &mut NodeTree, button: NodeId) -> Option<ViewCommand> {
        if button == self.level || button == self.chevron {
            let open = !self.menu_open(tree);
            set_visible(tree, self.menu, open);
            return None;
        }
        let command = [
            (self.zoom_out, ViewCommand::ZoomOut),
            (self.zoom_in, ViewCommand::ZoomIn),
            (self.fit, ViewCommand::Fit),
        ]
        .into_iter()
        .chain(self.items.iter().copied())
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)?;
        set_visible(tree, self.menu, false);
        Some(command)
    }
}

impl ember_scene::Node for ZoomBar {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(bar) = node_mut::<ZoomBar>(ctx.tree(), me).cloned() else {
                return;
            };
            if let Some(command) = bar.on_click(ctx.tree(), ev.button) {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::View(command),
                });
            }
        });
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        let input = ctx.input().clone();
        let tree = ctx.tree();
        if !self.menu_open(tree) {
            return;
        }
        // A press outside the menu and the percentage closes it.
        if input.mouse_left_pressed || input.mouse_right_pressed {
            let rect_of = |id: NodeId| {
                let node = tree.get(id)?.as_any();
                node.downcast_ref::<Panel>()
                    .map(|p| p.rect())
                    .or_else(|| node.downcast_ref::<Button>().map(|b| b.rect()))
            };
            let inside = [self.menu, self.level]
                .into_iter()
                .any(|id| rect_of(id).is_some_and(|r| r.contains(input.mouse_pos)));
            if !inside {
                set_visible(tree, self.menu, false);
            }
        }
    }
}
