//! Node, NodeId, NodeTree, NodeContext, PackedScene. The tree the game
//! lives in.

pub mod class_db;
mod context;
// The player's dev console (v0.4 D2).
pub mod dev_console;
// The profiler (v0.4 D3).
pub mod error;
pub mod profiler;
// Engine-typed juice drawn through a RenderingServer (ADR-046, ADR-065).
pub mod fx;
// The built-in 2D node library (ADR-069).
pub mod library;
// Shaders on nodes and on the screen (v0.4 L2, ADR-097).
pub mod material;
pub mod music;
pub mod node;
pub mod node2d;
pub mod packed;
pub mod scene;
pub mod scene_change;
pub mod scene_loop;
pub mod signal;
pub mod sprites;
pub mod tiles;
pub mod tree;
// Easing curves and value tweens (ADR-057).
pub mod tween;
// Tile sets and sprite frames named by path, attached after a build (ADR-067).
mod physics_world;
mod resources;
// Scripts attached to nodes: the tree's side (ADR-068).
pub mod script;

#[cfg(test)]
mod test_support;

// The crate under its own extern name, so that `#[derive(Node)]`'s
// expansion (`::ember_scene::NodeName`) resolves inside `ember-scene`
// itself, where the node library (ADR-069) is derived. The standard
// self-alias pattern (tokio, bytemuck, serde use it).
extern crate self as ember_scene;

pub use class_db::{
    BUILTIN_CLASSES, BUILTIN_GROUPS, ClassDbNodes, NodeGroup, builtin_classes, register_builtin,
};
pub use context::{DrawContext, NodeContext, Servers};
pub use dev_console::DevConsole;
pub use error::SceneError;
pub use library::{
    Area2D, AudioPlayer, BodyEntered, BodyExited, Camera2D, CanvasItem, CanvasLayer,
    CollisionObject2D, CollisionShape2D, CollisionShapeKind, Darkness2D, KinematicBody2D, Label2D,
    Light2D, LoadedTexture, MusicPlayer, Occluder2D, Particles2D, ParticlesFinished, Path2D,
    PathEnded, PathFollow2D, PlainNode, ScreenEffect, Shape2D, ShapeKind, SlideCollision, Sprite,
    StaticBody2D, TextAlign, Timeout, Timer, Tween, TweenFinished, WorldView, load_texture_by_path,
};
pub use material::{MaterialName, MaterialParams, MaterialRef, MaterialSlot, Shading};
pub use node::{Node, NodeId, NodeName, PropertyHint, common_property_doc};
pub use node2d::Node2D;
pub use packed::{
    InstanceOrigin, NodeOrigin, NodeOrigins, PackedScene, SceneAssets, SceneConnection, SceneSet,
    SceneSource, TrackedScene,
};
pub use profiler::{FrameProfile, PIPE_ENV, PIPE_MARK, PIPE_OFF, PIPE_ON, ScriptTime};
pub use resources::attach_resources;
pub use scene::{NodeRecord, SceneWriter};
pub use scene_change::{SceneBuilder, SceneChange, SceneLibrary};
pub use scene_loop::{SceneLoop, VirtualResolution};
pub use script::{
    Callback, Completion, ConsoleReply, ScriptArg, ScriptHost, ScriptRef, ScriptReload,
    ScriptSignal, connect_script, engine_signals, register_signal,
};
pub use signal::{Handler, ScopedConnection, Signal, SignalTable};
pub use sprites::{AnimatedSprite, AnimationFinished, SpriteClip, SpriteFrames};
pub use tiles::{Autotile, TILE_FIELDS, TILE_SET_FIELDS, Tile, TileMap, TileSet};
pub use tree::{NodeTree, ProcessMode};

pub mod prelude {
    pub use crate::class_db::ClassDbNodes;
    pub use crate::context::{DrawContext, NodeContext, Servers};
    pub use crate::error::SceneError;
    pub use crate::node::{Node, NodeId, NodeName};
    pub use crate::node2d::Node2D;
    pub use crate::packed::{PackedScene, SceneAssets, SceneSet, SceneSource};
    pub use crate::scene::{NodeRecord, SceneWriter};
    pub use crate::scene_change::{SceneChange, SceneLibrary};
    pub use crate::scene_loop::SceneLoop;
    pub use crate::signal::{ScopedConnection, Signal};
    pub use crate::sprites::{AnimatedSprite, AnimationFinished, SpriteClip, SpriteFrames};
    pub use crate::tiles::{Tile, TileMap, TileSet};
    pub use crate::tree::NodeTree;
    pub use ember_core::Object;
}
