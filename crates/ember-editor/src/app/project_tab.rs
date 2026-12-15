//! The left dock's **Project** tab (E2, ADR-072): the game's folder as
//! a tree, the selected file's details (an image is previewed), and its
//! actions.
//!
//! ```text
//! ▼ scenes                     a click opens or closes a folder
//!     main.escene      scene   a click selects a file; a double click
//! ▶ scripts                    on a scene opens it
//! ─────────────────────────
//! scenes/main.escene · 1 KB    details (+ the image, for a .png)
//! Open  Place  ▶ Play  Filter  for the selection
//! Rename  Copy  Delete  Reveal
//! Vol -  Vol +  Loop  → OGG
//! + Scene  + Script  + Folder  Import
//! [ prompt: a name, a path, or "Delete …?" ]
//! ```
//!
//! The tab only keeps the tree's state (which folders are open, the
//! selection, the open prompt). What changes files goes to `EditorApp`
//! as [`EditorCommand::File`]: it owns the document, which a rename or a
//! delete may have to reopen. A scene or an image row dragged onto the
//! preview is dropped there by `EditorApp` too ([`Self::file_at`]).

use super::style::{self, CHROME_BG, ROW_H, SEPARATOR};
use super::{EditorCommand, add, node_mut, place, set_label, set_visible};
use crate::files::{FileEntry, FileKind, ProjectFiles, all_folders, join, parent_of};
use crate::imports::{Filter, ImportSetting};
use ember_core::math::Rect;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_servers::TextureId;
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Indent per folder level.
const INDENT: f32 = 14.0;
/// The details line and the four action rows.
const ACTIONS_H: f32 = 8.0 + 18.0 + 4.0 * (ROW_H + 4.0) + 4.0;
/// A volume step of the import settings' − / + buttons.
pub const VOLUME_STEP: f32 = 0.1;
/// The image preview's height, while an image is selected.
const IMAGE_H: f32 = 96.0;
/// The prompt's height, while it is open.
const PROMPT_H: f32 = 16.0 + 18.0 + 6.0 + ROW_H + 2.0 + 6.0 + ROW_H;

/// A file operation, applied by `EditorApp` (ADR-072).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOp {
    NewScene {
        folder: String,
        name: String,
    },
    NewScript {
        folder: String,
        name: String,
    },
    NewFolder {
        folder: String,
        name: String,
    },
    /// Copy a file to the full new path `to` (a scene gets its own UID).
    Duplicate {
        from: String,
        to: String,
    },
    /// Rename or move: `to` is the full new path.
    Rename {
        from: String,
        to: String,
    },
    Delete(String),
    /// Copy a file or folder from anywhere on disk into `folder`.
    Import {
        source: String,
        folder: String,
    },
    /// Show it in the system's file manager.
    Reveal(String),
    PlaySound(String),
    /// Change a file's import settings (F3).
    SetImport(String, ImportSetting),
    /// Turn a `.wav`, or every one in a folder, into `.ogg` (F3).
    ConvertToOgg(String),
    /// The selection changed: show its details and preview.
    Select(String),
}

/// What the prompt asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    /// A new scene's name, in this folder.
    NewScene(String),
    NewScript(String),
    NewFolder(String),
    /// The new path of this file or folder.
    Rename(String),
    /// The path of a copy of this file.
    Duplicate(String),
    /// Confirm moving this to the trash.
    Delete(String),
    /// A path on disk to copy into this folder.
    Import(String),
}

/// The Project tab's widgets and state (a part of the `Outline`).
#[derive(Clone, Debug)]
pub struct ProjectTab {
    pub page: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// `(button, entry)` per row, in tree order.
    pub rows: Vec<(NodeId, FileEntry)>,
    /// The folder listed: the project folder, else the scene folder.
    pub root: Option<PathBuf>,
    pub expanded: BTreeSet<String>,
    pub selected: Option<String>,
    /// The scene being edited and the one armed for placing (marked).
    pub current: Option<String>,
    pub placing: Option<String>,
    pub footer: NodeId,
    pub details: NodeId,
    pub image_box: NodeId,
    pub image: Option<NodeId>,
    pub open: NodeId,
    pub place: NodeId,
    pub play: NodeId,
    pub rename: NodeId,
    pub duplicate: NodeId,
    pub delete: NodeId,
    pub reveal: NodeId,
    /// The selection's import settings (F3): the filter of an image;
    /// the volume and loop of a sound; and WAV → OGG.
    pub filter: NodeId,
    pub vol_down: NodeId,
    pub vol_up: NodeId,
    pub looping: NodeId,
    pub to_ogg: NodeId,
    /// The selected file's settings, as `EditorApp` last read them.
    pub setting: Option<ImportSetting>,
    pub new_scene: NodeId,
    pub new_script: NodeId,
    pub new_folder: NodeId,
    pub import: NodeId,
    pub prompt_box: NodeId,
    pub prompt_text: NodeId,
    pub prompt_field: NodeId,
    pub prompt_ok: NodeId,
    pub prompt_cancel: NodeId,
    pub prompt: Option<Prompt>,
    /// The page's size, from the last [`Self::place`].
    pub size: Vec2,
    /// The last row clicked and when (the tree's clock), for double
    /// clicks.
    pub last_click: Option<(NodeId, f64)>,
    /// Put the keyboard in the prompt's field on the next sync (once
    /// it is shown and laid out).
    pub focus_prompt: bool,
}

/// Two clicks on one row within this many seconds open it.
pub const DOUBLE_CLICK: f64 = 0.4;

fn small(text: &str) -> Button {
    Button::new(text)
        .flat()
        .with_align(Alignment::Center)
        // Four of them share one row of the 250 px dock.
        .with_padding(Vec2::new(4.0, 5.0))
        .with_min_size(Vec2::new(0.0, ROW_H))
}

impl ProjectTab {
    /// The page under the dock's `panel`, hidden, listing `root`.
    pub fn build(tree: &mut NodeTree, panel: NodeId, root: Option<PathBuf>) -> Self {
        let theme = style::theme();
        let page = add(tree, panel, Panel::transparent().hidden());
        let scroll = add(tree, page, ScrollContainer::new());
        let list = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(4.0, 4.0, 4.0, 4.0)),
        );
        let footer = add(
            tree,
            page,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR)),
        );
        let column = add(
            tree,
            footer,
            VBox::new()
                .with_spacing(4.0)
                .with_padding(Margins::new(6.0, 4.0, 6.0, 4.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let details = add(
            tree,
            column,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, 18.0)),
        );
        // The image preview and the prompt sit between the list and the
        // actions, placed by `place` (a hidden child of a box still
        // takes its room).
        let image_box = add(
            tree,
            page,
            Panel::new()
                .with_background(style::VIEWPORT_BG)
                .with_border(1.0, Some(SEPARATOR))
                .hidden(),
        );
        let row = add(tree, column, HBox::new().with_spacing(2.0));
        let open = add(tree, row, small("Open").expanding());
        let place_button = add(tree, row, small("Place").expanding());
        let play = add(tree, row, small("▶ Play").expanding());
        let filter = add(tree, row, small("Filter").expanding());
        let row = add(tree, column, HBox::new().with_spacing(2.0));
        let rename = add(tree, row, small("Rename").expanding());
        let duplicate = add(tree, row, small("Copy").expanding());
        let delete = add(tree, row, small("Delete").expanding());
        let reveal = add(tree, row, small("Reveal").expanding());
        let row = add(tree, column, HBox::new().with_spacing(2.0));
        let vol_down = add(tree, row, small("Vol -").expanding());
        let vol_up = add(tree, row, small("Vol +").expanding());
        let looping = add(tree, row, small("Loop").expanding());
        let to_ogg = add(tree, row, small("→ OGG").expanding());
        let row = add(tree, column, HBox::new().with_spacing(2.0));
        let new_scene = add(tree, row, small("+ Scene").expanding());
        let new_script = add(tree, row, small("+ Script").expanding());
        let new_folder = add(tree, row, small("+ Folder").expanding());
        let import = add(tree, row, small("Import").expanding());

        let prompt_box = add(
            tree,
            page,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR))
                .hidden(),
        );
        let prompt_column = add(
            tree,
            prompt_box,
            VBox::new()
                .with_spacing(6.0)
                .with_padding(Margins::new(6.0, 8.0, 6.0, 8.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let prompt_text = add(
            tree,
            prompt_column,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_min_size(Vec2::new(0.0, 18.0)),
        );
        let prompt_field = add(
            tree,
            prompt_column,
            TextInput::new()
                .with_max_len(512)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let row = add(tree, prompt_column, HBox::new().with_spacing(4.0));
        style::spacer(tree, row);
        let prompt_cancel = add(tree, row, Button::new("Cancel"));
        let prompt_ok = add(tree, row, Button::new("OK").with_style(ButtonStyle::Accent));
        let expanded = root.as_deref().map(all_folders).unwrap_or_default();
        Self {
            page,
            scroll,
            list,
            rows: Vec::new(),
            root,
            expanded,
            selected: None,
            current: None,
            placing: None,
            footer,
            details,
            image_box,
            image: None,
            open,
            place: place_button,
            play,
            rename,
            duplicate,
            delete,
            reveal,
            filter,
            vol_down,
            vol_up,
            looping,
            to_ogg,
            setting: None,
            new_scene,
            new_script,
            new_folder,
            import,
            prompt_box,
            prompt_text,
            prompt_field,
            prompt_ok,
            prompt_cancel,
            prompt: None,
            size: Vec2::ZERO,
            last_click: None,
            focus_prompt: false,
        }
    }

    pub fn files(&self) -> Option<ProjectFiles> {
        self.root.clone().map(ProjectFiles::new)
    }

    /// The selected entry, if it is still listed.
    pub fn selected_entry(&self) -> Option<&FileEntry> {
        let rel = self.selected.as_deref()?;
        self.rows.iter().map(|(_, e)| e).find(|e| e.rel == rel)
    }

    /// Where new files go: the selected folder, the selected file's
    /// folder, else the root.
    pub fn target_folder(&self) -> String {
        match self.selected_entry() {
            Some(e) if e.kind == FileKind::Folder => e.rel.clone(),
            Some(e) => parent_of(&e.rel).to_string(),
            None => String::new(),
        }
    }

    /// Fit the page (`size`, under the tab strip at `top`) to the list
    /// and the footer, whose height follows the preview and the prompt.
    pub fn place(&mut self, tree: &mut NodeTree, top: f32, size: Vec2) {
        self.size = size;
        place::<Panel>(tree, self.page, Vec2::new(0.0, top), size);
        let image = if self.image.is_some() {
            IMAGE_H + 4.0
        } else {
            0.0
        };
        let prompt = if self.prompt.is_some() {
            PROMPT_H + 4.0
        } else {
            0.0
        };
        let below = (ACTIONS_H + image + prompt).min(size.y);
        let list = Vec2::new(size.x, (size.y - below).max(0.0));
        place::<ScrollContainer>(tree, self.scroll, Vec2::ZERO, list);
        let mut y = list.y;
        if image > 0.0 {
            place::<Panel>(
                tree,
                self.image_box,
                Vec2::new(4.0, y + 2.0),
                Vec2::new((size.x - 8.0).max(0.0), IMAGE_H),
            );
            y += image;
        }
        if prompt > 0.0 {
            place::<Panel>(
                tree,
                self.prompt_box,
                Vec2::new(0.0, y),
                Vec2::new(size.x, PROMPT_H),
            );
            y += prompt;
        }
        place::<Panel>(
            tree,
            self.footer,
            Vec2::new(0.0, y),
            Vec2::new(size.x, (size.y - y).max(0.0)),
        );
    }

    fn replace(&mut self, tree: &mut NodeTree) {
        let size = self.size;
        let top = tree
            .get(self.page)
            .and_then(|n| n.as_any().downcast_ref::<Panel>())
            .map_or(0.0, |p| p.base().offset.y);
        self.place(tree, top, size);
    }

    /// Re-list the folder: one row per entry, the selection kept when it
    /// is still there.
    pub fn rebuild(&mut self, ctx: &mut NodeContext) {
        for (button, _) in std::mem::take(&mut self.rows) {
            ctx.despawn(button);
        }
        let Some(files) = self.files() else {
            let b = Button::new("No project folder").flat().disabled();
            let id = ctx.spawn_child(self.list, b);
            self.rows.push((
                id,
                FileEntry {
                    rel: String::new(),
                    name: String::new(),
                    kind: FileKind::Folder,
                    depth: 0,
                    expanded: false,
                },
            ));
            return;
        };
        let entries = files.list(&self.expanded);
        if self
            .selected
            .as_ref()
            .is_some_and(|s| !entries.iter().any(|e| &e.rel == s))
        {
            self.selected = None;
        }
        for entry in entries {
            let text = match entry.kind {
                FileKind::Folder if entry.expanded => format!("▼ {}", entry.name),
                FileKind::Folder => format!("▶ {}", entry.name),
                _ => entry.name.clone(),
            };
            let indent = entry.depth as f32 * INDENT
                + if entry.kind == FileKind::Folder {
                    0.0
                } else {
                    12.0
                };
            let b = Button::new(text)
                .flat()
                .with_hint(entry.kind.label())
                .with_indent(indent)
                .with_selected(self.selected.as_deref() == Some(entry.rel.as_str()))
                .with_min_size(Vec2::new(0.0, ROW_H));
            let id = ctx.spawn_child(self.list, b);
            self.rows.push((id, entry));
        }
    }

    /// Highlight the selection; mark the scene being edited (●) and the
    /// one armed for placing (+).
    pub fn mark(&self, tree: &mut NodeTree) {
        for (b, entry) in &self.rows {
            if let Some(button) = node_mut::<Button>(tree, *b) {
                let sel = self.selected.as_deref() == Some(entry.rel.as_str());
                if button.selected != sel {
                    button.set_selected(sel);
                }
                let hint = if self.current.as_deref() == Some(entry.rel.as_str()) {
                    "● open".to_string()
                } else if self.placing.as_deref() == Some(entry.rel.as_str()) {
                    "+ placing".to_string()
                } else {
                    entry.kind.label().to_string()
                };
                if button.hint != hint {
                    button.set_hint(hint);
                }
            }
        }
        let kind = self.selected_entry().map(|e| e.kind);
        let any = kind.is_some();
        let wav = self
            .selected
            .as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().ends_with(".wav"));
        let (image, sound) = match self.setting {
            Some(ImportSetting::Image { filter }) if kind == Some(FileKind::Image) => {
                (Some(filter), None)
            }
            Some(ImportSetting::Sound { volume, looping }) if kind == Some(FileKind::Sound) => {
                (None, Some((volume, looping)))
            }
            _ => (None, None),
        };
        let filter_text = match image {
            Some(f) => format!("Filter: {}", f.name()),
            None => "Filter".to_string(),
        };
        let loop_text = match sound {
            Some((_, true)) => "Loop: on",
            Some((_, false)) => "Loop: off",
            None => "Loop",
        };
        for (id, text) in [
            (self.filter, filter_text.as_str()),
            (self.looping, loop_text),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id)
                && b.text != text
            {
                b.text = text.to_string();
            }
        }
        for (id, on) in [
            (
                self.open,
                matches!(
                    kind,
                    Some(
                        FileKind::Scene | FileKind::Script | FileKind::Sprites | FileKind::TileSet
                    )
                ),
            ),
            (self.place, kind == Some(FileKind::Scene)),
            (self.play, kind == Some(FileKind::Sound)),
            (self.rename, any),
            (self.duplicate, any && kind != Some(FileKind::Folder)),
            (self.delete, any),
            (self.reveal, self.root.is_some()),
            (self.filter, image.is_some()),
            (self.vol_down, sound.is_some_and(|(v, _)| v > 0.0)),
            (self.vol_up, sound.is_some_and(|(v, _)| v < 1.0)),
            (self.looping, sound.is_some()),
            (self.to_ogg, wav || kind == Some(FileKind::Folder)),
            (self.new_scene, self.root.is_some()),
            (self.new_script, self.root.is_some()),
            (self.new_folder, self.root.is_some()),
            (self.import, self.root.is_some()),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id)
                && b.is_disabled() == on
            {
                b.set_disabled(!on);
            }
        }
    }

    /// Show `text` under the tree (the selection's details).
    pub fn set_details(&self, tree: &mut NodeTree, text: &str) {
        set_label(tree, self.details, text);
    }

    /// Preview an image under the tree, or none.
    pub fn show_image(&mut self, ctx: &mut NodeContext, image: Option<(TextureId, Vec2)>) {
        if let Some(old) = self.image.take() {
            ctx.despawn(old);
        }
        if let Some((texture, size)) = image {
            let widget = Image::new(texture, size)
                .with_mode(ImageMode::AspectFit)
                .with_anchors(Anchors::FULL_RECT);
            self.image = Some(ctx.spawn_child(self.image_box, widget));
        }
        set_visible(ctx.tree(), self.image_box, self.image.is_some());
        self.replace(ctx.tree());
    }

    /// The droppable row (a scene or an image) under `pos`, if the tab
    /// is showing.
    pub fn file_at(&self, tree: &NodeTree, pos: Vec2) -> Option<&FileEntry> {
        if !tree.get(self.page).is_some_and(|n| n.visible()) {
            return None;
        }
        let scroll = tree
            .get(self.scroll)?
            .as_any()
            .downcast_ref::<ScrollContainer>()?
            .rect();
        if !scroll.contains(pos) {
            return None;
        }
        self.rows.iter().find_map(|(b, e)| {
            let r: Rect = tree.get(*b)?.as_any().downcast_ref::<Button>()?.rect();
            (r.contains(pos) && e.kind.is_droppable()).then_some(e)
        })
    }

    /// Open the prompt for `prompt`, its field holding `text`.
    pub fn ask(&mut self, tree: &mut NodeTree, ui_root: NodeId, prompt: Prompt) {
        let (question, field, ok) = match &prompt {
            Prompt::NewScene(f) => (
                format!("New scene in {}", folder_name(f)),
                "new_scene".to_string(),
                "Create",
            ),
            Prompt::NewScript(f) => (
                format!("New script in {}", folder_name(f)),
                "new_script".to_string(),
                "Create",
            ),
            Prompt::NewFolder(f) => (
                format!("New folder in {}", folder_name(f)),
                "new_folder".to_string(),
                "Create",
            ),
            Prompt::Rename(rel) => (format!("Rename or move {rel} to"), rel.clone(), "Rename"),
            Prompt::Duplicate(rel) => (
                format!("Copy {rel} to"),
                self.files().map(|f| f.copy_name(rel)).unwrap_or_default(),
                "Copy",
            ),
            Prompt::Delete(rel) => {
                let users = self.files().map(|f| f.references(rel)).unwrap_or_default();
                let text = match users.len() {
                    0 => format!("Move {rel} to the trash?"),
                    1 => format!("Move {rel} to the trash? {} uses it.", users[0]),
                    n => format!("Move {rel} to the trash? {n} files use it."),
                };
                (text, String::new(), "Delete")
            }
            Prompt::Import(f) => (
                format!("Copy a file or folder into {}", folder_name(f)),
                String::new(),
                "Import",
            ),
        };
        let typed = !matches!(prompt, Prompt::Delete(_));
        set_label(tree, self.prompt_text, question);
        if let Some(input) = node_mut::<TextInput>(tree, self.prompt_field) {
            input.set_text(field);
            input.base_mut().visible = typed;
        }
        if let Some(b) = node_mut::<Button>(tree, self.prompt_ok) {
            b.set_text(ok);
        }
        set_visible(tree, self.prompt_box, true);
        if let Some(root) = node_mut::<UiRoot>(tree, ui_root) {
            root.request_focus(None);
        }
        self.focus_prompt = typed;
        self.prompt = Some(prompt);
        self.replace(tree);
    }

    pub fn close_prompt(&mut self, tree: &mut NodeTree) {
        self.prompt = None;
        self.focus_prompt = false;
        set_visible(tree, self.prompt_box, false);
        self.replace(tree);
    }

    /// The prompt's answer as an operation (and the prompt closed).
    fn answer(&mut self, tree: &mut NodeTree) -> Option<FileOp> {
        let prompt = self.prompt.clone()?;
        let text = tree
            .get(self.prompt_field)
            .and_then(|n| n.as_any().downcast_ref::<TextInput>())
            .map(|t| t.text().trim().to_string())
            .unwrap_or_default();
        let named = |text: &str| (!text.is_empty()).then(|| text.to_string());
        let op = match prompt {
            Prompt::NewScene(folder) => FileOp::NewScene {
                folder,
                name: named(&text)?,
            },
            Prompt::NewScript(folder) => FileOp::NewScript {
                folder,
                name: named(&text)?,
            },
            Prompt::NewFolder(folder) => FileOp::NewFolder {
                folder,
                name: named(&text)?,
            },
            Prompt::Rename(from) => FileOp::Rename {
                from,
                to: named(&text)?,
            },
            Prompt::Duplicate(from) => FileOp::Duplicate {
                from,
                to: named(&text)?,
            },
            Prompt::Delete(rel) => FileOp::Delete(rel),
            Prompt::Import(folder) => FileOp::Import {
                source: named(&text)?,
                folder,
            },
        };
        self.close_prompt(tree);
        Some(op)
    }

    /// Enter in the prompt's field.
    pub fn submit(&mut self, tree: &mut NodeTree, field: NodeId) -> Option<EditorCommand> {
        (field == self.prompt_field)
            .then(|| self.answer(tree).map(EditorCommand::File))
            .flatten()
    }

    /// A click on one of the tab's buttons: the command to send, if
    /// any. Folders open and close here (the caller rebuilds).
    pub fn click(
        &mut self,
        tree: &mut NodeTree,
        ui_root: NodeId,
        button: NodeId,
    ) -> Option<ClickResult> {
        use ClickResult::{Rebuild, Send};
        use EditorCommand as C;
        let now = tree.time();
        let double = self
            .last_click
            .is_some_and(|(b, t)| b == button && now - t <= DOUBLE_CLICK);
        self.last_click = Some((button, now));
        if let Some((_, entry)) = self.rows.iter().find(|(b, _)| *b == button).cloned() {
            if entry.rel.is_empty() {
                return None;
            }
            if entry.kind == FileKind::Folder {
                if !self.expanded.remove(&entry.rel) {
                    self.expanded.insert(entry.rel.clone());
                }
                self.selected = Some(entry.rel);
                return Some(Rebuild);
            }
            self.selected = Some(entry.rel.clone());
            if double && entry.kind == FileKind::Scene {
                self.last_click = None;
                return Some(Send(C::OpenScene(entry.rel)));
            }
            if double && entry.kind == FileKind::Sprites {
                self.last_click = None;
                return Some(Send(C::OpenSpritesFile(entry.rel)));
            }
            if double && entry.kind == FileKind::TileSet {
                self.last_click = None;
                return Some(Send(C::OpenTilesFile(entry.rel)));
            }
            if double && entry.kind == FileKind::Script {
                self.last_click = None;
                return Some(Send(C::OpenScriptFile(entry.rel)));
            }
            return Some(Send(C::File(FileOp::Select(entry.rel))));
        }
        let selected = self.selected.clone();
        let folder = self.target_folder();
        let send = |c| Some(Send(c));
        match button {
            b if b == self.open => {
                let rel = selected?;
                match FileKind::of(std::path::Path::new(&rel)) {
                    Some(FileKind::Script) => send(C::OpenScriptFile(rel)),
                    Some(FileKind::Sprites) => send(C::OpenSpritesFile(rel)),
                    Some(FileKind::TileSet) => send(C::OpenTilesFile(rel)),
                    _ => send(C::OpenScene(rel)),
                }
            }
            b if b == self.place => send(C::PlaceInstance(selected?)),
            b if b == self.play => send(C::File(FileOp::PlaySound(selected?))),
            b if b == self.reveal => send(C::File(FileOp::Reveal(selected.unwrap_or_default()))),
            b if b == self.to_ogg => send(C::File(FileOp::ConvertToOgg(selected?))),
            b if [self.filter, self.vol_down, self.vol_up, self.looping].contains(&b) => {
                let rel = selected?;
                let next = match (self.setting?, b) {
                    (ImportSetting::Image { filter }, _) => ImportSetting::Image {
                        filter: match filter {
                            Filter::Nearest => Filter::Linear,
                            Filter::Linear => Filter::Nearest,
                        },
                    },
                    (ImportSetting::Sound { volume, looping }, b) => {
                        let step =
                            |v: f32, by: f32| ((v + by).clamp(0.0, 1.0) * 10.0).round() / 10.0;
                        ImportSetting::Sound {
                            volume: if b == self.vol_down {
                                step(volume, -VOLUME_STEP)
                            } else if b == self.vol_up {
                                step(volume, VOLUME_STEP)
                            } else {
                                volume
                            },
                            looping: looping ^ (b == self.looping),
                        }
                    }
                };
                send(C::File(FileOp::SetImport(rel, next)))
            }
            b if b == self.rename => {
                self.ask(tree, ui_root, Prompt::Rename(selected?));
                None
            }
            b if b == self.duplicate => {
                self.ask(tree, ui_root, Prompt::Duplicate(selected?));
                None
            }
            b if b == self.delete => {
                self.ask(tree, ui_root, Prompt::Delete(selected?));
                None
            }
            b if b == self.new_scene => {
                self.ask(tree, ui_root, Prompt::NewScene(folder));
                None
            }
            b if b == self.new_script => {
                self.ask(tree, ui_root, Prompt::NewScript(folder));
                None
            }
            b if b == self.new_folder => {
                self.ask(tree, ui_root, Prompt::NewFolder(folder));
                None
            }
            b if b == self.import => {
                self.ask(tree, ui_root, Prompt::Import(folder));
                None
            }
            b if b == self.prompt_cancel => {
                self.close_prompt(tree);
                None
            }
            b if b == self.prompt_ok => self.answer(tree).map(|op| Send(C::File(op))),
            _ => None,
        }
    }

    /// Show `rel` selected (after creating or moving it): its folders
    /// open, the row highlighted on the next rebuild.
    pub fn reveal_row(&mut self, rel: &str) {
        let mut folder = parent_of(rel);
        while !folder.is_empty() {
            self.expanded.insert(folder.to_string());
            folder = parent_of(folder);
        }
        self.selected = Some(rel.to_string());
    }

    /// A folder was renamed: keep it (and folders under it) open.
    pub fn moved(&mut self, from: &str, to: &str) {
        let renamed: Vec<String> = self
            .expanded
            .iter()
            .filter(|f| *f == from || f.starts_with(&format!("{from}/")))
            .cloned()
            .collect();
        for f in renamed {
            self.expanded.remove(&f);
            let rest = f[from.len()..].trim_start_matches('/');
            self.expanded.insert(if rest.is_empty() {
                to.to_string()
            } else {
                join(to, rest)
            });
        }
    }
}

/// What a click in the tab asks of the dock.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickResult {
    /// The tree changed shape (a folder opened or closed).
    Rebuild,
    Send(EditorCommand),
}

fn folder_name(folder: &str) -> &str {
    if folder.is_empty() {
        "the project"
    } else {
        folder
    }
}
