//! The Ember scene editor, a development tool.
//!
//! - [`Document`]: an opened `.escene` as a live `NodeTree` you can
//!   inspect, edit through exported properties and save (no window).
//! - The classes: a game's own, plus the built-in node library
//!   (`ember_scene::register_builtin`, ADR-069).
//! - [`value`]: properties shown and edited as text.
//! - [`app`]: the window — outline, inspector, preview (an `ember_ui`
//!   node tree run by `SceneLoop`).
//! - [`play`]: Play / Stop, the scene run in a tree of its own
//!   (ADR-056); [`live`]: its running tree and values, changed while
//!   playing and kept into the scene (D4, ADR-102).
//! - [`project`], [`recent`]: new games from templates, opening a
//!   project folder, the recent list; the start screen shows them
//!   ([`app::start`], ADR-071).
//! - [`run`](mod@run): the library entry point; a game passes its own
//!   classes (ADR-039).
//! - [`cli`], [`pictures`]: the commands that open no window (ADR-091),
//!   and the pictures made with none (`render`, `play`, ADR-100).
//! - [`bridge`], [`mcp`]: the editor bridge an MCP client reaches the
//!   open window through, and `ember-editor mcp` (ADR-103).

pub mod app;
pub mod bridge;
pub mod check;
pub mod cli;
pub mod clock;
pub mod console;
pub mod demo;
pub mod document;
pub mod export;
pub mod files;
pub mod font;
pub mod icons;
pub mod imports;
pub mod live;
pub mod locks;
pub mod mcp;
pub mod ogg;
pub mod pictures;
pub mod play;
pub mod play_window;
pub mod prefs;
pub mod project;
pub mod recent;
pub mod run;
pub mod scripting;
pub mod settings;
pub mod shell;
pub mod sprites;
pub mod tilesets;
pub mod value;

pub use document::{Clip, Command, Document, EditorError, OutlineRow, Shift};
pub use play::{PlaySession, PlayStep};
pub use run::{EditorConfig, Launch, default_scene_root, launch, list_scenes, run, scene_rel_path};
