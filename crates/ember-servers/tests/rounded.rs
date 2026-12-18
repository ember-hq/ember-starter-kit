//! Rounded rects (v0.4 D7.1): the trait's default methods, the mock's
//! record of them, and the pass-through renderers.

use ember_core::math::Rect;
use ember_core::{Color, Image};
use ember_servers::*;
use glam::{Affine2, Vec2};

/// A renderer with only the required methods: the defaults run.
struct Plain(MockRenderer);

impl RenderingServer for Plain {
    fn begin_frame(&mut self, viewport: Rect) {
        self.0.begin_frame(viewport);
    }
    fn end_frame(&mut self) {
        self.0.end_frame();
    }
    fn set_clear_color(&mut self, color: Color) {
        self.0.set_clear_color(color);
    }
    fn viewport(&self) -> Rect {
        self.0.viewport()
    }
    fn set_camera(&mut self, camera: Camera2d) {
        self.0.set_camera(camera);
    }
    fn camera(&self) -> Camera2d {
        self.0.camera()
    }
    fn set_z(&mut self, z: f32) {
        self.0.set_z(z);
    }
    fn current_z(&self) -> f32 {
        self.0.current_z()
    }
    fn push_clip_rect(&mut self, rect: Rect) {
        self.0.push_clip_rect(rect);
    }
    fn pop_clip_rect(&mut self) {
        self.0.pop_clip_rect();
    }
    fn clip_rect(&self) -> Option<Rect> {
        self.0.clip_rect()
    }
    fn push_transform(&mut self, t: Affine2) {
        self.0.push_transform(t);
    }
    fn pop_transform(&mut self) {
        self.0.pop_transform();
    }
    fn transform(&self) -> Affine2 {
        self.0.transform()
    }
    fn draw_rect(&mut self, rect: Rect, color: Color) {
        self.0.draw_rect(rect, color);
    }
    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color) {
        self.0.draw_rect_outline(rect, thickness, color);
    }
    fn draw_rect_rotated(&mut self, rect: Rect, rotation: f32, color: Color) {
        self.0.draw_rect_rotated(rect, rotation, color);
    }
    fn draw_circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.0.draw_circle(center, radius, color);
    }
    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color) {
        self.0.draw_circle_outline(center, radius, thickness, color);
    }
    fn draw_regular_polygon(&mut self, c: Vec2, sides: u8, r: f32, rot: f32, color: Color) {
        self.0.draw_regular_polygon(c, sides, r, rot, color);
    }
    fn draw_regular_polygon_outline(
        &mut self,
        c: Vec2,
        sides: u8,
        r: f32,
        rot: f32,
        t: f32,
        color: Color,
    ) {
        self.0
            .draw_regular_polygon_outline(c, sides, r, rot, t, color);
    }
    fn draw_arc(
        &mut self,
        c: Vec2,
        r: f32,
        start: f32,
        sweep: f32,
        t: f32,
        segments: u8,
        color: Color,
    ) {
        self.0.draw_arc(c, r, start, sweep, t, segments, color);
    }
    fn draw_ellipse(&mut self, c: Vec2, radii: Vec2, rot: f32, color: Color) {
        self.0.draw_ellipse(c, radii, rot, color);
    }
    fn draw_ellipse_outline(&mut self, c: Vec2, radii: Vec2, rot: f32, t: f32, color: Color) {
        self.0.draw_ellipse_outline(c, radii, rot, t, color);
    }
    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color) {
        self.0.draw_line(a, b, thickness, color);
    }
    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        self.0.draw_triangle(a, b, c, color);
    }
    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color) {
        self.0.draw_sprite(texture, dst, src, tint);
    }
    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
        self.0.draw_text(text, pos, size, color);
    }
    fn draw_text_with_font(&mut self, font: FontId, text: &str, pos: Vec2, size: f32, c: Color) {
        self.0.draw_text_with_font(font, text, pos, size, c);
    }
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        self.0.measure_text(text, size)
    }
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics {
        self.0.measure_text_with_font(font, text, size)
    }
    fn set_default_font(&mut self, font: Option<FontId>) {
        self.0.set_default_font(font);
    }
    fn create_texture(&mut self, image: &Image) -> Result<TextureId, ServerError> {
        self.0.create_texture(image)
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.0.destroy_texture(id);
    }
    fn set_texture_filter(&mut self, id: TextureId, filter: TextureFilter) {
        self.0.set_texture_filter(id, filter);
    }
    fn create_font(&mut self, bytes: &[u8]) -> Result<FontId, ServerError> {
        self.0.create_font(bytes)
    }
    fn destroy_font(&mut self, id: FontId) {
        self.0.destroy_font(id);
    }
    fn supports(&self, feature: RenderFeature) -> bool {
        self.0.supports(feature)
    }
}

const FRAME: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 800.0,
    h: 600.0,
};

fn plain() -> Plain {
    let mut p = Plain(MockRenderer::new());
    p.begin_frame(FRAME);
    p
}

fn mock() -> MockRenderer {
    let mut m = MockRenderer::new();
    m.begin_frame(FRAME);
    m
}

#[test]
fn radius_zero_is_the_plain_call_in_the_defaults_and_the_mock() {
    let rect = Rect::new(10.0, 10.0, 50.0, 20.0);
    for r in [&mut plain() as &mut dyn RenderingServer, &mut mock()] {
        r.draw_rect_rounded(rect, 0.0, Color::RED);
        r.draw_rect_rounded_outline(rect, -2.0, 1.0, Color::RED);
        r.draw_rect_soft(rect, 0.0, 0.0, Color::RED);
    }
    let mut p = plain();
    p.draw_rect_rounded(rect, 0.0, Color::RED);
    p.draw_rect_rounded_outline(rect, 0.0, 1.0, Color::BLUE);
    p.draw_rect_soft(rect, 0.0, 0.0, Color::GREEN);
    let calls = p.0.calls();
    assert!(matches!(calls[0], RecordedCall::DrawRect { color, .. } if color == Color::RED));
    assert!(matches!(
        calls[1],
        RecordedCall::DrawRectOutline { thickness, color, .. } if thickness == 1.0 && color == Color::BLUE
    ));
    assert!(matches!(calls[2], RecordedCall::DrawRect { color, .. } if color == Color::GREEN));
    assert_eq!(calls.len(), 3);
}

#[test]
fn the_default_cuts_a_rounded_rect_into_triangles_inside_it() {
    let rect = Rect::new(10.0, 20.0, 60.0, 30.0);
    let mut p = plain();
    p.draw_rect_rounded(rect, 6.0, Color::RED);
    let calls = p.0.calls();
    assert!(calls.len() > 8);
    let mut area = 0.0;
    for call in calls {
        let RecordedCall::DrawTriangle { a, b, c, color, .. } = call else {
            panic!("{call:?}");
        };
        assert_eq!(*color, Color::RED);
        for p in [a, b, c] {
            assert!(p.x >= 10.0 - 1e-3 && p.x <= 70.0 + 1e-3);
            assert!(p.y >= 20.0 - 1e-3 && p.y <= 50.0 + 1e-3);
        }
        area += (*b - *a).perp_dot(*c - *a).abs() / 2.0;
    }
    // The corners are cut away (a little more than a true curve: three
    // pieces each at this size), and nothing is drawn twice.
    let full = 60.0 * 30.0;
    let corners = (4.0 - std::f32::consts::PI) * 36.0;
    assert!(area < full && area > full - corners - 8.0, "{area}");
}

#[test]
fn the_default_outline_stays_inside_and_the_soft_rect_grows_out() {
    let rect = Rect::new(0.0, 0.0, 40.0, 40.0);
    let mut p = plain();
    p.draw_rect_rounded_outline(rect, 8.0, 2.0, Color::WHITE);
    assert!(
        p.0.calls()
            .iter()
            .all(|c| matches!(c, RecordedCall::DrawTriangle { .. }))
    );
    let mut p = plain();
    p.draw_rect_soft(rect, 8.0, 8.0, Color::new(0.0, 0.0, 0.0, 0.5));
    let (mut min, mut max) = (f32::MAX, f32::MIN);
    for call in p.0.calls() {
        if let RecordedCall::DrawTriangle { a, b, c, color, .. } = call {
            assert!(color.a < 0.5);
            for p in [a, b, c] {
                min = min.min(p.x);
                max = max.max(p.x);
            }
        }
    }
    assert!((-4.0 - 1e-3..0.0).contains(&min), "{min}");
    assert!(max > 40.0 && max < 44.0 + 1e-3, "{max}");
}

#[test]
fn the_mock_records_rounded_and_soft_rects() {
    let mut m = mock();
    m.set_z(3.0);
    let rect = Rect::new(1.0, 2.0, 30.0, 20.0);
    m.draw_rect_rounded(rect, 6.0, Color::RED);
    m.draw_rect_rounded_outline(rect, 6.0, 2.0, Color::RED);
    m.draw_rect_soft(rect, 10.0, 8.0, Color::BLACK);
    let calls: Vec<_> = m
        .calls()
        .iter()
        .filter(|c| !matches!(c, RecordedCall::SetZ(_)))
        .cloned()
        .collect();
    assert_eq!(
        calls,
        [
            RecordedCall::DrawRectRounded {
                rect,
                radius: 6.0,
                thickness: None,
                color: Color::RED,
                z: 3.0
            },
            RecordedCall::DrawRectRounded {
                rect,
                radius: 6.0,
                thickness: Some(2.0),
                color: Color::RED,
                z: 3.0
            },
            RecordedCall::DrawRectSoft {
                rect,
                radius: 10.0,
                softness: 8.0,
                color: Color::BLACK,
                z: 3.0
            },
        ]
    );
}

#[test]
fn canvas_passes_rounded_rects_through_and_bounds_hold_them() {
    let mut m = mock();
    let rect = Rect::new(5.0, 5.0, 20.0, 10.0);
    {
        let mut c = Canvas::new(&mut m, Rect::new(0.0, 0.0, 100.0, 100.0));
        c.draw_rect_rounded(rect, 4.0, Color::RED);
        c.draw_rect_soft(rect, 4.0, 2.0, Color::RED);
    }
    assert_eq!(m.calls().len(), 2);
    let fonts = MockRenderer::new();
    let mut b = BoundsRecorder::new(&fonts);
    b.draw_rect_soft(rect, 4.0, 4.0, Color::RED);
    assert_eq!(b.bounds(), Some(Rect::new(3.0, 3.0, 24.0, 14.0)));
}

// --- Triangles with a colour per corner (v0.4 D7.6) ----------------------

fn corner(x: f32, y: f32, color: Color) -> ColorVertex {
    ColorVertex::new(Vec2::new(x, y), color)
}

#[test]
fn the_default_fills_each_triangle_with_its_corners_average() {
    let mut p = plain();
    let clear = Color::new(1.0, 0.0, 0.0, 0.0);
    p.draw_triangles(&[
        corner(0.0, 0.0, Color::RED),
        corner(10.0, 0.0, Color::RED),
        corner(0.0, 10.0, clear),
        // Two corners of a triangle never finished: left out.
        corner(5.0, 5.0, Color::RED),
        corner(6.0, 6.0, Color::RED),
    ]);
    let calls = p.0.take_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    match &calls[0] {
        RecordedCall::DrawTriangle { a, b, c, color, .. } => {
            assert_eq!(
                (*a, *b, *c),
                (Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0))
            );
            assert_eq!((color.r, color.g), (1.0, 0.0));
            assert!((color.a - 2.0 / 3.0).abs() < 1e-6);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(average_color(&[]).a, 0.0);
}

#[test]
fn the_mock_records_triangles_in_screen_space_and_canvas_passes_them() {
    let mut m = mock();
    m.push_transform(Affine2::from_translation(Vec2::new(100.0, 50.0)));
    m.draw_triangles(&[
        corner(0.0, 0.0, Color::RED),
        corner(10.0, 0.0, Color::WHITE),
        corner(0.0, 10.0, Color::BLACK),
        corner(1.0, 1.0, Color::RED),
    ]);
    m.pop_transform();
    {
        let mut c = Canvas::new(&mut m, Rect::new(0.0, 0.0, 100.0, 100.0));
        c.draw_triangles(&[
            corner(0.0, 0.0, Color::RED),
            corner(1.0, 0.0, Color::RED),
            corner(0.0, 1.0, Color::RED),
        ]);
    }
    let calls = m.take_calls();
    let batches: Vec<&Vec<ColorVertex>> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawTriangles { vertices, .. } => Some(vertices),
            _ => None,
        })
        .collect();
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].len(), 3, "whole triangles only");
    assert_eq!(batches[0][1].pos, Vec2::new(110.0, 50.0));
    assert_eq!(batches[0][2].color, Color::BLACK);
    let fonts = MockRenderer::new();
    let mut b = BoundsRecorder::new(&fonts);
    b.draw_triangles(&[
        corner(2.0, 3.0, Color::RED),
        corner(12.0, 3.0, Color::RED),
        corner(2.0, 8.0, Color::RED),
    ]);
    assert_eq!(b.bounds(), Some(Rect::new(2.0, 3.0, 10.0, 5.0)));
}
