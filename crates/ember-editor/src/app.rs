//! The editor window: a node tree like any game, split into panels.
//!
//! ```text
//! EditorApp                 root: owns the Document, draws the preview
//! ├── MenuBar               File Edit Node Run Tools Help, their dropdowns
//! ├── Toolbar               toolbar row, Scene / Game tabs, status bar,
//! │                         the unsaved-changes dialog
//! ├── Outline               left dock: Scene tree | Project tabs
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

pub mod add_node;
pub mod alert;
pub mod atlas;
pub mod bridge_view;
pub mod console_view;
pub mod dev_parts;
pub mod dialog;
pub mod docks;
pub mod editor_settings;
pub mod flame;
pub mod gizmo;
pub mod inspector;
pub mod layout;
pub mod live_view;
pub mod menu;
pub mod outline;
pub mod output;
pub mod pace;
pub mod palette;
pub mod preview;
pub mod profiler_view;
pub mod project_tab;
pub mod prop_row;
pub mod script_view;
pub mod setting_row;
pub mod settings_panel;
pub mod shell_view;
pub mod sprite_view;
pub mod start;
pub mod style;
pub mod themes;
pub mod tile_view;
pub mod tool_strip;
pub mod toolbar;
pub mod zoom;
pub mod zoom_bar;

pub use add_node::{AddNodeDialog, ClassCard, ClassList};
pub use alert::{Alert, AlertText, Answer, UnsavedAlert};
pub use atlas::{AtlasView, CellPicked};
pub use console_view::{ConsoleInput, ConsolePanel, ModeChip, console_rect};
pub use dialog::preview_dialog;
pub use docks::{BottomTab, DockLayout, DockPlace, DockSide, Docks, LeftTab, RightTab};
pub use editor_settings::{EditorPage, EditorSettingsPanel};
pub use inspector::{
    Action, ConnectForm, Extras, InspectCommand, Inspector, MaterialView, NEW_SCRIPT, NEW_SHADER,
    NO_MATERIAL, Page, PickFor, ScriptView,
};
pub use layout::{EditorLayout, MENU_H, MIN_PREVIEW_H, MIN_PREVIEW_W, STATUS_H, TAB_H, TOP_H};
pub use live_view::{KeepSummary, LiveAsk, LiveInspector};
pub use menu::{Menu, MenuBar, MenuState};
pub use outline::{DockTab, Outline};
pub use output::{OutputPanel, output_rect};
pub use palette::{PALETTE_H, Palette, Tool, palette_rect};
pub use preview::{
    game_camera, node_box, node_rect, pick, preview_camera, preview_zoom, scene_bounds,
};
pub use profiler_view::{ProfilerPanel, profiler_rect};
pub use project_tab::{FileOp, InlineEdit, NewKind, ProjectTab};
pub use prop_row::{PropRow, RowEditor};
pub use script_view::ScriptPanel;
pub use settings_panel::{ActionEdit, Listen, SettingsPage, SettingsPanel};
pub use shell_view::{OpenShell, ShellPanel, ShellTabs, TerminalView, shell_rect};
pub use sprite_view::{FramePreview, SpriteField, SpritePanel, SpriteShow};
pub use tile_view::{AutotileGrid, SlotPicked, TileField, TilePanel, TileShow};
pub use tool_strip::ToolStrip;
pub use toolbar::{ChromeText, RunState, Toolbar};
pub use zoom::{SceneView, ViewCommand};
pub use zoom_bar::ZoomBar;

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
    /// Open the Add Node dialog, adding under the selection.
    OpenAddNode,
    /// Close it, adding nothing.
    CloseAddNode,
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
    /// The selected tile stops light, or lets it through (ADR-105).
    ToggleTileShadow,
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
    /// The Output's Clear on play switch (`general.clear_output_on_play`):
    /// each Play wipes the lines before it, instead of a divider.
    ClearOutputOnPlay(bool),
    /// The Shell tab of the bottom strip (D1): shows or hides it.
    ToggleShell,
    /// The Output tab, from the Shell's head.
    ShowOutput,
    NewShell,
    ShellTab(usize),
    CloseShell(usize),
    /// The Console tab of the bottom strip (D2): shows or hides it.
    ToggleConsole,
    ClearConsole,
    /// Run a line typed in the console (D2).
    ConsoleRun(String),
    /// The Profiler tab of the bottom strip (D3): shows or hides it.
    ToggleProfiler,
    /// The Pick button over the game view (ADR-106): while playing, a
    /// click in the game picks the node under it.
    TogglePick,
    /// The Profiler's Pause / Resume: hold its graph still (ADR-106).
    PauseProfiler,
    /// Show a frame of the Profiler's graph (`None`: the latest).
    PickProfilerFrame(Option<u64>),
    /// Run > Editor Bridge (MCP), or the menu bar's chip: turn the
    /// bridge on or off (D6).
    ToggleBridge,
    /// Help > a built-in demo: play it in a new editor window, on a copy
    /// of the sample game or on the start screen
    /// (`crate::demo::BUILT_IN`'s index). Only the menu sends it: the
    /// bridge has no way to start a demo.
    PlayDemo(usize),
    /// Project Settings (E6).
    OpenSettings,
    /// Project Settings on a page (D7.7).
    OpenSettingsPage(settings_panel::SettingsPage),
    CloseSettings,
    SaveSettings,
    ToggleResizable,
    ToggleFullscreen,
    ToggleSharpPixels,
    NextCanvasFit,
    /// A window-shape picture card (D7.7).
    SetCanvasFit(ember_assets::project::CanvasFit),
    ListenAction(usize, settings_panel::Listen),
    ClearAction(usize),
    RemoveAction(usize),
    AddAction(String),
    /// Unbind, rename an action of the Input map (D7.7).
    EditAction(usize, settings_panel::ActionEdit),
    /// Cancel, Esc or ✕ in Project Settings: closes it, asking first
    /// when something changed (D7.7).
    CancelSettings,
    /// Edit › Settings… (⌘,): Editor Settings on `page` (D7.7).
    OpenEditorSettings {
        page: editor_settings::EditorPage,
    },
    /// A change made in Editor Settings (D7.7).
    EditorSetting(editor_settings::Change),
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
    /// Start Play where the Play button plays (`general.play_default`),
    /// or Stop what runs (ADR-056).
    TogglePlay,
    /// Play the main scene in the editor or in a window, whatever the
    /// Play button's default: the ▾ menu, ⇧F5 (v0.4 D7.6).
    PlayIn(crate::prefs::PlayDefault),
    /// Stop the game and play it again, from the document as it is now
    /// (Run › Restart, Cmd+R).
    RestartGame,
    /// Hold the game, or go on (F7); one frame while held (F8).
    PauseGame,
    StepGame,
    /// The Scene tab's "Running" toggle while a game plays: its rows are
    /// the running tree's, or the scene's again.
    ToggleRunningTree,
    /// The live inspector's "Back to scene": the scene's inspector again.
    BackToScene,
    /// Show the scene picker (the left dock's Scenes tab, ADR-060).
    ShowScenes,
    /// Open the scene at this path (relative to the scene folder),
    /// asking first with unsaved changes.
    OpenScene(String),
    /// The next click in the preview places this file: a scene as an
    /// instance, an image as a `Sprite`, a sound as a player.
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
    /// The View menu and the zoom control: zoom, fit, frame (D7.4).
    View(zoom::ViewCommand),
    /// Show or hide a dock: the toolbar's dock buttons, Cmd+B,
    /// Opt+Cmd+B, Cmd+J (D7.3).
    ToggleDock(docks::DockSide),
    /// Show a dock on a tab: a rail's icon, the bottom strip's names, a
    /// bottom tab.
    OpenDock(docks::DockPlace),
    /// A splitter dragged a dock to this size.
    ResizeDock(docks::DockSide, f32),
    /// Shift+Cmd+F: the scene alone (every dock hidden), and back.
    SceneOnly,
    /// View > Reset Layout: the docks' first sizes and places.
    ResetLayout,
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
    /// Set (`Some` text) or put back the default of a parameter of the
    /// selection's material (v0.4 L2).
    SetMaterialParam {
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
    /// The Scene tab's eye, lock and row drags (v0.4 D7.5).
    Outline(outline::OutlineCommand),
    /// The inspector's scrubs, defaults and folds (v0.4 D7.5).
    Inspect(inspector::InspectCommand),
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
    pub shell: NodeId,
    pub console: NodeId,
    pub profiler: NodeId,
    pub sprites: NodeId,
    pub tiles: NodeId,
    /// The zoom control over the edit view (D7.4).
    pub zoom: NodeId,
    /// The gizmo's tools over the edit view (D7).
    pub tools: NodeId,
    /// The docks' splitters, rails and bottom strip (D7.3).
    pub docks: NodeId,
    /// The question asked before unsaved changes are lost (D7.7).
    pub alert: NodeId,
    /// Editor Settings (D7.7).
    pub editor_settings: NodeId,
    /// The Add Node dialog (D7.8).
    pub add_node: NodeId,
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
    /// The action row whose name is a field (D7.7).
    pub renaming: Option<usize>,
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
    /// Play draws the game with sharp pixels, as the project asks.
    pub sharp_pixels: bool,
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
    /// Editor Settings' state, and the theme file's watch (D7.7).
    pub prefs: editor_settings::PrefsState,
    /// Nodes locked in the scene view, per scene (editor-only, D7.5).
    pub locks: crate::locks::SceneLocks,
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
    /// What the pointer is over in the scene view (D7.5b).
    pub gizmo_hover: Option<gizmo::Hover>,
    /// The last hover worked out, and from what (v0.5): the pointer
    /// resting on the view does not search every node each frame.
    hover_memo: Option<(HoverKey, Option<gizmo::Hover>, u32)>,
    /// The pointer shape last asked of the window.
    pub cursor: ember_core::CursorIcon,
    /// How fast the editor draws: slower at rest.
    pub pace: pace::Pace,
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
    /// A shader file was saved: the edit view reads it again (L2).
    shaders_saved: bool,
    /// Seconds to the next look for scripts changed outside.
    script_poll: f32,
    /// Quitting was asked with an unsaved script: the next asks quits.
    script_quit_armed: bool,
    /// Project Settings, while open.
    pub settings: Option<SettingsDraft>,
    /// What the game printed and its errors, since the last Play (E7).
    pub output: Vec<OutputLine>,
    /// Errors of the Output panel seen on screen (the rest are counted
    /// on its tab, D7.3).
    output_errors_seen: usize,
    /// The docks' arrangement as last saved (D7.3).
    layout_saved: Option<serde_json::Value>,
    /// The layout the panels were last placed for.
    placed: Option<EditorLayout>,
    /// The console's lines and history (kept across Play), D2.
    pub console: crate::console::Console,
    /// Frames the console's line waits for the focus it asked for.
    console_focus_pending: u8,
    /// The Profiler tab turned the game's profiling on (D3).
    profiling_by_tab: bool,
    /// The last frames, for the Profiler tab's graph (ADR-106).
    profile_history: profiler_view::FrameHistory,
    /// The shells, in tab order, and the one shown.
    pub shells: Vec<OpenShell>,
    pub shell_current: usize,
    shell_count: usize,
    shell_font: Option<ember_servers::FontId>,
    /// Why no shell could start, shown in the panel's head.
    pub shell_note: String,
    /// A held key the shell repeats, and for how long it has been held.
    shell_repeat: Option<(Key, f32)>,
    shell_selecting: bool,
    shell_wheel: f32,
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
    /// The game playing in the editor while the Scene tab is in front
    /// (v0.4 D7.6): held aside, so nothing done on the Scene tab can
    /// reach it. The Game tab puts it back in `play`.
    backstage: Option<PlaySession>,
    /// The game holds (F7, or on the Scene tab), and the next frame is
    /// one step (F8).
    pub paused: bool,
    step_once: bool,
    /// The Scene tab paused the game (it goes on with the Game tab).
    scene_paused: bool,
    /// The game playing in its own window (⇧F5).
    play_window: Option<crate::play_window::PlayWindow>,
    /// The last Play: where, and from the open scene (Restart repeats it).
    last_play: Option<(crate::prefs::PlayDefault, bool)>,
    /// The game's frames a second, smoothed, for the "Playing" pill.
    pub fps: f32,
    /// Dev aid (`EMBER_EDITOR_PICK`): the running node at this path is
    /// picked once Play starts, for a picture of the live inspector.
    pub dev_pick: Option<String>,
    /// Dev aid (`EMBER_EDITOR_PLAY_MENU`): the Play menu opens, for a
    /// picture of it.
    pub dev_play_menu: bool,
    /// Dev aid (`EMBER_EDITOR_OPTION_LIST`): the selected node's
    /// inspector opens the list of this property (`process_mode`), a few
    /// frames in, for a picture of it; and the frames counted.
    pub dev_option_list: Option<(String, u32)>,
    /// Dev aid (`EMBER_EDITOR_ROW_MENU`): the selected node's row menu
    /// in the scene tree opens a few frames in; the frames counted.
    pub dev_row_menu: Option<u32>,
    /// Dev aid: the Project tab shown with this file selected (and its
    /// menu open), for pictures (`EMBER_EDITOR_PROJECT`).
    pub dev_project: Option<project_tab::DevProject>,
    /// Dev aid (`EMBER_EDITOR_ADD_FILTER`): typed in the Add Node
    /// search the first time it opens.
    pub dev_add_filter: Option<String>,
    /// Dev aid (`EMBER_EDITOR_PARTS`): the file the UI's parts are
    /// written to ([`dev_parts`]), and what was last written.
    pub dev_parts: Option<std::path::PathBuf>,
    dev_parts_written: Option<String>,
    /// The Game tree and the live inspector while playing (D4).
    live: live_view::LiveView,
    /// The editor bridge (D6, ADR-103): off unless the user turns it on.
    pub bridge: crate::bridge::BridgeSlot,
    /// A drag that pans the edit view, and each scene's view (D7.4).
    pub view_state: zoom::ViewState,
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
            prefs: editor_settings::PrefsState::default(),
            locks: Default::default(),
            files_stale: true,
            dragging: None,
            mode: gizmo::Mode::Move,
            also: Vec::new(),
            gizmo_drag: None,
            gizmo_hover: None,
            hover_memo: None,
            cursor: ember_core::CursorIcon::Default,
            pace: pace::Pace::default(),
            grid: 16.0,
            show_grid: false,
            clipboard: Vec::new(),
            scripts: Vec::new(),
            script_current: 0,
            script_view: false,
            play_script: false,
            script_error: String::new(),
            script_checked: None,
            shaders_saved: false,
            script_poll: 1.0,
            script_quit_armed: false,
            settings: None,
            output: Vec::new(),
            output_errors_seen: 0,
            layout_saved: None,
            placed: None,
            console: crate::console::Console::default(),
            console_focus_pending: 0,
            profiling_by_tab: false,
            profile_history: profiler_view::FrameHistory::default(),
            shells: Vec::new(),
            shell_current: 0,
            shell_count: 0,
            shell_font: None,
            shell_note: String::new(),
            shell_repeat: None,
            shell_selecting: false,
            shell_wheel: 0.0,
            sprites: None,
            sprite_view: false,
            sprite_close_armed: false,
            tiles: None,
            tile_view: false,
            tile_close_armed: false,
            terrain: false,
            playing_scene: None,
            backstage: None,
            paused: false,
            step_once: false,
            scene_paused: false,
            play_window: None,
            last_play: None,
            fps: 0.0,
            dev_pick: None,
            dev_play_menu: false,
            dev_option_list: None,
            dev_row_menu: None,
            dev_parts: None,
            dev_parts_written: None,
            dev_project: None,
            dev_add_filter: None,
            live: live_view::LiveView::default(),
            bridge: crate::bridge::BridgeSlot::default(),
            view_state: zoom::ViewState::default(),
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
            sharp_pixels: false,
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
    /// Keep the recent games and the editor's settings (the docks'
    /// arrangement, D7.3) in `store`'s folder; the docks are read from
    /// there now.
    pub fn with_storage(mut self, store: Storage) -> Self {
        self.locks = crate::locks::SceneLocks::load(&store);
        self.storage = Some(store);
        self.load_layout();
        self
    }

    /// Close the game and show the start screen in `mode`, or ask first
    /// with unsaved changes.
    fn request_leave(&mut self, mode: StartMode, ctx: &mut NodeContext, panels: Panels) {
        if self.running() {
            self.stop("Stopped");
        }
        if !self.doc.is_dirty() {
            self.leave(mode, ctx);
            return;
        }
        self.quit_armed = false;
        self.pending_open = None;
        self.pending_leave = Some(mode);
        let next = match mode {
            StartMode::Home => "You are closing the game.".to_string(),
            StartMode::NewGame => "You are making a new game.".to_string(),
            StartMode::OpenGame => "You are opening another game.".to_string(),
        };
        self.ask_unsaved(ctx.tree(), panels, &next);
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

    /// A game runs: in the editor (its picture in front or held on the
    /// Scene tab) or in its own window.
    pub fn is_playing(&self) -> bool {
        self.running()
    }

    /// A game runs, here or in a window (D7.6).
    pub fn running(&self) -> bool {
        self.play.is_some() || self.backstage.is_some() || self.play_window.is_some()
    }

    /// The running game's picture is in front (the Game tab), not the
    /// scene: editing is off.
    pub fn game_front(&self) -> bool {
        self.play.is_some()
    }

    /// The game runs in its own window (⇧F5).
    pub fn plays_in_window(&self) -> bool {
        self.play_window.is_some()
    }

    /// Where the Play button plays: `general.play_default` in the
    /// editor's settings (kept up to date by Editor Settings).
    pub fn play_default(&self) -> crate::prefs::PlayDefault {
        self.prefs.current.play_default()
    }

    /// The game playing in the editor, in front or held on the Scene
    /// tab, for tests and tools.
    pub fn play_session_any(&self) -> Option<&PlaySession> {
        self.play.as_ref().or(self.backstage.as_ref())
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
        if self.running() {
            return;
        }
        self.doc.end_stroke();
        self.last_cell = None;
        self.hover = None;
        self.quit_armed = false;
        self.placing = None;
        let unsaved: std::collections::HashMap<String, String> = self
            .scripts
            .iter()
            .filter(|s| s.is_dirty())
            .map(|s| (s.path.clone(), s.text.clone()))
            .collect();
        let main = if current { None } else { self.main_scene() };
        let what = main.clone().unwrap_or_else(|| self.play_name());
        self.begin_play_output(&what);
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
                self.play = Some(play);
                self.status = match &main {
                    Some(rel) => format!("Playing the game from {rel} — F5 stops"),
                    None => "Playing this scene — F5 stops".into(),
                };
                self.playing_scene = main;
                self.paused = false;
                self.scene_paused = false;
                self.step_once = false;
                self.fps = 0.0;
                self.last_play = Some((crate::prefs::PlayDefault::Editor, current));
            }
            Err(e) => {
                self.output
                    .push(OutputLine::Error(format!("Cannot play: {e}")));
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
                    short_path(&done.dir, &dir),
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
                // The whole message (paths, commands) goes to Output; the
                // status bar gets its first sentence.
                let full = format!("Cannot export for {label}: {e}");
                self.status = format!("{} (details in Output)", status_sentence(&full));
                self.output.push(OutputLine::Error(full));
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
    /// Stop Play: drop the play tree (in front or held on the Scene tab)
    /// or end the game's window; the document is as it was.
    pub fn stop(&mut self, why: &str) {
        self.play_script = false;
        self.paused = false;
        self.scene_paused = false;
        self.step_once = false;
        if let Some(window) = self.play_window.take() {
            self.output.extend(window.stop());
            self.output.push(OutputLine::Info(why.to_string()));
            self.status = why.to_string();
        }
        if let Some(mut play) = self.play.take().or_else(|| self.backstage.take()) {
            self.output.extend(play.take_output());
            self.output.push(OutputLine::Info(why.to_string()));
            self.status = why.to_string();
            self.inspector_stale = true;
            self.playing_scene = None;
            self.outline_stale = true;
        }
    }

    /// Play the game in its own `ember-player` window (⇧F5, D7.6): from
    /// its main scene, or the open one with `current`. The scene and the
    /// scripts are saved first, since the player reads the files; what
    /// the game prints comes to the Output tab.
    pub fn play_in_window(&mut self, current: bool) {
        if self.running() {
            return;
        }
        let Some((dir, _)) = self.project.clone() else {
            let why = "Play in a window needs a game folder (File › Open Game…)";
            self.output.push(OutputLine::Error(why.into()));
            self.status = why.into();
            return;
        };
        self.doc.end_stroke();
        let what = if current {
            self.play_name()
        } else {
            self.main_scene().unwrap_or_else(|| "the game".into())
        };
        self.begin_play_output(&format!("{what} in a window"));
        let mut saved = Vec::new();
        if self.doc.is_dirty() {
            if !self.save() {
                return;
            }
            saved.push(self.file_name());
        }
        for i in 0..self.scripts.len() {
            if !self.scripts[i].is_dirty() {
                continue;
            }
            let s = &mut self.scripts[i];
            if let Err(e) = write_file(&dir.join(&s.path), s.text.as_bytes()) {
                self.status = format!("Cannot play in a window: {}: {e}", s.path);
                self.output.push(OutputLine::Error(self.status.clone()));
                return;
            }
            s.saved = s.text.clone();
            saved.push(s.path.clone());
        }
        if !saved.is_empty() {
            self.output.push(OutputLine::Info(format!(
                "Saved {} for the player",
                saved.join(", ")
            )));
            self.files_stale = true;
        }
        let scene = if current {
            self.doc
                .path()
                .and_then(|p| p.strip_prefix(&dir).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        } else {
            None
        };
        let player = crate::export::player_dir()
            .map(|d| crate::play_window::player_in(&d))
            .unwrap_or_else(|| crate::play_window::player_in(std::path::Path::new(".")));
        match crate::play_window::PlayWindow::start(&player, &dir, scene.as_deref()) {
            Ok(window) => {
                self.status = "Playing in a window — F5 or Stop ends it".into();
                self.play_window = Some(window);
                self.last_play = Some((crate::prefs::PlayDefault::Window, current));
            }
            Err(e) => {
                self.status = format!("Cannot play in a window: {e}");
                self.output.push(OutputLine::Error(self.status.clone()));
            }
        }
        self.inspector_stale = true;
    }

    /// The Output as a Play starts: a divider naming `what` and the
    /// time (`Playing main.escene · 14:39`) after the lines of the Plays
    /// before, or a clean slate with `general.clear_output_on_play`.
    fn begin_play_output(&mut self, what: &str) {
        if self.prefs.current.clear_output_on_play() {
            self.output.clear();
        }
        let now = crate::clock::now_hms();
        let hm = now.get(..5).unwrap_or(&now);
        self.output
            .push(OutputLine::Divider(format!("Playing {what} · {hm}")));
    }

    /// The open scene as a Play's divider names it: its file, or "the
    /// unsaved scene".
    fn play_name(&self) -> String {
        if self.doc.path().is_some() {
            self.file_name()
        } else {
            "the unsaved scene".into()
        }
    }

    /// Turn the Output's Clear on play on or off, and save it.
    fn set_clear_output_on_play(&mut self, on: bool) {
        self.prefs.current.set_clear_output_on_play(on);
        // Editor Settings' Cancel, if open, keeps it.
        if let Some(before) = self.prefs.before.as_mut() {
            before.set_clear_output_on_play(on);
        }
        self.save_prefs();
    }

    /// Clear on play is on (`general.clear_output_on_play`).
    pub fn clears_output_on_play(&self) -> bool {
        self.prefs.current.clear_output_on_play()
    }

    /// Start a game where `place` says, from the open scene with
    /// `current`.
    fn start_game(
        &mut self,
        place: crate::prefs::PlayDefault,
        current: bool,
        rendering: &mut dyn ember_servers::RenderingServer,
    ) {
        match place {
            crate::prefs::PlayDefault::Editor => self.play_scene(rendering, current),
            crate::prefs::PlayDefault::Window => self.play_in_window(current),
        }
    }

    /// Each frame while the game has its own window: its lines to the
    /// Output tab, and back to editing when it ends.
    fn poll_window(&mut self) {
        let Some(window) = self.play_window.as_mut() else {
            return;
        };
        let lines = window.take_output();
        let state = window.poll();
        self.output.extend(lines);
        self.sync_profiling();
        self.record_window_profiles();
        if let crate::play_window::WindowState::Exited(code) = state {
            let mut window = self.play_window.take().expect("polled");
            self.output.extend(window.finish());
            match code {
                Some(0) => {
                    self.output
                        .push(OutputLine::Info("The game's window closed".into()));
                    self.status = "The game's window closed".into();
                }
                Some(code) => {
                    self.output.push(OutputLine::Error(format!(
                        "The game's window closed with exit code {code}"
                    )));
                    self.status = format!("The game ended with exit code {code}: see Output");
                }
                None => {
                    self.output
                        .push(OutputLine::Error("The game's window was ended".into()));
                    self.status = "The game's window was ended".into();
                }
            }
        }
    }

    /// The Scene tab while the game plays here (D7.6): the game goes
    /// aside (held when `general.pause_on_scene_tab`), the scene is
    /// edited as when stopped.
    fn show_scene_tab(&mut self, ctx: &mut NodeContext) {
        if self.play_script {
            self.store_script_text(ctx.tree());
            self.play_script = false;
            self.push_scripts_to_play(true);
        }
        let Some(play) = self.play.take() else { return };
        self.backstage = Some(play);
        self.set_picking(false);
        let hold = self.prefs.current.pause_on_scene_tab();
        self.scene_paused = hold;
        self.script_view = false;
        self.sprite_view = false;
        self.tile_view = false;
        self.outline_stale = true;
        self.inspector_stale = true;
        self.status = if hold {
            "The game holds while you edit the scene: the Game tab goes back to it".into()
        } else {
            "The game runs on while you edit the scene: the Game tab goes back to it".into()
        };
    }

    /// The Game tab while the game is held aside: its picture again.
    fn show_game_tab(&mut self) {
        let Some(play) = self.backstage.take() else {
            return;
        };
        self.doc.end_stroke();
        self.gizmo_drag = None;
        self.placing = None;
        self.play = Some(play);
        self.scene_paused = false;
        self.script_view = false;
        self.sprite_view = false;
        self.tile_view = false;
        self.inspector_stale = true;
        self.status = "Playing — F5 stops".into();
    }

    /// One frame of the game held aside, when the Scene tab does not
    /// hold it: it runs on with no input (and draws nowhere).
    fn backstage_frame(&mut self, dt: f32, rendering: &mut dyn ember_servers::RenderingServer) {
        if self.backstage.is_none() || self.scene_paused || self.paused {
            return;
        }
        std::mem::swap(&mut self.play, &mut self.backstage);
        self.play_frame(dt, &Input::default(), rendering);
        std::mem::swap(&mut self.play, &mut self.backstage);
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
                self.status = "Playing — F5 stops".into();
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
                && !shift
                && pressed(Key::F)
                && let Some(r) = node_mut::<UiRoot>(tree, panels.ui_root)
            {
                r.request_focus(Some(find));
            }
        }
        if ctrl && pressed(Key::S) && self.save_script(tree) {
            self.push_scripts_to_play(false);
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
        self.sync_profiling();
        let Some(play) = self.play.as_mut() else {
            return;
        };
        if dt > 0.0 {
            let now = 1.0 / dt;
            self.fps = if self.fps <= 0.0 {
                now
            } else {
                self.fps + (now - self.fps) * 0.1
            };
        }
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
        self.record_profile();
        self.output.extend(lines);
        if self.output.len() > output::OUTPUT_KEEP {
            let extra = self.output.len() - output::OUTPUT_KEEP;
            self.output.drain(..extra);
        }
        if let PlayStep::Failed(e) = &step {
            self.output.push(OutputLine::Error(e.clone()));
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

    /// Draw Play with sharp pixels (the project's `sharp_pixels`).
    pub fn with_sharp_pixels(mut self, on: bool) -> Self {
        self.sharp_pixels = on;
        self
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
            let docs = info.as_ref().map(|i| i.docs.clone()).unwrap_or_default();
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
                docs,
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
            material: self.material_view(id),
        }
    }

    /// The Material section of `id`'s inspector, if it has a material.
    fn material_view(&self, id: NodeId) -> Option<inspector::MaterialView> {
        let node = self.doc.tree().get(id)?;
        let m = node.material()?;
        if m.name.trim().is_empty() {
            return None;
        }
        let mut params = Vec::new();
        let mut ranges = std::collections::BTreeMap::new();
        let mut defaults = std::collections::BTreeMap::new();
        let code = m.code();
        if let Some(code) = &code {
            for p in &code.params {
                if let Some(r) = p.range {
                    ranges.insert(p.name.clone(), r);
                }
                defaults.insert(p.name.clone(), p.default.clone());
                let set = m.params.get(&p.name);
                params.push((
                    p.name.clone(),
                    set.unwrap_or(&p.default).clone(),
                    set.is_some(),
                    p.tooltip(),
                ));
            }
        }
        for (k, v) in &m.params.0 {
            if !params.iter().any(|(p, ..)| p == k) {
                let tip = "The shader has no parameter by this name. × takes it out of the scene.";
                params.push((k.clone(), v.clone(), true, tip.to_string()));
            }
        }
        let error = m.slot.error().map(str::to_string).or_else(|| {
            code.is_none()
                .then(|| format!("{}: not loaded", m.name.trim()))
        });
        Some(inspector::MaterialView {
            name: m.name.to_string(),
            params,
            ranges,
            defaults,
            error,
        })
    }

    /// What the `Tween` `id` can move, for its `property`'s list: its
    /// target's properties of a kind a tween moves (a number, a Vec2, a
    /// colour), then the target's script exports of such a kind, then its
    /// material's parameters as `material_params/<name>` (a float, a vec2
    /// or a colour). `Err` says why there is nothing to choose from.
    fn tween_choices(&mut self, id: NodeId) -> Result<Vec<String>, String> {
        use ember_scene::ClassDbNodes;
        use ember_servers::ParamKind;
        let tree = self.doc.tree();
        let target = tree
            .get(id)
            .and_then(|n| n.get_property("target"))
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "..".to_string());
        let Some(to) = tree.find(id, target.trim()) else {
            return Err(format!(
                "The tween's target `{target}` names no node: set its target first \
                 (a path from the tween, `..` is its parent)"
            ));
        };
        let class = self.doc.class_of(to).unwrap_or("");
        // A fresh node of the class says whether an integer takes the
        // numbers with a fraction a tween writes.
        let mut fresh = self.doc.classes().instantiate_node(class);
        let mut items: Vec<String> = Vec::new();
        for (key, value) in self.doc.properties(to).unwrap_or_default() {
            let moves = match value {
                Variant::Float(_) | Variant::Vec2(_) | Variant::Color(_) => true,
                Variant::Int(i) => fresh
                    .as_mut()
                    .is_some_and(|n| n.set_property(key, &Variant::Float(i as f64))),
                _ => false,
            };
            if moves {
                items.push(key.to_string());
            }
        }
        if let Some(path) = self.doc.script_of(to).map(|s| s.path.clone())
            && let Ok(info) = self.script_info(&path)
        {
            for (key, value) in &info.exports {
                let moves = matches!(
                    value,
                    Variant::Float(_) | Variant::Int(_) | Variant::Vec2(_) | Variant::Color(_)
                );
                if moves && !items.contains(key) {
                    items.push(key.clone());
                }
            }
        }
        if let Some(code) = self
            .doc
            .tree()
            .get(to)
            .and_then(|n| n.material())
            .and_then(|m| m.code())
        {
            for p in &code.params {
                if !matches!(p.kind, ParamKind::Int | ParamKind::Bool) {
                    items.push(format!("{}{}", ember_scene::material::PARAM_PATH, p.name));
                }
            }
        }
        if items.is_empty() {
            let name = self.doc.tree().get(to).map_or("", |n| n.name());
            return Err(format!("`{name}` ({class}) has nothing a tween can move"));
        }
        Ok(items)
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
            C::Pick(inspector::PickFor::Property(key))
                if (self.doc.class_of(id).unwrap_or(""), key) == inspector::TWEEN_PROPERTY =>
            {
                match self.tween_choices(id) {
                    Ok(items) => {
                        if let Some(p) = self.panels {
                            let layout = self.layout;
                            with_panel::<Inspector>(ctx, p.inspector, |i, ctx| {
                                i.open_picker(
                                    ctx,
                                    &layout,
                                    inspector::PickFor::Property(key),
                                    "Choose what it moves",
                                    items,
                                )
                            });
                        }
                    }
                    Err(why) => self.status = why,
                }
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
                if what == inspector::PickFor::Property("material") {
                    // The built-in shaders first, then the project's.
                    let builtins = ember_servers::Builtin::NAMES.iter().map(|n| n.to_string());
                    items = [inspector::NO_MATERIAL, inspector::NEW_SHADER]
                        .into_iter()
                        .map(str::to_string)
                        .chain(builtins)
                        .chain(items)
                        .collect();
                }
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
            C::SetResource("material", rel) if rel == inspector::NEW_SHADER => {
                let Some(files) = self.files_root().map(ProjectFiles::new) else {
                    self.status = "No project folder".into();
                    return;
                };
                let base = file_stem_of(self.doc.tree().get(id).map(|n| n.name()).unwrap_or(""));
                let made = (1..100).find_map(|n| {
                    let name = if n == 1 {
                        base.clone()
                    } else {
                        format!("{base}_{n}")
                    };
                    files.new_shader("shaders", &name).ok()
                });
                match made {
                    Some(rel) => {
                        self.files_stale = true;
                        let r =
                            self.doc
                                .set_property(id, "material", &Variant::String(rel.clone()));
                        self.report(&format!("Created {rel}: edit it in the script view"), r);
                        self.open_script(&rel, ctx);
                    }
                    None => self.status = "Cannot create a shader in shaders/".into(),
                }
            }
            C::SetResource(key, rel) => {
                let rel = if key == "material" && rel == inspector::NO_MATERIAL {
                    String::new()
                } else {
                    rel
                };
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
                let base = file_stem_of(self.doc.tree().get(id).map(|n| n.name()).unwrap_or(""));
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
            C::SetMaterialParam { key, text } => {
                let Some(view) = self.material_view(id) else {
                    self.status = "The node has no material".into();
                    return;
                };
                let mut params = self
                    .doc
                    .tree()
                    .get(id)
                    .and_then(|n| n.material().map(|m| m.params.clone()))
                    .unwrap_or_default();
                let r = match text {
                    None => {
                        params.reset(&key);
                        Ok(())
                    }
                    Some(text) => {
                        let current = view
                            .params
                            .iter()
                            .find(|(k, ..)| *k == key)
                            .map(|(_, v, ..)| v.clone())
                            .unwrap_or(Variant::Float(0.0));
                        match crate::value::parse_like(&current, &text) {
                            Ok(v) => {
                                params.set(&key, v);
                                Ok(())
                            }
                            Err(expected) => Err(crate::EditorError::BadValue {
                                key: key.clone(),
                                expected,
                            }),
                        }
                    }
                };
                let r = r.and_then(|()| {
                    self.doc
                        .set_property(id, "material_params", &Variant::Map(params.0))
                });
                self.report(&format!("Set {key}"), r);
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
            C::ToggleTileShadow => self.edit_tiles(|d| {
                let t = d
                    .tile
                    .and_then(|i| d.set.tiles.get_mut(i))
                    .ok_or("Select a tile first")?;
                if !t.collides {
                    return Err("Only a tile that collides casts a shadow".into());
                }
                t.casts_shadow = !t.casts_shadow;
                Ok(if t.casts_shadow {
                    format!("{} stops light", t.symbol)
                } else {
                    format!("{} lets light through", t.symbol)
                })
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
                    Listen::Any if !input.keys_pressed.is_empty() => {
                        let k = input.keys_pressed[0];
                        if !action.keys.contains(&k) {
                            action.keys.push(k);
                        }
                        d.listening = None;
                        d.note = format!("{} on {k:?}", action.name);
                    }
                    Listen::Pad | Listen::Any => {
                        // A stick or a trigger pushed past halfway binds
                        // its axis (analog); else the next button.
                        let pushed = ember_input::GamepadAxis::ALL
                            .into_iter()
                            .find(|a| input.gamepad_axis(*a) > 0.5);
                        if let Some(a) = pushed {
                            if !action.axes.contains(&a) {
                                action.axes.push(a);
                            }
                            d.listening = None;
                            d.note = format!("{} on pad {a:?}", action.name);
                        } else if let Some(&b) = input.gamepad_pressed.first() {
                            if !action.gamepad.contains(&b) {
                                action.gamepad.push(b);
                            }
                            d.listening = None;
                            d.note = format!("{} on pad {b:?}", action.name);
                        }
                    }
                }
            }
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
            C::OpenSettingsPage(page) => {
                self.settings_command(C::OpenSettings, ctx);
                if self.settings.is_some() {
                    with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| {
                        sp.show_page(ctx.tree(), page)
                    });
                }
            }
            C::CloseSettings => {
                self.settings = None;
                hide_alert(ctx.tree(), p);
                with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| sp.close(ctx.tree()));
            }
            C::CancelSettings => self.cancel_settings(ctx.tree(), p),
            C::SetCanvasFit(fit) => {
                if let Some(d) = self.settings.as_mut() {
                    d.project.window.fit = fit;
                }
            }
            C::EditAction(i, edit) => self.edit_action(i, edit, ctx.tree(), p),
            C::SaveSettings => {
                hide_alert(ctx.tree(), p);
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
                        self.sharp_pixels = w.sharp_pixels && w.virtual_resolution.is_some();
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
            C::ToggleFullscreen => {
                if let Some(d) = self.settings.as_mut() {
                    d.project.window.fullscreen = !d.project.window.fullscreen;
                }
            }
            C::ToggleSharpPixels => {
                if let Some(d) = self.settings.as_mut() {
                    d.project.window.sharp_pixels = !d.project.window.sharp_pixels;
                }
            }
            C::NextCanvasFit => {
                if let Some(d) = self.settings.as_mut() {
                    use ember_assets::project::CanvasFit;
                    let now = d.project.window.fit as usize;
                    d.project.window.fit = CanvasFit::ALL[(now + 1) % CanvasFit::ALL.len()];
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
                    a.axes.clear();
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
        let result = if path.ends_with(".eshader") {
            // A shader: its parameters and `fragment` (the GPU's own
            // compiler speaks when it draws).
            ember_servers::ShaderCode::parse(&path, &text)
                .map(|_| ())
                .map_err(|e| e.to_string())
        } else {
            ember_script::LuaHost::new(move |p| {
                if p == reader_path {
                    Some(text.clone())
                } else {
                    std::fs::read_to_string(root.as_ref()?.join(p)).ok()
                }
            })
            .map(|h| h.with_print(|_| {}).with_time_limit(CHECK_LIMIT))
            .map_err(|e| e.to_string())
            .and_then(|host| host.describe(&path))
            .map(|_| ())
        };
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
                self.shaders_saved |= path.ends_with(".eshader");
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

    /// Move the selection by `by` scene pixels: one undo step.
    /// Each node moves in its own parent's space (D7.5b).
    pub fn nudge(&mut self, by: Vec2) {
        let edits = gizmo::nudge_edits(&self.doc, &self.selection(), by);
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
        let name = rel.rsplit('/').next().unwrap_or(rel);
        self.ask_unsaved(ctx.tree(), panels, &format!("You are opening {name}."));
        self.status = format!("Unsaved changes: save them before opening {rel}?");
    }

    /// Run the document's pending `ready` calls against the preview's
    /// muted servers (the nodes load their files through the
    /// document's own `AssetServer`).
    /// Load the icon sheet for the screen (D7.2) and give it to the
    /// toolbar and the left dock. Once: a second `ready` keeps it.
    fn install_icons(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        if node_mut::<Toolbar>(ctx.tree(), p.toolbar).is_none_or(|t| t.icons.is_some()) {
            return;
        }
        let Some(sheet) = crate::icons::IconSheet::load(ctx.render()) else {
            return;
        };
        let tree = ctx.tree();
        if let Some(mut t) = node_mut::<Toolbar>(tree, p.toolbar).cloned() {
            t.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<Toolbar>(tree, p.toolbar) {
                *slot = t;
            }
        }
        if let Some(mut o) = node_mut::<Outline>(tree, p.outline).cloned() {
            o.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<Outline>(tree, p.outline) {
                *slot = o;
            }
        }
        if let Some(mut d) = node_mut::<Docks>(tree, p.docks).cloned() {
            d.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<Docks>(tree, p.docks) {
                *slot = d;
            }
        }
        if let Some(o) = node_mut::<OutputPanel>(tree, p.output).cloned() {
            o.set_icons(tree, sheet);
        }
        // The dialogs (D7.7).
        if let Some(mut sp) = node_mut::<SettingsPanel>(tree, p.settings).cloned() {
            sp.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<SettingsPanel>(tree, p.settings) {
                *slot = sp;
            }
        }
        if let Some(a) = node_mut::<UnsavedAlert>(tree, p.alert).cloned() {
            a.alert.set_icons(tree, sheet);
        }
        if let Some(mut es) = node_mut::<EditorSettingsPanel>(tree, p.editor_settings).cloned() {
            es.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<EditorSettingsPanel>(tree, p.editor_settings) {
                *slot = es;
            }
        }
        if let Some(mut a) = node_mut::<AddNodeDialog>(tree, p.add_node).cloned() {
            a.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<AddNodeDialog>(tree, p.add_node) {
                *slot = a;
            }
        }
        if let Some(c) = node_mut::<ConsolePanel>(tree, p.console).cloned() {
            c.set_icons(tree, sheet);
        }
        if let Some(sh) = node_mut::<ShellPanel>(tree, p.shell).cloned() {
            sh.set_icons(tree, sheet);
        }
        if let Some(mut pr) = node_mut::<ProfilerPanel>(tree, p.profiler).cloned() {
            pr.set_icons(tree, sheet);
            if let Some(slot) = node_mut::<ProfilerPanel>(tree, p.profiler) {
                *slot = pr;
            }
        }
        if let Some(z) = node_mut::<ZoomBar>(tree, p.zoom).cloned() {
            z.set_icons(tree, sheet);
        }
        if let Some(t) = node_mut::<ToolStrip>(tree, p.tools).cloned() {
            t.set_icons(tree, sheet);
        }
        if let Some(i) = node_mut::<Inspector>(tree, p.inspector) {
            i.set_icons(sheet);
        }
        self.outline_stale = true;
        self.inspector_stale = true;
    }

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
        // Shaders saved in the script view, then what the nodes found
        // wrong with their materials (v0.4 L2): errors in Output.
        let mut errors = Vec::new();
        if std::mem::take(&mut self.shaders_saved) {
            errors.extend(
                self.doc
                    .reload_shaders(servers.rendering)
                    .into_iter()
                    .map(|(_, e)| format!("{e} (the shader before it goes on)")),
            );
        }
        errors.extend(self.doc.take_errors());
        if let Some(last) = errors.last() {
            self.status = last.clone();
        }
        self.output
            .extend(errors.into_iter().map(OutputLine::Error));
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
        let from = self.doc.path().map(Path::to_path_buf);
        self.doc = doc;
        self.ready_doc(ctx.render());
        self.swap_scene_view(from);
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
    /// preview places the file under the root (one undoable edit: an
    /// instance, a `Sprite`, a sound's player) and selects it.
    fn place_click(&mut self, input: &Input, tree: &mut NodeTree, panels: Panels) {
        let Some(rel) = self.placing.clone() else {
            return;
        };
        let pos = input.mouse_pos;
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels, pos);
        let (_, cell) = self.placement_at(pos);
        let kind_of = FileKind::of_name(&rel);
        self.hover = if over && kind_of.is_none_or(|k| k == FileKind::Scene) {
            cell
        } else {
            None
        };
        if !over || !input.mouse_left_pressed {
            return;
        }
        self.placing = None;
        self.hover = None;
        let kind = kind_of.unwrap_or(FileKind::Scene);
        self.drop_file(&rel, kind, pos);
    }

    fn save(&mut self) -> bool {
        match self.doc.save() {
            Ok(()) => {
                let name = self.current_scene().unwrap_or_else(|| self.file_name());
                self.output.push(OutputLine::Info(format!("Saved {name}")));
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
                | EditorCommand::SetMaterialParam { .. }
                | EditorCommand::Group { .. }
                | EditorCommand::StartConnect(_)
                | EditorCommand::Connect { .. }
                | EditorCommand::Disconnect(_) => self.node_extra(command, ctx),
                EditorCommand::ToggleGrid => self.toggle_grid(),
                EditorCommand::View(command) => {
                    self.view_command(command);
                    // The control's buttons keep no focus: Space pans.
                    if let Some(root) = node_mut::<UiRoot>(ctx.tree(), panels.ui_root) {
                        root.request_focus(None);
                    }
                }
                EditorCommand::Rename(name) => self.rename_selected(&name),
                EditorCommand::Shift(shift) => self.shift_selected(shift),
                EditorCommand::Outline(c) => self.outline_command(c),
                EditorCommand::Inspect(c) => self.inspect_command(c),
                EditorCommand::OpenAddNode => self.open_add_node(ctx.tree(), panels),
                EditorCommand::CloseAddNode => {
                    self.close_add_node(ctx.tree(), panels, None);
                    self.status = "Nothing added".into();
                }
                EditorCommand::Add(class) => {
                    self.close_add_node(ctx.tree(), panels, Some(class));
                    self.show_dock(ctx, DockTab::Scene);
                    self.add_class(class);
                }
                EditorCommand::FocusRename => self.focus_rename(ctx.tree(), panels),
                EditorCommand::Quit => return self.request_close(ctx.tree(), panels),
                EditorCommand::SaveAndQuit => {
                    hide_alert(ctx.tree(), panels);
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
                    hide_alert(ctx.tree(), panels);
                    if let Some(mode) = self.pending_leave.take() {
                        self.leave(mode, ctx);
                        return true;
                    }
                    let Some(next) = self.pending_open.take() else {
                        return false;
                    };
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
                | EditorCommand::ToggleTileShadow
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
                EditorCommand::ToggleOutput
                | EditorCommand::ToggleProfiler
                | EditorCommand::ToggleDock(_)
                | EditorCommand::OpenDock(_)
                | EditorCommand::ResizeDock(..)
                | EditorCommand::SceneOnly
                | EditorCommand::ResetLayout => self.dock_command(command, ctx),
                EditorCommand::ToggleConsole
                | EditorCommand::ClearConsole
                | EditorCommand::ConsoleRun(_) => self.console_command(command, ctx),
                EditorCommand::ToggleBridge => self.toggle_bridge(),
                EditorCommand::PlayDemo(index) => self.play_demo(index),
                EditorCommand::TogglePick => self.set_picking(!self.picking()),
                EditorCommand::PauseProfiler => {
                    self.pause_profiler(!self.profile_history.paused);
                }
                EditorCommand::PickProfilerFrame(frame) => self.pick_profiler_frame(frame),
                EditorCommand::ToggleShell
                | EditorCommand::ShowOutput
                | EditorCommand::NewShell
                | EditorCommand::ShellTab(_)
                | EditorCommand::CloseShell(_) => self.shell_command(command, ctx),
                EditorCommand::ClearOutput => self.output.clear(),
                EditorCommand::ClearOutputOnPlay(on) => {
                    self.set_clear_output_on_play(on);
                    // Editor Settings has the same switch.
                    if self.prefs.open {
                        self.sync_prefs(ctx.tree(), panels);
                    }
                }
                EditorCommand::OpenSettings
                | EditorCommand::OpenSettingsPage(_)
                | EditorCommand::CloseSettings
                | EditorCommand::SaveSettings
                | EditorCommand::ToggleResizable
                | EditorCommand::ToggleFullscreen
                | EditorCommand::ToggleSharpPixels
                | EditorCommand::NextCanvasFit
                | EditorCommand::SetCanvasFit(_)
                | EditorCommand::EditAction(..)
                | EditorCommand::CancelSettings
                | EditorCommand::ListenAction(..)
                | EditorCommand::ClearAction(_)
                | EditorCommand::RemoveAction(_)
                | EditorCommand::AddAction(_) => self.settings_command(command, ctx),
                EditorCommand::OpenEditorSettings { page } => {
                    self.open_editor_settings(page, ctx.tree(), panels);
                }
                EditorCommand::EditorSetting(change) => self.editor_setting(change, ctx, panels),
                EditorCommand::TogglePlay
                | EditorCommand::ViewGame
                | EditorCommand::PlayIn(_)
                | EditorCommand::RestartGame
                | EditorCommand::PauseGame
                | EditorCommand::StepGame => {}
                EditorCommand::ToggleRunningTree => {
                    self.live_tree(!self.live_tree_on());
                }
                EditorCommand::BackToScene => self.back_to_scene(),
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
                    hide_alert(ctx.tree(), panels);
                    self.status = "Kept editing".into();
                }
            },
        }
        true
    }

    /// Show a tab of the left dock.
    fn show_dock(&mut self, ctx: &mut NodeContext, tab: DockTab) {
        self.layout.docks.open(DockPlace::Left(tab.into()));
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
        if !self.layout.docks.right_shown {
            self.layout
                .docks
                .open(DockPlace::Right(RightTab::Inspector));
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
        self.ask_unsaved(tree, panels, "You are quitting the editor.");
        self.status = "Unsaved changes: save them before quitting?".into();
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
        let nodes = self.doc.node_count();
        let count = if nodes == 1 {
            "1 node".to_string()
        } else {
            format!("{nodes} nodes")
        };
        let summary = match self
            .selected
            .and_then(|id| Some((id, self.doc.tree().get(id)?)))
        {
            // The class only when the name does not already say it
            // (`Hud · 5 nodes`, `Left · Paddle · 5 nodes`).
            Some((id, node)) => match self.doc.class_of(id).unwrap_or("?") {
                class if class == node.name() => format!("{class} · {count}"),
                class => format!("{} · {class} · {count}", node.name()),
            },
            None => count,
        };
        // The edit view's zoom shows in its control and the status bar;
        // the game's, over the Game tab.
        let view_info = match (self.viewport, self.play.is_some()) {
            (Some(v), true) => format!(
                "{} × {} · {}",
                v.x,
                v.y,
                zoom::percent(preview::game_zoom(self.viewport, &self.layout))
            ),
            (Some(v), false) => format!("{} × {}", v.x, v.y),
            (None, _) => String::new(),
        };
        let summary = if self.play.is_some() {
            summary
        } else {
            format!("{summary} · {}", zoom::percent(self.scene_zoom()))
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
            picking: self.picking(),
            run: if self.play_window.is_some() {
                RunState::Window
            } else if self.play.is_some() || self.backstage.is_some() {
                RunState::InEditor {
                    paused: self.paused || (self.backstage.is_some() && self.scene_paused),
                    fps: self.fps,
                }
            } else {
                RunState::Editing
            },
            game_front: self.play.is_some(),
            play_default: self.play_default(),
        }
    }

    /// What the menu items' state depends on.
    pub fn menu_state(&self) -> MenuState {
        MenuState {
            can_undo: self.doc.can_undo(),
            can_redo: self.doc.can_redo(),
            has_selection: self.selected.is_some(),
            playing: self.play.is_some(),
            running: self.running(),
            paused: self.paused,
            map_selected: self.brush_map().is_some(),
            tool: self.tool,
            mode: self.mode,
            grid: self.show_grid,
            fitted: self.layout.view.fit,
            docks: [
                self.layout.docks.left_shown,
                self.layout.docks.right_shown,
                self.layout.docks.bottom_shown,
            ],
            scene_only: self.layout.docks.scene_only.is_some(),
        }
    }

    /// The dev aid's step: open the inspector's list of the property
    /// once its rows are built.
    fn dev_option_list_step(&mut self, ctx: &mut NodeContext, inspector: NodeId) {
        let Some((key, frames)) = self.dev_option_list.as_mut() else {
            return;
        };
        *frames += 1;
        if *frames < 4 {
            return;
        }
        let key = key.clone();
        self.dev_option_list = None;
        let Some((field, ui_root)) = node_mut::<Inspector>(ctx.tree(), inspector)
            .and_then(|i| Some((i.button(&key)?, i.ui_root)))
        else {
            return;
        };
        if let Some(r) = node_mut::<UiRoot>(ctx.tree(), ui_root) {
            r.open_option_list(field);
        }
    }

    /// The dev aid's step: open the selected row's menu once the tree
    /// is laid out.
    fn dev_row_menu_step(&mut self, ctx: &mut NodeContext, outline: NodeId) {
        let Some(frames) = self.dev_row_menu.as_mut() else {
            return;
        };
        *frames += 1;
        if *frames < 4 {
            return;
        }
        self.dev_row_menu = None;
        let Some(selected) = self.selected else {
            return;
        };
        with_panel::<Outline>(ctx, outline, |o, ctx| {
            let Some(row) = o.tree_rows.iter().find(|r| r.node == selected).copied() else {
                return;
            };
            if let Some(r) = outline::rect_of(ctx.tree(), row.button) {
                let at = Vec2::new(r.x + 60.0, r.y + r.h - 4.0);
                o.open_menu(ctx, row.entry, at);
            }
        });
    }

    /// Push document state into the panels.
    fn sync(&mut self, ctx: &mut NodeContext) {
        let Some(p) = self.panels else { return };
        self.show_cursor(ctx);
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
        // move focus or activate a button with them. The console's
        // line, once clicked, takes them (D2).
        let playing = self.play.is_some() && !self.play_script;
        let consoling = self.console_focused(ctx.tree())
            || self.console_focus_pending > 0
            || self.live_focused(ctx.tree());
        self.console_focus_pending = self.console_focus_pending.saturating_sub(1);
        let game_keys = playing && !consoling;
        if let Some(root) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
            && root.keyboard() == game_keys
        {
            root.set_keyboard(!game_keys);
            if game_keys {
                root.request_focus(None);
            }
        }
        self.fit_preview(ctx.tree(), p);
        self.dev_project_step(ctx);
        self.dev_option_list_step(ctx, p.inspector);
        self.dev_row_menu_step(ctx, p.outline);
        let text = self.chrome_text();
        let state = self.menu_state();
        let file = if self.doc.is_dirty() {
            format!("{} ●", self.file_name())
        } else {
            self.file_name()
        };
        let current = self.current_scene();
        let placing = self.placing.clone();
        // The Play menu's check follows the default.
        if let Some(slot) = node_mut::<Toolbar>(ctx.tree(), p.toolbar) {
            slot.play_default = text.play_default;
        }
        if std::mem::take(&mut self.dev_play_menu)
            && let Some(mut t) = node_mut::<Toolbar>(ctx.tree(), p.toolbar).cloned()
        {
            t.set_play_menu(ctx, true);
            if let Some(slot) = node_mut::<Toolbar>(ctx.tree(), p.toolbar) {
                *slot = t;
            }
        }
        let (doc, selected) = (&self.doc, self.selected);
        let tree = ctx.tree();
        if let Some(t) = node_mut::<Toolbar>(tree, p.toolbar).cloned() {
            t.sync(tree, doc, &text);
        }
        if let Some(m) = node_mut::<MenuBar>(tree, p.menu).cloned() {
            m.sync(tree, state, &file);
        }
        let scene_front = self.play.is_none()
            && self.settings.is_none()
            && !text.script_view
            && !text.sprite_view
            && !text.tile_view;
        let (area, zoom, fitted) = (
            self.scene_open_area(),
            self.scene_zoom(),
            self.layout.view.fit,
        );
        if let Some(z) = node_mut::<ZoomBar>(tree, p.zoom).cloned() {
            z.sync(tree, scene_front, area, zoom, fitted);
        }
        // The gizmo's tools; a tile brush tool hides them, leaving the
        // whole view to paint in.
        let (mode, brushing) = (self.mode, self.brushing());
        if let Some(t) = node_mut::<ToolStrip>(tree, p.tools).cloned() {
            t.sync(tree, scene_front && !brushing, area, mode);
        }
        let rebuild = std::mem::take(&mut self.outline_stale);
        let files = std::mem::take(&mut self.files_stale);
        let locked = self.locked_nodes();
        with_panel::<Outline>(ctx, p.outline, |o, ctx| {
            o.locked = locked;
            if files {
                o.project.rebuild(ctx);
            }
            if let Some(field) = o.project.take_focus()
                && let Some(root) = node_mut::<UiRoot>(ctx.tree(), o.ui_root)
            {
                root.request_focus(Some(field));
            }
            if rebuild {
                o.rebuild(ctx, doc, selected);
            } else {
                o.refresh(ctx.tree(), doc, selected);
            }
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
        let (open, lines) = (self.output_shown(), self.output.clone());
        let errors = self.unseen_errors();
        let clearing = self.clears_output_on_play();
        with_panel::<OutputPanel>(ctx, p.output, |o, ctx| o.sync(ctx, open, &lines, clearing));
        for id in [p.output, p.shell, p.console, p.profiler] {
            shell_view::badge_output_tab(ctx.tree(), id, errors);
        }
        let tabs = ShellTabs {
            titles: self.shells.iter().map(OpenShell::tab_title).collect(),
            current: self.shell_current,
        };
        let screen = self
            .shells
            .get(self.shell_current)
            .map(|s| s.shell.screen());
        let shown = self.layout.docks.bottom_on(BottomTab::Shell);
        let note = if self.shells.is_empty() && self.shell_note.is_empty() {
            "No shell runs: + starts one".to_string()
        } else {
            self.shell_note.clone()
        };
        let font = self.shell_font;
        with_panel::<ShellPanel>(ctx, p.shell, |s, ctx| {
            s.sync(ctx, shown, &tabs, &note, screen, font)
        });
        let (shown, game) = (self.console_shown(), self.play.is_some());
        let (lines, history) = (self.console.lines.clone(), self.console.history.clone());
        with_panel::<ConsolePanel>(ctx, p.console, |c, ctx| {
            c.sync(ctx, shown, game, &lines, &history)
        });
        let (shown, playing) = (self.profiler_shown(), self.play.is_some());
        let history = &self.profile_history;
        with_panel::<ProfilerPanel>(ctx, p.profiler, |panel, ctx| {
            panel.sync(ctx, shown, playing, history)
        });
        let clicked =
            node_mut::<ProfilerPanel>(ctx.tree(), p.profiler).and_then(|pp| pp.clicked.take());
        if clicked.is_some() {
            // As `pick_profiler_frame`: a picked frame holds the graph.
            self.profile_history.picked = clicked;
            self.profile_history.paused = true;
        }
        if let Some(d) = self.settings.clone() {
            with_panel::<SettingsPanel>(ctx, p.settings, |sp, ctx| sp.sync(ctx, &d));
        }
        if std::mem::take(&mut self.inspector_stale) {
            with_panel::<Inspector>(ctx, p.inspector, |i, ctx| {
                i.show(ctx, doc, selected, &extras)
            });
        }
        self.sync_live(ctx);
        self.sync_profiling();
        self.sync_docks(ctx);
    }

    /// A menu or the dialog is open, or the zoom control is under `pos`,
    /// so the preview must not take the click. (The palette and the
    /// bottom dock sit under the preview, not over it.)
    fn covered(&self, tree: &mut NodeTree, panels: Panels, pos: Vec2) -> bool {
        let dialog = self.dialog_open(tree, panels);
        let menu = node_mut::<MenuBar>(tree, panels.menu).is_some_and(|m| m.is_open());
        let zoom = node_mut::<ZoomBar>(tree, panels.zoom)
            .cloned()
            .is_some_and(|z| z.covers(tree, pos))
            || node_mut::<ToolStrip>(tree, panels.tools)
                .cloned()
                .is_some_and(|t| t.covers(tree, pos));
        let rows = Outline::menu_covers_at(tree, panels.outline, pos)
            || Inspector::covers_at(tree, panels.inspector, pos);
        dialog || menu || zoom || rows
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
        self.place_all(tree, panels);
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
            .with_view(self.layout.view)
            .with_docks(self.layout.docks);
        self.place_all(tree, panels);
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
        let over = self.layout.preview().contains(pos) && !self.covered(tree, panels, pos);
        let Some((rel, kind)) = self.dragging.clone() else {
            return false;
        };
        let (_, cell) = self.placement_at(pos);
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
        self.drop_file(&rel, kind, pos);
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
            FileOp::Select(rel) => self.select_file(&rel, &files, ctx),
            FileOp::Info(rel) => self.show_file(&rel, &files, ctx),
            FileOp::AskDelete(rel) => self.ask_delete(&rel, &files, ctx),
            FileOp::CopyPath(rel) => {
                ctx.copy_text(rel.clone());
                self.status = format!("Copied the path {rel}");
            }
            FileOp::StopSound => {
                self.stop_sound(ctx);
                self.status = "Stopped the sound".into();
            }
            FileOp::PlayScene(rel) => self.play_file_scene(&rel, ctx),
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
                if let Some(p) = self.panels {
                    hide_alert(ctx.tree(), p);
                }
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
            FileOp::PlaySound(rel) => self.play_sound(&rel, &files, ctx),
        }
    }

    /// List the scene folder again (after files changed).
    fn refresh_scenes(&mut self) {
        self.scenes = self
            .scene_root
            .as_deref()
            .map(list_scenes)
            .unwrap_or_default();
    }

    /// Ask the window for the pointer shape wanted: the UI's when a
    /// control asks for one (a dock's splitter hovered or dragged, D7.3),
    /// else the scene view's: the gizmo's over a handle or while
    /// dragging, the arrow elsewhere and while playing. Asked only when
    /// it changes.
    fn show_cursor(&mut self, ctx: &mut NodeContext) {
        let ui = self
            .panels
            .and_then(|p| node_mut::<UiRoot>(ctx.tree(), p.ui_root).map(|r| r.cursor()))
            .filter(|c| *c != ember_core::CursorIcon::Default);
        let want = if let Some(ui) = ui {
            ui
        } else if self.play.is_some() {
            ember_core::CursorIcon::Default
        } else {
            let camera = preview_camera(self.viewport, &self.layout);
            let (hover, drag) = (self.gizmo_hover, self.gizmo_drag.as_ref());
            gizmo::cursor(
                &self.doc,
                &self.selection(),
                self.mode,
                &camera,
                hover,
                drag,
            )
        };
        if want != self.cursor {
            self.cursor = want;
            ctx.set_cursor(want);
        }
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
                self.status = format!("{} (Ctrl+Z to undo)", drag.done_text());
            }
            return;
        }
        let inside = self.layout.preview().contains(at) && !self.covered(tree, panels, at);
        let selection = self.selection();
        let key = HoverKey {
            at,
            inside,
            revision: self.doc.revision(),
            selection: selection.clone(),
            mode: self.mode,
            camera,
            preview: self.layout.preview(),
        };
        // Worked out again when anything it reads changes, and at least
        // every half second (a texture loaded meanwhile).
        let fresh = match &self.hover_memo {
            Some((k, hover, age)) if *k == key && *age < HOVER_MEMO_FRAMES => {
                Some((*hover, age + 1))
            }
            _ => None,
        };
        let (hover, age) = fresh.unwrap_or_else(|| {
            let hover = inside
                .then(|| {
                    let (doc, mode) = (&self.doc, self.mode);
                    gizmo::hover_at(doc, &selection, mode, self.viewport, &self.layout, at)
                })
                .flatten();
            (hover, 0)
        });
        self.hover_memo = Some((key, hover, age));
        self.gizmo_hover = hover;
        if !input.mouse_left_pressed || !inside {
            return;
        }
        // A node locked in the scene view is neither picked nor dragged.
        if let Some(id) = self.selected.filter(|&id| !self.is_edit_locked(id))
            && let Some(gizmo::Hover::Handle(handle)) = self.gizmo_hover
        {
            // A group's gizmo moves every node; a shape handle, one.
            let ids = if handle.moves_selection() {
                self.unlocked_selection()
            } else {
                vec![id]
            };
            self.gizmo_drag = Some(gizmo::Drag::new(
                &self.doc, handle, self.mode, &ids, &camera, at,
            ));
            return;
        }
        let locked = self.locked_nodes();
        let hit = preview::pick_unless(&self.doc, self.viewport, &self.layout, at, |id| {
            locked.contains(&id)
        });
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
        let ids = self.unlocked_selection();
        if hit.is_some() && !ids.is_empty() {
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
        // SemiBold and Mono for the panels' font roles (D7.6).
        crate::font::install_ui_fonts(ctx.render());
        if let Some(p) = self.panels
            && let Some(root) = node_mut::<UiRoot>(ctx.tree(), p.ui_root)
        {
            root.set_theme(style::theme());
        }
        // The monospace font: the shell's, and the gizmo's readout values.
        self.shell_font = crate::font::create_mono_font(ctx.render());
        self.install_icons(ctx);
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
        // Draw less while nothing moves; a game playing here keeps it up.
        let busy = self.play.is_some() || self.backstage.is_some();
        if let Some(cap) = self.pace.step(dt, ctx.input(), self.output.len(), busy) {
            ctx.set_frame_cap(cap);
        }
        let Some(panels) = self.panels else { return };
        self.follow_window(ctx.viewport(), ctx.tree(), panels);
        self.fit_preview(ctx.tree(), panels);
        self.poll_shells();
        self.poll_bridge(ctx);
        self.poll_window();
        self.write_dev_parts(ctx.tree());
        let input = ctx.input().clone();
        let commands: Vec<EditorCommand> = self
            .pending
            .iter()
            .filter_map(|r| match r {
                Request::Command(c) => Some(c.clone()),
                _ => None,
            })
            .collect();
        let asked = |c: EditorCommand| commands.contains(&c);
        // What Play asks (D7.6): F5 and the Play button play where the
        // default says, Shift+F5 in a window, F6 the open scene where the
        // default says; the ▾ menu's items say where. Any of them stops
        // what runs.
        use crate::prefs::PlayDefault;
        let held = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let shift_held = held(&[Key::LeftShift, Key::RightShift]);
        let cmd_held = held(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        let f5 = input.is_key_pressed(Key::F5);
        let default = self.play_default();
        let start: Option<(PlayDefault, bool)> =
            if asked(EditorCommand::PlayIn(PlayDefault::Editor)) {
                Some((PlayDefault::Editor, false))
            } else if asked(EditorCommand::PlayIn(PlayDefault::Window)) || (f5 && shift_held) {
                Some((PlayDefault::Window, false))
            } else if input.is_key_pressed(Key::F6) || asked(EditorCommand::PlayCurrent) {
                Some((default, true))
            } else if f5 || asked(EditorCommand::TogglePlay) {
                Some((default, false))
            } else if !self.running() && asked(EditorCommand::ViewGame) {
                Some((PlayDefault::Editor, false))
            } else {
                None
            };
        let restart = asked(EditorCommand::RestartGame)
            || (cmd_held && !shift_held && input.is_key_pressed(Key::R));
        // Hold and step (F7, F8), playing here.
        if self.play.is_some() || self.backstage.is_some() {
            if input.is_key_pressed(Key::F7) || asked(EditorCommand::PauseGame) {
                self.paused = !self.paused;
                self.status = if self.paused {
                    "The game holds: F7 goes on, F8 steps one frame".into()
                } else {
                    "Playing — F5 stops".into()
                };
            }
            if self.paused && (input.is_key_pressed(Key::F8) || asked(EditorCommand::StepGame)) {
                self.step_once = true;
            }
        }
        // The Scene and Game tabs while the game plays here: no Stop.
        if self.play.is_some() && asked(EditorCommand::ViewScene) && start.is_none() {
            self.show_scene_tab(ctx);
        } else if self.backstage.is_some() && asked(EditorCommand::ViewGame) {
            self.show_game_tab();
        }
        if restart {
            let (place, current) = self.last_play.unwrap_or((default, false));
            self.stop("Stopped for a restart");
            self.pending.clear();
            self.start_game(place, current, ctx.render());
            self.sync(ctx);
            return;
        }
        let playing = self.play.is_some();
        let toggle = start.is_some();
        let quit_asked = asked(EditorCommand::Quit);
        // Escape first closes an open menu.
        let menu_open = node_mut::<MenuBar>(ctx.tree(), panels.menu).is_some_and(|m| m.is_open());
        // The shell takes every key while focused (D1): Escape too.
        let shelling = !playing && self.shell_focused(ctx.tree());
        // The console's line takes the keys while focused (D2): Escape
        // gives them back (to the game while playing).
        let consoling = self.console_focused(ctx.tree()) || self.live_focused(ctx.tree());
        // A click on the running game gives it the keys back, as Escape
        // does: a person clicks what they want to play.
        if playing
            && consoling
            && input.mouse_left_pressed
            && self.layout.preview().contains(input.mouse_pos)
        {
            self.blur_console(ctx);
        }
        self.console_frame(ctx, &input);
        if consoling && input.is_key_pressed(Key::Escape) && !self.drop_console_lines(ctx.tree()) {
            self.blur_console(ctx);
        }
        for command in self.dock_keys(&input, shelling) {
            self.pending.push(Request::Command(command));
        }
        // The Scene tab's filter, row menu or row drag, and the
        // inspector's name field, popups or scrub, take Escape (D7.5).
        let outlining = Outline::takes_escape(ctx.tree(), panels.outline)
            || Inspector::takes_escape(ctx.tree(), panels.inspector)
            || self
                .live
                .panel
                .is_some_and(|id| LiveInspector::takes_escape(ctx.tree(), id));
        let escape = input.is_key_pressed(Key::Escape)
            && !menu_open
            && !shelling
            && !consoling
            && !outlining;
        // Project Settings takes the keys while open: a press for the
        // listening action row; Escape stops listening, then closes.
        let modal = self.settings.is_some() && !playing;
        // The unsaved-changes alert takes the keys over everything (D7.7).
        let alerting = !playing && self.alert_keys(&input, ctx.tree(), panels);
        if modal && !alerting {
            self.project_settings_keys(&input, escape, ctx.tree(), panels);
        }
        // Editor Settings (D7.7), and the theme file watched.
        let prefs_open = self.prefs.open && !playing;
        if prefs_open && !alerting && !modal {
            self.editor_settings_keys(&input, escape, ctx, panels);
        }
        // The Add Node dialog (D7.8).
        let adding = !playing && self.add_node_open(ctx.tree(), panels);
        if adding && !alerting && !modal && !prefs_open {
            self.add_node_keys(&input, escape, ctx.tree(), panels);
        }
        self.watch_theme_file(ctx.tree(), panels);
        let command = input.is_key_down(Key::LeftControl)
            || input.is_key_down(Key::RightControl)
            || input.is_key_down(Key::LeftSuper)
            || input.is_key_down(Key::RightSuper);
        if command && input.is_key_pressed(Key::Comma) && !modal && !prefs_open && !alerting {
            self.request(EditorCommand::OpenEditorSettings {
                page: EditorPage::General,
            });
        }
        let modal = modal || alerting || prefs_open || adding;
        let escape = escape && !modal;
        if menu_open && input.is_key_pressed(Key::Escape) {
            close_menu(ctx.tree(), panels);
        }
        if playing && self.script_while_playing(ctx, toggle, escape, quit_asked) {
            self.sync(ctx);
            return;
        }
        // Escape no longer stops (D7.6): with Pick on, it turns Pick off.
        if playing && escape && self.picking() {
            self.set_picking(false);
        }
        if playing {
            // Editing is off: only Stop is heard and the panels' requests
            // are dropped. The window's close button (or File > Quit)
            // stops, then goes on as in edit mode (the unsaved-changes
            // prompt). The bottom strip's tabs and the console are heard
            // (D2).
            let strip: Vec<Request> = std::mem::take(&mut self.pending)
                .into_iter()
                .filter(|r| matches!(r, Request::Command(c) if is_strip_command(c)))
                .collect();
            for request in strip {
                self.apply(request, ctx, panels);
            }
            let close = input.close_requested || quit_asked;
            if toggle || close {
                self.stop("Stopped");
            } else {
                // Keys typed into the console are not the game's, nor a
                // click that picks a node (ADR-106).
                let mut input = if consoling {
                    without_keys(&input)
                } else {
                    input.clone()
                };
                if self.pick_frame(&input, ctx.render()) {
                    input = without_buttons(&input);
                }
                // Held (F7): no frame, unless one step (F8) was asked.
                if !self.paused || std::mem::take(&mut self.step_once) {
                    self.play_frame(dt, &input, ctx.render());
                }
                self.live_frame(dt, ctx);
                // The game's copies and saves go through; going
                // fullscreen would take the editor's window, so that is
                // dropped (ADR-093), and so are a pointer shape and a
                // frame cap.
                for request in self
                    .play
                    .as_mut()
                    .map(|p| p.take_requests())
                    .unwrap_or_default()
                {
                    use ember_core::PlatformRequest as R;
                    match request {
                        R::CopyText(text) => ctx.copy_text(text),
                        R::SaveFile { name, text } => ctx.save_file(name, text),
                        R::PickFile { accept } => {
                            ctx.pick_file(accept);
                        }
                        // The editor's window, pointer and pace stay the
                        // editor's.
                        R::Fullscreen(_) | R::Cursor(_) | R::FrameCap(_) | R::Maximize => {}
                    }
                }
            }
            if !close {
                self.sync(ctx);
                return;
            }
            if quit_asked {
                self.pending.push(Request::Command(EditorCommand::Quit));
            }
        } else if toggle && self.running() {
            // On the Scene tab, or with the game in its window: Stop.
            self.pending.clear();
            self.stop("Stopped");
            self.sync(ctx);
            return;
        } else if let Some((place, current)) = start.filter(|_| !input.close_requested) {
            self.pending.clear();
            self.start_game(place, current, ctx.render());
            self.sync(ctx);
            return;
        } else if self.backstage.is_some() {
            if std::mem::take(&mut self.step_once) {
                std::mem::swap(&mut self.play, &mut self.backstage);
                self.play_frame(dt, &Input::default(), ctx.render());
                std::mem::swap(&mut self.play, &mut self.backstage);
            } else {
                self.backstage_frame(dt, ctx.render());
            }
        }
        if input.close_requested || quit_asked {
            // Closing the editor ends a game held aside or in a window.
            if self.running() {
                self.stop("Stopped");
            }
        }
        self.shell_frame(dt, &input, ctx, shelling);
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let ctrl = down(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        // Ctrl and Cmd belong to the shell while it is focused.
        let ctrl = ctrl && !shelling;
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        let pressed = |k| input.is_key_pressed(k);
        let (save, undo, redo) = (
            ctrl && pressed(Key::S),
            ctrl && pressed(Key::Z) && !shift,
            ctrl && (pressed(Key::Y) || (pressed(Key::Z) && shift)),
        );
        let delete = pressed(Key::Delete);
        // Escape cancels a drag, then placing, then turns a brush tool
        // off.
        let drag_escape = escape && self.gizmo_drag.is_some();
        if drag_escape {
            self.gizmo_drag = None;
            self.doc.cancel_gesture();
            self.status = "Drag cancelled".into();
        }
        let escape = escape && !drag_escape;
        let place_escape = escape && self.placing.is_some();
        let brush_escape = escape && !place_escape && self.brushing();
        // While a game runs (on the Scene tab, or in its window), Escape
        // does not mean quit (D7.6).
        // Escape never quits (it cancels what is going on); Cmd or Ctrl+Q,
        // File > Quit and the window's close button do, asking first if
        // something is not saved.
        let close = input.close_requested || (ctrl && pressed(Key::Q) && !modal);
        let tree = ctx.tree();
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        let in_code =
            focused.is_some_and(|f| tree.get(f).is_some_and(|n| n.as_any().is::<TextEdit>()));
        let typing = modal
            || shelling
            || consoling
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
                    && !shift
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
        // The Project list's keys, while it has them (v0.4 D7), then the
        // Scene tab's, while its rows have them (D7.5).
        let project_keys = !typing
            && self.play.is_none()
            && self.project_keys(&input, tree, panels.outline, panels.ui_root, ctrl);
        let tree_keys = !typing
            && !ctrl
            && !project_keys
            && self.play.is_none()
            && self.tree_keys(&input, tree, panels.outline, panels.ui_root);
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
            let step = if shift { self.grid } else { 1.0 };
            for (key, dir) in [
                (Key::Left, Vec2::NEG_X),
                (Key::Right, Vec2::X),
                (Key::Up, Vec2::NEG_Y),
                (Key::Down, Vec2::Y),
            ] {
                if pressed(key) && self.selected.is_some() && !tree_keys && !project_keys {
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
            if pressed(Key::D) && !project_keys {
                self.duplicate_selected();
            }
        }
        if plain && pressed(Key::F2) && !project_keys {
            self.pending
                .push(Request::Command(EditorCommand::FocusRename));
        }
        // Ctrl+A (⌘A) as in Godot; a text field keeps it (select all).
        if ctrl && !shift && !typing && pressed(Key::A) {
            self.pending
                .push(Request::Command(EditorCommand::OpenAddNode));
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
        if delete && !typing && !project_keys {
            self.delete_selected();
        }
        let keys = zoom::ViewKeys {
            command: ctrl,
            shift,
            typing,
        };
        self.gizmo_hover = None;
        if scripting || modal || spriting || tiling {
            // The script or sprite view covers the preview; a dialog
            // takes it.
        } else if self.scene_view_input(&input, keys, tree, panels) {
            // The pointer pans the edit view (Space or the middle button).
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
            preview::draw_play(ctx, play, self.viewport, self.sharp_pixels, &self.layout);
            if let Some(id) = self.live_selected() {
                preview::draw_live_selection(ctx, play.tree(), id, self.viewport, &self.layout);
            }
            self.serve_picture(ctx);
            return;
        }
        self.doc.record_drawn(ctx.render());
        if self.show_grid {
            gizmo::draw_grid(ctx, self.grid, self.viewport, &self.layout);
        }
        preview::draw(ctx, &self.doc, self.selected, self.viewport, &self.layout);
        if !self.brushing() && self.placing.is_none() {
            let selection = self.selection();
            let view = gizmo::View {
                selection: &selection,
                mode: self.mode,
                hover: self.gizmo_hover,
                drag: self.gizmo_drag.as_ref(),
                font: self.shell_font,
            };
            gizmo::draw(ctx, &self.doc, &view, self.viewport, &self.layout);
        }
        if let Some((map, rect)) = self
            .hover
            .and_then(|(map, (c, r))| Some((map, self.doc.tile_map(map)?.local_cell_rect(c, r))))
        {
            let transform = self.doc.tree().global_transform(map);
            preview::draw_cell_outline(ctx, self.viewport, &self.layout, transform, rect);
        }
        self.serve_picture(ctx);
    }
}

/// What the scene view's hover is worked out from (see
/// `EditorApp::hover_memo`).
#[derive(Debug, Clone, PartialEq)]
struct HoverKey {
    at: Vec2,
    inside: bool,
    revision: u64,
    selection: Vec<NodeId>,
    mode: gizmo::Mode,
    camera: ember_servers::Camera2d,
    preview: Rect,
}

/// Frames a hover is kept while nothing it reads changes.
const HOVER_MEMO_FRAMES: u32 = 30;

/// The canvas a game sees in the editor: its viewport, or the preview
/// area's size when it has none.
pub(crate) fn game_canvas(viewport: Option<Vec2>, layout: &EditorLayout) -> Rect {
    let size = viewport.unwrap_or_else(|| {
        let area = layout.preview();
        Vec2::new(area.w, area.h)
    });
    Rect::new(0.0, 0.0, size.x, size.y)
}

/// The commands of the bottom strip, heard while playing too (D2).
fn is_strip_command(c: &EditorCommand) -> bool {
    use EditorCommand as C;
    matches!(
        c,
        C::ToggleOutput
            | C::ShowOutput
            | C::ClearOutput
            | C::ClearOutputOnPlay(_)
            | C::ToggleShell
            | C::ToggleConsole
            | C::ClearConsole
            | C::ConsoleRun(_)
            | C::ToggleProfiler
            | C::TogglePick
            | C::PauseProfiler
            | C::PickProfilerFrame(_)
            | C::ToggleBridge
            | C::PlayDemo(_)
            | C::ToggleDock(_)
            | C::OpenDock(_)
            | C::ResizeDock(..)
            | C::SceneOnly
            | C::ResetLayout
            | C::ToggleRunningTree
            | C::BackToScene
    )
}

/// `input` with no keys, typed text or pad buttons: what the game gets
/// while the console has the keys.
fn without_keys(input: &Input) -> Input {
    let mut input = input.clone();
    input.keys_pressed.clear();
    input.keys_down.clear();
    input.keys_released.clear();
    input.chars_typed.clear();
    input.ctrl_chars.clear();
    input.pasted = None;
    input.gamepad_pressed.clear();
    input.gamepad_down.clear();
    input.gamepad_released.clear();
    input
}

/// `input` with no mouse buttons or touches: what the game gets while
/// the editor picks with the mouse (ADR-106). The pointer still moves.
fn without_buttons(input: &Input) -> Input {
    let mut input = input.clone();
    input.mouse_left_pressed = false;
    input.mouse_left_down = false;
    input.mouse_left_released = false;
    input.mouse_right_pressed = false;
    input.mouse_right_down = false;
    input.mouse_right_released = false;
    input.mouse_middle_pressed = false;
    input.mouse_middle_down = false;
    input.mouse_middle_released = false;
    input.touch_points.clear();
    input
}

/// Close the menu bar's open dropdown.
/// Hide the unsaved-changes alert.
fn hide_alert(tree: &mut NodeTree, panels: Panels) {
    if let Some(mut a) = node_mut::<UnsavedAlert>(tree, panels.alert).cloned() {
        a.hide(tree);
        if let Some(slot) = node_mut::<UnsavedAlert>(tree, panels.alert) {
            *slot = a;
        }
    }
}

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
    } else if any.is::<TextInput>() {
        any.downcast_mut::<TextInput>().map(|c| c.base_mut())
    } else if any.is::<setting_row::SettingRow>() {
        any.downcast_mut::<setting_row::SettingRow>()
            .map(|c| c.base_mut())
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
    let files_root = app.files_root();
    let layout = app.layout;
    let prefs = app.prefs_dir();
    let root = tree.insert(app);
    let ui_root = add(
        tree,
        root,
        UiRoot::new(style::theme())
            .register::<AtlasView>()
            .register::<flame::FlameMark>()
            .register::<TerminalView>()
            .register::<ConsoleInput>()
            .register::<console_view::ModeChip>()
            .register::<profiler_view::FrameGraph>()
            .register::<profiler_view::ShareBar>()
            .register::<shell_view::DockHead>()
            .register::<shell_view::ClipBox>()
            .register::<AutotileGrid>()
            .register::<FramePreview>()
            .register::<setting_row::SettingRow>()
            .register::<ClassList>()
            .register::<ClassCard>(),
    );
    // The editor picks the pointer itself (`show_cursor`): the UI's
    // shape (a splitter's arrows) and the scene view's.
    if let Some(r) = node_mut::<UiRoot>(tree, ui_root) {
        r.set_drives_cursor(false);
    }
    let mut toolbar = Toolbar::build(tree, ui_root, prefs);
    let mut menu = MenuBar::build(tree, toolbar.menus_slot, toolbar.file_slot);
    menu.place(tree, &layout);
    toolbar.place(tree, &layout);
    let outline = Outline::build(tree, ui_root, files_root, &layout);
    let inspector = Inspector::build(tree, ui_root, &layout);
    let palette = Palette::build(tree, ui_root, &layout);
    let script = ScriptPanel::build(tree, ui_root, &layout);
    let sprites = SpritePanel::build(tree, ui_root, &layout);
    let tiles = TilePanel::build(tree, ui_root, &layout);
    let output = OutputPanel::build(tree, ui_root, &layout);
    let shell = ShellPanel::build(tree, ui_root, &layout);
    let console = ConsolePanel::build(tree, ui_root, &layout);
    let profiler = ProfilerPanel::build(tree, ui_root, &layout);
    let live = LiveInspector::build(tree, ui_root, &layout);
    let docks = Docks::build(tree, ui_root, &layout);
    let zoom = ZoomBar::build(tree, ui_root);
    let tools = ToolStrip::build(tree, ui_root);
    // Popups go last so they draw (and take the pointer) over the panels.
    menu.build_dropdowns(tree, ui_root, &layout);
    toolbar.build_play_menu(tree, ui_root);
    let settings = SettingsPanel::build(tree, ui_root, &layout);
    // The alert last: it asks over everything, a dialog too.
    let editor_settings = EditorSettingsPanel::build(tree, ui_root, &layout);
    let add_node = AddNodeDialog::build(tree, ui_root);
    let alert = UnsavedAlert::build(tree, ui_root);
    alert.alert.place(tree, layout.window);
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
        shell: add(tree, root, shell),
        console: add(tree, root, console),
        profiler: add(tree, root, profiler),
        sprites: add(tree, root, sprites),
        tiles: add(tree, root, tiles),
        zoom: add(tree, root, zoom),
        tools: add(tree, root, tools),
        docks: add(tree, root, docks),
        alert: add(tree, root, alert),
        editor_settings: add(tree, root, editor_settings),
        add_node: add(tree, root, add_node),
    };
    let live = add(tree, root, live);
    if let Some(app) = node_mut::<EditorApp>(tree, root) {
        app.panels = Some(panels);
        app.live.panel = Some(live);
    }
    // The saved tabs in front.
    let d = layout.docks;
    if let Some(o) = node_mut::<Outline>(tree, panels.outline) {
        let mut o = o.clone();
        o.show_tab(tree, d.left_tab.into());
        if let Some(slot) = node_mut::<Outline>(tree, panels.outline) {
            *slot = o;
        }
    }
    if let Some(i) = node_mut::<Inspector>(tree, panels.inspector) {
        let mut i = i.clone();
        i.show_page(tree, d.right_tab.into());
        if let Some(slot) = node_mut::<Inspector>(tree, panels.inspector) {
            *slot = i;
        }
    }
    root
}

/// `input` as the play tree sees it: pointer positions mapped from the
/// window into canvas units through the preview camera (as a virtual
/// resolution maps them in a game, ADR-041).
pub fn canvas_input(input: &Input, viewport: Option<Vec2>, layout: &EditorLayout) -> Input {
    let camera = game_camera(viewport, layout);
    // The game reads keys where they sit; the editor, by what they type.
    let mut input = input.clone().with_physical_keys();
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
        renaming: None,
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
    project.window.max_canvas = match (typed.max_w.is_empty(), typed.max_h.is_empty()) {
        (true, true) => None,
        _ => Some((
            size(&typed.max_w, "Grow up to, width")?,
            size(&typed.max_h, "Grow up to, height")?,
        )),
    };
    let backdrop = typed.backdrop.trim_start_matches("./");
    project.window.backdrop = match backdrop {
        "" => None,
        p if p.ends_with(".png") && dir.join(p).is_file() => Some(p.to_string()),
        p => return Err(format!("Behind the canvas: no .png picture at {p}")),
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

/// A file name made from a node's name: `HeroSprite` → `hero_sprite`
/// (`node` for none).
fn file_stem_of(name: &str) -> String {
    let base: String = name
        .chars()
        .enumerate()
        .flat_map(|(i, c)| {
            let sep = (i > 0 && c.is_uppercase()).then_some('_');
            sep.into_iter().chain(c.to_lowercase())
        })
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if base.is_empty() {
        "node".to_string()
    } else {
        base
    }
}

/// `path` as the status bar shows it: relative to the game folder `game`
/// when inside it, else with the home folder written `~`, so a status
/// line (or a recording of it) never shows the whole home path.
pub fn short_path(path: &std::path::Path, game: &std::path::Path) -> String {
    if let Ok(rel) = path.strip_prefix(game) {
        return rel.display().to_string();
    }
    match std::env::var_os("HOME").map(std::path::PathBuf::from) {
        Some(home) if !home.as_os_str().is_empty() => match path.strip_prefix(&home) {
            Ok(rel) => format!("~/{}", rel.display()),
            Err(_) => path.display().to_string(),
        },
        _ => path.display().to_string(),
    }
}

/// The longest status line, in characters.
const STATUS_CHARS: usize = 90;

/// A message's first sentence for the status bar: cut at the first ". ",
/// " (" or line break, then at [`STATUS_CHARS`] with "…". The whole
/// message belongs in Output.
pub fn status_sentence(message: &str) -> String {
    let end = [". ", " (", "\n"]
        .iter()
        .filter_map(|sep| message.find(sep))
        .min()
        .unwrap_or(message.len());
    let first = message[..end].trim_end_matches('.');
    if first.chars().count() <= STATUS_CHARS {
        return first.to_string();
    }
    let cut: String = first.chars().take(STATUS_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}
