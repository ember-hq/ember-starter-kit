//! The window chrome around the docks: the one top bar, the Scene /
//! Game tabs over the preview, and the status bar. (The unsaved-changes
//! alert is the dialogs' own, D7.7.)
//!
//! The top bar (v0.4 D7.6) holds, left to right: the flame and "Ember",
//! the menus ([`super::menu::MenuBar`] builds its titles into the slot
//! left for them), the file actions (Open Save · Undo Redo · Add Node
//! Delete); **Play in the centre**, then the scene's name and the three
//! dock toggles on the right.
//!
//! The Play group is one control (v0.4): a rounded track the height of
//! the toolbar's buttons, holding Play and its ▾ as one split button in
//! the accent (a crease between them, square where they meet), then
//! Pause and Step as icon buttons, every part the same height. While a
//! game runs, Play turns into Stop in the same place and size, in the
//! `stop` red, Pause and Step wake up (Pause lit while held), and a
//! chip after the group says "● Playing · 60 fps" (the dot amber and
//! "Paused" while held). Play takes the accent, not a green of its own:
//! it is the editor's main action, and it then matches whatever accent
//! the user picked, in the dark and the light theme alike; its label
//! is whichever of the accent's two text colours reads best on it.
//!
//! ```text
//!  🔥 Ember  File Edit View Node Run Tools │ ⌂ 💾 │ ↶ ↷ │ ⊕ 🗑   [▶ Play ▾] ⏸ ⏭   main.escene │ ▯ ▭ ▯
//! ```
//!
//! The ▾ menu: Play in the editor (F5), Play in a window (⇧F5), Play
//! this scene (F6), and "Default for the Play button…" (⌘,), which opens
//! Editor Settings. The item that is the Play button's default
//! (`general.play_default`) carries the check mark.
//!
//! The toolbar's buttons show icons once the sheet is loaded
//! ([`Toolbar::set_icons`], v0.4 D7.2), their words kept as their names
//! and tooltips; without the sheet they show the words.

use super::docks::{DockLayout, DockSide};
use super::editor_settings::EditorPage;
use super::flame::{FlameMark, FlameMotion};
use super::style::{self, CONTROL_H, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, MENU_H, TOP_H, add, is_shown, node_mut,
    pin_panel, place, set_button, set_label, set_visible,
};
use crate::Document;
use crate::icons::{Icon, IconSheet};
use crate::prefs::PlayDefault;
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::Key;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The chrome's widget ids, and the signals it sends.
#[derive(Node, Clone, Debug)]
#[class_name = "EditorToolbar"]
pub struct Toolbar {
    pub name: String,
    /// The top bar.
    pub strip: NodeId,
    /// The flame at the left of the top bar (D7.6).
    pub flame: NodeId,
    /// Where the menu bar puts its titles, and its file chip.
    pub menus_slot: NodeId,
    pub file_slot: NodeId,
    /// Play's group in the centre: Play (or Stop), its ▾, Pause, Step.
    pub play_group: NodeId,
    /// Play, or Stop while playing (ADR-056).
    pub play: NodeId,
    /// Opens the Play menu.
    pub play_more: NodeId,
    /// The crease between Play and its ▾.
    pub play_crease: NodeId,
    /// Hold the running game, and one frame at a time while held.
    pub pause: NodeId,
    pub step: NodeId,
    /// "● Playing · 60 fps", a chip right of the group while a game
    /// runs: its dot and its words.
    pub pill: NodeId,
    pub pill_dot: NodeId,
    pub pill_text: NodeId,
    /// The Play menu, on the shared popup list (built after the
    /// panels, [`build_play_menu`](Self::build_play_menu)), and the
    /// command of each of its items (`None`: the separator).
    pub play_menu: Option<PopupList>,
    pub play_items: Vec<Option<EditorCommand>>,
    pub play_menu_open: bool,
    /// Where the Play button plays: the menu's check (set by the app
    /// each frame).
    pub play_default: PlayDefault,
    /// The UI root it opens under.
    pub ui_root: NodeId,
    /// The bar is too narrow for the pill's words: it shows the frames
    /// a second alone.
    pub pill_compact: bool,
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
    /// While playing, picks a running node with a click in the game
    /// (ADR-106).
    pub pick: NodeId,
    /// Canvas size and zoom, at the right of the tabs.
    pub view_info: NodeId,
    /// The status bar, its message (left) and summary (right).
    pub status_bar: NodeId,
    pub status: NodeId,
    pub summary: NodeId,
    /// The toolbar's dock toggles, left, bottom, right (D7.3): lit
    /// while their dock shows.
    pub dock_left: NodeId,
    pub dock_bottom: NodeId,
    pub dock_right: NodeId,
    /// The icon sheet, once loaded (D7.2).
    pub icons: Option<IconSheet>,
}

/// The Play button's tooltip, and the one it has while it reads Stop.
const PLAY_TIP: &str =
    "Play the game from its main scene (F5), where Editor Settings says. The ▾ chooses.";
const STOP_TIP: &str = "Stop the game and go back to the scene as it was (F5).";
/// The ▾'s, Pause's (and while held) and Step's tooltips.
const MORE_TIP: &str = "Where to play: in the editor (F5), in a window (⇧F5), this scene (F6)";
const PAUSE_TIP: &str = "Hold the game (F7)";
const RESUME_TIP: &str = "Go on (F7)";
const STEP_TIP: &str = "One frame, while the game is held (F8)";
/// The Play button's words, and while it reads Stop.
const PLAY_TEXT: &str = "Play";
const STOP_TEXT: &str = "Stop";
/// A toolbar icon's side, and its button's padding (a control's
/// height, [`CONTROL_H`] square).
const TOOL_ICON: f32 = 20.0;
const TOOL_PADDING: Vec2 = Vec2::splat(space::XS);
/// Play's icon, the ▾'s, and Pause's and Step's.
const PLAY_ICON: f32 = 14.0;
const MORE_ICON: f32 = 12.0;
const SMALL_ICON: f32 = 16.0;
/// The Play group's parts: Play (or Stop) and its ▾, the crease between
/// them, Pause and Step; every part [`GROUP_H`] high.
const PLAY_W: f32 = 78.0;
const MORE_W: f32 = 24.0;
const CREASE_W: f32 = 1.0;
const SMALL_W: f32 = CONTROL_H;
pub const GROUP_H: f32 = CONTROL_H - 2.0 * GROUP_PAD;
/// Space around the group's parts, inside its rounded track: the track
/// is the toolbar buttons' height ([`CONTROL_H`]).
const GROUP_PAD: f32 = space::XXS;
const GROUP_GAP: f32 = space::XXS;
/// The track's corners: its parts' (the theme's 6) plus the padding.
const GROUP_RADIUS: f32 = 8.0;
/// The group's width: Play, the crease and ▾ joined, then Pause and
/// Step.
pub const GROUP_W: f32 =
    PLAY_W + CREASE_W + MORE_W + 2.0 * SMALL_W + 3.0 * GROUP_GAP + 2.0 * GROUP_PAD;
/// The track's height.
pub const TRACK_H: f32 = GROUP_H + 2.0 * GROUP_PAD;
/// The Play menu's width.
const PLAY_MENU_W: f32 = 270.0;
/// The Play menu's items: words, key (`⇧F5` reads Shift+F5 off macOS,
/// `⌘,` the platform's command key), command (`None`: a separator).
type PlayItem = (&'static str, &'static str, fn() -> Option<EditorCommand>);
const PLAY_ITEMS: [PlayItem; 5] = [
    ("Play in the editor", "F5", || {
        Some(EditorCommand::PlayIn(PlayDefault::Editor))
    }),
    ("Play in a window", "⇧F5", || {
        Some(EditorCommand::PlayIn(PlayDefault::Window))
    }),
    ("Play this scene", "F6", || Some(EditorCommand::PlayCurrent)),
    ("", "", || None),
    ("Default for the Play button…", "⌘,", || {
        Some(EditorCommand::OpenEditorSettings {
            page: EditorPage::General,
        })
    }),
];
/// The flame in the top bar.
const FLAME_SIZE: f32 = 16.0;
/// Room for "● Playing · 60 fps", and for "● 60 fps".
const PILL_W: f32 = 150.0;
const PILL_SHORT_W: f32 = 76.0;

/// The crease between Play and its ▾ on a `fill`: the fill, darker.
fn crease(fill: Color) -> Color {
    style::mix(fill, Color::BLACK, 0.28)
}

fn tool_button(text: &str) -> Button {
    Button::new(text)
        .flat()
        .with_align(Alignment::Center)
        .with_min_size(Vec2::splat(CONTROL_H))
}

/// Where the Play group's left edge goes in a top bar `width` wide: the
/// middle, unless the left side's buttons reach past `left_end` or the
/// right side's start at `right_start`; then as near the middle as fits
/// between them, with `pill_w` (the playing pill, 0 when hidden) after
/// it. Never left of `left_end`.
pub fn group_x(width: f32, left_end: f32, right_start: f32, pill_w: f32) -> f32 {
    const GAP: f32 = space::MD;
    let ideal = (width - GROUP_W) / 2.0;
    let pill = if pill_w > 0.0 { pill_w + GAP } else { 0.0 };
    let min = left_end + GAP;
    let max = right_start - GAP - GROUP_W - pill;
    ideal.min(max).max(min)
}

impl Toolbar {
    /// The top bar, viewport tabs and status bar under `ui_root`. The
    /// menu titles go in [`menus_slot`](Self::menus_slot) after
    /// ([`super::menu::MenuBar::build`]); the dialog and the Play menu
    /// come later ([`build_play_menu`](Self::build_play_menu)) so they draw on
    /// top.
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, prefs: Option<std::path::PathBuf>) -> Self {
        let theme = style::theme();
        let p = style::palette();
        let strip = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(p.top_bar)
                .with_border(1.0, Some(p.line)),
        );
        let bar = add(
            tree,
            strip,
            HBox::new()
                .with_spacing(space::XS)
                // The flame's stroke lands near PANEL_PAD with the
                // brand's XXS: in line with the docks' content under it.
                .with_padding(space::xy(space::SM, (TOP_H - CONTROL_H) / 2.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let menus_slot = add(tree, bar, HBox::new().with_spacing(space::XXS));
        let brand = add(
            tree,
            menus_slot,
            HBox::new()
                .with_spacing(space::SM)
                .with_padding(Margins::new(space::XXS, 0.0, space::SM, 0.0)),
        );
        let flame = add(
            tree,
            brand,
            FlameMark::new(FLAME_SIZE)
                .with_prefs(prefs)
                .with_min_size(Vec2::new(FLAME_SIZE, MENU_H)),
        );
        add(
            tree,
            brand,
            Label::new("Ember")
                .with_font(FontRole::Strong)
                .with_size(14.0)
                .with_color(p.text_strong)
                .with_min_size(Vec2::new(0.0, MENU_H)),
        );
        style::separator(tree, bar, true);
        let cmd = style::command_key;
        let tip = |text: &str, tip: String| tool_button(text).with_tooltip(tip);
        let open = add(
            tree,
            bar,
            tip(
                "Open",
                format!("Open another scene of this game ({}).", cmd("O")),
            ),
        );
        let save = add(
            tree,
            bar,
            tip("Save", format!("Save the scene ({}).", cmd("S"))),
        );
        let undo = add(
            tree,
            bar,
            tip("Undo", format!("Take back the last change ({}).", cmd("Z"))),
        );
        let redo = add(
            tree,
            bar,
            tip(
                "Redo",
                format!("Make the change again ({}).", style::shift_command_key("Z")),
            ),
        );
        style::separator(tree, bar, true);
        let add_button = add(
            tree,
            bar,
            tip(
                "+ Add Node",
                format!("Add a node under the selected one ({}).", cmd("A")),
            ),
        );
        let delete = add(
            tree,
            bar,
            tip(
                "Delete",
                "Delete the selected node and its children (Del).".into(),
            ),
        );
        style::spacer(tree, bar);
        let file_slot = add(tree, bar, HBox::new().with_spacing(space::SM));
        style::separator(tree, bar, true);
        let toggle = |text: &str, tip: String| tool_button(text).with_tooltip(tip);
        let dock_left = add(
            tree,
            bar,
            toggle(
                "Left",
                format!("Show or hide the left dock ({}).", cmd("B")),
            ),
        );
        let dock_bottom = add(
            tree,
            bar,
            toggle(
                "Bottom",
                format!("Show or hide the bottom dock ({}).", cmd("J")),
            ),
        );
        let dock_right = add(
            tree,
            bar,
            toggle(
                "Right",
                format!(
                    "Show or hide the right dock ({}).",
                    style::alt_command_key("B")
                ),
            ),
        );

        // Play's group, over the bar's middle (placed each frame): a
        // track the toolbar buttons' height, every part inside it
        // GROUP_H high.
        let play_group = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(p.field)
                .with_border(1.0, Some(p.field_border))
                .with_corner_radius(GROUP_RADIUS)
                .with_padding(Margins::all(GROUP_PAD))
                .with_min_size(Vec2::new(GROUP_W, TRACK_H)),
        );
        let group = add(tree, play_group, HBox::new().with_spacing(GROUP_GAP));
        let joined = add(tree, group, HBox::new().with_spacing(0.0));
        let play = add(
            tree,
            joined,
            Button::new(PLAY_TEXT)
                .with_style(ButtonStyle::Accent)
                .with_joined(Joined::RIGHT)
                .with_font(FontRole::Strong)
                .with_padding(Vec2::new(space::MD, 0.0))
                .with_min_size(Vec2::new(PLAY_W, GROUP_H))
                .with_tooltip(PLAY_TIP),
        );
        let play_crease = add(
            tree,
            joined,
            Panel::new()
                .with_background(crease(p.accent))
                .with_border(0.0, None)
                .with_min_size(Vec2::new(CREASE_W, GROUP_H)),
        );
        let play_more = add(
            tree,
            joined,
            Button::new("▾")
                .with_style(ButtonStyle::Accent)
                .with_joined(Joined::LEFT)
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(MORE_W, GROUP_H))
                .with_tooltip(MORE_TIP),
        );
        let small = |text: &str, tip: &str| {
            Button::new(text)
                .flat()
                .with_align(Alignment::Center)
                .with_padding(Vec2::ZERO)
                .with_min_size(Vec2::new(SMALL_W, GROUP_H))
                .with_tooltip(tip)
                .disabled()
        };
        let pause = add(tree, group, small("Pause", PAUSE_TIP));
        let step = add(tree, group, small("Step", STEP_TIP));
        // The chip: a soft green pill, the group's height.
        let pill = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(ember_ui::with_alpha(p.playing_frame, 0.14))
                .with_border(1.0, Some(ember_ui::with_alpha(p.playing_frame, 0.40)))
                .with_corner_radius(TRACK_H / 2.0)
                .with_padding(Margins::new(space::MD, 0.0, space::MD, 0.0))
                .with_min_size(Vec2::new(0.0, TRACK_H))
                .hidden(),
        );
        let pill_row = add(
            tree,
            pill,
            HBox::new()
                .with_spacing(space::SM)
                .with_min_size(Vec2::new(0.0, TRACK_H)),
        );
        let pill_dot = add(
            tree,
            pill_row,
            Label::new("●")
                .with_size(9.0)
                .with_color(p.playing_frame)
                .with_min_size(Vec2::new(0.0, TRACK_H)),
        );
        let pill_text = add(
            tree,
            pill_row,
            Label::new("Playing")
                .with_size(12.0)
                .with_color(p.playing_text)
                .with_min_size(Vec2::new(0.0, TRACK_H)),
        );

        let tabs = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(p.chrome)
                .with_border(0.0, None),
        );
        let row = add(
            tree,
            tabs,
            HBox::new()
                .with_padding(Margins::new(space::STRIP_PAD, 0.0, space::PANEL_PAD, 0.0))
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
        let pick = add(
            tree,
            row,
            Button::new("Pick")
                .flat()
                .with_align(Alignment::Center)
                .with_tooltip("Click a node in the game to inspect it. Cmd or Ctrl+click picks too")
                .with_min_size(Vec2::new(56.0, 0.0)),
        );
        if let Some(b) = node_mut::<Button>(tree, pick) {
            b.base_mut().visible = false;
        }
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
                .with_background(p.status_bar)
                .with_border(1.0, Some(p.line)),
        );
        let line = add(
            tree,
            status_bar,
            HBox::new()
                .with_spacing(space::MD)
                .with_padding(space::xy(space::PANEL_PAD, 0.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        let small_text = theme.font_size_small + 1.0;
        let status = add(tree, line, Label::new("").with_size(small_text).expanding());
        let summary = add(
            tree,
            line,
            Label::new("")
                .with_size(small_text)
                .with_color(p.text_muted),
        );
        Self {
            name: "Toolbar".into(),
            strip,
            flame,
            menus_slot,
            file_slot,
            play_group,
            play,
            play_more,
            play_crease,
            pause,
            step,
            pill,
            pill_dot,
            pill_text,
            play_menu: None,
            play_items: Vec::new(),
            play_menu_open: false,
            play_default: PlayDefault::default(),
            ui_root,
            pill_compact: false,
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
            pick,
            view_info,
            status_bar,
            status,
            summary,
            dock_left,
            dock_bottom,
            dock_right,
            icons: None,
        }
    }

    /// Show icons from `sheet`: the tools as icons alone (their words
    /// stay their names), Play with its icon before the word.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        for (id, icon, size, padding) in [
            (self.open, Icon::Open, TOOL_ICON, TOOL_PADDING),
            (self.save, Icon::Save, TOOL_ICON, TOOL_PADDING),
            (self.undo, Icon::Undo, TOOL_ICON, TOOL_PADDING),
            (self.redo, Icon::Redo, TOOL_ICON, TOOL_PADDING),
            (self.add, Icon::AddNode, TOOL_ICON, TOOL_PADDING),
            (self.delete, Icon::Delete, TOOL_ICON, TOOL_PADDING),
            (self.dock_left, Icon::DockLeft, TOOL_ICON, TOOL_PADDING),
            (self.dock_bottom, Icon::DockBottom, TOOL_ICON, TOOL_PADDING),
            (self.dock_right, Icon::DockRight, TOOL_ICON, TOOL_PADDING),
            (self.pause, Icon::Pause, SMALL_ICON, Vec2::ZERO),
            (self.step, Icon::Step, SMALL_ICON, Vec2::ZERO),
            (self.play_more, Icon::ChevronDown, MORE_ICON, Vec2::ZERO),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_icon(Some(ButtonIcon {
                    size,
                    only: true,
                    ..ButtonIcon::new(sheet.image(icon))
                }));
                b.padding = Some(padding);
            }
        }
        self.set_play_icon(tree, false);
    }

    /// Play's icon, or Stop's while playing.
    fn set_play_icon(&self, tree: &mut NodeTree, playing: bool) {
        let Some(sheet) = self.icons else { return };
        let icon = if playing { Icon::Stop } else { Icon::Play };
        if let Some(b) = node_mut::<Button>(tree, self.play) {
            let image = sheet.image(icon);
            if b.icon.map(|i| i.image) != Some(image) {
                b.set_icon(Some(ButtonIcon {
                    size: PLAY_ICON,
                    ..ButtonIcon::new(image)
                }));
            }
        }
    }

    /// Pause's icon: Play while held (a click goes on).
    fn set_pause_icon(&self, tree: &mut NodeTree, held: bool) {
        let Some(sheet) = self.icons else { return };
        let icon = if held { Icon::Play } else { Icon::Pause };
        if let Some(b) = node_mut::<Button>(tree, self.pause)
            && let Some(i) = &mut b.icon
        {
            i.image = sheet.image(icon);
        }
    }

    /// The Play menu, hidden; built after the panels so it draws over
    /// them.
    pub fn build_play_menu(&mut self, tree: &mut NodeTree, ui_root: NodeId) {
        self.ui_root = ui_root;
        let mut menu = PopupList::build_with(tree, ui_root, style::popup());
        menu.max_rows = usize::MAX;
        self.play_menu = Some(menu);
        self.play_items = PLAY_ITEMS.iter().map(|(_, _, c)| c()).collect();
    }

    /// The Play menu's items: the Play button's default checked, the
    /// settings item dimmed.
    pub fn play_menu_items(&self) -> Vec<PopupItem> {
        let p = style::palette();
        PLAY_ITEMS
            .iter()
            .map(|&(text, hint, command)| {
                let Some(command) = command() else {
                    return PopupItem::separator();
                };
                let hint = match hint {
                    "⇧F5" if !cfg!(target_os = "macos") => "Shift+F5".to_string(),
                    "⌘," => style::command_key(","),
                    h => h.to_string(),
                };
                let item = PopupItem::new(text)
                    .with_hint(hint)
                    .with_checked(command == EditorCommand::PlayIn(self.play_default));
                if matches!(command, EditorCommand::OpenEditorSettings { .. }) {
                    item.with_color(p.text_secondary)
                } else {
                    item
                }
            })
            .collect()
    }

    /// Pin the strips to `layout`.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.strip, layout.top_bar(), layout.window);
        pin_panel(tree, self.tabs, layout.viewport_tabs(), layout.window);
        pin_panel(tree, self.status_bar, layout.status(), layout.window);
        // Play's group: each frame, after the bar's layout (`process`).
    }

    /// Put Play's group in the middle of the bar (or as near as fits),
    /// the pill after it and the open Play menu under it; the pill is short
    /// when its words would not fit.
    fn place_group(&mut self, tree: &mut NodeTree, width: f32) {
        let right = |id| rect_of(tree, id).map(|r| r.x + r.w);
        let left_end = right(self.delete).unwrap_or(0.0);
        let right_start = tree
            .children(self.file_slot)
            .iter()
            .filter(|&&c| is_shown(tree, c))
            .find_map(|&c| rect_of(tree, c).map(|r| r.x))
            .or_else(|| rect_of(tree, self.dock_left).map(|r| r.x - space::SM))
            .unwrap_or(width);
        let shown = is_shown(tree, self.pill);
        let room = right_start - (left_end + 3.0 * space::MD + GROUP_W);
        self.pill_compact = room < PILL_W;
        let pill_w = match (shown, self.pill_compact) {
            (false, _) => 0.0,
            (true, false) => PILL_W,
            (true, true) => PILL_SHORT_W,
        };
        let x = group_x(width, left_end, right_start, pill_w).round();
        let y = ((TOP_H - TRACK_H) / 2.0).round();
        place::<Panel>(
            tree,
            self.play_group,
            Vec2::new(x, y),
            Vec2::new(GROUP_W, TRACK_H),
        );
        place::<Panel>(
            tree,
            self.pill,
            Vec2::new(x + GROUP_W + space::SM, y),
            Vec2::new(0.0, TRACK_H),
        );
        // The open Play menu stays under the group as it moves.
        if let Some(menu) = self.play_menu.as_ref().filter(|_| self.play_menu_open)
            && let Some(p) = node_mut::<Panel>(tree, menu.panel)
        {
            let at = Vec2::new(x, TOP_H - space::XS);
            if p.base().offset != at {
                p.base_mut().offset = at;
            }
        }
    }

    /// Open or close the Play menu, under Play's group.
    pub fn set_play_menu(&mut self, ctx: &mut NodeContext, open: bool) {
        let Some(mut menu) = self.play_menu.take() else {
            return;
        };
        menu.close(ctx.tree());
        self.play_menu_open = false;
        let x = rect_of(ctx.tree(), self.play_group).map_or(0.0, |r| r.x);
        if open {
            let at = PopupPlace::At(Vec2::new(x, TOP_H - space::XS));
            let how = PopupOpen {
                checks: true,
                ..PopupOpen::menu(at, Some(self.play_more))
            }
            .with_min_width(PLAY_MENU_W);
            menu.open_in(ctx, self.ui_root, &self.play_menu_items(), how);
            self.play_menu_open = true;
        }
        self.play_menu = Some(menu);
    }

    /// The Play menu's rect while open (the preview must not take
    /// clicks there).
    pub fn play_menu_rect(&self, tree: &NodeTree) -> Option<Rect> {
        self.play_menu.as_ref()?.rect(tree)
    }

    /// The command the Play menu's row `button` runs.
    pub fn play_pick(&self, button: NodeId) -> Option<EditorCommand> {
        let i = self.play_menu.as_ref()?.picked(button)?;
        self.play_items.get(i).cloned().flatten()
    }

    /// The command a click on `button` asks for, if it is one of ours.
    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(c) = self.play_pick(button) {
            return Some(c);
        }
        [
            (self.play, C::TogglePlay),
            (self.pause, C::PauseGame),
            (self.step, C::StepGame),
            (self.open, C::ShowScenes),
            (self.save, C::Save),
            (self.undo, C::Undo),
            (self.redo, C::Redo),
            (self.delete, C::Delete),
            (self.add, C::OpenAddNode),
            (self.scene_tab, C::ViewScene),
            (self.game_tab, C::ViewGame),
            (self.script_tab, C::ViewScript),
            (self.sprite_tab, C::ViewSprites),
            (self.tile_tab, C::ViewTiles),
            (self.pick, C::TogglePick),
            (self.dock_left, C::ToggleDock(DockSide::Left)),
            (self.dock_bottom, C::ToggleDock(DockSide::Bottom)),
            (self.dock_right, C::ToggleDock(DockSide::Right)),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }

    /// Buttons enabled for the document and play state; Play reads Stop
    /// while a game runs (in the editor or a window); the Scene / Game
    /// tab follows; the status bar shows `status` and `summary`.
    pub fn sync(&self, tree: &mut NodeTree, doc: &Document, text: &ChromeText) {
        set_label(tree, self.status, text.status.as_str());
        set_label(tree, self.summary, text.summary.as_str());
        set_label(tree, self.view_info, text.view_info.as_str());
        let running = text.run.running();
        let in_editor = matches!(text.run, RunState::InEditor { .. });
        set_button(tree, self.play, if running { STOP_TEXT } else { PLAY_TEXT });
        self.set_play_icon(tree, running);
        let p = style::palette();
        // Play in the accent, Stop in the red; the ▾ the same, a crease
        // between.
        let fill = if running { p.stop } else { p.accent };
        for id in [self.play, self.play_more] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                let tint = running.then_some(p.stop);
                if b.tint != tint {
                    b.tint = tint;
                }
                if id == self.play {
                    let tip = if running { STOP_TIP } else { PLAY_TIP };
                    if b.base().tooltip != tip {
                        b.base_mut().tooltip = tip.to_string();
                    }
                }
            }
        }
        if let Some(c) = node_mut::<Panel>(tree, self.play_crease) {
            c.background = Some(crease(fill));
        }
        let paused = matches!(text.run, RunState::InEditor { paused: true, .. });
        self.set_pause_icon(tree, paused);
        if let Some(b) = node_mut::<Button>(tree, self.pause) {
            if b.is_disabled() == in_editor {
                b.set_disabled(!in_editor);
            }
            b.set_selected(paused);
            let tip = if paused { RESUME_TIP } else { PAUSE_TIP };
            if b.base().tooltip != tip {
                b.base_mut().tooltip = tip.to_string();
            }
        }
        if let Some(b) = node_mut::<Button>(tree, self.step)
            && b.is_disabled() == paused
        {
            b.set_disabled(!paused);
        }
        // The pill: "Playing · 60 fps", "Paused", "Playing in a window";
        // its dot green, amber while held.
        set_visible(tree, self.pill, running);
        if let Some(l) = node_mut::<Label>(tree, self.pill_dot) {
            l.color = Some(if paused { p.warning } else { p.playing_frame });
        }
        let words = match text.run {
            RunState::Editing => String::new(),
            RunState::InEditor { paused: true, .. } => "Paused".to_string(),
            RunState::InEditor { fps, .. } if self.pill_compact => format!("{fps:.0} fps"),
            RunState::InEditor { fps, .. } => format!("Playing · {fps:.0} fps"),
            RunState::Window if self.pill_compact => "Window".to_string(),
            RunState::Window => "Playing in a window".to_string(),
        };
        set_label(tree, self.pill_text, words);
        // The flame flickers while a game plays and breathes otherwise.
        if let Some(f) = node_mut::<FlameMark>(tree, self.flame) {
            f.motion = if running && !paused {
                FlameMotion::Flicker
            } else {
                FlameMotion::Breath
            };
        }
        let (script, sprites, tiles) = (text.script_view, text.sprite_view, text.tile_view);
        let game = in_editor && text.game_front;
        for (tab, on) in [
            (self.scene_tab, !game && !script && !sprites && !tiles),
            // While playing, the Script tab may be shown over the game (U2).
            (self.game_tab, game && !script),
            (self.script_tab, script),
            (self.sprite_tab, sprites && !game),
            (self.tile_tab, tiles && !game),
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
        if let Some(b) = node_mut::<Button>(tree, self.pick) {
            b.base_mut().visible = game && !script;
            b.set_selected(text.picking);
        }
        let edit = !game;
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
        // The icon alone hides the dot: unsaved changes colour it.
        if let Some(b) = node_mut::<Button>(tree, self.save)
            && let Some(icon) = &mut b.icon
        {
            icon.tint = (doc.is_dirty() && edit).then_some(p.accent);
        }
    }

    /// Light each dock toggle whose dock shows (its icon in the
    /// accent).
    pub fn sync_docks(&self, tree: &mut NodeTree, d: &DockLayout) {
        for (id, on) in [
            (self.dock_left, d.left_shown),
            (self.dock_bottom, d.bottom_shown),
            (self.dock_right, d.right_shown),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                // Lit: the icon in the accent, dim when hidden; without
                // the sheet the word is selected instead.
                let tint = Some(if on {
                    style::palette().accent
                } else {
                    style::palette().text_muted
                });
                match &mut b.icon {
                    Some(icon) => icon.tint = tint,
                    None if b.selected != on => b.set_selected(on),
                    None => {}
                }
            }
        }
    }

    /// The status bar's rect, for tests and tools.
    pub fn status_rect(&self, tree: &NodeTree) -> Option<Rect> {
        rect_of(tree, self.status_bar)
    }
}

/// The laid-out rect of a `Button`, `Panel`, `HBox` or `Label`.
fn rect_of(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    let node = tree.get(id)?.as_any();
    node.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| node.downcast_ref::<Panel>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<HBox>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<Label>().map(|p| p.rect()))
}

/// What runs: nothing, a game in the editor (held or not, its frames a
/// second), or a game in its own window.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum RunState {
    #[default]
    Editing,
    InEditor {
        paused: bool,
        fps: f32,
    },
    Window,
}

impl RunState {
    /// A game runs, here or in a window.
    pub fn running(&self) -> bool {
        !matches!(self, Self::Editing)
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
    /// Pick mode is on while playing (ADR-106).
    pub picking: bool,
    /// What runs (D7.6).
    pub run: RunState,
    /// The running game is in front (the Game tab), not the scene.
    pub game_front: bool,
    /// Where the Play button plays (`general.play_default`).
    pub play_default: PlayDefault,
}

impl ember_scene::Node for Toolbar {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut t) = node_mut::<Toolbar>(ctx.tree(), me).cloned() else {
                return;
            };
            let store = |ctx: &mut NodeContext, t: &Toolbar| {
                if let Some(slot) = node_mut::<Toolbar>(ctx.tree(), me) {
                    slot.play_menu = t.play_menu.clone();
                    slot.play_menu_open = t.play_menu_open;
                }
            };
            if ev.button == t.play_more {
                t.set_play_menu(ctx, !t.play_menu_open);
                store(ctx, &t);
                return;
            }
            let command = t.on_click(ev.button);
            if t.play_pick(ev.button).is_some() {
                t.set_play_menu(ctx, false);
                store(ctx, &t);
            }
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        // After the UI's layout (this node comes after the UI root): Play
        // goes where the bar's sides leave room, laid out again at the
        // end of this frame.
        let tree = ctx.tree();
        if let Some(width) = rect_of(tree, self.strip).map(|r| r.w).filter(|&w| w > 0.0) {
            self.place_group(tree, width);
        }
        if !self.play_menu_open {
            return;
        }
        let input = ctx.input().clone();
        let pos = input.mouse_pos;
        let Some(menu) = self.play_menu.as_mut() else {
            return;
        };
        // The row under a moving pointer lights.
        let _ = menu.frame(ctx.tree(), pos);
        // A press outside the menu and its ▾, or Escape, closes it.
        let outside = menu.press_outside(ctx.tree(), pos);
        if ((input.mouse_left_pressed || input.mouse_right_pressed) && outside)
            || input.is_key_pressed(Key::Escape)
        {
            self.set_play_menu(ctx, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_sits_in_the_middle_unless_the_sides_reach_it() {
        // A wide bar: the middle.
        let x = group_x(1440.0, 500.0, 1200.0, 0.0);
        assert_eq!(x, (1440.0 - GROUP_W) / 2.0);
        // The left side reaches past the middle: just after it.
        assert_eq!(group_x(1100.0, 540.0, 900.0, 0.0), 552.0);
        // The pill needs room before the right side: the group moves left.
        let x = group_x(1100.0, 300.0, 800.0, 120.0);
        assert!(x + GROUP_W + 12.0 + 120.0 <= 800.0 - 12.0 + 0.01, "{x}");
        // No room at all: it keeps clear of the left side.
        assert_eq!(group_x(400.0, 380.0, 390.0, 0.0), 392.0);
    }
}
