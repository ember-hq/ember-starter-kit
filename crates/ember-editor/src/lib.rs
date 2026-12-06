//! The Ember scene editor, a development tool.
//!
//! - [`Document`]: an opened `.escene` as a live `NodeTree` you can
//!   inspect, edit through exported properties and save (no window).
//! - [`nodes`]: the built-in editable classes (`Player`, `Sprite`).
//! - [`value`]: properties shown and edited as text.
//! - [`app`]: the window — outline, inspector, preview (an `ember_ui`
//!   node tree run by `SceneLoop`).
//! - [`play`]: Play / Stop, the scene run in a tree of its own
//!   (ADR-056).
//! - [`run`](mod@run): the library entry point; a game passes its own
//!   classes (ADR-039).

pub mod app;
pub mod document;
pub mod font;
pub mod nodes;
pub mod play;
pub mod run;
pub mod value;

pub use document::{Command, Document, EditorError, OutlineRow, Shift};
pub use play::{PlaySession, PlayStep};
pub use run::{EditorConfig, default_scene_root, list_scenes, run, scene_rel_path};
