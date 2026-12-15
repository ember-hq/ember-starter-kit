//! The inspector (right dock): a tab header, the selected node's card
//! (its name, editable — Enter or Rename renames it — and its class),
//! then one typed editor row per exported property, in a
//! `ScrollContainer` (no row cap). Rows are rebuilt when
//! the selection or its property list changes, and updated in place
//! after an edit (so a focused field keeps its focus).
//!
//! | value | editor |
//! |---|---|
//! | `bool` | a toggle `Button` |
//! | `#[export(enum)]` (ADR-049) | a `Button` cycling the names |
//! | `Int`, `Float`, text | one `TextInput` |
//! | `Vec2` | two `TextInput`s (x, y) |
//! | `Color` | a swatch and four `TextInput`s (r, g, b, a) |

use super::style::{self, CHROME_BG, ROW_H, SEPARATOR};
use super::{
    CommandRequested, Edit, EditorCommand, EditorLayout, PropertyEdited, TAB_H, add, node_mut,
    pin_panel, place, set_button, set_field, set_label, set_visible,
};
use crate::{Document, value};
use ember_core::{Color, Variant};
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree, PropertyHint};
use ember_ui::prelude::*;
use glam::Vec2;

const KEY_W: f32 = 78.0;
const PAD: f32 = 10.0;
/// The node card under the tab strip: name row, class, caption.
const CARD_H: f32 = 92.0;
const SWATCH: f32 = 16.0;

/// One property row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: &'static str,
    /// The `HBox` holding the row.
    pub row: NodeId,
    pub label: NodeId,
    pub editor: RowEditor,
    /// The value shown, as last read from the document.
    pub value: Variant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowEditor {
    /// `bool`: a click flips it.
    Toggle(NodeId),
    /// An enum: a click picks the next name.
    Cycle(NodeId, &'static [&'static str]),
    /// One field per part (see `value::components`), plus a swatch for
    /// colours. Enter in field `i` sets part `i`.
    Fields {
        fields: Vec<NodeId>,
        swatch: Option<NodeId>,
    },
}

/// The editor kind a value gets; rows are reused only when it matches.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Toggle,
    Cycle,
    Fields(usize),
}

fn kind_of(v: &Variant, hint: PropertyHint) -> Kind {
    match (v, hint) {
        (Variant::String(_), PropertyHint::Enum(_)) => Kind::Cycle,
        (Variant::Bool(_), _) => Kind::Toggle,
        (v, _) => Kind::Fields(value::components(v).len()),
    }
}

fn kind(editor: &RowEditor) -> Kind {
    match editor {
        RowEditor::Toggle(_) => Kind::Toggle,
        RowEditor::Cycle(..) => Kind::Cycle,
        RowEditor::Fields { fields, .. } => Kind::Fields(fields.len()),
    }
}

fn toggle_text(v: &Variant) -> &'static str {
    if v.as_bool() == Some(true) {
        "✓  true"
    } else {
        "false"
    }
}

fn cycle_text(v: &Variant) -> String {
    format!("{}  ›", v.as_str().unwrap_or(""))
}

/// Properties shown under "Transform"; the rest under the class name.
const TRANSFORM_KEYS: &[&str] = &["position", "rotation", "scale", "z", "visible"];

/// Properties that name a project file, and the kind the picker lists.
pub const RESOURCE_KEYS: &[(&str, crate::files::FileKind)] = &[
    ("texture", crate::files::FileKind::Image),
    ("font", crate::files::FileKind::Font),
    ("stream", crate::files::FileKind::Sound),
    ("frames", crate::files::FileKind::Sprites),
    ("tile_set", crate::files::FileKind::TileSet),
];

/// What the inspector shows beyond the node's own properties (E4),
/// worked out by `EditorApp` each sync.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// An instance root's properties that differ from its scene's.
    pub overridden: Vec<&'static str>,
    /// The node can take a script and groups (not inside an instance).
    pub editable: bool,
    pub script: Option<ScriptView>,
    pub groups: Vec<String>,
    /// The signals the node can emit, each with its connections
    /// (index in the scene's list, "→ Target.method").
    pub signals: Vec<(String, Vec<(usize, String)>)>,
    /// Connections that call this node ("Timer.timeout → open").
    pub incoming: Vec<(usize, String)>,
}

/// The selected node's script, as the inspector shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptView {
    pub path: String,
    /// `(key, value shown, set by the scene)`, by name.
    pub exports: Vec<(String, Variant, bool)>,
    /// Why the exports could not be read.
    pub error: Option<String>,
}

/// What a click on one of the inspector's E4 buttons asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Reset(&'static str),
    Pick(&'static str),
    Attach,
    Detach,
    Open,
    ResetExport(String),
    ToggleExport(String),
    RemoveGroup(String),
    AddGroup,
    Disconnect(usize),
    Connect(String),
}

/// What the picker chooses for.
#[derive(Clone, Debug, PartialEq)]
pub enum PickFor {
    Property(&'static str),
    Script,
}

/// The Connect form: a signal of the selection, a target node and one
/// of its script's functions.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectForm {
    pub signal: String,
    /// Nodes with a script, by path, with their functions.
    pub targets: Vec<(NodeId, String, Vec<String>)>,
    pub target: usize,
    pub method: usize,
}

/// The inspector's two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Properties,
    Signals,
}

/// "+ New script" in the script picker.
pub const NEW_SCRIPT: &str = "+ New script";

#[derive(Node, Clone, Debug)]
#[class_name = "EditorInspector"]
pub struct Inspector {
    pub name: String,
    pub panel: NodeId,
    /// The selection's class ("No node selected" without one).
    pub header: NodeId,
    /// The node card (name field, class) shown with a selection.
    pub card: NodeId,
    /// The selection's name; Enter (or `rename`) renames it.
    pub name_input: NodeId,
    pub rename: NodeId,
    /// "Select a node…" shown without a selection.
    pub empty: NodeId,
    /// The `VBox` inside the `ScrollContainer` that holds the rows.
    pub list: NodeId,
    pub scroll: NodeId,
    /// The node the rows show.
    pub node: Option<NodeId>,
    pub rows: Vec<Row>,
    /// Section captions among the rows ("Transform", the class).
    pub captions: Vec<NodeId>,
    /// Reset (×) and pick (…) buttons inside the rows.
    pub row_actions: Vec<(NodeId, Action)>,
    /// The Script and Groups sections, after the rows.
    pub extras: Vec<NodeId>,
    pub extra_actions: Vec<(NodeId, Action)>,
    /// `(field, export key, value)`: Enter sets the export.
    pub export_fields: Vec<(NodeId, String, Variant)>,
    pub group_field: Option<NodeId>,
    /// What the sections show (rebuilt when it changes).
    pub shown: Extras,
    pub page: Page,
    pub props_tab: NodeId,
    pub signals_tab: NodeId,
    /// The Signals page.
    pub signals_scroll: NodeId,
    pub signals_list: NodeId,
    pub signal_nodes: Vec<NodeId>,
    pub signal_actions: Vec<(NodeId, Action)>,
    /// The picker (resource files, scripts) and the Connect form, at
    /// the bottom of the dock.
    pub picker_box: NodeId,
    pub picker_title: NodeId,
    pub picker_scroll: NodeId,
    pub picker_list: NodeId,
    pub picker_cancel: NodeId,
    pub picking: Option<PickFor>,
    pub picker_items: Vec<(NodeId, String)>,
    pub connect_box: NodeId,
    pub connect_title: NodeId,
    pub connect_target: NodeId,
    pub connect_method: NodeId,
    pub connect_ok: NodeId,
    pub connect_cancel: NodeId,
    pub connecting: Option<ConnectForm>,
    /// The layout from the last sheet opened, to place the dock again
    /// when it closes.
    pub layout: EditorLayout,
}

/// The picker's and the Connect form's height.
const SHEET_H: f32 = 230.0;

impl Inspector {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new().with_border(1.0, Some(SEPARATOR)),
        );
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
        let props_tab = add(
            tree,
            tabs,
            Button::new("Inspector")
                .with_style(ButtonStyle::Tab)
                .with_selected(true)
                .with_min_size(Vec2::new(96.0, 0.0)),
        );
        let signals_tab = add(
            tree,
            tabs,
            Button::new("Signals")
                .with_style(ButtonStyle::Tab)
                .with_min_size(Vec2::new(84.0, 0.0)),
        );
        // The node card.
        let card = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(6.0)
                .with_padding(Margins::new(PAD, PAD, PAD, 0.0))
                .with_offset(Vec2::new(0.0, TAB_H)),
        );
        let name_row = add(tree, card, HBox::new().with_spacing(6.0));
        let name_input = add(
            tree,
            name_row,
            TextInput::new()
                .with_placeholder("name")
                .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
                .expanding(),
        );
        let rename = add(
            tree,
            name_row,
            Button::new("Rename").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );
        let header = add(
            tree,
            card,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim),
        );
        let caption_row = add(tree, card, VBox::new().with_spacing(4.0));
        style::separator(tree, caption_row, false);
        add(tree, caption_row, style::caption("Properties"));
        // Shown without a selection.
        let empty = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(6.0)
                .with_padding(Margins::all(16.0))
                .with_offset(Vec2::new(0.0, TAB_H + 8.0)),
        );
        add(
            tree,
            empty,
            Label::new("No node selected").with_size(theme.font_size_large),
        );
        add(
            tree,
            empty,
            Label::new("Click a node in the scene or the tree.").with_color(theme.text_dim),
        );
        let scroll = add(
            tree,
            panel,
            ScrollContainer::new().with_offset(Vec2::new(0.0, TAB_H + CARD_H)),
        );
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(4.0)
                .with_padding(Margins::new(PAD, 2.0, PAD, PAD)),
        );
        let signals_scroll = add(
            tree,
            panel,
            ScrollContainer::new()
                .with_offset(Vec2::new(0.0, TAB_H))
                .hidden(),
        );
        let signals_list = add(
            tree,
            signals_scroll,
            VBox::new()
                .with_spacing(4.0)
                .with_padding(Margins::new(PAD, PAD, PAD, PAD)),
        );
        let sheet = |tree: &mut NodeTree| {
            add(
                tree,
                panel,
                Panel::new()
                    .with_background(style::POPUP_BG)
                    .with_border(1.0, Some(SEPARATOR))
                    .hidden(),
            )
        };
        let picker_box = sheet(tree);
        let picker_column = add(
            tree,
            picker_box,
            VBox::new()
                .with_spacing(4.0)
                .with_padding(Margins::all(8.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let picker_head = add(tree, picker_column, HBox::new().with_spacing(4.0));
        let picker_title = add(
            tree,
            picker_head,
            Label::new("")
                .with_min_size(Vec2::new(0.0, ROW_H))
                .expanding(),
        );
        let picker_cancel = add(tree, picker_head, Button::new("Cancel"));
        let picker_scroll = add(
            tree,
            picker_column,
            ScrollContainer::new().with_min_size(Vec2::new(0.0, SHEET_H - 50.0)),
        );
        let picker_list = add(tree, picker_scroll, VBox::new().with_spacing(2.0));
        let connect_box = sheet(tree);
        let connect_column = add(
            tree,
            connect_box,
            VBox::new()
                .with_spacing(6.0)
                .with_padding(Margins::all(8.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let connect_title = add(tree, connect_column, Label::new(""));
        add(tree, connect_column, style::caption("Call, on the node"));
        let connect_target = add(
            tree,
            connect_column,
            Button::new("").with_align(Alignment::Left),
        );
        add(tree, connect_column, style::caption("its function"));
        let connect_method = add(
            tree,
            connect_column,
            Button::new("").with_align(Alignment::Left),
        );
        let connect_row = add(tree, connect_column, HBox::new().with_spacing(4.0));
        let connect_cancel = add(tree, connect_row, Button::new("Cancel").expanding());
        let connect_ok = add(
            tree,
            connect_row,
            Button::new("Connect")
                .with_style(ButtonStyle::Accent)
                .expanding(),
        );
        let inspector = Self {
            name: "Inspector".into(),
            panel,
            header,
            card,
            name_input,
            rename,
            empty,
            list,
            scroll,
            node: None,
            rows: Vec::new(),
            captions: Vec::new(),
            row_actions: Vec::new(),
            extras: Vec::new(),
            extra_actions: Vec::new(),
            export_fields: Vec::new(),
            group_field: None,
            shown: Extras::default(),
            page: Page::Properties,
            props_tab,
            signals_tab,
            signals_scroll,
            signals_list,
            signal_nodes: Vec::new(),
            signal_actions: Vec::new(),
            picker_box,
            picker_title,
            picker_scroll,
            picker_list,
            picker_cancel,
            picking: None,
            picker_items: Vec::new(),
            connect_box,
            connect_title,
            connect_target,
            connect_method,
            connect_ok,
            connect_cancel,
            connecting: None,
            layout: *layout,
        };
        inspector.place(tree, layout);
        inspector
    }

    /// Fit the panel and its rows to `layout`.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let r = layout.inspector();
        pin_panel(tree, self.panel, r, layout.window);
        let sheet = if self.picking.is_some() || self.connecting.is_some() {
            SHEET_H.min(r.h / 2.0)
        } else {
            0.0
        };
        let top = TAB_H + CARD_H;
        let rows = Vec2::new(r.w, (r.h - top - sheet).max(0.0));
        place::<ScrollContainer>(tree, self.scroll, Vec2::new(0.0, top), rows);
        place::<VBox>(tree, self.card, Vec2::new(0.0, TAB_H), Vec2::new(r.w, 0.0));
        let signals = Vec2::new(r.w, (r.h - TAB_H - sheet).max(0.0));
        place::<ScrollContainer>(tree, self.signals_scroll, Vec2::new(0.0, TAB_H), signals);
        let at = Vec2::new(0.0, r.h - sheet);
        place::<Panel>(tree, self.picker_box, at, Vec2::new(r.w, sheet));
        place::<Panel>(tree, self.connect_box, at, Vec2::new(r.w, sheet));
    }

    /// Show the Inspector or the Signals page.
    pub fn show_page(&mut self, tree: &mut NodeTree, page: Page) {
        self.page = page;
        let props = page == Page::Properties;
        set_visible(tree, self.scroll, props);
        set_visible(tree, self.card, props && self.node.is_some());
        set_visible(tree, self.empty, self.node.is_none());
        set_visible(tree, self.signals_scroll, !props && self.node.is_some());
        for (b, on) in [(self.props_tab, props), (self.signals_tab, !props)] {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(on);
            }
        }
    }

    /// Open the picker over `items` (project-relative paths).
    pub fn open_picker(
        &mut self,
        ctx: &mut NodeContext,
        layout: &EditorLayout,
        what: PickFor,
        title: &str,
        items: Vec<String>,
    ) {
        self.close_sheets(ctx);
        let tree = ctx.tree();
        set_label(tree, self.picker_title, title);
        set_visible(tree, self.picker_box, true);
        for rel in items {
            let b = ctx.spawn_child(
                self.picker_list,
                Button::new(rel.clone())
                    .flat()
                    .with_align(Alignment::Left)
                    .with_min_size(Vec2::new(0.0, ROW_H)),
            );
            self.picker_items.push((b, rel));
        }
        self.picking = Some(what);
        self.layout = *layout;
        self.place(ctx.tree(), layout);
    }

    /// Open the Connect form for `form.signal`.
    pub fn open_connect(
        &mut self,
        ctx: &mut NodeContext,
        layout: &EditorLayout,
        form: ConnectForm,
    ) {
        self.close_sheets(ctx);
        let tree = ctx.tree();
        set_label(tree, self.connect_title, format!("Connect {}", form.signal));
        set_visible(tree, self.connect_box, true);
        self.connecting = Some(form);
        self.sync_connect(tree);
        self.layout = *layout;
        self.place(ctx.tree(), layout);
    }

    fn sync_connect(&self, tree: &mut NodeTree) {
        let Some(f) = &self.connecting else { return };
        let (target, method) = match f.targets.get(f.target) {
            Some((_, path, methods)) => (
                format!("{path}  ›"),
                methods
                    .get(f.method)
                    .map_or("(no functions)".to_string(), |m| format!("{m}  ›")),
            ),
            None => ("(no node has a script)".into(), String::new()),
        };
        set_button(tree, self.connect_target, target);
        set_button(tree, self.connect_method, method);
        if let Some(b) = node_mut::<Button>(tree, self.connect_ok) {
            let ok = f
                .targets
                .get(f.target)
                .is_some_and(|(_, _, m)| m.get(f.method).is_some());
            b.set_disabled(!ok);
        }
    }

    /// Close the picker and the Connect form.
    pub fn close_sheets(&mut self, ctx: &mut NodeContext) {
        for (b, _) in std::mem::take(&mut self.picker_items) {
            ctx.despawn(b);
        }
        self.picking = None;
        self.connecting = None;
        let tree = ctx.tree();
        set_visible(tree, self.picker_box, false);
        set_visible(tree, self.connect_box, false);
        let layout = self.layout;
        self.place(tree, &layout);
    }

    /// The rows' text fields of `key` (one for a number, two for a
    /// `Vec2`, four for a `Color`).
    pub fn fields(&self, key: &str) -> Vec<NodeId> {
        match self.rows.iter().find(|r| r.key == key).map(|r| &r.editor) {
            Some(RowEditor::Fields { fields, .. }) => fields.clone(),
            _ => Vec::new(),
        }
    }

    /// The toggle or cycle button of `key`.
    pub fn button(&self, key: &str) -> Option<NodeId> {
        match self.rows.iter().find(|r| r.key == key)?.editor {
            RowEditor::Toggle(b) | RowEditor::Cycle(b, _) => Some(b),
            RowEditor::Fields { .. } => None,
        }
    }

    /// The colour swatch of `key`.
    pub fn swatch(&self, key: &str) -> Option<NodeId> {
        match &self.rows.iter().find(|r| r.key == key)?.editor {
            RowEditor::Fields { swatch, .. } => *swatch,
            _ => None,
        }
    }

    /// Show `selected`: rebuild the rows if the node or its property
    /// shape changed, else update them in place.
    pub fn show(
        &mut self,
        ctx: &mut NodeContext,
        doc: &Document,
        selected: Option<NodeId>,
        extras: &Extras,
    ) {
        let mut props: Vec<(&'static str, Variant, PropertyHint)> = selected
            .and_then(|id| doc.properties(id).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(k, v)| {
                let hint = selected.map_or(PropertyHint::None, |id| doc.property_hint(id, k));
                (k, v, hint)
            })
            .collect();
        // Transform first, in its own order; the class's own after.
        props.sort_by_key(|(k, _, _)| {
            TRANSFORM_KEYS
                .iter()
                .position(|t| t == k)
                .unwrap_or(TRANSFORM_KEYS.len())
        });
        let header = match selected {
            Some(id) => match doc.instance_of(id) {
                Some(path) => format!(
                    "Class  {} · instance of {path}",
                    doc.class_of(id).unwrap_or("?")
                ),
                None if doc.is_locked(id) => {
                    format!(
                        "Class  {} · in an instance (locked)",
                        doc.class_of(id).unwrap_or("?")
                    )
                }
                None => format!("Class  {}", doc.class_of(id).unwrap_or("?")),
            },
            None => "No node selected".into(),
        };
        let tree = ctx.tree();
        set_label(tree, self.header, header);
        let props_page = self.page == Page::Properties;
        set_visible(tree, self.card, selected.is_some() && props_page);
        set_visible(tree, self.empty, selected.is_none());
        set_visible(tree, self.scroll, props_page);
        set_visible(tree, self.signals_scroll, selected.is_some() && !props_page);
        if self.node != selected && (self.picking.is_some() || self.connecting.is_some()) {
            self.close_sheets(ctx);
        }
        let tree = ctx.tree();
        let name = selected
            .and_then(|id| doc.tree().get(id))
            .map(|n| n.name().to_string())
            .unwrap_or_default();
        set_field(tree, self.name_input, name);
        let same = self.node == selected
            && self.shown.overridden == extras.overridden
            && self.rows.len() == props.len()
            && self
                .rows
                .iter()
                .zip(&props)
                .all(|(r, (k, v, h))| r.key == *k && kind(&r.editor) == kind_of(v, *h));
        if same {
            let tree = ctx.tree();
            for (row, (_, v, _)) in self.rows.iter_mut().zip(props) {
                row.value = v;
                refresh(tree, row);
            }
            if self.shown != *extras {
                self.clear_extras(ctx);
                self.spawn_extras(ctx, extras);
                self.spawn_signals(ctx, extras);
                self.shown = extras.clone();
            }
            return;
        }
        self.clear_extras(ctx);
        for row in &self.rows {
            ctx.despawn(row.row);
        }
        for c in std::mem::take(&mut self.captions) {
            ctx.despawn(c);
        }
        self.row_actions.clear();
        self.node = selected;
        self.rows.clear();
        let class = selected.and_then(|id| doc.class_of(id)).unwrap_or("Node");
        let mut section = None;
        for (key, v, hint) in props {
            let here = if TRANSFORM_KEYS.contains(&key) {
                "Transform"
            } else {
                class
            };
            if section != Some(here) {
                section = Some(here);
                let c = ctx.spawn_child(self.list, style::caption(here));
                self.captions.push(c);
            }
            let overridden = extras.overridden.contains(&key);
            let is_file =
                RESOURCE_KEYS.iter().any(|(k, _)| *k == key) && matches!(v, Variant::String(_));
            let trailing = usize::from(overridden) + usize::from(is_file);
            let row = spawn_row(ctx, self.list, key, v, hint, overridden, trailing);
            if overridden {
                let b = ctx.spawn_child(
                    row.row,
                    Button::new("×")
                        .flat()
                        .with_min_size(Vec2::new(22.0, ROW_H + 2.0)),
                );
                self.row_actions.push((b, Action::Reset(key)));
            }
            if is_file {
                let b = ctx.spawn_child(
                    row.row,
                    Button::new("…").with_min_size(Vec2::new(24.0, ROW_H + 2.0)),
                );
                self.row_actions.push((b, Action::Pick(key)));
            }
            self.rows.push(row);
        }
        if selected.is_some() {
            self.spawn_extras(ctx, extras);
            self.spawn_signals(ctx, extras);
        }
        self.shown = extras.clone();
        if let Some(scroll) = node_mut::<ScrollContainer>(ctx.tree(), self.scroll) {
            scroll.set_scroll(0.0);
        }
    }

    fn clear_extras(&mut self, ctx: &mut NodeContext) {
        for id in std::mem::take(&mut self.extras) {
            ctx.despawn(id);
        }
        for id in std::mem::take(&mut self.signal_nodes) {
            ctx.despawn(id);
        }
        self.extra_actions.clear();
        self.signal_actions.clear();
        self.export_fields.clear();
        self.group_field = None;
    }

    /// The Script and Groups sections, after the rows.
    fn spawn_extras(&mut self, ctx: &mut NodeContext, extras: &Extras) {
        if self.node.is_none() || !extras.editable {
            return;
        }
        let theme = style::theme();
        let list = self.list;
        let c = ctx.spawn_child(list, style::caption("Script"));
        self.extras.push(c);
        let path = extras.script.as_ref().map(|s| s.path.as_str());
        let l = ctx.spawn_child(
            list,
            Label::new(path.unwrap_or("none"))
                .with_color(if path.is_some() {
                    theme.text
                } else {
                    theme.text_dim
                })
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        self.extras.push(l);
        let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
        self.extras.push(row);
        let button = |ctx: &mut NodeContext, s: &mut Self, text: &str, action: Action| {
            let b = ctx.spawn_child(
                row,
                Button::new(text).with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
            );
            s.extra_actions.push((b, action));
        };
        if path.is_some() {
            button(ctx, self, "Open", Action::Open);
            button(ctx, self, "Change…", Action::Attach);
            button(ctx, self, "Detach", Action::Detach);
        } else {
            button(ctx, self, "Attach…", Action::Attach);
        }
        if let Some(script) = &extras.script {
            if let Some(e) = &script.error {
                let l = ctx.spawn_child(list, Label::new(e.clone()).with_color(style::STOP_RED));
                self.extras.push(l);
            }
            for (key, value, set) in &script.exports {
                let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
                self.extras.push(row);
                ctx.spawn_child(
                    row,
                    Label::new(key.clone())
                        .with_color(if *set { theme.text } else { theme.text_dim })
                        .with_min_size(Vec2::new(KEY_W, ROW_H + 2.0)),
                );
                if let Variant::Bool(on) = value {
                    let b = ctx.spawn_child(
                        row,
                        Button::new(toggle_text(&Variant::Bool(*on)))
                            .flat()
                            .with_selected(*on)
                            .with_min_size(Vec2::new(field_width(1), ROW_H + 2.0)),
                    );
                    self.extra_actions
                        .push((b, Action::ToggleExport(key.clone())));
                } else {
                    let w = field_width(1) - if *set { 28.0 } else { 0.0 };
                    let f = ctx.spawn_child(
                        row,
                        TextInput::new()
                            .with_text(value::format(value))
                            .with_min_size(Vec2::new(w, ROW_H + 2.0)),
                    );
                    self.export_fields.push((f, key.clone(), value.clone()));
                }
                if *set {
                    let b = ctx.spawn_child(
                        row,
                        Button::new("×")
                            .flat()
                            .with_min_size(Vec2::new(22.0, ROW_H + 2.0)),
                    );
                    self.extra_actions
                        .push((b, Action::ResetExport(key.clone())));
                }
            }
        }
        let c = ctx.spawn_child(list, style::caption("Groups"));
        self.extras.push(c);
        for g in &extras.groups {
            let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
            self.extras.push(row);
            ctx.spawn_child(
                row,
                Label::new(g.clone())
                    .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
                    .expanding(),
            );
            let b = ctx.spawn_child(
                row,
                Button::new("×")
                    .flat()
                    .with_min_size(Vec2::new(24.0, ROW_H + 2.0)),
            );
            self.extra_actions.push((b, Action::RemoveGroup(g.clone())));
        }
        let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
        self.extras.push(row);
        let field = ctx.spawn_child(
            row,
            TextInput::new()
                .with_placeholder("group name")
                .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
                .expanding(),
        );
        self.group_field = Some(field);
        let b = ctx.spawn_child(
            row,
            Button::new("Add").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
        );
        self.extra_actions.push((b, Action::AddGroup));
    }

    /// The Signals page: each signal with its connections, then the
    /// connections that call this node.
    fn spawn_signals(&mut self, ctx: &mut NodeContext, extras: &Extras) {
        if self.node.is_none() {
            return;
        }
        let theme = style::theme();
        let list = self.signals_list;
        if extras.signals.is_empty() {
            let l = ctx.spawn_child(
                list,
                Label::new("This node emits no signal.").with_color(theme.text_dim),
            );
            self.signal_nodes.push(l);
        }
        for (signal, connections) in &extras.signals {
            let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
            self.signal_nodes.push(row);
            ctx.spawn_child(
                row,
                Label::new(signal.clone())
                    .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
                    .expanding(),
            );
            if extras.editable {
                let b = ctx.spawn_child(
                    row,
                    Button::new("Connect…").with_min_size(Vec2::new(0.0, ROW_H + 2.0)),
                );
                self.signal_actions
                    .push((b, Action::Connect(signal.clone())));
            }
            for (index, text) in connections {
                let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
                self.signal_nodes.push(row);
                ctx.spawn_child(
                    row,
                    Label::new(format!("   {text}"))
                        .with_color(theme.text_dim)
                        .with_min_size(Vec2::new(0.0, ROW_H))
                        .expanding(),
                );
                let b = ctx.spawn_child(
                    row,
                    Button::new("×")
                        .flat()
                        .with_min_size(Vec2::new(24.0, ROW_H)),
                );
                self.signal_actions.push((b, Action::Disconnect(*index)));
            }
        }
        if !extras.incoming.is_empty() {
            let c = ctx.spawn_child(list, style::caption("Called by"));
            self.signal_nodes.push(c);
            for (index, text) in &extras.incoming {
                let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
                self.signal_nodes.push(row);
                ctx.spawn_child(
                    row,
                    Label::new(text.clone())
                        .with_color(theme.text_dim)
                        .with_min_size(Vec2::new(0.0, ROW_H))
                        .expanding(),
                );
                let b = ctx.spawn_child(
                    row,
                    Button::new("×")
                        .flat()
                        .with_min_size(Vec2::new(24.0, ROW_H)),
                );
                self.signal_actions.push((b, Action::Disconnect(*index)));
            }
        }
    }

    /// The action of `button`, if it is one of the E4 buttons.
    pub fn action_of(&self, button: NodeId) -> Option<Action> {
        self.row_actions
            .iter()
            .chain(&self.extra_actions)
            .chain(&self.signal_actions)
            .find(|(b, _)| *b == button)
            .map(|(_, a)| a.clone())
    }

    /// The button for `action`, if shown.
    pub fn action_button(&self, action: &Action) -> Option<NodeId> {
        self.row_actions
            .iter()
            .chain(&self.extra_actions)
            .chain(&self.signal_actions)
            .find(|(_, a)| a == action)
            .map(|(b, _)| *b)
    }

    /// The text field of the script export `key`.
    pub fn export_field(&self, key: &str) -> Option<NodeId> {
        self.export_fields
            .iter()
            .find(|(_, k, _)| k == key)
            .map(|(f, _, _)| *f)
    }

    /// The edit a click on `button` asks for, if it is one of ours.
    pub fn on_click(&self, button: NodeId) -> Option<(NodeId, &'static str, Edit)> {
        let node = self.node?;
        self.rows.iter().find_map(|r| match r.editor {
            RowEditor::Toggle(b) if b == button => {
                let on = r.value.as_bool().unwrap_or(false);
                Some((node, r.key, Edit::Set(Variant::Bool(!on))))
            }
            RowEditor::Cycle(b, names) if b == button && !names.is_empty() => {
                let at = names.iter().position(|n| Some(*n) == r.value.as_str());
                let next = names[at.map_or(0, |i| (i + 1) % names.len())];
                Some((node, r.key, Edit::Set(Variant::String(next.into()))))
            }
            _ => None,
        })
    }

    /// The edit Enter in `input` asks for, if it is one of ours.
    pub fn on_submit(&self, input: NodeId, text: &str) -> Option<(NodeId, &'static str, Edit)> {
        let node = self.node?;
        self.rows.iter().find_map(|r| match &r.editor {
            RowEditor::Fields { fields, .. } => {
                let index = fields.iter().position(|&f| f == input)?;
                let text = text.to_string();
                Some((node, r.key, Edit::Part { index, text }))
            }
            _ => None,
        })
    }
}

/// Field widths per part count, so a row fits the dock.
fn field_width(parts: usize) -> f32 {
    match parts {
        1 => 186.0,
        2 => 90.0,
        _ => 38.0,
    }
}

fn spawn_row(
    ctx: &mut NodeContext,
    list: NodeId,
    key: &'static str,
    value: Variant,
    hint: PropertyHint,
    overridden: bool,
    trailing: usize,
) -> Row {
    // Room for the × and … buttons after the editor.
    let narrow = trailing as f32 * 28.0;
    let field_width = |n: usize| (field_width(n) - narrow / n as f32).max(24.0);
    let theme = style::theme();
    let row = ctx.spawn_child(list, HBox::new().with_spacing(4.0));
    // An instance's override reads in the accent colour, with a ×.
    let label = ctx.spawn_child(
        row,
        Label::new(if overridden {
            format!("{key} •")
        } else {
            key.to_string()
        })
        .with_color(if overridden {
            style::BRAND
        } else {
            theme.text_dim
        })
        .with_min_size(Vec2::new(KEY_W, ROW_H + 2.0)),
    );
    let editor = match kind_of(&value, hint) {
        Kind::Toggle => RowEditor::Toggle(
            ctx.spawn_child(
                row,
                Button::new(toggle_text(&value))
                    .flat()
                    .with_selected(value.as_bool() == Some(true))
                    .with_min_size(Vec2::new(field_width(1), ROW_H + 2.0)),
            ),
        ),
        Kind::Cycle => {
            let names = match hint {
                PropertyHint::Enum(names) => names,
                PropertyHint::None => &[],
            };
            let b = Button::new(cycle_text(&value))
                .with_align(Alignment::Left)
                .with_min_size(Vec2::new(field_width(1), ROW_H + 2.0));
            RowEditor::Cycle(ctx.spawn_child(row, b), names)
        }
        Kind::Fields(n) => {
            let swatch = value.as_color().map(|c| {
                ctx.spawn_child(
                    row,
                    Panel::new()
                        .with_background(c)
                        .with_border(1.0, Some(Color::new(1.0, 1.0, 1.0, 0.5)))
                        .with_min_size(Vec2::splat(SWATCH)),
                )
            });
            let fields = value::components(&value)
                .into_iter()
                .map(|text| {
                    ctx.spawn_child(
                        row,
                        TextInput::new()
                            .with_text(text)
                            .with_min_size(Vec2::new(field_width(n), ROW_H + 2.0)),
                    )
                })
                .collect();
            RowEditor::Fields { fields, swatch }
        }
    };
    Row {
        key,
        row,
        label,
        editor,
        value,
    }
}

/// Show `row.value` in its existing widgets.
fn refresh(tree: &mut NodeTree, row: &Row) {
    match &row.editor {
        RowEditor::Toggle(b) => {
            set_button(tree, *b, toggle_text(&row.value));
            if let Some(b) = node_mut::<Button>(tree, *b) {
                b.set_selected(row.value.as_bool() == Some(true));
            }
        }
        RowEditor::Cycle(b, _) => set_button(tree, *b, cycle_text(&row.value)),
        RowEditor::Fields { fields, swatch } => {
            for (&f, text) in fields.iter().zip(value::components(&row.value)) {
                set_field(tree, f, text);
            }
            if let (Some(s), Some(c)) = (swatch, row.value.as_color())
                && let Some(panel) = node_mut::<Panel>(tree, *s)
            {
                panel.background = Some(c);
            }
        }
    }
}

impl ember_scene::Node for Inspector {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            if let Some(command) = sheet_click(ctx, me, ev.button) {
                if let Some(command) = command {
                    ctx.emit(CommandRequested {
                        sender: me,
                        command,
                    });
                }
                return;
            }
            if let Some(command) = rename_command(ctx, me, ev.button) {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
                return;
            }
            let edit = node_mut::<Inspector>(ctx.tree(), me).and_then(|i| i.on_click(ev.button));
            if let Some((node, key, edit)) = edit {
                ctx.emit(PropertyEdited {
                    sender: me,
                    node,
                    key,
                    edit,
                });
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let extra = node_mut::<Inspector>(ctx.tree(), me).and_then(|i| {
                if i.group_field == Some(ev.input) {
                    return Some(EditorCommand::Group {
                        name: ev.text.clone(),
                        add: true,
                    });
                }
                let (_, key, _) = i.export_fields.iter().find(|(f, _, _)| *f == ev.input)?;
                Some(EditorCommand::SetExport {
                    key: key.clone(),
                    text: Some(ev.text.clone()),
                })
            });
            if let Some(command) = extra {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
                return;
            }
            let ours =
                node_mut::<Inspector>(ctx.tree(), me).is_some_and(|i| i.name_input == ev.input);
            if ours {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Rename(ev.text.clone()),
                });
                return;
            }
            let edit =
                node_mut::<Inspector>(ctx.tree(), me).and_then(|i| i.on_submit(ev.input, &ev.text));
            if let Some((node, key, edit)) = edit {
                ctx.emit(PropertyEdited {
                    sender: me,
                    node,
                    key,
                    edit,
                });
            }
        });
    }
}

/// `Rename(text)` for a click on the Rename button.
fn rename_command(ctx: &mut NodeContext, me: NodeId, button: NodeId) -> Option<EditorCommand> {
    let inspector = node_mut::<Inspector>(ctx.tree(), me)?;
    if inspector.rename != button {
        return None;
    }
    let field = inspector.name_input;
    let text = node_mut::<TextInput>(ctx.tree(), field)?.text().to_string();
    Some(EditorCommand::Rename(text))
}

/// A click on a tab, an E4 button, the picker or the Connect form:
/// `Some(command to send, if any)` when the click was ours.
fn sheet_click(ctx: &mut NodeContext, me: NodeId, button: NodeId) -> Option<Option<EditorCommand>> {
    use EditorCommand as C;
    let mut i = node_mut::<Inspector>(ctx.tree(), me)?.clone();
    let out = if button == i.props_tab || button == i.signals_tab {
        let page = if button == i.props_tab {
            Page::Properties
        } else {
            Page::Signals
        };
        i.show_page(ctx.tree(), page);
        Some(None)
    } else if let Some(action) = i.action_of(button) {
        let node = i.node?;
        Some(Some(match action {
            Action::Reset(key) => C::ResetOverride(key),
            Action::Pick(key) => C::Pick(PickFor::Property(key)),
            Action::Attach => C::Pick(PickFor::Script),
            Action::Detach => C::SetScript(None),
            Action::Open => C::OpenScript,
            Action::ResetExport(key) => C::SetExport { key, text: None },
            Action::ToggleExport(key) => {
                let on = i
                    .shown
                    .script
                    .as_ref()
                    .and_then(|s| s.exports.iter().find(|(k, _, _)| *k == key))
                    .and_then(|(_, v, _)| v.as_bool())
                    .unwrap_or(false);
                C::SetExport {
                    key,
                    text: Some((!on).to_string()),
                }
            }
            Action::RemoveGroup(name) => C::Group { name, add: false },
            Action::AddGroup => {
                let text = i
                    .group_field
                    .and_then(|f| node_mut::<TextInput>(ctx.tree(), f))
                    .map(|f| f.text().to_string())
                    .unwrap_or_default();
                C::Group {
                    name: text,
                    add: true,
                }
            }
            Action::Disconnect(index) => C::Disconnect(index),
            Action::Connect(signal) => {
                let _ = node;
                C::StartConnect(signal)
            }
        }))
    } else if button == i.picker_cancel || button == i.connect_cancel {
        i.close_sheets(ctx);
        Some(None)
    } else if let Some((_, rel)) = i.picker_items.iter().find(|(b, _)| *b == button).cloned() {
        let what = i.picking.clone();
        i.close_sheets(ctx);
        match what {
            Some(PickFor::Property(key)) => Some(Some(C::SetResource(key, rel))),
            Some(PickFor::Script) if rel == NEW_SCRIPT => Some(Some(C::NewScriptForSelection)),
            Some(PickFor::Script) => Some(Some(C::SetScript(Some(rel)))),
            None => Some(None),
        }
    } else if let Some(form) = i.connecting.as_mut().filter(|_| {
        button == i.connect_target || button == i.connect_method || button == i.connect_ok
    }) {
        if button == i.connect_target {
            if !form.targets.is_empty() {
                form.target = (form.target + 1) % form.targets.len();
                form.method = 0;
            }
            i.sync_connect(ctx.tree());
            Some(None)
        } else if button == i.connect_method {
            if let Some((_, _, methods)) = form.targets.get(form.target)
                && !methods.is_empty()
            {
                form.method = (form.method + 1) % methods.len();
            }
            i.sync_connect(ctx.tree());
            Some(None)
        } else {
            let command = form.targets.get(form.target).and_then(|(to, _, methods)| {
                Some(C::Connect {
                    signal: form.signal.clone(),
                    to: *to,
                    method: methods.get(form.method)?.clone(),
                })
            });
            i.close_sheets(ctx);
            Some(command)
        }
    } else {
        None
    };
    if out.is_some()
        && let Some(slot) = node_mut::<Inspector>(ctx.tree(), me)
    {
        *slot = i;
    }
    out
}
