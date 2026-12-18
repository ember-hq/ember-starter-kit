//! [`BoundsRecorder`]: a renderer that draws nothing and keeps the area
//! of everything drawn on it. The editor draws a node on it to outline
//! what the node shows when the node does not say (v0.4: a HUD's text).

use crate::*;
use ember_core::math::Rect;
use ember_core::{Color, Image};
use glam::{Affine2, Vec2};

/// Draws nothing; [`bounds`](Self::bounds) is the box around every
/// shape, sprite and text drawn so far, in the space the recorder
/// started in (pushed transforms apply). Text is measured by `fonts`,
/// the real renderer, so its box is the one the game shows.
pub struct BoundsRecorder<'a> {
    fonts: &'a dyn RenderingServer,
    min: Vec2,
    max: Vec2,
    transforms: Vec<Affine2>,
    clips: Vec<Rect>,
    camera: Camera2d,
    z: f32,
    font: Option<FontId>,
}

impl<'a> BoundsRecorder<'a> {
    pub fn new(fonts: &'a dyn RenderingServer) -> Self {
        Self {
            fonts,
            min: Vec2::splat(f32::INFINITY),
            max: Vec2::splat(f32::NEG_INFINITY),
            transforms: Vec::new(),
            clips: Vec::new(),
            camera: fonts.camera(),
            z: 0.0,
            font: None,
        }
    }

    /// The box around all that was drawn; `None` if nothing was.
    pub fn bounds(&self) -> Option<Rect> {
        (self.min.x <= self.max.x && self.min.y <= self.max.y).then(|| {
            Rect::new(
                self.min.x,
                self.min.y,
                self.max.x - self.min.x,
                self.max.y - self.min.y,
            )
        })
    }

    fn point(&mut self, p: Vec2) {
        let p = self.transform().transform_point2(p);
        if p.is_finite() {
            self.min = self.min.min(p);
            self.max = self.max.max(p);
        }
    }

    fn rect(&mut self, r: Rect) {
        for p in [
            Vec2::new(r.x, r.y),
            Vec2::new(r.x + r.w, r.y),
            Vec2::new(r.x, r.y + r.h),
            Vec2::new(r.x + r.w, r.y + r.h),
        ] {
            self.point(p);
        }
    }

    /// The square around a circle or a shape of that radius.
    fn round(&mut self, center: Vec2, radius: f32) {
        let r = radius.abs();
        self.rect(Rect::new(center.x - r, center.y - r, 2.0 * r, 2.0 * r));
    }

    /// Text drawn with its baseline at `pos`.
    fn text(&mut self, m: TextMetrics, pos: Vec2) {
        if m.width > 0.0 || m.height > 0.0 {
            self.rect(Rect::new(pos.x, pos.y - m.offset_y, m.width, m.height));
        }
    }
}

impl RenderingServer for BoundsRecorder<'_> {
    fn begin_frame(&mut self, _viewport: Rect) {}
    fn end_frame(&mut self) {}
    fn set_clear_color(&mut self, _color: Color) {}
    fn viewport(&self) -> Rect {
        self.fonts.viewport()
    }
    fn set_camera(&mut self, camera: Camera2d) {
        self.camera = camera;
    }
    fn camera(&self) -> Camera2d {
        self.camera
    }
    fn set_z(&mut self, z: f32) {
        self.z = z;
    }
    fn current_z(&self) -> f32 {
        self.z
    }
    fn push_clip_rect(&mut self, rect: Rect) {
        self.clips.push(rect);
    }
    fn pop_clip_rect(&mut self) {
        self.clips.pop();
    }
    fn clip_rect(&self) -> Option<Rect> {
        self.clips.last().copied()
    }
    fn push_transform(&mut self, t: Affine2) {
        let now = self.transform();
        self.transforms.push(now * t);
    }
    fn pop_transform(&mut self) {
        self.transforms.pop();
    }
    fn transform(&self) -> Affine2 {
        self.transforms.last().copied().unwrap_or(Affine2::IDENTITY)
    }
    fn draw_rect(&mut self, rect: Rect, _color: Color) {
        self.rect(rect);
    }
    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, _color: Color) {
        let h = thickness / 2.0;
        self.rect(Rect::new(
            rect.x - h,
            rect.y - h,
            rect.w + thickness,
            rect.h + thickness,
        ));
    }
    fn draw_rect_rotated(&mut self, rect: Rect, rotation_radians: f32, _color: Color) {
        // Turned about its centre, as the backends do.
        let centre = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let turn = Affine2::from_angle_translation(rotation_radians, centre);
        let half = Vec2::new(rect.w / 2.0, rect.h / 2.0);
        for corner in [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(-half.x, half.y),
            half,
        ] {
            self.point(turn.transform_point2(corner));
        }
    }
    fn draw_circle(&mut self, center: Vec2, radius: f32, _color: Color) {
        self.round(center, radius);
    }
    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, _color: Color) {
        self.round(center, radius.abs() + thickness / 2.0);
    }
    fn draw_regular_polygon(
        &mut self,
        center: Vec2,
        _sides: u8,
        radius: f32,
        _rotation: f32,
        _color: Color,
    ) {
        self.round(center, radius);
    }
    fn draw_regular_polygon_outline(
        &mut self,
        center: Vec2,
        _sides: u8,
        radius: f32,
        _rotation: f32,
        thickness: f32,
        _color: Color,
    ) {
        self.round(center, radius.abs() + thickness / 2.0);
    }
    fn draw_arc(
        &mut self,
        center: Vec2,
        radius: f32,
        _start: f32,
        _sweep: f32,
        thickness: f32,
        _segments: u8,
        _color: Color,
    ) {
        self.round(center, radius.abs() + thickness / 2.0);
    }
    fn draw_ellipse(&mut self, center: Vec2, radii: Vec2, _rotation: f32, _color: Color) {
        self.round(center, radii.x.abs().max(radii.y.abs()));
    }
    fn draw_ellipse_outline(
        &mut self,
        center: Vec2,
        radii: Vec2,
        _rotation: f32,
        thickness: f32,
        _color: Color,
    ) {
        self.round(center, radii.x.abs().max(radii.y.abs()) + thickness / 2.0);
    }
    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, _color: Color) {
        let h = thickness / 2.0;
        for p in [a, b] {
            self.rect(Rect::new(p.x - h, p.y - h, thickness, thickness));
        }
    }
    fn draw_rect_rounded(&mut self, rect: Rect, _radius: f32, _color: Color) {
        self.rect(rect);
    }
    fn draw_rect_rounded_outline(&mut self, rect: Rect, _radius: f32, _t: f32, _color: Color) {
        self.rect(rect);
    }
    fn draw_rect_soft(&mut self, rect: Rect, _radius: f32, softness: f32, _color: Color) {
        let h = if softness > 0.0 { softness / 2.0 } else { 0.0 };
        self.rect(Rect::new(
            rect.x - h,
            rect.y - h,
            rect.w + softness.max(0.0),
            rect.h + softness.max(0.0),
        ));
    }
    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, _color: Color) {
        for p in [a, b, c] {
            self.point(p);
        }
    }
    fn draw_sprite(&mut self, _texture: TextureId, dst: Rect, _src: Option<Rect>, _tint: Color) {
        self.rect(dst);
    }
    fn draw_picture(&mut self, _picture: Picture, dst: Rect) {
        self.rect(dst);
    }
    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, _color: Color) {
        let m = match self.font {
            Some(font) => self.fonts.measure_text_with_font(font, text, size),
            None => self.fonts.measure_text(text, size),
        };
        self.text(m, pos);
    }
    fn draw_text_with_font(
        &mut self,
        font: FontId,
        text: &str,
        pos: Vec2,
        size: f32,
        _color: Color,
    ) {
        let m = self.fonts.measure_text_with_font(font, text, size);
        self.text(m, pos);
    }
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        match self.font {
            Some(font) => self.fonts.measure_text_with_font(font, text, size),
            None => self.fonts.measure_text(text, size),
        }
    }
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics {
        self.fonts.measure_text_with_font(font, text, size)
    }
    fn set_default_font(&mut self, font: Option<FontId>) {
        self.font = font;
    }
    /// Drawing only: a node that loads a picture while it draws gets
    /// an error here, and its picture is left out.
    fn create_texture(&mut self, _image: &Image) -> Result<TextureId, ServerError> {
        Err(ServerError::Backend(
            "the bounds recorder only measures".into(),
        ))
    }
    fn destroy_texture(&mut self, _id: TextureId) {}
    fn set_texture_filter(&mut self, _id: TextureId, _filter: TextureFilter) {}
    fn create_font(&mut self, _bytes: &[u8]) -> Result<FontId, ServerError> {
        Err(ServerError::Backend(
            "the bounds recorder only measures".into(),
        ))
    }
    fn destroy_font(&mut self, _id: FontId) {}
    fn supports(&self, feature: RenderFeature) -> bool {
        self.fonts.supports(feature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_box_of_what_was_drawn() {
        let fonts = MockRenderer::new();
        let mut r = BoundsRecorder::new(&fonts);
        assert_eq!(r.bounds(), None);
        r.draw_rect(Rect::new(10.0, 20.0, 30.0, 40.0), Color::WHITE);
        r.draw_circle(Vec2::new(100.0, 100.0), 5.0, Color::WHITE);
        assert_eq!(r.bounds(), Some(Rect::new(10.0, 20.0, 95.0, 85.0)));
    }

    #[test]
    fn text_is_measured_by_the_real_renderer_from_its_baseline() {
        let mut fonts = MockRenderer::new();
        fonts.text_width_per_size = 0.5;
        fonts.text_height_per_size = 1.0;
        let m = fonts.measure_text("0   0", 48.0);
        let mut r = BoundsRecorder::new(&fonts);
        r.draw_text("0   0", Vec2::new(350.0, 50.0), 48.0, Color::WHITE);
        assert_eq!(
            r.bounds(),
            Some(Rect::new(350.0, 50.0 - m.offset_y, m.width, m.height))
        );
    }

    #[test]
    fn pushed_transforms_move_what_follows() {
        let fonts = MockRenderer::new();
        let mut r = BoundsRecorder::new(&fonts);
        r.push_transform(Affine2::from_translation(Vec2::new(100.0, 0.0)));
        r.draw_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::WHITE);
        r.pop_transform();
        r.draw_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::WHITE);
        assert_eq!(r.bounds(), Some(Rect::new(0.0, 0.0, 110.0, 10.0)));
    }
}
