//! A game drawn inside a bigger window: the editor's preview and Play.
//!
//! A tree reads [`RenderingServer::viewport`] as its canvas: a
//! `Camera2D` centres on it and a `UiRoot` lays out in it. Inside the
//! editor that is the whole window, so a game with a camera came out
//! shifted. [`Canvas`] passes every call through and reports `canvas`
//! as the viewport instead.

use crate::{
    BlendMode, Camera2d, Circle, FontId, Light, Material, Outlines, Picture, RenderFeature,
    RenderingServer, ServerError, ShaderCode, ShaderId, SpriteFx, TextMetrics, TextureFilter,
    TextureId,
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
    fn draw_count(&self) -> u64 {
        self.inner.draw_count()
    }
    fn pixel_density(&self) -> f32 {
        self.inner.pixel_density()
    }
    fn read_back(&mut self, area: Rect) -> Option<Image> {
        self.inner.read_back(area)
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
        self.inner.draw_rect(rect, color);
    }
    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color) {
        self.inner.draw_rect_outline(rect, thickness, color);
    }
    fn draw_rect_rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.inner.draw_rect_rounded(rect, radius, color);
    }
    fn draw_rect_rounded_outline(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        self.inner
            .draw_rect_rounded_outline(rect, radius, thickness, color);
    }
    fn draw_rect_soft(&mut self, rect: Rect, radius: f32, softness: f32, color: Color) {
        self.inner.draw_rect_soft(rect, radius, softness, color);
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
    fn draw_triangles(&mut self, vertices: &[crate::ColorVertex]) {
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
        self.inner.begin_picture(picture, width, height, clear)
    }
    fn end_picture(&mut self) {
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

    #[test]
    fn the_pixel_density_is_the_screens() {
        let mut mock = MockRenderer::new();
        assert_eq!(mock.pixel_density(), 1.0);
        mock.pixel_density = 2.0;
        let canvas = Canvas::new(&mut mock, Rect::new(0.0, 0.0, 320.0, 180.0));
        assert_eq!(canvas.pixel_density(), 2.0);
        // A server that does not know says 1; so does a zero.
        let mut unset = MockRenderer::default();
        assert_eq!(unset.pixel_density(), 1.0);
        unset.pixel_density = 0.0;
        assert_eq!(unset.pixel_density(), 1.0);
    }
}
