//! The left dock, with two tabs:
//!
//! - **Scene**: the node tree, one flat row per node (indented by
//!   depth, its class dim on the right, the selection highlighted),
//!   rebuilt after structural edits. A footer moves the selection
//!   (`Document::shift`, one undoable `Reparent` each).
//! - **Add Node**: the classes the game registers; a click adds one
//!   under the selection (or the root), then the Scene tab comes back.
//! - **Scenes** (the scene picker, ADR-060): every `.escene` under the
//!   game's scene folder, twice: **Open** switches the editor to it,
//!   **Place** arms a click in the preview that places it as an
//!   instance. Nodes inside an instance show greyed in the Scene tab.

use super::style::{self, CHROME_BG, ROW_H, SEPARATOR};
use super::{
    CommandRequested, EditorCommand, EditorLayout, NodeSelected, TAB_H, add, node_mut, pin_panel,
    place, set_visible,
};
use crate::{Document, Shift};
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The move buttons' strip at the bottom of the Scene tab.
const FOOTER_H: f32 = 34.0;
/// Indent per tree level.
const INDENT: f32 = 14.0;

/// The left dock's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockTab {
    #[default]
    Scene,
    Library,
    Scenes,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorOutline"]
pub struct Outline {
    pub name: String,
    pub panel: NodeId,
    pub scene_tab: NodeId,
    pub library_tab: NodeId,
    /// The Scene tab's page: the scroll list and the move footer.
    pub scene_page: NodeId,
    pub scroll: NodeId,
    /// The row list, rebuilt after structural edits.
    pub list: NodeId,
    /// `(button, scene node)` per row, in outline order.
    pub rows: Vec<(NodeId, NodeId)>,
    pub footer: NodeId,
    /// `(button, move)`: Up, Down, In, Out.
    pub moves: Vec<(NodeId, Shift)>,
    /// The Add Node tab's page and its `(button, class)` list.
    pub library: NodeId,
    pub classes: NodeId,
    pub class_buttons: Vec<(NodeId, &'static str)>,
    /// The Scenes tab (the scene picker) and its page.
    pub scenes_tab: NodeId,
    pub scenes_page: NodeId,
    pub scenes_scroll: NodeId,
    /// `(button, scene path)`: open that scene.
    pub open_buttons: Vec<(NodeId, String)>,
    /// `(button, scene path)`: place an instance of it.
    pub place_buttons: Vec<(NodeId, String)>,
    pub tab: DockTab,
}

impl Outline {
    /// The dock. `scenes` are the picker's paths, relative to the
    /// game's scene folder.
    pub fn build(
        tree: &mut NodeTree,
        ui_root: NodeId,
        classes: &[&'static str],
        scenes: &[String],
        layout: &EditorLayout,
    ) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new().with_border(1.0, Some(SEPARATOR)),
        );
        // Tab strip.
        let strip = add(
            tree,
            panel,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(0.0, None)
                .with_anchors(Anchors::TOP_WIDE)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        let tabs = add(
            tree,
            strip,
            HBox::new()
                .with_padding(Margins::new(4.0, 0.0, 4.0, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let tab = |text: &str| {
            Button::new(text)
                .with_style(ButtonStyle::Tab)
                .with_min_size(Vec2::new(84.0, 0.0))
        };
        let scene_tab = add(tree, tabs, tab("Scene").with_selected(true));
        let library_tab = add(tree, tabs, tab("Add Node"));
        let scenes_tab = add(tree, tabs, tab("Scenes"));

        // Scene page.
        let scene_page = add(tree, panel, Panel::transparent());
        let scroll = add(tree, scene_page, ScrollContainer::new());
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(4.0, 4.0, 4.0, 4.0)),
        );
        let footer = add(
            tree,
            scene_page,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR)),
        );
        let bar = add(
            tree,
            footer,
            HBox::new()
                .with_spacing(2.0)
                .with_padding(Margins::new(6.0, 4.0, 6.0, 4.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        add(
            tree,
            bar,
            style::caption("Move").with_min_size(Vec2::new(42.0, 0.0)),
        );
        let moves = [
            ("↑", Shift::Up),
            ("↓", Shift::Down),
            ("→ In", Shift::In),
            ("← Out", Shift::Out),
        ]
        .into_iter()
        .map(|(text, shift)| {
            let b = Button::new(text)
                .flat()
                .with_align(Alignment::Center)
                .with_min_size(Vec2::new(32.0, 0.0));
            (add(tree, bar, b), shift)
        })
        .collect();

        // Add Node page.
        let library = add(tree, panel, Panel::transparent().hidden());
        let column = add(
            tree,
            library,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(4.0, 8.0, 4.0, 4.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        add(
            tree,
            column,
            Label::new("Add under the selected node")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, 22.0)),
        );
        let class_buttons = classes
            .iter()
            .map(|&c| {
                let b = Button::new(c)
                    .flat()
                    .with_hint("+")
                    .with_min_size(Vec2::new(0.0, ROW_H));
                (add(tree, column, b), c)
            })
            .collect();

        // Scenes page (the picker).
        let scenes_page = add(tree, panel, Panel::transparent().hidden());
        let scenes_scroll = add(tree, scenes_page, ScrollContainer::new());
        let column = add(
            tree,
            scenes_scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(4.0, 8.0, 4.0, 4.0)),
        );
        let caption = |tree: &mut NodeTree, text: &str| {
            add(
                tree,
                column,
                Label::new(text)
                    .with_size(theme.font_size_small + 1.0)
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(0.0, 22.0)),
            );
        };
        let scene_list = |tree: &mut NodeTree, hint: &str| -> Vec<(NodeId, String)> {
            scenes
                .iter()
                .map(|path| {
                    let b = Button::new(path.as_str())
                        .flat()
                        .with_hint(hint)
                        .with_min_size(Vec2::new(0.0, ROW_H));
                    (add(tree, column, b), path.clone())
                })
                .collect()
        };
        if scenes.is_empty() {
            caption(tree, "No scene folder");
        }
        caption(tree, "Open a scene");
        let open_buttons = scene_list(tree, "open");
        caption(tree, "Place an instance (then click the preview)");
        let place_buttons = scene_list(tree, "+");

        let outline = Self {
            name: "Outline".into(),
            panel,
            scene_tab,
            library_tab,
            scene_page,
            scroll,
            list,
            rows: Vec::new(),
            footer,
            moves,
            library,
            classes: column,
            class_buttons,
            scenes_tab,
            scenes_page,
            scenes_scroll,
            open_buttons,
            place_buttons,
            tab: DockTab::Scene,
        };
        outline.place(tree, layout);
        outline
    }

    /// Fit the dock and its pages to `layout`.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let r = layout.outline();
        pin_panel(tree, self.panel, r, layout.window);
        let page = Vec2::new(r.w, (r.h - TAB_H).max(0.0));
        place::<Panel>(tree, self.scene_page, Vec2::new(0.0, TAB_H), page);
        place::<Panel>(tree, self.library, Vec2::new(0.0, TAB_H), page);
        place::<Panel>(tree, self.scenes_page, Vec2::new(0.0, TAB_H), page);
        place::<ScrollContainer>(tree, self.scenes_scroll, Vec2::ZERO, page);
        let list = Vec2::new(page.x, (page.y - FOOTER_H).max(0.0));
        place::<ScrollContainer>(tree, self.scroll, Vec2::ZERO, list);
        place::<Panel>(
            tree,
            self.footer,
            Vec2::new(0.0, list.y),
            Vec2::new(page.x, FOOTER_H),
        );
    }

    /// Show the Scene or the Add Node tab.
    pub fn show_tab(&mut self, tree: &mut NodeTree, tab: DockTab) {
        self.tab = tab;
        set_visible(tree, self.scene_page, tab == DockTab::Scene);
        set_visible(tree, self.library, tab == DockTab::Library);
        set_visible(tree, self.scenes_page, tab == DockTab::Scenes);
        for (b, on) in [
            (self.scene_tab, tab == DockTab::Scene),
            (self.library_tab, tab == DockTab::Library),
            (self.scenes_tab, tab == DockTab::Scenes),
        ] {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(on);
            }
        }
    }

    pub fn is_library_open(&self) -> bool {
        self.tab == DockTab::Library
    }

    /// Mark the scene being edited in the picker's Open list, and the
    /// one armed for placing in its Place list.
    pub fn mark_scenes(&self, tree: &mut NodeTree, current: Option<&str>, placing: Option<&str>) {
        for (list, on) in [
            (&self.open_buttons, current),
            (&self.place_buttons, placing),
        ] {
            for (b, path) in list {
                if let Some(b) = node_mut::<Button>(tree, *b) {
                    let sel = on == Some(path.as_str());
                    if b.selected != sel {
                        b.set_selected(sel);
                    }
                }
            }
        }
    }

    /// Replace the rows with one per live node.
    pub fn rebuild(&mut self, ctx: &mut NodeContext, doc: &Document, selected: Option<NodeId>) {
        for &(button, _) in &self.rows {
            ctx.despawn(button);
        }
        self.rows = doc
            .outline()
            .iter()
            .map(|row| {
                let name = doc.tree().get(row.id).map_or("?", |n| n.name());
                // An instance root shows its scene's file; what is inside
                // an instance is greyed (locked, ADR-060).
                let hint = match &row.instance {
                    Some(path) => path.rsplit('/').next().unwrap_or(path).to_string(),
                    None => doc.class_of(row.id).unwrap_or("").to_string(),
                };
                let b = Button::new(name)
                    .flat()
                    .with_hint(hint)
                    .with_indent(row.depth as f32 * INDENT)
                    .with_selected(selected == Some(row.id))
                    .with_min_size(Vec2::new(0.0, ROW_H));
                let b = if row.locked { b.disabled() } else { b };
                (ctx.spawn_child(self.list, b), row.id)
            })
            .collect();
    }

    /// Update the selection and names in place.
    pub fn refresh(&self, tree: &mut NodeTree, doc: &Document, selected: Option<NodeId>) {
        for &(button, node) in &self.rows {
            let name = doc
                .tree()
                .get(node)
                .map_or_else(String::new, |n| n.name().to_string());
            if let Some(b) = node_mut::<Button>(tree, button) {
                if b.text != name {
                    b.set_text(name);
                }
                b.set_selected(selected == Some(node));
            }
        }
    }

    /// Grey the move buttons without a selection or while playing.
    pub fn set_moves_enabled(&self, tree: &mut NodeTree, on: bool) {
        for &(b, _) in &self.moves {
            if let Some(b) = node_mut::<Button>(tree, b)
                && b.is_disabled() == on
            {
                b.set_disabled(!on);
            }
        }
    }
}

impl ember_scene::Node for Outline {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut outline) = node_mut::<Outline>(ctx.tree(), me).cloned() else {
                return;
            };
            let tab = [
                (outline.scene_tab, DockTab::Scene),
                (outline.library_tab, DockTab::Library),
                (outline.scenes_tab, DockTab::Scenes),
            ]
            .into_iter()
            .find(|(b, _)| *b == ev.button);
            if let Some((_, tab)) = tab {
                outline.show_tab(ctx.tree(), tab);
                if let Some(slot) = node_mut::<Outline>(ctx.tree(), me) {
                    slot.tab = outline.tab;
                }
            } else if let Some(&(_, node)) = outline.rows.iter().find(|(b, _)| *b == ev.button) {
                ctx.emit(NodeSelected { sender: me, node });
            } else if let Some(&(_, shift)) = outline.moves.iter().find(|(b, _)| *b == ev.button) {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Shift(shift),
                });
            } else if let Some(&(_, class)) =
                outline.class_buttons.iter().find(|(b, _)| *b == ev.button)
            {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Add(class),
                });
            } else if let Some((_, path)) =
                outline.open_buttons.iter().find(|(b, _)| *b == ev.button)
            {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::OpenScene(path.clone()),
                });
            } else if let Some((_, path)) =
                outline.place_buttons.iter().find(|(b, _)| *b == ev.button)
            {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::PlaceInstance(path.clone()),
                });
            }
        });
    }
}
