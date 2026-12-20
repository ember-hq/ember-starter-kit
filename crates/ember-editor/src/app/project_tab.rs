//! The left dock's **Project** tab (E2, ADR-072; a file explorer since
//! v0.4 D7): the game's folder as a tree, the selection in a small card,
//! and every action on a file in its menu.
//!
//! ```text
//! [⌕][Filter files      ] [+◇] [+<>] [+▭] [⤓]   new scene, script,
//! ▾ ▭ art                                       folder; import
//!      ▣ flame.png                    16 × 16   icon in the kind's
//!      ▣ spark.png                              colour, name, .ext dim
//! ▾ ▭ scenes
//!      ◇ main.escene                   ● open   the scene being edited
//! ▸ ▭ sounds
//! ─────────────────────────────────────────
//! [img] flame.png                               the card: what the
//!       16 × 16 · 1 KB                          selection is, its main
//!       art/flame.png                           action or two, and ⋯
//! [Place in scene] [Reveal]              [⋯]    (its menu)
//! ```
//!
//! - **The filter** keeps the files whose name holds the text and the
//!   folders above them, the match lit; Escape clears it.
//! - **Adding**: the four buttons by the filter add into the selected
//!   folder, the selected file's folder, or the project. The name is
//!   typed in place, in a new row ([`InlineEdit`]): Enter makes it,
//!   Escape cancels. Import takes the path of a file or folder there.
//! - **Rows**: a click selects (and opens or closes a folder), a double
//!   click opens a scene, a script, a sprite sheet or a tile set, a right
//!   click opens the row's menu: only what that kind can do, with its
//!   keys. Once the list was clicked, ↑ ↓ select, ← → fold, Enter opens,
//!   F2 renames, ⌘D duplicates and Backspace moves to the Trash (asking
//!   first in the editor's alert). A scene, an image or a sound dragged
//!   onto the scene view is placed there (`EditorApp::drag`).
//! - **The card** shows the selection: an image's preview, a sound's
//!   player (play and stop, loop, volume), a scene's path and node count;
//!   at most two buttons, the main one first, and ⋯ for the menu.
//!
//! The tab keeps the tree's state (open folders, the selection, the
//! name being typed). What changes files goes to `EditorApp` as
//! [`EditorCommand::File`]: it owns the document, which a rename or a
//! delete may have to reopen.

use super::outline::{paint_panel, rect_of, set_small_icon};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{EditorApp, EditorCommand, add, node_mut, place, set_label, set_visible};
use crate::files::{FileEntry, FileKind, ProjectFiles, all_folders, join, parent_of};
use crate::icons::{Icon, IconSheet};
use crate::imports::{Filter, ImportSetting};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::Key;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_servers::{SoundId, TextureId};
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The filter and the four add buttons above the list: as high as the
/// Scene tab's filter strip, so the two tabs' fields sit alike.
pub const BAR_H: f32 = super::outline::FILTER_H;
/// Indent per folder level: the chevron's width, as the Scene tab's.
const INDENT: f32 = space::LG;
/// The chevron's column, and its icon.
const FOLD_W: f32 = space::ICON;
const SMALL_ICON: f32 = space::ICON;
/// A row's file icon: the grid size, as the Scene tab's.
const ROW_ICON: f32 = 20.0;
/// The bar's icon buttons.
const BAR_BUTTON: f32 = CONTROL_H;
/// The row menu's width.
const MENU_W: f32 = 212.0;
/// The card's image preview, and its parts' heights.
const PREVIEW: f32 = 56.0;
const CARD_PAD_TOP: f32 = space::PANEL_PAD;
const CARD_PAD_BOTTOM: f32 = space::PANEL_PAD;
const CARD_GAP: f32 = space::SECTION_GAP;
const TITLE_H: f32 = 18.0;
const META_H: f32 = 16.0;
const LINE_GAP: f32 = space::XXS;
const PLAYER_H: f32 = CONTROL_H;
const VOLUME_H: f32 = 20.0;
const KNOB: f32 = 12.0;
/// A volume step: the slider snaps to it, as the old − / + buttons did.
pub const VOLUME_STEP: f32 = 0.1;
/// The room each side of a card button's words: two fit the narrowest
/// dock beside the ⋯.
pub const CARD_BUTTON_PAD: f32 = space::MD;
/// Two presses on one row within this many seconds open it.
pub const DOUBLE_CLICK: f64 = 0.4;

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
    /// Ask first (the editor's alert), then [`FileOp::Delete`].
    AskDelete(String),
    /// Move it to the Trash.
    Delete(String),
    /// Copy a file or folder from anywhere on disk into `folder`.
    Import {
        source: String,
        folder: String,
    },
    /// Show it in the system's file manager.
    Reveal(String),
    /// Put its path, relative to the project, on the clipboard.
    CopyPath(String),
    PlaySound(String),
    /// Stop the sound the card's player started.
    StopSound,
    /// Play this scene: the open one at once (F6), another once opened.
    PlayScene(String),
    /// Change a file's import settings (F3).
    SetImport(String, ImportSetting),
    /// Turn a `.wav`, or every one in a folder, into `.ogg` (F3).
    ConvertToOgg(String),
    /// The selection changed: show its card (and say what it can do).
    Select(String),
    /// Read the selected file's card again, quietly.
    Info(String),
}

/// What a row typed in place makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewKind {
    Scene,
    Script,
    Folder,
    /// The path of a file or folder to copy in.
    Import,
}

/// A name typed in place, in a row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineEdit {
    /// A new file or folder (or an import) in `folder`.
    New { kind: NewKind, folder: String },
    /// A new name for this file or folder (a path with `/` moves it).
    Rename(String),
}

/// What a menu item or a card button does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Send(EditorCommand),
    /// Type a new name in place.
    Rename(String),
    /// Type a new file's name in place, in this folder.
    New(NewKind, String),
}

/// A key the list took (`EditorApp::project_keys`), done at the next
/// frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKey {
    Up,
    Down,
    /// Close a folder (else go to the folder above).
    Left,
    /// Open a folder.
    Right,
    Rename,
}

/// One shown row's widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRow {
    /// The row's background, which takes the clicks.
    pub panel: NodeId,
    pub entry: FileEntry,
    /// The name's labels: `(label, lit)` (the filter's match is lit).
    pub names: Vec<(NodeId, bool)>,
}

/// What decides whether the tab takes Escape ([`ProjectTab::escape_state`]).
#[derive(Debug, Clone, Copy)]
pub struct EscapeState {
    ui_root: NodeId,
    filter_field: NodeId,
    edit_field: Option<NodeId>,
    menu_open: bool,
}

impl EscapeState {
    /// The field being typed in, the filter or the menu takes Escape.
    pub fn takes_escape(&self, tree: &mut NodeTree) -> bool {
        let focused = node_mut::<UiRoot>(tree, self.ui_root).and_then(|r| r.focused());
        let typing =
            focused.is_some() && (focused == Some(self.filter_field) || focused == self.edit_field);
        typing || self.menu_open
    }
}

/// One line of the Project list (see [`ProjectTab::rows`]).
#[derive(Debug, Clone, PartialEq)]
enum Slot {
    /// `rows[i]`.
    Row(usize),
    /// The row whose name is being typed again.
    Rename(FileEntry),
    /// The new row, at a depth.
    New(NewKind, usize),
}

/// Lines with widgets past each edge of the view, and how close the
/// view may come to the window's edge before it moves.
const WINDOW_MARGIN: usize = 40;
const WINDOW_SLACK: usize = 10;

/// A list this short has widgets for every line, as before.
const WINDOW_ALL: usize = 300;

/// What `EditorApp` read of the selected file for its card.
#[derive(Debug, Clone, PartialEq)]
pub struct FileInfo {
    pub rel: String,
    pub kind: Option<FileKind>,
    pub bytes: u64,
    /// An image's texture and size.
    pub image: Option<(TextureId, Vec2)>,
    pub setting: Option<ImportSetting>,
    /// A sound's length (seconds) and sample rate.
    pub sound: Option<(f32, u32)>,
    /// A scene's node count.
    pub nodes: Option<usize>,
}

/// The card's widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub panel: NodeId,
    pub preview: NodeId,
    pub title: NodeId,
    pub meta: NodeId,
    pub path: NodeId,
    pub player: NodeId,
    pub play: NodeId,
    pub progress: NodeId,
    pub looping: NodeId,
    pub volume_row: NodeId,
    pub volume: NodeId,
    pub volume_text: NodeId,
    pub knob: NodeId,
    pub primary: NodeId,
    pub secondary: NodeId,
    pub more: NodeId,
}

/// The Project tab's widgets and state (a part of the `Outline`).
#[derive(Clone, Debug)]
pub struct ProjectTab {
    pub page: NodeId,
    pub ui_root: NodeId,
    /// The bar: the filter and the four add buttons.
    pub bar: NodeId,
    /// The filter field, its magnifier inside it.
    pub filter_field: NodeId,
    /// The filter as typed (names match it ignoring case).
    pub filter: String,
    pub new_scene: NodeId,
    pub new_script: NodeId,
    pub new_folder: NodeId,
    pub import: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// Every shown row, in tree order (not the row being typed in).
    /// Only the rows near the view have widgets (v0.5): the others'
    /// `panel` is null and their `names` empty.
    /// Shared, so copying the panel (`with_panel`) stays cheap.
    pub rows: Arc<Vec<FileRow>>,
    /// The list's lines in order: the rows and the row being typed in.
    slots: Arc<Vec<Slot>>,
    /// The lines that have widgets now: `slots[lo..hi]`.
    window: Option<(usize, usize)>,
    /// The list's first child, standing in for the lines above the
    /// window.
    spacer: NodeId,
    /// The folder listed: the project folder, else the scene folder.
    pub root: Option<PathBuf>,
    pub expanded: BTreeSet<String>,
    pub selected: Option<String>,
    /// The scene being edited and the one armed for placing (marked).
    pub current: Option<String>,
    pub placing: Option<String>,
    /// The row under the pointer (an index in `rows`).
    pub hovered: Option<usize>,
    /// The name being typed in place, its row and its field.
    pub edit: Option<InlineEdit>,
    pub edit_row: Option<NodeId>,
    pub edit_field: Option<NodeId>,
    /// Put the keyboard in the field at the next sync (once it shows).
    pub focus_edit: bool,
    /// The field has had the keyboard: losing it ends the typing.
    pub edit_focused: bool,
    pub card: Card,
    pub card_h: f32,
    /// The card's image, while an image is selected.
    pub image: Option<NodeId>,
    /// The selected file as `EditorApp` last read it.
    pub info: Option<FileInfo>,
    /// The selected file's settings, as `EditorApp` last read them.
    pub setting: Option<ImportSetting>,
    /// What the card's two buttons do.
    pub primary_action: Option<Action>,
    pub secondary_action: Option<Action>,
    /// The sound the card plays: its file, its id and when it started.
    pub playing: Option<(String, Option<SoundId>, f64)>,
    /// The volume slider is being dragged (its value while it is).
    pub volume_drag: Option<f32>,
    /// The row menu (a right click, or ⋯), on the shared popup list,
    /// and the action of each of its items (separators have none).
    pub menu: PopupList,
    pub menu_items: Vec<Option<Action>>,
    pub menu_for: Option<String>,
    /// The list has the keys: the last click was on it.
    pub keys: bool,
    pub key_request: Option<ListKey>,
    /// The rows need building again (icons arrived, the open scene changed).
    pub stale: bool,
    /// The page's place and size, from the last [`Self::place`].
    pub top: f32,
    pub size: Vec2,
    /// The last row pressed and when (the tree's clock), for double
    /// clicks.
    pub last_click: Option<(String, f64)>,
    /// Scroll the selected row into view after the next layout.
    pub reveal: bool,
    /// Ask `EditorApp` for the selected file's card at the next frame.
    pub want_info: bool,
    pub icons: Option<IconSheet>,
}

/// What a click in the tab asks of the dock.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickResult {
    /// Done in the tab.
    Handled,
    Send(EditorCommand),
}

/// The icon of a file of `kind` (a folder: open or closed).
pub fn file_icon(kind: FileKind, open: bool) -> Icon {
    match kind {
        FileKind::Folder if open => Icon::FolderOpen,
        FileKind::Folder => Icon::Folder,
        FileKind::Scene => Icon::FileScene,
        FileKind::Script => Icon::Script,
        FileKind::Image => Icon::FileImage,
        FileKind::Sound => Icon::FileAudio,
        FileKind::TileSet => Icon::FileTiles,
        FileKind::Sprites => Icon::FileSprites,
        FileKind::Shader => Icon::FileShader,
        FileKind::Project => Icon::FileProject,
        FileKind::Data => Icon::FileData,
        FileKind::Font => Icon::File,
    }
}

/// The colour of a file of `kind`'s icon: the theme's `file_*` token.
pub fn kind_color(kind: FileKind) -> Color {
    let p = style::palette();
    match kind {
        FileKind::Folder => p.file_folder,
        FileKind::Scene => p.file_scene,
        FileKind::Script => p.file_script,
        FileKind::Image => p.file_image,
        FileKind::Sound => p.file_audio,
        FileKind::TileSet => p.file_tiles,
        FileKind::Sprites => p.file_sprites,
        FileKind::Shader => p.file_shader,
        FileKind::Project => p.file_project,
        FileKind::Data => p.file_data,
        FileKind::Font => p.file_other,
    }
}

/// "Reveal in Finder", "Show in Explorer" or "Show in folder".
pub fn reveal_text() -> &'static str {
    if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in folder"
    }
}

/// The keys shown for Enter and for Backspace (the editor's font has no
/// ↵ or ⌫).
const ENTER_KEY: &str = "Enter";
const DELETE_KEY: &str = "Del";

/// A sound's length as the row and the card show it: "0.4 s", "12 s",
/// "1:05".
pub fn seconds_text(s: f32) -> String {
    if s < 10.0 {
        format!("{s:.1} s")
    } else if s < 60.0 {
        format!("{} s", s.round() as u32)
    } else {
        let s = s.round() as u32;
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The byte ranges of `name` where `filter` matches, ignoring case,
/// if it does.
pub fn match_range(name: &str, filter: &str) -> Option<(usize, usize)> {
    let want: Vec<char> = filter.chars().flat_map(char::to_lowercase).collect();
    if want.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    for start in 0..chars.len() {
        let mut got = Vec::new();
        let mut end = start;
        while got.len() < want.len() && end < chars.len() {
            got.extend(chars[end].1.to_lowercase());
            end += 1;
        }
        if got == want {
            let to = chars.get(end).map_or(name.len(), |c| c.0);
            return Some((chars[start].0, to));
        }
    }
    None
}

/// `name` cut where the match and the extension start and end: each
/// piece with whether it is lit and whether it is the extension.
fn name_pieces(name: &str, folder: bool, hit: Option<(usize, usize)>) -> Vec<(String, bool, bool)> {
    let ext = if folder {
        name.len()
    } else {
        name.rfind('.').filter(|&i| i > 0).unwrap_or(name.len())
    };
    let mut cuts = vec![0, ext, name.len()];
    if let Some((a, b)) = hit {
        cuts.extend([a, b]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter(|w| w[0] < w[1])
        .map(|w| {
            let lit = hit.is_some_and(|(a, b)| w[0] >= a && w[1] <= b);
            (name[w[0]..w[1]].to_string(), lit, w[0] >= ext)
        })
        .collect()
}

/// An icon-only button of the bar or the card.
fn icon_button(tip: &str, fallback: &str) -> Button {
    Button::new(fallback)
        .flat()
        .with_align(Alignment::Center)
        .with_padding(Vec2::ZERO)
        .with_min_size(Vec2::new(BAR_BUTTON, BAR_BUTTON))
        .with_tooltip(tip)
}

/// A dim one-line label of the card.
fn meta_label(mono: bool) -> Label {
    let p = style::palette();
    let l = Label::new("")
        .with_size(11.0)
        .with_color(p.text_muted)
        .with_ellipsis()
        .with_min_size(Vec2::new(0.0, META_H));
    if mono { l.with_font(FontRole::Mono) } else { l }
}

/// Centre `node` vertically in a column under `parent` (an HBox gives
/// its children the full height).
fn centred(
    tree: &mut NodeTree,
    parent: NodeId,
    node: impl ember_scene::Node,
    grow: bool,
) -> NodeId {
    let col = VBox::new();
    let col = add(tree, parent, if grow { col.expanding() } else { col });
    style::spacer(tree, col);
    let id = add(tree, col, node);
    style::spacer(tree, col);
    id
}

impl ProjectTab {
    /// The page under the dock's `panel`, hidden, listing `root`; its
    /// menu goes under `ui_root`.
    pub fn build(
        tree: &mut NodeTree,
        panel: NodeId,
        ui_root: NodeId,
        root: Option<PathBuf>,
    ) -> Self {
        let page = add(tree, panel, Panel::transparent().hidden());
        let bar = add(
            tree,
            page,
            HBox::new()
                .with_spacing(space::XXS)
                .with_padding(Margins::new(
                    space::PANEL_PAD,
                    space::PANEL_PAD,
                    space::PANEL_PAD - space::XS,
                    space::XS,
                )),
        );
        let filter_field = add(
            tree,
            bar,
            TextInput::new()
                .with_placeholder("Filter files")
                .with_min_size(Vec2::new(60.0, CONTROL_H))
                .with_tooltip("Show the files whose name holds this text. Escape clears it.")
                .expanding(),
        );
        add(
            tree,
            bar,
            Panel::transparent().with_min_size(Vec2::new(space::XS, 0.0)),
        );
        let new_scene = add(tree, bar, icon_button("New scene", "+S"));
        let new_script = add(tree, bar, icon_button("New script", "+L"));
        let new_folder = add(tree, bar, icon_button("New folder", "+F"));
        let import = add(
            tree,
            bar,
            icon_button("Import a file or folder (copy it into the game)", "In"),
        );
        let scroll = add(tree, page, ScrollContainer::new());
        let list = add(
            tree,
            scroll,
            VBox::new().with_spacing(0.0).with_padding(Margins::new(
                space::PANEL_PAD - space::XS,
                0.0,
                space::PANEL_PAD - space::XS,
                space::SM,
            )),
        );
        // Rows far above the view have no widgets; this stands in for
        // them (v0.5).
        let spacer = add(tree, list, Panel::transparent().hidden());
        let card = Self::build_card(tree, page);
        let mut menu = PopupList::build_with(tree, ui_root, style::popup());
        // A menu shows every item; only a long list of choices scrolls.
        menu.max_rows = usize::MAX;
        let expanded = root.as_deref().map(all_folders).unwrap_or_default();
        Self {
            page,
            ui_root,
            bar,
            filter_field,
            filter: String::new(),
            new_scene,
            new_script,
            new_folder,
            import,
            scroll,
            list,
            rows: Arc::default(),
            slots: Arc::default(),
            window: None,
            spacer,
            root,
            expanded,
            selected: None,
            current: None,
            placing: None,
            hovered: None,
            edit: None,
            edit_row: None,
            edit_field: None,
            focus_edit: false,
            edit_focused: false,
            card,
            card_h: 0.0,
            image: None,
            info: None,
            setting: None,
            primary_action: None,
            secondary_action: None,
            playing: None,
            volume_drag: None,
            menu,
            menu_items: Vec::new(),
            menu_for: None,
            keys: false,
            key_request: None,
            stale: false,
            top: 0.0,
            size: Vec2::ZERO,
            last_click: None,
            reveal: false,
            want_info: false,
            icons: None,
        }
    }

    fn build_card(tree: &mut NodeTree, page: NodeId) -> Card {
        let p = style::palette();
        let panel = add(
            tree,
            page,
            Panel::new()
                .with_background(p.chrome)
                .with_border(1.0, Some(p.line))
                .hidden(),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(CARD_GAP)
                .collapsing_hidden()
                .with_padding(Margins::new(
                    space::PANEL_PAD,
                    CARD_PAD_TOP,
                    space::PANEL_PAD,
                    CARD_PAD_BOTTOM,
                ))
                .with_anchors(Anchors::FULL_RECT),
        );
        let head = add(
            tree,
            column,
            HBox::new().with_spacing(space::MD).collapsing_hidden(),
        );
        let preview = add(
            tree,
            head,
            Panel::new()
                .with_background(p.scene_view)
                .with_border(1.0, Some(p.line))
                .with_corner_radius(8.0)
                .with_min_size(Vec2::new(PREVIEW, PREVIEW))
                .hidden(),
        );
        let words = add(
            tree,
            head,
            VBox::new()
                .with_spacing(LINE_GAP)
                .collapsing_hidden()
                .expanding(),
        );
        let title = add(
            tree,
            words,
            Label::new("")
                .with_font(FontRole::Strong)
                .with_color(p.text_strong)
                .with_ellipsis()
                .with_min_size(Vec2::new(0.0, TITLE_H)),
        );
        let meta = add(tree, words, meta_label(false));
        let path = add(tree, words, meta_label(true));

        // A sound's player: play / stop, how far it is, loop.
        let player = add(
            tree,
            column,
            HBox::new()
                .with_spacing(space::SM)
                .with_min_size(Vec2::new(0.0, PLAYER_H))
                .hidden(),
        );
        let play = add(
            tree,
            player,
            Button::new("Play")
                .with_style(ButtonStyle::Accent)
                .with_align(Alignment::Center)
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(PLAYER_H, PLAYER_H))
                .with_tooltip("Play the sound"),
        );
        let progress = centred(
            tree,
            player,
            ProgressBar::new(0.0, 1.0)
                .with_fill(p.file_audio)
                .with_background(p.line)
                .with_min_size(Vec2::new(0.0, 4.0)),
            true,
        );
        let looping = add(
            tree,
            player,
            icon_button("Loop: play it again and again", "Loop"),
        );
        // Its volume, a slider in steps of 10 %.
        let volume_row = add(
            tree,
            column,
            HBox::new()
                .with_spacing(space::SM)
                .with_min_size(Vec2::new(0.0, VOLUME_H))
                .hidden(),
        );
        add(
            tree,
            volume_row,
            Label::new("Volume")
                .with_size(12.0)
                .with_color(p.text_secondary),
        );
        let volume = centred(
            tree,
            volume_row,
            ProgressBar::new(0.0, 1.0)
                .with_fill(p.accent)
                .with_background(p.line)
                .with_tooltip("Drag to change how loud it plays")
                .with_min_size(Vec2::new(0.0, 4.0)),
            true,
        );
        let volume_text = add(
            tree,
            volume_row,
            Label::new("100 %")
                .with_size(11.0)
                .with_font(FontRole::Mono)
                .with_color(p.text_muted)
                .with_align(Alignment::Right)
                .with_min_size(Vec2::new(40.0, 0.0)),
        );
        let buttons = add(
            tree,
            column,
            HBox::new()
                .with_spacing(space::INLINE_GAP)
                .collapsing_hidden()
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let primary = add(
            tree,
            buttons,
            Button::new("")
                .with_style(ButtonStyle::Accent)
                .with_font(FontRole::Strong)
                .with_padding(Vec2::new(CARD_BUTTON_PAD, 0.0))
                .with_min_size(Vec2::new(0.0, ROW_H))
                .hidden(),
        );
        let secondary = add(
            tree,
            buttons,
            Button::new("")
                .with_padding(Vec2::new(CARD_BUTTON_PAD, 0.0))
                .with_min_size(Vec2::new(0.0, ROW_H))
                .hidden(),
        );
        style::spacer(tree, buttons);
        let more = add(tree, buttons, icon_button("More actions", "..."));
        // The slider's knob, laid over the bar (placed each frame).
        let knob = add(
            tree,
            panel,
            Panel::new()
                .with_background(p.knob)
                .with_border(0.0, None)
                .with_corner_radius(KNOB / 2.0)
                .hidden(),
        );
        Card {
            panel,
            preview,
            title,
            meta,
            path,
            player,
            play,
            progress,
            looping,
            volume_row,
            volume,
            volume_text,
            knob,
            primary,
            secondary,
            more,
        }
    }

    /// Show icons from `sheet` on the bar now, and on the rows and the
    /// card from the next frame.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        let p = style::palette();
        for (id, icon, tint) in [
            (self.new_scene, Icon::NewScene, p.text_secondary),
            (self.new_script, Icon::NewScript, p.text_secondary),
            (self.new_folder, Icon::NewFolder, p.text_secondary),
            (self.import, Icon::Import, p.text_secondary),
            (self.card.more, Icon::More, p.text_secondary),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                set_small_icon(b, Some(sheet), icon, tint, "");
            }
        }
        if let Some(f) = node_mut::<TextInput>(tree, self.filter_field) {
            f.icon = Some(sheet.image(Icon::Search));
        }
        self.stale = true;
    }

    pub fn files(&self) -> Option<ProjectFiles> {
        self.root.clone().map(ProjectFiles::new)
    }

    /// The selected entry, if it is still listed.
    pub fn selected_entry(&self) -> Option<&FileEntry> {
        let rel = self.selected.as_deref()?;
        self.rows.iter().map(|r| &r.entry).find(|e| e.rel == rel)
    }

    /// The row of `rel`, if it shows.
    pub fn row(&self, rel: &str) -> Option<NodeId> {
        self.rows
            .iter()
            .find(|r| r.entry.rel == rel)
            .map(|r| r.panel)
            .filter(|p| !p.is_null())
    }

    /// Every text the row of `rel` shows (its name in pieces, its
    /// extension, its detail or "open"), in order.
    pub fn row_texts(&self, tree: &NodeTree, rel: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.row(rel).into_iter().collect();
        while let Some(id) = stack.pop() {
            if let Some(l) = tree.get_as::<Label>(id) {
                out.push(l.text.clone());
            }
            stack.extend(tree.children(id).iter().rev().copied());
        }
        out
    }

    /// The shown rows' paths, in order.
    pub fn rels(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.entry.rel.clone()).collect()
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

    /// Fit the page (`size`, under the tab strip at `top`) to the bar,
    /// the list and the card.
    pub fn place(&mut self, tree: &mut NodeTree, top: f32, size: Vec2) {
        self.top = top;
        self.size = size;
        place::<Panel>(tree, self.page, Vec2::new(0.0, top), size);
        place::<HBox>(tree, self.bar, Vec2::ZERO, Vec2::new(size.x, BAR_H));
        let shown = tree.get(self.card.panel).is_some_and(|n| n.visible());
        let card = if shown {
            self.card_h.min((size.y - BAR_H).max(0.0))
        } else {
            0.0
        };
        let list = Vec2::new(size.x, (size.y - BAR_H - card).max(0.0));
        place::<ScrollContainer>(tree, self.scroll, Vec2::new(0.0, BAR_H), list);
        place::<Panel>(
            tree,
            self.card.panel,
            Vec2::new(0.0, BAR_H + list.y),
            Vec2::new(size.x, card),
        );
    }

    fn replace(&mut self, tree: &mut NodeTree) {
        let (top, size) = (self.top, self.size);
        self.place(tree, top, size);
    }

    /// The entries shown: the open folders' contents, or, with a filter,
    /// every file whose name matches and the folders above it.
    fn shown(&self, files: &ProjectFiles) -> Vec<FileEntry> {
        let filter = self.filter.trim();
        if filter.is_empty() {
            return files.list(&self.expanded);
        }
        let Some(root) = &self.root else {
            return Vec::new();
        };
        let all = files.list(&all_folders(root));
        let mut keep = vec![false; all.len()];
        for (i, e) in all.iter().enumerate() {
            if match_range(&e.name, filter).is_none() {
                continue;
            }
            keep[i] = true;
            let mut depth = e.depth;
            for j in (0..i).rev() {
                if depth == 0 {
                    break;
                }
                if all[j].depth < depth {
                    keep[j] = true;
                    depth = all[j].depth;
                }
            }
        }
        all.into_iter()
            .zip(keep)
            .filter(|(_, k)| *k)
            .map(|(mut e, _)| {
                if e.kind == FileKind::Folder {
                    e.expanded = true;
                }
                e
            })
            .collect()
    }

    /// Re-list the folder: one row per entry, the selection kept when it
    /// is still there, and the row being typed in.
    pub fn rebuild(&mut self, ctx: &mut NodeContext) {
        self.stale = false;
        self.unmaterialize(ctx);
        self.rows = Arc::default();
        self.slots = Arc::default();
        self.window = None;
        self.hovered = None;
        let Some(files) = self.files() else {
            let id = ctx.spawn_child(
                self.list,
                Label::new("No project folder")
                    .with_color(style::palette().text_muted)
                    .with_min_size(Vec2::new(0.0, ROW_H)),
            );
            Arc::make_mut(&mut self.rows).push(FileRow {
                panel: id,
                entry: FileEntry {
                    rel: String::new(),
                    name: String::new(),
                    kind: FileKind::Folder,
                    depth: 0,
                    expanded: false,
                },
                names: Vec::new(),
            });
            Arc::make_mut(&mut self.slots).push(Slot::Row(0));
            self.window = Some((0, 1));
            return;
        };
        let entries = self.shown(&files);
        if self
            .selected
            .as_ref()
            .is_some_and(|s| !entries.iter().any(|e| &e.rel == s))
        {
            self.selected = None;
        }
        // A new row goes first in its folder: right under the folder's
        // row, or at the top for the project.
        let new_in = match &self.edit {
            Some(InlineEdit::New { kind, folder }) => Some((*kind, folder.clone())),
            _ => None,
        };
        let (mut rows, mut slots) = (Vec::new(), Vec::new());
        if let Some((kind, folder)) = &new_in
            && folder.is_empty()
        {
            slots.push(Slot::New(*kind, 0));
        }
        for entry in entries {
            let renaming = matches!(&self.edit, Some(InlineEdit::Rename(r)) if *r == entry.rel);
            if renaming {
                slots.push(Slot::Rename(entry.clone()));
            } else {
                rows.push(FileRow {
                    panel: NodeId::default(),
                    entry: entry.clone(),
                    names: Vec::new(),
                });
                slots.push(Slot::Row(rows.len() - 1));
            }
            if let Some((kind, folder)) = &new_in
                && *folder == entry.rel
            {
                slots.push(Slot::New(*kind, entry.depth + 1));
            }
        }
        self.rows = Arc::new(rows);
        self.slots = Arc::new(slots);
        let editing = self
            .slots
            .iter()
            .any(|s| matches!(s, Slot::Rename(_) | Slot::New(..)));
        if self.edit.is_some() && !editing {
            // Its folder or file is gone.
            self.edit = None;
        }
        self.materialize_with(ctx, &files);
        self.paint(ctx.tree());
        self.update_card(ctx.tree());
    }

    /// Give widgets to the lines near the view, and take them from the
    /// others, when the view moved far enough (v0.5): a big game lists
    /// thousands of files, and a row is ten controls. The spacer takes
    /// the place of the lines above; the list keeps the height of all
    /// of them, so the scrollbar is the same. Nothing changes on screen.
    pub fn materialize(&mut self, ctx: &mut NodeContext) {
        // The field being typed in keeps its widgets (and its text).
        if self.edit.is_some() || self.slots.is_empty() || self.root.is_none() {
            return;
        }
        if self.wanted_window(ctx.tree()) == self.window {
            return;
        }
        if let Some(files) = self.files() {
            self.materialize_with(ctx, &files);
        }
    }

    /// The window the view asks for: the current one while it still
    /// covers the view with room to spare.
    fn wanted_window(&self, tree: &NodeTree) -> Option<(usize, usize)> {
        let n = self.slots.len();
        if n <= WINDOW_ALL {
            return Some((0, n));
        }
        let (top, h) = tree
            .get_as::<ScrollContainer>(self.scroll)
            .map_or((0.0, 0.0), |s| (s.scroll(), s.rect().h));
        let first = ((top / ROW_H).floor().max(0.0) as usize).min(n);
        let last = (((top + h) / ROW_H).ceil().max(0.0) as usize).min(n);
        if let Some((lo, hi)) = self.window {
            let room_above = lo == 0 || lo + WINDOW_SLACK <= first;
            let room_below = hi == n || last + WINDOW_SLACK <= hi;
            if hi <= n && room_above && room_below {
                return self.window;
            }
        }
        let mut lo = first.saturating_sub(WINDOW_MARGIN);
        let mut hi = (last + WINDOW_MARGIN).min(n);
        // The row being typed in always has its widgets.
        if let Some(e) = self
            .slots
            .iter()
            .position(|s| matches!(s, Slot::Rename(_) | Slot::New(..)))
        {
            lo = lo.min(e);
            hi = hi.max(e + 1);
        }
        Some((lo, hi))
    }

    fn materialize_with(&mut self, ctx: &mut NodeContext, files: &ProjectFiles) {
        let n = self.slots.len();
        let Some((lo, hi)) = self.wanted_window(ctx.tree()) else {
            return;
        };
        self.unmaterialize(ctx);
        for k in lo..hi {
            match self.slots[k].clone() {
                Slot::Row(i) => {
                    let entry = self.rows[i].entry.clone();
                    let row = self.spawn_row(ctx, files, &entry);
                    Arc::make_mut(&mut self.rows)[i] = row;
                }
                Slot::Rename(entry) => self.spawn_rename_row(ctx, &entry),
                Slot::New(kind, depth) => self.spawn_new_row(ctx, kind, depth),
            }
        }
        self.window = Some((lo, hi));
        let above = Vec2::new(0.0, lo as f32 * ROW_H);
        if let Some(p) = node_mut::<Panel>(ctx.tree(), self.spacer) {
            p.base_mut().min_size = above;
            p.base_mut().visible = lo > 0;
        }
        // The list as tall as all its lines (and its padding below).
        let floor = if hi < n {
            Vec2::new(0.0, n as f32 * ROW_H + space::SM)
        } else {
            Vec2::ZERO
        };
        if let Some(l) = node_mut::<VBox>(ctx.tree(), self.list) {
            l.base_mut().min_size = floor;
        }
    }

    /// Take the widgets from every line that has them.
    fn unmaterialize(&mut self, ctx: &mut NodeContext) {
        let spawned = self.rows.iter().any(|r| !r.panel.is_null());
        for row in Arc::make_mut(&mut self.rows).iter_mut().filter(|_| spawned) {
            if !row.panel.is_null() {
                ctx.despawn(row.panel);
                row.panel = NodeId::default();
                row.names.clear();
            }
        }
        if let Some(row) = self.edit_row.take() {
            ctx.despawn(row);
        }
        self.edit_field = None;
        self.window = None;
    }

    /// The fold column, the icon and the gap after it.
    fn row_lead(&self, ctx: &mut NodeContext, hbox: NodeId, kind: FileKind, open: bool) {
        let p = style::palette();
        if kind == FileKind::Folder {
            match self.icons {
                Some(sheet) => {
                    let icon = if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    ctx.spawn_child(
                        hbox,
                        ember_ui::Icon::new(sheet.image(icon))
                            .with_size(SMALL_ICON)
                            .with_tint(p.text_secondary)
                            .with_min_size(Vec2::new(FOLD_W, 0.0)),
                    );
                }
                None => {
                    ctx.spawn_child(
                        hbox,
                        Label::new(if open { "v" } else { ">" })
                            .with_color(p.text_secondary)
                            .with_align(Alignment::Center)
                            .with_min_size(Vec2::new(FOLD_W, 0.0)),
                    );
                }
            }
        } else {
            ctx.spawn_child(
                hbox,
                Panel::transparent().with_min_size(Vec2::new(FOLD_W, 0.0)),
            );
        }
        // XS after the fold column: the icon sits where the Scene
        // tab's does (its name button's padding).
        ctx.spawn_child(
            hbox,
            Panel::transparent().with_min_size(Vec2::new(space::XS, 0.0)),
        );
        if let Some(sheet) = self.icons {
            ctx.spawn_child(
                hbox,
                ember_ui::Icon::new(sheet.image(file_icon(kind, open)))
                    .with_size(ROW_ICON)
                    .with_tint(kind_color(kind))
                    .with_min_size(Vec2::new(ROW_ICON + 2.0, 0.0)),
            );
        }
        ctx.spawn_child(
            hbox,
            Panel::transparent().with_min_size(Vec2::new(space::XS, 0.0)),
        );
    }

    /// A row's background and its box.
    fn row_box(ctx: &mut NodeContext, list: NodeId, depth: usize) -> (NodeId, NodeId) {
        let panel = ctx.spawn_child(
            list,
            Panel::new()
                .with_border(0.0, None)
                .with_corner_radius(6.0)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        if let Some(pn) = node_mut::<Panel>(ctx.tree(), panel) {
            paint_panel(pn, false, false, false);
        }
        let hbox = ctx.spawn_child(
            panel,
            HBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(
                    space::XXS + depth as f32 * INDENT,
                    0.0,
                    space::SM,
                    0.0,
                ))
                .with_anchors(Anchors::FULL_RECT),
        );
        (panel, hbox)
    }

    fn spawn_row(&self, ctx: &mut NodeContext, files: &ProjectFiles, e: &FileEntry) -> FileRow {
        let p = style::palette();
        let folder = e.kind == FileKind::Folder;
        let (panel, hbox) = Self::row_box(ctx, self.list, e.depth);
        self.row_lead(ctx, hbox, e.kind, e.expanded);
        let open = self.current.as_deref() == Some(e.rel.as_str());
        let font = if open {
            FontRole::Strong
        } else {
            FontRole::Body
        };
        let hit = match_range(&e.name, self.filter.trim());
        let mut names = Vec::new();
        for (text, lit, ext) in name_pieces(&e.name, folder, hit) {
            let (colour, role) = if lit {
                (p.accent_fg, FontRole::Strong)
            } else if ext {
                (p.text_muted, FontRole::Body)
            } else {
                (p.text, font)
            };
            let id = ctx.spawn_child(hbox, Label::new(text).with_color(colour).with_font(role));
            if !ext {
                names.push((id, lit));
            }
        }
        ctx.spawn_child(hbox, Panel::transparent().expanding());
        // The tail: the open scene, the one armed for placing, or a
        // detail when it helps (an image's size, a sound's length).
        let placing = self.placing.as_deref() == Some(e.rel.as_str());
        if open || placing {
            let dot = Panel::new()
                .with_background(p.accent)
                .with_border(0.0, None)
                .with_corner_radius(3.0)
                .with_min_size(Vec2::new(6.0, 6.0));
            let col = ctx.spawn_child(hbox, VBox::new());
            ctx.spawn_child(col, Panel::transparent().expanding());
            ctx.spawn_child(col, dot);
            ctx.spawn_child(col, Panel::transparent().expanding());
            ctx.spawn_child(
                hbox,
                Panel::transparent().with_min_size(Vec2::new(space::XS, 0.0)),
            );
            ctx.spawn_child(
                hbox,
                Label::new(if open { "open" } else { "placing" })
                    .with_size(11.5)
                    .with_color(p.text_muted),
            );
        } else if let Some(detail) = row_detail(files, e) {
            ctx.spawn_child(
                hbox,
                Label::new(detail).with_size(11.5).with_color(p.text_muted),
            );
        }
        FileRow {
            panel,
            entry: e.clone(),
            names,
        }
    }

    /// The row whose name is being typed again.
    fn spawn_rename_row(&mut self, ctx: &mut NodeContext, e: &FileEntry) {
        let (panel, hbox) = Self::row_box(ctx, self.list, e.depth);
        self.row_lead(ctx, hbox, e.kind, e.expanded);
        let field = ctx.spawn_child(
            hbox,
            TextInput::new()
                .with_text(e.name.clone())
                .with_max_len(256)
                .with_tooltip("Enter renames; Escape keeps the name. A path with / moves it.")
                .expanding(),
        );
        self.edit_row = Some(panel);
        self.edit_field = Some(field);
    }

    /// The new row, at `depth`, its field holding a first name.
    fn spawn_new_row(&mut self, ctx: &mut NodeContext, kind: NewKind, depth: usize) {
        let (panel, hbox) = Self::row_box(ctx, self.list, depth);
        let (file_kind, text, tip) = match kind {
            NewKind::Scene => (
                FileKind::Scene,
                "new_scene",
                "The new scene's name: Enter makes it",
            ),
            NewKind::Script => (
                FileKind::Script,
                "new_script",
                "The new script's name: Enter makes it",
            ),
            NewKind::Folder => (
                FileKind::Folder,
                "new_folder",
                "The new folder's name: Enter makes it",
            ),
            NewKind::Import => (
                FileKind::Font,
                "",
                "The path of a file or folder to copy in: Enter imports it",
            ),
        };
        if kind == NewKind::Import {
            ctx.spawn_child(
                hbox,
                Panel::transparent().with_min_size(Vec2::new(FOLD_W + space::XS, 0.0)),
            );
            if let Some(sheet) = self.icons {
                ctx.spawn_child(
                    hbox,
                    ember_ui::Icon::new(sheet.image(Icon::Import))
                        .with_size(ROW_ICON)
                        .with_tint(style::palette().text_secondary)
                        .with_min_size(Vec2::new(ROW_ICON + 2.0, 0.0)),
                );
            }
            ctx.spawn_child(
                hbox,
                Panel::transparent().with_min_size(Vec2::new(space::XS, 0.0)),
            );
        } else {
            self.row_lead(ctx, hbox, file_kind, false);
        }
        let mut input = TextInput::new()
            .with_text(text)
            .with_max_len(512)
            .with_tooltip(tip)
            .expanding();
        if kind == NewKind::Import {
            input = input.with_placeholder("Path of a file or folder");
        }
        let field = ctx.spawn_child(hbox, input);
        self.edit_row = Some(panel);
        self.edit_field = Some(field);
    }

    /// Start typing `edit` in place (the row shows at the next rebuild,
    /// done here).
    pub fn start_edit(&mut self, ctx: &mut NodeContext, edit: InlineEdit) {
        if let InlineEdit::New { folder, .. } = &edit
            && !folder.is_empty()
        {
            // Its folder opens, so the new row shows inside it.
            let mut f = folder.as_str();
            while !f.is_empty() {
                self.expanded.insert(f.to_string());
                f = parent_of(f);
            }
        }
        self.edit = Some(edit);
        self.focus_edit = true;
        self.edit_focused = false;
        if let Some(r) = node_mut::<UiRoot>(ctx.tree(), self.ui_root) {
            r.request_focus(None);
        }
        self.rebuild(ctx);
    }

    /// Stop typing, making nothing.
    pub fn cancel_edit(&mut self, ctx: &mut NodeContext) {
        self.edit = None;
        self.focus_edit = false;
        self.edit_focused = false;
        if let Some(r) = node_mut::<UiRoot>(ctx.tree(), self.ui_root) {
            r.request_focus(None);
        }
        self.rebuild(ctx);
    }

    /// The field to give the keyboard to, once (`EditorApp::sync`).
    pub fn take_focus(&mut self) -> Option<NodeId> {
        if !self.focus_edit {
            return None;
        }
        self.focus_edit = false;
        self.edit_field
    }

    /// The typed text as an operation, the typing ended; `None` (and
    /// nothing made) for an empty name or an unchanged one.
    fn answer(&mut self, ctx: &mut NodeContext) -> Option<FileOp> {
        let edit = self.edit.clone()?;
        let text = self
            .edit_field
            .and_then(|f| ctx.tree().get_as::<TextInput>(f))
            .map(|t| t.text().trim().to_string())
            .unwrap_or_default();
        self.cancel_edit(ctx);
        if text.is_empty() {
            return None;
        }
        Some(match edit {
            InlineEdit::New { kind, folder } => match kind {
                NewKind::Scene => FileOp::NewScene { folder, name: text },
                NewKind::Script => FileOp::NewScript { folder, name: text },
                NewKind::Folder => FileOp::NewFolder { folder, name: text },
                NewKind::Import => FileOp::Import {
                    source: text,
                    folder,
                },
            },
            InlineEdit::Rename(from) => {
                let to = if text.contains('/') {
                    text
                } else {
                    join(parent_of(&from), &text)
                };
                if to == from {
                    return None;
                }
                FileOp::Rename { from, to }
            }
        })
    }

    /// Enter in a field of the tab.
    pub fn submit(&mut self, ctx: &mut NodeContext, field: NodeId) -> Option<EditorCommand> {
        if Some(field) != self.edit_field {
            return None;
        }
        self.answer(ctx).map(EditorCommand::File)
    }

    /// Show the rows matching `text`.
    pub fn set_filter(&mut self, ctx: &mut NodeContext, text: &str) {
        if self.filter == text {
            return;
        }
        self.filter = text.to_string();
        self.rebuild(ctx);
    }

    /// Paint the selection and the hover on the rows.
    pub fn paint(&self, tree: &mut NodeTree) {
        let p = style::palette();
        for (i, row) in self.rows.iter().enumerate() {
            if row.panel.is_null() {
                continue;
            }
            let selected = self.selected.as_deref() == Some(row.entry.rel.as_str());
            let hovered = self.hovered == Some(i);
            if let Some(pn) = node_mut::<Panel>(tree, row.panel) {
                paint_panel(pn, selected, hovered, false);
            }
            for &(label, lit) in &row.names {
                let colour = if lit {
                    p.accent_fg
                } else if selected {
                    p.selection_text
                } else {
                    p.text
                };
                if let Some(l) = node_mut::<Label>(tree, label)
                    && l.color != Some(colour)
                {
                    l.color = Some(colour);
                }
            }
        }
    }

    /// Note the scene being edited and the one armed for placing; their
    /// rows are built again when either changed. The selection painted.
    pub fn mark(&mut self, tree: &mut NodeTree, current: Option<&str>, placing: Option<&str>) {
        if self.current.as_deref() != current || self.placing.as_deref() != placing {
            self.current = current.map(str::to_string);
            self.placing = placing.map(str::to_string);
            self.stale = true;
        }
        self.paint(tree);
    }

    /// Show the card of `info` (from `EditorApp`), its image previewed.
    pub fn show_info(&mut self, ctx: &mut NodeContext, info: FileInfo) {
        if let Some(old) = self.image.take() {
            ctx.despawn(old);
        }
        if let Some((texture, size)) = info.image {
            let widget = Image::new(texture, size)
                .with_mode(ImageMode::AspectFit)
                .with_anchors(Anchors::FULL_RECT);
            let id = ctx.spawn_child(self.card.preview, widget);
            if let Some(i) = node_mut::<Image>(ctx.tree(), id) {
                let base = i.base_mut();
                base.offset = Vec2::splat(space::SM);
                base.min_size = Vec2::splat(PREVIEW - 2.0 * space::SM);
            }
            self.image = Some(id);
        }
        self.setting = info.setting;
        self.info = Some(info);
        self.update_card(ctx.tree());
    }

    /// Fill the card for the selection (none: no card).
    pub fn update_card(&mut self, tree: &mut NodeTree) {
        let c = self.card.clone();
        let Some(entry) = self.selected_entry().cloned() else {
            set_visible(tree, c.panel, false);
            set_visible(tree, c.knob, false);
            self.replace(tree);
            return;
        };
        let info = self.info.clone().filter(|i| i.rel == entry.rel);
        let kind = entry.kind;
        let setting = info.as_ref().and_then(|i| i.setting);
        let image = kind == FileKind::Image && self.image.is_some() && info.is_some();
        // The words.
        set_label(tree, c.title, entry.name.as_str());
        let mut meta: Vec<String> = Vec::new();
        if let Some(i) = &info {
            if let Some((_, size)) = i.image {
                meta.push(format!("{} × {}", size.x as u32, size.y as u32));
            }
            if let Some((secs, rate)) = i.sound {
                meta.push(seconds_text(secs));
                meta.push(format!("{:.1} kHz", rate as f32 / 1000.0));
            }
            if let Some(n) = i.nodes {
                meta.push(format!("{n} node{}", if n == 1 { "" } else { "s" }));
            }
            if kind != FileKind::Folder {
                meta.push(super::human_size(i.bytes));
            }
            if let Some(ImportSetting::Image { filter }) = setting {
                meta.push(filter.name().to_string());
            }
        }
        if kind == FileKind::Folder {
            let n = self
                .files()
                .and_then(|f| std::fs::read_dir(f.path(&entry.rel)).ok())
                .map_or(0, |d| d.flatten().count());
            meta.push(format!("{n} item{}", if n == 1 { "" } else { "s" }));
        }
        set_label(tree, c.meta, meta.join(" · "));
        set_label(tree, c.path, entry.rel.as_str());
        // A file's details come a frame after it is picked: its line
        // keeps its room meanwhile, so the card does not shrink and grow
        // back on every click.
        let loading = info.is_none() && kind != FileKind::Folder;
        set_visible(tree, c.meta, !meta.is_empty() || loading);
        set_visible(tree, c.preview, image);
        if let Some(i) = self.image
            && let Some(img) = node_mut::<Image>(tree, i)
        {
            img.base_mut().visible = image;
        }
        // A sound's player.
        let sound = match setting {
            Some(ImportSetting::Sound { volume, looping }) if kind == FileKind::Sound => {
                Some((volume, looping))
            }
            _ => None,
        };
        set_visible(tree, c.player, sound.is_some());
        set_visible(tree, c.volume_row, sound.is_some());
        set_visible(tree, c.knob, sound.is_some());
        if let Some((volume, looping)) = sound {
            let volume = self.volume_drag.unwrap_or(volume);
            self.show_volume(tree, volume);
            let p = style::palette();
            if let Some(b) = node_mut::<Button>(tree, c.looping) {
                let tint = if looping { p.accent_fg } else { p.text_muted };
                set_small_icon(
                    b,
                    self.icons,
                    Icon::Loop,
                    tint,
                    if looping { "Loop on" } else { "Loop" },
                );
                b.set_selected(looping);
                b.base_mut().tooltip = if looping {
                    "Loops: click to play it once".into()
                } else {
                    "Plays once: click to loop it".into()
                };
            }
            self.show_playing(tree);
        }
        // The two buttons.
        let (primary, secondary) = self.card_actions(&entry);
        self.primary_action = primary.as_ref().map(|(_, a, _)| a.clone());
        self.secondary_action = secondary.as_ref().map(|(_, a)| a.clone());
        match &primary {
            Some((text, _, accent)) => {
                if let Some(b) = node_mut::<Button>(tree, c.primary) {
                    if b.text != *text {
                        b.set_text(text.as_str());
                    }
                    b.style = if *accent {
                        ButtonStyle::Accent
                    } else {
                        ButtonStyle::Normal
                    };
                    b.font = if *accent {
                        FontRole::Strong
                    } else {
                        FontRole::Body
                    };
                    b.base_mut().visible = true;
                }
            }
            None => set_visible(tree, c.primary, false),
        }
        match &secondary {
            Some((text, _)) => {
                if let Some(b) = node_mut::<Button>(tree, c.secondary) {
                    if b.text != *text {
                        b.set_text(text.as_str());
                    }
                    b.base_mut().visible = true;
                }
            }
            None => set_visible(tree, c.secondary, false),
        }
        // Its height, as the column lays it out.
        let lines = TITLE_H
            + if meta.is_empty() && !loading {
                0.0
            } else {
                LINE_GAP + META_H
            }
            + LINE_GAP
            + META_H;
        let head = if image { lines.max(PREVIEW) } else { lines };
        let player = if sound.is_some() {
            2.0 * CARD_GAP + PLAYER_H + VOLUME_H
        } else {
            0.0
        };
        self.card_h = CARD_PAD_TOP + head + player + CARD_GAP + ROW_H + CARD_PAD_BOTTOM;
        set_visible(tree, c.panel, true);
        self.replace(tree);
    }

    /// The card's buttons for `e`: `(words, action, accent)` for the main
    /// one, `(words, action)` for the other.
    #[allow(clippy::type_complexity)]
    fn card_actions(
        &self,
        e: &FileEntry,
    ) -> (Option<(String, Action, bool)>, Option<(String, Action)>) {
        use EditorCommand as C;
        let rel = e.rel.clone();
        let send = |c: EditorCommand| Action::Send(c);
        let reveal = Some((
            "Reveal".to_string(),
            send(C::File(FileOp::Reveal(rel.clone()))),
        ));
        let open = self.current.as_deref() == Some(rel.as_str());
        let wav = rel.to_ascii_lowercase().ends_with(".wav");
        match e.kind {
            FileKind::Scene if open => (
                Some((
                    "Play this scene".into(),
                    send(C::File(FileOp::PlayScene(rel.clone()))),
                    true,
                )),
                reveal,
            ),
            FileKind::Scene => (
                Some(("Open".into(), send(C::OpenScene(rel.clone())), true)),
                Some(("Place in scene".into(), send(C::PlaceInstance(rel)))),
            ),
            FileKind::Script | FileKind::Shader => (
                Some(("Open".into(), send(C::OpenScriptFile(rel.clone())), true)),
                reveal,
            ),
            FileKind::Sprites => (
                Some(("Open".into(), send(C::OpenSpritesFile(rel.clone())), true)),
                reveal,
            ),
            FileKind::TileSet => (
                Some(("Open".into(), send(C::OpenTilesFile(rel.clone())), true)),
                reveal,
            ),
            FileKind::Image => (
                Some((
                    "Place in scene".into(),
                    send(C::PlaceInstance(rel.clone())),
                    true,
                )),
                reveal,
            ),
            FileKind::Sound if wav => (
                Some((
                    "Convert to OGG".into(),
                    send(C::File(FileOp::ConvertToOgg(rel))),
                    false,
                )),
                None,
            ),
            FileKind::Sound => (
                Some(("Place in scene".into(), send(C::PlaceInstance(rel)), true)),
                None,
            ),
            FileKind::Project => (
                Some(("Project Settings".into(), send(C::OpenSettings), false)),
                reveal,
            ),
            FileKind::Folder | FileKind::Data | FileKind::Font => {
                (reveal.map(|(t, a)| (t, a, false)), None)
            }
        }
    }

    /// The volume slider at `volume` (0 to 1).
    fn show_volume(&self, tree: &mut NodeTree, volume: f32) {
        if let Some(b) = node_mut::<ProgressBar>(tree, self.card.volume)
            && (b.value() - volume).abs() > f32::EPSILON
        {
            b.set_value(volume);
        }
        set_label(
            tree,
            self.card.volume_text,
            format!("{} %", (volume * 100.0).round()),
        );
    }

    /// The play button and the progress bar, as the card's sound plays.
    fn show_playing(&self, tree: &mut NodeTree) {
        let p = style::palette();
        let now = tree.time();
        let rel = self.selected.as_deref();
        let playing = self
            .playing
            .as_ref()
            .filter(|(r, _, _)| Some(r.as_str()) == rel);
        let length = self.info.as_ref().and_then(|i| i.sound).map(|s| s.0);
        let done = match (playing, length) {
            (Some((_, _, t)), Some(len)) if len > 0.0 => ((now - t) as f32 / len).clamp(0.0, 1.0),
            _ => 0.0,
        };
        if let Some(b) = node_mut::<ProgressBar>(tree, self.card.progress)
            && (b.value() - done).abs() > 1e-3
        {
            b.set_value(done);
        }
        if let Some(b) = node_mut::<Button>(tree, self.card.play) {
            let (icon, text, tip) = if playing.is_some() {
                (Icon::Stop, "Stop", "Stop the sound")
            } else {
                (Icon::Play, "Play", "Play the sound")
            };
            set_small_icon(b, self.icons, icon, p.accent_text, text);
            if b.base().tooltip != tip {
                b.base_mut().tooltip = tip.into();
            }
        }
    }

    /// The menu's items for `e`: only what its kind can do, with keys.
    fn menu_for_entry(&self, e: &FileEntry) -> Vec<Option<(String, String, Action)>> {
        use EditorCommand as C;
        let rel = e.rel.clone();
        let send = |c: EditorCommand| Action::Send(c);
        let file = |op: FileOp| Action::Send(C::File(op));
        let item = |t: &str, k: &str, a: Action| Some((t.to_string(), k.to_string(), a));
        let mut out = Vec::new();
        let open_item = |c: EditorCommand| item("Open", ENTER_KEY, send(c));
        match e.kind {
            FileKind::Folder => {
                out.push(item(
                    "New scene",
                    "",
                    Action::New(NewKind::Scene, rel.clone()),
                ));
                out.push(item(
                    "New script",
                    "",
                    Action::New(NewKind::Script, rel.clone()),
                ));
                out.push(item(
                    "New folder",
                    "",
                    Action::New(NewKind::Folder, rel.clone()),
                ));
                out.push(item(
                    "Import…",
                    "",
                    Action::New(NewKind::Import, rel.clone()),
                ));
                if self.files().is_some_and(|f| has_wav(&f.path(&rel))) {
                    out.push(item(
                        "Convert WAVs to OGG",
                        "",
                        file(FileOp::ConvertToOgg(rel.clone())),
                    ));
                }
            }
            FileKind::Scene => {
                out.push(open_item(C::OpenScene(rel.clone())));
                out.push(item(
                    "Place in scene",
                    "",
                    send(C::PlaceInstance(rel.clone())),
                ));
                // F6 plays the open scene.
                let key = if self.current.as_deref() == Some(rel.as_str()) {
                    "F6"
                } else {
                    ""
                };
                out.push(item(
                    "Play this scene",
                    key,
                    file(FileOp::PlayScene(rel.clone())),
                ));
            }
            FileKind::Script | FileKind::Shader => {
                out.push(open_item(C::OpenScriptFile(rel.clone())))
            }
            FileKind::Sprites => out.push(open_item(C::OpenSpritesFile(rel.clone()))),
            FileKind::TileSet => out.push(open_item(C::OpenTilesFile(rel.clone()))),
            FileKind::Image => {
                out.push(item(
                    "Place in scene",
                    "",
                    send(C::PlaceInstance(rel.clone())),
                ));
                let filter = match self.setting_of(&rel) {
                    Some(ImportSetting::Image { filter }) => filter,
                    _ => Filter::Nearest,
                };
                let (text, next) = match filter {
                    Filter::Nearest => ("Smooth when scaled (Linear)", Filter::Linear),
                    Filter::Linear => ("Sharp pixels (Nearest)", Filter::Nearest),
                };
                out.push(item(
                    text,
                    "",
                    file(FileOp::SetImport(
                        rel.clone(),
                        ImportSetting::Image { filter: next },
                    )),
                ));
            }
            FileKind::Sound => {
                out.push(item("Play", "", file(FileOp::PlaySound(rel.clone()))));
                out.push(item(
                    "Place in scene",
                    "",
                    send(C::PlaceInstance(rel.clone())),
                ));
                if let Some(ImportSetting::Sound { volume, looping }) = self.setting_of(&rel) {
                    let text = if looping { "Play once" } else { "Loop" };
                    out.push(item(
                        text,
                        "",
                        file(FileOp::SetImport(
                            rel.clone(),
                            ImportSetting::Sound {
                                volume,
                                looping: !looping,
                            },
                        )),
                    ));
                }
                if rel.to_ascii_lowercase().ends_with(".wav") {
                    out.push(item(
                        "Convert to OGG",
                        "",
                        file(FileOp::ConvertToOgg(rel.clone())),
                    ));
                }
            }
            FileKind::Project => out.push(item("Project Settings…", "", send(C::OpenSettings))),
            FileKind::Data | FileKind::Font => {}
        }
        if !out.is_empty() {
            out.push(None);
        }
        out.push(item("Rename…", "F2", Action::Rename(rel.clone())));
        if e.kind != FileKind::Folder {
            let to = self.files().map(|f| f.copy_name(&rel)).unwrap_or_default();
            out.push(item(
                "Duplicate",
                &style::command_key("D"),
                file(FileOp::Duplicate {
                    from: rel.clone(),
                    to,
                }),
            ));
        }
        out.push(item("Copy path", "", file(FileOp::CopyPath(rel.clone()))));
        out.push(item(reveal_text(), "", file(FileOp::Reveal(rel.clone()))));
        out.push(None);
        out.push(item(
            "Move to Trash",
            DELETE_KEY,
            file(FileOp::AskDelete(rel)),
        ));
        out
    }

    /// `rel`'s import settings: the card's, if it shows `rel`.
    fn setting_of(&self, rel: &str) -> Option<ImportSetting> {
        self.info
            .as_ref()
            .filter(|i| i.rel == rel)
            .and_then(|i| i.setting)
            .or_else(|| self.files().and_then(|f| f.imports().get(rel)))
    }

    /// The row menu shows.
    pub fn menu_open(&self, _tree: &NodeTree) -> bool {
        self.menu.is_open()
    }

    /// The row menu shows and covers `pos`.
    pub fn menu_covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.menu.covers(tree, pos)
    }

    /// Open the menu of the row of `rel` at `at` (a window point).
    pub fn open_menu(&mut self, ctx: &mut NodeContext, rel: &str, at: Vec2) {
        self.open_menu_in(ctx, rel, PopupPlace::At(at), None);
    }

    /// Open the menu of the row of `rel` at `place`, from `opener`.
    fn open_menu_in(
        &mut self,
        ctx: &mut NodeContext,
        rel: &str,
        place: PopupPlace,
        opener: Option<NodeId>,
    ) {
        self.close_menu(ctx);
        let Some(e) = self
            .rows
            .iter()
            .map(|r| &r.entry)
            .find(|e| e.rel == rel)
            .cloned()
        else {
            return;
        };
        let p = style::palette();
        let mut items = Vec::new();
        for item in self.menu_for_entry(&e) {
            match item {
                Some((text, key, action)) => {
                    let mut item = PopupItem::new(text).with_hint(key);
                    if matches!(
                        &action,
                        Action::Send(EditorCommand::File(FileOp::AskDelete(_)))
                    ) {
                        item = item.with_color(p.error);
                    }
                    items.push(item);
                    self.menu_items.push(Some(action));
                }
                None => {
                    items.push(PopupItem::separator());
                    self.menu_items.push(None);
                }
            }
        }
        let how = PopupOpen::menu(place, opener).with_min_width(MENU_W);
        self.menu.open_in(ctx, self.ui_root, &items, how);
        self.menu_for = Some(e.rel);
    }

    /// Close the row menu.
    pub fn close_menu(&mut self, ctx: &mut NodeContext) {
        self.menu.close(ctx.tree());
        self.menu_items.clear();
        self.menu_for = None;
    }

    /// Select `rel`; the command to send for it (a file's card).
    fn select(&mut self, rel: &str) -> Option<EditorCommand> {
        self.selected = Some(rel.to_string());
        let folder = self
            .rows
            .iter()
            .any(|r| r.entry.rel == rel && r.entry.kind == FileKind::Folder);
        if folder {
            None
        } else {
            Some(EditorCommand::File(FileOp::Select(rel.to_string())))
        }
    }

    /// Do `action` (a menu item or a card button).
    fn act(&mut self, ctx: &mut NodeContext, action: Action) -> Option<EditorCommand> {
        match action {
            Action::Send(c) => Some(c),
            Action::Rename(rel) => {
                self.start_edit(ctx, InlineEdit::Rename(rel));
                None
            }
            Action::New(kind, folder) => {
                self.start_edit(ctx, InlineEdit::New { kind, folder });
                None
            }
        }
    }

    /// A click on one of the tab's buttons, if it is one.
    pub fn click(&mut self, ctx: &mut NodeContext, button: NodeId) -> Option<ClickResult> {
        use ClickResult::{Handled, Send};
        let done = |c: Option<EditorCommand>| Some(c.map_or(Handled, Send));
        if let Some(i) = self.menu.picked(button) {
            let action = self.menu_items.get(i).cloned().flatten();
            self.close_menu(ctx);
            return done(action.and_then(|a| self.act(ctx, a)));
        }
        let folder = self.target_folder();
        let new = |kind| Action::New(kind, folder.clone());
        let action = match button {
            b if b == self.new_scene => new(NewKind::Scene),
            b if b == self.new_script => new(NewKind::Script),
            b if b == self.new_folder => new(NewKind::Folder),
            b if b == self.import => new(NewKind::Import),
            b if b == self.card.primary => self.primary_action.clone()?,
            b if b == self.card.secondary => self.secondary_action.clone()?,
            b if b == self.card.more => {
                // Again: it closes.
                if self.menu.is_open() && self.menu.opener == Some(button) {
                    self.close_menu(ctx);
                    return Some(Handled);
                }
                let rel = self.selected.clone()?;
                // Above the button, right edges lined up, when it fits.
                let r = rect_of(ctx.tree(), button).unwrap_or_default();
                self.open_menu_in(ctx, &rel, PopupPlace::OverEnd(r), Some(button));
                return Some(Handled);
            }
            b if b == self.card.play => {
                let rel = self.selected.clone()?;
                if self.playing.is_some() {
                    self.playing = None;
                    self.show_playing(ctx.tree());
                    return Some(Send(EditorCommand::File(FileOp::StopSound)));
                }
                Action::Send(EditorCommand::File(FileOp::PlaySound(rel)))
            }
            b if b == self.card.looping => {
                let rel = self.selected.clone()?;
                let Some(ImportSetting::Sound { volume, looping }) = self.setting else {
                    return Some(Handled);
                };
                Action::Send(EditorCommand::File(FileOp::SetImport(
                    rel,
                    ImportSetting::Sound {
                        volume,
                        looping: !looping,
                    },
                )))
            }
            _ => return None,
        };
        done(self.act(ctx, action))
    }

    /// The row under `pos`, if the list shows it.
    fn row_at(&self, tree: &NodeTree, pos: Vec2) -> Option<usize> {
        if !self.list_area(tree, pos) {
            return None;
        }
        self.rows
            .iter()
            .position(|r| rect_of(tree, r.panel).is_some_and(|rect| rect.contains(pos)))
    }

    /// `pos` is on the list, the tab shows, and no dialog or popup over
    /// the list takes the pointer first.
    fn list_area(&self, tree: &NodeTree, pos: Vec2) -> bool {
        tree.get(self.page).is_some_and(|n| n.visible())
            && rect_of(tree, self.scroll).is_some_and(|r| r.contains(pos))
            && super::prop_row::reaches(tree, self.scroll, pos)
    }

    /// The droppable row (a scene, an image or a sound) under `pos`, if
    /// the tab is showing.
    pub fn file_at(&self, tree: &NodeTree, pos: Vec2) -> Option<&FileEntry> {
        let i = self.row_at(tree, pos)?;
        let e = &self.rows[i].entry;
        e.kind.is_droppable().then_some(e)
    }

    /// The field being typed in, the filter or the menu takes Escape.
    pub fn takes_escape(&self, tree: &mut NodeTree) -> bool {
        self.escape_state().takes_escape(tree)
    }

    /// What [`Self::takes_escape`] reads, small enough to copy out of
    /// the tree.
    pub fn escape_state(&self) -> EscapeState {
        EscapeState {
            ui_root: self.ui_root,
            filter_field: self.filter_field,
            edit_field: self.edit_field,
            menu_open: self.menu.is_open(),
        }
    }

    /// Each frame: the rows' hover, presses and keys, the menu, Escape in
    /// the fields, the volume slider and the player. The commands to
    /// send.
    pub fn frame(&mut self, ctx: &mut NodeContext) -> Vec<EditorCommand> {
        let mut out = Vec::new();
        if self.stale {
            self.rebuild(ctx);
        }
        let input = ctx.input().clone();
        let pos = input.mouse_pos;
        if self.menu.is_open() {
            // The row under a moving pointer lights; a press outside, or
            // Escape, closes it.
            let _ = self.menu.frame(ctx.tree(), pos);
            let outside = self.menu.press_outside(ctx.tree(), pos);
            if ((input.mouse_left_pressed || input.mouse_right_pressed) && outside)
                || input.is_key_pressed(Key::Escape)
            {
                self.close_menu(ctx);
            }
            return out;
        }
        let shown = ctx.tree().get(self.page).is_some_and(|n| n.visible());
        if !shown {
            self.keys = false;
            self.last_click = None;
            return out;
        }
        if input.mouse_left_pressed || input.mouse_right_pressed {
            self.keys = self.list_area(ctx.tree(), pos);
        }
        let focused = node_mut::<UiRoot>(ctx.tree(), self.ui_root).and_then(|r| r.focused());
        // Escape in the filter clears it.
        if focused == Some(self.filter_field) && input.is_key_pressed(Key::Escape) {
            if let Some(f) = node_mut::<TextInput>(ctx.tree(), self.filter_field) {
                f.set_text("");
            }
            if let Some(r) = node_mut::<UiRoot>(ctx.tree(), self.ui_root) {
                r.request_focus(None);
            }
            self.set_filter(ctx, "");
            return out;
        }
        // The name typed in place: Escape cancels; leaving the field
        // renames (a changed name) or makes nothing (a new row).
        if let Some(field) = self.edit_field {
            if focused == Some(field) {
                self.edit_focused = true;
                if input.is_key_pressed(Key::Escape) {
                    self.cancel_edit(ctx);
                    return out;
                }
            } else if self.edit_focused && !self.focus_edit {
                if matches!(self.edit, Some(InlineEdit::Rename(_))) {
                    if let Some(op) = self.answer(ctx) {
                        out.push(EditorCommand::File(op));
                    }
                } else {
                    self.cancel_edit(ctx);
                }
                return out;
            }
        }
        if let Some(key) = self.key_request.take() {
            out.extend(self.do_key(ctx, key));
        }
        if std::mem::take(&mut self.want_info)
            && let Some(rel) = self.selected.clone()
            && self
                .selected_entry()
                .is_some_and(|e| e.kind != FileKind::Folder)
            && self.info.as_ref().is_none_or(|i| i.rel != rel)
        {
            out.push(EditorCommand::File(FileOp::Info(rel)));
        }
        if std::mem::take(&mut self.reveal) {
            self.scroll_to_selected(ctx.tree());
        }
        // The volume slider and the player.
        out.extend(self.slider(ctx, &input));
        if self.playing.is_some() {
            let length = self.info.as_ref().and_then(|i| i.sound).map(|s| s.0);
            let now = ctx.tree().time();
            if let (Some((_, _, t)), Some(len)) = (&self.playing, length)
                && (now - t) as f32 >= len
            {
                self.playing = None;
            }
            self.show_playing(ctx.tree());
        }
        self.place_knob(ctx.tree());
        // Hover.
        let under = self.row_at(ctx.tree(), pos);
        // A press anywhere else breaks a double click.
        if (input.mouse_left_pressed || input.mouse_right_pressed) && under.is_none() {
            self.last_click = None;
        }
        if under != self.hovered {
            self.hovered = under;
            self.paint(ctx.tree());
        }
        // A right click: select the row and open its menu.
        if input.mouse_right_pressed
            && let Some(i) = under
        {
            let rel = self.rows[i].entry.rel.clone();
            if rel.is_empty() {
                return out;
            }
            out.extend(self.select(&rel));
            self.paint(ctx.tree());
            self.update_card(ctx.tree());
            self.open_menu(ctx, &rel, pos);
            return out;
        }
        // A left press: select; a folder opens or closes; a second press
        // opens a file.
        if input.mouse_left_pressed
            && let Some(i) = under
        {
            let entry = self.rows[i].entry.clone();
            if entry.rel.is_empty() {
                return out;
            }
            let now = ctx.tree().time();
            let double = self
                .last_click
                .as_ref()
                .is_some_and(|(r, t)| *r == entry.rel && now - t <= DOUBLE_CLICK);
            self.last_click = Some((entry.rel.clone(), now));
            if entry.kind == FileKind::Folder {
                if !self.expanded.remove(&entry.rel) {
                    self.expanded.insert(entry.rel.clone());
                }
                self.selected = Some(entry.rel.clone());
                self.rebuild(ctx);
                self.update_card(ctx.tree());
                return out;
            }
            if double && let Some(open) = open_command(&entry) {
                self.last_click = None;
                out.push(open);
                return out;
            }
            out.extend(self.select(&entry.rel));
            self.paint(ctx.tree());
            self.update_card(ctx.tree());
        }
        out
    }

    /// The slider: a press on it starts a drag, the value follows the
    /// pointer in 10 % steps, the release saves it.
    fn slider(&mut self, ctx: &mut NodeContext, input: &ember_input::Input) -> Vec<EditorCommand> {
        let Some(bar) = progress_rect(ctx.tree(), self.card.volume) else {
            return Vec::new();
        };
        let shown = ctx
            .tree()
            .get(self.card.volume_row)
            .is_some_and(|n| n.visible());
        let Some(ImportSetting::Sound { looping, .. }) = self.setting.filter(|_| shown) else {
            self.volume_drag = None;
            return Vec::new();
        };
        let at = |x: f32| {
            let v = ((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0);
            (v / VOLUME_STEP).round() * VOLUME_STEP
        };
        let grab = Rect::new(bar.x - KNOB / 2.0, bar.y - 8.0, bar.w + KNOB, bar.h + 16.0);
        let reaches = super::prop_row::reaches(ctx.tree(), self.card.volume_row, input.mouse_pos);
        if input.mouse_left_pressed && reaches && grab.contains(input.mouse_pos) {
            self.volume_drag = Some(at(input.mouse_pos.x));
        }
        let Some(_) = self.volume_drag else {
            return Vec::new();
        };
        let v = at(input.mouse_pos.x);
        self.volume_drag = Some(v);
        self.show_volume(ctx.tree(), v);
        if input.mouse_left_down {
            return Vec::new();
        }
        self.volume_drag = None;
        let Some(rel) = self.selected.clone() else {
            return Vec::new();
        };
        vec![EditorCommand::File(FileOp::SetImport(
            rel,
            ImportSetting::Sound { volume: v, looping },
        ))]
    }

    /// Lay the knob on the volume bar, where its value is.
    fn place_knob(&self, tree: &mut NodeTree) {
        let shown = tree.get(self.card.volume_row).is_some_and(|n| n.visible());
        let card = rect_of(tree, self.card.panel);
        let bar = progress_rect(tree, self.card.volume);
        let value = tree
            .get_as::<ProgressBar>(self.card.volume)
            .map_or(0.0, ProgressBar::value);
        match (shown, card, bar) {
            (true, Some(card), Some(bar)) if bar.w > 0.0 => {
                let x = bar.x + value * bar.w - KNOB / 2.0 - card.x;
                let y = bar.y + bar.h / 2.0 - KNOB / 2.0 - card.y;
                place::<Panel>(tree, self.card.knob, Vec2::new(x, y), Vec2::splat(KNOB));
                set_visible(tree, self.card.knob, true);
            }
            _ => set_visible(tree, self.card.knob, false),
        }
    }

    /// Scroll the list so the selected row shows.
    fn scroll_to_selected(&self, tree: &mut NodeTree) {
        let Some(view) = rect_of(tree, self.scroll) else {
            return;
        };
        let rect = match self.selected.as_deref().and_then(|s| self.row(s)) {
            Some(row) => rect_of(tree, row),
            // A row without widgets (far from the view): where it would
            // be, every line being one row high.
            None => self.selected.as_deref().and_then(|s| {
                let i = self.rows.iter().position(|r| r.entry.rel == s)?;
                let k = self.slots.iter().position(|x| *x == Slot::Row(i))?;
                let now = tree.get_as::<ScrollContainer>(self.scroll)?.scroll();
                Some(Rect::new(
                    view.x,
                    view.y - now + k as f32 * ROW_H,
                    view.w,
                    ROW_H,
                ))
            }),
        };
        let Some(r) = rect else {
            return;
        };
        if let Some(s) = node_mut::<ScrollContainer>(tree, self.scroll) {
            let now = s.scroll();
            if r.y < view.y {
                s.set_scroll(now - (view.y - r.y));
            } else if r.y + r.h > view.y + view.h {
                s.set_scroll(now + (r.y + r.h - view.y - view.h));
            }
        }
    }

    /// Do a key the list took.
    fn do_key(&mut self, ctx: &mut NodeContext, key: ListKey) -> Vec<EditorCommand> {
        let at = self
            .selected
            .as_deref()
            .and_then(|s| self.rows.iter().position(|r| r.entry.rel == s));
        let n = self.rows.len();
        let pick = |i: usize| i.min(n.saturating_sub(1));
        let mut out = Vec::new();
        match key {
            ListKey::Up | ListKey::Down => {
                if n == 0 {
                    return out;
                }
                let next = match (at, key) {
                    (Some(i), ListKey::Up) => i.saturating_sub(1),
                    (Some(i), _) => pick(i + 1),
                    (None, _) => 0,
                };
                let rel = self.rows[next].entry.rel.clone();
                out.extend(self.select(&rel));
            }
            ListKey::Left | ListKey::Right => {
                let Some(e) = at.map(|i| self.rows[i].entry.clone()) else {
                    return out;
                };
                let open = key == ListKey::Right;
                if e.kind == FileKind::Folder && e.expanded != open && self.filter.trim().is_empty()
                {
                    if open {
                        self.expanded.insert(e.rel.clone());
                    } else {
                        self.expanded.remove(&e.rel);
                    }
                    self.rebuild(ctx);
                } else if !open && !parent_of(&e.rel).is_empty() {
                    let up = parent_of(&e.rel).to_string();
                    out.extend(self.select(&up));
                }
            }
            ListKey::Rename => {
                if let Some(rel) = self.selected.clone() {
                    self.start_edit(ctx, InlineEdit::Rename(rel));
                }
                return out;
            }
        }
        self.reveal = true;
        self.paint(ctx.tree());
        self.update_card(ctx.tree());
        out
    }

    /// Show `rel` selected (after creating or moving it): its folders
    /// open, the row highlighted on the next rebuild, its card read.
    pub fn reveal_row(&mut self, rel: &str) {
        let mut folder = parent_of(rel);
        while !folder.is_empty() {
            self.expanded.insert(folder.to_string());
            folder = parent_of(folder);
        }
        self.selected = Some(rel.to_string());
        self.reveal = true;
        self.want_info = true;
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

/// What opening `e` asks (Enter, a double click): a scene, a script or a
/// shader, a sprite sheet, a tile set.
pub fn open_command(e: &FileEntry) -> Option<EditorCommand> {
    use EditorCommand as C;
    let rel = e.rel.clone();
    Some(match e.kind {
        FileKind::Scene => C::OpenScene(rel),
        FileKind::Script | FileKind::Shader => C::OpenScriptFile(rel),
        FileKind::Sprites => C::OpenSpritesFile(rel),
        FileKind::TileSet => C::OpenTilesFile(rel),
        _ => return None,
    })
}

/// A row's dim detail: an image's size, a sound's length.
fn row_detail(files: &ProjectFiles, e: &FileEntry) -> Option<String> {
    let path = files.path(&e.rel);
    match e.kind {
        FileKind::Image => crate::files::png_size(&path).map(|(w, h)| format!("{w} × {h}")),
        FileKind::Sound => crate::files::sound_info(&path).map(|(s, _)| seconds_text(s)),
        _ => None,
    }
}

/// A `.wav` is somewhere under `dir`.
fn has_wav(dir: &Path) -> bool {
    let Ok(read) = std::fs::read_dir(dir) else {
        return false;
    };
    read.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            !e.file_name().to_string_lossy().starts_with('.') && has_wav(&p)
        } else {
            p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))
        }
    })
}

/// A progress bar's laid-out rect.
fn progress_rect(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    tree.get_as::<ProgressBar>(id).map(|b| b.rect())
}

// --- The editor's side ------------------------------------------------

impl EditorApp {
    /// The Project list's keys, while it has them (it was clicked and
    /// nothing takes typing): ↑ ↓ select, ← → fold, Enter opens, F2
    /// renames, ⌘D (Ctrl+D) duplicates, Backspace or Delete move to the
    /// Trash (asking first). `true` while the list has the keys (the
    /// scene's own keys for these wait).
    pub(super) fn project_keys(
        &mut self,
        input: &ember_input::Input,
        tree: &mut NodeTree,
        outline: NodeId,
        ui_root: NodeId,
        ctrl: bool,
    ) -> bool {
        // Not the whole tab cloned: it holds every file row.
        let Some((keys, editing, page, entry, files)) = node_mut::<super::Outline>(tree, outline)
            .map(|o| {
                let tab = &o.project;
                (
                    tab.keys,
                    tab.edit.is_some(),
                    tab.page,
                    tab.selected_entry().cloned(),
                    tab.files(),
                )
            })
        else {
            return false;
        };
        if !keys || editing || !tree.get(page).is_some_and(|n| n.visible()) {
            return false;
        }
        let pressed = |k| input.is_key_pressed(k);
        let mut held = Vec::new();
        let mut take = |k: Key| {
            let p = pressed(k);
            if p {
                held.push(k);
            }
            p
        };
        let request = if ctrl {
            None
        } else if take(Key::Up) {
            Some(ListKey::Up)
        } else if take(Key::Down) {
            Some(ListKey::Down)
        } else if take(Key::Left) {
            Some(ListKey::Left)
        } else if take(Key::Right) {
            Some(ListKey::Right)
        } else if take(Key::F2) {
            Some(ListKey::Rename)
        } else {
            None
        };
        use EditorCommand as C;
        let mut send = None;
        if ctrl {
            if take(Key::D)
                && let Some(e) = &entry
                && e.kind != FileKind::Folder
                && let Some(files) = &files
            {
                send = Some(C::File(FileOp::Duplicate {
                    from: e.rel.clone(),
                    to: files.copy_name(&e.rel),
                }));
            }
        } else if take(Key::Enter) {
            if let Some(e) = &entry {
                send = match e.kind {
                    FileKind::Folder => {
                        if let Some(o) = node_mut::<super::Outline>(tree, outline) {
                            o.project.key_request = Some(if e.expanded {
                                ListKey::Left
                            } else {
                                ListKey::Right
                            });
                        }
                        None
                    }
                    _ => open_command(e),
                };
            }
        } else if (take(Key::Backspace) || take(Key::Delete))
            && let Some(e) = &entry
        {
            send = Some(C::File(FileOp::AskDelete(e.rel.clone())));
        }
        if let Some(r) = request
            && let Some(o) = node_mut::<super::Outline>(tree, outline)
        {
            o.project.key_request = Some(r);
        }
        if let Some(c) = send {
            self.pending.push(super::Request::Command(c));
        }
        if !held.is_empty()
            && let Some(r) = node_mut::<UiRoot>(tree, ui_root)
        {
            r.hold_keys(&held);
        }
        true
    }

    /// The selected file's card: its size, an image's texture, a sound's
    /// length, a scene's node count, its import settings.
    pub(super) fn show_file(&mut self, rel: &str, files: &ProjectFiles, ctx: &mut NodeContext) {
        let path = files.path(rel);
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let kind = FileKind::of(&path);
        let image = if kind == Some(FileKind::Image) {
            match self
                .doc
                .resource_assets()
                .map(|a| a.texture(rel, ctx.render()))
            {
                Some(Ok(tex)) => {
                    let t = tex.get();
                    Some((t.id, Vec2::new(t.width as f32, t.height as f32)))
                }
                _ => None,
            }
        } else {
            None
        };
        let sound = if kind == Some(FileKind::Sound) {
            crate::files::sound_info(&path)
        } else {
            None
        };
        // A scene's nodes: one `class:` each (a cheap count of its text).
        let nodes = if kind == Some(FileKind::Scene) {
            std::fs::read_to_string(&path)
                .ok()
                .map(|t| t.matches("class:").count())
        } else {
            None
        };
        let setting = files
            .imports()
            .get(rel)
            .filter(|_| matches!(kind, Some(FileKind::Image | FileKind::Sound)));
        let info = FileInfo {
            rel: rel.to_string(),
            kind,
            bytes,
            image,
            setting,
            sound,
            nodes,
        };
        if let Some(p) = self.panels {
            super::with_panel::<super::Outline>(ctx, p.outline, |o, ctx| {
                o.project.show_info(ctx, info);
            });
        }
    }

    /// A click on a file: its card, and what can be done with it.
    pub(super) fn select_file(&mut self, rel: &str, files: &ProjectFiles, ctx: &mut NodeContext) {
        self.show_file(rel, files, ctx);
        self.status = match FileKind::of(&files.path(rel)) {
            Some(FileKind::Scene) => format!("{rel}: double-click, or Open, to edit it"),
            Some(FileKind::Image) => format!("{rel}: drag it onto the scene view to add a Sprite"),
            Some(FileKind::Sound) => format!("{rel}: Play in the card to hear it"),
            _ => rel.to_string(),
        };
    }

    /// Ask before moving `rel` to the Trash, naming who uses it.
    pub(super) fn ask_delete(&mut self, rel: &str, files: &ProjectFiles, ctx: &mut NodeContext) {
        let Some(panels) = self.panels else { return };
        let users = files.references(rel);
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let back = "You can take it back from the Trash.";
        let message = match users.as_slice() {
            [] => back.to_string(),
            [one] => format!("{one} uses it. {back}"),
            all => format!("{} files use it. {back}", all.len()),
        };
        let text = super::AlertText {
            title: format!("Move {name} to the Trash?"),
            message,
            danger: None,
            primary: "Move to Trash".into(),
        };
        let commands = super::alert::AlertCommands {
            primary: EditorCommand::File(FileOp::Delete(rel.to_string())),
            cancel: EditorCommand::CancelQuit,
            danger: None,
        };
        let tree = ctx.tree();
        if let Some(mut a) = node_mut::<super::UnsavedAlert>(tree, panels.alert).cloned() {
            a.ask(tree, &text, commands);
            a.alert.set_icon(tree, Icon::Delete, style::palette().error);
            if let Some(slot) = node_mut::<super::UnsavedAlert>(tree, panels.alert) {
                *slot = a;
            }
        }
        self.status = format!("Move {rel} to the Trash?");
    }

    /// Play a sound from the card (at its volume), or stop it.
    pub(super) fn play_sound(&mut self, rel: &str, files: &ProjectFiles, ctx: &mut NodeContext) {
        let played = self.doc.resource_assets().map(|assets| {
            assets
                .audio_clip(rel, ctx.audio())
                .map(|clip| clip.get().id)
        });
        self.status = match played {
            Some(Ok(clip)) => {
                let volume = match files.imports().get(rel) {
                    Some(ImportSetting::Sound { volume, .. }) => volume,
                    _ => 1.0,
                };
                self.stop_sound(ctx);
                let id = ctx.audio().play(clip, volume, 1.0);
                let now = ctx.tree().time();
                if let Some(p) = self.panels {
                    super::with_panel::<super::Outline>(ctx, p.outline, |o, ctx| {
                        o.project.playing = Some((rel.to_string(), Some(id), now));
                        o.project.show_playing(ctx.tree());
                    });
                }
                format!("Playing {rel}")
            }
            Some(Err(e)) => format!("Cannot play {rel}: {e}"),
            None => "No asset folder to play from".into(),
        };
    }

    /// Stop the sound the card played.
    pub(super) fn stop_sound(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        let mut id = None;
        super::with_panel::<super::Outline>(ctx, p.outline, |o, ctx| {
            id = o.project.playing.take().and_then(|(_, id, _)| id);
            o.project.show_playing(ctx.tree());
        });
        if let Some(id) = id {
            ctx.audio().stop(id);
        }
    }

    /// Play `rel`: the open scene at once (F6); another is opened first
    /// (asking to save the open one), then played.
    pub(super) fn play_file_scene(&mut self, rel: &str, ctx: &mut NodeContext) {
        if self.current_scene().as_deref() == Some(rel) {
            self.pending
                .push(super::Request::Command(EditorCommand::PlayCurrent));
            return;
        }
        let Some(p) = self.panels else { return };
        let dirty = self.doc.is_dirty();
        self.request_open(rel, ctx, p);
        if !dirty && self.current_scene().as_deref() == Some(rel) {
            self.pending
                .push(super::Request::Command(EditorCommand::PlayCurrent));
        }
    }

    /// Put a scene, an image or a sound under the root at window point
    /// `pos` (a drop from the Project tab, or a click after Place in
    /// scene): an instance (snapped to the cell over a map), a `Sprite`
    /// showing the image with its filter, an `AudioPlayer` (a
    /// `MusicPlayer` for a looping sound). `true` when the file is of a
    /// kind that drops.
    pub(super) fn drop_file(&mut self, rel: &str, kind: FileKind, pos: Vec2) -> bool {
        use ember_core::Variant;
        let root = self.doc.root();
        let (at, _) = self.placement_at(pos);
        // Its import settings (F3): an image's filter, a sound's volume
        // and whether it loops.
        let setting = self
            .files_root()
            .map(ProjectFiles::new)
            .and_then(|f| f.imports().get(rel));
        // Whole pixels: what a person would type.
        let canvas = super::preview_camera(self.viewport, &self.layout)
            .screen_to_world(pos)
            .round();
        let name = super::sprite_name(rel);
        let (result, what) = match (kind, setting) {
            (FileKind::Scene, _) => (self.doc.add_instance(root, rel, Some(at)), "Placed"),
            (FileKind::Image, _) => {
                let filter = match setting {
                    Some(ImportSetting::Image { filter }) => filter,
                    _ => Filter::Nearest,
                };
                let props = [
                    ("texture", Variant::String(rel.to_string())),
                    ("position", Variant::Vec2(canvas)),
                    ("filter", Variant::String(filter.name().to_string())),
                ];
                (
                    self.doc.add_node_with(root, "Sprite", &name, &props),
                    "Added",
                )
            }
            (FileKind::Sound, Some(ImportSetting::Sound { volume, looping })) => {
                // A looping sound is music: `MusicPlayer` loops it.
                let class = if looping {
                    "MusicPlayer"
                } else {
                    "AudioPlayer"
                };
                let props = [
                    ("stream", Variant::String(rel.to_string())),
                    ("volume", Variant::Float(f64::from(volume))),
                ];
                (self.doc.add_node_with(root, class, &name, &props), "Added")
            }
            _ => {
                self.status = format!("Drop a scene, an image or a sound: not {rel}");
                return false;
            }
        };
        match result {
            Ok(id) => {
                self.select(Some(id));
                self.report(&format!("{what} {rel} (Ctrl+Z to undo)"), Ok(()));
            }
            Err(e) => self.status = format!("Cannot drop {rel}: {e}"),
        }
        true
    }
}

/// The editor's dev aids for pictures of the tab (`EMBER_EDITOR_PROJECT`,
/// `EMBER_EDITOR_PROJECT_MENU`): show it with `rel` selected, its menu
/// open when `menu`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevProject {
    pub rel: String,
    pub menu: bool,
    /// Typed in the filter (`EMBER_EDITOR_PROJECT_FILTER`).
    pub filter: Option<String>,
    /// Frames waited for the rows to be laid out.
    pub frames: u32,
}

impl EditorApp {
    /// Do the dev aid's steps: select at once, open the menu once the
    /// rows are laid out.
    pub(super) fn dev_project_step(&mut self, ctx: &mut NodeContext) {
        let Some(mut dev) = self.dev_project.take() else {
            return;
        };
        let Some(p) = self.panels else { return };
        // Again each frame: the saved layout's tab may come back first.
        self.show_dock(ctx, super::DockTab::Project);
        if dev.frames == 0 {
            let filter = dev.filter.clone();
            super::with_panel::<super::Outline>(ctx, p.outline, |o, ctx| {
                o.project.reveal_row(&dev.rel);
                o.project.keys = true;
                if let Some(text) = &filter {
                    super::set_field(ctx.tree(), o.project.filter_field, text.as_str());
                    o.project.filter = text.clone();
                }
            });
            self.files_stale = true;
            if let Some(files) = self.files_root().map(ProjectFiles::new) {
                self.select_file(&dev.rel.clone(), &files, ctx);
            }
        }
        dev.frames += 1;
        if dev.menu && dev.frames == 4 {
            let rel = dev.rel.clone();
            super::with_panel::<super::Outline>(ctx, p.outline, |o, ctx| {
                if let Some(r) = o.project.row(&rel).and_then(|r| rect_of(ctx.tree(), r)) {
                    let at = Vec2::new(r.x + 60.0, r.y + r.h - 4.0);
                    o.project.open_menu(ctx, &rel, at);
                }
            });
            return;
        }
        if dev.frames < 4 {
            self.dev_project = Some(dev);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_ignores_case_and_keeps_byte_ranges() {
        assert_eq!(match_range("Double_Jump.wav", "jump"), Some((7, 11)));
        assert_eq!(match_range("jump.wav", "JUMP"), Some((0, 4)));
        assert_eq!(match_range("été.png", "TÉ"), Some((2, 5)));
        assert_eq!(match_range("coin.luau", "jump"), None);
        assert_eq!(match_range("coin.luau", ""), None);
    }

    #[test]
    fn a_name_is_cut_at_its_match_and_its_extension() {
        let pieces = |name, folder, hit| {
            name_pieces(name, folder, hit)
                .into_iter()
                .map(|(t, lit, ext)| {
                    format!(
                        "{t}{}{}",
                        if lit { "*" } else { "" },
                        if ext { "." } else { "" }
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(pieces("flame.png", false, None), ["flame", ".png."]);
        assert_eq!(
            pieces("jumper.luau", false, Some((0, 4))),
            ["jump*", "er", ".luau."]
        );
        assert_eq!(
            pieces("a.b", true, None),
            ["a.b"],
            "a folder has no extension"
        );
        assert_eq!(pieces(".hidden", false, None), [".hidden"]);
        assert_eq!(
            pieces("ab.png", false, Some((1, 4))),
            ["a", "b*", ".p*.", "ng."]
        );
    }

    #[test]
    fn a_length_reads_short() {
        assert_eq!(seconds_text(0.43), "0.4 s");
        assert_eq!(seconds_text(12.4), "12 s");
        assert_eq!(seconds_text(65.0), "1:05");
    }
}
