//! `Sprite`: a texture in the world (ADR-069).

use super::canvas::{canvas_item, tint};
use crate::{DrawContext, Node, NodeContext};
use ember_assets::{Handle, Texture};
use ember_core::Color;
use ember_core::math::{Rect, Transform2D};
use ember_macros::Node;
use ember_servers::{TextureFilter, TextureId};
use glam::Vec2;

/// Draws a texture, or a region of one, through its `transform`.
///
/// - `texture`: the asset path, loaded in `ready` through the loop's
///   `AssetServer`; a game without one calls [`Self::set_texture`].
/// - `region_size`: draw only this many texture pixels, from
///   `region_position`; zero draws the whole texture.
/// - `centered`: the drawn rect is centred on the origin (the default),
///   else its top-left is there; `offset` moves it from that.
/// - `flip_h` / `flip_v` mirror it; `modulate` tints it.
/// - `filter`: `Nearest` keeps pixel art sharp when scaled.
///
/// Draws nothing until it has a texture.
#[derive(Node, Debug, Clone)]
#[class_name = "Sprite"]
pub struct Sprite {
    name: String,
    #[transform]
    pub transform: Transform2D,
    #[export]
    pub texture: String,
    #[export]
    pub centered: bool,
    #[export]
    pub offset: Vec2,
    #[export]
    pub region_position: Vec2,
    #[export]
    pub region_size: Vec2,
    #[export]
    pub flip_h: bool,
    #[export]
    pub flip_v: bool,
    #[export]
    pub modulate: Color,
    #[export(enum = "Linear,Nearest")]
    pub filter: TextureFilter,
    #[export]
    pub visible: bool,
    #[export]
    pub z: f32,
    loaded: Option<(TextureId, Vec2)>,
    /// Keeps the loaded texture cached (see `load_texture`).
    handle: Option<Handle<Texture>>,
    /// The `texture` path `loaded` came from (empty after `set_texture`).
    loaded_path: String,
}

impl Default for Sprite {
    fn default() -> Self {
        Self {
            name: "Sprite".into(),
            transform: Transform2D::IDENTITY,
            texture: String::new(),
            centered: true,
            offset: Vec2::ZERO,
            region_position: Vec2::ZERO,
            region_size: Vec2::ZERO,
            flip_h: false,
            flip_v: false,
            modulate: Color::WHITE,
            filter: TextureFilter::Linear,
            visible: true,
            z: 0.0,
            loaded: None,
            handle: None,
            loaded_path: String::new(),
        }
    }
}

impl Sprite {
    /// A sprite showing the texture at `path` (loaded in `ready`).
    pub fn new(path: &str) -> Self {
        Self {
            texture: path.into(),
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Builder: [`Self::set_texture`].
    pub fn with_texture(mut self, id: TextureId, size: Vec2) -> Self {
        self.set_texture(id, size);
        self
    }

    /// Use a loaded texture of `size` pixels.
    pub fn set_texture(&mut self, id: TextureId, size: Vec2) {
        self.loaded = Some((id, size));
    }

    /// The loaded texture and its size, if any.
    pub fn loaded_texture(&self) -> Option<(TextureId, Vec2)> {
        self.loaded
    }

    /// The texture pixels drawn: the region, or the whole texture.
    pub fn source(&self) -> Option<Rect> {
        let (_, size) = self.loaded?;
        if self.region_size.x > 0.0 && self.region_size.y > 0.0 {
            let (p, s) = (self.region_position, self.region_size);
            Some(Rect::new(p.x, p.y, s.x, s.y))
        } else {
            Some(Rect::new(0.0, 0.0, size.x, size.y))
        }
    }

    /// The drawn rectangle in the sprite's own space (`None` without a
    /// texture).
    pub fn local_rect(&self) -> Option<Rect> {
        let src = self.source()?;
        let mut corner = self.offset;
        if self.centered {
            corner -= Vec2::new(src.w, src.h) / 2.0;
        }
        Some(Rect::new(corner.x, corner.y, src.w, src.h))
    }
}

impl Node for Sprite {
    fn z(&self) -> f32 {
        self.z
    }

    /// The drawn rect; without a texture, a 16×16 square on the origin
    /// so an empty sprite can still be picked in the editor.
    fn local_bounds(&self) -> Option<Rect> {
        self.local_rect()
            .or(Some(Rect::new(-8.0, -8.0, 16.0, 16.0)))
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn ready(&mut self, ctx: &mut NodeContext) {
        // Run again after `texture` changed (the editor asks): load the
        // new path, or drop what the old one loaded.
        // A texture the game set itself (`set_texture`) stays.
        let set_by_game = self.loaded.is_some() && self.loaded_path.is_empty();
        if set_by_game || self.texture == self.loaded_path {
            return;
        }
        let path = self.texture.clone();
        self.loaded_path = path.clone();
        self.loaded = None;
        self.handle = None;
        if path.is_empty() {
            return;
        }
        if let Some(handle) = super::load_texture(ctx, &self.name, &path, self.filter) {
            let t = handle.get().clone();
            self.loaded = Some((t.id, Vec2::new(t.width as f32, t.height as f32)));
            self.handle = Some(handle);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let (Some((texture, _)), Some(mut src), Some(dst)) =
            (self.loaded, self.source(), self.local_rect())
        else {
            return;
        };
        if self.flip_h {
            src.x += src.w;
            src.w = -src.w;
        }
        if self.flip_v {
            src.y += src.h;
            src.h = -src.h;
        }
        ctx.render()
            .draw_sprite(texture, dst, Some(src), tint(Color::WHITE, self.modulate));
    }
}

canvas_item!(Sprite, modulate);
