//! The menu bar: File, Edit, View, Node, Run, Tools, Help, each opening a dropdown
//! of commands with their shortcuts. Its titles sit in the one top bar,
//! after the flame, in the slot the toolbar leaves for them (v0.4 D7.6).
//!
//! A click on a title opens its dropdown (a second click closes it);
//! while one is open, hovering another title switches to it. A click on
//! an item sends its [`EditorCommand`] and closes the menu; a click
//! anywhere else, or Escape, closes it without acting. While open, a
//! transparent scrim under the dropdown blocks the pointer
//! (`ControlBase::blocks_pointer`), so that click doesn't also reach a
//! panel or the preview.

use super::docks::DockSide;
use super::gizmo::Mode;
use super::start::StartMode;
use super::style::{self, CONTROL_H, ROW_H, space};
use super::zoom::{ViewCommand, shift_key};
use super::{
    CommandRequested, EditorCommand, EditorLayout, MENU_H, TOP_H, Tool, add, is_shown, node_mut,
    pin_panel, place, set_button, set_label, set_visible,
};
use crate::Shift;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

const DROPDOWN_W: f32 = 230.0;

/// One entry of a dropdown.
enum Entry {
    Item(&'static str, String, EditorCommand),
    Separator,
}

fn menus() -> Vec<(&'static str, Vec<Entry>)> {
    use EditorCommand as C;
    use Entry::{Item, Separator};
    let key = |k: &str| k.to_string();
    vec![
        (
            "File",
            vec![
                Item(
                    "New Game…",
                    style::shift_command_key("N"),
                    C::Leave(StartMode::NewGame),
                ),
                Item(
                    "Open Game…",
                    style::shift_command_key("O"),
                    C::Leave(StartMode::OpenGame),
                ),
                Separator,
                Item("Open Scene…", style::command_key("O"), C::ShowScenes),
                Item("Save", style::command_key("S"), C::Save),
                Separator,
                Item("Project Settings…", key(""), C::OpenSettings),
                Item(
                    "Export for Desktop",
                    key(""),
                    C::Export(crate::export::Target::Desktop),
                ),
                Item(
                    "Export for Web",
                    key(""),
                    C::Export(crate::export::Target::Web),
                ),
                Separator,
                Item("Close Game", key(""), C::Leave(StartMode::Home)),
                Item("Quit", style::command_key("Q"), C::Quit),
            ],
        ),
        (
            "Edit",
            vec![
                Item("Undo", style::command_key("Z"), C::Undo),
                Item("Redo", style::shift_command_key("Z"), C::Redo),
                Separator,
                Item("Copy", style::command_key("C"), C::Copy),
                Item("Paste", style::command_key("V"), C::Paste),
                Item("Duplicate", style::command_key("D"), C::Duplicate),
                Separator,
                Item("Rename…", key("F2"), C::FocusRename),
                Item("Delete", key("Del"), C::Delete),
                Separator,
                Item(
                    "Settings…",
                    style::command_key(","),
                    C::OpenEditorSettings {
                        page: super::EditorPage::General,
                    },
                ),
            ],
        ),
        (
            "View",
            vec![
                Item(
                    "Zoom In",
                    style::command_key("="),
                    C::View(ViewCommand::ZoomIn),
                ),
                Item(
                    "Zoom Out",
                    style::command_key("-"),
                    C::View(ViewCommand::ZoomOut),
                ),
                Item(
                    "Fit Screen",
                    style::command_key("0"),
                    C::View(ViewCommand::Fit),
                ),
                Item(
                    "Actual Size",
                    shift_key("1"),
                    C::View(ViewCommand::ActualSize),
                ),
                Separator,
                Item(
                    "Frame Selection",
                    key("F"),
                    C::View(ViewCommand::FrameSelection),
                ),
                Item(
                    "Frame Whole Scene",
                    key(""),
                    C::View(ViewCommand::FrameScene),
                ),
                Separator,
                Item(
                    "Left Dock",
                    style::command_key("B"),
                    C::ToggleDock(DockSide::Left),
                ),
                Item(
                    "Right Dock",
                    style::alt_command_key("B"),
                    C::ToggleDock(DockSide::Right),
                ),
                Item(
                    "Bottom Dock",
                    style::command_key("J"),
                    C::ToggleDock(DockSide::Bottom),
                ),
                Item("Scene Only", style::shift_command_key("F"), C::SceneOnly),
                Item("Reset Layout", key(""), C::ResetLayout),
            ],
        ),
        (
            "Node",
            vec![
                Item("Add Node…", style::command_key("A"), C::OpenAddNode),
                Separator,
                Item("Move Up", style::alt_key("↑"), C::Shift(Shift::Up)),
                Item("Move Down", style::alt_key("↓"), C::Shift(Shift::Down)),
                Item("Move Into Node Above", key("Tab"), C::Shift(Shift::In)),
                Item("Move Out of Parent", shift_key("Tab"), C::Shift(Shift::Out)),
            ],
        ),
        (
            "Run",
            vec![
                Item("Play", key("F5"), C::TogglePlay),
                Item(
                    "Play in a Window",
                    shift_key("F5"),
                    C::PlayIn(crate::prefs::PlayDefault::Window),
                ),
                Item("Play This Scene", key("F6"), C::PlayCurrent),
                Item("Restart", style::command_key("R"), C::RestartGame),
                Item("Pause", key("F7"), C::PauseGame),
                Item("Step One Frame", key("F8"), C::StepGame),
                Separator,
                Item("Output", key(""), C::ToggleOutput),
                Item("Shell", key(""), C::ToggleShell),
                Item("Console", key(""), C::ToggleConsole),
                Item("Profiler", key(""), C::ToggleProfiler),
                Separator,
                Item("Editor Bridge (MCP)", key(""), C::ToggleBridge),
            ],
        ),
        (
            "Tools",
            vec![
                Item("Move", key("W"), C::Mode(Mode::Move)),
                Item("Rotate", key("E"), C::Mode(Mode::Rotate)),
                Item("Scale", key("R"), C::Mode(Mode::Scale)),
                Item("Show Grid", key("G"), C::ToggleGrid),
                Separator,
                Item("Select", key("Esc"), C::Tool(Tool::Select)),
                Item("Paint", key("B"), C::Tool(Tool::Paint)),
                Item("Erase", key("E"), C::Tool(Tool::Erase)),
                Item("Pick", key("I"), C::Tool(Tool::Pick)),
            ],
        ),
        (
            "Help",
            crate::demo::BUILT_IN
                .iter()
                .enumerate()
                .map(|(i, d)| Item(d.title, key(""), C::PlayDemo(i)))
                .collect(),
        ),
    ]
}

/// One menu: its title button, dropdown panel and items.
#[derive(Clone, Debug)]
pub struct Menu {
    pub title: &'static str,
    pub button: NodeId,
    pub panel: NodeId,
    /// `(button, command)` per item.
    pub items: Vec<(NodeId, EditorCommand)>,
}

/// What the items' enabled state and labels depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuState {
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_selection: bool,
    /// A game plays in the editor with its picture in front: editing is
    /// off (D7.6: on the Scene tab it is on while the game holds).
    pub playing: bool,
    /// A game runs, in the editor or a window; and in the editor, held.
    pub running: bool,
    pub paused: bool,
    /// A `TileMap` is selected: the brush tools apply.
    pub map_selected: bool,
    /// What dragging the selection does, and the grid shown (E3).
    pub mode: Mode,
    pub grid: bool,
    pub tool: Tool,
    /// The edit view is fitted to the game's screen (D7.4).
    pub fitted: bool,
    /// Left, right and bottom docks shown, and the scene alone (D7.3).
    pub docks: [bool; 3],
    pub scene_only: bool,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorMenuBar"]
pub struct MenuBar {
    pub name: String,
    /// The top bar's slot the titles are in (the toolbar's).
    pub strip: NodeId,
    /// The file name and dirty mark at the right of the strip.
    pub file: NodeId,
    /// The bridge's chip (D6), shown while it is on: a click turns it
    /// off.
    pub bridge: NodeId,
    pub menus: Vec<Menu>,
    /// Under an open dropdown: catches clicks outside it.
    pub scrim: NodeId,
    /// The menu whose dropdown is open.
    pub open: Option<usize>,
}

impl MenuBar {
    /// The titles in the top bar's `slot`, the bridge's chip and the
    /// file name in its `file_slot` (the toolbar's, D7.6). Dropdowns come
    /// later ([`build_dropdowns`](Self::build_dropdowns)) so they draw on
    /// top.
    pub fn build(tree: &mut NodeTree, slot: NodeId, file_slot: NodeId) -> Self {
        let theme = style::theme();
        let (strip, row) = (slot, slot);
        let menus = menus()
            .into_iter()
            .map(|(title, _)| Menu {
                title,
                button: add(
                    tree,
                    row,
                    Button::new(title)
                        .flat()
                        .with_align(Alignment::Center)
                        .with_min_size(Vec2::new(0.0, MENU_H)),
                ),
                panel: strip,
                items: Vec::new(),
            })
            .collect();
        let bridge = add(
            tree,
            file_slot,
            Button::new("")
                .with_style(ButtonStyle::Accent)
                .with_tint(style::palette().accent)
                .with_align(Alignment::Center)
                .with_min_size(Vec2::new(0.0, MENU_H - space::XS)),
        );
        set_visible(tree, bridge, false);
        let chip = add(
            tree,
            file_slot,
            Panel::new()
                .with_background(style::palette().field)
                .with_border(1.0, Some(style::palette().field_border))
                .with_corner_radius(7.0)
                .with_padding(space::xy(space::MD, 0.0)),
        );
        let file = add(
            tree,
            chip,
            Label::new("")
                .with_size(theme.font_size_small + 1.5)
                .with_color(style::palette().text_secondary)
                .with_min_size(Vec2::new(0.0, CONTROL_H)),
        );
        Self {
            name: "MenuBar".into(),
            strip,
            file,
            bridge,
            menus,
            scrim: strip,
            open: None,
        }
    }

    /// The scrim and one hidden dropdown per menu, last under `ui_root`.
    pub fn build_dropdowns(&mut self, tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) {
        self.scrim = add(tree, ui_root, Panel::transparent().blocking().hidden());
        for (menu, (_, entries)) in self.menus.iter_mut().zip(menus()) {
            menu.panel = add(
                tree,
                ui_root,
                style::popup()
                    .with_padding(Margins::all(space::XS))
                    .with_min_size(Vec2::new(DROPDOWN_W, 0.0))
                    .blocking()
                    .hidden(),
            );
            // The list fills the dropdown, so its rows, hints and
            // separators reach the right edge.
            let list = add(
                tree,
                menu.panel,
                VBox::new()
                    .with_spacing(0.0)
                    .with_anchors(Anchors::FULL_RECT),
            );
            for entry in entries {
                match entry {
                    Entry::Item(text, hint, command) => {
                        let b = add(
                            tree,
                            list,
                            Button::new(text)
                                .flat()
                                .with_hint(hint)
                                .with_min_size(Vec2::new(0.0, ROW_H)),
                        );
                        menu.items.push((b, command));
                    }
                    Entry::Separator => {
                        let gap = add(
                            tree,
                            list,
                            VBox::new().with_padding(space::xy(space::SM, space::XS)),
                        );
                        style::separator(tree, gap, false);
                    }
                }
            }
        }
        self.place(tree, layout);
    }

    /// Fit the scrim to `layout` (the toolbar places the titles).
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        let below = Rect::new(
            0.0,
            TOP_H,
            layout.window.x,
            (layout.window.y - TOP_H).max(0.0),
        );
        if self.scrim != self.strip {
            pin_panel(tree, self.scrim, below, layout.window);
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The open dropdown's rect, if any (the preview must not take
    /// clicks there).
    pub fn open_rect(&self, tree: &NodeTree) -> Option<Rect> {
        let menu = self.menus.get(self.open?)?;
        is_shown(tree, menu.panel).then(|| control_rect(tree, menu.panel))?
    }

    /// Open menu `index` under its title (`None` closes).
    pub fn set_open(&mut self, tree: &mut NodeTree, index: Option<usize>) {
        self.open = index.filter(|&i| i < self.menus.len());
        for (i, menu) in self.menus.iter().enumerate() {
            let on = self.open == Some(i);
            if on {
                let title = control_rect(tree, menu.button).unwrap_or_default();
                place::<Panel>(
                    tree,
                    menu.panel,
                    Vec2::new(title.x, TOP_H - space::XS),
                    Vec2::new(DROPDOWN_W, 0.0),
                );
            }
            set_visible(tree, menu.panel, on);
            if let Some(b) = node_mut::<Button>(tree, menu.button) {
                b.set_selected(on);
            }
        }
        set_visible(tree, self.scrim, self.open.is_some());
    }

    /// What a click on `button` does: open / close a menu (`None`
    /// returned) or run an item's command (the menu closes).
    pub fn on_click(&mut self, tree: &mut NodeTree, button: NodeId) -> Option<EditorCommand> {
        if button == self.bridge {
            self.set_open(tree, None);
            return Some(EditorCommand::ToggleBridge);
        }
        if let Some(i) = self.menus.iter().position(|m| m.button == button) {
            let next = if self.open == Some(i) { None } else { Some(i) };
            self.set_open(tree, next);
            return None;
        }
        let command = self
            .menus
            .iter()
            .flat_map(|m| &m.items)
            .find(|(b, _)| *b == button)
            .map(|(_, c)| c.clone())?;
        self.set_open(tree, None);
        Some(command)
    }

    /// Items enabled for `state`; Run's item reads Play or Stop; the
    /// current tool is marked. `file` is shown at the right of the strip.
    pub fn sync(&self, tree: &mut NodeTree, state: MenuState, file: &str) {
        set_label(tree, self.file, file);
        let editing = !state.playing;
        for (b, command) in self.menus.iter().flat_map(|m| &m.items) {
            use EditorCommand as C;
            let enabled = match command {
                C::TogglePlay | C::ToggleBridge | C::PlayIn(_) | C::PlayCurrent => true,
                C::PlayDemo(_) => true,
                C::RestartGame => state.running,
                C::PauseGame => state.playing,
                C::StepGame => state.playing && state.paused,
                C::ToggleDock(_) | C::SceneOnly | C::ResetLayout => true,
                C::Quit => true,
                C::Undo => editing && state.can_undo,
                C::Redo => editing && state.can_redo,
                C::Delete | C::FocusRename | C::Shift(_) | C::Copy | C::Duplicate => {
                    editing && state.has_selection
                }
                C::Tool(_) => editing && state.map_selected,
                _ => editing,
            };
            if let Some(button) = node_mut::<Button>(tree, *b) {
                if button.is_disabled() == enabled {
                    button.set_disabled(!enabled);
                }
                if let C::Tool(t) = command {
                    button.set_selected(state.map_selected && *t == state.tool);
                }
                if let C::Mode(m) = command {
                    button.set_selected(*m == state.mode);
                }
                if *command == C::ToggleGrid {
                    button.set_selected(state.grid);
                }
                if *command == C::View(ViewCommand::Fit) {
                    button.set_selected(state.fitted);
                }
                if let C::ToggleDock(side) = command {
                    let i = match side {
                        DockSide::Left => 0,
                        DockSide::Right => 1,
                        DockSide::Bottom => 2,
                    };
                    button.set_selected(state.docks[i]);
                }
                if *command == C::SceneOnly {
                    button.set_selected(state.scene_only);
                }
            }
            if *command == C::TogglePlay {
                set_button(tree, *b, if state.running { "Stop" } else { "Play" });
            }
            if *command == C::PauseGame {
                set_button(tree, *b, if state.paused { "Go On" } else { "Pause" });
            }
        }
    }

    /// The menu whose title is under `pos`.
    fn title_at(&self, tree: &NodeTree, pos: Vec2) -> Option<usize> {
        self.menus
            .iter()
            .position(|m| control_rect(tree, m.button).is_some_and(|r| r.contains(pos)))
    }
}

/// The laid-out rect of control `id` (a `Button` or `Panel`).
fn control_rect(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    let node = tree.get(id)?.as_any();
    node.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| node.downcast_ref::<Panel>().map(|p| p.rect()))
}

impl ember_scene::Node for MenuBar {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut bar) = node_mut::<MenuBar>(ctx.tree(), me).cloned() else {
                return;
            };
            let command = bar.on_click(ctx.tree(), ev.button);
            if let Some(slot) = node_mut::<MenuBar>(ctx.tree(), me) {
                slot.open = bar.open;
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
        let Some(open) = self.open else { return };
        let input = ctx.input().clone();
        let tree = ctx.tree();
        // Hovering another title while a menu is open switches to it.
        if let Some(i) = self.title_at(tree, input.mouse_pos)
            && i != open
        {
            self.set_open(tree, Some(i));
            return;
        }
        // A press outside the strip's titles and the dropdown closes it.
        if input.mouse_left_pressed || input.mouse_right_pressed {
            let inside = self
                .open_rect(tree)
                .is_some_and(|r| r.contains(input.mouse_pos))
                || self.title_at(tree, input.mouse_pos).is_some();
            if !inside {
                self.set_open(tree, None);
            }
        }
    }
}
