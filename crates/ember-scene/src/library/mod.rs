//! The built-in 2D node library (ADR-069, round N1): general nodes a
//! game made only in the editor builds from, all `#[derive(Node)]` with
//! `#[export]` properties so the inspector and `.escene` files see them.
//!
//! | Node | What it does |
//! |---|---|
//! | [`PlainNode`] (`Node`) | nothing: groups children, carries a script |
//! | [`Sprite`] | draws a texture, or a region of one |
//! | [`Shape2D`] | a filled or outlined rectangle, circle or regular polygon |
//! | [`Label2D`] | text in the world |
//! | [`Camera2D`] | moves the world view: follows a node, keeps to limits, shakes |
//! | [`Timer`] | counts down and emits [`Timeout`] |
//! | [`AudioPlayer`] | plays one sound clip |
//! | [`MusicPlayer`] | loops a music clip, with fades |
//! | [`CollisionShape2D`] | gives its parent a rectangle or circle (ADR-070) |
//! | [`Area2D`] | reports bodies entering and leaving ([`BodyEntered`], [`BodyExited`]) |
//! | [`StaticBody2D`] | a wall or floor other things meet |
//! | [`KinematicBody2D`] | moved by code: `move_and_slide`, `is_on_floor` |
//! | [`Tween`] | animates one property of a node, then emits [`TweenFinished`] |
//! | [`Path2D`] | a line of points |
//! | [`PathFollow2D`] | rides its parent path ([`PathEnded`]) |
//! | [`Darkness2D`] | darkens what is below its `z` (v0.4 L3) |
//! | [`Light2D`] | a lamp or a beam in that dark |
//! | [`Occluder2D`] | a polygon that only stops light (v0.4 L3b) |
//! | [`Particles2D`] | a pooled emitter: sparks, smoke ([`ParticlesFinished`]) |
//! | [`ScreenEffect`] | a shader over what is drawn before it: CRT (v0.4 L2) |
//!
//! Nodes that name a file (a texture, a font, a clip) load it in `ready`
//! through the loop's `AssetServer` ([`NodeContext::assets`]); a game
//! without one sets what they need itself (`Sprite::set_texture`, …).
//! The drawable ones share the [`CanvasItem`] behaviour.

mod audio;
mod camera;
mod canvas;
mod canvas_layer;
mod label;
mod light;
mod particles;
mod path;
pub mod physics;
mod plain;
mod screen;
mod shape;
mod sprite;
mod timer;
mod tween;

pub use audio::{AudioPlayer, MusicPlayer};
pub use camera::{Camera2D, WorldView};
pub use canvas::CanvasItem;
pub(crate) use canvas::tint;
pub use canvas_layer::CanvasLayer;
pub use label::{Label2D, TextAlign};
pub use light::{Darkness2D, Light2D, Occluder2D};
pub use particles::{Dot, Particles2D, ParticlesFinished};
pub use path::{Path2D, PathEnded, PathFollow2D};
pub use physics::{
    Area2D, BodyEntered, BodyExited, CollisionObject2D, CollisionShape2D, CollisionShapeKind,
    KinematicBody2D, SlideCollision, StaticBody2D,
};
pub use plain::PlainNode;
pub use screen::ScreenEffect;
pub use shape::{Shape2D, ShapeKind};
pub use sprite::Sprite;
pub use timer::{Timeout, Timer};
pub use tween::{Tween, TweenFinished};

use crate::NodeContext;
use ember_assets::{AudioClip, Font, Handle, Texture};
use ember_servers::TextureFilter;
use serde::{Deserialize, Serialize};

/// Draw a sprite, through its material (v0.4 L2) or its effects only
/// when it has one: a plain sprite is the call it always was.
pub(crate) fn draw_sprite(
    ctx: &mut crate::DrawContext,
    texture: ember_servers::TextureId,
    dst: ember_core::math::Rect,
    src: ember_core::math::Rect,
    tint: ember_core::Color,
    fx: ember_servers::SpriteFx,
    material: Option<crate::MaterialRef>,
) {
    if let Some(m) = material.filter(|m| !m.name.is_empty()) {
        let mut buf = [[0.0; 4]; ember_servers::shader::MAX_PARAMS];
        if let Some(material) = m.resolve(ctx.time(), &mut buf) {
            ctx.render()
                .draw_sprite_material(texture, dst, Some(src), tint, &material);
            return;
        }
    }
    if fx.is_none() {
        ctx.render().draw_sprite(texture, dst, Some(src), tint);
    } else {
        ctx.render()
            .draw_sprite_fx(texture, dst, Some(src), tint, fx);
    }
}

/// How `.etileset` and `.esprites` files write a texture filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum FilterWire {
    #[default]
    Linear,
    Nearest,
}

impl FilterWire {
    pub(crate) fn is_linear(&self) -> bool {
        *self == Self::Linear
    }
}

impl From<FilterWire> for TextureFilter {
    fn from(f: FilterWire) -> Self {
        match f {
            FilterWire::Linear => Self::Linear,
            FilterWire::Nearest => Self::Nearest,
        }
    }
}

impl From<TextureFilter> for FilterWire {
    fn from(f: TextureFilter) -> Self {
        match f {
            TextureFilter::Linear => Self::Linear,
            TextureFilter::Nearest => Self::Nearest,
        }
    }
}

/// Load `path` as a texture through the context's `AssetServer`, drawn
/// with `filter`. `None` without a server or on failure (said on stderr,
/// naming `node`). The node keeps the handle: the server caches an asset
/// only while a handle to it lives, so one load per node, not per frame
/// or per user.
///
/// A texture is loaded once and shared, and the filter belongs to the
/// texture: `Nearest` asked by any user wins, as pixel art wants.
pub(crate) fn load_texture(
    ctx: &mut NodeContext,
    node: &str,
    path: &str,
    filter: TextureFilter,
) -> Option<Handle<Texture>> {
    let assets = ctx.assets()?;
    match assets.texture(path, ctx.render()) {
        Ok(handle) => {
            let id = handle.get().id;
            if filter == TextureFilter::Nearest {
                ctx.render().set_texture_filter(id, filter);
            }
            Some(handle)
        }
        Err(e) => {
            ember_core::log_warn!("⚠️  {node}: {path}: {e}");
            None
        }
    }
}

/// A texture a node outside `ember-scene` loaded by path (a UI
/// `Image`, U4): its backend id and pixel size, kept loaded while this
/// value lives.
#[derive(Clone)]
pub struct LoadedTexture {
    pub id: ember_servers::TextureId,
    pub size: glam::Vec2,
    _keep: Handle<Texture>,
}

impl std::fmt::Debug for LoadedTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedTexture")
            .field("id", &self.id)
            .field("size", &self.size)
            .finish()
    }
}

/// Load the texture at `path` through the tree's `AssetServer` for
/// node `node` (named in the warning when it fails). `None` without an
/// `AssetServer` or when it fails.
pub fn load_texture_by_path(
    ctx: &mut NodeContext,
    node: &str,
    path: &str,
) -> Option<LoadedTexture> {
    let handle = load_texture(ctx, node, path, TextureFilter::Nearest)?;
    let t = handle.get().clone();
    Some(LoadedTexture {
        id: t.id,
        size: glam::Vec2::new(t.width as f32, t.height as f32),
        _keep: handle,
    })
}

/// [`load_texture`] for a font.
pub(crate) fn load_font(ctx: &mut NodeContext, node: &str, path: &str) -> Option<Handle<Font>> {
    let assets = ctx.assets()?;
    match assets.font(path, ctx.render()) {
        Ok(handle) => Some(handle),
        Err(e) => {
            ember_core::log_warn!("⚠️  {node}: {path}: {e}");
            None
        }
    }
}

/// [`load_texture`] for a sound clip.
pub(crate) fn load_clip(
    ctx: &mut NodeContext,
    node: &str,
    path: &str,
) -> Option<Handle<AudioClip>> {
    let assets = ctx.assets()?;
    match assets.audio_clip(path, ctx.audio()) {
        Ok(handle) => Some(handle),
        Err(e) => {
            ember_core::log_warn!("⚠️  {node}: {path}: {e}");
            None
        }
    }
}
