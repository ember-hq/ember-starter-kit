//! Project > Project Settings… (v0.3 E6, ADR-076): a dialog over the
//! window with two pages.
//!
//! * **General**: the game's name, version, first scene, window size,
//!   canvas (empty = none) and whether the window resizes.
//! * **Input Map**: one row per action (`game.eproject`'s `actions`
//!   file): its bindings, "+ Key" and "+ Pad" (the next key or gamepad
//!   button pressed is added; Escape stops listening), Clear and ×;
//!   a field and Add for a new action.
//!
//! Save writes `game.eproject` and the action map with their comments
//! kept (`crate::settings`). `EditorApp` holds the draft; this panel
//! shows it and turns clicks into `CommandRequested`.

use super::style::{self, OVERLAY, POPUP_BG, ROW_H, SEPARATOR};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, node_mut, place, set_label,
    set_visible,
};
use crate::settings::binding_text;
use ember_assets::project::Project;
use ember_input::ActionMap;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The dialog's width.
pub const SETTINGS_W: f32 = 620.0;
/// The Input Map page's list height.
const LIST_H: f32 = 300.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Input,
}

/// What the next press is bound as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    Key,
    Pad,
}

/// One action row's buttons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionRow {
    pub key: NodeId,
    pub pad: NodeId,
    pub clear: NodeId,
    pub remove: NodeId,
    pub bindings: NodeId,
}

/// The General page's fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fields {
    pub name: NodeId,
    pub version: NodeId,
    pub main_scene: NodeId,
    pub width: NodeId,
    pub height: NodeId,
    pub canvas_w: NodeId,
    pub canvas_h: NodeId,
    pub resizable: NodeId,
}

/// The General page's texts, as typed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Typed {
    pub name: String,
    pub version: String,
    pub main_scene: String,
    pub width: String,
    pub height: String,
    pub canvas_w: String,
    pub canvas_h: String,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorSettings"]
pub struct SettingsPanel {
    pub name: String,
    /// The dimming overlay (takes every click while open).
    pub overlay: NodeId,
    pub card: NodeId,
    pub general_tab: NodeId,
    pub input_tab: NodeId,
    pub general: NodeId,
    pub input: NodeId,
    pub fields: Fields,
    pub list: NodeId,
    pub rows: Vec<ActionRow>,
    pub entries: Vec<NodeId>,
    pub new_action: NodeId,
    pub add_action: NodeId,
    pub note: NodeId,
    pub save: NodeId,
    pub cancel: NodeId,
    /// The actions as last listed, and which one listens.
    pub shown: Option<(ActionMap, Option<(usize, Listen)>)>,
    pub page: SettingsPage,
}

fn field(tree: &mut NodeTree, row: NodeId, w: f32) -> NodeId {
    add(
        tree,
        row,
        TextInput::new().with_min_size(Vec2::new(w, ROW_H + 2.0)),
    )
}

fn caption(tree: &mut NodeTree, row: NodeId, text: &str) {
    let theme = style::theme();
    add(
        tree,
        row,
        Label::new(text)
            .with_color(theme.text_dim)
            .with_min_size(Vec2::new(130.0, ROW_H + 2.0)),
    );
}

impl SettingsPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let overlay = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(OVERLAY)
                .with_border(0.0, None)
                .with_anchors(Anchors::FULL_RECT)
                .blocking()
                .hidden(),
        );
        let card = add(
            tree,
            overlay,
            Panel::new()
                .with_background(POPUP_BG)
                .with_border(1.0, Some(SEPARATOR))
                .with_padding(Margins::all(16.0))
                .with_min_size(Vec2::new(SETTINGS_W, 0.0)),
        );
        let column = add(tree, card, VBox::new().with_spacing(8.0));
        let head = add(tree, column, HBox::new().with_spacing(4.0));
        add(
            tree,
            head,
            Label::new("Project Settings")
                .with_size(theme.font_size_large + 2.0)
                .expanding(),
        );
        let tab = |text: &str| {
            Button::new(text)
                .with_style(ButtonStyle::Tab)
                .with_min_size(Vec2::new(96.0, ROW_H + 2.0))
        };
        let general_tab = add(tree, head, tab("General").with_selected(true));
        let input_tab = add(tree, head, tab("Input Map"));

        // General.
        let general = add(tree, column, VBox::new().with_spacing(6.0));
        let row = |tree: &mut NodeTree| add(tree, general, HBox::new().with_spacing(6.0));
        let r = row(tree);
        caption(tree, r, "Name");
        let name = field(tree, r, 300.0);
        let r = row(tree);
        caption(tree, r, "Version");
        let version = field(tree, r, 120.0);
        let r = row(tree);
        caption(tree, r, "First scene");
        let main_scene = field(tree, r, 300.0);
        let r = row(tree);
        caption(tree, r, "Window");
        let width = field(tree, r, 70.0);
        add(
            tree,
            r,
            Label::new("×").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );
        let height = field(tree, r, 70.0);
        let resizable = add(
            tree,
            r,
            Button::new("Resizable")
                .flat()
                .with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );
        let r = row(tree);
        caption(tree, r, "Canvas");
        let canvas_w = field(tree, r, 70.0);
        add(
            tree,
            r,
            Label::new("×").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );
        let canvas_h = field(tree, r, 70.0);
        add(
            tree,
            r,
            Label::new("empty: draw at the window's size")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );

        // Input Map.
        let input = add(tree, column, VBox::new().with_spacing(6.0));
        let scroll = add(
            tree,
            input,
            ScrollContainer::new().with_min_size(Vec2::new(0.0, LIST_H)),
        );
        let list = add(tree, scroll, VBox::new().with_spacing(2.0));
        let r = add(tree, input, HBox::new().with_spacing(6.0));
        let new_action = add(
            tree,
            r,
            TextInput::new()
                .with_placeholder("new action, like jump")
                .with_min_size(Vec2::new(220.0, ROW_H + 2.0)),
        );
        let add_action = add(
            tree,
            r,
            Button::new("Add action").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );

        let note = add(
            tree,
            column,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let foot = add(tree, column, HBox::new().with_spacing(8.0));
        style::spacer(tree, foot);
        let cancel = add(tree, foot, Button::new("Cancel"));
        let save = add(
            tree,
            foot,
            Button::new("Save").with_style(ButtonStyle::Accent),
        );
        set_visible(tree, input, false);
        let panel = Self {
            name: "Settings".into(),
            overlay,
            card,
            general_tab,
            input_tab,
            general,
            input,
            fields: Fields {
                name,
                version,
                main_scene,
                width,
                height,
                canvas_w,
                canvas_h,
                resizable,
            },
            list,
            rows: Vec::new(),
            entries: Vec::new(),
            new_action,
            add_action,
            note,
            save,
            cancel,
            shown: None,
            page: SettingsPage::General,
        };
        panel.place(tree, layout);
        panel
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let at = layout.dialog_at(SETTINGS_W);
        let at = Vec2::new(at.x, (at.y - 120.0).max(layout.window.y * 0.08));
        place::<Panel>(tree, self.card, at, Vec2::new(SETTINGS_W, 0.0));
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.overlay)
    }

    /// Open on `project`'s values (General page).
    pub fn open(&mut self, tree: &mut NodeTree, project: &Project) {
        set_visible(tree, self.overlay, true);
        let w = &project.window;
        let (cw, ch) = w
            .virtual_resolution
            .map_or((String::new(), String::new()), |(a, b)| {
                (a.to_string(), b.to_string())
            });
        for (id, text) in [
            (self.fields.name, project.name.clone()),
            (self.fields.version, project.version.clone()),
            (self.fields.main_scene, project.main_scene.clone()),
            (self.fields.width, w.width.to_string()),
            (self.fields.height, w.height.to_string()),
            (self.fields.canvas_w, cw),
            (self.fields.canvas_h, ch),
        ] {
            if let Some(f) = node_mut::<TextInput>(tree, id) {
                f.set_text(text);
            }
        }
        self.shown = None;
        self.show_page(tree, SettingsPage::General);
    }

    pub fn close(&mut self, tree: &mut NodeTree) {
        set_visible(tree, self.overlay, false);
    }

    pub fn show_page(&mut self, tree: &mut NodeTree, page: SettingsPage) {
        self.page = page;
        set_visible(tree, self.general, page == SettingsPage::General);
        set_visible(tree, self.input, page == SettingsPage::Input);
        for (tab, on) in [
            (self.general_tab, page == SettingsPage::General),
            (self.input_tab, page == SettingsPage::Input),
        ] {
            if let Some(b) = node_mut::<Button>(tree, tab) {
                b.set_selected(on);
            }
        }
    }

    /// The General page's texts.
    pub fn typed(&self, tree: &NodeTree) -> Typed {
        let get = |id: NodeId| {
            tree.get_as::<TextInput>(id)
                .map(|f| f.text().trim().to_string())
                .unwrap_or_default()
        };
        let f = self.fields;
        Typed {
            name: get(f.name),
            version: get(f.version),
            main_scene: get(f.main_scene),
            width: get(f.width),
            height: get(f.height),
            canvas_w: get(f.canvas_w),
            canvas_h: get(f.canvas_h),
        }
    }

    /// Show the draft: the resizable toggle, the action rows (rebuilt
    /// when the map or the listening row changed), and `note`.
    pub fn sync(
        &mut self,
        ctx: &mut NodeContext,
        resizable: bool,
        actions: Option<&ActionMap>,
        listening: Option<(usize, Listen)>,
        note: &str,
    ) {
        let tree = ctx.tree();
        if let Some(b) = node_mut::<Button>(tree, self.fields.resizable) {
            b.set_selected(resizable);
        }
        set_label(tree, self.note, note);
        let now = actions.map(|a| (a.clone(), listening));
        if now == self.shown {
            return;
        }
        for &e in &self.entries {
            ctx.despawn(e);
        }
        self.entries.clear();
        self.rows.clear();
        let theme = style::theme();
        let Some(map) = actions else {
            let l = ctx.spawn_child(
                self.list,
                Label::new("The game has no action map: Add action makes actions.ron")
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(0.0, ROW_H)),
            );
            self.entries.push(l);
            self.shown = now;
            return;
        };
        for (i, a) in map.actions.iter().enumerate() {
            let row = ctx.spawn_child(self.list, HBox::new().with_spacing(4.0));
            ctx.spawn_child(
                row,
                Label::new(a.name.as_str()).with_min_size(Vec2::new(110.0, ROW_H + 2.0)),
            );
            let text = match listening {
                Some((at, Listen::Key)) if at == i => "press a key… (Esc stops)".to_string(),
                Some((at, Listen::Pad)) if at == i => {
                    "press a gamepad button… (Esc stops)".to_string()
                }
                _ => binding_text(a),
            };
            let bindings = ctx.spawn_child(
                row,
                Label::new(text)
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
                    .expanding(),
            );
            let button = |ctx: &mut NodeContext, text: &str| {
                ctx.spawn_child(
                    row,
                    Button::new(text)
                        .flat()
                        .with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
                )
            };
            let key = button(ctx, "+ Key");
            let pad = button(ctx, "+ Pad");
            let clear = button(ctx, "Clear");
            let remove = button(ctx, "×");
            self.entries.push(row);
            self.rows.push(ActionRow {
                key,
                pad,
                clear,
                remove,
                bindings,
            });
        }
        self.shown = now;
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&mut self, tree: &mut NodeTree, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if button == self.general_tab {
            self.show_page(tree, SettingsPage::General);
            return None;
        }
        if button == self.input_tab {
            self.show_page(tree, SettingsPage::Input);
            return None;
        }
        for (i, r) in self.rows.iter().enumerate() {
            let command = match button {
                b if b == r.key => C::ListenAction(i, Listen::Key),
                b if b == r.pad => C::ListenAction(i, Listen::Pad),
                b if b == r.clear => C::ClearAction(i),
                b if b == r.remove => C::RemoveAction(i),
                _ => continue,
            };
            return Some(command);
        }
        if button == self.add_action {
            let name = tree
                .get_as::<TextInput>(self.new_action)
                .map(|f| f.text().trim().to_string())
                .unwrap_or_default();
            if let Some(f) = node_mut::<TextInput>(tree, self.new_action) {
                f.set_text("");
            }
            return Some(C::AddAction(name));
        }
        [
            (self.fields.resizable, C::ToggleResizable),
            (self.save, C::SaveSettings),
            (self.cancel, C::CloseSettings),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

impl ember_scene::Node for SettingsPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<SettingsPanel>(me).cloned() else {
                return;
            };
            let command = panel.on_click(ctx.tree(), ev.button);
            if let Some(slot) = node_mut::<SettingsPanel>(ctx.tree(), me) {
                *slot = panel;
            }
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<SettingsPanel>(me).cloned() else {
                return;
            };
            if ev.input != panel.new_action {
                return;
            }
            let command = panel.on_click(ctx.tree(), panel.add_action);
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }
}
