//! [`Tap`]: the editor's renderer with two jobs added for a demo.
//!
//! - It notes each text drawn on the screen, where, and what was drawn
//!   over it later, so a demo finds a control by what a person sees
//!   ([`Seen`]); text drawn into an off-screen picture is left out.
//! - Before the frame is shown it draws the demo's overlay (pointer,
//!   ripple, key chip, caption: [`super::overlay`]) over everything.
//!
//! Every other call goes to the renderer inside, unchanged.

use super::overlay::{self, Overlay};
use ember_core::math::Rect;
use ember_core::{Color, Image};
use ember_servers::{
    BlendMode, Camera2d, Circle, ColorVertex, FontId, Light, Material, Outlines, Picture,
    RenderFeature, RenderingServer, ServerError, ShaderCode, ShaderId, SpriteFx, TextMetrics,
    TextureFilter, TextureId,
};
use glam::{Affine2, Vec2};

/// Where a draw sits in the frame: its z, and its place in the calls.
/// The backend draws in call order (the tree already draws its nodes by
/// z), so the place decides what is drawn over what.
pub type Order = (f32, u64);

/// A text on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    pub text: String,
    /// The part of it inside the clip, in window points.
    pub rect: Rect,
    pub order: Order,
    /// The text as drawn began with a space (trimmed from `text`).
    pub space_before: bool,
    /// The text as drawn ended with a space (trimmed from `text`): a
    /// piece drawn next to it reads after a space (`function` + `ready`).
    pub space_after: bool,
}

/// A filled shape that hides what was drawn under it: an opaque fill,
/// or a scrim over most of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cover {
    pub rect: Rect,
    pub order: Order,
}

/// What one frame showed.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub runs: Vec<TextRun>,
    pub covers: Vec<Cover>,
    pub viewport: Rect,
}

impl Seen {
    /// `run` is under a shape drawn after it, at its middle.
    pub fn hidden(&self, run: &TextRun) -> bool {
        let mid = Vec2::new(run.rect.x + run.rect.w * 0.5, run.rect.y + run.rect.h * 0.5);
        self.covers
            .iter()
            .any(|c| later(c.order, run.order) && c.rect.contains(mid))
    }
}

fn later(a: Order, b: Order) -> bool {
    a.1 > b.1
}

/// The renderer `R`, noting what it shows and drawing the demo's
/// overlay at the end of each frame.
pub struct Tap<R> {
    pub inner: R,
    /// What to draw over the frame; [`Overlay::default`] draws nothing.
    pub overlay: Overlay,
    /// The last frame shown.
    seen: Seen,
    frame: Seen,
    seq: u64,
    /// Drawing into a picture (the scene's canvas): its points are not
    /// the window's.
    in_picture: bool,
    font: Option<FontId>,
}

impl<R: RenderingServer> Tap<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            overlay: Overlay::default(),
            seen: Seen::default(),
            frame: Seen::default(),
            seq: 0,
            in_picture: false,
            font: None,
        }
    }

    /// What the last frame showed.
    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    fn order(&mut self) -> Order {
        self.seq += 1;
        (self.inner.current_z(), self.seq)
    }

    /// Where a local rect lands on the screen.
    fn to_screen(&self, r: Rect) -> Rect {
        let t = self.inner.transform();
        let cam = self.inner.camera();
        let a = cam.world_to_screen(t.transform_point2(Vec2::new(r.x, r.y)));
        let b = cam.world_to_screen(t.transform_point2(Vec2::new(r.x + r.w, r.y + r.h)));
        Rect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (b.x - a.x).abs(),
            (b.y - a.y).abs(),
        )
    }

    fn clipped(&self, r: Rect) -> Option<Rect> {
        match self.inner.clip_rect() {
            Some(clip) => clip.intersect(&r).filter(|r| r.w > 0.5 && r.h > 0.5),
            None => Some(r),
        }
    }

    fn note_text(&mut self, text: &str, pos: Vec2, m: TextMetrics, size: f32) {
        if self.in_picture || text.trim().is_empty() {
            return;
        }
        let h = if m.height > 0.0 { m.height } else { size };
        let local = Rect::new(pos.x, pos.y - m.offset_y.max(size * 0.7), m.width, h);
        let Some(rect) = self.clipped(self.to_screen(local)) else {
            return;
        };
        let order = self.order();
        let space_before = text.starts_with(char::is_whitespace);
        let space_after = text.ends_with(char::is_whitespace);
        let text = text.trim().to_string();
        // Bold text and shadows draw twice, a point or two apart.
        let twin = self.frame.runs.iter().rev().take(4).any(|r| {
            r.text == text && (r.rect.x - rect.x).abs() < 3.0 && (r.rect.y - rect.y).abs() < 3.0
        });
        if !twin {
            self.frame.runs.push(TextRun {
                text,
                rect,
                order,
                space_before,
                space_after,
            });
        }
    }

    fn note_fill(&mut self, r: Rect, color: Color) {
        if self.in_picture {
            return;
        }
        let rect = self.to_screen(r);
        let vp = self.inner.viewport();
        let scrim = color.a >= 0.2 && rect.w * rect.h >= vp.w * vp.h * 0.5;
        if color.a < 0.85 && !scrim {
            return;
        }
        if let Some(rect) = self.clipped(rect) {
            let order = self.order();
            self.frame.covers.push(Cover { rect, order });
        }
    }
}

impl<R: RenderingServer> RenderingServer for Tap<R> {
    fn begin_frame(&mut self, viewport: Rect) {
        self.frame = Seen {
            viewport,
            ..Seen::default()
        };
        self.seq = 0;
        self.in_picture = false;
        self.inner.begin_frame(viewport);
    }

    fn end_frame(&mut self) {
        self.seen = std::mem::take(&mut self.frame);
        if self.overlay.shows() {
            overlay::draw(&mut self.inner, &mut self.overlay);
        }
        self.inner.end_frame();
    }

    fn set_clear_color(&mut self, color: Color) {
        self.inner.set_clear_color(color);
    }
    fn viewport(&self) -> Rect {
        self.inner.viewport()
    }
    fn set_camera(&mut self, camera: Camera2d) {
        self.inner.set_camera(camera);
    }
    fn camera(&self) -> Camera2d {
        self.inner.camera()
    }
    fn set_z(&mut self, z: f32) {
        self.inner.set_z(z);
    }
    fn current_z(&self) -> f32 {
        self.inner.current_z()
    }
    fn push_clip_rect(&mut self, rect: Rect) {
        self.inner.push_clip_rect(rect);
    }
    fn pop_clip_rect(&mut self) {
        self.inner.pop_clip_rect();
    }
    fn clip_rect(&self) -> Option<Rect> {
        self.inner.clip_rect()
    }
    fn visible_area(&self) -> Option<Rect> {
        self.inner.visible_area()
    }
    fn push_transform(&mut self, t: Affine2) {
        self.inner.push_transform(t);
    }
    fn pop_transform(&mut self) {
        self.inner.pop_transform();
    }
    fn transform(&self) -> Affine2 {
        self.inner.transform()
    }

    fn draw_rect(&mut self, rect: Rect, color: Color) {
        self.note_fill(rect, color);
        self.inner.draw_rect(rect, color);
    }
    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color) {
        self.inner.draw_rect_outline(rect, thickness, color);
    }
    fn draw_rect_rotated(&mut self, rect: Rect, rotation_radians: f32, color: Color) {
        self.inner.draw_rect_rotated(rect, rotation_radians, color);
    }
    fn draw_circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.inner.draw_circle(center, radius, color);
    }
    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color) {
        self.inner
            .draw_circle_outline(center, radius, thickness, color);
    }
    fn draw_circles(&mut self, circles: &[Circle]) {
        self.inner.draw_circles(circles);
    }
    fn draw_rect_rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.note_fill(rect, color);
        self.inner.draw_rect_rounded(rect, radius, color);
    }
    fn draw_rect_rounded_outline(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        self.inner
            .draw_rect_rounded_outline(rect, radius, thickness, color);
    }
    fn draw_rect_soft(&mut self, rect: Rect, radius: f32, softness: f32, color: Color) {
        self.inner.draw_rect_soft(rect, radius, softness, color);
    }
    fn draw_regular_polygon(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        color: Color,
    ) {
        self.inner
            .draw_regular_polygon(center, sides, radius, rotation, color);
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
        self.inner
            .draw_regular_polygon_outline(center, sides, radius, rotation, thickness, color);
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
        self.inner
            .draw_arc(center, radius, start, sweep, thickness, segments, color);
    }
    fn draw_ellipse(&mut self, center: Vec2, radii: Vec2, rotation: f32, color: Color) {
        self.inner.draw_ellipse(center, radii, rotation, color);
    }
    fn draw_ellipse_outline(
        &mut self,
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        thickness: f32,
        color: Color,
    ) {
        self.inner
            .draw_ellipse_outline(center, radii, rotation, thickness, color);
    }
    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color) {
        self.inner.draw_line(a, b, thickness, color);
    }
    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        self.inner.draw_triangle(a, b, c, color);
    }
    fn draw_triangles(&mut self, vertices: &[ColorVertex]) {
        self.inner.draw_triangles(vertices);
    }
    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color) {
        self.inner.draw_sprite(texture, dst, src, tint);
    }
    fn draw_sprite_fx(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        fx: SpriteFx,
    ) {
        self.inner.draw_sprite_fx(texture, dst, src, tint, fx);
    }
    fn set_blend(&mut self, blend: BlendMode) {
        self.inner.set_blend(blend);
    }
    fn blend(&self) -> BlendMode {
        self.inner.blend()
    }
    fn begin_picture(&mut self, picture: Picture, width: u32, height: u32, clear: Color) -> bool {
        let on = self.inner.begin_picture(picture, width, height, clear);
        if on {
            self.in_picture = true;
        }
        on
    }
    fn end_picture(&mut self) {
        self.in_picture = false;
        self.inner.end_picture();
    }
    fn draw_picture(&mut self, picture: Picture, dst: Rect) {
        self.inner.draw_picture(picture, dst);
    }
    fn draw_lights(&mut self, ambient: Color, lights: &[Light], shadows: &[Outlines]) {
        self.inner.draw_lights(ambient, lights, shadows);
    }
    fn create_shader(&mut self, code: &ShaderCode) -> Result<ShaderId, ServerError> {
        self.inner.create_shader(code)
    }
    fn destroy_shader(&mut self, id: ShaderId) {
        self.inner.destroy_shader(id);
    }
    fn draw_sprite_material(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        material: &Material,
    ) {
        self.inner
            .draw_sprite_material(texture, dst, src, tint, material);
    }
    fn begin_layer(&mut self, area: Rect) -> bool {
        self.inner.begin_layer(area)
    }
    fn end_layer(&mut self, material: &Material) {
        self.inner.end_layer(material);
    }
    fn draw_screen_material(&mut self, area: Rect, material: &Material) {
        self.inner.draw_screen_material(area, material);
    }

    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
        let m = match self.font {
            Some(font) => self.inner.measure_text_with_font(font, text, size),
            None => self.inner.measure_text(text, size),
        };
        self.note_text(text, pos, m, size);
        self.inner.draw_text(text, pos, size, color);
    }
    fn draw_text_with_font(
        &mut self,
        font: FontId,
        text: &str,
        pos: Vec2,
        size: f32,
        color: Color,
    ) {
        let m = self.inner.measure_text_with_font(font, text, size);
        self.note_text(text, pos, m, size);
        self.inner.draw_text_with_font(font, text, pos, size, color);
    }
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        self.inner.measure_text(text, size)
    }
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics {
        self.inner.measure_text_with_font(font, text, size)
    }
    fn measure_line(&self, font: Option<FontId>, text: &str, size: f32) -> TextMetrics {
        self.inner.measure_line(font, text, size)
    }
    fn set_default_font(&mut self, font: Option<FontId>) {
        self.font = font;
        self.inner.set_default_font(font);
    }

    fn create_texture(&mut self, image: &Image) -> Result<TextureId, ServerError> {
        self.inner.create_texture(image)
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.inner.destroy_texture(id);
    }
    fn set_texture_filter(&mut self, id: TextureId, filter: TextureFilter) {
        self.inner.set_texture_filter(id, filter);
    }
    fn create_font(&mut self, bytes: &[u8]) -> Result<FontId, ServerError> {
        self.inner.create_font(bytes)
    }
    fn destroy_font(&mut self, id: FontId) {
        self.inner.destroy_font(id);
    }
    fn supports(&self, feature: RenderFeature) -> bool {
        self.inner.supports(feature)
    }
    fn draw_count(&self) -> u64 {
        self.inner.draw_count()
    }
    fn pixel_density(&self) -> f32 {
        self.inner.pixel_density()
    }
    fn read_back(&mut self, area: Rect) -> Option<Image> {
        self.inner.read_back(area)
    }
}
