//! A game drawn inside a bigger window: the editor's preview and Play.
//!
//! A tree reads [`RenderingServer::viewport`] as its canvas: a
//! `Camera2D` centres on it and a `UiRoot` lays out in it. Inside the
//! editor that is the whole window, so a game with a camera came out
//! shifted. [`Canvas`] passes every call through and reports `canvas`
//! as the viewport instead.

use crate::{
    Camera2d, Circle, FontId, RenderFeature, RenderingServer, ServerError, TextMetrics,
    TextureFilter, TextureId,
};
use ember_core::math::Rect;
use ember_core::{Color, Image};
use glam::{Affine2, Vec2};

/// `inner`, with `canvas` as its viewport.
pub struct Canvas<'a> {
    inner: &'a mut dyn RenderingServer,
    canvas: Rect,
}

impl<'a> Canvas<'a> {
    pub fn new(inner: &'a mut dyn RenderingServer, canvas: Rect) -> Self {
        Self { inner, canvas }
    }
}

impl RenderingServer for Canvas<'_> {
    fn begin_frame(&mut self, viewport: Rect) {
        self.inner.begin_frame(viewport);
    }
    fn end_frame(&mut self) {
        self.inner.end_frame();
    }
    fn set_clear_color(&mut self, color: Color) {
        self.inner.set_clear_color(color);
    }
    fn viewport(&self) -> Rect {
        self.canvas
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
    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color) {
        self.inner.draw_sprite(texture, dst, src, tint);
    }
    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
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
        self.inner.draw_text_with_font(font, text, pos, size, color);
    }
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        self.inner.measure_text(text, size)
    }
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics {
        self.inner.measure_text_with_font(font, text, size)
    }
    fn set_default_font(&mut self, font: Option<FontId>) {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockRenderer;

    #[test]
    fn the_canvas_is_the_viewport_and_the_rest_passes_through() {
        let mut mock = MockRenderer::new();
        mock.begin_frame(Rect::new(0.0, 0.0, 1100.0, 728.0));
        let mut canvas = Canvas::new(&mut mock, Rect::new(0.0, 0.0, 320.0, 180.0));
        assert_eq!(canvas.viewport(), Rect::new(0.0, 0.0, 320.0, 180.0));
        canvas.draw_rect(Rect::new(1.0, 2.0, 3.0, 4.0), Color::WHITE);
        assert_eq!(mock.viewport(), Rect::new(0.0, 0.0, 1100.0, 728.0));
        assert_eq!(mock.calls().len(), 1);
    }
}
