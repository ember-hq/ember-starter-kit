//! The editor window: a node tree like any game, split into panels.
//!
//! ```text
//! EditorApp                 root: owns the Document, draws the preview
//! ├── MenuBar               File Edit Node Run Tools, their dropdowns
//! ├── Toolbar               toolbar row, Scene / Game tabs, status bar,
//! │                         the unsaved-changes dialog
//! ├── Outline               left dock: Scene tree | Add Node tabs
//! ├── Inspector             right dock: the node's name, class, property rows
//! ├── Palette               brush tools + tiles, while a TileMap is selected
//! └── UiRoot                every panel's Control subtree
//! ```
//!
//! The look (compact dark theme, Noto Sans, row heights) is in
//! [`style`]; where each area goes for a window size is in [`layout`].
//!
//! Each panel node builds its own `Control` subtree under the `UiRoot`
//! and turns the UI signals it owns (`ButtonClicked`, `TextSubmitted`)
//! into editor signals ([`NodeSelected`], [`PropertyEdited`],
//! [`CommandRequested`]; ADR-036: each carries its sender).
//! `EditorApp` is the one owner of the [`Document`]: it queues those
//! signals, applies them in `process`, then pushes the document state
//! back into the panels. The preview ([`preview`]) is drawn by
//! `EditorApp` and picks nodes by clicking (ADR-040 camera). With a
//! `TileMap` selected and a brush tool on, the preview paints its cells
//! instead (ADR-055): a drag is one stroke, one undo step.
//!
//! The left dock's Scenes tab is the scene picker (ADR-060): Open
//! switches to another scene of the game (asking first with unsaved
//! changes, in the same dialog as quit), Place arms one click in the
//! preview that places that scene as an instance, snapped to the cell
//! under the pointer when the scene has a `TileMap`.
//!
//! Play (F5 or the toolbar) runs the scene in a tree of its own
//! ([`PlaySession`], ADR-056) drawn in the preview; editing is off until
//! Stop (F5, Escape, the toolbar, or the game quitting), which drops it.

pub mod inspector;
pub mod layout;
pub mod menu;
pub mod outline;
pub mod palette;
pub mod preview;
pub mod style;
pub mod toolbar;

pub use inspector::{Inspector, Row, RowEditor};
pub use layout::{EditorLayout, MENU_H, STATUS_H, TAB_H, TOOLBAR_H, TOP_H};
pub use menu::{Menu, MenuBar, MenuState};
pub use outline::{DockTab, Outline};
pub use palette::{PALETTE_H, Palette, Tool, palette_rect};
pub use preview::{node_rect, pick, preview_camera, preview_zoom};
pub use toolbar::{ChromeText, Toolbar};

use crate::{Document, PlaySession, PlayStep, Shift, list_scenes, scene_rel_path};
use ember_assets::AssetServer;
use ember_core::Variant;
use ember_core::math::Rect;
use ember_input::{ActionMap, Input, Key};
use ember_scene::{DrawContext, Node, NodeContext, NodeId, NodeName, NodeTree, Servers};
use ember_servers::{LinearPhysics, MockAudio};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;

/// The window the editor opens with; it can be resized from there.
pub const WINDOW_W: f32 = 1100.0;
pub const WINDOW_H: f32 = 700.0;
pub(crate) const OUTLINE_W: f32 = 250.0;
pub(crate) const INSPECTOR_W: f32 = 300.0;

// --- Editor signals (ADR-036: they carry their sender) ------------------

/// The outline asked to select `node`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeSelected {
    pub sender: NodeId,
    pub node: NodeId,
}

/// The inspector asked to change `node.key`.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyEdited {
    pub sender: NodeId,
    pub node: NodeId,
    pub key: &'static str,
    pub edit: Edit,
}

/// One inspector edit; each becomes one undoable `SetProperty`.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// A whole value (toggle, enum cycle).
    Set(Variant),
    /// Part `index` of the value from text (`Vec2` x/y, `Color` r/g/b/a;
    /// index 0 of any other kind is the whole value).
    Part { index: usize, text: String },
}

/// A toolbar, outline or dialog action on the document.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandRequested {
    pub sender: NodeId,
    pub command: EditorCommand,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditorCommand {
    Save,
    Undo,
    Redo,
    Delete,
    /// Show the left dock's Add Node tab (the class list).
    ToggleClasses,
    Add(&'static str),
    Rename(String),
    Shift(Shift),
    SaveAndQuit,
    QuitWithoutSaving,
    CancelQuit,
    /// Close the editor (asks first with unsaved changes).
    Quit,
    /// Put the keyboard in the inspector's name field.
    FocusRename,
    /// The viewport's Scene tab: stop playing.
    ViewScene,
    /// The viewport's Game tab: play.
    ViewGame,
    /// Pick a brush tool (ADR-055).
    Tool(Tool),
    /// Make `symbol` the tile the brush paints.
    Tile(char),
    /// Start Play, or Stop it (ADR-056).
    TogglePlay,
    /// Show the scene picker (the left dock's Scenes tab, ADR-060).
    ShowScenes,
    /// Open the scene at this path (relative to the scene folder),
    /// asking first with unsaved changes.
    OpenScene(String),
    /// The next click in the preview places this scene as an instance.
    PlaceInstance(String),
}

/// A map and one of its cells `(col, row)`.
pub type MapCell = (NodeId, (usize, usize));

/// What `EditorApp` queued from the editor signals.
#[derive(Debug, Clone, PartialEq)]
enum Request {
    Select(NodeId),
    Edit {
        node: NodeId,
        key: &'static str,
        edit: Edit,
    },
    Command(EditorCommand),
}

/// The panel nodes and the `UiRoot`.
#[derive(Debug, Clone, Copy)]
pub struct Panels {
    pub ui_root: NodeId,
    pub menu: NodeId,
    pub toolbar: NodeId,
    pub outline: NodeId,
    pub inspector: NodeId,
    pub palette: NodeId,
}

pub struct EditorApp {
    name: String,
    pub doc: Document,
    pub selected: Option<NodeId>,
    pub status: String,
    pending: Vec<Request>,
    inspector_stale: bool,
    outline_stale: bool,
    quit_armed: bool,
    panels: Option<Panels>,
    /// The game's resolution, framed in the preview (ADR-039).
    pub viewport: Option<Vec2>,
    /// The brush tool, used while a `TileMap` is selected (ADR-055).
    pub tool: Tool,
    /// The tile the brush paints.
    pub tile: Option<char>,
    /// The map cell under the pointer while a brush tool is on.
    pub hover: Option<(NodeId, (usize, usize))>,
    /// The last cell painted in the current drag (strokes fill the gap).
    last_cell: Option<(usize, usize)>,
    /// The panel rects for the current window size.
    pub layout: EditorLayout,
    // The preview's own servers for the scene's `ready`: silent audio,
    // no physics shared with the editor, no input.
    preview_audio: MockAudio,
    preview_physics: LinearPhysics,
    preview_input: Input,
    /// The running Play, if any (ADR-056).
    play: Option<PlaySession>,
    /// The game's input actions, resolved in Play (ADR-052).
    pub action_map: Option<ActionMap>,
    /// The game's scene folder (the document's `AssetServer` root): what
    /// the picker lists and instance paths are relative to (ADR-060).
    pub scene_root: Option<PathBuf>,
    /// The picker's scenes, relative to `scene_root`, sorted.
    pub scenes: Vec<String>,
    /// The scene a click in the preview will place as an instance.
    pub placing: Option<String>,
    /// The scene to open once the unsaved-changes dialog is answered.
    pending_open: Option<PathBuf>,
}

impl EditorApp {
    pub fn new(doc: Document) -> Self {
        let scene_root = doc.assets().map(|a| a.root().to_path_buf());
        let scenes = scene_root.as_deref().map(list_scenes).unwrap_or_default();
        Self {
            scene_root,
            scenes,
            placing: None,
            pending_open: None,
            name: "Editor".into(),
            doc,
            selected: None,
            status: "Click a node to inspect it".into(),
            pending: Vec::new(),
            inspector_stale: true,
            outline_stale: true,
            quit_armed: false,
            panels: None,
            viewport: None,
            tool: Tool::Select,
            tile: None,
            hover: None,
            last_cell: None,
            layout: EditorLayout::default(),
            preview_audio: MockAudio::new(),
            preview_physics: LinearPhysics::default(),
            preview_input: Input::default(),
            play: None,
            action_map: None,
        }
    }

    /// The game's action map, resolved while playing.
    pub fn with_action_map(mut self, map: Option<ActionMap>) -> Self {
        self.action_map = map;
        self
    }

    pub fn is_playing(&self) -> bool {
        self.play.is_some()
    }

    /// The running Play, for tests and tools.
    pub fn play_session(&self) -> Option<&PlaySession> {
        self.play.as_ref()
    }

    /// Start Play: build the play tree from the document (an open brush
    /// stroke is recorded first). On error, stay in edit mode and say why.
    pub fn play(&mut self, rendering: &mut dyn ember_servers::RenderingServer) {
        if self.play.is_some() {
            return;
        }
        self.doc.end_stroke();
        self.last_cell = None;
        self.hover = None;
        self.quit_armed = false;
        self.placing = None;
        match PlaySession::start(&self.doc, self.action_map.as_ref(), rendering) {
            Ok(play) => {
                self.play = Some(play);
                self.status = "Playing — F5 or Escape to stop".into();
            }
            Err(e) => self.status = format!("Cannot play: {e}"),
        }
        self.inspector_stale = true;
    }

    /// Stop Play: drop the play tree; the document is as it was.
    pub fn stop(&mut self, why: &str) {
        if self.play.take().is_some() {
            self.status = why.to_string();
            self.inspector_stale = true;
        }
    }

    /// One Play frame: input mapped into canvas units through the
    /// preview camera, then the play tree stepped.
    fn play_frame(
        &mut self,
        dt: f32,
        input: &Input,
        rendering: &mut dyn ember_servers::RenderingServer,
    ) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        play.set_input(canvas_input(input, self.viewport, &self.layout));
        match play.frame(dt, rendering, self.doc.classes()) {
            PlayStep::Running => {}
            PlayStep::Quit => self.stop("The game quit: stopped"),
            PlayStep::Failed(e) => self.stop(&format!("Play stopped: {e}")),
        }
    }

    /// Frame the game's resolution in the preview.
    pub fn with_viewport(mut self, viewport: Option<Vec2>) -> Self {
        self.viewport = viewport;
        self
    }

    pub fn panels(&self) -> Option<Panels> {
        self.panels
    }

    pub fn select(&mut self, id: Option<NodeId>) {
        if self.selected != id {
            self.doc.end_stroke();
            self.selected = id;
            self.inspector_stale = true;
            self.hover = None;
            self.last_cell = None;
            self.keep_tile();
        }
    }

    /// The selection, if it is a `TileMap` (the brush paints it).
    pub fn brush_map(&self) -> Option<NodeId> {
        self.selected
            .filter(|&id| self.doc.is_live(id) && self.doc.tile_map(id).is_some())
    }

    /// A brush tool is on and a map is selected: preview clicks paint.
    pub fn brushing(&self) -> bool {
        self.tool != Tool::Select && self.brush_map().is_some()
    }

    /// Keep `tile` one of the selected map's tiles (its first by default).
    fn keep_tile(&mut self) {
        let Some(set) = self
            .brush_map()
            .and_then(|m| self.doc.tile_map(m))
            .and_then(|m| m.tile_set())
        else {
            return;
        };
        if self.tile.is_none_or(|c| set.tile(c).is_none()) {
            self.tile = set.tiles.first().map(|t| t.symbol);
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.doc.end_stroke();
        self.tool = tool;
        self.last_cell = None;
        self.status = match tool {
            Tool::Select => "Click a node to inspect it".into(),
            Tool::Paint => "Drag to paint, right-drag to erase".into(),
            Tool::Erase => "Drag to erase".into(),
            Tool::Pick => "Click a cell to pick its tile".into(),
        };
    }

    /// The open scene's path relative to the scene folder.
    pub fn current_scene(&self) -> Option<String> {
        scene_rel_path(self.scene_root.as_deref()?, self.doc.path()?)
    }

    /// Open `rel` (relative to the scene folder), or show the
    /// unsaved-changes dialog first when the document is dirty.
    fn request_open(&mut self, rel: &str, ctx: &mut NodeContext, panels: Panels) {
        let Some(root) = self.scene_root.clone() else {
            self.status = "No scene folder to open from".into();
            return;
        };
        if self.current_scene().as_deref() == Some(rel) {
            self.status = format!("{rel} is already open");
            return;
        }
        let path = root.join(rel);
        if !self.doc.is_dirty() {
            self.open_scene(path, ctx);
            return;
        }
        self.quit_armed = false;
        self.pending_open = Some(path);
        let tree = ctx.tree();
        if let Some(t) = node_mut::<Toolbar>(tree, panels.toolbar).cloned() {
            t.set_dialog_question(tree, &self.file_name(), Some(rel));
            t.show_dialog(tree, true);
        }
        self.status = format!("Unsaved changes: save them before opening {rel}?");
    }

    /// Replace the document with the scene at `path`, opened with the
    /// same classes and a fresh `AssetServer` (so edited pieces are
    /// read again), and readied as at start. On error the document stays.
    fn open_scene(&mut self, path: PathBuf, ctx: &mut NodeContext) {
        let Some(root) = self.scene_root.clone() else {
            return;
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let opened = AssetServer::new(&root)
            .map_err(|e| crate::EditorError::Io(e.to_string()))
            .and_then(|assets| Document::open_with(&path, self.doc.shared_classes(), assets));
        let mut doc = match opened {
            Ok(doc) => doc,
            Err(e) => {
                self.status = format!("Cannot open {name}: {e}");
                return;
            }
        };
        let mut servers = Servers {
            rendering: ctx.render(),
            audio: &mut self.preview_audio,
            physics: &mut self.preview_physics,
            input: &self.preview_input,
        };
        doc.ready(&mut servers);
        self.doc = doc;
        self.selected = None;
        self.placing = None;
        self.pending_open = None;
        self.quit_armed = false;
        self.tool = Tool::Select;
        self.hover = None;
        self.last_cell = None;
        self.outline_stale = true;
        self.inspector_stale = true;
        self.show_dock(ctx, DockTab::Scene);
        self.status = format!("Opened {name}");
    }

    /// Arm placing: the next click in the preview places `rel`.
    pub fn arm_placing(&mut self, rel: &str) {
        self.doc.end_stroke();
        self.tool = Tool::Select;
        self.last_cell = None;
        self.placing = Some(rel.to_string());
        self.status = format!("Click in the preview to place {rel} (Esc cancels)");
    }

    /// Where a placement at window point `screen` puts the instance: the
    /// top-left of the map cell under it when the scene has a `TileMap`
    /// (the first one holding the point), else the point itself.
    pub fn placement_at(&self, screen: Vec2) -> (Vec2, Option<MapCell>) {
        let world = preview_camera(self.viewport, &self.layout).screen_to_world(screen);
        self.doc
            .tile_maps()
            .into_iter()
            .find_map(|m| {
                let map = self.doc.tile_map(m)?;
                let cell = map.world_to_cell(world)?;
                let r = map.cell_rect(cell.0, cell.1);
                Some((Vec2::new(r.x, r.y), Some((m, cell))))
            })
            .unwrap_or((world, None))
    }

    /// While placing: outline the cell under the pointer; a click in the
    /// preview places the instance under the root (one undoable
    /// `AddInstance`) and selects it.
    fn place_click(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        let Some(rel) = self.placing.clone() else {
            return;
        };
        let pos = input.mouse_pos;
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels, pos);
        let (at, cell) = self.placement_at(pos);
        self.hover = if over { cell } else { None };
        if !over || !input.mouse_left_pressed {
            return;
        }
        self.placing = None;
        self.hover = None;
        match self.doc.add_instance(self.doc.root(), &rel, Some(at)) {
            Ok(id) => {
                self.report(&format!("Placed {rel} (Ctrl+Z to undo)"), Ok(()));
                self.select(Some(id));
            }
            Err(e) => self.status = format!("Cannot place {rel}: {e}"),
        }
    }

    fn save(&mut self) -> bool {
        match self.doc.save() {
            Ok(()) => {
                self.status = format!("Saved {}", self.file_name());
                true
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
                false
            }
        }
    }

    /// The document changed: refresh the outline and inspector, and
    /// drop a selection that was removed.
    fn changed(&mut self) {
        self.outline_stale = true;
        self.inspector_stale = true;
        if self.selected.is_some_and(|id| !self.doc.is_live(id)) {
            self.selected = None;
        }
    }

    /// Report an edit's result in the status line.
    fn report(&mut self, done: &str, r: Result<(), crate::EditorError>) {
        match r {
            Ok(()) => {
                self.status = done.to_string();
                self.changed();
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    pub fn undo(&mut self) {
        match self.doc.undo() {
            Ok(true) => self.report("Undone", Ok(())),
            Ok(false) => self.status = "Nothing to undo".into(),
            Err(e) => self.status = e.to_string(),
        }
    }

    pub fn redo(&mut self) {
        match self.doc.redo() {
            Ok(true) => self.report("Redone", Ok(())),
            Ok(false) => self.status = "Nothing to redo".into(),
            Err(e) => self.status = e.to_string(),
        }
    }

    pub fn delete_selected(&mut self) {
        let Some(id) = self.selected else {
            self.status = "Select a node to delete".into();
            return;
        };
        let parent = self.doc.tree().parent(id);
        let r = self.doc.remove_node(id);
        let ok = r.is_ok();
        self.report("Deleted (Ctrl+Z to undo)", r);
        if ok {
            self.select(parent);
        }
    }

    fn rename_selected(&mut self, name: &str) {
        let Some(id) = self.selected else {
            self.status = "Select a node to rename".into();
            return;
        };
        let r = self.doc.rename_node(id, name.trim());
        self.report(&format!("Renamed to {}", name.trim()), r);
    }

    fn shift_selected(&mut self, shift: Shift) {
        let Some(id) = self.selected else {
            self.status = "Select a node to move".into();
            return;
        };
        let r = self.doc.shift(id, shift);
        self.report("Moved (Ctrl+Z to undo)", r);
    }

    fn add_class(&mut self, class: &str) {
        let parent = self
            .selected
            .filter(|&id| self.doc.is_live(id))
            .unwrap_or_else(|| self.doc.root());
        match self.doc.add_node(parent, class) {
            Ok(id) => {
                self.report(&format!("Added a {class}"), Ok(()));
                self.select(Some(id));
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    fn edit(&mut self, node: NodeId, key: &'static str, edit: Edit) {
        let r = match edit {
            Edit::Set(v) => self.doc.set_property(node, key, &v),
            Edit::Part { index, text } => self.doc.set_property_component(node, key, index, &text),
        };
        self.status = match r {
            Ok(()) => format!(
                "{key} = {}",
                self.doc.property_text(node, key).unwrap_or_default()
            ),
            Err(e) => e.to_string(),
        };
        // Show the value as stored (normalised, or unchanged on error).
        self.inspector_stale = true;
    }

    /// Apply one request; `false` means quit.
    fn apply(&mut self, request: Request, ctx: &mut NodeContext, panels: Panels) -> bool {
        let toolbar = |tree: &mut NodeTree| node_mut::<Toolbar>(tree, panels.toolbar).cloned();
        match request {
            Request::Select(node) => {
                self.select(Some(node));
                self.status = "Edit a value, then press Enter".into();
            }
            Request::Edit { node, key, edit } => self.edit(node, key, edit),
            Request::Command(command) => match command {
                EditorCommand::Save => {
                    self.save();
                }
                EditorCommand::Undo => self.undo(),
                EditorCommand::Redo => self.redo(),
                EditorCommand::Delete => self.delete_selected(),
                EditorCommand::Rename(name) => self.rename_selected(&name),
                EditorCommand::Shift(shift) => self.shift_selected(shift),
                EditorCommand::ToggleClasses => {
                    self.show_dock(ctx, DockTab::Library);
                    self.status = "Pick a class to add under the selection".into();
                }
                EditorCommand::Add(class) => {
                    self.show_dock(ctx, DockTab::Scene);
                    self.add_class(class);
                }
                EditorCommand::FocusRename => self.focus_rename(ctx.tree(), panels),
                EditorCommand::Quit => return self.request_close(ctx.tree(), panels),
                EditorCommand::SaveAndQuit => {
                    let tree = ctx.tree();
                    if let Some(t) = toolbar(tree) {
                        t.show_dialog(tree, false);
                    }
                    if let Some(next) = self.pending_open.take() {
                        if self.save() {
                            self.open_scene(next, ctx);
                        }
                        return true;
                    }
                    return !self.save();
                }
                EditorCommand::QuitWithoutSaving => {
                    let Some(next) = self.pending_open.take() else {
                        return false;
                    };
                    let tree = ctx.tree();
                    if let Some(t) = toolbar(tree) {
                        t.show_dialog(tree, false);
                    }
                    self.open_scene(next, ctx);
                }
                EditorCommand::ShowScenes => {
                    self.show_dock(ctx, DockTab::Scenes);
                    self.status = "Open a scene, or place one as an instance".into();
                }
                EditorCommand::OpenScene(rel) => self.request_open(&rel, ctx, panels),
                EditorCommand::PlaceInstance(rel) => self.arm_placing(&rel),
                EditorCommand::Tool(tool) => self.set_tool(tool),
                // Handled in `process`, which has the renderer.
                EditorCommand::TogglePlay | EditorCommand::ViewScene | EditorCommand::ViewGame => {}
                EditorCommand::Tile(symbol) => {
                    self.tile = Some(symbol);
                    if self.tool != Tool::Paint {
                        self.set_tool(Tool::Paint);
                    }
                    self.status = format!("Painting `{symbol}`");
                }
                EditorCommand::CancelQuit => {
                    self.quit_armed = false;
                    self.pending_open = None;
                    let tree = ctx.tree();
                    if let Some(t) = toolbar(tree) {
                        t.show_dialog(tree, false);
                    }
                    self.status = "Kept editing".into();
                }
            },
        }
        true
    }

    /// Show a tab of the left dock.
    fn show_dock(&mut self, ctx: &mut NodeContext, tab: DockTab) {
        if let Some(p) = self.panels {
            with_panel::<Outline>(ctx, p.outline, |o, ctx| o.show_tab(ctx.tree(), tab));
        }
    }

    /// Put the keyboard in the inspector's name field.
    fn focus_rename(&mut self, tree: &mut NodeTree, panels: Panels) {
        if self.selected.is_none() {
            self.status = "Select a node to rename".into();
            return;
        }
        let field = node_mut::<Inspector>(tree, panels.inspector).map(|i| i.name_input);
        if let (Some(field), Some(root)) = (field, node_mut::<UiRoot>(tree, panels.ui_root)) {
            root.request_focus(Some(field));
            self.status = "Type the new name, then press Enter".into();
        }
    }

    /// Close the editor, or ask first with unsaved changes (a second
    /// request while asking quits without saving). `false` means quit.
    fn request_close(&mut self, tree: &mut NodeTree, panels: Panels) -> bool {
        if !self.doc.is_dirty() || self.quit_armed {
            return false;
        }
        self.quit_armed = true;
        self.pending_open = None;
        if let Some(t) = node_mut::<Toolbar>(tree, panels.toolbar).cloned() {
            t.set_dialog_file(tree, &self.file_name());
            t.show_dialog(tree, true);
        }
        self.status = "Unsaved changes: Escape again to quit without saving".into();
        true
    }

    fn file_name(&self) -> String {
        self.doc
            .path()
            .and_then(|p| p.file_name())
            .map_or_else(|| "(unsaved)".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The texts the chrome shows: status, selection summary, canvas.
    pub fn chrome_text(&self) -> ChromeText {
        let nodes = self.doc.outline().len();
        let count = if nodes == 1 {
            "1 node".to_string()
        } else {
            format!("{nodes} nodes")
        };
        let summary = match self
            .selected
            .and_then(|id| Some((id, self.doc.tree().get(id)?)))
        {
            Some((id, node)) => format!(
                "{} · {} · {count}",
                node.name(),
                self.doc.class_of(id).unwrap_or("?")
            ),
            None => count,
        };
        let zoom = (preview_zoom(self.viewport, &self.layout) * 100.0).round();
        let view_info = match self.viewport {
            Some(v) => format!("{} × {} · {zoom}%", v.x, v.y),
            None => format!("{zoom}%"),
        };
        ChromeText {
            status: self.status.clone(),
            summary,
            view_info,
        }
    }

    /// What the menu items' state depends on.
    pub fn menu_state(&self) -> MenuState {
        MenuState {
            can_undo: self.doc.can_undo(),
            can_redo: self.doc.can_redo(),
            has_selection: self.selected.is_some(),
            playing: self.play.is_some(),
            map_selected: self.brush_map().is_some(),
            tool: self.tool,
        }
    }

    /// Push document state into the panels.
    fn sync(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        // While playing, the keys are the game's: the panels must not
        // move focus or activate a button with them.
        let playing = self.play.is_some();
        if let Some(root) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
            && root.keyboard() == playing
        {
            root.set_keyboard(!playing);
            root.request_focus(None);
        }
        let text = self.chrome_text();
        let state = self.menu_state();
        let file = if self.doc.is_dirty() {
            format!("{} ●", self.file_name())
        } else {
            self.file_name()
        };
        let current = self.current_scene();
        let placing = self.placing.clone();
        let (doc, selected) = (&self.doc, self.selected);
        let tree = ctx.tree();
        if let Some(t) = node_mut::<Toolbar>(tree, p.toolbar).cloned() {
            t.sync(tree, doc, &text, playing);
        }
        if let Some(m) = node_mut::<MenuBar>(tree, p.menu).cloned() {
            m.sync(tree, state, &file);
        }
        let rebuild = std::mem::take(&mut self.outline_stale);
        with_panel::<Outline>(ctx, p.outline, |o, ctx| {
            if rebuild {
                o.rebuild(ctx, doc, selected);
            } else {
                o.refresh(ctx.tree(), doc, selected);
            }
            o.set_moves_enabled(ctx.tree(), selected.is_some() && !playing);
            o.mark_scenes(ctx.tree(), current.as_deref(), placing.as_deref());
        });
        let (map, tool, tile) = (self.brush_map(), self.tool, self.tile);
        with_panel::<Palette>(ctx, p.palette, |pal, ctx| {
            pal.show(ctx, doc, map, tool, tile)
        });
        if std::mem::take(&mut self.inspector_stale) {
            with_panel::<Inspector>(ctx, p.inspector, |i, ctx| i.show(ctx, doc, selected));
        }
    }

    /// A menu, the dialog or the palette is over `pos`, so the preview
    /// must not take the click.
    fn covered(&self, tree: &mut NodeTree, panels: Panels, pos: Vec2) -> bool {
        let dialog = node_mut::<Toolbar>(tree, panels.toolbar)
            .cloned()
            .is_some_and(|t| t.popup_open(tree));
        let menu = node_mut::<MenuBar>(tree, panels.menu).is_some_and(|m| m.is_open());
        let palette = node_mut::<Palette>(tree, panels.palette).map(|p| p.panel);
        let over_palette = palette.is_some_and(|id| is_shown(tree, id))
            && palette_rect(&self.layout).contains(pos);
        dialog || menu || over_palette
    }

    /// The brush on the preview (ADR-055): paint, erase or pick cells of
    /// the selected map. Each drag is one stroke; it is recorded when
    /// both buttons are up.
    fn brush(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        let Some(map) = self.brush_map() else { return };
        let pos = input.mouse_pos;
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels, pos);
        let cell = over
            .then(|| {
                let world = preview_camera(self.viewport, &self.layout).screen_to_world(pos);
                self.doc.tile_map(map)?.world_to_cell(world)
            })
            .flatten();
        self.hover = cell.map(|c| (map, c));
        let (left, right) = (input.mouse_left_down, input.mouse_right_down);
        if !left && !right {
            self.last_cell = None;
            if self.doc.end_stroke() {
                self.status = "Painted (Ctrl+Z to undo)".into();
                self.inspector_stale = true;
            }
            return;
        }
        let Some(cell) = cell else {
            self.last_cell = None;
            return;
        };
        if self.tool == Tool::Pick {
            if input.mouse_left_pressed {
                match self.doc.pick_cell(map, cell.0, cell.1) {
                    Some(symbol) => {
                        self.tile = Some(symbol);
                        self.set_tool(Tool::Paint);
                        self.status = format!("Picked `{symbol}`");
                    }
                    None => self.status = "That cell is empty".into(),
                }
            }
            return;
        }
        let symbol = match (self.tool, left) {
            (Tool::Paint, true) => match self.tile {
                Some(t) => Some(t),
                None => {
                    self.status = "Pick a tile first".into();
                    return;
                }
            },
            _ => None,
        };
        let from = self.last_cell.unwrap_or(cell);
        for (col, row) in cell_line(from, cell) {
            if let Err(e) = self.doc.paint_cell(map, col, row, symbol) {
                self.status = e.to_string();
                break;
            }
        }
        self.last_cell = Some(cell);
    }

    /// A left click in the preview selects the topmost node under it
    /// (or clears the selection), unless a popup covers the preview.
    /// Re-place the panels when the window (the loop's viewport) changed
    /// size. An empty viewport (nothing drawn yet) keeps the layout.
    fn follow_window(&mut self, viewport: Rect, tree: &mut NodeTree, panels: Panels) {
        let size = Vec2::new(viewport.w, viewport.h);
        if size.x <= 0.0 || size.y <= 0.0 || size == self.layout.window {
            return;
        }
        self.layout = EditorLayout::new(size);
        if let Some(o) = node_mut::<Outline>(tree, panels.outline).cloned() {
            o.place(tree, &self.layout);
        }
        if let Some(i) = node_mut::<Inspector>(tree, panels.inspector).cloned() {
            i.place(tree, &self.layout);
        }
        if let Some(t) = node_mut::<Toolbar>(tree, panels.toolbar).cloned() {
            t.place(tree, &self.layout);
        }
        if let Some(m) = node_mut::<MenuBar>(tree, panels.menu).cloned() {
            m.place(tree, &self.layout);
        }
        if let Some(p) = node_mut::<Palette>(tree, panels.palette).cloned() {
            p.place(tree, &self.layout);
        }
    }

    fn preview_click(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        if !input.mouse_left_pressed || !self.layout.preview().contains(input.mouse_pos) {
            return;
        }
        if self.covered(tree, panels, input.mouse_pos) {
            return;
        }
        let hit = pick(&self.doc, self.viewport, &self.layout, input.mouse_pos);
        self.select(hit);
        self.status = match hit {
            Some(_) => "Edit a value, then press Enter".into(),
            None => "Click a node to inspect it".into(),
        };
    }
}

impl ember_core::Object for EditorApp {
    fn class_name() -> &'static str {
        "EditorApp"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl NodeName for EditorApp {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl Node for EditorApp {
    fn ready(&mut self, ctx: &mut NodeContext) {
        crate::font::install_default_font(ctx.render());
        let me = ctx.current_id();
        ctx.connect::<NodeSelected>(me, |ctx, ev| {
            queue(ctx, Request::Select(ev.node));
        });
        ctx.connect::<PropertyEdited>(me, |ctx, ev| {
            queue(
                ctx,
                Request::Edit {
                    node: ev.node,
                    key: ev.key,
                    edit: ev.edit.clone(),
                },
            );
        });
        ctx.connect::<CommandRequested>(me, |ctx, ev| {
            queue(ctx, Request::Command(ev.command.clone()));
        });
        let mut servers = Servers {
            rendering: ctx.render(),
            audio: &mut self.preview_audio,
            physics: &mut self.preview_physics,
            input: &self.preview_input,
        };
        self.doc.ready(&mut servers);
        self.sync(ctx);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let Some(panels) = self.panels else { return };
        self.follow_window(ctx.viewport(), ctx.tree(), panels);
        let input = ctx.input().clone();
        let asked = |c: EditorCommand| self.pending.contains(&Request::Command(c));
        let playing = self.play.is_some();
        let toggle = input.is_key_pressed(Key::F5)
            || asked(EditorCommand::TogglePlay)
            || (playing && asked(EditorCommand::ViewScene))
            || (!playing && asked(EditorCommand::ViewGame));
        let quit_asked = asked(EditorCommand::Quit);
        // Escape first closes an open menu.
        let menu_open = node_mut::<MenuBar>(ctx.tree(), panels.menu).is_some_and(|m| m.is_open());
        let escape = input.is_key_pressed(Key::Escape) && !menu_open;
        if menu_open && input.is_key_pressed(Key::Escape) {
            close_menu(ctx.tree(), panels);
        }
        if playing {
            // Editing is off: only Stop is heard and the panels' requests
            // are dropped. The window's close button (or File > Quit)
            // stops, then goes on as in edit mode (the unsaved-changes
            // prompt).
            self.pending.clear();
            let close = input.close_requested || quit_asked;
            if toggle || escape || close {
                self.stop("Stopped");
            } else {
                self.play_frame(dt, &input, ctx.render());
            }
            if !close {
                self.sync(ctx);
                return;
            }
            if quit_asked {
                self.pending.push(Request::Command(EditorCommand::Quit));
            }
        } else if toggle && !input.close_requested {
            self.pending.clear();
            self.play(ctx.render());
            self.sync(ctx);
            return;
        }
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let ctrl = down(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let pressed = |k| input.is_key_pressed(k);
        let (save, undo, redo) = (
            ctrl && pressed(Key::S),
            ctrl && pressed(Key::Z) && !shift,
            ctrl && (pressed(Key::Y) || (pressed(Key::Z) && shift)),
        );
        let delete = pressed(Key::Delete);
        // Escape first cancels placing, then turns a brush tool off,
        // then means quit.
        let place_escape = escape && self.placing.is_some();
        let brush_escape = escape && !place_escape && self.brushing();
        let close = (escape && !brush_escape && !place_escape) || input.close_requested;
        let tree = ctx.tree();
        let typing = node_mut::<UiRoot>(tree, panels.ui_root)
            .and_then(|r| r.focused())
            .is_some_and(|f| tree.get(f).is_some_and(|n| n.as_any().is::<TextInput>()));
        if place_escape {
            self.placing = None;
            self.hover = None;
            self.status = "Placing cancelled".into();
        }
        if brush_escape {
            self.set_tool(Tool::Select);
        }
        if ctrl && pressed(Key::O) {
            self.pending
                .push(Request::Command(EditorCommand::ShowScenes));
        }
        let plain = !typing && !ctrl;
        if self.brush_map().is_some() && plain {
            for (key, tool) in [
                (Key::B, Tool::Paint),
                (Key::E, Tool::Erase),
                (Key::I, Tool::Pick),
            ] {
                if pressed(key) {
                    self.set_tool(tool);
                }
            }
        }
        if plain && pressed(Key::F2) {
            self.pending
                .push(Request::Command(EditorCommand::FocusRename));
        }
        if plain && pressed(Key::A) {
            self.pending
                .push(Request::Command(EditorCommand::ToggleClasses));
        }

        if close && !self.request_close(tree, panels) {
            ctx.quit();
            return;
        }
        if save {
            self.save();
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if delete && !typing {
            self.delete_selected();
        }
        if self.placing.is_some() {
            self.place_click(&input, tree, panels);
        } else if self.brushing() {
            self.brush(&input, tree, panels);
        } else {
            self.hover = None;
            self.preview_click(&input, tree, panels);
        }
        for request in std::mem::take(&mut self.pending) {
            if request != Request::Command(EditorCommand::Quit) {
                self.quit_armed = false;
            }
            if !self.apply(request, ctx, panels) {
                ctx.quit();
                return;
            }
        }
        self.sync(ctx);
    }

    fn draw(&self, ctx: &mut DrawContext) {
        if let Some(play) = &self.play {
            preview::draw_play(ctx, play, self.viewport, &self.layout);
            return;
        }
        preview::draw(ctx, &self.doc, self.selected, self.viewport, &self.layout);
        if let Some(rect) = self
            .hover
            .and_then(|(map, (c, r))| Some(self.doc.tile_map(map)?.cell_rect(c, r)))
        {
            preview::draw_cell_outline(ctx, self.viewport, &self.layout, rect);
        }
    }
}

/// Close the menu bar's open dropdown.
fn close_menu(tree: &mut NodeTree, panels: Panels) {
    if let Some(mut m) = node_mut::<MenuBar>(tree, panels.menu).cloned() {
        m.set_open(tree, None);
        if let Some(slot) = node_mut::<MenuBar>(tree, panels.menu) {
            slot.open = None;
        }
    }
}

/// Queue a request on the `EditorApp` the handler runs on.
fn queue(ctx: &mut NodeContext, request: Request) {
    let me = ctx.current_id();
    if let Some(app) = node_mut::<EditorApp>(ctx.tree(), me) {
        app.pending.push(request);
    }
}

// --- Tree helpers ------------------------------------------------------

pub(crate) fn node_mut<T: 'static>(tree: &mut NodeTree, id: NodeId) -> Option<&mut T> {
    tree.get_mut(id)?.as_any_mut().downcast_mut::<T>()
}

/// Run `f` on a copy of panel `P`, then store it back (the panel is a
/// node of the same tree `f` edits).
pub(crate) fn with_panel<P: Clone + 'static>(
    ctx: &mut NodeContext,
    id: NodeId,
    f: impl FnOnce(&mut P, &mut NodeContext),
) {
    let Some(mut panel) = node_mut::<P>(ctx.tree(), id).cloned() else {
        return;
    };
    f(&mut panel, ctx);
    if let Some(slot) = node_mut::<P>(ctx.tree(), id) {
        *slot = panel;
    }
}

pub(crate) fn set_label(tree: &mut NodeTree, id: NodeId, text: impl Into<String>) {
    if let Some(label) = node_mut::<Label>(tree, id) {
        let text = text.into();
        if label.text != text {
            label.set_text(text);
        }
    }
}

pub(crate) fn set_button(tree: &mut NodeTree, id: NodeId, text: impl Into<String>) {
    if let Some(b) = node_mut::<Button>(tree, id) {
        let text = text.into();
        if b.text != text {
            b.set_text(text);
        }
    }
}

pub(crate) fn set_field(tree: &mut NodeTree, id: NodeId, text: impl Into<String>) {
    if let Some(f) = node_mut::<TextInput>(tree, id) {
        let text = text.into();
        if f.text() != text {
            f.set_text(text);
        }
    }
}

pub(crate) fn set_visible(tree: &mut NodeTree, id: NodeId, visible: bool) {
    let Some(node) = tree.get_mut(id) else { return };
    let any = node.as_any_mut();
    let base = if any.is::<HBox>() {
        any.downcast_mut::<HBox>().map(|c| c.base_mut())
    } else if any.is::<VBox>() {
        any.downcast_mut::<VBox>().map(|c| c.base_mut())
    } else {
        any.downcast_mut::<Panel>().map(|c| c.base_mut())
    };
    if let Some(base) = base {
        base.visible = visible;
    }
}

/// Move and size the control `id` (a `C`).
pub(crate) fn place<C: Control + 'static>(
    tree: &mut NodeTree,
    id: NodeId,
    offset: Vec2,
    min_size: Vec2,
) {
    if let Some(c) = node_mut::<C>(tree, id) {
        let base = c.base_mut();
        base.offset = offset;
        base.min_size = min_size;
    }
}

/// Pin the panel `id` (a child of the `UiRoot`) to exactly `rect` of
/// `window`, whatever its content asks for: anchors as fractions of the
/// window, so between a resize and the next `place` it scales along.
pub(crate) fn pin_panel(tree: &mut NodeTree, id: NodeId, rect: Rect, window: Vec2) {
    if window.x <= 0.0 || window.y <= 0.0 {
        return;
    }
    if let Some(p) = node_mut::<Panel>(tree, id) {
        let base = p.base_mut();
        base.anchors = Anchors::new(
            rect.x / window.x,
            rect.y / window.y,
            (rect.x + rect.w) / window.x,
            (rect.y + rect.h) / window.y,
        );
        base.offset = Vec2::ZERO;
        base.min_size = Vec2::ZERO;
    }
}

pub(crate) fn is_shown(tree: &NodeTree, id: NodeId) -> bool {
    tree.get(id).is_some_and(|n| n.visible())
}

pub(crate) fn add(tree: &mut NodeTree, parent: NodeId, node: impl Node) -> NodeId {
    let id = tree.insert(node);
    tree.attach(id, parent).expect("attach");
    id
}

/// The panel node of type `P` (a child of the editor's root), for tests
/// and tools.
pub fn panel<P: 'static>(tree: &NodeTree) -> Option<&P> {
    let root = tree.root()?;
    tree.children(root)
        .iter()
        .find_map(|&c| tree.get(c)?.as_any().downcast_ref::<P>())
}

/// The editor's node tree for `doc`.
pub fn build_tree(doc: Document) -> NodeTree {
    build_app_tree(EditorApp::new(doc))
}

/// Like [`build_tree`], for an `EditorApp` already configured
/// (for example [`EditorApp::with_viewport`]).
pub fn build_app_tree(app: EditorApp) -> NodeTree {
    let classes = app.doc.addable_classes();
    let scenes = app.scenes.clone();
    let mut tree = NodeTree::with_root(app);
    let root = tree.root().expect("root");
    let ui_root = add(&mut tree, root, UiRoot::new(style::theme()));
    let layout = EditorLayout::default();
    let mut menu = MenuBar::build(&mut tree, ui_root, &layout);
    let mut toolbar = Toolbar::build(&mut tree, ui_root);
    toolbar.place(&mut tree, &layout);
    let outline = Outline::build(&mut tree, ui_root, &classes, &scenes, &layout);
    let inspector = Inspector::build(&mut tree, ui_root, &layout);
    let palette = Palette::build(&mut tree, ui_root, &layout);
    // Popups go last so they draw (and take the pointer) over the panels.
    menu.build_dropdowns(&mut tree, ui_root, &layout);
    toolbar.build_dialog(&mut tree, ui_root, &layout);
    let panels = Panels {
        ui_root,
        menu: add(&mut tree, root, menu),
        toolbar: add(&mut tree, root, toolbar),
        outline: add(&mut tree, root, outline),
        inspector: add(&mut tree, root, inspector),
        palette: add(&mut tree, root, palette),
    };
    if let Some(app) = node_mut::<EditorApp>(&mut tree, root) {
        app.panels = Some(panels);
    }
    tree
}

/// `input` as the play tree sees it: pointer positions mapped from the
/// window into canvas units through the preview camera (as a virtual
/// resolution maps them in a game, ADR-041).
pub fn canvas_input(input: &Input, viewport: Option<Vec2>, layout: &EditorLayout) -> Input {
    let camera = preview_camera(viewport, layout);
    let mut input = input.clone();
    input.mouse_pos = camera.screen_to_world(input.mouse_pos);
    for touch in &mut input.touch_points {
        touch.position = camera.screen_to_world(touch.position);
    }
    input
}

/// The cells on a straight line from `a` to `b`, both included
/// (Bresenham), so a fast drag leaves no gaps.
pub fn cell_line(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (a.0 as i64, a.1 as i64);
    let (x1, y1) = (b.0 as i64, b.1 as i64);
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let mut cells = Vec::new();
    loop {
        cells.push((x as usize, y as usize));
        if x == x1 && y == y1 {
            return cells;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}
