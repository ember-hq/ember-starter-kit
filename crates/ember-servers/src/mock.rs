//! Recording backend. Records every `draw_*` call in order with the
//! z-level active at the moment of the call. Every other method is
//! a no-op or returns a default.
//!
//! This is the test harness for `ember_scene`, `ember_ui`, and any
//! crate that wants to verify "what would this render look like"
//! without a window.

use crate::*;
use ember_core::math::Rect;
use ember_core::{Color, Image};
use glam::Vec2;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum RecordedCall {
    SetClearColor(Color),
    SetCamera(Camera2d),
    SetZ(f32),
    SetDefaultFont(Option<FontId>),
    /// `rect` as requested; `effective` after intersecting with the parent.
    PushClipRect {
        rect: Rect,
        effective: Rect,
    },
    PopClipRect,
    /// A node transform that does not fold into a camera (rotation,
    /// non-uniform or negative scale; ADR-064): the full transform in
    /// effect after the push. Draws until the matching pop are recorded
    /// in local coordinates.
    PushTransform(glam::Affine2),
    /// Closes a [`PushTransform`](Self::PushTransform).
    PopTransform,
    DrawRect {
        rect: Rect,
        color: Color,
        z: f32,
    },
    DrawRectOutline {
        rect: Rect,
        thickness: f32,
        color: Color,
        z: f32,
    },
    /// `draw_rect_rounded` (`thickness: None`) or
    /// `draw_rect_rounded_outline`, with a radius above 0 (0 records a
    /// `DrawRect` / `DrawRectOutline`). `radius` as requested.
    DrawRectRounded {
        rect: Rect,
        radius: f32,
        thickness: Option<f32>,
        color: Color,
        z: f32,
    },
    /// `draw_rect_soft` with a softness above 0.
    DrawRectSoft {
        rect: Rect,
        radius: f32,
        softness: f32,
        color: Color,
        z: f32,
    },
    DrawRectRotated {
        rect: Rect,
        rotation: f32,
        color: Color,
        z: f32,
    },
    DrawRegularPolygon {
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        /// `None` when filled.
        thickness: Option<f32>,
        color: Color,
        z: f32,
    },
    DrawArc {
        center: Vec2,
        radius: f32,
        start: f32,
        sweep: f32,
        thickness: f32,
        segments: u8,
        color: Color,
        z: f32,
    },
    DrawEllipse {
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        /// `None` when filled.
        thickness: Option<f32>,
        color: Color,
        z: f32,
    },
    DrawCircle {
        center: Vec2,
        radius: f32,
        color: Color,
        z: f32,
    },
    /// One [`draw_circles`](RenderingServer::draw_circles) batch, each
    /// circle in screen space.
    DrawCircles {
        circles: Vec<Circle>,
        z: f32,
    },
    DrawCircleOutline {
        center: Vec2,
        radius: f32,
        thickness: f32,
        color: Color,
        z: f32,
    },
    DrawLine {
        a: Vec2,
        b: Vec2,
        thickness: f32,
        color: Color,
        z: f32,
    },
    DrawTriangle {
        a: Vec2,
        b: Vec2,
        c: Vec2,
        color: Color,
        z: f32,
    },
    /// One [`draw_triangles`](RenderingServer::draw_triangles) call, its
    /// corners in screen space (whole triangles only).
    DrawTriangles {
        vertices: Vec<crate::ColorVertex>,
        z: f32,
    },
    DrawSprite {
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        z: f32,
    },
    /// A sprite with a flash or an outline (v0.4 L2).
    DrawSpriteFx {
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        fx: SpriteFx,
        z: f32,
    },
    SetBlend(BlendMode),
    BeginPicture {
        picture: Picture,
        width: u32,
        height: u32,
        clear: Color,
    },
    EndPicture,
    DrawPicture {
        picture: Picture,
        dst: Rect,
    },
    /// Lights in world space, as given, and what stops each one.
    DrawLights {
        ambient: Color,
        lights: Vec<Light>,
        shadows: Vec<Outlines>,
    },
    DrawText {
        text: String,
        pos: Vec2,
        size: f32,
        color: Color,
        z: f32,
    },
    DrawTextWithFont {
        font: FontId,
        text: String,
        pos: Vec2,
        size: f32,
        color: Color,
        z: f32,
    },
    /// A shader compiled ([`create_shader`](RenderingServer::create_shader)).
    CreateShader {
        id: ShaderId,
        label: String,
    },
    DestroyShader(ShaderId),
    /// A sprite through a shader (v0.4 L2).
    DrawSpriteMaterial {
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        shader: ShaderRef,
        values: Vec<[f32; 4]>,
        time: f32,
        z: f32,
    },
    /// Draws until the matching `EndLayer` go on a layer over `area`.
    BeginLayer {
        area: Rect,
    },
    /// The layer, laid through a shader in `blend`.
    EndLayer {
        shader: ShaderRef,
        values: Vec<[f32; 4]>,
        time: f32,
        blend: BlendMode,
    },
    /// A screen effect over `area`.
    DrawScreenMaterial {
        area: Rect,
        shader: ShaderRef,
        values: Vec<[f32; 4]>,
        time: f32,
    },
    CreateTexture(TextureId),
    DestroyTexture(TextureId),
    SetTextureFilter(TextureId, crate::TextureFilter),
    CreateFont(FontId),
    DestroyFont(FontId),
}

#[derive(Debug, Clone, Default)]
pub struct MockRenderer {
    calls: Vec<RecordedCall>,
    /// Draw requests so far (`draw_count`, v0.4 D3).
    draws: u64,
    viewport: Rect,
    camera: Camera2d,
    current_z: f32,
    default_font: Option<FontId>,
    next_texture: u64,
    next_font: u64,
    capabilities: HashSet<RenderFeature>,
    in_frame: bool,
    clip: ClipStack,
    transforms: TransformStack,
    blend: BlendMode,
    in_picture: bool,
    next_shader: u64,
    /// Open layers.
    layers: usize,
    /// When set, `create_shader` fails with this compiler message, as a
    /// real backend does on a broken shader.
    pub refuse_shaders: Option<String>,
    /// Fixed text width returned by `measure_text`, scaled by `size`.
    pub text_width_per_size: f32,
    /// Fixed text height returned by `measure_text`, scaled by `size`.
    pub text_height_per_size: f32,
    /// `measure_text` gives the ink's height, as a real font does: less
    /// without tall letters, more with one below the baseline.
    pub text_ink: bool,
    /// What `pixel_density` reports: 1 (`new`), or 2 to stand for a
    /// Retina window. Zero or less reads as 1.
    pub pixel_density: f32,
}

impl MockRenderer {
    pub fn new() -> Self {
        Self {
            text_width_per_size: 0.6,
            text_height_per_size: 1.0,
            pixel_density: 1.0,
            capabilities: HashSet::from([RenderFeature::AlphaBlending]),
            ..Default::default()
        }
    }

    pub fn calls(&self) -> &[RecordedCall] {
        &self.calls
    }
    pub fn take_calls(&mut self) -> Vec<RecordedCall> {
        std::mem::take(&mut self.calls)
    }
    pub fn clear_calls(&mut self) {
        self.calls.clear();
    }
    pub fn grant(&mut self, feature: RenderFeature) {
        self.capabilities.insert(feature);
    }

    /// Panics unless every call was preceded by `begin_frame` and
    /// followed by `end_frame`.
    pub fn assert_frame_closed(&self) {
        assert!(!self.in_frame, "end_frame was never called");
    }

    /// How draws are mapped before they are recorded: a foldable node
    /// transform (translation + uniform scale) is applied, so tests read
    /// where things land; anything else records local coordinates.
    fn local_map(&self) -> Camera2d {
        Camera2d::IDENTITY
            .folded(self.transforms.current())
            .unwrap_or(Camera2d::IDENTITY)
    }

    /// A rounded rect or its outline; a square one as the plain call.
    fn rounded(&mut self, rect: Rect, radius: f32, thickness: Option<f32>, color: Color) {
        if crate::rounded::clamp_radius(rect, radius) <= 0.0 {
            match thickness {
                None => self.draw_rect(rect, color),
                Some(t) => self.draw_rect_outline(rect, t, color),
            }
            return;
        }
        self.draws += 1;
        let m = self.local_map();
        self.calls.push(RecordedCall::DrawRectRounded {
            rect: m.rect_to_screen(rect),
            radius: m.length(radius),
            thickness: thickness.map(|t| m.length(t)),
            color,
            z: self.current_z,
        });
    }

    fn folds(&self) -> bool {
        Camera2d::IDENTITY
            .folded(self.transforms.current())
            .is_some()
    }
}

impl RenderingServer for MockRenderer {
    fn begin_frame(&mut self, viewport: Rect) {
        assert!(!self.in_frame, "begin_frame called twice without end_frame");
        assert_eq!(self.layers, 0, "a layer was never ended");
        self.viewport = viewport;
        self.in_frame = true;
        self.clip.clear();
        self.transforms.clear();
        self.blend = BlendMode::Alpha;
    }

    fn end_frame(&mut self) {
        assert!(self.in_frame, "end_frame called without begin_frame");
        self.in_frame = false;
    }

    fn set_clear_color(&mut self, color: Color) {
        self.calls.push(RecordedCall::SetClearColor(color));
    }

    fn viewport(&self) -> Rect {
        self.viewport
    }

    fn set_camera(&mut self, camera: Camera2d) {
        self.camera = camera;
        self.calls.push(RecordedCall::SetCamera(camera));
    }

    fn camera(&self) -> Camera2d {
        self.camera
    }

    fn set_z(&mut self, z: f32) {
        self.current_z = z;
        self.calls.push(RecordedCall::SetZ(z));
    }

    fn current_z(&self) -> f32 {
        self.current_z
    }

    fn push_clip_rect(&mut self, rect: Rect) {
        let effective = self.clip.push(rect);
        self.calls
            .push(RecordedCall::PushClipRect { rect, effective });
    }

    fn pop_clip_rect(&mut self) {
        self.clip.pop();
        self.calls.push(RecordedCall::PopClipRect);
    }

    fn clip_rect(&self) -> Option<Rect> {
        self.clip.current()
    }

    fn push_transform(&mut self, t: glam::Affine2) {
        self.transforms.push(t);
        if !self.folds() {
            self.calls
                .push(RecordedCall::PushTransform(self.transforms.current()));
        }
    }

    fn pop_transform(&mut self) {
        if self.transforms.depth() == 0 {
            return;
        }
        let recorded = !self.folds();
        self.transforms.pop();
        if recorded {
            self.calls.push(RecordedCall::PopTransform);
        }
    }

    fn transform(&self) -> glam::Affine2 {
        self.transforms.current()
    }

    fn draw_rect(&mut self, rect: Rect, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let rect = m.rect_to_screen(rect);
        self.calls.push(RecordedCall::DrawRect {
            rect,
            color,
            z: self.current_z,
        });
    }

    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let rect = m.rect_to_screen(rect);
        let thickness = m.length(thickness);
        self.calls.push(RecordedCall::DrawRectOutline {
            rect,
            thickness,
            color,
            z: self.current_z,
        });
    }

    fn draw_rect_rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.rounded(rect, radius, None, color);
    }

    fn draw_rect_rounded_outline(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        self.rounded(rect, radius, Some(thickness), color);
    }

    fn draw_rect_soft(&mut self, rect: Rect, radius: f32, softness: f32, color: Color) {
        if softness.is_nan() || softness <= 0.0 {
            self.draw_rect_rounded(rect, radius, color);
            return;
        }
        self.draws += 1;
        let m = self.local_map();
        self.calls.push(RecordedCall::DrawRectSoft {
            rect: m.rect_to_screen(rect),
            radius: m.length(radius),
            softness: m.length(softness),
            color,
            z: self.current_z,
        });
    }

    fn draw_rect_rotated(&mut self, rect: Rect, rotation_radians: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let rect = m.rect_to_screen(rect);
        self.calls.push(RecordedCall::DrawRectRotated {
            rect,
            rotation: rotation_radians,
            color,
            z: self.current_z,
        });
    }

    fn draw_circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radius = m.length(radius);
        self.calls.push(RecordedCall::DrawCircle {
            center,
            radius,
            color,
            z: self.current_z,
        });
    }

    fn draw_circles(&mut self, circles: &[Circle]) {
        self.draws += 1;
        if circles.is_empty() {
            return;
        }
        let m = self.local_map();
        let circles = circles
            .iter()
            .map(|c| Circle::new(m.world_to_screen(c.center), m.length(c.radius), c.color))
            .collect();
        self.calls.push(RecordedCall::DrawCircles {
            circles,
            z: self.current_z,
        });
    }

    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radius = m.length(radius);
        let thickness = m.length(thickness);
        self.calls.push(RecordedCall::DrawCircleOutline {
            center,
            radius,
            thickness,
            color,
            z: self.current_z,
        });
    }

    fn draw_regular_polygon(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        color: Color,
    ) {
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radius = m.length(radius);
        let z = self.current_z;
        self.calls.push(RecordedCall::DrawRegularPolygon {
            center,
            sides,
            radius,
            rotation,
            thickness: None,
            color,
            z,
        });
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
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radius = m.length(radius);
        let thickness = m.length(thickness);
        let z = self.current_z;
        self.calls.push(RecordedCall::DrawRegularPolygon {
            center,
            sides,
            radius,
            rotation,
            thickness: Some(thickness),
            color,
            z,
        });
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
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radius = m.length(radius);
        let thickness = m.length(thickness);
        let z = self.current_z;
        self.calls.push(RecordedCall::DrawArc {
            center,
            radius,
            start,
            sweep,
            thickness,
            segments,
            color,
            z,
        });
    }

    fn draw_ellipse(&mut self, center: Vec2, radii: Vec2, rotation: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radii = radii * m.zoom;
        let z = self.current_z;
        self.calls.push(RecordedCall::DrawEllipse {
            center,
            radii,
            rotation,
            thickness: None,
            color,
            z,
        });
    }

    fn draw_ellipse_outline(
        &mut self,
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        thickness: f32,
        color: Color,
    ) {
        self.draws += 1;
        let m = self.local_map();
        let center = m.world_to_screen(center);
        let radii = radii * m.zoom;
        let thickness = m.length(thickness);
        let z = self.current_z;
        self.calls.push(RecordedCall::DrawEllipse {
            center,
            radii,
            rotation,
            thickness: Some(thickness),
            color,
            z,
        });
    }

    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let (a, b) = (m.world_to_screen(a), m.world_to_screen(b));
        let thickness = m.length(thickness);
        self.calls.push(RecordedCall::DrawLine {
            a,
            b,
            thickness,
            color,
            z: self.current_z,
        });
    }

    fn draw_triangles(&mut self, vertices: &[crate::ColorVertex]) {
        self.draws += 1;
        let m = self.local_map();
        let whole = vertices.len() / 3 * 3;
        let vertices = vertices[..whole]
            .iter()
            .map(|v| crate::ColorVertex::new(m.world_to_screen(v.pos), v.color))
            .collect();
        self.calls.push(RecordedCall::DrawTriangles {
            vertices,
            z: self.current_z,
        });
    }

    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let (a, b, c) = (
            m.world_to_screen(a),
            m.world_to_screen(b),
            m.world_to_screen(c),
        );
        self.calls.push(RecordedCall::DrawTriangle {
            a,
            b,
            c,
            color,
            z: self.current_z,
        });
    }

    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color) {
        self.draws += 1;
        let m = self.local_map();
        let dst = m.rect_to_screen(dst);
        self.calls.push(RecordedCall::DrawSprite {
            texture,
            dst,
            src,
            tint,
            z: self.current_z,
        });
    }

    fn draw_sprite_fx(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        fx: SpriteFx,
    ) {
        self.draws += 1;
        self.calls.push(RecordedCall::DrawSpriteFx {
            texture,
            dst: self.local_map().rect_to_screen(dst),
            src,
            tint,
            fx,
            z: self.current_z,
        });
    }

    fn set_blend(&mut self, blend: BlendMode) {
        self.blend = blend;
        self.calls.push(RecordedCall::SetBlend(blend));
    }

    fn blend(&self) -> BlendMode {
        self.blend
    }

    /// Only once [`grant`](MockRenderer::grant)ed `Pictures`.
    fn begin_picture(&mut self, picture: Picture, width: u32, height: u32, clear: Color) -> bool {
        if !self.supports(RenderFeature::Pictures) {
            return false;
        }
        assert!(!self.in_picture, "pictures do not nest");
        self.in_picture = true;
        self.calls.push(RecordedCall::BeginPicture {
            picture,
            width,
            height,
            clear,
        });
        true
    }

    fn end_picture(&mut self) {
        assert!(self.in_picture, "end_picture without begin_picture");
        self.in_picture = false;
        self.calls.push(RecordedCall::EndPicture);
    }

    fn draw_picture(&mut self, picture: Picture, dst: Rect) {
        self.draws += 1;
        self.calls.push(RecordedCall::DrawPicture { picture, dst });
    }

    /// Fails with [`refuse_shaders`](MockRenderer::refuse_shaders)'s
    /// message as a compiler log, told about the file's line.
    fn create_shader(&mut self, code: &ShaderCode) -> Result<ShaderId, ServerError> {
        if let Some(log) = &self.refuse_shaders {
            return Err(code.compile_error(ShaderTarget::Picture, log).into());
        }
        self.next_shader += 1;
        let id = ShaderId::new(self.next_shader);
        self.calls.push(RecordedCall::CreateShader {
            id,
            label: code.label.clone(),
        });
        Ok(id)
    }

    fn destroy_shader(&mut self, id: ShaderId) {
        self.calls.push(RecordedCall::DestroyShader(id));
    }

    fn draw_sprite_material(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        material: &Material,
    ) {
        self.calls.push(RecordedCall::DrawSpriteMaterial {
            texture,
            dst: self.local_map().rect_to_screen(dst),
            src,
            tint,
            shader: material.shader,
            values: material.values.to_vec(),
            time: material.time,
            z: self.current_z,
        });
    }

    fn begin_layer(&mut self, area: Rect) -> bool {
        self.layers += 1;
        self.calls.push(RecordedCall::BeginLayer { area });
        true
    }

    fn end_layer(&mut self, material: &Material) {
        assert!(self.layers > 0, "end_layer without begin_layer");
        self.layers -= 1;
        self.calls.push(RecordedCall::EndLayer {
            shader: material.shader,
            values: material.values.to_vec(),
            time: material.time,
            blend: self.blend,
        });
    }

    fn draw_screen_material(&mut self, area: Rect, material: &Material) {
        self.calls.push(RecordedCall::DrawScreenMaterial {
            area,
            shader: material.shader,
            values: material.values.to_vec(),
            time: material.time,
        });
    }

    fn draw_lights(&mut self, ambient: Color, lights: &[Light], shadows: &[Outlines]) {
        self.draws += 1;
        self.calls.push(RecordedCall::DrawLights {
            ambient,
            lights: lights.to_vec(),
            shadows: shadows.to_vec(),
        });
    }

    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
        self.draws += 1;
        let m = self.local_map();
        let pos = m.world_to_screen(pos);
        let size = m.length(size);
        self.calls.push(RecordedCall::DrawText {
            text: text.into(),
            pos,
            size,
            color,
            z: self.current_z,
        });
    }

    fn draw_text_with_font(
        &mut self,
        font: FontId,
        text: &str,
        pos: Vec2,
        size: f32,
        color: Color,
    ) {
        self.draws += 1;
        let m = self.local_map();
        let pos = m.world_to_screen(pos);
        let size = m.length(size);
        self.calls.push(RecordedCall::DrawTextWithFont {
            font,
            text: text.into(),
            pos,
            size,
            color,
            z: self.current_z,
        });
    }

    fn measure_text(&self, text: &str, size: f32) -> TextMetrics {
        let full = self.text_height_per_size * size;
        let (mut above, mut below) = (full, 0.0);
        if self.text_ink {
            if !text.contains(|c: char| c.is_uppercase() || "bdfhiklt0123456789".contains(c)) {
                above *= 0.7;
            }
            if text.contains(|c: char| "gjpqy".contains(c)) {
                below = full * 0.25;
            }
        }
        TextMetrics {
            width: text.chars().count() as f32 * self.text_width_per_size * size,
            height: above + below,
            offset_y: above,
        }
    }

    fn measure_text_with_font(&self, _font: FontId, text: &str, size: f32) -> TextMetrics {
        self.measure_text(text, size)
    }

    fn set_default_font(&mut self, font: Option<FontId>) {
        self.default_font = font;
        self.calls.push(RecordedCall::SetDefaultFont(font));
    }

    fn create_texture(&mut self, _image: &Image) -> Result<TextureId, ServerError> {
        self.next_texture += 1;
        let id = TextureId::new(self.next_texture);
        self.calls.push(RecordedCall::CreateTexture(id));
        Ok(id)
    }

    fn destroy_texture(&mut self, id: TextureId) {
        self.calls.push(RecordedCall::DestroyTexture(id));
    }

    fn set_texture_filter(&mut self, id: TextureId, filter: crate::TextureFilter) {
        self.calls.push(RecordedCall::SetTextureFilter(id, filter));
    }

    fn create_font(&mut self, _bytes: &[u8]) -> Result<FontId, ServerError> {
        self.next_font += 1;
        let id = FontId::new(self.next_font);
        self.calls.push(RecordedCall::CreateFont(id));
        Ok(id)
    }

    fn destroy_font(&mut self, id: FontId) {
        self.calls.push(RecordedCall::DestroyFont(id));
    }

    fn supports(&self, feature: RenderFeature) -> bool {
        self.capabilities.contains(&feature)
    }

    fn draw_count(&self) -> u64 {
        self.draws
    }

    fn pixel_density(&self) -> f32 {
        if self.pixel_density > 0.0 {
            self.pixel_density
        } else {
            1.0
        }
    }

    /// An opaque black picture of `area`'s size: there are no pixels.
    fn read_back(&mut self, area: Rect) -> Option<Image> {
        let (w, h) = (
            area.w.round().max(1.0) as u32,
            area.h.round().max(1.0) as u32,
        );
        let mut bytes = vec![0; (w * h * 4) as usize];
        for alpha in bytes.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        Image::from_rgba8(w, h, bytes)
    }
}

// ---------------------------------------------------------------------------
// MockAudio
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum RecordedAudioCall {
    Play {
        clip: AudioClipId,
        volume: f32,
        pitch: f32,
        sound: SoundId,
    },
    PlayLooped {
        clip: AudioClipId,
        volume: f32,
        sound: SoundId,
    },
    SetVolume {
        sound: SoundId,
        volume: f32,
    },
    Stop(SoundId),
    StopAll,
    SetMasterVolume(f32),
    Flush,
    LoadClip(AudioClipId),
    DestroyClip(AudioClipId),
}

#[derive(Debug, Clone)]
pub struct MockAudio {
    calls: Vec<RecordedAudioCall>,
    next_clip: u64,
    next_sound: u64,
    master_volume: f32,
    capabilities: HashSet<AudioFeature>,
    /// Clips `is_clip_ready` reports as still decoding.
    decoding: HashSet<AudioClipId>,
}

impl MockAudio {
    pub fn new() -> Self {
        Self {
            calls: Vec::new(),
            next_clip: 0,
            next_sound: 0,
            master_volume: 1.0,
            capabilities: HashSet::new(),
            decoding: HashSet::new(),
        }
    }

    pub fn calls(&self) -> &[RecordedAudioCall] {
        &self.calls
    }

    pub fn take_calls(&mut self) -> Vec<RecordedAudioCall> {
        std::mem::take(&mut self.calls)
    }

    pub fn grant(&mut self, feature: AudioFeature) {
        self.capabilities.insert(feature);
    }

    /// Make `is_clip_ready(clip)` report `ready`, as a backend decoding
    /// in the background would. Clips are ready by default.
    pub fn set_clip_ready(&mut self, clip: AudioClipId, ready: bool) {
        if ready {
            self.decoding.remove(&clip);
        } else {
            self.decoding.insert(clip);
        }
    }
}

impl Default for MockAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::AudioServer for MockAudio {
    fn play(&mut self, clip: AudioClipId, volume: f32, pitch: f32) -> SoundId {
        self.next_sound += 1;
        let sound = SoundId::new(self.next_sound);
        self.calls.push(RecordedAudioCall::Play {
            clip,
            volume,
            pitch,
            sound,
        });
        sound
    }

    fn play_looped(&mut self, clip: AudioClipId, volume: f32) -> SoundId {
        self.next_sound += 1;
        let sound = SoundId::new(self.next_sound);
        self.calls.push(RecordedAudioCall::PlayLooped {
            clip,
            volume,
            sound,
        });
        sound
    }

    fn is_clip_ready(&self, clip: AudioClipId) -> bool {
        !self.decoding.contains(&clip)
    }

    fn set_volume(&mut self, sound: SoundId, volume: f32) {
        self.calls.push(RecordedAudioCall::SetVolume {
            sound,
            volume: volume.clamp(0.0, 1.0),
        });
    }

    fn stop(&mut self, sound: SoundId) {
        self.calls.push(RecordedAudioCall::Stop(sound));
    }

    fn stop_all(&mut self) {
        self.calls.push(RecordedAudioCall::StopAll);
    }

    fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 1.0);
        self.calls
            .push(RecordedAudioCall::SetMasterVolume(self.master_volume));
    }

    fn master_volume(&self) -> f32 {
        self.master_volume
    }

    fn flush(&mut self) {
        self.calls.push(RecordedAudioCall::Flush);
    }

    fn load_clip(&mut self, _bytes: &[u8]) -> Result<AudioClipId, crate::ServerError> {
        self.next_clip += 1;
        let id = AudioClipId::new(self.next_clip);
        self.calls.push(RecordedAudioCall::LoadClip(id));
        Ok(id)
    }

    fn destroy_clip(&mut self, clip: AudioClipId) {
        self.calls.push(RecordedAudioCall::DestroyClip(clip));
    }

    fn supports(&self, feature: AudioFeature) -> bool {
        self.capabilities.contains(&feature)
    }
}
