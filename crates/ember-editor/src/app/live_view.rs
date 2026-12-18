//! The live inspector (D4, ADR-102): while the game plays, the right
//! dock can show a running node, picked in the game (Pick) or in the
//! Scene tab's running tree (its "Running" toggle), its values following
//! the game; changes typed into it go to the running game. **Keep**
//! writes the selected node's changes into the open scene, **Keep all**
//! every change, each as one undo step.
//!
//! Play is quiet (v0.4 D7.6): nothing shows by itself when a game
//! starts. The live inspector comes after a pick, and **Back to scene**
//! gives the dock the scene's inspector again.
//!
//! ```text
//!  ● Live                    [Back to scene]   (the dock's own colours)
//!  Player
//!  Sprite · Player
//!  [Keep] [Keep all (3)]
//!  2 changes, not in the scene until Keep.   (one line: why not, when not)
//!  ─ PROPERTIES
//!  Position   X [ 120 ]  Y [ 64 ]  ↺       (changed: the field's border
//!  Speed        [ 300          ]            in the `changed` colour, ↺
//!                                            puts it back)
//! ```
//!
//! The rows are the inspector's ([`super::prop_row`], v0.4 D7.5): a
//! label drag scrubs, a list opens, a swatch opens the colour picker.
//!
//! Values are read again ten times a second and the tree four times a
//! second, never in a field being typed into. A field once clicked
//! takes the keys from the game; Enter sets the value and gives them
//! back, Escape gives them back.
//!
//! The data (the tree, a node's values, the changes and Keep) is in
//! [`crate::live`], headless; [`EditorApp`]'s `live_*` methods and
//! [`EditorApp::keep`] are what a tool driving the editor (D6) calls.

use super::inspector::PAD;
use super::prop_row::{self, Group, Mark, PropRow, RowAct, RowSpec, RowsUi, angle_of};
use super::style::{self, ROW_H, space};
use super::{
    CommandRequested, Edit, EditorApp, EditorCommand, EditorLayout, Inspector, Outline, TAB_H, add,
    node_mut, pin_panel, place, set_button, set_label, set_visible, with_panel,
};
use crate::live::{KeepReport, Live, LiveChange, LiveKey, LiveNode, LiveRow};
use crate::play::OutputLine;
use crate::value;
use ember_core::Variant;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// Seconds between two readings of the shown node's values.
pub const LIVE_EVERY: f32 = 0.1;
/// Seconds between two readings of the running tree.
pub const TREE_EVERY: f32 = 0.25;
/// Rows the Game tree shows at most; the rest is counted.
pub const MAX_LIVE_ROWS: usize = 300;
/// The node card: name, class, the Keep row and its line.
const CARD_H: f32 = 112.0;

/// What the live inspector says with no node, in two short lines.
const EMPTY_LINES: (&str, &str) = (
    "Pick a node in the game or the",
    "running tree: its values follow.",
);
/// … and once the game freed the node shown.
const GONE_LINES: (&str, &str) = (
    "The game freed this node.",
    "Keep all can still keep its changes.",
);

/// What the Game tree and the live inspector ask of the editor.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveAsk {
    /// Show this running node.
    Select(NodeId),
    /// Change a value (a property or a script export) of a running node.
    Set {
        node: NodeId,
        key: String,
        edit: Edit,
    },
    /// Put a changed value back as it was, and forget the change.
    Revert { node: NodeId, key: String },
    /// Write this node's changes (`None`: every change) into the scene.
    Keep(Option<NodeId>),
}

/// Queue `ask` on the `EditorApp` above the node the handler runs on.
pub(crate) fn ask(ctx: &mut NodeContext, ask: LiveAsk) {
    let mut at = Some(ctx.current_id());
    let tree = ctx.tree();
    while let Some(id) = at {
        if let Some(app) = node_mut::<EditorApp>(tree, id) {
            app.live.asks.push(ask);
            return;
        }
        at = tree.parent(id);
    }
}

/// The editor's live state while playing.
#[derive(Debug, Default)]
pub struct LiveView {
    /// The changes not kept yet, and the running node shown.
    pub state: Live,
    asks: Vec<LiveAsk>,
    /// The live inspector's panel node.
    pub(super) panel: Option<NodeId>,
    /// The live panels show (the game plays).
    on: bool,
    /// The Play session they show.
    session: u64,
    values_in: f32,
    tree_in: f32,
    /// The Game tree's rows as last built: node and depth.
    shape: Vec<(NodeId, usize)>,
    /// Read again now, not at the next tick.
    dirty: bool,
    /// Give the keys back to the game (a value was entered).
    blur: bool,
    /// The scene's node for the one shown, to select after Stop.
    selected_doc: Option<NodeId>,
    /// Pick mode (ADR-106): a click in the game view picks the node
    /// under it instead of reaching the game.
    picking: bool,
    /// The Scene tab shows the running tree (its "Running" toggle).
    tree_on: bool,
    /// The right dock shows the live inspector (after a pick, until
    /// "Back to scene").
    inspect: bool,
    /// What the panels show now: the running tree, the live inspector,
    /// and the Running toggle.
    shown: (bool, bool, bool),
}

/// What the Keep row says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeepSummary {
    /// Changes of the node shown, and whether they can be kept.
    pub node: usize,
    pub keepable: bool,
    /// Every change not kept yet.
    pub all: usize,
    /// The node shown was freed by the game.
    pub gone: bool,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorLiveInspector"]
pub struct LiveInspector {
    pub name: String,
    pub panel: NodeId,
    pub ui_root: NodeId,
    pub title: NodeId,
    /// Gives the dock the scene's inspector again.
    pub back: NodeId,
    pub card: NodeId,
    /// The running node's name, and its class and path.
    pub node_name: NodeId,
    pub header: NodeId,
    pub keep: NodeId,
    pub keep_all: NodeId,
    /// One line under Keep: why the node's changes cannot be kept, or
    /// how many wait for Keep.
    pub origin: NodeId,
    /// Shown with nothing selected, or the node gone.
    pub empty: NodeId,
    /// Two lines: the dock is narrow and a label does not wrap.
    pub empty_text: NodeId,
    pub empty_more: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// The running node the rows show.
    pub node: Option<NodeId>,
    pub fields: Vec<PropRow>,
    pub captions: Vec<NodeId>,
    /// The enum list, the colour picker, scrubs and hover.
    pub ui: RowsUi,
}

impl LiveInspector {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_border(1.0, Some(style::palette().line))
                .hidden(),
        );
        let p = style::palette();
        let strip = add(
            tree,
            panel,
            Panel::new()
                .with_background(p.chrome)
                .with_border(0.0, None)
                .with_anchors(Anchors::TOP_WIDE)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        let row = add(
            tree,
            strip,
            HBox::new()
                .with_spacing(space::SM)
                .with_padding(Margins::new(PAD, 0.0, space::XS, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        add(
            tree,
            row,
            Label::new("●")
                .with_size(9.0)
                .with_color(p.playing_frame)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        let title = add(
            tree,
            row,
            Label::new("Live")
                .with_font(FontRole::Strong)
                .with_color(p.playing_text)
                .with_min_size(Vec2::new(0.0, TAB_H)),
        );
        style::spacer(tree, row);
        let back = add(
            tree,
            row,
            Button::new("Back to scene")
                .flat()
                .with_tooltip("Show the scene's inspector again; the game plays on")
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let card = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .with_padding(Margins::new(PAD, PAD, PAD, 0.0))
                .with_offset(Vec2::new(0.0, TAB_H)),
        );
        let node_name = add(
            tree,
            card,
            Label::new("")
                .with_ellipsis()
                .with_size(theme.font_size_large),
        );
        let header = add(
            tree,
            card,
            Label::new("")
                .with_ellipsis()
                .with_size(theme.font_size_small)
                .with_color(style::palette().text_muted),
        );
        let keep_row = add(tree, card, HBox::new().with_spacing(space::INLINE_GAP));
        let keep = add(
            tree,
            keep_row,
            Button::new("Keep")
                .with_style(ButtonStyle::Accent)
                .with_tooltip("Write this node's changes into the scene")
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let keep_all = add(
            tree,
            keep_row,
            Button::new("Keep all")
                .with_tooltip("Write every change into the scene")
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let origin = add(
            tree,
            card,
            Label::new("")
                .with_ellipsis()
                .with_size(theme.font_size_small)
                .with_color(style::palette().text_muted),
        );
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
            Label::new("No running node shown").with_size(theme.font_size_large),
        );
        let empty_text = add(
            tree,
            empty,
            Label::new(EMPTY_LINES.0).with_color(theme.text_dim),
        );
        let empty_more = add(
            tree,
            empty,
            Label::new(EMPTY_LINES.1).with_color(theme.text_dim),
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
                .with_spacing(space::ROW_GAP)
                .with_padding(Margins::new(PAD, space::SM, PAD - space::XS, PAD)),
        );
        let ui = RowsUi::build(tree, ui_root);
        let me = Self {
            name: "LiveInspector".into(),
            panel,
            ui_root,
            title,
            back,
            card,
            node_name,
            header,
            keep,
            keep_all,
            origin,
            empty,
            empty_text,
            empty_more,
            scroll,
            list,
            node: None,
            fields: Vec::new(),
            captions: Vec::new(),
            ui,
        };
        me.place(tree, layout);
        me
    }

    /// Fit the panel to the inspector's place.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let r = layout.inspector();
        pin_panel(tree, self.panel, r, layout.window);
        let top = TAB_H + CARD_H;
        place::<VBox>(tree, self.card, Vec2::new(0.0, TAB_H), Vec2::new(r.w, 0.0));
        place::<ScrollContainer>(
            tree,
            self.scroll,
            Vec2::new(0.0, top),
            Vec2::new(r.w, (r.h - top).max(0.0)),
        );
    }

    fn field(&self, key: &str) -> Option<&PropRow> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// The text fields of `key` (one, or one per part).
    pub fn fields_of(&self, key: &str) -> Vec<NodeId> {
        self.field(key).map(PropRow::fields).unwrap_or_default()
    }

    /// The checkbox or list button of `key`.
    pub fn button_of(&self, key: &str) -> Option<NodeId> {
        self.field(key)?.button()
    }

    /// The reset button of a changed `key` (it puts the value back).
    pub fn revert_of(&self, key: &str) -> Option<NodeId> {
        let f = self.field(key)?;
        f.reset.filter(|_| f.mark == Mark::Changed)
    }

    /// Is `id` one of the value fields (typing in it takes the keys)?
    pub fn owns_field(&self, id: NodeId) -> bool {
        id == self.ui.color.hex || self.fields.iter().any(|f| f.fields().contains(&id))
    }

    /// Show `node` (`None`: nothing, or `gone`), rebuilding the rows
    /// when the node or its values' shape changed, else updating them
    /// in place, but never the `focused` field.
    pub fn show(
        &mut self,
        ctx: &mut NodeContext,
        node: Option<&LiveNode>,
        summary: &KeepSummary,
        focused: Option<NodeId>,
    ) {
        let tree = ctx.tree();
        set_visible(tree, self.card, node.is_some());
        set_visible(tree, self.scroll, node.is_some());
        set_visible(tree, self.empty, node.is_none());
        let (first, second) = if summary.gone {
            GONE_LINES
        } else {
            EMPTY_LINES
        };
        set_label(tree, self.empty_text, first);
        set_label(tree, self.empty_more, second);
        set_button(
            tree,
            self.keep_all,
            match summary.all {
                0 => "Keep all".to_string(),
                n => format!("Keep all ({n})"),
            },
        );
        if let Some(b) = node_mut::<Button>(tree, self.keep_all) {
            b.set_disabled(summary.all == 0);
        }
        if let Some(b) = node_mut::<Button>(tree, self.keep) {
            b.set_disabled(summary.node == 0 || !summary.keepable);
        }
        let Some(node) = node else {
            self.clear(ctx);
            return;
        };
        set_label(tree, self.node_name, node.name.clone());
        set_label(tree, self.header, format!("{} · {}", node.class, node.path));
        // One line: why not, or how many wait.
        let p = style::palette();
        let (line, colour) = match (&node.origin, summary.node) {
            (Err(why), _) => (why.reason().to_string(), p.accent_fg),
            (Ok(_), 0) => (
                "Changes go to the game until Keep.".to_string(),
                p.text_muted,
            ),
            (Ok(_), 1) => ("1 change, not in the scene until Keep.".to_string(), p.text),
            (Ok(_), n) => (format!("{n} changes, not in the scene until Keep."), p.text),
        };
        set_label(tree, self.origin, line.clone());
        if let Some(l) = node_mut::<Label>(tree, self.origin) {
            l.color = Some(colour);
            // Cut short in a narrow dock: whole in the tooltip.
            if l.base().tooltip != line {
                l.base_mut().tooltip = line;
            }
        }
        let shape = |key: &str, v: &Variant, hint, editable: bool, changed: bool| {
            (
                key.to_string(),
                editable.then(|| prop_row::kind_of(v, hint)),
                changed,
            )
        };
        let same = self.node == Some(node.id)
            && self.fields.len() == node.values.len()
            && self.fields.iter().zip(&node.values).all(|(f, v)| {
                let old = (
                    f.key.clone(),
                    f.editor.as_ref().map(prop_row::editor_kind),
                    f.mark == Mark::Changed,
                );
                old == shape(v.key.name(), &v.value, v.hint, v.editable, v.changed)
            });
        if same {
            let tree = ctx.tree();
            for (f, v) in self.fields.iter_mut().zip(&node.values) {
                f.value = v.value.clone();
                prop_row::refresh(tree, f, focused);
            }
            return;
        }
        let before = self.node;
        self.clear(ctx);
        if before != Some(node.id) {
            self.ui.close(ctx);
        }
        self.node = Some(node.id);
        let mut section = None;
        for v in &node.values {
            let here = match &v.key {
                LiveKey::Property(_) => "Properties".to_string(),
                LiveKey::Export(_) => match &node.script {
                    Some(path) => format!("Script · {path}"),
                    None => "Script".to_string(),
                },
            };
            if section.as_ref() != Some(&here) {
                let c = ctx.spawn_child(
                    self.list,
                    style::caption(&here).with_min_size(Vec2::new(0.0, ROW_H)),
                );
                self.captions.push(c);
                section = Some(here);
            }
            let key = v.key.name();
            let spec = RowSpec {
                group: match v.key {
                    LiveKey::Property(_) => Group::Property,
                    LiveKey::Export(_) => Group::Export,
                },
                hint: v.hint,
                mark: if v.changed {
                    Mark::Changed
                } else {
                    Mark::Plain
                },
                editable: v.editable,
                angle: angle_of(key, "", &v.value),
                reset: v.changed,
                reset_always: v.changed,
                ..RowSpec::new(key, &v.value)
            };
            let field = prop_row::spawn_row(ctx, self.list, &spec);
            self.fields.push(field);
        }
        if let Some(scroll) = node_mut::<ScrollContainer>(ctx.tree(), self.scroll)
            && before != Some(node.id)
        {
            scroll.set_scroll(0.0);
        }
    }

    fn clear(&mut self, ctx: &mut NodeContext) {
        for f in std::mem::take(&mut self.fields) {
            ctx.despawn(f.row);
        }
        for c in std::mem::take(&mut self.captions) {
            ctx.despawn(c);
        }
        self.node = None;
    }

    /// What a click on `button` asks for, if it is one of ours (Keep,
    /// Keep all, a reset, a checkbox; a list item picked).
    pub fn on_click(&self, button: NodeId) -> Option<LiveAsk> {
        if button == self.keep_all {
            return Some(LiveAsk::Keep(None));
        }
        let node = self.node?;
        if button == self.keep {
            return Some(LiveAsk::Keep(Some(node)));
        }
        self.fields.iter().find_map(|f| {
            if f.reset == Some(button) {
                return Some(LiveAsk::Revert {
                    node,
                    key: f.key.clone(),
                });
            }
            let edit = f.click(button)?;
            Some(LiveAsk::Set {
                node,
                key: f.key.clone(),
                edit,
            })
        })
    }

    /// What Enter in `input` asks for, if it is one of our fields.
    pub fn on_submit(&self, input: NodeId, text: &str) -> Option<LiveAsk> {
        let node = self.node?;
        self.fields.iter().find_map(|f| {
            let edit = f.submit(input, text)?.unwrap_or(Edit::Part {
                index: f.fields().iter().position(|&x| x == input)?,
                text: text.to_string(),
            });
            Some(LiveAsk::Set {
                node,
                key: f.key.clone(),
                edit,
            })
        })
    }

    /// A row's ask as a live one.
    fn ask_of(&self, act: RowAct) -> Option<LiveAsk> {
        let node = self.node?;
        Some(match act {
            RowAct::Edit { key, edit, .. } => LiveAsk::Set { node, key, edit },
            RowAct::Drag { key, value, .. } => LiveAsk::Set {
                node,
                key,
                edit: Edit::Set(value),
            },
            RowAct::Reset { key, .. } => LiveAsk::Revert { node, key },
            RowAct::Pick { .. } => return None,
        })
    }

    /// The popups or a scrub has Escape.
    pub fn takes_escape(tree: &NodeTree, id: NodeId) -> bool {
        tree.get_as::<LiveInspector>(id)
            .is_some_and(|l| l.ui.busy(tree))
    }
}

/// Is `button` a colour's swatch (it opens the picker rather than
/// asking)?
fn opens_popup(f: &PropRow, button: NodeId) -> bool {
    f.swatch() == Some(button)
}

impl ember_scene::Node for LiveInspector {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut l) = node_mut::<LiveInspector>(ctx.tree(), me).cloned() else {
                return;
            };
            if ev.button == l.back {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::BackToScene,
                });
                return;
            }
            let popup = l.fields.iter().any(|f| opens_popup(f, ev.button));
            let asked = if popup {
                let rows: Vec<&PropRow> = l.fields.iter().collect();
                let rows: Vec<PropRow> = rows.into_iter().cloned().collect();
                let refs: Vec<&PropRow> = rows.iter().collect();
                let ui_root = l.ui_root;
                let act = l.ui.click(ctx, ui_root, &refs, ev.button).flatten();
                let asked = act.and_then(|a| l.ask_of(a));
                if let Some(slot) = node_mut::<LiveInspector>(ctx.tree(), me) {
                    *slot = l;
                }
                asked
            } else {
                l.on_click(ev.button)
            };
            if let Some(a) = asked {
                ask(ctx, a);
            }
        });
        // A pick from an enum's list (the `UiRoot` runs it).
        ctx.connect::<OptionPicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(l) = node_mut::<LiveInspector>(ctx.tree(), me).cloned() else {
                return;
            };
            let refs: Vec<&PropRow> = l.fields.iter().collect();
            if let Some(a) = l.ui.picked(&refs, ev).and_then(|a| l.ask_of(a)) {
                ask(ctx, a);
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut l) = node_mut::<LiveInspector>(ctx.tree(), me).cloned() else {
                return;
            };
            let asked = if ev.input == l.ui.color.hex {
                let rows: Vec<PropRow> = l.fields.clone();
                let refs: Vec<&PropRow> = rows.iter().collect();
                let act = l.ui.submit(ctx.tree(), &refs, ev.input, &ev.text).flatten();
                let asked = act.and_then(|a| l.ask_of(a));
                if let Some(slot) = node_mut::<LiveInspector>(ctx.tree(), me) {
                    *slot = l;
                }
                asked
            } else {
                l.on_submit(ev.input, &ev.text)
            };
            if let Some(a) = asked {
                ask(ctx, a);
            }
        });
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        if self.node.is_none() {
            return;
        }
        let area = prop_row::rect_of(ctx.tree(), self.scroll).unwrap_or_default();
        let rows: Vec<PropRow> = self.fields.clone();
        let refs: Vec<&PropRow> = rows.iter().collect();
        for act in self.ui.frame(ctx, &refs, area, None) {
            if let Some(a) = self.ask_of(act) {
                ask(ctx, a);
            }
        }
    }
}

// --- The editor's side ------------------------------------------------

impl LiveView {
    /// The live inspector shows in the right dock: a game plays with its
    /// picture in front and a running node was picked (D7.6).
    pub fn is_on(&self) -> bool {
        self.on && self.inspect
    }
}

impl EditorApp {
    /// Pick mode is on (ADR-106): clicks in the game view pick a node.
    pub fn picking(&self) -> bool {
        self.live.picking && self.play.is_some()
    }

    /// Turn pick mode on or off (the Pick button over the game view).
    pub fn set_picking(&mut self, on: bool) {
        self.live.picking = on && self.play.is_some();
        self.status = if self.live.picking {
            "Pick: click a node in the game to inspect it. Pick again to play with the mouse".into()
        } else if self.play.is_some() {
            "The mouse is the game's again (Cmd or Ctrl+click still picks)".into()
        } else {
            self.status.clone()
        };
    }

    /// `screen` (a window point) is on the game, not on a strip over it.
    pub fn over_game(&self, screen: Vec2) -> bool {
        // The bottom dock sits under the game view, not over it (D7.3).
        self.layout.preview().contains(screen)
    }

    /// Pick the running node under `screen` (a window point) and show
    /// it in the Game tree and the live inspector, as a click in pick
    /// mode does. `fonts` measures text a node draws.
    pub fn pick_live_at(
        &mut self,
        screen: Vec2,
        fonts: &dyn ember_servers::RenderingServer,
    ) -> Option<NodeId> {
        let play = self.play.as_ref()?;
        if !self.over_game(screen) {
            return None;
        }
        let found =
            super::preview::pick_live(play.tree(), self.viewport, &self.layout, screen, fonts);
        match found {
            Some(id) => {
                let name = play.tree().get(id).map(|n| n.name().to_string());
                if let Some(name) = name {
                    self.output
                        .push(OutputLine::Info(format!("Picked {name} in the game")));
                }
                self.ask_live(LiveAsk::Select(id));
            }
            None => self.status = "Nothing to pick there".into(),
        }
        found
    }

    /// Each Play frame, before the game's: a left click on the game in
    /// pick mode, or with Cmd or Ctrl held (the editor's modifier), picks.
    /// `true` when the mouse is the editor's this frame (the game gets no
    /// buttons).
    pub(super) fn pick_frame(
        &mut self,
        input: &ember_input::Input,
        fonts: &dyn ember_servers::RenderingServer,
    ) -> bool {
        use ember_input::Key;
        let held = [
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]
        .iter()
        .any(|&k| input.is_key_down(k));
        let mine = self.picking() || (held && self.over_game(input.mouse_pos));
        if mine && input.mouse_left_pressed {
            self.pick_live_at(input.mouse_pos, fonts);
        }
        mine
    }

    /// Play runs the editor's copy of the open scene (F6, or F5 on the
    /// main scene), not another file.
    fn plays_open_scene(&self) -> bool {
        self.playing_scene.is_none()
    }

    /// The running game is read for the live panels: its picture is in
    /// front (D4; D7.6: on the Scene tab it is held aside, not read).
    pub fn shows_live(&self) -> bool {
        self.live.on
    }

    /// The right dock shows the live inspector (after a pick, D7.6).
    pub fn shows_live_inspector(&self) -> bool {
        self.live.on && self.live.inspect
    }

    /// The Scene tab shows the running tree (its "Running" toggle).
    pub fn live_tree_on(&self) -> bool {
        self.live.tree_on
    }

    /// Show the running tree in the Scene tab, or the scene's again.
    pub fn live_tree(&mut self, on: bool) {
        self.live.tree_on = on && self.play.is_some();
        self.live.dirty = true;
        self.status = if self.live.tree_on {
            "The running tree: click a node to see its values as it runs".into()
        } else {
            "The scene's nodes again".into()
        };
    }

    /// "Back to scene": the scene's inspector again, the game plays on.
    pub fn back_to_scene(&mut self) {
        self.live.inspect = false;
        self.inspector_stale = true;
        self.status = "The scene's inspector again: Pick shows a running node".into();
    }

    /// The running tree, depth first (empty when not playing).
    pub fn live_rows(&self) -> Vec<LiveRow> {
        self.play
            .as_ref()
            .map(|p| crate::live::rows(p, &self.doc, self.plays_open_scene()))
            .unwrap_or_default()
    }

    /// The running node at `path` (`.` for the root, `Player/Gun`).
    pub fn live_find(&self, path: &str) -> Option<NodeId> {
        crate::live::find(self.play.as_ref()?.tree(), path)
    }

    /// Running node `id` with its values now.
    pub fn live_node(&self, id: NodeId) -> Option<LiveNode> {
        let play = self.play.as_ref()?;
        self.live
            .state
            .node(play, &self.doc, self.plays_open_scene(), id)
    }

    /// The running node the live inspector shows.
    pub fn live_selected(&self) -> Option<NodeId> {
        self.live.state.selected
    }

    /// Show running node `id` in the live inspector.
    pub fn select_live(&mut self, id: Option<NodeId>) {
        self.live.state.selected = id;
        self.live.selected_doc = id.and_then(|id| self.live_node(id)?.origin.ok());
        self.live.dirty = true;
    }

    /// The changes made while playing, not kept yet.
    pub fn live_changes(&self) -> &[LiveChange] {
        &self.live.state.changes
    }

    /// Set `key` (a property, or the script's export) of running node
    /// `id` to `value`. Returns the value stored.
    pub fn set_live(&mut self, id: NodeId, key: &str, value: &Variant) -> Result<Variant, String> {
        let from_doc = self.plays_open_scene();
        let play = self.play.as_mut().ok_or("the game is not playing")?;
        let r = self
            .live
            .state
            .set(play, &self.doc, from_doc, id, key, value);
        self.live.dirty = true;
        r
    }

    /// [`set_live`](Self::set_live) from text, read as the value's kind.
    pub fn set_live_text(&mut self, id: NodeId, key: &str, text: &str) -> Result<Variant, String> {
        let from_doc = self.plays_open_scene();
        let play = self.play.as_mut().ok_or("the game is not playing")?;
        let r = self
            .live
            .state
            .set_text(play, &self.doc, from_doc, id, key, text);
        self.live.dirty = true;
        r
    }

    /// Put `key` of `id` back as it was before it was changed.
    pub fn revert_live(&mut self, id: NodeId, key: &str) -> Result<(), String> {
        let play = self.play.as_mut().ok_or("the game is not playing")?;
        let r = self.live.state.revert(play, id, key);
        self.live.dirty = true;
        r
    }

    /// Write the changes of running node `node` (`None`: every change)
    /// into the open scene, as one undo step (Keep, Keep all).
    pub fn keep(&mut self, node: Option<NodeId>) -> KeepReport {
        let report = self.live.state.keep(&mut self.doc, node);
        if !report.kept.is_empty() {
            self.outline_stale = true;
            self.inspector_stale = true;
        }
        self.status = report.summary();
        self.live.dirty = true;
        report
    }

    /// The live inspector has a value field in focus: its keys are not
    /// the game's.
    pub(super) fn live_focused(&self, tree: &mut NodeTree) -> bool {
        let (Some(panels), Some(panel)) = (self.panels, self.live.panel) else {
            return false;
        };
        if !self.live.on {
            return false;
        }
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        focused.is_some_and(|f| {
            node_mut::<LiveInspector>(tree, panel).is_some_and(|l| l.owns_field(f))
        })
    }

    /// Each Play frame: carry out what the Game tree and the live
    /// inspector asked, and count down to the next readings.
    pub(super) fn live_frame(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.live.values_in -= dt;
        self.live.tree_in -= dt;
        for a in std::mem::take(&mut self.live.asks) {
            self.ask_live(a);
        }
        if std::mem::take(&mut self.live.blur)
            && let Some(p) = self.panels
            && let Some(root) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
        {
            root.request_focus(None);
        }
    }

    /// Do what the Game tree or the live inspector asks, as a click or
    /// Enter there does (a tool may send the same).
    pub fn ask_live(&mut self, ask: LiveAsk) {
        match ask {
            LiveAsk::Select(id) => {
                self.select_live(Some(id));
                self.live.inspect = true;
                let name = self
                    .play
                    .as_ref()
                    .and_then(|p| p.tree().get(id))
                    .map(|n| n.name().to_string())
                    .unwrap_or_default();
                self.status =
                    format!("{name} as it runs: change a value, Keep writes it into the scene");
            }
            LiveAsk::Set { node, key, edit } => {
                let typed = matches!(edit, Edit::Part { .. });
                let r = match edit {
                    Edit::Set(v) => self.set_live(node, &key, &v),
                    Edit::Part { index, text } => {
                        let from_doc = self.plays_open_scene();
                        match self.play.as_mut() {
                            Some(play) => self
                                .live
                                .state
                                .set_part(play, &self.doc, from_doc, node, &key, index, &text),
                            None => Err("the game is not playing".into()),
                        }
                    }
                };
                self.live.dirty = true;
                self.status = match r {
                    Ok(v) => {
                        let kept = match self.live_node(node).map(|n| n.origin) {
                            Some(Err(why)) => format!(" ({})", why.reason()),
                            _ => " — Keep writes it into the scene".to_string(),
                        };
                        format!("{key} = {} in the game{kept}", value::format(&v))
                    }
                    Err(e) => e,
                };
                // Enter set it: the keys go back to the game.
                self.live.blur |= typed;
            }
            LiveAsk::Revert { node, key } => {
                self.status = match self.revert_live(node, &key) {
                    Ok(()) => format!("{key} is back as it was"),
                    Err(e) => e,
                };
            }
            LiveAsk::Keep(node) => {
                self.keep(node);
            }
        }
    }

    /// After the panels are synced: show the live panels while playing
    /// (the Game tree and the live inspector) and the scene's when not;
    /// read the running game again when it is time.
    pub(super) fn sync_live(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        let Some(panel) = self.live.panel else { return };
        // The game held aside on the Scene tab still runs: its changes
        // wait for the Game tab (D7.6).
        let serial = self.play_session_any().map(|p| p.serial());
        let running = serial.is_some();
        // Stop, or a new Play: what was not kept is gone.
        if (!running && self.live.session != 0) || serial.is_some_and(|s| s != self.live.session) {
            let unkept = self.live.state.changes.len();
            if unkept > 0 {
                let what = if unkept == 1 {
                    "1 change made while playing was".to_string()
                } else {
                    format!("{unkept} changes made while playing were")
                };
                self.output.push(OutputLine::Info(format!(
                    "{what} not kept (Keep writes one into the scene)"
                )));
            }
            if !running && let Some(d) = self.live.selected_doc.filter(|&d| self.doc.is_live(d)) {
                self.select(Some(d));
            }
            let session = serial.unwrap_or(0);
            self.live.state = Live::default();
            self.live.session = session;
            self.live.selected_doc = None;
            self.live.picking = false;
            self.live.tree_on = false;
            self.live.inspect = false;
            self.live.shape.clear();
            self.live.dirty = true;
            // Playing the open scene: the selection as it runs, ready
            // for the live inspector once it is asked for.
            if running && self.play.is_some() {
                let path = self.selected.map(|id| self.node_path(id));
                let found = path.and_then(|path| self.live_find(&path));
                let maps = found
                    .and_then(|f| self.live_node(f))
                    .is_some_and(|n| n.origin.is_ok());
                if maps {
                    self.live.state.selected = found;
                }
                if let Some(id) = self.dev_pick.take().and_then(|p| self.live_find(&p)) {
                    self.ask_live(LiveAsk::Select(id));
                }
            }
        }
        let front = self.play.is_some();
        self.live.on = front;
        let want = (
            front && self.live.tree_on,
            front && self.live.inspect,
            front,
        );
        if want != self.live.shown {
            let was_tree = self.live.shown.0;
            self.live.shown = want;
            let (tree_live, inspect_live, toggle) = want;
            if tree_live {
                self.live.dirty = true;
                self.live.shape.clear();
            }
            let (doc, selected) = (&self.doc, self.selected);
            with_panel::<Outline>(ctx, p.outline, |o, ctx| {
                o.set_live(ctx.tree(), tree_live);
                o.set_running_toggle(ctx.tree(), toggle, tree_live);
                if !tree_live && was_tree {
                    o.rebuild(ctx, doc, selected);
                }
            });
            let tree = ctx.tree();
            if let Some(i) = node_mut::<Inspector>(tree, p.inspector).map(|i| i.panel) {
                set_visible(tree, i, !inspect_live);
            }
            if let Some(l) = node_mut::<LiveInspector>(tree, panel).map(|l| l.panel) {
                set_visible(tree, l, inspect_live);
            }
            if !inspect_live {
                self.inspector_stale = true;
            }
        }
        if !front {
            return;
        }
        let layout = self.layout;
        if let Some(l) = node_mut::<LiveInspector>(ctx.tree(), panel).cloned() {
            l.place(ctx.tree(), &layout);
        }
        let dirty = std::mem::take(&mut self.live.dirty);
        if self.live.shown.0 && (dirty || self.live.tree_in <= 0.0) {
            self.live.tree_in = TREE_EVERY;
            self.refresh_live_tree(ctx);
        }
        if self.live.shown.1 && (dirty || self.live.values_in <= 0.0) {
            self.live.values_in = LIVE_EVERY;
            self.refresh_live_node(ctx);
        }
    }

    fn refresh_live_tree(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        let rows = self.live_rows();
        let more = rows.len().saturating_sub(MAX_LIVE_ROWS);
        let rows = &rows[..rows.len().min(MAX_LIVE_ROWS)];
        let shape: Vec<(NodeId, usize)> = rows.iter().map(|r| (r.id, r.depth)).collect();
        let selected = self.live.state.selected;
        let rebuild = shape != self.live.shape;
        with_panel::<Outline>(ctx, p.outline, |o, ctx| {
            if rebuild {
                o.show_live(ctx, rows, selected, more);
            } else {
                o.refresh_live(ctx.tree(), rows, selected);
            }
        });
        self.live.shape = shape;
    }

    fn refresh_live_node(&mut self, ctx: &mut NodeContext) {
        let (Some(p), Some(panel)) = (self.panels, self.live.panel) else {
            return;
        };
        let selected = self.live.state.selected;
        let node = selected.and_then(|id| self.live_node(id));
        if let Some(n) = &node {
            self.live.selected_doc = n.origin.ok();
        }
        let changes = &self.live.state.changes;
        let summary = KeepSummary {
            node: selected.map_or(0, |id| changes.iter().filter(|c| c.node == id).count()),
            keepable: node.as_ref().is_some_and(|n| n.origin.is_ok()),
            all: changes.len(),
            gone: selected.is_some() && node.is_none(),
        };
        let focused = node_mut::<UiRoot>(ctx.tree(), p.ui_root).and_then(|r| r.focused());
        with_panel::<LiveInspector>(ctx, panel, |l, ctx| {
            l.show(ctx, node.as_ref(), &summary, focused)
        });
    }
}
