//! The small dialog that asks one question (v0.4 D7.7): "Save the
//! changes to main.escene?", with what happens without saving under it,
//! then Don't save (red, at the left), Cancel and Save (the default),
//! and the keys for each under the buttons.
//!
//! ```text
//! ┌────────────────────────────────────────────┐
//! │ ▣  Save the changes to main.escene?        │
//! │    You are opening level_2.escene. Without │
//! │    saving, your 3 changes are lost.        │
//! │ [Don't save]            [Cancel]  [Save]   │
//! │ Return Save  Esc Cancel  ⌘ Delete Don't save │
//! └────────────────────────────────────────────┘
//! ```
//!
//! [`Alert`] is the widgets (the editor's unsaved-changes question and
//! Project Settings' use it; the start screen builds its own); the
//! [`UnsavedAlert`] node turns its buttons into editor commands.

use super::dialog::{self, FIELD_H, title_label, wrap};
use super::style::{self, space};
use super::{
    CommandRequested, EditorCommand, add, is_shown, node_mut, place, set_label, set_visible,
};
use crate::icons::{Icon, IconSheet};
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The alert's width, as drawn.
pub const WIDTH: f32 = 440.0;
/// Lines of the message (it is wrapped to them).
const LINES: usize = 3;
const LINE_CHARS: usize = 50;

/// What the alert asks: its title, the line under it, and its buttons'
/// words (no `danger`: no Don't save).
#[derive(Debug, Clone, PartialEq)]
pub struct AlertText {
    pub title: String,
    pub message: String,
    pub danger: Option<String>,
    pub primary: String,
}

/// Which button answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Primary,
    Cancel,
    Danger,
}

/// The alert's widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub scrim: NodeId,
    pub card: NodeId,
    pub icon: NodeId,
    pub title: NodeId,
    pub lines: Vec<NodeId>,
    pub danger: NodeId,
    pub cancel: NodeId,
    pub primary: NodeId,
    pub hints: NodeId,
    pub danger_hint: NodeId,
}

fn hint(tree: &mut NodeTree, row: NodeId, key: &str, what: &str) -> NodeId {
    let pair = add(tree, row, HBox::new().with_spacing(space::XS));
    let col = add(tree, pair, VBox::new());
    style::spacer(tree, col);
    add(
        tree,
        col,
        Keycap::new(key)
            .with_size(style::theme().font_size_small)
            .with_min_size(Vec2::new(0.0, 18.0)),
    );
    style::spacer(tree, col);
    let col = add(tree, pair, VBox::new());
    style::spacer(tree, col);
    add(tree, col, Label::new(what).with_role(TextRole::Caption));
    style::spacer(tree, col);
    pair
}

impl Alert {
    /// A hidden alert under `parent` (the `UiRoot`).
    pub fn build(tree: &mut NodeTree, parent: NodeId) -> Self {
        let p = style::palette();
        let scrim = add(tree, parent, Panel::scrim(p.overlay));
        let card = add(tree, scrim, dialog::small_card());
        let column = add(
            tree,
            card,
            VBox::new()
                .with_spacing(space::LG)
                .with_anchors(Anchors::FULL_RECT),
        );
        let top = add(tree, column, HBox::new().with_spacing(space::MD));
        let tile_col = add(tree, top, VBox::new());
        let tile = add(
            tree,
            tile_col,
            Panel::new()
                .with_background(p.tab_active)
                .with_border(0.0, None)
                .with_corner_radius(10.0)
                .with_min_size(Vec2::new(40.0, 40.0)),
        );
        let icon = add(
            tree,
            tile,
            Button::new("")
                .flat()
                .disabled()
                .with_anchors(Anchors::FULL_RECT)
                .with_padding(Vec2::ZERO),
        );
        let words = add(
            tree,
            top,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .collapsing_hidden()
                .expanding(),
        );
        let title = add(tree, words, title_label(""));
        add(
            tree,
            words,
            Panel::transparent().with_min_size(Vec2::new(0.0, space::XXS)),
        );
        let lines = (0..LINES)
            .map(|_| add(tree, words, Label::new("").with_role(TextRole::Secondary)))
            .collect();
        let row = add(
            tree,
            column,
            HBox::new().with_spacing(space::SM).collapsing_hidden(),
        );
        let danger = add(
            tree,
            row,
            Button::new("Don't save")
                .with_style(ButtonStyle::Accent)
                .with_tint(p.danger_bg)
                .with_text_color(p.error)
                .with_padding(Vec2::new(space::LG, space::XS))
                .with_min_size(Vec2::new(0.0, FIELD_H)),
        );
        style::spacer(tree, row);
        let cancel = add(tree, row, dialog::ghost("Cancel"));
        let primary = add(tree, row, dialog::primary("Save"));
        let hints = add(
            tree,
            column,
            HBox::new().with_spacing(space::MD).collapsing_hidden(),
        );
        // The editor's font has no ↵ or ⌫: the keys' names.
        hint(tree, hints, "Return", "Save");
        hint(tree, hints, "Esc", "Cancel");
        let discard = if cfg!(target_os = "macos") {
            "⌘ Delete"
        } else {
            "Ctrl Backspace"
        };
        let danger_hint = hint(tree, hints, discard, "Don't save");
        Self {
            scrim,
            card,
            icon,
            title,
            lines,
            danger,
            cancel,
            primary,
            hints,
            danger_hint,
        }
    }

    /// Centre the card in a window of `window`'s size.
    pub fn place(&self, tree: &mut NodeTree, window: Vec2) {
        let x = ((window.x - WIDTH) / 2.0).max(space::SM).round();
        let y = (window.y * 0.26)
            .min((window.y - 220.0).max(space::SM))
            .round();
        place::<Panel>(tree, self.card, Vec2::new(x, y), Vec2::new(WIDTH, 0.0));
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.scrim)
    }

    /// Show it asking `text`, with the Save icon (a question about a
    /// file may set its own after, [`Self::set_icon`]).
    pub fn show(&self, tree: &mut NodeTree, text: &AlertText) {
        self.set_icon(tree, Icon::Save, style::palette().accent_fg);
        set_label(tree, self.title, text.title.as_str());
        let lines = wrap(&text.message, LINE_CHARS);
        for (i, &l) in self.lines.iter().enumerate() {
            let line = lines.get(i).cloned().unwrap_or_default();
            set_visible(tree, l, !line.is_empty());
            set_label(tree, l, line);
        }
        let primary = text.primary.as_str();
        if let Some(b) = node_mut::<Button>(tree, self.primary) {
            b.set_text(primary);
        }
        match &text.danger {
            Some(words) => {
                set_visible(tree, self.danger, true);
                set_visible(tree, self.danger_hint, true);
                if let Some(b) = node_mut::<Button>(tree, self.danger) {
                    b.set_text(words.as_str());
                }
            }
            None => {
                set_visible(tree, self.danger, false);
                set_visible(tree, self.danger_hint, false);
            }
        }
        // The hints name the buttons' words.
        let hint_words = |tree: &NodeTree, pair: NodeId| -> Option<NodeId> {
            let col = *tree.children(pair).get(1)?;
            tree.children(col).get(1).copied()
        };
        let pairs: Vec<NodeId> = tree.children(self.hints).to_vec();
        if let Some(&first) = pairs.first()
            && let Some(l) = hint_words(tree, first)
        {
            set_label(tree, l, primary);
        }
        if let Some(words) = &text.danger
            && let Some(l) = hint_words(tree, self.danger_hint)
        {
            set_label(tree, l, words.as_str());
        }
        set_visible(tree, self.scrim, true);
    }

    pub fn hide(&self, tree: &mut NodeTree) {
        set_visible(tree, self.scrim, false);
    }

    /// The answer a click on `button` gives.
    pub fn answer(&self, button: NodeId) -> Option<Answer> {
        [
            (self.primary, Answer::Primary),
            (self.cancel, Answer::Cancel),
            (self.danger, Answer::Danger),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, a)| a)
    }

    /// The answer the keys give: Return saves, Esc cancels, Cmd+Backspace
    /// does not save (when there is a Don't save).
    pub fn key_answer(
        &self,
        tree: &NodeTree,
        keys: dialog::Keys,
        return_pressed: bool,
    ) -> Option<Answer> {
        if keys.escape {
            Some(Answer::Cancel)
        } else if keys.discard && is_shown(tree, self.danger) {
            Some(Answer::Danger)
        } else if return_pressed || keys.save {
            Some(Answer::Primary)
        } else {
            None
        }
    }

    /// Draw `icon` in `tint` in the tile, from the sheet it already has
    /// (nothing before the icons are loaded).
    pub fn set_icon(&self, tree: &mut NodeTree, icon: Icon, tint: ember_core::Color) {
        if let Some(b) = node_mut::<Button>(tree, self.icon)
            && let Some(old) = b.icon
        {
            let scale = (old.image.cell.w / crate::icons::CELL as f32)
                .round()
                .max(1.0) as u32;
            let want = ButtonIcon {
                tint: Some(tint),
                image: IconImage::new(old.image.texture, crate::icons::cell_rect(icon, scale)),
                ..old
            };
            if b.icon != Some(want) {
                b.set_icon(Some(want));
            }
        }
    }

    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        if let Some(b) = node_mut::<Button>(tree, self.icon) {
            b.set_icon(Some(ButtonIcon {
                size: 20.0,
                tint: Some(style::palette().accent_fg),
                only: true,
                ..ButtonIcon::new(sheet.image(Icon::Save))
            }));
        }
    }
}

/// What the editor's alert is asking about: each answer's command.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertCommands {
    pub primary: EditorCommand,
    pub cancel: EditorCommand,
    pub danger: Option<EditorCommand>,
}

/// The editor's alert as a panel node: its clicks become the commands
/// it was shown with.
#[derive(Node, Clone, Debug)]
#[class_name = "EditorAlert"]
pub struct UnsavedAlert {
    pub name: String,
    pub alert: Alert,
    pub commands: Option<AlertCommands>,
}

impl UnsavedAlert {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        Self {
            name: "Alert".into(),
            alert: Alert::build(tree, ui_root),
            commands: None,
        }
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        self.alert.is_open(tree)
    }

    /// Ask `text`; each answer then requests its command.
    pub fn ask(&mut self, tree: &mut NodeTree, text: &AlertText, commands: AlertCommands) {
        self.alert.show(tree, text);
        self.commands = Some(commands);
        // Return means Save: nothing focused, so no button takes it.
        let root = tree
            .parent(self.alert.scrim)
            .filter(|r| tree.get_as::<UiRoot>(*r).is_some());
        if let Some(r) = root.and_then(|r| node_mut::<UiRoot>(tree, r)) {
            r.request_focus(None);
        }
    }

    pub fn hide(&mut self, tree: &mut NodeTree) {
        self.alert.hide(tree);
        self.commands = None;
    }

    /// The command `answer` asks for.
    pub fn command(&self, answer: Answer) -> Option<EditorCommand> {
        let c = self.commands.as_ref()?;
        match answer {
            Answer::Primary => Some(c.primary.clone()),
            Answer::Cancel => Some(c.cancel.clone()),
            Answer::Danger => c.danger.clone(),
        }
    }
}

impl ember_scene::Node for UnsavedAlert {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(a) = ctx.tree().get_as::<UnsavedAlert>(me).cloned() else {
                return;
            };
            if !a.is_open(ctx.tree()) {
                return;
            }
            let command = a.alert.answer(ev.button).and_then(|ans| a.command(ans));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }
}

// --- The editor's questions ----------------------------------------------

impl super::EditorApp {
    /// Ask whether to save the scene before `next` happens ("You are
    /// opening level_2.escene."): Save, Don't save or Cancel answer
    /// with `SaveAndQuit`, `QuitWithoutSaving` and `CancelQuit`.
    pub(super) fn ask_unsaved(&mut self, tree: &mut NodeTree, panels: super::Panels, next: &str) {
        let file = self.file_name();
        let lost = match self.doc.changes_since_save() {
            Some(1) => "your change is lost".to_string(),
            Some(n) if n > 1 => format!("your {n} changes are lost"),
            _ => "your changes are lost".to_string(),
        };
        let text = AlertText {
            title: format!("Save the changes to {file}?"),
            message: format!("{next} Without saving, {lost}."),
            danger: Some("Don't save".into()),
            primary: "Save".into(),
        };
        let commands = AlertCommands {
            primary: EditorCommand::SaveAndQuit,
            cancel: EditorCommand::CancelQuit,
            danger: Some(EditorCommand::QuitWithoutSaving),
        };
        if let Some(mut a) = node_mut::<UnsavedAlert>(tree, panels.alert).cloned() {
            a.ask(tree, &text, commands);
            if let Some(slot) = node_mut::<UnsavedAlert>(tree, panels.alert) {
                *slot = a;
            }
        }
    }

    /// A dialog covers the editor: the alert, a settings dialog or Add
    /// Node.
    pub(super) fn dialog_open(&self, tree: &mut NodeTree, panels: super::Panels) -> bool {
        let alert = node_mut::<UnsavedAlert>(tree, panels.alert)
            .cloned()
            .is_some_and(|a| a.is_open(tree));
        alert || self.settings.is_some() || self.prefs.open || self.add_node_open(tree, panels)
    }

    /// The alert's keys while it is open: Return answers Save, Esc
    /// Cancel, Cmd+Backspace Don't save. `true` while it is open (it
    /// takes the keys).
    pub(super) fn alert_keys(
        &mut self,
        input: &ember_input::Input,
        tree: &mut NodeTree,
        panels: super::Panels,
    ) -> bool {
        let Some(a) = node_mut::<UnsavedAlert>(tree, panels.alert).cloned() else {
            return false;
        };
        if !a.is_open(tree) {
            return false;
        }
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        let keys = dialog::keys(input, tree, focused);
        if let Some(command) = a
            .alert
            .key_answer(tree, keys, keys.enter)
            .and_then(|ans| a.command(ans))
        {
            self.pending.push(super::Request::Command(command));
        }
        true
    }
}

impl UnsavedAlert {
    /// Centre it in `layout`'s window.
    pub fn place(&self, tree: &mut NodeTree, layout: &super::EditorLayout) {
        self.alert.place(tree, layout.window);
    }
}
