//! The script view (v0.3 E5, ADR-075): Luau files edited in the
//! editor, over the preview area, behind the toolbar's Script tab.
//!
//! One tab per open file (an unsaved one reads `name •`, × closes it),
//! a Find field, Save, Reload and "Open outside" (the system's editor
//! for `.luau`), the code in a [`TextEdit`], and the first error the
//! script's compile reports under it, its line underlined. The files
//! themselves are held by `EditorApp` (`scripts`); this panel shows
//! them and turns clicks into `CommandRequested`.

use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, node_mut, pin_panel, set_label,
    set_visible,
};
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// A tab's text: the file name, `•` while unsaved.
pub fn tab_text(path: &str, dirty: bool) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if dirty {
        format!("{name} •")
    } else {
        name.to_string()
    }
}

/// What the tab row shows: `(path, unsaved)` per open file, and the
/// current one.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tabs {
    pub files: Vec<(String, bool)>,
    pub current: usize,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorScriptPanel"]
pub struct ScriptPanel {
    pub name: String,
    pub panel: NodeId,
    /// The row of file tabs, rebuilt when the open files change.
    pub tab_row: NodeId,
    /// `(tab button, close button)` per open file.
    pub tabs: Vec<(NodeId, NodeId)>,
    /// What each tab entry was spawned as.
    pub entries: Vec<NodeId>,
    pub find: NodeId,
    pub find_next: NodeId,
    pub save: NodeId,
    pub reload: NodeId,
    pub external: NodeId,
    pub editor: NodeId,
    pub error: NodeId,
    /// The tabs as last shown.
    pub shown: Tabs,
}

impl ScriptPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(style::palette().chrome)
                .with_border(1.0, Some(style::palette().line))
                .with_padding(Margins::new(space::SM, space::XS, space::SM, space::SM)),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        let bar = add(tree, column, HBox::new().with_spacing(space::INLINE_GAP));
        let tab_row = add(tree, bar, HBox::new().with_spacing(space::XXS).expanding());
        let find = add(
            tree,
            bar,
            TextInput::new()
                .with_placeholder("Find")
                .with_min_size(Vec2::new(120.0, CONTROL_H)),
        );
        let small = |text: &str| {
            Button::new(text)
                .flat()
                .with_min_size(Vec2::new(0.0, CONTROL_H))
        };
        let find_next = add(tree, bar, small("Next"));
        let save = add(tree, bar, small("Save").with_hint(style::command_key("S")));
        let reload = add(tree, bar, small("Reload"));
        let external = add(tree, bar, small("Open outside"));
        let editor = add(
            tree,
            column,
            TextEdit::new()
                .with_min_size(Vec2::new(0.0, 60.0))
                .expanding(),
        );
        let error = add(
            tree,
            column,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(style::palette().error)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        set_visible(tree, panel, false);
        let view = Self {
            name: "ScriptPanel".into(),
            panel,
            tab_row,
            tabs: Vec::new(),
            entries: Vec::new(),
            find,
            find_next,
            save,
            reload,
            external,
            editor,
            error,
            shown: Tabs::default(),
        };
        view.place(tree, layout);
        view
    }

    /// Cover the preview.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, layout.preview(), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show or hide the view; with `tabs`, rebuild the tab row when the
    /// files or their unsaved marks changed; `error` under the code.
    pub fn show(&mut self, ctx: &mut NodeContext, open: bool, tabs: &Tabs, error: &str) {
        set_visible(ctx.tree(), self.panel, open);
        set_label(ctx.tree(), self.error, error);
        if *tabs == self.shown {
            return;
        }
        for &e in &self.entries {
            ctx.despawn(e);
        }
        self.entries.clear();
        self.tabs.clear();
        for (i, (path, dirty)) in tabs.files.iter().enumerate() {
            let entry = ctx.spawn_child(self.tab_row, HBox::new());
            let tab = ctx.spawn_child(
                entry,
                Button::new(tab_text(path, *dirty))
                    .with_style(ButtonStyle::Tab)
                    .with_selected(i == tabs.current)
                    .with_min_size(Vec2::new(0.0, CONTROL_H)),
            );
            let close = ctx.spawn_child(
                entry,
                Button::new("×")
                    .flat()
                    .with_min_size(Vec2::new(space::XL, CONTROL_H)),
            );
            self.entries.push(entry);
            self.tabs.push((tab, close));
        }
        self.shown = tabs.clone();
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&self, tree: &NodeTree, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(i) = self.tabs.iter().position(|(t, _)| *t == button) {
            return Some(C::ScriptTab(i));
        }
        if let Some(i) = self.tabs.iter().position(|(_, c)| *c == button) {
            return Some(C::CloseScript(i));
        }
        if button == self.find_next {
            let text = tree
                .get_as::<TextInput>(self.find)
                .map(|f| f.text().to_string())
                .unwrap_or_default();
            return Some(C::FindInScript(text));
        }
        [
            (self.save, C::SaveScript),
            (self.reload, C::ReloadScript),
            (self.external, C::ExternalScript),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

impl ember_scene::Node for ScriptPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<ScriptPanel>(me)
                .cloned()
                .and_then(|v| v.on_click(ctx.tree(), ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = node_mut::<ScriptPanel>(ctx.tree(), me).is_some_and(|v| v.find == ev.input);
            if ours {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::FindInScript(ev.text.clone()),
                });
            }
        });
    }
}
