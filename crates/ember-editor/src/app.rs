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

pub mod atlas;
pub mod gizmo;
pub mod inspector;
pub mod layout;
pub mod menu;
pub mod outline;
pub mod output;
pub mod palette;
pub mod preview;
pub mod project_tab;
pub mod script_view;
pub mod settings_panel;
pub mod sprite_view;
pub mod start;
pub mod style;
pub mod tile_view;
pub mod toolbar;

pub use atlas::{AtlasView, CellPicked};
pub use inspector::{
    Action, ConnectForm, Extras, Inspector, NEW_SCRIPT, Page, PickFor, Row, RowEditor, ScriptView,
};
pub use layout::{EditorLayout, MENU_H, STATUS_H, TAB_H, TOOLBAR_H, TOP_H};
pub use menu::{Menu, MenuBar, MenuState};
pub use outline::{DockTab, Outline};
pub use output::{OUTPUT_H, OutputPanel, output_rect};
pub use palette::{PALETTE_H, Palette, Tool, palette_rect};
pub use preview::{node_box, node_rect, pick, preview_camera, preview_zoom, scene_bounds};
pub use project_tab::{FileOp, ProjectTab, Prompt};
pub use script_view::ScriptPanel;
pub use settings_panel::{Listen, SettingsPage, SettingsPanel};
pub use sprite_view::{FramePreview, SpriteField, SpritePanel, SpriteShow};
pub use tile_view::{AutotileGrid, SlotPicked, TileField, TilePanel, TileShow};
pub use toolbar::{ChromeText, Toolbar};

use crate::files::{FileKind, ProjectFiles};
use crate::play::OutputLine;
use crate::{Document, PlaySession, PlayStep, Shift, list_scenes, scene_rel_path};
use ember_assets::AssetServer;
use ember_assets::project::Project;
use ember_assets::storage::{Storage, write_file};
use ember_core::Variant;
use ember_core::math::Rect;
use ember_input::{ActionMap, Input, Key};
use ember_scene::{
    DrawContext, Node, NodeContext, NodeId, NodeName, NodeTree, SceneChange, SceneError,
    SceneLibrary, Servers,
};
use ember_scene::{SpriteFrames, Tile, TileSet};
use ember_servers::{LinearPhysics, MockAudio};
use ember_ui::prelude::*;
use glam::Vec2;
use start::{StartMode, StartScreen};
use std::path::{Path, PathBuf};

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
    /// The script view, in front of the preview (E5).
    ViewScript,
    /// The sprite sheet editor (F1).
    ViewSprites,
    OpenSpritesFile(String),
    CloseSprites,
    SaveSprites,
    UndoSprites,
    RedoSprites,
    SpriteEdit(sprite_view::SpriteField, String),
    ToggleSpriteFilter,
    SelectClip(usize),
    RemoveClip,
    ToggleClipLoop,
    ClearClipFrames,
    PickFrame(u32),
    /// The tile set editor (F2).
    ViewTiles,
    OpenTilesFile(String),
    CloseTiles,
    SaveTiles,
    UndoTiles,
    RedoTiles,
    TileEdit(tile_view::TileField, String),
    ToggleTileFilter,
    SelectTile(usize),
    RemoveTile,
    ToggleCollides,
    ClearAtlas,
    ToggleAutotile,
    SelectSlot(usize),
    /// A cell of the atlas, numbered row by row.
    PickCell(usize),
    /// The brush paints terrain with the map's autotile rule.
    TerrainBrush,
    /// File > Export (E7).
    Export(crate::export::Target),
    /// F6: play the open scene (F5 / Play play the main scene).
    PlayCurrent,
    ToggleOutput,
    ClearOutput,
    /// Project Settings (E6).
    OpenSettings,
    CloseSettings,
    SaveSettings,
    ToggleResizable,
    ListenAction(usize, settings_panel::Listen),
    ClearAction(usize),
    RemoveAction(usize),
    AddAction(String),
    /// Open a project-relative `.luau` in the script view.
    OpenScriptFile(String),
    /// Open a script with the caret on a line (1-based): an error's
    /// place in the Output panel (U2).
    OpenScriptAt(String, usize),
    ScriptTab(usize),
    CloseScript(usize),
    SaveScript,
    ReloadScript,
    /// Open the shown script in the system's editor for `.luau`.
    ExternalScript,
    FindInScript(String),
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
    /// A Project-tab operation on the game's files (ADR-072).
    File(FileOp),
    /// Edit › Copy, Paste, Duplicate; Tools › Move, Rotate, Scale, Show
    /// Grid (E3).
    Copy,
    Paste,
    Duplicate,
    Mode(gizmo::Mode),
    ToggleGrid,
    /// Tools › Frame Whole Scene: the edit view shows every node, or
    /// the game's screen again.
    ToggleFrame,
    /// The inspector's E4 requests on the selection: reset an instance
    /// override; open the picker; set a file property; attach (`Some`)
    /// or detach a script; make a new script and attach it; open the
    /// script; set (`Some` text) or drop a script export; add or remove
    /// a group; start, make or remove a connection.
    ResetOverride(&'static str),
    Pick(inspector::PickFor),
    SetResource(&'static str, String),
    SetScript(Option<String>),
    NewScriptForSelection,
    OpenScript,
    SetExport {
        key: String,
        text: Option<String>,
    },
    Group {
        name: String,
        add: bool,
    },
    StartConnect(String),
    Connect {
        signal: String,
        to: NodeId,
        method: String,
    },
    Disconnect(usize),
    /// Close the game (asking first with unsaved changes) and show the
    /// start screen as this mode asks: File › New Game…, Open Game…,
    /// Close Game (ADR-071).
    Leave(StartMode),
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
    pub script: NodeId,
    pub settings: NodeId,
    pub output: NodeId,
    pub sprites: NodeId,
    pub tiles: NodeId,
}

/// A tile set open in the Tiles tab (F2).
#[derive(Debug, Clone)]
pub struct TileDraft {
    pub path: String,
    /// The file as read or last saved: text and value.
    pub text: String,
    pub saved: TileSet,
    pub set: TileSet,
    /// The selected tile, and the selected autotile slot.
    pub tile: Option<usize>,
    pub slot: Option<usize>,
    pub undo: Vec<TileState>,
    pub redo: Vec<TileState>,
    pub texture: Option<(ember_servers::TextureId, Vec2)>,
    texture_handle: Option<ember_assets::Handle<ember_assets::Texture>>,
    pub note: String,
}

/// One undo step of a tile set: the set and the selection.
pub type TileState = (TileSet, Option<usize>, Option<usize>);

impl TileDraft {
    pub fn is_dirty(&self) -> bool {
        self.set != self.saved
    }

    /// The atlas grid in cells.
    pub fn grid(&self) -> (u32, u32) {
        self.texture.map_or((0, 0), |(_, s)| {
            crate::tilesets::grid(&self.set, (s.x as u32, s.y as u32))
        })
    }
}

/// A sprite sheet open in the Sprites tab (F1).
#[derive(Debug, Clone)]
pub struct SpriteDraft {
    /// Project-relative path.
    pub path: String,
    /// The file as read or last saved: text and value.
    pub text: String,
    pub saved: SpriteFrames,
    /// The sheet as edited.
    pub frames: SpriteFrames,
    /// The selected clip.
    pub clip: Option<usize>,
    pub undo: Vec<(SpriteFrames, Option<usize>)>,
    pub redo: Vec<(SpriteFrames, Option<usize>)>,
    /// The loaded sheet and its size in pixels.
    pub texture: Option<(ember_servers::TextureId, Vec2)>,
    texture_handle: Option<ember_assets::Handle<ember_assets::Texture>>,
    pub note: String,
    /// Seconds the preview has played the selected clip.
    pub time: f32,
}

impl SpriteDraft {
    pub fn is_dirty(&self) -> bool {
        self.frames != self.saved
    }

    /// Frames the sheet holds.
    pub fn count(&self) -> u32 {
        self.texture.map_or(0, |(_, s)| {
            crate::sprites::frame_count(&self.frames, (s.x as u32, s.y as u32))
        })
    }

    /// The sheet frame the preview shows at `time`: a looping clip
    /// cycles; one that plays once holds its last frame a moment, then
    /// starts again.
    pub fn preview_frame(&self) -> Option<u32> {
        let clip = self.frames.clips.get(self.clip?)?;
        if clip.frames.is_empty() || clip.fps <= 0.0 {
            return None;
        }
        let n = clip.frames.len();
        let step = (self.time * clip.fps) as usize;
        let i = if clip.looping {
            step % n
        } else {
            let hold = (clip.fps * 0.6).ceil() as usize;
            (step % (n + hold)).min(n - 1)
        };
        clip.frames.get(i).copied()
    }
}

/// Project Settings while open (E6): the values as edited, the files
/// as read.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsDraft {
    /// `game.eproject` as read, text and value.
    pub text: String,
    pub original: Project,
    pub project: Project,
    /// The action map as read (`None`: the game has none) and as edited.
    pub actions_text: Option<String>,
    pub original_actions: Option<ActionMap>,
    pub actions: Option<ActionMap>,
    /// The action row waiting for a press.
    pub listening: Option<(usize, Listen)>,
    /// Under the pages: what went wrong, or what to do.
    pub note: String,
}

/// A Luau file open in the script view (E5).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenScript {
    /// Project-relative path.
    pub path: String,
    /// The text as edited.
    pub text: String,
    /// The text as on disk.
    pub saved: String,
    /// The file's change time when read or written.
    pub stamp: Option<std::time::SystemTime>,
}

impl OpenScript {
    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }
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
    /// The start screen to go back to once that dialog is answered.
    pending_leave: Option<StartMode>,
    /// The project folder and the game's name, when opened as a project
    /// (ADR-071).
    pub project: Option<(PathBuf, String)>,
    /// Where the start screen keeps its recent list; the editor's config
    /// folder when `None`.
    pub storage: Option<Storage>,
    /// The Project tab lists the files again on the next sync.
    files_stale: bool,
    /// A scene or image row being dragged towards the preview.
    pub dragging: Option<(String, FileKind)>,
    /// What a drag on the selection does (E3): W, E, R.
    pub mode: gizmo::Mode,
    /// The rest of a multi-selection (Shift-click), after `selected`.
    pub also: Vec<NodeId>,
    /// A drag of the selection or one of its handles.
    pub gizmo_drag: Option<gizmo::Drag>,
    /// Snap step and grid size, in scene pixels (Shift snaps; G shows).
    pub grid: f32,
    pub show_grid: bool,
    /// Ctrl+C's nodes, for Ctrl+V.
    pub clipboard: Vec<crate::Clip>,
    /// What each script declares, by path, with the file's change time
    /// when read (E4).
    /// Files open in the script view, and the one shown.
    pub scripts: Vec<OpenScript>,
    pub script_current: usize,
    /// The script view is in front of the preview.
    pub script_view: bool,
    /// The Script tab is shown while playing (U2): the game holds, the
    /// keys are the editor's, and saving reloads the script into it.
    play_script: bool,
    /// The shown script's first compile error, and the text it was
    /// found in.
    pub script_error: String,
    script_checked: Option<(String, String)>,
    /// Seconds to the next look for scripts changed outside.
    script_poll: f32,
    /// Quitting was asked with an unsaved script: the next asks quits.
    script_quit_armed: bool,
    /// Project Settings, while open.
    pub settings: Option<SettingsDraft>,
    /// What the game printed and its errors, since the last Play (E7).
    pub output: Vec<OutputLine>,
    /// The Output panel shows.
    pub show_output: bool,
    /// The sprite sheet open in the Sprites tab, and whether it is in
    /// front (F1).
    pub sprites: Option<SpriteDraft>,
    pub sprite_view: bool,
    sprite_close_armed: bool,
    /// The tile set open in the Tiles tab, and whether it is in front
    /// (F2).
    pub tiles: Option<TileDraft>,
    pub tile_view: bool,
    tile_close_armed: bool,
    /// The brush paints terrain with the map's autotile rule (F2).
    pub terrain: bool,
    /// The scene the running Play started from (project-relative), when
    /// not the open one (F5 plays the main scene).
    pub playing_scene: Option<String>,
    script_infos: std::collections::HashMap<
        String,
        (
            Option<std::time::SystemTime>,
            Result<ember_script::ScriptInfo, String>,
        ),
    >,
}

/// How long reading what a script declares may take: its top level runs
/// for that, at each pause in typing.
const CHECK_LIMIT: std::time::Duration = std::time::Duration::from_millis(250);

impl EditorApp {
    pub fn new(doc: Document) -> Self {
        let scene_root = doc.assets().map(|a| a.root().to_path_buf());
        let scenes = scene_root.as_deref().map(list_scenes).unwrap_or_default();
        Self {
            scene_root,
            scenes,
            placing: None,
            pending_open: None,
            pending_leave: None,
            project: None,
            storage: None,
            files_stale: true,
            dragging: None,
            mode: gizmo::Mode::Move,
            also: Vec::new(),
            gizmo_drag: None,
            grid: 16.0,
            show_grid: false,
            clipboard: Vec::new(),
            scripts: Vec::new(),
            script_current: 0,
            script_view: false,
            play_script: false,
            script_error: String::new(),
            script_checked: None,
            script_poll: 1.0,
            script_quit_armed: false,
            settings: None,
            output: Vec::new(),
            show_output: false,
            sprites: None,
            sprite_view: false,
            sprite_close_armed: false,
            tiles: None,
            tile_view: false,
            tile_close_armed: false,
            terrain: false,
            playing_scene: None,
            script_infos: std::collections::HashMap::new(),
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

    /// Opened as the project in `dir`, named `name`.
    pub fn with_project(mut self, dir: PathBuf, name: String) -> Self {
        self.project = Some((dir, name));
        self
    }

    /// Keep the recent list in `store` (tests use a temp folder).
    pub fn with_storage(mut self, store: Storage) -> Self {
        self.storage = Some(store);
        self
    }

    /// Close the game and show the start screen in `mode`, or ask first
    /// with unsaved changes.
    fn request_leave(&mut self, mode: StartMode, ctx: &mut NodeContext, panels: Panels) {
        if self.play.is_some() {
            self.stop("Stopped");
        }
        if !self.doc.is_dirty() {
            self.leave(mode, ctx);
            return;
        }
        self.quit_armed = false;
        self.pending_open = None;
        self.pending_leave = Some(mode);
        let tree = ctx.tree();
        if let Some(t) = node_mut::<Toolbar>(tree, panels.toolbar).cloned() {
            t.set_dialog_leave(tree, &self.file_name());
            t.show_dialog(tree, true);
        }
        self.status = "Unsaved changes: save them before closing the game?".into();
    }

    /// Replace the editor with the start screen (a scene change: the
    /// editor's nodes, and its document, are dropped).
    fn leave(&mut self, mode: StartMode, ctx: &mut NodeContext) {
        let store = self
            .storage
            .clone()
            .unwrap_or_else(crate::recent::editor_storage);
        let status = match &self.project {
            Some((_, name)) => format!("Closed {name}"),
            None => String::new(),
        };
        let screen = StartScreen::new(self.doc.shared_classes(), store)
            .with_mode(mode)
            .with_status(status);
        ctx.change_scene(SceneChange::build(
            move |tree: &mut NodeTree, _: &SceneLibrary| -> Result<NodeId, SceneError> {
                Ok(start::build_start_into(tree, screen))
            },
        ));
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
        self.play_scene(rendering, false);
    }

    /// Start Play on the game's main scene (F5, the Play button) or, with
    /// `current` or outside a project, on the open scene (F6). Scripts
    /// run with the script view's text, saved or not; the Output panel
    /// is cleared.
    pub fn play_scene(
        &mut self,
        rendering: &mut dyn ember_servers::RenderingServer,
        current: bool,
    ) {
        if self.play.is_some() {
            return;
        }
        self.doc.end_stroke();
        self.last_cell = None;
        self.hover = None;
        self.quit_armed = false;
        self.placing = None;
        self.output.clear();
        let unsaved: std::collections::HashMap<String, String> = self
            .scripts
            .iter()
            .filter(|s| s.is_dirty())
            .map(|s| (s.path.clone(), s.text.clone()))
            .collect();
        let main = if current { None } else { self.main_scene() };
        let canvas = game_canvas(self.viewport, &self.layout);
        let rendering = &mut ember_servers::Canvas::new(rendering, canvas);
        let started = match &main {
            Some(rel) => {
                let (dir, _) = self.project.clone().expect("a main scene has a project");
                AssetServer::new(&dir)
                    .map_err(|e| crate::EditorError::Io(e.to_string()))
                    .and_then(|assets| {
                        Document::open_with(dir.join(rel), self.doc.shared_classes(), assets)
                    })
                    .and_then(|doc| {
                        PlaySession::start_with(&doc, self.action_map.as_ref(), rendering, unsaved)
                    })
            }
            None => {
                PlaySession::start_with(&self.doc, self.action_map.as_ref(), rendering, unsaved)
            }
        };
        match started {
            Ok(mut play) => {
                self.output.extend(play.take_output());
                if self
                    .output
                    .iter()
                    .any(|l| matches!(l, OutputLine::Error(_)))
                {
                    self.show_output = true;
                }
                self.play = Some(play);
                self.status = match &main {
                    Some(rel) => format!("Playing the game from {rel} — F5 or Escape to stop"),
                    None => "Playing this scene — F6 or Escape to stop".into(),
                };
                self.playing_scene = main;
            }
            Err(e) => {
                self.output
                    .push(OutputLine::Error(format!("Cannot play: {e}")));
                self.show_output = true;
                self.status = format!("Cannot play: {e}");
            }
        }
        self.inspector_stale = true;
    }

    /// Export the game for `target` (File > Export), saving the scene
    /// and scripts first; the Output panel says where it went.
    pub fn export(&mut self, target: crate::export::Target) {
        let Some((dir, _)) = self.project.clone() else {
            self.status = "Export needs a game (File > Open Game…)".into();
            return;
        };
        if self.doc.is_dirty() && !self.save() {
            return;
        }
        let dirty: Vec<usize> = (0..self.scripts.len())
            .filter(|&i| self.scripts[i].is_dirty())
            .collect();
        for i in dirty {
            let s = &mut self.scripts[i];
            if let Err(e) = write_file(&dir.join(&s.path), s.text.as_bytes()) {
                self.status = format!("Cannot export: {}: {e}", s.path);
                return;
            }
            s.saved = s.text.clone();
        }
        let Some(players) = crate::export::player_dir() else {
            self.status = "Cannot find the players next to the editor".into();
            return;
        };
        let label = target.label();
        match crate::export::export(&dir, target, &players) {
            Ok(done) => {
                self.status = format!(
                    "Exported for {label}: {} ({} files)",
                    done.dir.display(),
                    done.files
                );
                self.output.push(OutputLine::Print(format!(
                    "Exported for {label} to {}: {}",
                    done.dir.display(),
                    done.run
                )));
                self.files_stale = true;
            }
            Err(e) => {
                self.status = format!("Cannot export for {label}: {e}");
                self.output.push(OutputLine::Error(self.status.clone()));
                self.show_output = true;
            }
        }
    }

    /// The game's main scene (project-relative), when it is not the open
    /// one: F5 plays it.
    pub fn main_scene(&self) -> Option<String> {
        let (dir, _) = self.project.as_ref()?;
        let text = std::fs::read_to_string(dir.join(ember_assets::project::PROJECT_FILE)).ok()?;
        let main = Project::from_ron(&text).ok()?.main_scene;
        let open = self
            .doc
            .path()
            .and_then(|p| p.strip_prefix(dir).ok().map(|r| r.to_path_buf()));
        let open = open.map(|p| p.to_string_lossy().replace('\\', "/"));
        (open.as_deref() != Some(main.as_str()) && dir.join(&main).is_file()).then_some(main)
    }

    /// Stop Play: drop the play tree; the document is as it was.
    pub fn stop(&mut self, why: &str) {
        self.play_script = false;
        if let Some(mut play) = self.play.take() {
            self.output.extend(play.take_output());
            self.status = why.to_string();
            self.inspector_stale = true;
            self.playing_scene = None;
        }
    }

    /// The Script tab while playing (U2). A request for the Script tab
    /// (or one of its files) opens it, the Game tab or Escape goes back
    /// to the game. While it is open the game holds, the panels hear
    /// the keys, and Ctrl+S saves and reloads the script; going back to
    /// the game reloads what every open script holds, saved or not, as
    /// Play does when it starts. `true` when this frame was the Script
    /// tab's (the caller skips the game's frame).
    fn script_while_playing(
        &mut self,
        ctx: &mut NodeContext,
        toggle: bool,
        escape: bool,
        quit: bool,
    ) -> bool {
        use EditorCommand as C;
        let has_scripts = !self.scripts.is_empty();
        let to_script = self.pending.iter().any(|r| match r {
            Request::Command(C::OpenScriptFile(_) | C::OpenScriptAt(..)) => true,
            Request::Command(C::ViewScript | C::ScriptTab(_)) => has_scripts,
            _ => false,
        });
        if to_script && !self.play_script {
            self.play_script = true;
            self.inspector_stale = true;
        }
        if !self.play_script {
            return false;
        }
        let back = escape || self.pending.contains(&Request::Command(C::ViewGame));
        if toggle || quit || back || ctx.input().close_requested {
            self.store_script_text(ctx.tree());
            self.play_script = false;
            self.push_scripts_to_play(true);
            if back {
                self.status = "Playing — F5 or Escape to stop".into();
                self.pending.clear();
                return true;
            }
            // Stop (and Quit) go on as from the game.
            return false;
        }
        for request in std::mem::take(&mut self.pending) {
            if let Request::Command(
                c @ (C::ViewScript | C::ScriptTab(_) | C::OpenScriptFile(_) | C::OpenScriptAt(..)),
            ) = request
            {
                self.script_command(c, ctx);
            }
        }
        let input = ctx.input().clone();
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let ctrl = down(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let pressed = |k| input.is_key_pressed(k);
        let Some(panels) = self.panels else {
            return true;
        };
        let tree = ctx.tree();
        self.store_script_text(tree);
        self.check_script(tree);
        let code = panel_of::<ScriptPanel>(tree, panels.script).map(|v| (v.editor, v.find));
        if let Some((editor, find)) = code {
            if let Some(e) = node_mut::<TextEdit>(tree, editor) {
                if ctrl && pressed(Key::Z) && !shift {
                    e.undo();
                }
                if ctrl && (pressed(Key::Y) || (pressed(Key::Z) && shift)) {
                    e.redo();
                }
            }
            if ctrl
                && pressed(Key::F)
                && let Some(r) = node_mut::<UiRoot>(tree, panels.ui_root)
            {
                r.request_focus(Some(find));
            }
        }
        if ctrl && pressed(Key::S) && self.save_script(tree) {
            self.push_scripts_to_play(false);
            if !self.script_error.is_empty() {
                self.show_output = true;
            }
        }
        true
    }

    /// Give the running game the open scripts' texts (the unsaved ones;
    /// the saved ones from their files) and reload what changed.
    fn push_scripts_to_play(&mut self, quiet_status: bool) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        for s in &self.scripts {
            play.set_script_text(&s.path, s.is_dirty().then(|| s.text.clone()));
        }
        play.reload_scripts();
        let lines = play.take_output();
        if lines.iter().any(|l| matches!(l, OutputLine::Error(_))) {
            self.show_output = true;
        }
        let reloaded = lines.iter().any(|l| matches!(l, OutputLine::Info(_)));
        self.output.extend(lines);
        if reloaded && !quiet_status {
            self.status = format!("{} — reloaded into the game", self.status);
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
        // The game lays out and centres its camera on its own canvas,
        // not the editor's window.
        let canvas = game_canvas(self.viewport, &self.layout);
        let step = play.frame(
            dt,
            &mut ember_servers::Canvas::new(rendering, canvas),
            self.doc.classes(),
        );
        let scene = play.watch(dt, rendering);
        let lines = play.take_output();
        if lines.iter().any(|l| matches!(l, OutputLine::Error(_))) {
            self.show_output = true;
        }
        self.output.extend(lines);
        if self.output.len() > output::OUTPUT_KEEP {
            let extra = self.output.len() - output::OUTPUT_KEEP;
            self.output.drain(..extra);
        }
        if let PlayStep::Failed(e) = &step {
            self.output.push(OutputLine::Error(e.clone()));
            self.show_output = true;
        }
        match step {
            PlayStep::Running => {}
            PlayStep::Quit => return self.stop("The game quit: stopped"),
            PlayStep::Failed(e) => return self.stop(&format!("Play stopped: {e}")),
        }
        if let Some(scene) = scene {
            self.restart_play(rendering, &scene);
        }
    }

    /// Hot reload of a scene (U2): `scene` changed on disk while
    /// playing, and a running tree can't take it, so Play starts again
    /// from the files, its output kept. Playing the open scene (F6),
    /// the editor's copy of it is what plays: its own file changing
    /// outside restarts nothing.
    fn restart_play(&mut self, rendering: &mut dyn ember_servers::RenderingServer, scene: &str) {
        let current = self.playing_scene.is_none();
        let own_file = self
            .doc
            .path()
            .is_some_and(|p| p.display().to_string() == scene);
        if current && own_file {
            self.status = format!("{scene} changed outside: Play runs the editor's copy");
            return;
        }
        let kept = std::mem::take(&mut self.output);
        self.play = None;
        self.play_scene(rendering, current);
        let new = std::mem::replace(&mut self.output, kept);
        self.output.push(OutputLine::Info(format!(
            "{} changed: Play restarted",
            self.files_root()
                .and_then(|r| std::path::Path::new(scene).strip_prefix(r).ok())
                .map_or_else(|| scene.to_string(), |p| p.display().to_string())
        )));
        self.output.extend(new);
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
        self.also.clear();
        if self.selected != id {
            self.doc.end_stroke();
            self.selected = id;
            self.inspector_stale = true;
            self.hover = None;
            self.last_cell = None;
            self.keep_tile();
        }
    }

    /// Every selected node, the primary one first.
    pub fn selection(&self) -> Vec<NodeId> {
        self.selected
            .into_iter()
            .chain(self.also.iter().copied())
            .filter(|&id| self.doc.is_live(id))
            .collect()
    }

    /// Shift-click: add `id` to the selection, or take it out.
    pub fn toggle_selected(&mut self, id: NodeId) {
        if self.selected.is_none() {
            self.select(Some(id));
        } else if self.selected == Some(id) {
            let next = (!self.also.is_empty()).then(|| self.also.remove(0));
            let rest = std::mem::take(&mut self.also);
            self.select(next);
            self.also = rest;
        } else if let Some(i) = self.also.iter().position(|&a| a == id) {
            self.also.remove(i);
        } else {
            self.also.push(id);
        }
        self.inspector_stale = true;
        let n = self.selection().len();
        self.status = if n > 1 {
            format!("{n} nodes selected: drag to move them together")
        } else {
            "Edit a value, then press Enter".into()
        };
    }

    /// Choose what dragging the selection does.
    pub fn set_mode(&mut self, mode: gizmo::Mode) {
        self.mode = mode;
        self.status = format!("{}: drag the selection or its handles", mode.label());
    }

    /// What a script declares (exports, signals, functions), read once
    /// per change of its file.
    pub fn script_info(&mut self, path: &str) -> Result<ember_script::ScriptInfo, String> {
        let root = self
            .files_root()
            .ok_or_else(|| "no project folder".to_string())?;
        let file = root.join(path);
        let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if let Some((at, info)) = self.script_infos.get(path)
            && *at == stamp
        {
            return info.clone();
        }
        let info = ember_script::LuaHost::new(move |p| std::fs::read_to_string(root.join(p)).ok())
            .map(|h| h.with_print(|_| {}).with_time_limit(CHECK_LIMIT))
            .map_err(|e| e.to_string())
            .and_then(|host| host.describe(path));
        self.script_infos
            .insert(path.to_string(), (stamp, info.clone()));
        info
    }

    /// A node's path in the scene, as connections write it.
    pub fn node_path(&self, id: NodeId) -> String {
        let tree = self.doc.tree();
        let root = self.doc.root();
        let mut names = Vec::new();
        let mut at = id;
        while at != root {
            let Some(n) = tree.get(at) else { break };
            names.push(n.name().to_string());
            match tree.parent(at) {
                Some(p) => at = p,
                None => break,
            }
        }
        if names.is_empty() {
            ".".into()
        } else {
            names.reverse();
            names.join("/")
        }
    }

    /// The signals `id` can emit: its class's own, then its script's.
    pub fn signals_of(&mut self, id: NodeId) -> Vec<String> {
        let class = self.doc.class_of(id).unwrap_or("");
        let mut out: Vec<String> = BUILTIN_SIGNALS
            .iter()
            .filter(|(c, _)| *c == class)
            .flat_map(|(_, s)| s.iter().map(|s| s.to_string()))
            .collect();
        if let Some(path) = self.doc.script_of(id).map(|s| s.path.clone())
            && let Ok(info) = self.script_info(&path)
        {
            out.extend(info.signals);
        }
        out
    }

    /// What the inspector shows for the selection beyond its
    /// properties (E4).
    fn extras(&mut self) -> inspector::Extras {
        let Some(id) = self.selected.filter(|&id| self.doc.is_live(id)) else {
            return inspector::Extras::default();
        };
        let overridden = self.doc.overrides(id).into_iter().map(|(k, _)| k).collect();
        let script = self.doc.script_of(id).cloned().map(|s| {
            let info = self.script_info(&s.path);
            let mut exports: Vec<(String, Variant, bool)> = Vec::new();
            let error = match &info {
                Ok(info) => {
                    for (k, default) in &info.exports {
                        let set = s.overrides.get(k);
                        exports.push((k.clone(), set.unwrap_or(default).clone(), set.is_some()));
                    }
                    None
                }
                Err(e) => Some(e.lines().next().unwrap_or("").chars().take(60).collect()),
            };
            for (k, v) in &s.overrides {
                if !exports.iter().any(|(e, _, _)| e == k) {
                    exports.push((k.clone(), v.clone(), true));
                }
            }
            inspector::ScriptView {
                path: s.path.clone(),
                exports,
                error,
            }
        });
        let mut signals: Vec<(String, Vec<(usize, String)>)> = self
            .signals_of(id)
            .into_iter()
            .map(|s| (s, Vec::new()))
            .collect();
        let mut incoming = Vec::new();
        let connections = self.doc.connections().to_vec();
        for (i, c) in connections.iter().enumerate() {
            if c.from == id {
                let text = format!("→ {}.{}", self.node_path(c.to), c.method);
                match signals.iter_mut().find(|(s, _)| *s == c.signal) {
                    Some((_, list)) => list.push((i, text)),
                    None => signals.push((c.signal.clone(), vec![(i, text)])),
                }
            }
            if c.to == id {
                incoming.push((
                    i,
                    format!("{}.{} → {}", self.node_path(c.from), c.signal, c.method),
                ));
            }
        }
        inspector::Extras {
            overridden,
            editable: !self.doc.is_locked(id),
            script,
            groups: self.doc.tree().groups_of(id).to_vec(),
            signals,
            incoming,
        }
    }

    /// Apply one of the inspector's E4 requests on the selection.
    fn node_extra(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        let Some(id) = self.selected.filter(|&id| self.doc.is_live(id)) else {
            self.status = "Select a node first".into();
            return;
        };
        self.inspector_stale = true;
        match command {
            C::ResetOverride(key) => {
                let r = self.doc.reset_override(id, key);
                self.report(&format!("{key} follows its scene again"), r);
            }
            C::Pick(what) => {
                let Some(root) = self.files_root() else {
                    self.status = "No project folder to pick from".into();
                    return;
                };
                let kind = match &what {
                    inspector::PickFor::Property(key) => inspector::RESOURCE_KEYS
                        .iter()
                        .find(|(k, _)| k == key)
                        .map(|(_, kind)| *kind),
                    inspector::PickFor::Script => Some(FileKind::Script),
                };
                let Some(kind) = kind else { return };
                let files = ProjectFiles::new(&root);
                let mut items: Vec<String> = files
                    .list(&crate::files::all_folders(&root))
                    .into_iter()
                    .filter(|e| e.kind == kind)
                    .map(|e| e.rel)
                    .collect();
                let title = match &what {
                    inspector::PickFor::Property(key) => format!("Choose the {key}"),
                    inspector::PickFor::Script => {
                        items.insert(0, inspector::NEW_SCRIPT.to_string());
                        "Choose a script".to_string()
                    }
                };
                if items.is_empty() {
                    self.status = format!("No {} in the project: Import one first", kind.label());
                    return;
                }
                if let Some(p) = self.panels {
                    let layout = self.layout;
                    with_panel::<Inspector>(ctx, p.inspector, |i, ctx| {
                        i.open_picker(ctx, &layout, what, &title, items)
                    });
                }
            }
            C::SetResource(key, rel) => {
                let r = self
                    .doc
                    .set_property(id, key, &Variant::String(rel.clone()));
                self.doc.resolve_tile_sets();
                self.report(&format!("{key}: {rel}"), r);
            }
            C::SetScript(path) => {
                let r = self.doc.set_script(id, path.as_deref());
                match path {
                    Some(p) => self.report(&format!("Attached {p}"), r),
                    None => self.report("Script detached", r),
                }
            }
            C::NewScriptForSelection => {
                let Some(files) = self.files_root().map(ProjectFiles::new) else {
                    self.status = "No project folder".into();
                    return;
                };
                let base: String = self
                    .doc
                    .tree()
                    .get(id)
                    .map(|n| n.name().to_string())
                    .unwrap_or_default()
                    .chars()
                    .enumerate()
                    .flat_map(|(i, c)| {
                        let sep = (i > 0 && c.is_uppercase()).then_some('_');
                        sep.into_iter().chain(c.to_lowercase())
                    })
                    .filter(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let base = if base.is_empty() {
                    "node".to_string()
                } else {
                    base
                };
                let made = (1..100).find_map(|n| {
                    let name = if n == 1 {
                        base.clone()
                    } else {
                        format!("{base}_{n}")
                    };
                    files.new_script("scripts", &name).ok()
                });
                match made {
                    Some(rel) => {
                        self.files_stale = true;
                        let r = self.doc.set_script(id, Some(&rel));
                        self.report(&format!("Created and attached {rel}"), r);
                    }
                    None => self.status = "Cannot create a script in scripts/".into(),
                }
            }
            C::OpenScript => {
                let Some(path) = self.doc.script_of(id).map(|s| s.path.clone()) else {
                    return;
                };
                self.open_script(&path, ctx);
            }
            C::SetExport { key, text } => {
                let r = match text {
                    None => self.doc.set_script_export(id, &key, None),
                    Some(text) => {
                        let current = self
                            .extras()
                            .script
                            .and_then(|s| s.exports.into_iter().find(|(k, _, _)| *k == key))
                            .map(|(_, v, _)| v)
                            .unwrap_or(Variant::String(String::new()));
                        match crate::value::parse_like(&current, &text) {
                            Ok(v) => self.doc.set_script_export(id, &key, Some(v)),
                            Err(expected) => Err(crate::EditorError::BadValue {
                                key: key.clone(),
                                expected,
                            }),
                        }
                    }
                };
                self.report(&format!("Set {key}"), r);
            }
            C::Group { name, add } => {
                let r = self.doc.set_group(id, &name, add);
                let name = name.trim();
                if add {
                    self.report(&format!("Added to {name}"), r);
                } else {
                    self.report(&format!("Taken out of {name}"), r);
                }
            }
            C::StartConnect(signal) => {
                let targets: Vec<(NodeId, String, Vec<String>)> = self
                    .doc
                    .outline()
                    .into_iter()
                    .filter_map(|row| {
                        let path = self.doc.script_of(row.id)?.path.clone();
                        Some((row.id, path))
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|(node, script)| {
                        let mut functions = self
                            .script_info(&script)
                            .map(|i| i.functions)
                            .unwrap_or_default();
                        // Handlers first: `on_…`, then the rest.
                        functions.sort_by_key(|f| (!f.starts_with("on_"), f.clone()));
                        (node, self.node_path(node), functions)
                    })
                    .collect();
                if targets.is_empty() {
                    self.status = "No node has a script to call: attach one first".into();
                    return;
                }
                // The selection first, when it has a script.
                let target = targets.iter().position(|(n, _, _)| *n == id).unwrap_or(0);
                let form = inspector::ConnectForm {
                    signal,
                    targets,
                    target,
                    method: 0,
                };
                if let Some(p) = self.panels {
                    let layout = self.layout;
                    with_panel::<Inspector>(ctx, p.inspector, |i, ctx| {
                        i.open_connect(ctx, &layout, form)
                    });
                }
            }
            C::Connect { signal, to, method } => {
                let r = self.doc.connect(id, &signal, to, &method);
                let target = self.node_path(to);
                self.report(&format!("Connected {signal} → {target}.{method}"), r);
            }
            C::Disconnect(index) => {
                let r = self.doc.disconnect(index);
                self.report("Disconnected", r);
            }
            _ => {}
        }
    }

    /// Load the draft's sheet texture (after opening, or a new path).
    fn load_sprite_texture(&mut self, rendering: &mut dyn ember_servers::RenderingServer) {
        let root = self.files_root();
        let Some(d) = self.sprites.as_mut() else {
            return;
        };
        d.texture = None;
        d.texture_handle = None;
        if d.frames.texture.is_empty() {
            return;
        }
        let Some(root) = root else { return };
        let loaded = AssetServer::new(&root)
            .map_err(|e| e.to_string())
            .and_then(|assets| {
                assets
                    .texture(&d.frames.texture, rendering)
                    .map_err(|e| e.to_string())
            });
        match loaded {
            Ok(handle) => {
                let t = handle.get();
                rendering.set_texture_filter(t.id, d.frames.filter);
                d.texture = Some((t.id, Vec2::new(t.width as f32, t.height as f32)));
                drop(t);
                d.texture_handle = Some(handle);
            }
            Err(e) => d.note = format!("Cannot load {}: {e}", d.frames.texture),
        }
    }

    /// Change the open sheet with `f`: one undo step when it changed;
    /// refused (with a note) when the result is not a valid sheet.
    fn edit_sprites(&mut self, f: impl FnOnce(&mut SpriteDraft) -> Result<String, String>) {
        let Some(d) = self.sprites.as_mut() else {
            return;
        };
        let before = (d.frames.clone(), d.clip);
        match f(d) {
            Ok(note) => {
                // A clip may be empty while its frames are being picked:
                // saving refuses it.
                let mut probe = d.frames.clone();
                for c in probe.clips.iter_mut().filter(|c| c.frames.is_empty()) {
                    c.frames.push(0);
                }
                if let Err(e) = probe.validate() {
                    (d.frames, d.clip) = before;
                    d.note = match e {
                        ember_scene::SceneError::Parse(m) => m,
                        e => e.to_string(),
                    };
                    return;
                }
                if (d.frames.clone(), d.clip) != before && d.frames != before.0 {
                    d.undo.push(before);
                    d.redo.clear();
                }
                d.note = note;
            }
            Err(e) => {
                (d.frames, d.clip) = before;
                d.note = e;
            }
        }
    }

    fn sprite_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        use sprite_view::SpriteField as F;
        match command {
            C::ViewSprites => {
                if self.sprites.is_some() {
                    self.sprite_view = true;
                    self.tile_view = false;
                }
            }
            C::OpenSpritesFile(path) => {
                if let Some(d) = &self.sprites {
                    if d.path == path {
                        self.sprite_view = true;
                        self.tile_view = false;
                        return;
                    }
                    if d.is_dirty() && !self.sprite_close_armed {
                        self.sprite_close_armed = true;
                        self.status = format!(
                            "{} has unsaved changes: save it, or open {path} again to drop them",
                            d.path
                        );
                        return;
                    }
                }
                let Some(root) = self.files_root() else {
                    return;
                };
                let read = std::fs::read_to_string(root.join(&path))
                    .map_err(|e| e.to_string())
                    .and_then(|text| {
                        SpriteFrames::from_ron(&text)
                            .map(|f| (text, f))
                            .map_err(|e| e.to_string())
                    });
                match read {
                    Ok((text, frames)) => {
                        self.sprites = Some(SpriteDraft {
                            path: path.clone(),
                            text,
                            saved: frames.clone(),
                            clip: (!frames.clips.is_empty()).then_some(0),
                            frames,
                            undo: Vec::new(),
                            redo: Vec::new(),
                            texture: None,
                            texture_handle: None,
                            note: String::new(),
                            time: 0.0,
                        });
                        self.load_sprite_texture(ctx.render());
                        self.sprite_view = true;
                        self.tile_view = false;
                        self.status = format!("Opened {path}");
                    }
                    Err(e) => self.status = format!("Cannot open {path}: {e}"),
                }
            }
            C::CloseSprites => {
                let Some(d) = &self.sprites else { return };
                if d.is_dirty() && !self.sprite_close_armed {
                    self.sprite_close_armed = true;
                    self.status = format!("{} has unsaved changes: × again to drop them", d.path);
                    return;
                }
                self.status = format!("Closed {}", d.path);
                self.sprites = None;
                self.sprite_view = false;
            }
            C::SaveSprites => {
                let Some(root) = self.files_root() else {
                    return;
                };
                let Some(d) = self.sprites.as_mut() else {
                    return;
                };
                if let Some(c) = d.frames.clips.iter().find(|c| c.frames.is_empty()) {
                    d.note = format!("Clip {} has no frames: click some on the sheet", c.name);
                    self.status = format!("Cannot save {}: {}", d.path, d.note);
                    return;
                }
                let text = crate::sprites::write_sprites(&d.text, &d.saved, &d.frames);
                if let Err(e) = write_file(&root.join(&d.path), text.as_bytes()) {
                    self.status = format!("Cannot save {}: {e}", d.path);
                    return;
                }
                d.text = text;
                d.saved = d.frames.clone();
                let path = d.path.clone();
                // Sprites in the open scene read the sheet again.
                match self.doc.path().map(Path::to_path_buf) {
                    Some(scene) if !self.doc.is_dirty() => {
                        self.open_scene(scene, ctx);
                        self.sprite_view = true;
                        self.status = format!("Saved {path}");
                    }
                    _ => {
                        self.status =
                            format!("Saved {path}: reopen the scene to see it on its sprites")
                    }
                }
            }
            C::UndoSprites | C::RedoSprites => {
                let Some(d) = self.sprites.as_mut() else {
                    return;
                };
                let (from, to) = if command == C::UndoSprites {
                    (&mut d.undo, &mut d.redo)
                } else {
                    (&mut d.redo, &mut d.undo)
                };
                if let Some(state) = from.pop() {
                    to.push((d.frames.clone(), d.clip));
                    (d.frames, d.clip) = state;
                    d.note.clear();
                }
                let texture = d.frames.texture.clone();
                if d.texture.is_some() != !texture.is_empty() || d.texture_handle.is_none() {
                    self.load_sprite_texture(ctx.render());
                }
            }
            C::SpriteEdit(field, text) => {
                let text = text.trim().to_string();
                let number = |text: &str, what: &str, min: f32| -> Result<f32, String> {
                    text.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= min)
                        .ok_or_else(|| format!("{what}: a number of pixels, {min} or more"))
                };
                let reload = field == F::Texture;
                self.edit_sprites(|d| {
                    let f = &mut d.frames;
                    let clip = d.clip.and_then(|i| f.clips.get_mut(i));
                    match (field, clip) {
                        (F::Texture, _) => {
                            f.texture = text.clone();
                            Ok(format!("Texture: {text}"))
                        }
                        (F::FrameW, _) => {
                            f.frame_size.x = number(&text, "Frame width", 1.0)?;
                            Ok(String::new())
                        }
                        (F::FrameH, _) => {
                            f.frame_size.y = number(&text, "Frame height", 1.0)?;
                            Ok(String::new())
                        }
                        (F::Columns, _) => {
                            f.columns = text
                                .parse::<u32>()
                                .ok()
                                .filter(|n| *n >= 1)
                                .ok_or("Columns: a whole number, 1 or more")?;
                            Ok(String::new())
                        }
                        (F::Spacing, _) => {
                            f.spacing = number(&text, "Spacing", 0.0)?;
                            Ok(String::new())
                        }
                        (F::Margin, _) => {
                            f.margin = number(&text, "Margin", 0.0)?;
                            Ok(String::new())
                        }
                        (F::NewClip, _) => {
                            if text.is_empty() || text.chars().any(char::is_whitespace) {
                                return Err("A clip's name has no spaces, like run_fast".into());
                            }
                            if f.clips.iter().any(|c| c.name == text) {
                                return Err(format!("There is already a clip {text}"));
                            }
                            f.clips.push(ember_scene::SpriteClip::new(
                                &text,
                                Vec::<u32>::new(),
                                8.0,
                            ));
                            d.clip = Some(f.clips.len() - 1);
                            Ok(format!("Added {text}: click its frames on the sheet"))
                        }
                        (_, None) => Err("Select a clip first".into()),
                        (F::ClipName, Some(c)) => {
                            if text.is_empty() || text.chars().any(char::is_whitespace) {
                                return Err("A clip's name has no spaces, like run_fast".into());
                            }
                            let name = text.clone();
                            c.name = name.clone();
                            let dupes = f.clips.iter().filter(|c| c.name == name).count();
                            if dupes > 1 {
                                return Err(format!("There is already a clip {name}"));
                            }
                            Ok(format!(
                                "Renamed to {name}: scripts that play the old name need it too"
                            ))
                        }
                        (F::ClipFps, Some(c)) => {
                            c.fps = number(&text, "FPS", 0.01)?;
                            Ok(String::new())
                        }
                        (F::ClipFrames, Some(c)) => {
                            c.frames = crate::sprites::parse_frames(&text)?;
                            Ok(String::new())
                        }
                    }
                });
                if reload {
                    self.load_sprite_texture(ctx.render());
                }
            }
            C::ToggleSpriteFilter => {
                self.edit_sprites(|d| {
                    use ember_servers::TextureFilter as T;
                    d.frames.filter = match d.frames.filter {
                        T::Nearest => T::Linear,
                        T::Linear => T::Nearest,
                    };
                    Ok(String::new())
                });
                if let Some((id, _)) = self.sprites.as_ref().and_then(|d| d.texture) {
                    let filter = self
                        .sprites
                        .as_ref()
                        .map(|d| d.frames.filter)
                        .unwrap_or_default();
                    ctx.render().set_texture_filter(id, filter);
                }
            }
            C::SelectClip(i) => {
                if let Some(d) = self.sprites.as_mut() {
                    d.clip = (i < d.frames.clips.len()).then_some(i);
                    d.time = 0.0;
                    d.note.clear();
                }
            }
            C::RemoveClip => self.edit_sprites(|d| {
                let i = d.clip.ok_or("Select a clip first")?;
                let gone = d.frames.clips.remove(i);
                d.clip = if d.frames.clips.is_empty() {
                    None
                } else {
                    Some(i.min(d.frames.clips.len() - 1))
                };
                Ok(format!("Removed {}", gone.name))
            }),
            C::ToggleClipLoop => self.edit_sprites(|d| {
                let c = d
                    .clip
                    .and_then(|i| d.frames.clips.get_mut(i))
                    .ok_or("Select a clip first")?;
                c.looping = !c.looping;
                Ok(String::new())
            }),
            C::ClearClipFrames => self.edit_sprites(|d| {
                let c = d
                    .clip
                    .and_then(|i| d.frames.clips.get_mut(i))
                    .ok_or("Select a clip first")?;
                c.frames.clear();
                Ok("Click frames on the sheet to add them".into())
            }),
            C::PickFrame(n) => self.edit_sprites(|d| {
                let c = d
                    .clip
                    .and_then(|i| d.frames.clips.get_mut(i))
                    .ok_or("Add a clip first, then click its frames")?;
                c.frames.push(n);
                Ok(format!(
                    "{}: frames {}",
                    c.name,
                    crate::sprites::frames_text(&c.frames)
                ))
            }),
            _ => {}
        }
    }

    /// Load the draft's atlas texture (after opening, or a new path).
    fn load_tile_texture(&mut self, rendering: &mut dyn ember_servers::RenderingServer) {
        let root = self.files_root();
        let Some(d) = self.tiles.as_mut() else {
            return;
        };
        d.texture = None;
        d.texture_handle = None;
        if d.set.texture.is_empty() {
            return;
        }
        let Some(root) = root else { return };
        let loaded = AssetServer::new(&root)
            .map_err(|e| e.to_string())
            .and_then(|assets| {
                assets
                    .texture(&d.set.texture, rendering)
                    .map_err(|e| e.to_string())
            });
        match loaded {
            Ok(handle) => {
                let t = handle.get();
                rendering.set_texture_filter(t.id, d.set.filter);
                d.texture = Some((t.id, Vec2::new(t.width as f32, t.height as f32)));
                drop(t);
                d.texture_handle = Some(handle);
            }
            Err(e) => d.note = format!("Cannot load {}: {e}", d.set.texture),
        }
    }

    /// Change the open tile set with `f`: one undo step when the set
    /// changed; refused (with a note) when the result is not valid.
    fn edit_tiles(&mut self, f: impl FnOnce(&mut TileDraft) -> Result<String, String>) {
        let Some(d) = self.tiles.as_mut() else {
            return;
        };
        let before: TileState = (d.set.clone(), d.tile, d.slot);
        let result = f(d).and_then(|note| match d.set.validate() {
            Ok(()) => Ok(note),
            Err(ember_scene::SceneError::Parse(m)) => Err(m),
            Err(e) => Err(e.to_string()),
        });
        match result {
            Ok(note) => {
                if d.set != before.0 {
                    d.undo.push(before);
                    d.redo.clear();
                }
                d.note = note;
            }
            Err(e) => {
                (d.set, d.tile, d.slot) = before;
                d.note = e;
            }
        }
    }

    fn tile_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        use tile_view::TileField as F;

        /// Put `symbol` in the selected autotile slot, then move to the
        /// next slot (none after the last).
        fn fill_slot(d: &mut TileDraft, symbol: char) -> Result<String, String> {
            let slot = d.slot.ok_or("Select an autotile slot first")?;
            let rule = d
                .set
                .autotile
                .as_mut()
                .ok_or("This tile set has no autotile")?;
            rule.edges[slot] = symbol;
            d.slot = (slot + 1 < 16).then_some(slot + 1);
            Ok(format!("Slot {slot}: {symbol}"))
        }

        match command {
            C::ViewTiles => {
                if self.tiles.is_some() {
                    self.tile_view = true;
                    self.sprite_view = false;
                }
            }
            C::OpenTilesFile(path) => {
                if let Some(d) = &self.tiles {
                    if d.path == path {
                        self.tile_view = true;
                        self.sprite_view = false;
                        return;
                    }
                    if d.is_dirty() && !self.tile_close_armed {
                        self.tile_close_armed = true;
                        self.status = format!(
                            "{} has unsaved changes: save it, or open {path} again to drop them",
                            d.path
                        );
                        return;
                    }
                }
                let Some(root) = self.files_root() else {
                    return;
                };
                let read = std::fs::read_to_string(root.join(&path))
                    .map_err(|e| e.to_string())
                    .and_then(|text| {
                        TileSet::from_ron(&text)
                            .map(|set| (text, set))
                            .map_err(|e| e.to_string())
                    });
                match read {
                    Ok((text, set)) => {
                        self.tiles = Some(TileDraft {
                            path: path.clone(),
                            text,
                            saved: set.clone(),
                            tile: (!set.tiles.is_empty()).then_some(0),
                            slot: None,
                            set,
                            undo: Vec::new(),
                            redo: Vec::new(),
                            texture: None,
                            texture_handle: None,
                            note: String::new(),
                        });
                        self.load_tile_texture(ctx.render());
                        self.tile_view = true;
                        self.sprite_view = false;
                        self.status = format!("Opened {path}");
                    }
                    Err(e) => self.status = format!("Cannot open {path}: {e}"),
                }
            }
            C::CloseTiles => {
                let Some(d) = &self.tiles else { return };
                if d.is_dirty() && !self.tile_close_armed {
                    self.tile_close_armed = true;
                    self.status = format!("{} has unsaved changes: × again to drop them", d.path);
                    return;
                }
                self.status = format!("Closed {}", d.path);
                self.tiles = None;
                self.tile_view = false;
            }
            C::SaveTiles => {
                let Some(root) = self.files_root() else {
                    return;
                };
                let Some(d) = self.tiles.as_mut() else {
                    return;
                };
                let text = crate::tilesets::write_tileset(&d.text, &d.saved, &d.set);
                if let Err(e) = write_file(&root.join(&d.path), text.as_bytes()) {
                    self.status = format!("Cannot save {}: {e}", d.path);
                    return;
                }
                d.text = text;
                d.saved = d.set.clone();
                let path = d.path.clone();
                // Maps in the open scene read the set again.
                match self.doc.path().map(Path::to_path_buf) {
                    Some(scene) if !self.doc.is_dirty() => {
                        self.open_scene(scene, ctx);
                        self.tile_view = true;
                        self.status = format!("Saved {path}");
                    }
                    _ => {
                        self.status =
                            format!("Saved {path}: reopen the scene to see it on its maps")
                    }
                }
            }
            C::UndoTiles | C::RedoTiles => {
                let Some(d) = self.tiles.as_mut() else {
                    return;
                };
                let was = d.set.texture.clone();
                let (from, to) = if command == C::UndoTiles {
                    (&mut d.undo, &mut d.redo)
                } else {
                    (&mut d.redo, &mut d.undo)
                };
                if let Some(state) = from.pop() {
                    to.push((d.set.clone(), d.tile, d.slot));
                    (d.set, d.tile, d.slot) = state;
                    d.note.clear();
                }
                let (moved, filter, id) = (d.set.texture != was, d.set.filter, d.texture);
                if moved {
                    self.load_tile_texture(ctx.render());
                } else if let Some((id, _)) = id {
                    ctx.render().set_texture_filter(id, filter);
                }
            }
            C::TileEdit(field, text) => {
                let text = text.trim().to_string();
                let number = |text: &str, what: &str, min: f32| -> Result<f32, String> {
                    text.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= min)
                        .ok_or_else(|| format!("{what}: a number of pixels, {min} or more"))
                };
                let reload = field == F::Texture;
                self.edit_tiles(|d| {
                    let s = &mut d.set;
                    match field {
                        F::Texture => {
                            s.texture = text.clone();
                            Ok(format!("Texture: {text}"))
                        }
                        F::TileW => {
                            s.tile_size.x = number(&text, "Tile width", 1.0)?;
                            Ok(String::new())
                        }
                        F::TileH => {
                            s.tile_size.y = number(&text, "Tile height", 1.0)?;
                            Ok(String::new())
                        }
                        F::Spacing => {
                            s.spacing = number(&text, "Spacing", 0.0)?;
                            Ok(String::new())
                        }
                        F::Margin => {
                            s.margin = number(&text, "Margin", 0.0)?;
                            Ok(String::new())
                        }
                        F::NewTile => {
                            let usage = "A new tile is a symbol, then a name: x or x wall";
                            let mut chars = text.chars();
                            let symbol = chars.next().ok_or(usage)?;
                            let rest = chars.as_str();
                            if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
                                return Err(usage.into());
                            }
                            if s.tile(symbol).is_some() {
                                return Err(format!("There is already a tile {symbol}"));
                            }
                            let mut name = rest.trim().to_string();
                            if name.is_empty() {
                                let mut n = s.tiles.len();
                                while s.tiles.iter().any(|t| t.name == format!("tile_{n}")) {
                                    n += 1;
                                }
                                name = format!("tile_{n}");
                            } else if s.tiles.iter().any(|t| t.name == name) {
                                return Err(format!("There is already a tile named {name}"));
                            }
                            s.tiles
                                .push(Tile::solid(symbol, &name, ember_core::Color::WHITE));
                            d.tile = Some(s.tiles.len() - 1);
                            Ok(format!(
                                "Added {symbol} {name}: click its cell on the atlas"
                            ))
                        }
                        F::Symbol => {
                            let i = d.tile.ok_or("Select a tile first")?;
                            let mut chars = text.chars();
                            let (Some(new), None) = (chars.next(), chars.next()) else {
                                return Err("A tile's symbol is one character".into());
                            };
                            let old = s.tiles.get(i).ok_or("Select a tile first")?.symbol;
                            if new != old && s.tile(new).is_some() {
                                return Err(format!("There is already a tile {new}"));
                            }
                            s.tiles[i].symbol = new;
                            // The autotile rule follows the tile.
                            if let Some(rule) = &mut s.autotile {
                                for e in &mut rule.edges {
                                    if *e == old {
                                        *e = new;
                                    }
                                }
                                for v in &mut rule.variants {
                                    if v.0 == old {
                                        v.0 = new;
                                    }
                                    if v.1 == old {
                                        v.1 = new;
                                    }
                                }
                            }
                            Ok(format!(
                                "{old} is now {new}: maps that use {old} need it too"
                            ))
                        }
                        F::Name => {
                            let i = d.tile.ok_or("Select a tile first")?;
                            if text.is_empty() {
                                return Err("A tile needs a name".into());
                            }
                            if s.tiles
                                .iter()
                                .enumerate()
                                .any(|(j, t)| j != i && t.name == text)
                            {
                                return Err(format!("There is already a tile named {text}"));
                            }
                            s.tiles.get_mut(i).ok_or("Select a tile first")?.name = text.clone();
                            Ok(String::new())
                        }
                        F::Variants => {
                            let rule = s.autotile.as_mut().ok_or("Turn on Autotile first")?;
                            rule.variants = crate::tilesets::parse_variants(&text)?;
                            Ok(String::new())
                        }
                    }
                });
                if reload {
                    self.load_tile_texture(ctx.render());
                }
            }
            C::ToggleTileFilter => {
                self.edit_tiles(|d| {
                    use ember_servers::TextureFilter as T;
                    d.set.filter = match d.set.filter {
                        T::Nearest => T::Linear,
                        T::Linear => T::Nearest,
                    };
                    Ok(String::new())
                });
                if let Some(d) = &self.tiles
                    && let Some((id, _)) = d.texture
                {
                    ctx.render().set_texture_filter(id, d.set.filter);
                }
            }
            C::SelectTile(i) => {
                let Some(d) = self.tiles.as_ref() else { return };
                let Some(symbol) = d.set.tiles.get(i).map(|t| t.symbol) else {
                    return;
                };
                if d.slot.is_some() && d.set.autotile.is_some() {
                    // With a slot selected, a tile goes into the slot.
                    self.edit_tiles(|d| fill_slot(d, symbol));
                } else if let Some(d) = self.tiles.as_mut() {
                    d.tile = Some(i);
                    d.note.clear();
                }
            }
            C::RemoveTile => self.edit_tiles(|d| {
                let i = d.tile.ok_or("Select a tile first")?;
                let gone = d.set.tiles.remove(i);
                d.tile = if d.set.tiles.is_empty() {
                    None
                } else {
                    Some(i.min(d.set.tiles.len() - 1))
                };
                Ok(format!("Removed {}", gone.name))
            }),
            C::ToggleCollides => self.edit_tiles(|d| {
                let t = d
                    .tile
                    .and_then(|i| d.set.tiles.get_mut(i))
                    .ok_or("Select a tile first")?;
                t.collides = !t.collides;
                Ok(String::new())
            }),
            C::ClearAtlas => self.edit_tiles(|d| {
                let t = d
                    .tile
                    .and_then(|i| d.set.tiles.get_mut(i))
                    .ok_or("Select a tile first")?;
                t.atlas = None;
                Ok(format!(
                    "{} has no cell now: click one on the atlas",
                    t.symbol
                ))
            }),
            C::ToggleAutotile => self.edit_tiles(|d| {
                if d.set.autotile.is_some() {
                    d.set.autotile = None;
                    d.slot = None;
                    return Ok("Autotile off".into());
                }
                let first = d
                    .tile
                    .and_then(|i| d.set.tiles.get(i))
                    .or(d.set.tiles.first())
                    .map(|t| t.symbol)
                    .ok_or("Add a tile first")?;
                d.set.autotile = ember_scene::Autotile::new(&first.to_string().repeat(16));
                d.slot = Some(0);
                Ok("Autotile on: click a slot, then its tile".into())
            }),
            C::SelectSlot(i) => {
                if let Some(d) = self
                    .tiles
                    .as_mut()
                    .filter(|d| d.set.autotile.is_some() && i < 16)
                {
                    d.slot = (d.slot != Some(i)).then_some(i);
                    d.note.clear();
                }
            }
            C::PickCell(n) => {
                let Some(d) = self.tiles.as_ref() else { return };
                let (cols, rows) = d.grid();
                if cols == 0 || n >= (cols * rows) as usize {
                    return;
                }
                let cell = (n as u32 % cols, n as u32 / cols);
                if d.slot.is_some() && d.set.autotile.is_some() {
                    // With a slot selected, the tile on the cell goes in.
                    let tile = d.set.tiles.iter().find(|t| t.atlas == Some(cell));
                    match tile.map(|t| t.symbol) {
                        Some(symbol) => self.edit_tiles(|d| fill_slot(d, symbol)),
                        None => {
                            if let Some(d) = self.tiles.as_mut() {
                                d.note =
                                    "No tile draws that cell: give a tile the cell first".into();
                            }
                        }
                    }
                } else {
                    self.edit_tiles(|d| {
                        let t = d
                            .tile
                            .and_then(|i| d.set.tiles.get_mut(i))
                            .ok_or("Select or add a tile, then click its cell")?;
                        t.atlas = Some(cell);
                        Ok(format!("{} draws cell {}, {}", t.symbol, cell.0, cell.1))
                    });
                }
            }
            _ => {}
        }
    }

    /// Keys while Project Settings is open.
    fn settings_keys(&mut self, input: &Input, escape: bool) {
        let Some(d) = self.settings.as_mut() else {
            return;
        };
        match d.listening {
            Some(_) if escape => {
                d.listening = None;
                d.note.clear();
            }
            Some((i, listen)) => {
                let Some(map) = d.actions.as_mut() else {
                    return;
                };
                let Some(action) = map.actions.get_mut(i) else {
                    return;
                };
                match listen {
                    Listen::Key => {
                        if let Some(&k) = input.keys_pressed.first() {
                            if !action.keys.contains(&k) {
                                action.keys.push(k);
                            }
                            d.listening = None;
                            d.note = format!("{} on {k:?}", action.name);
                        }
                    }
                    Listen::Pad => {
                        if let Some(&b) = input.gamepad_pressed.first() {
                            if !action.gamepad.contains(&b) {
                                action.gamepad.push(b);
                            }
                            d.listening = None;
                            d.note = format!("{} on pad {b:?}", action.name);
                        }
                    }
                }
            }
            None if escape => self
                .pending
                .push(Request::Command(EditorCommand::CloseSettings)),
            None => {}
        }
    }

    fn settings_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        let Some(p) = self.panels else { return };
        match command {
            C::OpenSettings => {
                let Some((dir, _)) = self.project.clone() else {
                    self.status = "Project Settings needs a game (File > Open Game…)".into();
                    return;
                };
                match read_settings(&dir) {
                    Ok(draft) => {
                        let project = draft.project.clone();
                        self.settings = Some(draft);
                        with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| {
                            sp.open(ctx.tree(), &project)
                        });
                    }
                    Err(e) => self.status = format!("Cannot read the settings: {e}"),
                }
            }
            C::CloseSettings => {
                self.settings = None;
                with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| sp.close(ctx.tree()));
            }
            C::SaveSettings => {
                let tree = ctx.tree();
                let Some(typed) =
                    panel_of::<SettingsPanel>(tree, p.settings).map(|sp| sp.typed(tree))
                else {
                    return;
                };
                let Some((dir, _)) = self.project.clone() else {
                    return;
                };
                let Some(draft) = self.settings.as_mut() else {
                    return;
                };
                match save_settings(&dir, draft, &typed) {
                    Ok(saved) => {
                        self.action_map = saved.actions.clone();
                        let w = &saved.project.window;
                        let (cw, ch) = w.virtual_resolution.unwrap_or((w.width, w.height));
                        self.viewport = Some(Vec2::new(cw as f32, ch as f32));
                        self.project = Some((dir, saved.project.name.clone()));
                        self.files_stale = true;
                        self.settings = None;
                        with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| {
                            sp.close(ctx.tree())
                        });
                        self.status = "Saved Project Settings".into();
                    }
                    Err(e) => draft.note = e,
                }
            }
            C::ToggleResizable => {
                if let Some(d) = self.settings.as_mut() {
                    d.project.window.resizable = !d.project.window.resizable;
                }
            }
            C::ListenAction(i, listen) => {
                if let Some(d) = self.settings.as_mut() {
                    d.listening = Some((i, listen));
                    d.note = "Waiting for a press: Escape stops".into();
                }
                // The press is the binding, not a click on a focused button.
                if let Some(r) = node_mut::<UiRoot>(ctx.tree(), p.ui_root) {
                    r.request_focus(None);
                }
            }
            C::ClearAction(i) => {
                if let Some(a) = self
                    .settings
                    .as_mut()
                    .and_then(|d| d.actions.as_mut())
                    .and_then(|m| m.actions.get_mut(i))
                {
                    a.keys.clear();
                    a.gamepad.clear();
                    a.mouse.clear();
                    a.swipe.clear();
                }
            }
            C::RemoveAction(i) => {
                if let Some(d) = self.settings.as_mut()
                    && let Some(m) = d.actions.as_mut()
                    && i < m.actions.len()
                {
                    let gone = m.actions.remove(i);
                    d.listening = None;
                    d.note = format!("Removed {} (scripts asking for it get false)", gone.name);
                }
            }
            C::AddAction(name) => {
                let Some(d) = self.settings.as_mut() else {
                    return;
                };
                let name = name.trim().to_string();
                let map = d.actions.get_or_insert_with(ActionMap::new);
                d.note = if name.is_empty() {
                    "Type the action's name first".into()
                } else if name.chars().any(char::is_whitespace) {
                    "An action's name has no spaces: use move_left".into()
                } else if map.actions.iter().any(|a| a.name == name) {
                    format!("There is already an action {name}")
                } else {
                    map.actions.push(ember_input::Action {
                        name: name.clone(),
                        ..ember_input::Action::default()
                    });
                    d.listening = Some((map.actions.len() - 1, Listen::Key));
                    format!("Added {name}: press its key (Escape: none yet)")
                };
                if d.listening.is_some()
                    && let Some(r) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
                {
                    r.request_focus(None);
                }
            }
            _ => {}
        }
    }

    /// Queue `command` as if a panel asked for it (applied next frame).
    pub fn request(&mut self, command: EditorCommand) {
        self.pending.push(Request::Command(command));
    }

    /// Open `path` (project-relative) in the script view, or show it
    /// when it is open already.
    pub fn open_script(&mut self, path: &str, ctx: &mut NodeContext) {
        if let Some(i) = self.scripts.iter().position(|s| s.path == path) {
            self.show_script(i, ctx);
            return;
        }
        let Some(root) = self.files_root() else {
            self.status = "No project folder".into();
            return;
        };
        let file = root.join(path);
        match std::fs::read_to_string(&file) {
            Ok(text) => {
                let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                if self.script_view {
                    self.store_script_text(ctx.tree());
                }
                self.scripts.push(OpenScript {
                    path: path.to_string(),
                    text: text.clone(),
                    saved: text,
                    stamp,
                });
                let i = self.scripts.len() - 1;
                self.load_script(i, ctx);
                self.status = format!("Opened {path}");
            }
            Err(e) => self.status = format!("Cannot open {path}: {e}"),
        }
    }

    /// Put script `i` in the editor, in front.
    fn show_script(&mut self, i: usize, ctx: &mut NodeContext) {
        if self.script_view {
            self.store_script_text(ctx.tree());
        }
        self.load_script(i, ctx);
    }

    /// Put script `i` in the editor without keeping the editor's text
    /// first (it holds a file closed or reloaded).
    fn load_script(&mut self, i: usize, ctx: &mut NodeContext) {
        self.script_current = i.min(self.scripts.len().saturating_sub(1));
        self.script_view = true;
        self.sprite_view = false;
        self.tile_view = false;
        if let (Some(p), Some(s)) = (self.panels, self.scripts.get(self.script_current)) {
            let text = s.text.clone();
            let tree = ctx.tree();
            if let Some(editor) = node_mut::<ScriptPanel>(tree, p.script).map(|v| v.editor)
                && let Some(e) = node_mut::<TextEdit>(tree, editor)
            {
                e.set_text(&text);
            }
            let editor = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor);
            if let Some(r) = node_mut::<UiRoot>(tree, p.ui_root) {
                r.request_focus(editor);
            }
        }
        self.script_checked = None;
        self.check_script(ctx.tree());
    }

    /// Copy the editor's text into the shown script.
    fn store_script_text(&mut self, tree: &mut NodeTree) {
        let Some(p) = self.panels else { return };
        let Some(editor) = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor) else {
            return;
        };
        if let (Some(e), Some(s)) = (
            tree.get_as::<TextEdit>(editor),
            self.scripts.get_mut(self.script_current),
        ) {
            let text = e.text();
            if s.text != text {
                s.text = text;
            }
        }
    }

    /// Compile the shown script's text (unsaved too): its first error
    /// under the code, its line underlined.
    fn check_script(&mut self, tree: &mut NodeTree) {
        let Some(s) = self.scripts.get(self.script_current) else {
            self.script_error.clear();
            return;
        };
        let key = (s.path.clone(), s.text.clone());
        if self.script_checked.as_ref() == Some(&key) {
            return;
        }
        let root = self.files_root();
        let (path, text) = key.clone();
        let reader_path = path.clone();
        let result = ember_script::LuaHost::new(move |p| {
            if p == reader_path {
                Some(text.clone())
            } else {
                std::fs::read_to_string(root.as_ref()?.join(p)).ok()
            }
        })
        .map(|h| h.with_print(|_| {}).with_time_limit(CHECK_LIMIT))
        .map_err(|e| e.to_string())
        .and_then(|host| host.describe(&path));
        self.script_checked = Some(key);
        let error = match result {
            Ok(_) => None,
            Err(e) => Some(e.lines().next().unwrap_or("").to_string()),
        };
        let line = error.as_deref().and_then(error_line);
        self.script_error = error.unwrap_or_default();
        if let Some(p) = self.panels
            && let Some(editor) = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor)
            && let Some(e) = node_mut::<TextEdit>(tree, editor)
        {
            e.errors = line
                .map(|l| vec![(l, self.script_error.clone())])
                .unwrap_or_default();
        }
    }

    /// Save the shown script. `false` when it could not be written.
    fn save_script(&mut self, tree: &mut NodeTree) -> bool {
        self.store_script_text(tree);
        let Some(root) = self.files_root() else {
            return false;
        };
        let Some(s) = self.scripts.get_mut(self.script_current) else {
            return false;
        };
        let file = root.join(&s.path);
        match write_file(&file, s.text.as_bytes()) {
            Ok(()) => {
                s.saved = s.text.clone();
                s.stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                let path = s.path.clone();
                self.script_infos.remove(&path);
                self.inspector_stale = true;
                self.check_script(tree);
                self.status = if self.script_error.is_empty() {
                    format!("Saved {path}")
                } else {
                    format!("Saved {path} (it has an error)")
                };
                true
            }
            Err(e) => {
                self.status = format!("Cannot save {}: {e}", s.path);
                false
            }
        }
    }

    /// Read scripts changed outside the editor: taken in when unsaved
    /// here is nothing, else the status says so.
    fn poll_scripts(&mut self, dt: f32, tree: &mut NodeTree) {
        self.script_poll -= dt;
        if self.script_poll > 0.0 || self.scripts.is_empty() {
            return;
        }
        self.script_poll = 1.0;
        let Some(root) = self.files_root() else {
            return;
        };
        let mut reload_shown = false;
        for (i, s) in self.scripts.iter_mut().enumerate() {
            let file = root.join(&s.path);
            let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            if stamp == s.stamp {
                continue;
            }
            s.stamp = stamp;
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            if text == s.saved {
                continue;
            }
            self.script_infos.remove(&s.path);
            if s.is_dirty() {
                self.status = format!(
                    "{} changed outside: Reload takes it, Save keeps yours",
                    s.path
                );
            } else {
                s.text = text.clone();
                s.saved = text;
                self.status = format!("{} changed outside: reloaded", s.path);
                reload_shown |= i == self.script_current;
            }
            self.inspector_stale = true;
        }
        if reload_shown
            && let Some(p) = self.panels
            && let Some(editor) = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor)
        {
            let text = self.scripts[self.script_current].text.clone();
            if let Some(e) = node_mut::<TextEdit>(tree, editor) {
                let (line, col) = e.caret();
                e.set_text(&text);
                e.set_caret(line, col);
            }
            self.check_script(tree);
        }
    }

    fn script_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        match command {
            C::ViewScript => {
                if self.scripts.is_empty() {
                    self.status = "No script open: double-click one in Project".into();
                } else {
                    let i = self.script_current;
                    self.show_script(i, ctx);
                }
            }
            C::OpenScriptFile(path) => self.open_script(&path, ctx),
            C::OpenScriptAt(path, line) => {
                self.open_script(&path, ctx);
                if let Some(p) = self.panels
                    && self
                        .scripts
                        .get(self.script_current)
                        .is_some_and(|s| s.path == path)
                {
                    let tree = ctx.tree();
                    if let Some(editor) = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor)
                        && let Some(e) = node_mut::<TextEdit>(tree, editor)
                    {
                        e.set_caret(line.saturating_sub(1), 0);
                    }
                }
            }
            C::ScriptTab(i) => self.show_script(i, ctx),
            C::CloseScript(i) => {
                self.store_script_text(ctx.tree());
                let Some(s) = self.scripts.get(i) else { return };
                if s.is_dirty() && !self.script_quit_armed {
                    self.script_quit_armed = true;
                    self.status = format!(
                        "{} has unsaved changes: × again to close without saving",
                        s.path
                    );
                    return;
                }
                let path = self.scripts.remove(i).path;
                self.status = format!("Closed {path}");
                if self.scripts.is_empty() {
                    self.script_view = false;
                    self.script_error.clear();
                } else {
                    let next = if i <= self.script_current {
                        self.script_current.saturating_sub(1)
                    } else {
                        self.script_current
                    };
                    // The editor shows the closed file: no text to keep.
                    self.load_script(next, ctx);
                }
            }
            C::SaveScript => {
                self.save_script(ctx.tree());
            }
            C::ReloadScript => {
                let Some(root) = self.files_root() else {
                    return;
                };
                let Some(s) = self.scripts.get_mut(self.script_current) else {
                    return;
                };
                let file = root.join(&s.path);
                match std::fs::read_to_string(&file) {
                    Ok(text) => {
                        s.text = text.clone();
                        s.saved = text;
                        s.stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                        self.status = format!("Reloaded {}", s.path);
                        let i = self.script_current;
                        self.load_script(i, ctx);
                    }
                    Err(e) => self.status = format!("Cannot reload {}: {e}", s.path),
                }
            }
            C::ExternalScript => {
                let Some(root) = self.files_root() else {
                    return;
                };
                let Some(s) = self.scripts.get(self.script_current) else {
                    return;
                };
                let path = root.join(&s.path);
                self.status = match crate::files::open_outside(&path) {
                    Ok(()) => format!(
                        "Opened {} outside: the editor takes changes in when saved",
                        s.path
                    ),
                    Err(e) => format!("Cannot open it outside: {e}"),
                };
            }
            C::FindInScript(needle) => {
                let Some(p) = self.panels else { return };
                let tree = ctx.tree();
                let Some(editor) = panel_of::<ScriptPanel>(tree, p.script).map(|v| v.editor) else {
                    return;
                };
                let found =
                    node_mut::<TextEdit>(tree, editor).is_some_and(|e| e.find_next(&needle));
                if found {
                    if let Some(r) = node_mut::<UiRoot>(tree, p.ui_root) {
                        r.request_focus(Some(editor));
                    }
                    self.status.clear();
                } else if !needle.is_empty() {
                    self.status = format!("No “{needle}” in this script");
                }
            }
            _ => {}
        }
    }

    /// G: show or hide the grid.
    pub fn toggle_grid(&mut self) {
        self.show_grid = !self.show_grid;
        self.status = format!(
            "Grid {} ({} px; Shift snaps to it)",
            if self.show_grid { "shown" } else { "hidden" },
            self.grid
        );
    }

    /// F: frame the whole scene in the edit view, or go back to the
    /// game's screen. A level larger than the screen is edited this way.
    pub fn toggle_frame(&mut self) {
        let view = match self.layout.view {
            Some(_) => None,
            None => scene_bounds(&self.doc, self.viewport),
        };
        self.layout = self.layout.with_view(view);
        let zoom = (preview_zoom(self.viewport, &self.layout) * 100.0).round();
        self.status = match self.layout.view {
            Some(r) => format!(
                "Whole scene framed: {} × {} at {zoom}% (F: the screen again)",
                r.w, r.h
            ),
            None => "The game's screen framed (F: the whole scene)".into(),
        };
    }

    /// Move the selection by `by` scene pixels: one undo step.
    pub fn nudge(&mut self, by: Vec2) {
        let edits: Vec<_> = self
            .selection()
            .into_iter()
            .filter_map(|id| {
                let p = self
                    .doc
                    .tree()
                    .get(id)?
                    .get_property("position")?
                    .as_vec2()?;
                Some((id, "position", Variant::Vec2(p + by)))
            })
            .collect();
        if edits.is_empty() {
            self.status = "Select a node with a position to nudge it".into();
            return;
        }
        let r = self.doc.set_properties(&edits).map(|_| ());
        self.report("Nudged (Ctrl+Z to undo)", r);
    }

    /// Ctrl+C: keep the selection for Ctrl+V.
    pub fn copy_selected(&mut self) {
        let ids = self.selection();
        if ids.is_empty() {
            self.status = "Select a node to copy".into();
            return;
        }
        match self.doc.copy(&ids) {
            Ok(clips) => {
                let n = clips.len();
                self.clipboard = clips;
                self.status = format!("Copied {n} node{}", if n == 1 { "" } else { "s" });
            }
            Err(e) => self.status = format!("Cannot copy: {e}"),
        }
    }

    /// Ctrl+V: the copied nodes beside the selection (under its parent),
    /// one grid step down and right; the root when nothing is selected.
    pub fn paste(&mut self) {
        if self.clipboard.is_empty() {
            self.status = "Nothing copied yet (Ctrl+C)".into();
            return;
        }
        let root = self.doc.root();
        let parent = self
            .selected
            .filter(|&id| id != root)
            .and_then(|id| self.doc.tree().parent(id))
            .unwrap_or(root);
        let clips = self.clipboard.clone();
        match self.doc.paste(parent, &clips, Vec2::splat(self.grid)) {
            Ok(ids) => self.select_many(&ids, "Pasted"),
            Err(e) => self.status = format!("Cannot paste: {e}"),
        }
    }

    /// Ctrl+D: copy the selection in place, and select the copies.
    pub fn duplicate_selected(&mut self) {
        let ids = self.selection();
        if ids.is_empty() {
            self.status = "Select a node to duplicate".into();
            return;
        }
        match self.doc.duplicate(&ids) {
            Ok(copies) => self.select_many(&copies, "Duplicated"),
            Err(e) => self.status = format!("Cannot duplicate: {e}"),
        }
    }

    fn select_many(&mut self, ids: &[NodeId], what: &str) {
        self.select(ids.first().copied());
        self.also = ids.iter().skip(1).copied().collect();
        self.outline_stale = true;
        self.inspector_stale = true;
        let n = ids.len();
        self.status = format!(
            "{what} {n} node{} (Ctrl+Z to undo)",
            if n == 1 { "" } else { "s" }
        );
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

    /// The brush paints terrain: the Terrain switch is on and the
    /// selected map's tile set has an autotile rule (ADR-079).
    pub fn terrain_on(&self) -> bool {
        self.terrain
            && self
                .brush_map()
                .is_some_and(|m| self.doc.autotile(m).is_some())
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
        if matches!(tool, Tool::Select | Tool::Pick) {
            self.terrain = false;
        }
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

    /// Run the document's pending `ready` calls against the preview's
    /// muted servers (the nodes load their files through the
    /// document's own `AssetServer`).
    fn ready_doc(&mut self, rendering: &mut dyn ember_servers::RenderingServer) {
        let mut servers = Servers {
            rendering,
            audio: &mut self.preview_audio,
            physics: &mut self.preview_physics,
            input: &self.preview_input,
            assets: None,
            scripts: None,
        };
        self.doc.ready(&mut servers);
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
        let doc = match opened {
            Ok(doc) => doc,
            Err(e) => {
                self.status = format!("Cannot open {name}: {e}");
                return;
            }
        };
        self.doc = doc;
        self.ready_doc(ctx.render());
        self.layout = self.layout.with_view(None);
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

    /// Where a placement at window point `screen` puts the instance, as
    /// a `position` in the root's space (it is placed under the root;
    /// ADR-064): the top-left of the map cell under it when the scene has
    /// a `TileMap` (the first one holding the point), else the point
    /// itself.
    pub fn placement_at(&self, screen: Vec2) -> (Vec2, Option<MapCell>) {
        let world = preview_camera(self.viewport, &self.layout).screen_to_world(screen);
        let tree = self.doc.tree();
        let (at, cell) = self
            .doc
            .tile_maps()
            .into_iter()
            .find_map(|m| {
                let cell = preview::map_cell_at(&self.doc, m, world)?;
                let r = self.doc.tile_map(m)?.local_cell_rect(cell.0, cell.1);
                let corner = tree
                    .global_transform(m)
                    .transform_point2(Vec2::new(r.x, r.y));
                Some((corner, Some((m, cell))))
            })
            .unwrap_or((world, None));
        let root = tree.global_transform(self.doc.root()).inverse();
        (root.transform_point2(at), cell)
    }

    /// While placing: outline the cell under the pointer; a click in the
    /// preview places the instance under the root (one undoable
    /// `AddInstance`) and selects it.
    fn place_click(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        let Some(rel) = self.placing.clone() else {
            return;
        };
        let pos = input.mouse_pos;
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels);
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
        let ids = self.selection();
        let r = if ids.len() > 1 {
            self.doc.remove_nodes(&ids)
        } else {
            self.doc.remove_node(id)
        };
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
                EditorCommand::Copy => self.copy_selected(),
                EditorCommand::Paste => self.paste(),
                EditorCommand::Duplicate => self.duplicate_selected(),
                EditorCommand::Mode(mode) => self.set_mode(mode),
                EditorCommand::ResetOverride(_)
                | EditorCommand::Pick(_)
                | EditorCommand::SetResource(..)
                | EditorCommand::SetScript(_)
                | EditorCommand::NewScriptForSelection
                | EditorCommand::OpenScript
                | EditorCommand::SetExport { .. }
                | EditorCommand::Group { .. }
                | EditorCommand::StartConnect(_)
                | EditorCommand::Connect { .. }
                | EditorCommand::Disconnect(_) => self.node_extra(command, ctx),
                EditorCommand::ToggleGrid => self.toggle_grid(),
                EditorCommand::ToggleFrame => self.toggle_frame(),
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
                    if let Some(mode) = self.pending_leave.take() {
                        if self.save() {
                            self.leave(mode, ctx);
                        }
                        return true;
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
                    if let Some(mode) = self.pending_leave.take() {
                        let tree = ctx.tree();
                        if let Some(t) = toolbar(tree) {
                            t.show_dialog(tree, false);
                        }
                        self.leave(mode, ctx);
                        return true;
                    }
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
                    self.show_dock(ctx, DockTab::Project);
                    self.status = "Open a scene, or place one as an instance".into();
                }
                EditorCommand::OpenScene(rel) => self.request_open(&rel, ctx, panels),
                EditorCommand::PlaceInstance(rel) => self.arm_placing(&rel),
                EditorCommand::Leave(mode) => self.request_leave(mode, ctx, panels),
                EditorCommand::File(op) => self.file_op(op, ctx),
                EditorCommand::Tool(tool) => self.set_tool(tool),
                // Handled in `process`, which has the renderer.
                EditorCommand::ViewScene => {
                    self.script_view = false;
                    self.sprite_view = false;
                    self.tile_view = false;
                }
                EditorCommand::TerrainBrush => {
                    let has_rule = self
                        .brush_map()
                        .is_some_and(|m| self.doc.autotile(m).is_some());
                    if !has_rule {
                        self.status =
                            "This tile set has no autotile rule: turn it on in the Tiles tab"
                                .into();
                    } else if self.terrain_on() {
                        // Again: back to painting single tiles.
                        self.terrain = false;
                        self.status = "Painting single tiles".into();
                    } else {
                        if !matches!(self.tool, Tool::Paint | Tool::Erase) {
                            self.set_tool(Tool::Paint);
                        }
                        self.terrain = true;
                        self.status = "Painting terrain: edges follow the neighbours".into();
                    }
                }
                EditorCommand::ViewTiles
                | EditorCommand::OpenTilesFile(_)
                | EditorCommand::CloseTiles
                | EditorCommand::SaveTiles
                | EditorCommand::UndoTiles
                | EditorCommand::RedoTiles
                | EditorCommand::TileEdit(..)
                | EditorCommand::ToggleTileFilter
                | EditorCommand::SelectTile(_)
                | EditorCommand::RemoveTile
                | EditorCommand::ToggleCollides
                | EditorCommand::ClearAtlas
                | EditorCommand::ToggleAutotile
                | EditorCommand::SelectSlot(_)
                | EditorCommand::PickCell(_) => self.tile_command(command, ctx),
                EditorCommand::ViewSprites
                | EditorCommand::OpenSpritesFile(_)
                | EditorCommand::CloseSprites
                | EditorCommand::SaveSprites
                | EditorCommand::UndoSprites
                | EditorCommand::RedoSprites
                | EditorCommand::SpriteEdit(..)
                | EditorCommand::ToggleSpriteFilter
                | EditorCommand::SelectClip(_)
                | EditorCommand::RemoveClip
                | EditorCommand::ToggleClipLoop
                | EditorCommand::ClearClipFrames
                | EditorCommand::PickFrame(_) => self.sprite_command(command, ctx),
                EditorCommand::PlayCurrent => {}
                EditorCommand::Export(target) => self.export(target),
                EditorCommand::ToggleOutput => self.show_output = !self.show_output,
                EditorCommand::ClearOutput => self.output.clear(),
                EditorCommand::OpenSettings
                | EditorCommand::CloseSettings
                | EditorCommand::SaveSettings
                | EditorCommand::ToggleResizable
                | EditorCommand::ListenAction(..)
                | EditorCommand::ClearAction(_)
                | EditorCommand::RemoveAction(_)
                | EditorCommand::AddAction(_) => self.settings_command(command, ctx),
                EditorCommand::TogglePlay | EditorCommand::ViewGame => {}
                EditorCommand::ViewScript
                | EditorCommand::OpenScriptFile(_)
                | EditorCommand::OpenScriptAt(..)
                | EditorCommand::ScriptTab(_)
                | EditorCommand::CloseScript(_)
                | EditorCommand::SaveScript
                | EditorCommand::ReloadScript
                | EditorCommand::ExternalScript
                | EditorCommand::FindInScript(_) => self.script_command(command, ctx),
                EditorCommand::Tile(symbol) => {
                    self.tile = Some(symbol);
                    self.terrain = false;
                    if self.tool != Tool::Paint {
                        self.set_tool(Tool::Paint);
                    }
                    self.status = format!("Painting `{symbol}`");
                }
                EditorCommand::CancelQuit => {
                    self.quit_armed = false;
                    self.pending_open = None;
                    self.pending_leave = None;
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
        self.store_script_text(tree);
        if !self.tile_close_armed
            && let Some(d) = self.tiles.as_ref().filter(|d| d.is_dirty())
        {
            self.tile_close_armed = true;
            self.status = format!(
                "{} has unsaved changes: Ctrl+S in the Tiles tab, or quit again to drop them",
                d.path
            );
            return true;
        }
        if !self.sprite_close_armed
            && let Some(d) = self.sprites.as_ref().filter(|d| d.is_dirty())
        {
            self.sprite_close_armed = true;
            self.status = format!(
                "{} has unsaved changes: Ctrl+S in the Sprites tab, or quit again to drop them",
                d.path
            );
            return true;
        }
        if !self.script_quit_armed
            && let Some(s) = self.scripts.iter().find(|s| s.is_dirty())
        {
            self.script_quit_armed = true;
            self.status = format!(
                "{} has unsaved changes: Ctrl+S in its tab, or quit again to drop them",
                s.path
            );
            return true;
        }
        if !self.doc.is_dirty() || self.quit_armed {
            return false;
        }
        self.quit_armed = true;
        self.pending_open = None;
        self.pending_leave = None;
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
            script_view: self.script_view
                && !self.sprite_view
                && !self.tile_view
                && (self.play.is_none() || self.play_script),
            scripts_open: !self.scripts.is_empty(),
            sprite_view: self.sprite_view,
            sprites_open: self.sprites.is_some(),
            tile_view: self.tile_view,
            tiles_open: self.tiles.is_some(),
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
            mode: self.mode,
            grid: self.show_grid,
        }
    }

    /// Push document state into the panels.
    fn sync(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        // The scene's UI, laid out on the game's canvas (U4).
        let canvas = match self.viewport {
            Some(v) => Rect::new(0.0, 0.0, v.x, v.y),
            None => {
                let area = self.layout.preview();
                Rect::new(0.0, 0.0, area.w, area.h)
            }
        };
        self.doc.layout_ui(ctx.render(), canvas);
        let extras = if self.inspector_stale {
            self.extras()
        } else {
            inspector::Extras::default()
        };
        // While playing, the keys are the game's: the panels must not
        // move focus or activate a button with them.
        let playing = self.play.is_some() && !self.play_script;
        if let Some(root) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
            && root.keyboard() == playing
        {
            root.set_keyboard(!playing);
            root.request_focus(None);
        }
        self.fit_preview(ctx.tree(), p);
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
        let files = std::mem::take(&mut self.files_stale);
        with_panel::<Outline>(ctx, p.outline, |o, ctx| {
            if files {
                o.project.rebuild(ctx);
            }
            if std::mem::take(&mut o.project.focus_prompt)
                && let Some(root) = node_mut::<UiRoot>(ctx.tree(), o.ui_root)
            {
                root.request_focus(Some(o.project.prompt_field));
            }
            if rebuild {
                o.rebuild(ctx, doc, selected);
            } else {
                o.refresh(ctx.tree(), doc, selected);
            }
            o.set_moves_enabled(ctx.tree(), selected.is_some() && !playing);
            o.mark_scenes(ctx.tree(), current.as_deref(), placing.as_deref());
        });
        let (map, tool, tile) = (self.palette_map(), self.tool, self.tile);
        let terrain = self.terrain_on();
        let width = palette_rect(&self.layout).w;
        with_panel::<Palette>(ctx, p.palette, |pal, ctx| {
            pal.show(ctx, doc, map, tool, tile, terrain, width)
        });
        let tabs = script_view::Tabs {
            files: self
                .scripts
                .iter()
                .map(|s| (s.path.clone(), s.is_dirty()))
                .collect(),
            current: self.script_current,
        };
        let shown = self.script_view
            && !self.sprite_view
            && !self.tile_view
            && (self.play.is_none() || self.play_script)
            && !self.scripts.is_empty();
        let error = self.script_error.clone();
        with_panel::<ScriptPanel>(ctx, p.script, |v, ctx| v.show(ctx, shown, &tabs, &error));
        let sprites_shown = self.sprite_view && self.play.is_none() && self.sprites.is_some();
        let show = self.sprites.as_ref().map(|d| SpriteShow {
            title: if d.is_dirty() {
                format!("{} •", d.path)
            } else {
                d.path.clone()
            },
            note: d.note.clone(),
            frames: d.frames.clone(),
            clip: d.clip,
            texture: d.texture,
            count: d.count(),
            preview_frame: d.preview_frame(),
            can_undo: !d.undo.is_empty(),
            can_redo: !d.redo.is_empty(),
        });
        with_panel::<SpritePanel>(ctx, p.sprites, |sp, ctx| {
            sp.sync(ctx, sprites_shown, show.as_ref())
        });
        let tiles_shown = self.tile_view && self.play.is_none() && self.tiles.is_some();
        let show = self.tiles.as_ref().map(|d| TileShow {
            title: if d.is_dirty() {
                format!("{} •", d.path)
            } else {
                d.path.clone()
            },
            note: d.note.clone(),
            set: d.set.clone(),
            tile: d.tile,
            slot: d.slot,
            texture: d.texture,
            grid: d.grid(),
            can_undo: !d.undo.is_empty(),
            can_redo: !d.redo.is_empty(),
        });
        with_panel::<TilePanel>(ctx, p.tiles, |tp, ctx| {
            tp.sync(ctx, tiles_shown, show.as_ref())
        });
        let (open, lines) = (self.show_output, self.output.clone());
        with_panel::<OutputPanel>(ctx, p.output, |o, ctx| o.sync(ctx, open, &lines));
        if let Some(d) = &self.settings {
            let (resizable, actions, listening, note) = (
                d.project.window.resizable,
                d.actions.clone(),
                d.listening,
                d.note.clone(),
            );
            with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| {
                sp.sync(ctx, resizable, actions.as_ref(), listening, &note)
            });
        }
        if std::mem::take(&mut self.inspector_stale) {
            with_panel::<Inspector>(ctx, p.inspector, |i, ctx| {
                i.show(ctx, doc, selected, &extras)
            });
        }
    }

    /// A menu or the dialog is open, so the preview must not take the
    /// click. (The palette sits under the preview, not over it.)
    fn covered(&self, tree: &mut NodeTree, panels: Panels) -> bool {
        let dialog = node_mut::<Toolbar>(tree, panels.toolbar)
            .cloned()
            .is_some_and(|t| t.popup_open(tree));
        let menu = node_mut::<MenuBar>(tree, panels.menu).is_some_and(|m| m.is_open());
        dialog || menu
    }

    /// The map the tile palette shows for: the selected one, unless the
    /// script view is in front.
    fn palette_map(&self) -> Option<NodeId> {
        self.brush_map().filter(|_| !self.script_view)
    }

    /// Give the tile palette its strip under the preview while it shows
    /// (the preview shrinks), and the room back after. The panels laid
    /// over the preview follow its new height.
    fn fit_preview(&mut self, tree: &mut NodeTree, panels: Panels) {
        let shown = self.palette_map().is_some();
        if shown == self.layout.palette {
            return;
        }
        self.layout = self.layout.with_palette(shown);
        if let Some(s) = node_mut::<ScriptPanel>(tree, panels.script).cloned() {
            s.place(tree, &self.layout);
        }
        if let Some(o) = node_mut::<OutputPanel>(tree, panels.output).cloned() {
            o.place(tree, &self.layout);
        }
    }

    /// The brush on the preview (ADR-055): paint, erase or pick cells of
    /// the selected map. Each drag is one stroke; it is recorded when
    /// both buttons are up.
    fn brush(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        let Some(map) = self.brush_map() else { return };
        let pos = input.mouse_pos;
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels);
        let cell = over
            .then(|| {
                let world = preview_camera(self.viewport, &self.layout).screen_to_world(pos);
                preview::map_cell_at(&self.doc, map, world)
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
        let from = self.last_cell.unwrap_or(cell);
        if self.terrain_on() {
            // Terrain: the cell and its neighbours take the tile their
            // neighbours call for; erasing empties the cell the same way.
            let on = matches!((self.tool, left), (Tool::Paint, true));
            for (col, row) in cell_line(from, cell) {
                if let Err(e) = self.doc.paint_terrain(map, col, row, on) {
                    self.status = e.to_string();
                    break;
                }
            }
            self.last_cell = Some(cell);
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
        for (col, row) in cell_line(from, cell) {
            if let Err(e) = self.doc.paint_cell(map, col, row, symbol) {
                self.status = e.to_string();
                break;
            }
        }
        self.last_cell = Some(cell);
    }

    /// Re-place the panels when the window (the loop's viewport) changed
    /// size. An empty viewport (nothing drawn yet) keeps the layout.
    fn follow_window(&mut self, viewport: Rect, tree: &mut NodeTree, panels: Panels) {
        let size = Vec2::new(viewport.w, viewport.h);
        if size.x <= 0.0 || size.y <= 0.0 || size == self.layout.window {
            return;
        }
        self.layout = EditorLayout::new(size)
            .with_palette(self.layout.palette)
            .with_view(self.layout.view);
        if let Some(mut o) = node_mut::<Outline>(tree, panels.outline).cloned() {
            o.place(tree, &self.layout);
            if let Some(slot) = node_mut::<Outline>(tree, panels.outline) {
                *slot = o;
            }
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
        if let Some(s) = node_mut::<ScriptPanel>(tree, panels.script).cloned() {
            s.place(tree, &self.layout);
        }
        if let Some(s) = node_mut::<SettingsPanel>(tree, panels.settings).cloned() {
            s.place(tree, &self.layout);
        }
        if let Some(o) = node_mut::<OutputPanel>(tree, panels.output).cloned() {
            o.place(tree, &self.layout);
        }
        if let Some(s) = node_mut::<SpritePanel>(tree, panels.sprites).cloned() {
            s.place(tree, &self.layout);
        }
        if let Some(t) = node_mut::<TilePanel>(tree, panels.tiles).cloned() {
            t.place(tree, &self.layout);
        }
    }

    /// The folder the Project tab lists: the project's, else the scene
    /// folder.
    pub fn files_root(&self) -> Option<PathBuf> {
        self.project
            .as_ref()
            .map(|(dir, _)| dir.clone())
            .or_else(|| self.scene_root.clone())
    }

    /// Drag a scene or an image row from the Project tab and drop it on
    /// the preview: an instance, or a `Sprite` showing the image, at the
    /// pointer (snapped to the cell for a scene over a map). `true`
    /// while a drag owns the pointer.
    fn drag(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) -> bool {
        let pos = input.mouse_pos;
        if self.dragging.is_none() {
            if !input.mouse_left_pressed {
                return false;
            }
            let row = node_mut::<Outline>(tree, panels.outline)
                .cloned()
                .and_then(|o| {
                    o.project
                        .file_at(tree, pos)
                        .map(|e| (e.rel.clone(), e.kind))
                });
            let Some(row) = row else { return false };
            self.dragging = Some(row);
            return false; // the press still selects the row
        }
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels);
        let Some((rel, kind)) = self.dragging.clone() else {
            return false;
        };
        let (at, cell) = self.placement_at(pos);
        self.hover = if over && kind == FileKind::Scene {
            cell
        } else {
            None
        };
        if over {
            self.status = format!("Drop {rel} here");
        }
        if input.mouse_left_down {
            return over;
        }
        self.dragging = None;
        self.hover = None;
        if !over {
            return false;
        }
        let root = self.doc.root();
        // Its import settings (F3): an image's filter, a sound's volume
        // and whether it loops.
        let setting = self
            .files_root()
            .map(ProjectFiles::new)
            .and_then(|f| f.imports().get(&rel));
        // Whole pixels: what a person would type.
        let canvas = preview_camera(self.viewport, &self.layout)
            .screen_to_world(pos)
            .round();
        let name = sprite_name(&rel);
        let (result, what) = match (kind, setting) {
            (FileKind::Scene, _) => (self.doc.add_instance(root, &rel, Some(at)), "Placed"),
            (FileKind::Image, _) => {
                let filter = match setting {
                    Some(crate::imports::ImportSetting::Image { filter }) => filter,
                    _ => crate::imports::Filter::Nearest,
                };
                let props = [
                    ("texture", Variant::String(rel.clone())),
                    ("position", Variant::Vec2(canvas)),
                    ("filter", Variant::String(filter.name().to_string())),
                ];
                (
                    self.doc.add_node_with(root, "Sprite", &name, &props),
                    "Added",
                )
            }
            (FileKind::Sound, Some(crate::imports::ImportSetting::Sound { volume, looping })) => {
                // A looping sound is music: `MusicPlayer` loops it.
                let class = if looping {
                    "MusicPlayer"
                } else {
                    "AudioPlayer"
                };
                let props = [
                    ("stream", Variant::String(rel.clone())),
                    ("volume", Variant::Float(f64::from(volume))),
                ];
                (self.doc.add_node_with(root, class, &name, &props), "Added")
            }
            _ => {
                self.status = format!("Drop a scene, an image or a sound: not {rel}");
                return true;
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

    /// Apply a Project-tab operation (ADR-072). Renaming and deleting
    /// rewrite other files, so they need the scene saved first; the
    /// scene is reopened when its file moved or changed.
    fn file_op(&mut self, op: FileOp, ctx: &mut NodeContext) {
        let Some(files) = self.files_root().map(ProjectFiles::new) else {
            self.status = "No project folder".into();
            return;
        };
        let current = self.doc.path().map(Path::to_path_buf);
        let current_rel = current
            .as_deref()
            .and_then(|p| scene_rel_path(&files.root, p));
        let rewrites = matches!(op, FileOp::Rename { .. } | FileOp::Delete(_));
        if rewrites && self.doc.is_dirty() {
            self.status = "Save the scene first: this rewrites the files that use it".into();
            return;
        }
        let select = |app: &mut Self, ctx: &mut NodeContext, rel: &str| {
            if let Some(p) = app.panels {
                with_panel::<Outline>(ctx, p.outline, |o, _| o.project.reveal_row(rel));
            }
        };
        match op {
            FileOp::Select(rel) => self.show_file(&rel, &files, ctx),
            FileOp::NewScene { folder, name } => match files.new_scene(&folder, &name) {
                Ok(rel) => {
                    select(self, ctx, &rel);
                    self.files_stale = true;
                    self.refresh_scenes();
                    if let Some(p) = self.panels {
                        self.request_open(&rel, ctx, p);
                    }
                    // Stay in the Project tab: more files may follow.
                    self.show_dock(ctx, DockTab::Project);
                    self.status = format!("Created {rel}");
                }
                Err(e) => self.status = format!("Cannot create the scene: {e}"),
            },
            FileOp::Duplicate { from, to } => match files.duplicate(&from, &to) {
                Ok(rel) => {
                    select(self, ctx, &rel);
                    self.show_file(&rel, &files, ctx);
                    self.files_stale = true;
                    self.refresh_scenes();
                    self.status = format!("Copied {from} to {rel}");
                }
                Err(e) => self.status = format!("Cannot copy {from}: {e}"),
            },
            FileOp::NewScript { folder, name } => match files.new_script(&folder, &name) {
                Ok(rel) => {
                    select(self, ctx, &rel);
                    self.files_stale = true;
                    self.status = format!("Created {rel}");
                }
                Err(e) => self.status = format!("Cannot create the script: {e}"),
            },
            FileOp::NewFolder { folder, name } => match files.new_folder(&folder, &name) {
                Ok(rel) => {
                    select(self, ctx, &rel);
                    self.files_stale = true;
                    self.status = format!("Created {rel}/");
                }
                Err(e) => self.status = format!("Cannot create the folder: {e}"),
            },
            FileOp::Rename { from, to } => match files.rename(&from, &to) {
                Ok(moved) => {
                    if let Some(p) = self.panels {
                        with_panel::<Outline>(ctx, p.outline, |o, _| {
                            o.project.moved(&moved.from, &moved.to);
                            o.project.reveal_row(&moved.to);
                        });
                    }
                    self.files_stale = true;
                    self.refresh_scenes();
                    let reopen = current_rel.as_deref().map(|cur| {
                        if cur == from || cur.starts_with(&format!("{from}/")) {
                            format!("{}{}", moved.to, &cur[from.len()..])
                        } else {
                            cur.to_string()
                        }
                    });
                    if let Some(rel) = reopen
                        && (Some(rel.as_str()) != current_rel.as_deref()
                            || moved.rewritten.contains(&rel))
                    {
                        self.open_scene(files.path(&rel), ctx);
                        self.show_dock(ctx, DockTab::Project);
                    }
                    let n = moved.rewritten.len();
                    self.status = match n {
                        0 => format!("Moved {from} to {to}"),
                        1 => format!("Moved {from} to {to} (1 file updated)"),
                        _ => format!("Moved {from} to {to} ({n} files updated)"),
                    };
                }
                Err(e) => self.status = format!("Cannot move {from}: {e}"),
            },
            FileOp::Delete(rel) => {
                if current_rel
                    .as_deref()
                    .is_some_and(|cur| cur == rel || cur.starts_with(&format!("{rel}/")))
                {
                    self.status = format!("{rel} is open: open another scene first");
                    return;
                }
                match files.delete(&rel) {
                    Ok(deleted) => {
                        self.files_stale = true;
                        self.refresh_scenes();
                        if let (Some(cur), true) = (
                            current.clone(),
                            current_rel
                                .as_deref()
                                .is_some_and(|c| deleted.used_by.iter().any(|u| u == c)),
                        ) {
                            self.open_scene(cur, ctx);
                            self.show_dock(ctx, DockTab::Project);
                        }
                        self.status = match deleted.used_by.len() {
                            0 => format!("Moved {rel} to the trash"),
                            n => format!(
                                "Moved {rel} to the trash; {n} file{} still use{} it",
                                if n == 1 { "" } else { "s" },
                                if n == 1 { "s" } else { "" }
                            ),
                        };
                    }
                    Err(e) => self.status = format!("Cannot delete {rel}: {e}"),
                }
            }
            FileOp::Import { source, folder } => {
                let source = crate::app::start::expand_home(&source);
                match files.import(&source, &folder) {
                    Ok(done) => {
                        if let Some(first) = done.first() {
                            select(self, ctx, first);
                        }
                        self.files_stale = true;
                        self.refresh_scenes();
                        let wavs = done
                            .iter()
                            .filter(|f| f.to_ascii_lowercase().ends_with(".wav"))
                            .count();
                        self.status = match done.as_slice() {
                            [one] => format!("Imported {one}"),
                            all => format!("Imported {} files", all.len()),
                        };
                        if wavs > 0 {
                            self.status += " (→ OGG makes a WAV about ten times smaller)";
                        }
                    }
                    Err(e) => self.status = format!("Cannot import: {e}"),
                }
            }
            FileOp::SetImport(rel, setting) => match files.set_import(&rel, setting) {
                Ok(()) => {
                    self.show_file(&rel, &files, ctx);
                    self.status = format!("{rel}: {}", import_text(setting));
                }
                Err(e) => self.status = format!("Cannot change {rel}: {e}"),
            },
            FileOp::ConvertToOgg(rel) => {
                if self.doc.is_dirty() {
                    self.status =
                        "Save the scene first: this rewrites the files that use it".into();
                    return;
                }
                match files.convert_to_ogg(&rel) {
                    Ok(done) => {
                        self.files_stale = true;
                        if let [(_, ogg)] = done.files.as_slice() {
                            select(self, ctx, ogg);
                            self.show_file(ogg, &files, ctx);
                        }
                        if let Some(cur) = current_rel.as_deref()
                            && done.rewritten.iter().any(|f| f == cur)
                        {
                            self.open_scene(files.path(cur), ctx);
                            self.show_dock(ctx, DockTab::Project);
                        }
                        let kb = |b: u64| b.div_ceil(1024);
                        self.status = format!(
                            "Converted {} to OGG: {} KB → {} KB, {} files updated (the WAVs are in the trash)",
                            match done.files.as_slice() {
                                [(wav, _)] => wav.clone(),
                                all => format!("{} sounds", all.len()),
                            },
                            kb(done.bytes_before),
                            kb(done.bytes_after),
                            done.rewritten.len()
                        );
                    }
                    Err(e) => self.status = format!("Cannot convert {rel}: {e}"),
                }
            }
            FileOp::Reveal(rel) => {
                let path = files.path(&rel);
                self.status = match crate::files::reveal(&path) {
                    Ok(()) => format!(
                        "Showing {}",
                        if rel.is_empty() { "the project" } else { &rel }
                    ),
                    Err(e) => format!("Cannot show it: {e}"),
                };
            }
            FileOp::PlaySound(rel) => {
                let played = self.doc.resource_assets().map(|assets| {
                    assets
                        .audio_clip(&rel, ctx.audio())
                        .map(|clip| clip.get().id)
                });
                self.status = match played {
                    Some(Ok(clip)) => {
                        let volume = match files.imports().get(&rel) {
                            Some(crate::imports::ImportSetting::Sound { volume, .. }) => volume,
                            _ => 1.0,
                        };
                        ctx.audio().play(clip, volume, 1.0);
                        format!("Playing {rel}")
                    }
                    Some(Err(e)) => format!("Cannot play {rel}: {e}"),
                    None => "No asset folder to play from".into(),
                };
            }
        }
    }

    /// The selected file's details, and its image previewed.
    fn show_file(&mut self, rel: &str, files: &ProjectFiles, ctx: &mut NodeContext) {
        let path = files.path(rel);
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let kind = FileKind::of(&path);
        let mut details = format!("{rel} · {}", human_size(bytes));
        let image = if kind == Some(FileKind::Image) {
            match self
                .doc
                .resource_assets()
                .map(|a| a.texture(rel, ctx.render()))
            {
                Some(Ok(tex)) => {
                    let t = tex.get();
                    details = format!("{rel} · {}×{} · {}", t.width, t.height, human_size(bytes));
                    Some((t.id, Vec2::new(t.width as f32, t.height as f32)))
                }
                _ => None,
            }
        } else {
            None
        };
        let setting = files.imports().get(rel);
        if let Some(s) = setting
            && matches!(kind, Some(FileKind::Image | FileKind::Sound))
        {
            details = format!("{details} · {}", import_text(s));
        }
        if let Some(p) = self.panels {
            with_panel::<Outline>(ctx, p.outline, |o, ctx| {
                o.project.setting = setting;
                o.project.set_details(ctx.tree(), &details);
                o.project.show_image(ctx, image);
            });
        }
        self.status = match kind {
            Some(FileKind::Scene) => format!("{rel}: click again, or Open, to edit it"),
            Some(FileKind::Image) => format!("{rel}: drag it onto the preview to add a Sprite"),
            Some(FileKind::Sound) => format!("{rel}: ▶ Play to hear it"),
            _ => rel.to_string(),
        };
    }

    /// List the scene folder again (after files changed).
    fn refresh_scenes(&mut self) {
        self.scenes = self
            .scene_root
            .as_deref()
            .map(list_scenes)
            .unwrap_or_default();
    }

    /// A press in the preview: on a handle of the selection, drag it;
    /// on a node, select it (Shift adds it to the selection) and drag
    /// the selection; on nothing, clear the selection. A drag lands as
    /// one undo step on release (E3).
    fn preview_click(&mut self, input: &Input, shift: bool, tree: &mut NodeTree, panels: Panels) {
        let camera = preview_camera(self.viewport, &self.layout);
        let at = input.mouse_pos;
        if let Some(mut drag) = self.gizmo_drag.take() {
            if input.mouse_left_down {
                drag.update(&mut self.doc, &camera, at, shift, self.grid);
                self.inspector_stale = drag.live || self.inspector_stale;
                self.gizmo_drag = Some(drag);
            } else if !drag.live && drag.unselect.is_some() {
                if let Some(id) = drag.unselect {
                    self.toggle_selected(id);
                }
            } else if self.doc.end_gesture() {
                self.inspector_stale = true;
                let what = match drag.handle {
                    gizmo::Handle::Size | gizmo::Handle::Radius => "Resized",
                    gizmo::Handle::Point(_) => "Moved the point",
                    gizmo::Handle::LimitMin | gizmo::Handle::LimitMax => "Moved the limit",
                    _ => match drag.mode {
                        gizmo::Mode::Move => "Moved",
                        gizmo::Mode::Rotate => "Turned",
                        gizmo::Mode::Scale => "Scaled",
                    },
                };
                self.status = format!("{what} (Ctrl+Z to undo)");
            }
            return;
        }
        if !input.mouse_left_pressed || !self.layout.preview().contains(at) {
            return;
        }
        if self.covered(tree, panels) {
            return;
        }
        if let Some(id) = self.selected
            && let Some(handle) = gizmo::hit(&self.doc, id, self.mode, &camera, at)
        {
            let ids = match handle {
                gizmo::Handle::AxisX
                | gizmo::Handle::AxisY
                | gizmo::Handle::Ring
                | gizmo::Handle::ScaleX
                | gizmo::Handle::ScaleY
                | gizmo::Handle::ScaleBoth => self.selection(),
                _ => vec![id],
            };
            self.gizmo_drag = Some(gizmo::Drag::new(
                &self.doc, handle, self.mode, &ids, &camera, at,
            ));
            return;
        }
        let hit = pick(&self.doc, self.viewport, &self.layout, at);
        // Shift on a selected node: drag it snapped, or (no drag) take
        // it out; Shift on another adds it.
        let mut unselect = None;
        match hit {
            Some(id) if shift && self.selection().contains(&id) => unselect = Some(id),
            Some(id) if shift => self.toggle_selected(id),
            Some(id) if self.selection().contains(&id) => {}
            other => {
                self.select(other);
                self.status = match other {
                    Some(_) => "Drag to move it, or edit a value and press Enter".into(),
                    None => "Click a node to inspect it".into(),
                };
            }
        }
        if hit.is_some() {
            let ids = self.selection();
            let mut drag =
                gizmo::Drag::new(&self.doc, gizmo::Handle::Body, self.mode, &ids, &camera, at);
            drag.unselect = unselect;
            self.gizmo_drag = Some(drag);
        }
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
        self.ready_doc(ctx.render());
        self.sync(ctx);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let Some(panels) = self.panels else { return };
        self.follow_window(ctx.viewport(), ctx.tree(), panels);
        self.fit_preview(ctx.tree(), panels);
        let input = ctx.input().clone();
        let asked = |c: EditorCommand| self.pending.contains(&Request::Command(c));
        let playing = self.play.is_some();
        let play_current = input.is_key_pressed(Key::F6) || asked(EditorCommand::PlayCurrent);
        let toggle = input.is_key_pressed(Key::F5)
            || play_current
            || asked(EditorCommand::TogglePlay)
            || (playing && asked(EditorCommand::ViewScene))
            || (!playing && asked(EditorCommand::ViewGame));
        let quit_asked = asked(EditorCommand::Quit);
        // Escape first closes an open menu.
        let menu_open = node_mut::<MenuBar>(ctx.tree(), panels.menu).is_some_and(|m| m.is_open());
        let escape = input.is_key_pressed(Key::Escape) && !menu_open;
        // Project Settings takes the keys while open: a press for the
        // listening action row; Escape stops listening, then closes.
        let modal = self.settings.is_some() && !playing;
        if modal {
            self.settings_keys(&input, escape);
        }
        let escape = escape && !modal;
        if menu_open && input.is_key_pressed(Key::Escape) {
            close_menu(ctx.tree(), panels);
        }
        if playing && self.script_while_playing(ctx, toggle, escape, quit_asked) {
            self.sync(ctx);
            return;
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
            self.play_scene(ctx.render(), play_current);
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
        let drag_escape = escape && self.gizmo_drag.is_some();
        if drag_escape {
            self.gizmo_drag = None;
            self.doc.cancel_gesture();
            self.status = "Drag cancelled".into();
        }
        let escape = escape && !drag_escape;
        let place_escape = escape && self.placing.is_some();
        let brush_escape = escape && !place_escape && self.brushing();
        let close = (escape && !brush_escape && !place_escape) || input.close_requested;
        let tree = ctx.tree();
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        let in_code =
            focused.is_some_and(|f| tree.get(f).is_some_and(|n| n.as_any().is::<TextEdit>()));
        let typing = modal
            || (self.sprite_view && self.sprites.is_some())
            || (self.tile_view && self.tiles.is_some())
            || in_code
            || focused.is_some_and(|f| tree.get(f).is_some_and(|n| n.as_any().is::<TextInput>()));
        let spriting = self.sprite_view && self.sprites.is_some() && !modal;
        if spriting && let Some(d) = self.sprites.as_mut() {
            d.time += dt;
        }
        let tiling = self.tile_view && self.tiles.is_some() && !modal;
        let scripting =
            self.script_view && !self.sprite_view && !self.tile_view && !self.scripts.is_empty();
        if scripting {
            self.store_script_text(tree);
            self.check_script(tree);
        }
        self.poll_scripts(dt, tree);
        // The script view's keys: Ctrl+S saves the script, Ctrl+Z / Y
        // undo its typing, Ctrl+F finds.
        let (save, undo, redo) = if modal {
            (false, false, false)
        } else if tiling {
            for (asked, command) in [
                (save, EditorCommand::SaveTiles),
                (undo, EditorCommand::UndoTiles),
                (redo, EditorCommand::RedoTiles),
            ] {
                if asked {
                    self.pending.push(Request::Command(command));
                }
            }
            (false, false, false)
        } else if spriting {
            for (asked, command) in [
                (save, EditorCommand::SaveSprites),
                (undo, EditorCommand::UndoSprites),
                (redo, EditorCommand::RedoSprites),
            ] {
                if asked {
                    self.pending.push(Request::Command(command));
                }
            }
            (false, false, false)
        } else if scripting {
            let code = panel_of::<ScriptPanel>(tree, panels.script).map(|v| (v.editor, v.find));
            if let Some((editor, find)) = code {
                if let Some(e) = node_mut::<TextEdit>(tree, editor) {
                    if undo {
                        e.undo();
                    }
                    if redo {
                        e.redo();
                    }
                }
                if ctrl
                    && pressed(Key::F)
                    && let Some(r) = node_mut::<UiRoot>(tree, panels.ui_root)
                {
                    r.request_focus(Some(find));
                }
            }
            if save {
                self.save_script(tree);
            }
            (false, false, false)
        } else {
            (save, undo, redo)
        };
        if place_escape {
            self.placing = None;
            self.hover = None;
            self.status = "Placing cancelled".into();
        }
        if brush_escape {
            self.set_tool(Tool::Select);
        }
        if ctrl && pressed(Key::O) && !modal {
            let command = if shift {
                EditorCommand::Leave(StartMode::OpenGame)
            } else {
                EditorCommand::ShowScenes
            };
            self.pending.push(Request::Command(command));
        }
        if ctrl && shift && pressed(Key::N) && !modal {
            self.pending
                .push(Request::Command(EditorCommand::Leave(StartMode::NewGame)));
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
        if plain && self.play.is_none() {
            use gizmo::Mode;
            if pressed(Key::W) {
                self.set_mode(Mode::Move);
            }
            // E erases while a map's brush is in reach (ADR-055).
            if pressed(Key::E) && self.brush_map().is_none() {
                self.set_mode(Mode::Rotate);
            }
            if pressed(Key::R) {
                self.set_mode(Mode::Scale);
            }
            if pressed(Key::G) {
                self.toggle_grid();
            }
            if pressed(Key::F) {
                self.toggle_frame();
            }
            let step = if shift { self.grid } else { 1.0 };
            for (key, dir) in [
                (Key::Left, Vec2::NEG_X),
                (Key::Right, Vec2::X),
                (Key::Up, Vec2::NEG_Y),
                (Key::Down, Vec2::Y),
            ] {
                if pressed(key) && self.selected.is_some() {
                    self.nudge(dir * step);
                }
            }
        }
        if ctrl && !typing && !shift {
            if pressed(Key::C) {
                self.copy_selected();
            }
            if pressed(Key::V) {
                self.paste();
            }
            if pressed(Key::D) {
                self.duplicate_selected();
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
        if scripting || modal || spriting || tiling {
            // The script or sprite view covers the preview; a dialog
            // takes it.
        } else if self.drag(&input, tree, panels) {
            // A row dragged from the Project tab owns the pointer.
        } else if self.placing.is_some() {
            self.place_click(&input, tree, panels);
        } else if self.brushing() {
            self.brush(&input, tree, panels);
        } else {
            self.hover = None;
            self.preview_click(&input, shift, tree, panels);
        }
        for request in std::mem::take(&mut self.pending) {
            if request != Request::Command(EditorCommand::Quit) {
                self.quit_armed = false;
            }
            if !matches!(
                request,
                Request::Command(EditorCommand::Quit | EditorCommand::CloseScript(_))
            ) {
                self.script_quit_armed = false;
            }
            if !matches!(
                request,
                Request::Command(
                    EditorCommand::Quit
                        | EditorCommand::CloseSprites
                        | EditorCommand::OpenSpritesFile(_)
                )
            ) {
                self.sprite_close_armed = false;
            }
            if !matches!(
                request,
                Request::Command(
                    EditorCommand::Quit
                        | EditorCommand::CloseTiles
                        | EditorCommand::OpenTilesFile(_)
                )
            ) {
                self.tile_close_armed = false;
            }
            if !self.apply(request, ctx, panels) {
                ctx.quit();
                return;
            }
        }
        // Nodes added, or whose file path was edited, load now.
        self.ready_doc(ctx.render());
        self.sync(ctx);
    }

    fn draw(&self, ctx: &mut DrawContext) {
        if let Some(play) = &self.play {
            preview::draw_play(ctx, play, self.viewport, &self.layout);
            return;
        }
        if self.show_grid {
            gizmo::draw_grid(ctx, self.grid, self.viewport, &self.layout);
        }
        preview::draw(ctx, &self.doc, self.selected, self.viewport, &self.layout);
        if !self.brushing() && self.placing.is_none() {
            gizmo::draw(
                ctx,
                &self.doc,
                self.selected,
                &self.also,
                self.mode,
                self.viewport,
                &self.layout,
            );
        }
        if let Some((map, rect)) = self
            .hover
            .and_then(|(map, (c, r))| Some((map, self.doc.tile_map(map)?.local_cell_rect(c, r))))
        {
            let transform = self.doc.tree().global_transform(map);
            preview::draw_cell_outline(ctx, self.viewport, &self.layout, transform, rect);
        }
    }
}

/// The canvas a game sees in the editor: its viewport, or the preview
/// area's size when it has none.
pub(crate) fn game_canvas(viewport: Option<Vec2>, layout: &EditorLayout) -> Rect {
    let size = viewport.unwrap_or_else(|| {
        let area = layout.preview();
        Vec2::new(area.w, area.h)
    });
    Rect::new(0.0, 0.0, size.x, size.y)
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
    } else if any.is::<ScrollContainer>() {
        any.downcast_mut::<ScrollContainer>().map(|c| c.base_mut())
    } else if any.is::<Label>() {
        any.downcast_mut::<Label>().map(|c| c.base_mut())
    } else if any.is::<Button>() {
        any.downcast_mut::<Button>().map(|c| c.base_mut())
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
    let mut tree = NodeTree::new();
    let root = attach_editor(&mut tree, app);
    tree.set_root(root);
    tree
}

/// Build the editor for `app` as a floating subtree of `tree` (the
/// start screen opens a game with a scene change); returns its root.
pub fn attach_editor(tree: &mut NodeTree, app: EditorApp) -> NodeId {
    let classes = app.doc.addable_groups();
    let files_root = app.files_root();
    let root = tree.insert(app);
    let ui_root = add(
        tree,
        root,
        UiRoot::new(style::theme())
            .register::<AtlasView>()
            .register::<AutotileGrid>()
            .register::<FramePreview>(),
    );
    let layout = EditorLayout::default();
    let mut menu = MenuBar::build(tree, ui_root, &layout);
    let mut toolbar = Toolbar::build(tree, ui_root);
    toolbar.place(tree, &layout);
    let outline = Outline::build(tree, ui_root, &classes, files_root, &layout);
    let inspector = Inspector::build(tree, ui_root, &layout);
    let palette = Palette::build(tree, ui_root, &layout);
    let script = ScriptPanel::build(tree, ui_root, &layout);
    let sprites = SpritePanel::build(tree, ui_root, &layout);
    let tiles = TilePanel::build(tree, ui_root, &layout);
    let output = OutputPanel::build(tree, ui_root, &layout);
    // Popups go last so they draw (and take the pointer) over the panels.
    menu.build_dropdowns(tree, ui_root, &layout);
    let settings = SettingsPanel::build(tree, ui_root, &layout);
    toolbar.build_dialog(tree, ui_root, &layout);
    let panels = Panels {
        ui_root,
        menu: add(tree, root, menu),
        toolbar: add(tree, root, toolbar),
        outline: add(tree, root, outline),
        inspector: add(tree, root, inspector),
        palette: add(tree, root, palette),
        script: add(tree, root, script),
        settings: add(tree, root, settings),
        output: add(tree, root, output),
        sprites: add(tree, root, sprites),
        tiles: add(tree, root, tiles),
    };
    if let Some(app) = node_mut::<EditorApp>(tree, root) {
        app.panels = Some(panels);
    }
    root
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

/// A node name for an image's `Sprite`: `art/spark_big.png` → `SparkBig`.
fn sprite_name(rel: &str) -> String {
    let stem = rel.rsplit('/').next().unwrap_or(rel);
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
    let name: String = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect();
    if name.is_empty() {
        "Sprite".into()
    } else {
        name
    }
}

/// `512 B`, `12 KB`, `3.4 MB`.
fn human_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// The signals the built-in classes emit, by class (scene connections
/// and `self:connect`; `ember_scene::register_signal`).
pub const BUILTIN_SIGNALS: &[(&str, &[&str])] = &[
    ("Timer", &["timeout"]),
    ("AnimatedSprite", &["animation_finished"]),
    ("Tween", &["tween_finished"]),
    ("PathFollow2D", &["path_ended"]),
    ("Particles2D", &["particles_finished"]),
    ("Area2D", &["body_entered", "body_exited"]),
];

/// The line (from 0) a Luau error names: `file:12: …` or
/// `[string "…"]:12: …`.
pub fn error_line(message: &str) -> Option<usize> {
    let mut rest = message;
    while let Some(at) = rest.find(':') {
        rest = &rest[at + 1..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with(':') {
            return digits.parse::<usize>().ok().map(|n| n.saturating_sub(1));
        }
    }
    None
}

/// A panel node by id, read-only.
pub(crate) fn panel_of<P: 'static>(tree: &NodeTree, id: NodeId) -> Option<&P> {
    tree.get(id).and_then(|n| n.as_any().downcast_ref::<P>())
}

/// Read `game.eproject` and its action map in `dir` for Project
/// Settings.
pub fn read_settings(dir: &std::path::Path) -> Result<SettingsDraft, String> {
    let text = std::fs::read_to_string(dir.join(ember_assets::project::PROJECT_FILE))
        .map_err(|e| format!("{}: {e}", ember_assets::project::PROJECT_FILE))?;
    let project = Project::from_ron(&text).map_err(|e| e.to_string())?;
    let (actions_text, actions) = match &project.actions {
        Some(rel) => {
            let t = std::fs::read_to_string(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
            let map = ActionMap::from_ron(&t).map_err(|e| format!("{rel}: {e}"))?;
            (Some(t), Some(map))
        }
        None => (None, None),
    };
    Ok(SettingsDraft {
        text,
        original: project.clone(),
        project,
        actions_text,
        original_actions: actions.clone(),
        actions,
        listening: None,
        note: String::new(),
    })
}

/// What Project Settings saved.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedSettings {
    pub project: Project,
    pub actions: Option<ActionMap>,
}

/// Check `typed` into `draft` and write the files that changed, comments
/// kept. The message says what to fix.
pub fn save_settings(
    dir: &std::path::Path,
    draft: &mut SettingsDraft,
    typed: &settings_panel::Typed,
) -> Result<SavedSettings, String> {
    let mut project = draft.project.clone();
    if typed.name.is_empty() {
        return Err("The game needs a name".into());
    }
    project.name = typed.name.clone();
    project.version = if typed.version.is_empty() {
        "0.1.0".into()
    } else {
        typed.version.clone()
    };
    let scene = typed.main_scene.trim_start_matches("./").to_string();
    if !scene.ends_with(".escene") || !dir.join(&scene).is_file() {
        return Err(format!("First scene: no scene at {scene}"));
    }
    project.main_scene = scene;
    let size = |text: &str, what: &str| -> Result<u32, String> {
        text.parse::<u32>()
            .ok()
            .filter(|n| (1..=16384).contains(n))
            .ok_or_else(|| format!("{what}: a whole number of pixels, like 960"))
    };
    project.window.width = size(&typed.width, "Window width")?;
    project.window.height = size(&typed.height, "Window height")?;
    project.window.virtual_resolution = match (typed.canvas_w.is_empty(), typed.canvas_h.is_empty())
    {
        (true, true) => None,
        _ => Some((
            size(&typed.canvas_w, "Canvas width")?,
            size(&typed.canvas_h, "Canvas height")?,
        )),
    };
    // A map made here goes to actions.ron.
    if draft.actions.is_some() && project.actions.is_none() {
        project.actions = Some("actions.ron".into());
    }
    if let (Some(map), Some(rel)) = (&draft.actions, &project.actions)
        && Some(map) != draft.original_actions.as_ref()
    {
        if let Err(e) = map.validate() {
            return Err(e.to_string());
        }
        let original = draft.actions_text.clone().unwrap_or_else(|| {
            "// The game's input actions (ADR-052).\n(\n    actions: [\n    ],\n)\n".to_string()
        });
        let text = crate::settings::write_actions(&original, map);
        std::fs::write(dir.join(rel), &text).map_err(|e| format!("{rel}: {e}"))?;
        draft.actions_text = Some(text);
        draft.original_actions = Some(map.clone());
    }
    if project != draft.original {
        let text = crate::settings::write_project(&draft.text, &draft.original, &project);
        std::fs::write(dir.join(ember_assets::project::PROJECT_FILE), &text)
            .map_err(|e| format!("{}: {e}", ember_assets::project::PROJECT_FILE))?;
        draft.text = text;
        draft.original = project.clone();
    }
    draft.project = project.clone();
    Ok(SavedSettings {
        project,
        actions: draft.actions.clone(),
    })
}

/// An import setting as the status line says it (F3).
fn import_text(setting: crate::imports::ImportSetting) -> String {
    match setting {
        crate::imports::ImportSetting::Image { filter } => format!("filter {}", filter.name()),
        crate::imports::ImportSetting::Sound { volume, looping } => format!(
            "volume {}%{}",
            (volume * 100.0).round(),
            if looping { ", loops" } else { "" }
        ),
    }
}
