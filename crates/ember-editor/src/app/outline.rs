//! The left dock, with two tabs:
//!
//! - **Scene**: the node tree, one flat row per node (indented by
//!   depth, its class dim on the right, the selection highlighted),
//!   rebuilt after structural edits. A footer moves the selection
//!   (`Document::shift`, one undoable `Reparent` each).
//! - **Add Node**: the classes the game registers; a click adds one
//!   under the selection (or the root), then the Scene tab comes back.
//! - **Project** (E2, ADR-072; it replaces v0.2's Scenes picker): the
//!   game's folder as a tree, with the selected file's details and
//!   actions ([`ProjectTab`]). A scene opens (a second click, or Open),
//!   or is placed as an instance (Place, or dragged onto the preview,
//!   ADR-060). Nodes inside an instance show greyed in the Scene tab.

use super::project_tab::{ClickResult, ProjectTab};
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
use std::path::PathBuf;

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
    Project,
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
    pub library_scroll: NodeId,
    pub classes: NodeId,
    pub class_buttons: Vec<(NodeId, &'static str)>,
    /// The Project tab's button and page.
    pub project_tab: NodeId,
    pub project: ProjectTab,
    pub ui_root: NodeId,
    pub tab: DockTab,
}

impl Outline {
    /// The dock. The Project tab lists `files_root` (the project
    /// folder, else the scene folder).
    pub fn build(
        tree: &mut NodeTree,
        ui_root: NodeId,
        classes: &[(&'static str, Vec<&'static str>)],
        files_root: Option<PathBuf>,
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
        let project_tab = add(tree, tabs, tab("Project"));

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

        // Add Node page: the classes by group (ADR-069), scrolled.
        let library = add(tree, panel, Panel::transparent().hidden());
        let library_scroll = add(tree, library, ScrollContainer::new());
        let class_column = add(
            tree,
            library_scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(4.0, 8.0, 4.0, 4.0)),
        );
        add(
            tree,
            class_column,
            Label::new("Add under the selected node")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, 22.0)),
        );
        let mut class_buttons = Vec::new();
        for (group, names) in classes {
            add(
                tree,
                class_column,
                Label::new(*group)
                    .with_size(theme.font_size_small)
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(0.0, 20.0)),
            );
            for &c in names {
                let b = Button::new(c)
                    .flat()
                    .with_hint("+")
                    .with_min_size(Vec2::new(0.0, ROW_H));
                class_buttons.push((add(tree, class_column, b), c));
            }
        }

        let project = ProjectTab::build(tree, panel, files_root);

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
            library_scroll,
            classes: class_column,
            class_buttons,
            project_tab,
            project,
            ui_root,
            tab: DockTab::Scene,
        };
        let mut outline = outline;
        outline.place(tree, layout);
        outline
    }

    /// Fit the dock and its pages to `layout`.
    pub fn place(&mut self, tree: &mut NodeTree, layout: &EditorLayout) {
        let r = layout.outline();
        pin_panel(tree, self.panel, r, layout.window);
        let page = Vec2::new(r.w, (r.h - TAB_H).max(0.0));
        place::<Panel>(tree, self.scene_page, Vec2::new(0.0, TAB_H), page);
        place::<Panel>(tree, self.library, Vec2::new(0.0, TAB_H), page);
        self.project.place(tree, TAB_H, page);
        place::<ScrollContainer>(tree, self.library_scroll, Vec2::ZERO, page);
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
        set_visible(tree, self.project.page, tab == DockTab::Project);
        for (b, on) in [
            (self.scene_tab, tab == DockTab::Scene),
            (self.library_tab, tab == DockTab::Library),
            (self.project_tab, tab == DockTab::Project),
        ] {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(on);
            }
        }
    }

    pub fn is_library_open(&self) -> bool {
        self.tab == DockTab::Library
    }

    /// Mark the scene being edited and the one armed for placing in
    /// the Project tab, and its selection.
    pub fn mark_scenes(
        &mut self,
        tree: &mut NodeTree,
        current: Option<&str>,
        placing: Option<&str>,
    ) {
        self.project.current = current.map(str::to_string);
        self.project.placing = placing.map(str::to_string);
        self.project.mark(tree);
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

/// Store `outline` back as the dock node `me`.
fn store(ctx: &mut NodeContext, me: NodeId, outline: Outline) {
    if let Some(slot) = node_mut::<Outline>(ctx.tree(), me) {
        *slot = outline;
    }
}

impl ember_scene::Node for Outline {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut outline) = node_mut::<Outline>(ctx.tree(), me).cloned() else {
                return;
            };
            let command = outline.project.submit(ctx.tree(), ev.input);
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
            let ui_root = outline.ui_root;
            match outline.project.click(ctx.tree(), ui_root, ev.button) {
                Some(ClickResult::Rebuild) => {
                    outline.project.rebuild(ctx);
                    outline.project.mark(ctx.tree());
                    store(ctx, me, outline);
                    return;
                }
                Some(ClickResult::Send(command)) => {
                    outline.project.mark(ctx.tree());
                    store(ctx, me, outline);
                    ctx.emit(CommandRequested {
                        sender: me,
                        command,
                    });
                    return;
                }
                None => store(ctx, me, outline.clone()),
            }
            let tab = [
                (outline.scene_tab, DockTab::Scene),
                (outline.library_tab, DockTab::Library),
                (outline.project_tab, DockTab::Project),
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
            }
        });
    }
}
