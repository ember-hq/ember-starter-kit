//! The inspector (right dock): a tab header, the selected node's card,
//! then its values in folding sections, in a `ScrollContainer` (no row
//! cap). Rows are rebuilt when the selection or its property list
//! changes, and updated in place after an edit (so a focused field
//! keeps its focus). Folding a section builds nothing: its rows are
//! shown or hidden in place and slide open or shut (D7.8).
//!
//! ```text
//!  [Inspector] [Signals]
//!  ┌───┐ [ Player                    ]   (the name: Enter or leaving the
//!  │ ◇ │ KinematicBody2D · ▤ player.luau  field renames, Escape reverts;
//!  └───┘                                  the script chip opens it)
//!  ─────────────────────────────────────
//!  ▾ TRANSFORM
//!    Position   [X 120     ] [Y 64      ] ↺
//!    Rotation   [ 90                  ° ]
//!  ─────────────────────────────────────
//!  ▾ KINEMATIC BODY 2D
//!    Floor max angle [ 45             ° ]
//!  ▾ NODE
//!    Process mode [ As its parent      ▾ ]
//!  ▾ OUTLINE                            (the material's parameters)
//!  ▾ SCRIPT
//!    player.luau             [open] [detach]
//!    Speed      [ 300                   ]
//!  ▾ GROUPS
//! ```
//!
//! The rows are [`super::prop_row`]'s (v0.4 D7.5): readable names with
//! the key and what it does in the tooltip, a label column, a checkbox,
//! a list, a colour swatch with a hex field, a file with a folder
//! button. Dragging a number's label scrubs it (one undo step); the
//! reset button shows when the value is not its class's default. Each
//! class keeps its folded sections while the editor is open. Every gap
//! is a [`style::space`] token.
//!
//! The Node section has what the node is, whatever its class: its
//! process mode (ADR-109), the dropdown "As its parent", "Pauses with the
//! game", "Always runs" or "Off" (the Scene tree's pause button sets Off
//! too). A pick is one undo step; the reset button puts back "As its
//! parent".

use super::prop_row::{
    self, Group, Mark, PropRow, RowAct, RowSpec, RowsUi, angle_of, class_title, humanise,
};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    CommandRequested, Edit, EditorApp, EditorCommand, EditorLayout, PropertyEdited, TAB_H, add,
    node_mut, pin_panel, place, set_button, set_field, set_label, set_visible,
};
use crate::icons::{Icon, IconSheet, class_icon};
use crate::{Document, value};
use ember_core::{Color, Variant};
use ember_macros::Node;
use ember_scene::{ClassDbNodes, NodeContext, NodeId, NodeTree, ProcessMode, PropertyHint};
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::BTreeSet;

/// Between the dock's edge and its content.
pub(super) const PAD: f32 = space::PANEL_PAD;
/// The line under the name: class and script chip.
const META_H: f32 = 20.0;
/// The kind tile's side: as tall as the name field and the line under
/// it.
const TILE: f32 = CONTROL_H + space::STACK_GAP + META_H;
/// The node card under the tab strip: the kind tile, name and class.
const CARD_H: f32 = PAD + TILE + PAD;
/// A section header's height.
const SECTION_H: f32 = ROW_H;
/// Small icons in a header.
const SMALL_ICON: f32 = space::ICON;
/// The script chip's icon.
const CHIP_ICON: f32 = 12.0;
/// How long a section takes to slide open or shut, in seconds (the
/// scene tree's pace).
pub const SLIDE_TIME: f32 = super::outline::SLIDE_TIME;

/// Properties shown under "Transform"; the rest under the class name.
const TRANSFORM_KEYS: &[&str] = &["position", "rotation", "scale", "z", "visible"];

/// Properties that name a project file, and the kind the picker lists.
pub const RESOURCE_KEYS: &[(&str, crate::files::FileKind)] = &[
    ("texture", crate::files::FileKind::Image),
    ("font", crate::files::FileKind::Font),
    ("stream", crate::files::FileKind::Sound),
    ("frames", crate::files::FileKind::Sprites),
    ("tile_set", crate::files::FileKind::TileSet),
    ("material", crate::files::FileKind::Shader),
];

/// The property whose list button offers what its node can move: a
/// `Tween`'s `property` (its target's properties and material
/// parameters).
pub const TWEEN_PROPERTY: (&str, &str) = ("Tween", "property");

/// Properties shown in a section of their own, not as a row: a
/// material's parameters (v0.4 L2).
const SECTION_KEYS: &[&str] = &["material_params"];

/// The section of what any node has, whatever its class.
const NODE_SECTION: &str = "Node";

/// The process mode row's key (a node setting, not a property).
pub const PROCESS_KEY: &str = "process_mode";

/// The process modes' names, as scenes and scripts write them, in
/// [`ProcessMode::ALL`]'s order.
pub const PROCESS_MODES: &[&str] = &["inherit", "pausable", "always", "disabled"];

/// What the process mode list shows for each of [`PROCESS_MODES`], and
/// its tooltip.
pub const PROCESS_LABELS: &[(&str, &str)] = &[
    (
        "As its parent",
        "Runs and pauses as the node above it does. At the top of the scene: pauses with the game.",
    ),
    ("Pauses with the game", "Stops while the game is paused."),
    (
        "Always runs",
        "Runs while the game is paused too: a pause menu, an overlay.",
    ),
    (
        "Off",
        "Never runs, nor does anything under it, in the game too: it holds still. It is still drawn.",
    ),
];

/// The process mode row's tooltip.
const PROCESS_DOC: &str = "Whether it runs while the game is paused, or at all. Off is the \
     Scene tree's pause button. Saved in the scene only when not As its parent.";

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
    /// Its material's parameters, when it has one (v0.4 L2).
    pub material: Option<MaterialView>,
}

/// The selected node's material, as the inspector shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialView {
    /// What `material` names.
    pub name: String,
    /// `(parameter, value shown, set by the scene, its tooltip)`, in the
    /// shader's order, then any the scene sets that it does not have.
    pub params: Vec<(String, Variant, bool, String)>,
    /// The parameters' ranges, where the shader gives one (a scrub keeps
    /// to it), and their defaults.
    pub ranges: std::collections::BTreeMap<String, [f32; 2]>,
    pub defaults: std::collections::BTreeMap<String, Variant>,
    /// Why there are none: the shader did not load.
    pub error: Option<String>,
}

/// The selected node's script, as the inspector shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptView {
    pub path: String,
    /// `(key, value shown, set by the scene)`, by name.
    pub exports: Vec<(String, Variant, bool)>,
    /// What each export does, from the script's comments (by key).
    pub docs: std::collections::BTreeMap<String, String>,
    /// Why the exports could not be read.
    pub error: Option<String>,
}

/// What a click on one of the inspector's E4 buttons asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// An instance's override follows its scene again.
    Reset(&'static str),
    /// The property takes its class's default again (v0.4 D7.5).
    Default(&'static str),
    Pick(&'static str),
    Attach,
    Detach,
    Open,
    ResetExport(String),
    ToggleExport(String),
    ResetParam(String),
    ToggleParam(String),
    RemoveGroup(String),
    AddGroup,
    Disconnect(usize),
    Connect(String),
}

/// What the inspector asks of the editor beyond a typed value (v0.4
/// D7.5).
#[derive(Clone, Debug, PartialEq)]
pub enum InspectCommand {
    /// Read the rows again.
    Refresh,
    /// `key` of `node` while a label is scrubbed or a colour dragged;
    /// `done` closes the drag's one undo step.
    Drag {
        node: NodeId,
        key: String,
        value: Variant,
        done: bool,
    },
    /// Put back the class's default of `key`.
    Default { node: NodeId, key: String },
    /// A material parameter as a value; `drag`: `Some(done)` while
    /// scrubbed, `None` for one undo step.
    Param {
        key: String,
        value: Variant,
        drag: Option<bool>,
    },
    /// Set `node`'s process mode (the Node section's list, ADR-109).
    ProcessMode { node: NodeId, mode: ProcessMode },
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
/// "+ New shader" in the material picker (v0.4 L2).
pub const NEW_SHADER: &str = "+ New shader";
/// "(none)" in the material picker: no material.
pub const NO_MATERIAL: &str = "(none)";

/// One folding section: a line, its header, and its rows in a body
/// that slides open or shut.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Its fold key ("Sprite/Transform").
    pub key: String,
    /// Its title ("Transform").
    pub title: String,
    /// The `VBox` holding the line, the header and the body.
    pub root: NodeId,
    /// The header: a chevron and the title; a click folds it.
    pub header: NodeId,
    /// The panel the rows show in (clipped while it slides).
    pub body: NodeId,
    /// The rows' `VBox` inside the body.
    pub rows: NodeId,
}

/// A section's body sliding open (`open`) or shut, `t` from 0 to 1 of
/// the way, `height` its rows' full height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub body: NodeId,
    pub open: bool,
    pub t: f32,
    pub height: f32,
}

/// The share of a body's height shown `t` of the way through a slide.
fn slide_share(open: bool, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    if open { eased } else { 1.0 - eased }
}

/// Show `body` at its natural height (`share` `None`) or clipped to
/// `share` of `height` while it slides; hidden when not `shown`.
fn place_body(tree: &mut NodeTree, body: NodeId, shown: bool, share: Option<(f32, f32)>) {
    if let Some(p) = node_mut::<Panel>(tree, body) {
        let (clip, h) = match share {
            Some((share, height)) => (true, (share * height).max(0.0)),
            None => (false, 0.0),
        };
        p.clip = clip;
        let base = p.base_mut();
        base.visible = shown;
        base.min_size = Vec2::new(0.0, h);
    }
}

/// The full height of the rows in `vbox`: each child's laid-out height
/// (its minimum before it was ever laid out), the gaps and padding.
fn rows_height(tree: &NodeTree, vbox: NodeId) -> f32 {
    let Some(b) = tree.get_as::<VBox>(vbox) else {
        return 0.0;
    };
    let (spacing, pad) = (b.spacing, b.padding);
    let heights: Vec<f32> = tree
        .children(vbox)
        .iter()
        .filter_map(|&c| {
            let n = tree.get(c)?;
            if !n.visible() {
                return None;
            }
            let any = n.as_any();
            let base = any
                .downcast_ref::<HBox>()
                .map(|c| (c.rect().h, c.min_size().y))
                .or_else(|| {
                    any.downcast_ref::<Label>()
                        .map(|c| (c.rect().h, c.min_size().y))
                })
                .or_else(|| {
                    any.downcast_ref::<Panel>()
                        .map(|c| (c.rect().h, c.min_size().y))
                })
                .or_else(|| {
                    any.downcast_ref::<Button>()
                        .map(|c| (c.rect().h, c.min_size().y))
                })
                .unwrap_or((0.0, ROW_H));
            Some(if base.0 > 0.0 { base.0 } else { base.1 })
        })
        .collect();
    let gaps = spacing * heights.len().saturating_sub(1) as f32;
    pad.top + heights.iter().sum::<f32>() + gaps + pad.bottom
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorInspector"]
pub struct Inspector {
    pub name: String,
    pub panel: NodeId,
    pub ui_root: NodeId,
    /// Under the name: the class ("No node selected" without one).
    pub header: NodeId,
    /// After the class: the script ("player.luau", a click opens it;
    /// "No script", a click attaches one), or what locks the node.
    pub script_chip: NodeId,
    /// What a click on the chip does.
    pub chip_action: Option<Action>,
    /// The node card (kind tile, name field, class) shown with a
    /// selection.
    pub card: NodeId,
    /// The kind's icon on a tile of its colour.
    pub tile: NodeId,
    /// The selection's name: Enter or leaving the field renames,
    /// Escape puts the name back.
    pub name_input: NodeId,
    /// The name as last shown (what Escape puts back).
    pub name_shown: String,
    /// The name field had the keys last frame.
    pub name_focused: bool,
    /// "Select a node…" shown without a selection.
    pub empty: NodeId,
    /// The `VBox` inside the `ScrollContainer` that holds the rows.
    pub list: NodeId,
    pub scroll: NodeId,
    /// The node the rows show.
    pub node: Option<NodeId>,
    /// Its class (the folds are kept per class).
    pub class: String,
    pub rows: Vec<PropRow>,
    /// The rows' keys as the document has them.
    pub keys: Vec<&'static str>,
    /// The property sections' headers ("Transform", the class).
    pub captions: Vec<NodeId>,
    /// Every section: the property ones, then Material, Script, Groups.
    pub sections: Vec<Section>,
    /// Each row's section (by its `HBox`), to leave folded rows out.
    pub row_sections: Vec<(NodeId, String)>,
    /// Folded sections, per class, while the editor is open.
    pub folded: BTreeSet<String>,
    /// Bodies sliding open or shut after a fold.
    pub sliding: Vec<Slide>,
    /// Rebuild the rows at the next show (the icons came).
    pub dirty: bool,
    /// Reset and pick buttons inside the rows.
    pub row_actions: Vec<(NodeId, Action)>,
    /// The Material, Script and Groups sections' roots, after the rows.
    pub extras: Vec<NodeId>,
    pub extra_actions: Vec<(NodeId, Action)>,
    /// The script's exports and the material's parameters.
    pub export_rows: Vec<PropRow>,
    pub param_rows: Vec<PropRow>,
    /// The Node section's process mode row, while a node is shown.
    pub mode_row: Option<PropRow>,
    pub group_field: Option<NodeId>,
    /// The enum list, the colour picker, scrubs and hover.
    pub ui: RowsUi,
    pub icons: Option<IconSheet>,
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
        let p = style::palette();
        let panel = add(tree, ui_root, Panel::new().with_border(1.0, Some(p.line)));
        let strip = add(
            tree,
            panel,
            Panel::new()
                .with_background(p.chrome)
                .with_border(0.0, None)
                .with_anchors(Anchors::TOP_WIDE)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        let tabs = add(
            tree,
            strip,
            HBox::new()
                .with_padding(space::xy(space::STRIP_PAD, 0.0))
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
        // The node card: the kind tile, then the name over the class
        // and the script chip.
        let card = add(
            tree,
            panel,
            HBox::new()
                .with_spacing(space::MD)
                .with_padding(Margins::new(PAD, PAD, PAD, 0.0))
                .with_offset(Vec2::new(0.0, TAB_H)),
        );
        let tile_slot = add(
            tree,
            card,
            Panel::transparent().with_min_size(Vec2::splat(TILE)),
        );
        let tile = add(
            tree,
            tile_slot,
            Button::new("")
                .with_style(ButtonStyle::Accent)
                .with_tint(Color::new(0.5, 0.5, 0.5, 0.2))
                .with_align(Alignment::Center)
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::splat(TILE)),
        );
        let names = add(
            tree,
            card,
            VBox::new().with_spacing(space::STACK_GAP).expanding(),
        );
        let name_input = add(
            tree,
            names,
            TextInput::new()
                .with_placeholder("name")
                .with_tooltip("The node's name: Enter renames it, Escape puts it back")
                .with_min_size(Vec2::new(0.0, CONTROL_H)),
        );
        let meta = add(
            tree,
            names,
            HBox::new()
                .with_spacing(space::XS)
                .with_padding(Margins::new(space::XXS, 0.0, 0.0, 0.0))
                .with_min_size(Vec2::new(0.0, META_H)),
        );
        let header = add(
            tree,
            meta,
            Label::new("")
                .with_size(theme.font_size_small)
                .with_color(p.text_secondary)
                .with_min_size(Vec2::new(0.0, META_H)),
        );
        add(
            tree,
            meta,
            Label::new("·")
                .with_size(theme.font_size_small)
                .with_color(p.text_muted)
                .with_min_size(Vec2::new(0.0, META_H)),
        );
        let mut chip = Button::new("")
            .flat()
            .with_align(Alignment::Left)
            .with_size(theme.font_size_small)
            .with_text_color(p.text_secondary)
            .with_min_size(Vec2::new(0.0, META_H))
            .expanding();
        chip.padding = Some(Vec2::new(space::XS, 0.0));
        let script_chip = add(tree, meta, chip);
        // Shown without a selection.
        let empty = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .with_padding(space::panel())
                .with_offset(Vec2::new(0.0, TAB_H + space::XS)),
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
        // Rows and headers are inset by `XS` inside this padding, so
        // labels and chevrons line up with the card at `PAD` while a
        // hovered header's fill reaches a little past them.
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(
                    PAD - space::XS,
                    space::SM,
                    PAD - space::XS,
                    PAD,
                ))
                .collapsing_hidden(),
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
                .with_spacing(space::ROW_GAP)
                .with_padding(space::panel()),
        );
        let sheet = |tree: &mut NodeTree| add(tree, panel, style::popup().hidden());
        let picker_box = sheet(tree);
        let picker_column = add(
            tree,
            picker_box,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_padding(Margins::all(space::SM))
                .with_anchors(Anchors::FULL_RECT),
        );
        let picker_head = add(
            tree,
            picker_column,
            HBox::new().with_spacing(space::INLINE_GAP),
        );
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
        let picker_list = add(tree, picker_scroll, VBox::new().with_spacing(0.0));
        let connect_box = sheet(tree);
        let connect_column = add(
            tree,
            connect_box,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_padding(Margins::all(space::SM))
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
        let connect_row = add(
            tree,
            connect_column,
            HBox::new().with_spacing(space::INLINE_GAP),
        );
        let connect_cancel = add(tree, connect_row, Button::new("Cancel").expanding());
        let connect_ok = add(
            tree,
            connect_row,
            Button::new("Connect")
                .with_style(ButtonStyle::Accent)
                .expanding(),
        );
        let ui = RowsUi::build(tree, ui_root);
        let inspector = Self {
            name: "Inspector".into(),
            panel,
            ui_root,
            header,
            script_chip,
            chip_action: None,
            card,
            tile,
            name_input,
            name_shown: String::new(),
            name_focused: false,
            empty,
            list,
            scroll,
            node: None,
            class: String::new(),
            rows: Vec::new(),
            keys: Vec::new(),
            captions: Vec::new(),
            sections: Vec::new(),
            row_sections: Vec::new(),
            folded: BTreeSet::new(),
            sliding: Vec::new(),
            dirty: false,
            row_actions: Vec::new(),
            extras: Vec::new(),
            extra_actions: Vec::new(),
            export_rows: Vec::new(),
            param_rows: Vec::new(),
            mode_row: None,
            group_field: None,
            ui,
            icons: None,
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

    /// Use `sheet` for the kind tile, the section chevrons and the row
    /// buttons (rows built from now on).
    pub fn set_icons(&mut self, sheet: IconSheet) {
        self.icons = Some(sheet);
        self.dirty = true;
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
        place::<HBox>(
            tree,
            self.card,
            Vec2::new(0.0, TAB_H),
            Vec2::new(r.w, CARD_H),
        );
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

    /// The row of property `key` (or the process mode's), unless its
    /// section is folded.
    fn row(&self, key: &str) -> Option<&PropRow> {
        self.rows
            .iter()
            .chain(&self.mode_row)
            .find(|r| r.key == key)
            .filter(|r| self.row_open(r))
    }

    /// `row`'s section is unfolded.
    fn row_open(&self, row: &PropRow) -> bool {
        self.row_sections
            .iter()
            .find(|(r, _)| *r == row.row)
            .is_none_or(|(_, key)| !self.folded.contains(key))
    }

    /// The rows' text fields of `key` (one for a number or a colour's hex,
    /// two for a `Vec2`).
    pub fn fields(&self, key: &str) -> Vec<NodeId> {
        self.row(key).map(PropRow::fields).unwrap_or_default()
    }

    /// The checkbox or list button of `key`.
    pub fn button(&self, key: &str) -> Option<NodeId> {
        self.row(key)?.button()
    }

    /// The colour swatch of `key`.
    pub fn swatch(&self, key: &str) -> Option<NodeId> {
        self.row(key)?.swatch()
    }

    /// Every row shown: the properties, the process mode, the exports,
    /// the parameters, but none in a folded section.
    pub fn all_rows(&self) -> Vec<&PropRow> {
        self.rows
            .iter()
            .chain(&self.mode_row)
            .chain(&self.export_rows)
            .chain(&self.param_rows)
            .filter(|r| self.row_open(r))
            .collect()
    }

    fn fold_key(&self, section: &str) -> String {
        format!("{}/{section}", self.class)
    }

    /// A section: a line, a header (a chevron and its name in small
    /// capitals; a click folds it) and a body for its rows, under
    /// `self.list`. Returns the rows' `VBox`: rows go there folded or
    /// not (a folded body is hidden, its rows kept).
    fn spawn_section(&mut self, ctx: &mut NodeContext, title: &str, caption: bool) -> NodeId {
        let key = self.fold_key(title);
        let folded = self.folded.contains(&key);
        let p = style::palette();
        let root = ctx.spawn_child(self.list, VBox::new().with_spacing(0.0).collapsing_hidden());
        // The line between sections, inset to the rows' edges.
        let line = ctx.spawn_child(
            root,
            HBox::new()
                .with_padding(Margins::new(space::XS, 0.0, space::XS, 0.0))
                .with_min_size(Vec2::new(0.0, 1.0)),
        );
        ctx.spawn_child(
            line,
            Panel::new()
                .with_background(p.line)
                .with_border(0.0, None)
                .with_min_size(Vec2::new(0.0, 1.0))
                .expanding(),
        );
        let mut b = Button::new(title.to_uppercase())
            .flat()
            .with_align(Alignment::Left)
            .with_font(FontRole::Strong)
            .with_text_color(p.text_secondary)
            .with_size(style::theme().font_size_small)
            .with_min_size(Vec2::new(0.0, SECTION_H));
        // The chevron's stroke sits a little inside its cell: this lines
        // it up with the labels under it.
        b.padding = Some(Vec2::new(space::XXS, 0.0));
        paint_header(&mut b, self.icons, title, folded);
        let header = ctx.spawn_child(root, b);
        let body = ctx.spawn_child(root, Panel::transparent().with_border(0.0, None));
        let rows = ctx.spawn_child(
            body,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_padding(Margins::new(space::XS, 0.0, 0.0, space::SECTION_GAP))
                .with_anchors(Anchors::TOP_WIDE),
        );
        place_body(ctx.tree(), body, !folded, None);
        if caption {
            self.captions.push(header);
        } else {
            self.extras.push(root);
        }
        self.sections.push(Section {
            key,
            title: title.to_string(),
            root,
            header,
            body,
            rows,
        });
        rows
    }

    /// Fold or unfold section `index` in place: its chevron turns and
    /// its body slides shut or open (`slide`; at once without, or with
    /// reduced motion). Nothing else changes.
    pub fn fold(&mut self, tree: &mut NodeTree, index: usize, slide: bool) {
        let Some(section) = self.sections.get(index).cloned() else {
            return;
        };
        if !self.folded.remove(&section.key) {
            self.folded.insert(section.key.clone());
        }
        let folded = self.folded.contains(&section.key);
        if let Some(b) = node_mut::<Button>(tree, section.header) {
            paint_header(b, self.icons, &section.title, folded);
        }
        let open = !folded;
        let at = self.sliding.iter().position(|s| s.body == section.body);
        if !slide || style::reduce_motion() {
            if let Some(at) = at {
                self.sliding.remove(at);
            }
            place_body(tree, section.body, open, None);
            return;
        }
        // Turning back mid-slide starts from where the body is.
        let (t, height) = match at.map(|a| self.sliding.remove(a)) {
            Some(s) => (1.0 - s.t, s.height),
            None => (0.0, rows_height(tree, section.rows)),
        };
        self.sliding.push(Slide {
            body: section.body,
            open,
            t,
            height,
        });
        place_body(
            tree,
            section.body,
            true,
            Some((slide_share(open, t), height)),
        );
    }

    /// Move the sliding bodies on by `dt` seconds; one done is left at
    /// its natural height, or hidden.
    pub fn slide(&mut self, tree: &mut NodeTree, dt: f32) {
        if self.sliding.is_empty() {
            return;
        }
        for s in &mut self.sliding {
            s.t = (s.t + dt / SLIDE_TIME).min(1.0);
            if s.t >= 1.0 {
                place_body(tree, s.body, s.open, None);
            } else {
                let share = slide_share(s.open, s.t);
                place_body(tree, s.body, true, Some((share, s.height)));
            }
        }
        self.sliding.retain(|s| s.t < 1.0);
    }

    /// Show `selected`: rebuild the rows if the node, its property shape
    /// or a fold changed, else update them in place.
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
            .filter(|(k, _)| !SECTION_KEYS.contains(k))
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
        let class = selected.and_then(|id| doc.class_of(id)).unwrap_or("Node");
        let script = extras.script.as_ref().map(|s| s.path.as_str());
        let chip = match selected {
            Some(id) => match doc.instance_of(id) {
                Some(path) => Chip::Instance(path.to_string()),
                None if doc.is_locked(id) => Chip::Locked,
                None => match script {
                    Some(path) => Chip::Script(path.to_string()),
                    None => Chip::NoScript(extras.editable),
                },
            },
            None => Chip::NoScript(false),
        };
        let tree = ctx.tree();
        set_label(
            tree,
            self.header,
            if selected.is_some() {
                class
            } else {
                "No node selected"
            },
        );
        if let Some(b) = node_mut::<Button>(tree, self.script_chip) {
            paint_chip(b, self.icons, &chip);
        }
        self.chip_action = match chip {
            Chip::Script(_) => Some(Action::Open),
            Chip::NoScript(true) => Some(Action::Attach),
            _ => None,
        };
        let placed = selected
            .and_then(|id| doc.tree().get(id))
            .is_some_and(|n| n.transform().is_some());
        self.paint_tile(tree, selected.map(|_| (class, placed)));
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
        // A name being typed stays, unless the selection changed.
        let typing = self.name_focused && self.node == selected;
        if !typing {
            set_field(tree, self.name_input, name.clone());
        }
        self.name_shown = name;
        let defaults = selected
            .and_then(|_| doc.classes().instantiate_node(class))
            .filter(|_| selected.is_some_and(|id| doc.instance_of(id).is_none()));
        let default_of = |key: &str| defaults.as_ref().and_then(|n| n.get_property(key));
        // Every field shows the stored value after an edit, the one
        // typed into too (a bad value is put back).
        let focused = None;
        let same = !self.dirty
            && self.node == selected
            && self.class == class
            && self.shown.overridden == extras.overridden
            && self.mode_row.is_some() == selected.is_some()
            && self.rows.len() == props.len()
            && self.rows.iter().zip(&props).all(|(r, (k, v, h))| {
                r.key == *k
                    && r.editor.as_ref().map(prop_row::editor_kind)
                        == Some(prop_row::kind_of(v, *h))
            });
        if same {
            let tree = ctx.tree();
            for (row, (_, v, _)) in self.rows.iter_mut().zip(props) {
                row.value = v;
                prop_row::refresh(tree, row, focused);
            }
            if let (Some(row), Some(id)) = (self.mode_row.as_mut(), selected) {
                row.value = Variant::String(doc.tree().process_mode(id).name().into());
                prop_row::refresh(tree, row, focused);
            }
            if self.shown != *extras {
                self.refresh_extras(ctx, extras, focused);
            }
            return;
        }
        self.dirty = false;
        let before = self.node;
        if self.node != selected {
            self.ui.close(ctx);
        }
        self.clear_extras(ctx);
        let captions = std::mem::take(&mut self.captions);
        for s in std::mem::take(&mut self.sections) {
            if captions.contains(&s.header) {
                ctx.despawn(s.root);
            }
        }
        self.rows.clear();
        self.mode_row = None;
        self.row_sections.clear();
        self.sliding.clear();
        self.row_actions.clear();
        self.keys.clear();
        self.node = selected;
        self.class = class.to_string();
        let mut section: Option<String> = None;
        let mut parent = self.list;
        for (key, v, hint) in props {
            let here = if TRANSFORM_KEYS.contains(&key) {
                "Transform".to_string()
            } else {
                class_title(class)
            };
            if section.as_ref() != Some(&here) {
                parent = self.spawn_section(ctx, &here, true);
                section = Some(here);
            }
            let overridden = extras.overridden.contains(&key);
            let is_file =
                RESOURCE_KEYS.iter().any(|(k, _)| *k == key) && matches!(v, Variant::String(_));
            let doc_text = selected.map_or("", |id| doc.property_doc(id, key));
            let spec = RowSpec {
                hint,
                doc: doc_text,
                mark: if overridden {
                    Mark::Overridden
                } else {
                    Mark::Plain
                },
                angle: angle_of(key, doc_text, &v),
                file: is_file,
                choose: ((class, key) == TWEEN_PROPERTY)
                    .then_some("Choose what it moves from its target's properties"),
                reset: true,
                reset_always: overridden,
                default: if overridden { None } else { default_of(key) },
                icons: self.icons,
                ..RowSpec::new(key, &v)
            };
            let row = prop_row::spawn_row(ctx, parent, &spec);
            let fold = self.fold_key(section.as_deref().unwrap_or_default());
            self.row_sections.push((row.row, fold));
            if let Some(b) = row.reset {
                let action = if overridden {
                    Action::Reset(key)
                } else {
                    Action::Default(key)
                };
                self.row_actions.push((b, action));
            }
            if let Some(b) = row.pick {
                self.row_actions.push((b, Action::Pick(key)));
            }
            self.rows.push(row);
            self.keys.push(key);
        }
        if let Some(id) = selected {
            // A plain `Node`'s own section is this one.
            if section.as_deref() != Some(NODE_SECTION) {
                parent = self.spawn_section(ctx, NODE_SECTION, true);
            }
            let v = Variant::String(doc.tree().process_mode(id).name().into());
            let spec = RowSpec {
                group: Group::Node,
                hint: PropertyHint::Enum(PROCESS_MODES),
                labels: Some(PROCESS_LABELS),
                doc: PROCESS_DOC,
                editable: !doc.is_locked(id),
                reset: true,
                default: Some(Variant::String(ProcessMode::Inherit.name().into())),
                icons: self.icons,
                ..RowSpec::new(PROCESS_KEY, &v)
            };
            let row = prop_row::spawn_row(ctx, parent, &spec);
            self.row_sections
                .push((row.row, self.fold_key(NODE_SECTION)));
            self.mode_row = Some(row);
        }
        if selected.is_some() {
            self.spawn_extras(ctx, extras);
            self.spawn_signals(ctx, extras);
        }
        self.shown = extras.clone();
        // The scroll stays when a section folds.
        if let Some(scroll) = node_mut::<ScrollContainer>(ctx.tree(), self.scroll)
            && before != selected
        {
            scroll.set_scroll(0.0);
        }
    }

    /// The kind tile: the class's icon on its kind's colour.
    fn paint_tile(&self, tree: &mut NodeTree, class: Option<(&str, bool)>) {
        let Some(b) = node_mut::<Button>(tree, self.tile) else {
            return;
        };
        let Some((class, placed)) = class else {
            return;
        };
        let icon = class_icon(class, placed);
        let colour = icon
            .kind()
            .map_or(style::palette().text_secondary, |k| k.color());
        b.tint = Some(Color::new(colour.r, colour.g, colour.b, 0.18));
        match self.icons {
            Some(sheet) => {
                let want = ButtonIcon {
                    size: 24.0,
                    only: true,
                    tint: Some(colour),
                    ..ButtonIcon::new(sheet.image(icon))
                };
                if b.icon != Some(want) {
                    b.set_icon(Some(want));
                }
            }
            None => {
                let letter: String = class.chars().take(1).collect();
                if b.text != letter {
                    b.set_text(letter);
                }
                b.text_color = Some(colour);
            }
        }
        if b.base().tooltip != class {
            b.base_mut().tooltip = class.to_string();
        }
    }

    /// The exports and parameters show new values: update them in place
    /// when their shape is the same, else rebuild the sections.
    fn refresh_extras(&mut self, ctx: &mut NodeContext, extras: &Extras, focused: Option<NodeId>) {
        let exports = extras
            .script
            .as_ref()
            .map(|s| s.exports.clone())
            .unwrap_or_default();
        let params = extras
            .material
            .as_ref()
            .map(|m| m.params.clone())
            .unwrap_or_default();
        let same_shape = |old: &Extras| {
            let keys = |e: &Extras| {
                (
                    e.script.as_ref().map(|s| {
                        (
                            s.path.clone(),
                            s.error.clone(),
                            s.exports
                                .iter()
                                .map(|(k, v, set)| (k.clone(), std::mem::discriminant(v), *set))
                                .collect::<Vec<_>>(),
                        )
                    }),
                    e.material.as_ref().map(|m| {
                        (
                            m.name.clone(),
                            m.error.clone(),
                            m.params
                                .iter()
                                .map(|(k, v, set, _)| (k.clone(), std::mem::discriminant(v), *set))
                                .collect::<Vec<_>>(),
                        )
                    }),
                    e.groups.clone(),
                    e.signals.clone(),
                    e.incoming.clone(),
                    e.editable,
                )
            };
            keys(old) == keys(extras)
        };
        if !same_shape(&self.shown) {
            self.clear_extras(ctx);
            self.spawn_extras(ctx, extras);
            self.spawn_signals(ctx, extras);
            self.shown = extras.clone();
            return;
        }
        let tree = ctx.tree();
        for row in &mut self.export_rows {
            if let Some((_, v, _)) = exports.iter().find(|(k, ..)| *k == row.key) {
                row.value = v.clone();
                prop_row::refresh(tree, row, focused);
            }
        }
        for row in &mut self.param_rows {
            if let Some((_, v, ..)) = params.iter().find(|(k, ..)| *k == row.key) {
                row.value = v.clone();
                prop_row::refresh(tree, row, focused);
            }
        }
        self.shown = extras.clone();
    }

    fn clear_extras(&mut self, ctx: &mut NodeContext) {
        for id in std::mem::take(&mut self.extras) {
            ctx.despawn(id);
        }
        for id in std::mem::take(&mut self.signal_nodes) {
            ctx.despawn(id);
        }
        let captions = &self.captions;
        self.sections.retain(|s| captions.contains(&s.header));
        let rows: Vec<NodeId> = self
            .export_rows
            .iter()
            .chain(&self.param_rows)
            .map(|r| r.row)
            .collect();
        self.row_sections.retain(|(r, _)| !rows.contains(r));
        let bodies: Vec<NodeId> = self.sections.iter().map(|s| s.body).collect();
        self.sliding.retain(|s| bodies.contains(&s.body));
        self.extra_actions.clear();
        self.signal_actions.clear();
        self.export_rows.clear();
        self.param_rows.clear();
        self.group_field = None;
    }

    /// A small icon button (a text one without the sheet).
    fn icon_button(&self, icon: Icon, text: &str, tip: &str) -> Button {
        let mut b = Button::new(text)
            .flat()
            .with_align(Alignment::Center)
            .with_min_size(Vec2::new(CONTROL_H, CONTROL_H))
            .with_tooltip(tip);
        if let Some(sheet) = self.icons {
            b.padding = Some(Vec2::ZERO);
            b.set_icon(Some(ButtonIcon {
                size: SMALL_ICON,
                only: true,
                tint: Some(style::palette().text_secondary),
                ..ButtonIcon::new(sheet.image(icon))
            }));
        }
        b
    }

    /// The Material, Script and Groups sections, after the rows.
    fn spawn_extras(&mut self, ctx: &mut NodeContext, extras: &Extras) {
        if self.node.is_none() || !extras.editable {
            return;
        }
        let p = style::palette();
        if let Some(material) = &extras.material {
            self.spawn_material(ctx, material);
        }
        let list = self.spawn_section(ctx, "Script", false);
        let fold = self.fold_key("Script");
        let path = extras.script.as_ref().map(|s| s.path.as_str());
        let row = ctx.spawn_child(
            list,
            HBox::new()
                .with_spacing(space::INLINE_GAP)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        match path {
            Some(path) => {
                ctx.spawn_child(
                    row,
                    Label::new(path)
                        .with_ellipsis()
                        .with_color(p.text)
                        .with_tooltip(path)
                        .with_min_size(Vec2::new(0.0, ROW_H))
                        .expanding(),
                );
                let open = self.icon_button(Icon::Script, "Open", "Open the script");
                let b = ctx.spawn_child(row, open);
                self.extra_actions.push((b, Action::Open));
                let change = self.icon_button(Icon::FolderOpen, "Change…", "Use another script…");
                let b = ctx.spawn_child(row, change);
                self.extra_actions.push((b, Action::Attach));
                let detach = self.icon_button(Icon::Close, "Detach", "Detach the script");
                let b = ctx.spawn_child(row, detach);
                self.extra_actions.push((b, Action::Detach));
            }
            None => {
                ctx.spawn_child(
                    row,
                    Label::new("No script")
                        .with_color(p.text_muted)
                        .with_min_size(Vec2::new(0.0, ROW_H))
                        .expanding(),
                );
                let b = ctx.spawn_child(
                    row,
                    Button::new("Attach…").with_min_size(Vec2::new(0.0, CONTROL_H)),
                );
                self.extra_actions.push((b, Action::Attach));
            }
        }
        if let Some(script) = &extras.script {
            if let Some(e) = &script.error {
                ctx.spawn_child(
                    list,
                    Label::new(e.clone())
                        .with_color(p.error)
                        .with_min_size(Vec2::new(0.0, ROW_H)),
                );
            }
            for (key, value, set) in &script.exports {
                let tip = script.docs.get(key).map_or("", String::as_str);
                let spec = RowSpec {
                    group: Group::Export,
                    doc: tip,
                    mark: if *set { Mark::Set } else { Mark::Plain },
                    reset: true,
                    reset_always: *set,
                    icons: self.icons,
                    ..RowSpec::new(key, value)
                };
                let row = prop_row::spawn_row(ctx, list, &spec);
                self.row_sections.push((row.row, fold.clone()));
                if let Some(b) = row.button()
                    && matches!(value, Variant::Bool(_))
                {
                    self.extra_actions
                        .push((b, Action::ToggleExport(key.clone())));
                }
                if let Some(b) = row.reset {
                    self.extra_actions
                        .push((b, Action::ResetExport(key.clone())));
                }
                self.export_rows.push(row);
            }
        }
        let list = self.spawn_section(ctx, "Groups", false);
        for g in &extras.groups {
            let row = ctx.spawn_child(
                list,
                HBox::new()
                    .with_spacing(space::INLINE_GAP)
                    .with_min_size(Vec2::new(0.0, ROW_H)),
            );
            ctx.spawn_child(
                row,
                Label::new(g.clone())
                    .with_ellipsis()
                    .with_min_size(Vec2::new(0.0, ROW_H))
                    .expanding(),
            );
            let remove = self.icon_button(Icon::Close, "×", "Take the node out of this group");
            let b = ctx.spawn_child(row, remove);
            self.extra_actions.push((b, Action::RemoveGroup(g.clone())));
        }
        let row = ctx.spawn_child(
            list,
            HBox::new()
                .with_spacing(space::INLINE_GAP)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let field = ctx.spawn_child(
            row,
            TextInput::new()
                .with_placeholder("Group name")
                .with_min_size(Vec2::new(0.0, CONTROL_H))
                .expanding(),
        );
        self.group_field = Some(field);
        let b = ctx.spawn_child(
            row,
            Button::new("Add").with_min_size(Vec2::new(0.0, CONTROL_H)),
        );
        self.extra_actions.push((b, Action::AddGroup));
    }

    /// The Material section (v0.4 L2), named after the shader: one row
    /// per parameter, brighter when the scene sets it, with a reset.
    fn spawn_material(&mut self, ctx: &mut NodeContext, material: &MaterialView) {
        let title = shader_title(&material.name);
        let list = self.spawn_section(ctx, &title, false);
        let fold = self.fold_key(&title);
        if let Some(e) = &material.error {
            ctx.spawn_child(
                list,
                Label::new(e.chars().take(60).collect::<String>())
                    .with_color(style::palette().error)
                    .with_min_size(Vec2::new(0.0, ROW_H)),
            );
        }
        for (key, value, set, tip) in &material.params {
            let spec = RowSpec {
                group: Group::Param,
                doc: tip,
                mark: if *set { Mark::Set } else { Mark::Plain },
                reset: true,
                reset_always: *set,
                range: material.ranges.get(key).copied(),
                default: material.defaults.get(key).cloned(),
                icons: self.icons,
                ..RowSpec::new(key, value)
            };
            let row = prop_row::spawn_row(ctx, list, &spec);
            self.row_sections.push((row.row, fold.clone()));
            if let Some(b) = row.button()
                && matches!(value, Variant::Bool(_))
            {
                self.extra_actions
                    .push((b, Action::ToggleParam(key.clone())));
            }
            if let Some(b) = row.reset {
                self.extra_actions
                    .push((b, Action::ResetParam(key.clone())));
            }
            self.param_rows.push(row);
        }
    }

    /// The text field of the material parameter `key`.
    pub fn param_field(&self, key: &str) -> Option<NodeId> {
        self.param_rows
            .iter()
            .find(|r| r.key == key)?
            .fields()
            .first()
            .copied()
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
            let row = ctx.spawn_child(list, HBox::new().with_spacing(space::INLINE_GAP));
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
                let row = ctx.spawn_child(list, HBox::new().with_spacing(space::INLINE_GAP));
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
                let row = ctx.spawn_child(list, HBox::new().with_spacing(space::INLINE_GAP));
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

    /// The action of `button`, if it is one of the E4 buttons or the
    /// script chip.
    pub fn action_of(&self, button: NodeId) -> Option<Action> {
        if button == self.script_chip {
            return self.chip_action.clone();
        }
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
        self.export_rows
            .iter()
            .find(|r| r.key == key)?
            .fields()
            .first()
            .copied()
    }

    /// The command a row's ask makes, for the node shown.
    fn command_of(&self, act: RowAct) -> Option<Asked> {
        use EditorCommand as C;
        let node = self.node?;
        let property = |key: &str| self.keys.iter().copied().find(|k| *k == key);
        Some(match act {
            RowAct::Edit {
                group: Group::Property,
                key,
                edit,
            } => Asked::Edit(node, property(&key)?, edit),
            RowAct::Drag {
                group: Group::Property,
                key,
                value,
                done,
            } => Asked::Command(C::Inspect(InspectCommand::Drag {
                node,
                key,
                value,
                done,
            })),
            RowAct::Reset {
                group: Group::Property,
                key,
            } => {
                let key = property(&key)?;
                let row = self.row(key)?;
                if row.reset_always {
                    Asked::Command(C::ResetOverride(key))
                } else {
                    Asked::Command(C::Inspect(InspectCommand::Default {
                        node,
                        key: key.to_string(),
                    }))
                }
            }
            RowAct::Pick {
                group: Group::Property,
                key,
            } => Asked::Command(C::Pick(PickFor::Property(property(&key)?))),
            RowAct::Edit {
                group: Group::Export,
                key,
                edit,
            } => Asked::Command(C::SetExport {
                key,
                text: Some(edit_text(edit)),
            }),
            // An export takes text: a colour dragged is set at the end.
            RowAct::Drag {
                group: Group::Export,
                key,
                value,
                done,
            } => {
                if !done {
                    return None;
                }
                Asked::Command(C::SetExport {
                    key,
                    text: Some(edit_text(Edit::Set(value))),
                })
            }
            RowAct::Reset {
                group: Group::Export,
                key,
            } => Asked::Command(C::SetExport { key, text: None }),
            RowAct::Edit {
                group: Group::Param,
                key,
                edit: Edit::Part { text, .. },
            } => Asked::Command(C::SetMaterialParam {
                key,
                text: Some(text),
            }),
            RowAct::Edit {
                group: Group::Param,
                key,
                edit: Edit::Set(value),
            } => Asked::Command(C::Inspect(InspectCommand::Param {
                key,
                value,
                drag: None,
            })),
            RowAct::Drag {
                group: Group::Param,
                key,
                value,
                done,
            } => Asked::Command(C::Inspect(InspectCommand::Param {
                key,
                value,
                drag: Some(done),
            })),
            RowAct::Reset {
                group: Group::Param,
                key,
            } => Asked::Command(C::SetMaterialParam { key, text: None }),
            RowAct::Edit {
                group: Group::Node,
                edit: Edit::Set(Variant::String(name)),
                ..
            } => Asked::Command(C::Inspect(InspectCommand::ProcessMode {
                node,
                mode: ProcessMode::from_name(&name)?,
            })),
            RowAct::Reset {
                group: Group::Node, ..
            } => Asked::Command(C::Inspect(InspectCommand::ProcessMode {
                node,
                mode: ProcessMode::Inherit,
            })),
            RowAct::Edit {
                group: Group::Node, ..
            }
            | RowAct::Drag {
                group: Group::Node, ..
            }
            | RowAct::Pick { .. } => return None,
        })
    }

    /// The name field, the popups or a scrub has Escape.
    pub fn takes_escape(tree: &NodeTree, id: NodeId) -> bool {
        tree.get_as::<Inspector>(id).is_some_and(|i| {
            i.ui.busy(tree)
                || tree
                    .get_as::<UiRoot>(i.ui_root)
                    .and_then(|r| r.focused())
                    .is_some_and(|f| f == i.name_input)
        })
    }

    /// One of the inspector's popups covers `pos`.
    pub fn covers_at(tree: &NodeTree, id: NodeId, pos: Vec2) -> bool {
        tree.get_as::<Inspector>(id)
            .is_some_and(|i| i.ui.covers(tree, pos))
    }

    /// Each frame: the name field (Escape puts the name back, leaving it
    /// renames), then the rows' popups, scrubs and hover.
    fn frame(&mut self, ctx: &mut NodeContext, me: NodeId) {
        let input = ctx.input().clone();
        let tree = ctx.tree();
        let focused = tree
            .get_as::<UiRoot>(self.ui_root)
            .and_then(|r| r.focused());
        let name_focused = focused == Some(self.name_input);
        let text = tree
            .get_as::<TextInput>(self.name_input)
            .map(|f| f.text().to_string())
            .unwrap_or_default();
        if name_focused && input.is_key_pressed(ember_input::Key::Escape) {
            set_field(tree, self.name_input, self.name_shown.clone());
            if let Some(root) = node_mut::<UiRoot>(tree, self.ui_root) {
                root.request_focus(None);
            }
            self.name_focused = false;
        } else {
            if self.name_focused
                && !name_focused
                && self.node.is_some()
                && !text.trim().is_empty()
                && text != self.name_shown
            {
                self.name_shown = text.clone();
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Rename(text),
                });
            }
            self.name_focused = name_focused;
        }
        if self.node.is_none() || self.page != Page::Properties {
            return;
        }
        // No area while a dialog or popup over the dock takes the pointer:
        // no row lights, no label starts a scrub.
        let pos = ctx.input().mouse_pos;
        let area = prop_row::rect_of(ctx.tree(), self.scroll)
            .filter(|_| prop_row::reaches(ctx.tree(), self.scroll, pos))
            .unwrap_or_default();
        let rows: Vec<PropRow> = self.all_rows().into_iter().cloned().collect();
        let refs: Vec<&PropRow> = rows.iter().collect();
        let mut ui = self.ui.clone();
        let acts = ui.frame(ctx, &refs, area, self.icons);
        self.ui = ui;
        for act in acts {
            if let Some(asked) = self.command_of(act) {
                asked.send(ctx, me);
            }
        }
    }
}

/// What the script chip under the name says.
#[derive(Clone, Debug, PartialEq)]
enum Chip {
    /// The node's script: a click opens it.
    Script(String),
    /// None; `true` when one can be attached (a click does).
    NoScript(bool),
    /// An instance of this scene.
    Instance(String),
    /// Inside an instance: nothing can change here.
    Locked,
}

/// Paint the script chip for `chip`.
fn paint_chip(b: &mut Button, icons: Option<IconSheet>, chip: &Chip) {
    let p = style::palette();
    let (icon, text, tip, colour) = match chip {
        Chip::Script(path) => (
            Icon::Script,
            script_name(path),
            format!("Open {path}"),
            p.text_secondary,
        ),
        Chip::NoScript(true) => (
            Icon::NewScript,
            "No script".to_string(),
            "Attach a script…".to_string(),
            p.text_muted,
        ),
        Chip::NoScript(false) => (
            Icon::Script,
            "No script".to_string(),
            String::new(),
            p.text_muted,
        ),
        Chip::Instance(path) => (
            Icon::Link,
            format!("Instance of {}", script_name(path)),
            format!("An instance of {path}"),
            p.text_secondary,
        ),
        Chip::Locked => (
            Icon::Lock,
            "In an instance".to_string(),
            "Part of an instance: change it in its own scene".to_string(),
            p.text_muted,
        ),
    };
    if b.text != text {
        b.set_text(text);
    }
    if b.text_color != Some(colour) {
        b.text_color = Some(colour);
    }
    if b.base().tooltip != tip {
        b.base_mut().tooltip = tip;
    }
    if let Some(sheet) = icons {
        let want = ButtonIcon {
            size: CHIP_ICON,
            tint: Some(colour),
            ..ButtonIcon::new(sheet.image(icon))
        };
        if b.icon != Some(want) {
            b.set_icon(Some(want));
        }
    }
}

/// A section header's chevron (down when open, right when folded) and
/// tooltip.
fn paint_header(b: &mut Button, icons: Option<IconSheet>, title: &str, folded: bool) {
    let p = style::palette();
    let tip = if folded {
        "Show this section"
    } else {
        "Fold this section"
    };
    if b.base().tooltip != tip {
        b.base_mut().tooltip = tip.to_string();
    }
    let chevron = if folded {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    match icons {
        Some(sheet) => {
            let want = ButtonIcon {
                size: SMALL_ICON,
                tint: Some(p.text_muted),
                ..ButtonIcon::new(sheet.image(chevron))
            };
            if b.icon != Some(want) {
                b.set_icon(Some(want));
            }
        }
        None => {
            let text = format!(
                "{}  {}",
                if folded { "›" } else { "▾" },
                title.to_uppercase()
            );
            if b.text != text {
                b.set_text(text);
            }
        }
    }
}

/// What the inspector sends up.
enum Asked {
    Edit(NodeId, &'static str, Edit),
    Command(EditorCommand),
}

impl Asked {
    fn send(self, ctx: &mut NodeContext, me: NodeId) {
        match self {
            Asked::Edit(node, key, edit) => ctx.emit(PropertyEdited {
                sender: me,
                node,
                key,
                edit,
            }),
            Asked::Command(command) => ctx.emit(CommandRequested {
                sender: me,
                command,
            }),
        }
    }
}

/// An edit as the text a script export takes.
fn edit_text(edit: Edit) -> String {
    match edit {
        Edit::Part { text, .. } => text,
        Edit::Set(Variant::Color(c)) => style::hex_text(c),
        Edit::Set(v) => value::format(&v),
    }
}

/// `scripts/player.luau` → `player.luau`.
fn script_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// A material's section title: its shader's name (`outline`,
/// `shaders/glow.eshader` → "Glow").
pub fn shader_title(name: &str) -> String {
    let file = name.trim().rsplit('/').next().unwrap_or(name);
    let stem = file.split('.').next().unwrap_or(file);
    let title = humanise(stem);
    if title.is_empty() {
        "Material".into()
    } else {
        title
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
            let Some(mut i) = node_mut::<Inspector>(ctx.tree(), me).cloned() else {
                return;
            };
            // A section header folds its section, in place.
            if let Some(index) = i.sections.iter().position(|s| s.header == ev.button) {
                i.fold(ctx.tree(), index, true);
                store(ctx, me, i);
                return;
            }
            let rows: Vec<PropRow> = i.all_rows().into_iter().cloned().collect();
            let refs: Vec<&PropRow> = rows.iter().collect();
            let ui_root = i.ui_root;
            let asked = i.ui.click(ctx, ui_root, &refs, ev.button);
            let command = asked.flatten().and_then(|act| i.command_of(act));
            store(ctx, me, i);
            if let Some(asked) = command {
                asked.send(ctx, me);
            }
        });
        // A pick from an enum's list (the `UiRoot` runs it).
        ctx.connect::<OptionPicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(i) = node_mut::<Inspector>(ctx.tree(), me).cloned() else {
                return;
            };
            let act = i.ui.picked(&i.all_rows(), ev);
            if let Some(asked) = act.and_then(|act| i.command_of(act)) {
                asked.send(ctx, me);
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut i) = node_mut::<Inspector>(ctx.tree(), me).cloned() else {
                return;
            };
            if i.group_field == Some(ev.input) {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Group {
                        name: ev.text.clone(),
                        add: true,
                    },
                });
                return;
            }
            if i.name_input == ev.input {
                i.name_shown = ev.text.clone();
                store(ctx, me, i);
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::Rename(ev.text.clone()),
                });
                return;
            }
            let rows: Vec<PropRow> = i.all_rows().into_iter().cloned().collect();
            let refs: Vec<&PropRow> = rows.iter().collect();
            let asked = i.ui.submit(ctx.tree(), &refs, ev.input, &ev.text);
            let command = asked.flatten().and_then(|act| i.command_of(act));
            store(ctx, me, i);
            if let Some(asked) = command {
                asked.send(ctx, me);
            }
        });
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        self.slide(ctx.tree(), dt);
        self.frame(ctx, me);
    }
}

/// Store `inspector` back as the dock node `me`.
fn store(ctx: &mut NodeContext, me: NodeId, inspector: Inspector) {
    if let Some(slot) = node_mut::<Inspector>(ctx.tree(), me) {
        *slot = inspector;
    }
}

// --- The editor's side ------------------------------------------------

impl EditorApp {
    /// Apply one of the inspector's D7.5 asks.
    pub(super) fn inspect_command(&mut self, command: InspectCommand) {
        self.inspector_stale = true;
        match command {
            InspectCommand::Refresh => {}
            InspectCommand::Drag {
                node,
                key,
                value,
                done,
            } => {
                let r = self.doc.gesture_set(node, &key, &value);
                if done {
                    self.doc.end_gesture();
                }
                self.status = match r {
                    Ok(()) => format!(
                        "{key} = {}",
                        self.doc.property_text(node, &key).unwrap_or_default()
                    ),
                    Err(e) => {
                        self.doc.cancel_gesture();
                        e.to_string()
                    }
                };
            }
            InspectCommand::Default { node, key } => {
                let default = self
                    .doc
                    .class_of(node)
                    .and_then(|class| self.doc.classes().instantiate_node(class))
                    .and_then(|n| n.get_property(&key));
                let Some(v) = default else {
                    self.status = format!("{key} has no default");
                    return;
                };
                let r = self.doc.set_property(node, &key, &v);
                self.report(&format!("{} back to its default", humanise(&key)), r);
            }
            InspectCommand::ProcessMode { node, mode } => {
                let r = self.doc.set_process_mode(node, mode);
                let name = self.node_path(node);
                let label = PROCESS_MODES
                    .iter()
                    .position(|n| *n == mode.name())
                    .map_or("", |i| PROCESS_LABELS[i].0);
                self.report(&format!("{name}: {label} (Ctrl+Z to undo)"), r);
            }
            InspectCommand::Param { key, value, drag } => {
                let Some(id) = self.selected.filter(|&id| self.doc.is_live(id)) else {
                    return;
                };
                let mut params = self
                    .doc
                    .tree()
                    .get(id)
                    .and_then(|n| n.material().map(|m| m.params.clone()))
                    .unwrap_or_default();
                params.set(&key, value);
                let map = Variant::Map(params.0);
                let r = match drag {
                    None => self.doc.set_property(id, "material_params", &map),
                    Some(done) => {
                        let r = self.doc.gesture_set(id, "material_params", &map);
                        if done {
                            self.doc.end_gesture();
                        }
                        r
                    }
                };
                if let Err(e) = r {
                    self.doc.cancel_gesture();
                    self.status = e.to_string();
                } else {
                    self.status = format!("Set {key}");
                }
            }
        }
    }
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
            Action::Default(key) => C::Inspect(InspectCommand::Default {
                node,
                key: key.to_string(),
            }),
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
            Action::ResetParam(key) => C::SetMaterialParam { key, text: None },
            Action::ToggleParam(key) => {
                let on = i
                    .shown
                    .material
                    .as_ref()
                    .and_then(|m| m.params.iter().find(|(k, ..)| *k == key))
                    .and_then(|(_, v, ..)| v.as_bool())
                    .unwrap_or(false);
                C::SetMaterialParam {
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
