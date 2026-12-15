//! The window chrome around the docks: the toolbar row (Save · Undo
//! Redo · Add Node Delete · Play), the Scene / Game tabs over the
//! preview, the status bar, and the modal unsaved-changes dialog.

use super::style::{self, CHROME_BG, OVERLAY, PLAY_GREEN, POPUP_BG, ROW_H, SEPARATOR, STOP_RED};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, node_mut, pin_panel, place,
    set_button, set_label, set_visible,
};
use crate::Document;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

const DIALOG_W: f32 = 440.0;

/// The chrome's widget ids, and the signals it sends.
#[derive(Node, Clone, Debug)]
#[class_name = "EditorToolbar"]
pub struct Toolbar {
    pub name: String,
    /// The toolbar row.
    pub strip: NodeId,
    /// Play, or Stop while playing (ADR-056).
    pub play: NodeId,
    /// Shows the scene picker (ADR-060).
    pub open: NodeId,
    pub save: NodeId,
    pub undo: NodeId,
    pub redo: NodeId,
    pub add: NodeId,
    pub delete: NodeId,
    /// The Scene / Game tabs over the preview, and their strip.
    pub tabs: NodeId,
    pub scene_tab: NodeId,
    pub game_tab: NodeId,
    /// Shown while a script is open (E5).
    pub script_tab: NodeId,
    /// Shown while a sprite sheet is open (F1).
    pub sprite_tab: NodeId,
    /// Shown while a tile set is open (F2).
    pub tile_tab: NodeId,
    /// Canvas size and zoom, at the right of the tabs.
    pub view_info: NodeId,
    /// The status bar, its message (left) and summary (right).
    pub status_bar: NodeId,
    pub status: NodeId,
    pub summary: NodeId,
    /// The modal unsaved-changes dialog (a full-window overlay holding
    /// it) and its buttons.
    pub dialog: NodeId,
    pub dialog_text: NodeId,
    pub save_quit: NodeId,
    pub discard_quit: NodeId,
    pub cancel_quit: NodeId,
}

fn tool_button(text: &str) -> Button {
    Button::new(text)
        .flat()
        .with_align(Alignment::Center)
        .with_min_size(Vec2::new(0.0, ROW_H + 2.0))
}

impl Toolbar {
    /// The toolbar row, viewport tabs and status bar under `ui_root`. The
    /// dialog comes later ([`build_dialog`](Self::build_dialog)) so it
    /// draws on top.
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        let theme = style::theme();
        let strip = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR)),
        );
        let bar = add(
            tree,
            strip,
            HBox::new()
                .with_spacing(2.0)
                .with_padding(Margins::new(8.0, 4.0, 8.0, 4.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let open = add(tree, bar, tool_button("Open"));
        let save = add(tree, bar, tool_button("Save"));
        style::separator(tree, bar, true);
        let undo = add(tree, bar, tool_button("Undo"));
        let redo = add(tree, bar, tool_button("Redo"));
        style::separator(tree, bar, true);
        let add_button = add(tree, bar, tool_button("+ Add Node"));
        let delete = add(tree, bar, tool_button("Delete"));
        style::spacer(tree, bar);
        let play = add(
            tree,
            bar,
            Button::new("▶  Play")
                .with_style(ButtonStyle::Accent)
                .with_tint(PLAY_GREEN)
                .with_min_size(Vec2::new(96.0, ROW_H + 2.0)),
        );

        let tabs = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(0.0, None),
        );
        let row = add(
            tree,
            tabs,
            HBox::new()
                .with_padding(Margins::new(4.0, 0.0, 10.0, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let tab = |text: &str| {
            Button::new(text)
                .with_style(ButtonStyle::Tab)
                .with_min_size(Vec2::new(84.0, 0.0))
        };
        let scene_tab = add(tree, row, tab("Scene").with_selected(true));
        let game_tab = add(tree, row, tab("Game"));
        let script_tab = add(tree, row, tab("Script"));
        let sprite_tab = add(tree, row, tab("Sprites"));
        let tile_tab = add(tree, row, tab("Tiles"));
        for t in [script_tab, sprite_tab, tile_tab] {
            if let Some(b) = node_mut::<Button>(tree, t) {
                b.base_mut().visible = false;
            }
        }
        style::spacer(tree, row);
        let view_info = add(
            tree,
            row,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim),
        );

        let status_bar = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(style::STATUS_BG)
                .with_border(1.0, Some(SEPARATOR)),
        );
        let line = add(
            tree,
            status_bar,
            HBox::new()
                .with_spacing(12.0)
                .with_padding(Margins::new(10.0, 0.0, 10.0, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let small = theme.font_size_small + 1.0;
        let status = add(tree, line, Label::new("").with_size(small).expanding());
        let summary = add(
            tree,
            line,
            Label::new("").with_size(small).with_color(theme.text_dim),
        );
        Self {
            name: "Toolbar".into(),
            strip,
            play,
            open,
            save,
            undo,
            redo,
            add: add_button,
            delete,
            tabs,
            scene_tab,
            game_tab,
            script_tab,
            sprite_tab,
            tile_tab,
            view_info,
            status_bar,
            status,
            summary,
            dialog: strip,
            dialog_text: strip,
            save_quit: strip,
            discard_quit: strip,
            cancel_quit: strip,
        }
    }

    /// The unsaved-changes dialog, hidden: a dimming overlay over the
    /// whole window that takes every click, with the dialog in it.
    pub fn build_dialog(&mut self, tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) {
        let theme = style::theme();
        self.dialog = add(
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
            self.dialog,
            Panel::new()
                .with_background(POPUP_BG)
                .with_border(1.0, Some(SEPARATOR))
                .with_padding(Margins::all(18.0))
                .with_min_size(Vec2::new(DIALOG_W, 0.0)),
        );
        let column = add(tree, card, VBox::new().with_spacing(10.0));
        add(
            tree,
            column,
            Label::new("Unsaved changes").with_size(theme.font_size_large + 2.0),
        );
        self.dialog_text = add(
            tree,
            column,
            Label::new("Save your changes before quitting?").with_color(theme.text_dim),
        );
        add(
            tree,
            column,
            Panel::transparent().with_min_size(Vec2::new(0.0, 6.0)),
        );
        let row = add(tree, column, HBox::new().with_spacing(8.0));
        self.discard_quit = add(tree, row, Button::new("Don't save"));
        style::spacer(tree, row);
        self.cancel_quit = add(tree, row, Button::new("Cancel"));
        self.save_quit = add(
            tree,
            row,
            Button::new("Save and quit").with_style(ButtonStyle::Accent),
        );
        self.place(tree, layout);
    }

    /// Pin the strips to `layout` and centre the dialog.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.strip, layout.toolbar(), layout.window);
        pin_panel(tree, self.tabs, layout.viewport_tabs(), layout.window);
        pin_panel(tree, self.status_bar, layout.status(), layout.window);
        if self.dialog != self.strip
            && let Some(card) = tree.children(self.dialog).first().copied()
        {
            let at = layout.dialog_at(DIALOG_W);
            place::<Panel>(tree, card, at, Vec2::new(DIALOG_W, 0.0));
        }
    }

    /// The command a click on `button` asks for, if it is one of ours.
    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        [
            (self.play, C::TogglePlay),
            (self.open, C::ShowScenes),
            (self.save, C::Save),
            (self.undo, C::Undo),
            (self.redo, C::Redo),
            (self.delete, C::Delete),
            (self.add, C::ToggleClasses),
            (self.scene_tab, C::ViewScene),
            (self.game_tab, C::ViewGame),
            (self.script_tab, C::ViewScript),
            (self.sprite_tab, C::ViewSprites),
            (self.tile_tab, C::ViewTiles),
            (self.save_quit, C::SaveAndQuit),
            (self.discard_quit, C::QuitWithoutSaving),
            (self.cancel_quit, C::CancelQuit),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }

    /// The dialog is open (it covers everything).
    pub fn popup_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.dialog)
    }

    pub fn show_dialog(&self, tree: &mut NodeTree, open: bool) {
        set_visible(tree, self.dialog, open);
    }

    /// Name the scene file in the dialog's question (before quitting).
    pub fn set_dialog_file(&self, tree: &mut NodeTree, file: &str) {
        self.set_dialog_question(tree, file, None);
    }

    /// The dialog's question and its Save button: before quitting, or
    /// before opening `next` (a dirty scene switch, ADR-060).
    pub fn set_dialog_question(&self, tree: &mut NodeTree, file: &str, next: Option<&str>) {
        let (text, save) = match next {
            None => (
                format!("Save the changes to {file} before quitting?"),
                "Save and quit",
            ),
            Some(next) => (
                format!("Save the changes to {file} before opening {next}?"),
                "Save and open",
            ),
        };
        set_label(tree, self.dialog_text, text);
        set_button(tree, self.save_quit, save);
    }

    /// The dialog's question before closing the game (back to the
    /// start screen, ADR-071).
    pub fn set_dialog_leave(&self, tree: &mut NodeTree, file: &str) {
        set_label(
            tree,
            self.dialog_text,
            format!("Save the changes to {file} before closing the game?"),
        );
        set_button(tree, self.save_quit, "Save and close");
    }

    /// Buttons enabled for the document and play state; Play reads Stop
    /// while playing; the Scene / Game tab follows; the status bar shows
    /// `status` and `summary`, green while playing.
    pub fn sync(&self, tree: &mut NodeTree, doc: &Document, text: &ChromeText, playing: bool) {
        set_label(tree, self.status, text.status.as_str());
        set_label(tree, self.summary, text.summary.as_str());
        set_label(tree, self.view_info, text.view_info.as_str());
        set_button(tree, self.play, if playing { "■  Stop" } else { "▶  Play" });
        if let Some(b) = node_mut::<Button>(tree, self.play) {
            b.tint = Some(if playing { STOP_RED } else { PLAY_GREEN });
        }
        let (script, sprites, tiles) = (text.script_view, text.sprite_view, text.tile_view);
        for (tab, on) in [
            (self.scene_tab, !playing && !script && !sprites && !tiles),
            // While playing, the Script tab may be shown over the game (U2).
            (self.game_tab, playing && !script),
            (self.script_tab, script),
            (self.sprite_tab, sprites && !playing),
            (self.tile_tab, tiles && !playing),
        ] {
            if let Some(b) = node_mut::<Button>(tree, tab) {
                b.set_selected(on);
            }
        }
        if let Some(b) = node_mut::<Button>(tree, self.script_tab) {
            b.base_mut().visible = text.scripts_open;
        }
        if let Some(b) = node_mut::<Button>(tree, self.sprite_tab) {
            b.base_mut().visible = text.sprites_open;
        }
        if let Some(b) = node_mut::<Button>(tree, self.tile_tab) {
            b.base_mut().visible = text.tiles_open;
        }
        if let Some(p) = node_mut::<Panel>(tree, self.status_bar) {
            p.background = Some(if playing {
                style::STATUS_PLAY_BG
            } else {
                style::STATUS_BG
            });
        }
        let edit = !playing;
        for (id, on) in [
            (self.open, edit),
            (self.save, edit),
            (self.undo, edit && doc.can_undo()),
            (self.redo, edit && doc.can_redo()),
            (self.add, edit),
            (self.delete, edit),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id)
                && b.is_disabled() == on
            {
                b.set_disabled(!on);
            }
        }
        set_button(
            tree,
            self.save,
            if doc.is_dirty() { "Save ●" } else { "Save" },
        );
    }

    /// The status bar's rect, for tests and tools.
    pub fn status_rect(&self, tree: &NodeTree) -> Option<Rect> {
        tree.get(self.status_bar)?
            .as_any()
            .downcast_ref::<Panel>()
            .map(|p| p.rect())
    }
}

/// The texts the chrome shows, computed by `EditorApp`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChromeText {
    /// The status bar's message.
    pub status: String,
    /// The status bar's right side: selection and node count.
    pub summary: String,
    /// Over the preview, right: canvas size and zoom.
    pub view_info: String,
    /// The Script tab is in front (E5).
    pub script_view: bool,
    /// Some script is open: the Script tab shows.
    pub scripts_open: bool,
    /// The Sprites tab is in front, and a sheet is open (F1).
    pub sprite_view: bool,
    pub sprites_open: bool,
    /// The Tiles tab is in front, and a tile set is open (F2).
    pub tile_view: bool,
    pub tiles_open: bool,
}

impl ember_scene::Node for Toolbar {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = node_mut::<Toolbar>(ctx.tree(), me).and_then(|t| t.on_click(ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }
}
