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
//!   (ADR-056).
//! - [`project`], [`recent`]: new games from templates, opening a
//!   project folder, the recent list; the start screen shows them
//!   ([`app::start`], ADR-071).
//! - [`run`](mod@run): the library entry point; a game passes its own
//!   classes (ADR-039).

pub mod app;
pub mod document;
pub mod export;
pub mod files;
pub mod font;
pub mod imports;
pub mod ogg;
pub mod play;
pub mod project;
pub mod recent;
pub mod run;
pub mod settings;
pub mod sprites;
pub mod tilesets;
pub mod value;

pub use document::{Clip, Command, Document, EditorError, OutlineRow, Shift};
pub use play::{PlaySession, PlayStep};
pub use run::{EditorConfig, Launch, default_scene_root, launch, list_scenes, run, scene_rel_path};
