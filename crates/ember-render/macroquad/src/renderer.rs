//! `RenderingServer` implementation on macroquad.
//!
//! Every method is a thin shim around a macroquad call. The few with
//! non-trivial logic are documented inline.
//!
//! ## Frame model
//!
//! `begin_frame` / `end_frame` are **markers only** — macroquad is
//! immediate-mode, so there's no batching to open or flush. The
//! caller (the `MainLoop`) is responsible for calling
//! `macroquad::window::next_frame().await` after `end_frame`.
//!
//! ## Font loading
//!
//! `create_font` parses the bytes with `load_ttf_font_from_bytes`, which
//! is synchronous on every target, wasm included. A web game embeds its
//! font (`include_bytes!`) or fetches the bytes itself (ADR-020).

use std::collections::HashMap;

use ember_core::math::Rect;
use ember_core::{Color, Image};
use ember_servers::{
    Camera2d, Circle, ClipStack, FontId, RenderFeature, RenderingServer, ServerError, TextMetrics,
    TextureFilter, TextureId, TransformStack,
};
use glam::{Affine2, Vec2};
use macroquad::prelude::*;

use crate::batch;
use crate::convert::{color_to_mq, rect_to_mq};

pub struct MacroquadRenderer {
    viewport: Rect,
    /// The camera games set (ADR-040).
    camera: Camera2d,
    /// The camera draw calls use: `camera` with the node transform
    /// folded in, or the identity while a model matrix carries both
    /// (ADR-064).
    draw_cam: Camera2d,
    transforms: TransformStack,
    /// True while this renderer has a model matrix pushed on macroquad.
    model_pushed: bool,
    current_z: f32,
    textures: HashMap<TextureId, Texture2D>,
    fonts: HashMap<FontId, Font>,
    next_texture: u64,
    next_font: u64,
    default_font: Option<FontId>,
    capabilities: Vec<RenderFeature>,
    clip: ClipStack,
    /// Reused by `draw_circles` (U5).
    circle_buffers: (Vec<batch::Point>, Vec<u16>),
    circle_vertices: Vec<Vertex>,
}

impl MacroquadRenderer {
    pub fn new() -> Self {
        Self {
            viewport: Rect::default(),
            camera: Camera2d::IDENTITY,
            draw_cam: Camera2d::IDENTITY,
            transforms: TransformStack::new(),
            model_pushed: false,
            current_z: 0.0,
            textures: HashMap::new(),
            fonts: HashMap::new(),
            next_texture: 0,
            next_font: 0,
            default_font: None,
            capabilities: vec![RenderFeature::AlphaBlending, RenderFeature::CustomShaders],
            clip: ClipStack::new(),
            circle_buffers: Default::default(),
            circle_vertices: Vec::new(),
        }
    }

    /// Adopt a font loaded externally (e.g., before the loop on wasm).
    /// See ADR-020.
    pub fn adopt_font(&mut self, font: Font) -> FontId {
        self.next_font += 1;
        let id = FontId::new(self.next_font);
        self.fonts.insert(id, font);
        id
    }

    fn texture(&self, id: TextureId) -> Result<&Texture2D, ServerError> {
        self.textures.get(&id).ok_or(ServerError::UnknownHandle)
    }

    fn font(&self, id: FontId) -> Result<&Font, ServerError> {
        self.fonts.get(&id).ok_or(ServerError::UnknownHandle)
    }

    /// Apply `clip` (screen pixels, top-left origin) as the GL scissor;
    /// `None` disables it. Same call as jade-garden's help modal.
    fn apply_scissor(clip: Option<Rect>) {
        // Clip rects are in logical pixels; the GL scissor wants physical
        // ones, which differ on a high-DPI window (ADR-047).
        let scissor = clip.map(|r| scissor_box(r, macroquad::window::screen_dpi_scale()));
        // SAFETY: `get_internal_gl` is unsafe because it exposes macroquad's
        // internal GL state. We only set the scissor between draw calls, on
        // the main thread, and never hold the reference past this call.
        let gl = unsafe { get_internal_gl() };
        gl.quad_gl.scissor(scissor);
    }

    /// Recompute how draws are placed after the camera or the node
    /// transform changed (ADR-064). A translation plus a positive uniform
    /// scale folds into `draw_cam`, so the common case draws exactly as
    /// before; anything else goes through macroquad's model matrix, with
    /// the camera folded into it.
    fn sync_transform(&mut self) {
        let current = self.transforms.current();
        let folded = self.camera.folded(current);
        if self.model_pushed {
            Self::model_matrix(None);
            self.model_pushed = false;
        }
        match folded {
            Some(cam) => self.draw_cam = cam,
            None => {
                self.draw_cam = Camera2d::IDENTITY;
                Self::model_matrix(Some(self.camera.to_affine() * current));
                self.model_pushed = true;
            }
        }
    }

    /// Push `m` as macroquad's model matrix, or pop the one pushed.
    fn model_matrix(m: Option<Affine2>) {
        // SAFETY: as in `apply_scissor`: main thread, between draw calls,
        // the reference is not held past this call.
        let gl = unsafe { get_internal_gl() };
        match m {
            Some(m) => gl.quad_gl.push_model_matrix(affine_to_mat4(m)),
            None => gl.quad_gl.pop_model_matrix(),
        }
    }
}

/// A 2D affine map as the 4×4 matrix macroquad multiplies vertices by.
fn affine_to_mat4(m: Affine2) -> Mat4 {
    let (x, y, t) = (m.matrix2.x_axis, m.matrix2.y_axis, m.translation);
    Mat4::from_cols(
        Vec4::new(x.x, x.y, 0.0, 0.0),
        Vec4::new(y.x, y.y, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(t.x, t.y, 0.0, 1.0),
    )
}

/// A logical clip rect as the GL scissor box `(x, y, w, h)` in physical
/// pixels, grown outward to whole pixels.
fn scissor_box(r: Rect, dpi: f32) -> (i32, i32, i32, i32) {
    let x0 = (r.x * dpi).floor();
    let y0 = (r.y * dpi).floor();
    let x1 = ((r.x + r.w) * dpi).ceil();
    let y1 = ((r.y + r.h) * dpi).ceil();
    (x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32)
}

impl Default for MacroquadRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderingServer for MacroquadRenderer {
    fn begin_frame(&mut self, viewport: Rect) {
        self.viewport = viewport;
        self.clip.clear();
        Self::apply_scissor(None);
        self.transforms.clear();
        self.sync_transform();
    }

    fn end_frame(&mut self) {
        // The MainLoop calls next_frame().await. An unbalanced push must
        // not leak into the next frame or into macroquad's own drawing.
        if self.clip.depth() > 0 {
            self.clip.clear();
            Self::apply_scissor(None);
        }
        if self.transforms.depth() > 0 {
            self.transforms.clear();
            self.sync_transform();
        }
    }

    fn set_clear_color(&mut self, color: Color) {
        clear_background(color_to_mq(color));
    }

    fn viewport(&self) -> Rect {
        self.viewport
    }

    fn set_camera(&mut self, camera: Camera2d) {
        self.camera = camera;
        self.sync_transform();
    }

    fn camera(&self) -> Camera2d {
        self.camera
    }

    fn set_z(&mut self, z: f32) {
        self.current_z = z;
    }

    fn current_z(&self) -> f32 {
        self.current_z
    }

    fn push_clip_rect(&mut self, rect: Rect) {
        let effective = self.clip.push(rect);
        Self::apply_scissor(Some(effective));
    }

    fn pop_clip_rect(&mut self) {
        let current = self.clip.pop();
        Self::apply_scissor(current);
    }

    fn clip_rect(&self) -> Option<Rect> {
        self.clip.current()
    }

    fn push_transform(&mut self, t: Affine2) {
        self.transforms.push(t);
        self.sync_transform();
    }

    fn pop_transform(&mut self) {
        if self.transforms.depth() == 0 {
            return;
        }
        self.transforms.pop();
        self.sync_transform();
    }

    fn transform(&self) -> Affine2 {
        self.transforms.current()
    }

    fn draw_rect(&mut self, rect: Rect, color: Color) {
        let r = self.draw_cam.rect_to_screen(rect);
        draw_rectangle(r.x, r.y, r.w, r.h, color_to_mq(color));
    }

    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color) {
        let r = self.draw_cam.rect_to_screen(rect);
        let t = self.draw_cam.length(thickness);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, t, color_to_mq(color));
    }

    fn draw_rect_rotated(&mut self, rect: Rect, rotation_radians: f32, color: Color) {
        let r = self.draw_cam.rect_to_screen(rect);
        draw_rectangle_ex(
            r.x,
            r.y,
            r.w,
            r.h,
            DrawRectangleParams {
                offset: vec2(0.5, 0.5),
                rotation: rotation_radians,
                color: color_to_mq(color),
            },
        );
    }

    fn draw_circle(&mut self, center: Vec2, radius: f32, color: Color) {
        let c = self.draw_cam.world_to_screen(center);
        let r = self.draw_cam.length(radius);
        draw_circle(c.x, c.y, r, color_to_mq(color));
    }

    fn draw_circles(&mut self, circles: &[Circle]) {
        if circles.is_empty() {
            return;
        }
        // Circles go through the draw camera to screen pixels, unless a
        // model matrix is pushed (rotation, flips): then its largest axis
        // says how many pixels a unit of radius covers.
        let pixels = if self.model_pushed {
            let m = (self.camera.to_affine() * self.transforms.current()).matrix2;
            m.x_axis.length().max(m.y_axis.length())
        } else {
            1.0
        };
        let cam = self.draw_cam;
        let screen = circles.iter().map(|c| {
            let p = cam.world_to_screen(c.center);
            let mq = color_to_mq(c.color);
            batch::ScreenCircle {
                x: p.x,
                y: p.y,
                radius: cam.length(c.radius),
                color: [
                    (mq.r * 255.0) as u8,
                    (mq.g * 255.0) as u8,
                    (mq.b * 255.0) as u8,
                    (mq.a * 255.0) as u8,
                ],
            }
        });
        let mut verts = std::mem::take(&mut self.circle_vertices);
        // SAFETY: as in `apply_scissor`: main thread, between draw
        // calls, the reference is not held past this call.
        let gl = unsafe { get_internal_gl() };
        gl.quad_gl.texture(None);
        gl.quad_gl.draw_mode(DrawMode::Triangles);
        batch::tessellate(
            screen,
            pixels,
            &mut self.circle_buffers,
            |points, indices| {
                verts.clear();
                verts.extend(points.iter().map(|p| Vertex {
                    position: vec3(p.x, p.y, 0.0),
                    uv: vec2(p.u, p.v),
                    color: p.color,
                    normal: vec4(0.0, 0.0, 0.0, 0.0),
                }));
                gl.quad_gl.geometry(&verts, indices);
            },
        );
        self.circle_vertices = verts;
    }

    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color) {
        let c = self.draw_cam.world_to_screen(center);
        let (r, t) = (
            self.draw_cam.length(radius),
            self.draw_cam.length(thickness),
        );
        draw_circle_lines(c.x, c.y, r, t, color_to_mq(color));
    }

    fn draw_regular_polygon(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        color: Color,
    ) {
        let c = self.draw_cam.world_to_screen(center);
        let r = self.draw_cam.length(radius);
        draw_poly(
            c.x,
            c.y,
            sides,
            r,
            rotation.to_degrees(),
            color_to_mq(color),
        );
    }

    fn draw_regular_polygon_outline(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        thickness: f32,
        color: Color,
    ) {
        let c = self.draw_cam.world_to_screen(center);
        let (r, t) = (
            self.draw_cam.length(radius),
            self.draw_cam.length(thickness),
        );
        let deg = rotation.to_degrees();
        draw_poly_lines(c.x, c.y, sides, r, deg, t, color_to_mq(color));
    }

    fn draw_arc(
        &mut self,
        center: Vec2,
        radius: f32,
        start: f32,
        sweep: f32,
        thickness: f32,
        segments: u8,
        color: Color,
    ) {
        let c = self.draw_cam.world_to_screen(center);
        let (r, t) = (
            self.draw_cam.length(radius),
            self.draw_cam.length(thickness),
        );
        let (from, arc) = (start.to_degrees(), sweep.to_degrees());
        draw_arc(c.x, c.y, segments, r, from, t, arc, color_to_mq(color));
    }

    fn draw_ellipse(&mut self, center: Vec2, radii: Vec2, rotation: f32, color: Color) {
        let c = self.draw_cam.world_to_screen(center);
        let r = radii * self.draw_cam.zoom;
        let deg = rotation.to_degrees();
        draw_ellipse(c.x, c.y, r.x, r.y, deg, color_to_mq(color));
    }

    fn draw_ellipse_outline(
        &mut self,
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        thickness: f32,
        color: Color,
    ) {
        let c = self.draw_cam.world_to_screen(center);
        let (r, t) = (radii * self.draw_cam.zoom, self.draw_cam.length(thickness));
        let deg = rotation.to_degrees();
        draw_ellipse_lines(c.x, c.y, r.x, r.y, deg, t, color_to_mq(color));
    }

    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color) {
        let (a, b) = (
            self.draw_cam.world_to_screen(a),
            self.draw_cam.world_to_screen(b),
        );
        let t = self.draw_cam.length(thickness);
        draw_line(a.x, a.y, b.x, b.y, t, color_to_mq(color));
    }

    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        let cam = self.draw_cam;
        draw_triangle(
            cam.world_to_screen(a),
            cam.world_to_screen(b),
            cam.world_to_screen(c),
            color_to_mq(color),
        );
    }

    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color) {
        let Ok(tex) = self.texture(texture) else {
            return;
        };
        let dst_mq = self.draw_cam.rect_to_screen(dst);
        let src_mq = src.map(rect_to_mq);
        draw_texture_ex(
            tex,
            dst_mq.x,
            dst_mq.y,
            color_to_mq(tint),
            DrawTextureParams {
                dest_size: Some(vec2(dst_mq.w, dst_mq.h)),
                source: src_mq,
                ..Default::default()
            },
        );
    }

    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
        let p = self.draw_cam.world_to_screen(pos);
        let size = self.draw_cam.length(size);
        if let Some(font_id) = self.default_font
            && let Ok(font) = self.font(font_id)
        {
            draw_text_ex(
                text,
                p.x,
                p.y,
                TextParams {
                    font: Some(font),
                    font_size: size as u16,
                    color: color_to_mq(color),
                    ..Default::default()
                },
            );
            return;
        }
        draw_text(text, p.x, p.y, size, color_to_mq(color));
    }

    fn draw_text_with_font(
        &mut self,
        font: FontId,
        text: &str,
        pos: Vec2,
        size: f32,
        color: Color,
    ) {
        let p = self.draw_cam.world_to_screen(pos);
        let size = self.draw_cam.length(size);
        let Ok(font_ref) = self.font(font) else {
            return;
        };
        draw_text_ex(
            text,
            p.x,
            p.y,
            TextParams {
                font: Some(font_ref),
                font_size: size as u16,
                color: color_to_mq(color),
                ..Default::default()
            },
        );
    }

    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        let dims = match self.default_font.and_then(|id| self.fonts.get(&id)) {
            Some(font) => measure_text(text, Some(font), size as u16, 1.0),
            None => measure_text(text, None, size as u16, 1.0),
        };
        TextMetrics {
            width: dims.width,
            height: dims.height,
            offset_y: dims.offset_y,
        }
    }

    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics {
        let Ok(font_ref) = self.font(font) else {
            return self.measure_text(text, size);
        };
        let dims = measure_text(text, Some(font_ref), size as u16, 1.0);
        TextMetrics {
            width: dims.width,
            height: dims.height,
            offset_y: dims.offset_y,
        }
    }

    fn set_default_font(&mut self, font: Option<FontId>) {
        self.default_font = font;
    }

    fn create_texture(&mut self, image: &Image) -> Result<TextureId, ServerError> {
        if image.width() == 0 || image.height() == 0 {
            return Err(ServerError::Backend("empty image".into()));
        }
        let texture = Texture2D::from_rgba8(
            image.width() as u16,
            image.height() as u16,
            image.as_bytes(),
        );
        self.next_texture += 1;
        let id = TextureId::new(self.next_texture);
        self.textures.insert(id, texture);
        Ok(id)
    }

    fn destroy_texture(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    fn set_texture_filter(&mut self, id: TextureId, filter: TextureFilter) {
        if let Ok(texture) = self.texture(id) {
            texture.set_filter(match filter {
                TextureFilter::Linear => FilterMode::Linear,
                TextureFilter::Nearest => FilterMode::Nearest,
            });
        }
    }

    /// Parses on every target: `load_ttf_font_from_bytes` is synchronous
    /// on wasm too (only fetching a file is async there).
    fn create_font(&mut self, bytes: &[u8]) -> Result<FontId, ServerError> {
        let font = load_ttf_font_from_bytes(bytes)
            .map_err(|e| ServerError::Backend(format!("font loading failed: {e}")))?;
        self.next_font += 1;
        let id = FontId::new(self.next_font);
        self.fonts.insert(id, font);
        Ok(id)
    }

    fn destroy_font(&mut self, id: FontId) {
        self.fonts.remove(&id);
        if self.default_font == Some(id) {
            self.default_font = None;
        }
    }

    fn supports(&self, feature: RenderFeature) -> bool {
        self.capabilities.contains(&feature)
    }
}

#[cfg(test)]
mod transform_tests {
    use super::*;

    #[test]
    fn test_affine_to_mat4_maps_points_the_same() {
        let m =
            Affine2::from_scale_angle_translation(Vec2::new(2.0, 3.0), 0.7, Vec2::new(5.0, -1.0));
        let p = Vec2::new(1.5, -4.0);
        let want = m.transform_point2(p);
        let got = affine_to_mat4(m).transform_point3(p.extend(0.0));
        assert!((got.truncate() - want).length() < 1e-4);
    }
}

#[cfg(test)]
mod scissor_tests {
    use super::*;

    #[test]
    fn at_dpi_one_the_box_is_the_rect_grown_to_whole_pixels() {
        assert_eq!(
            scissor_box(Rect::new(10.5, 20.0, 100.2, 50.0), 1.0),
            (10, 20, 101, 50)
        );
    }

    #[test]
    fn a_high_dpi_window_scales_the_box() {
        assert_eq!(
            scissor_box(Rect::new(10.0, 20.0, 100.0, 50.0), 2.0),
            (20, 40, 200, 100)
        );
    }
}
