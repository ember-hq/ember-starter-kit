//! The rendering trait. Every draw call in every game goes through this.
//!
//! ## Naming
//!
//! The method names follow one rule:
//! - `draw_*` — immediate; resets at `end_frame`.
//! - `set_*` — persistent state (camera, z, clear color, default font).
//! - `create_*` / `destroy_*` — resource lifecycle.
//! - `supports` — capability probe.
//!
//! ## Method set
//!
//! Beyond the basic shapes, text and textures, three methods came from
//! porting the games:
//! - `draw_triangle` — Pagoda's `CircleButton` tessellates manually to
//!   avoid the fill/border mismatch in macroquad's built-in circle draw.
//! - `draw_circle_outline` — shockwave rings, arc-style UI decorations.
//! - `draw_rect_rotated` — Pagoda's falling slice pieces (juice) rotate
//!   as they fall.

use crate::{
    BlendMode, Camera2d, Circle, FontId, Light, Material, Outlines, Picture, RenderFeature,
    ServerError, ShaderCode, ShaderId, SpriteFx, TextMetrics, TextureFilter, TextureId,
};
use ember_core::math::Rect;
use ember_core::{Color, Image};
use glam::{Affine2, Vec2};

/// What a line's height is measured on: tall letters, and one that goes
/// below the baseline.
const LINE_SAMPLE: &str = "Mdhlg";

pub trait RenderingServer {
    // --- Frame lifecycle ---

    /// Open a batching window for one frame. Called once per frame by
    /// `MainLoop` before any `draw_*` call.
    fn begin_frame(&mut self, viewport: Rect);

    /// Close the batching window and flush to the display.
    fn end_frame(&mut self);

    /// Background color for pixels not drawn over this frame.
    fn set_clear_color(&mut self, color: Color);

    /// The viewport passed to the current frame's `begin_frame`.
    fn viewport(&self) -> Rect;

    // --- Camera ---

    /// The camera for all subsequent draws until changed (ADR-040): a
    /// point at world `p` lands at `(p - offset) * zoom` on screen, and
    /// sizes, radii, thicknesses and font sizes scale by `zoom`
    /// (`Camera2d::world_to_screen`). Clip rects ignore it.
    fn set_camera(&mut self, camera: Camera2d);
    fn camera(&self) -> Camera2d;

    // --- Z ordering ---

    /// Z used by all subsequent draws until changed. `draw_*` calls
    /// preserve call order within the same z.
    fn set_z(&mut self, z: f32);
    fn current_z(&self) -> f32;

    // --- Clipping (ADR-031) ---

    /// Restrict drawing to `rect` until the matching
    /// [`pop_clip_rect`](Self::pop_clip_rect). `rect` is in **screen
    /// pixels** (top-left origin) and is not moved by the camera. Nested
    /// pushes intersect with the current clip; a push outside it clips
    /// everything. `begin_frame` clears the stack. Rules: [`crate::ClipStack`].
    fn push_clip_rect(&mut self, rect: Rect);

    /// Restore the clip that was active before the matching push.
    /// Popping an empty stack is ignored.
    fn pop_clip_rect(&mut self);

    /// The clip in effect, `None` when drawing is unclipped.
    fn clip_rect(&self) -> Option<Rect>;

    /// The screen pixels a draw can reach: the clip, kept inside the
    /// window by a backend that knows it. `None`: not known. What lies
    /// outside need not be drawn (`TileMap`, v0.4 Q1).
    fn visible_area(&self) -> Option<Rect> {
        self.clip_rect()
    }

    // --- Node transforms (ADR-064) ---

    /// Draw in the space `t` maps into the current one, until the
    /// matching [`pop_transform`](Self::pop_transform). Nested pushes
    /// compose (outer first); the camera applies after, clip rects
    /// ignore it. `begin_frame` clears the stack. Rules:
    /// [`crate::TransformStack`].
    fn push_transform(&mut self, t: Affine2);

    /// Restore the transform before the matching push. Popping an empty
    /// stack is ignored.
    fn pop_transform(&mut self);

    /// The transform in effect: local space to camera (world) space.
    fn transform(&self) -> Affine2;

    // --- Primitives ---

    fn draw_rect(&mut self, rect: Rect, color: Color);
    fn draw_rect_outline(&mut self, rect: Rect, thickness: f32, color: Color);
    fn draw_rect_rotated(&mut self, rect: Rect, rotation_radians: f32, color: Color);
    fn draw_circle(&mut self, center: Vec2, radius: f32, color: Color);
    fn draw_circle_outline(&mut self, center: Vec2, radius: f32, thickness: f32, color: Color);

    /// Many filled circles at once, in order, at the current z, as if
    /// each were a [`draw_circle`](Self::draw_circle) (v0.3 U5). A
    /// backend draws them as one batch: particles go through here. The
    /// default draws them one by one.
    fn draw_circles(&mut self, circles: &[Circle]) {
        for c in circles {
            self.draw_circle(c.center, c.radius, c.color);
        }
    }

    // --- Rounded rects (v0.4 D7.1) ---

    /// `rect` filled with corners rounded to `radius` (kept to half the
    /// shorter side). A radius of 0 or less is exactly
    /// [`draw_rect`](Self::draw_rect). Goes through the camera and the
    /// node transform like `draw_rect`; a translucent colour is laid
    /// down once everywhere. The default cuts it into
    /// [`draw_triangle`](Self::draw_triangle)s with hard edges; a backend
    /// smooths the corners ([`crate::rounded`]).
    fn draw_rect_rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        if crate::rounded::clamp_radius(rect, radius) <= 0.0 {
            self.draw_rect(rect, color);
            return;
        }
        rounded_by_triangles(self, rect, radius, None, color);
    }

    /// The edge of [`draw_rect_rounded`](Self::draw_rect_rounded)'s
    /// shape, inside `rect`, drawn as thick as this backend draws a
    /// [`draw_rect_outline`](Self::draw_rect_outline) of `thickness`. A
    /// radius of 0 or less is exactly `draw_rect_outline`.
    fn draw_rect_rounded_outline(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        if crate::rounded::clamp_radius(rect, radius) <= 0.0 {
            self.draw_rect_outline(rect, thickness, color);
            return;
        }
        rounded_by_triangles(self, rect, radius, Some(thickness), color);
    }

    /// [`draw_rect_rounded`](Self::draw_rect_rounded) with an edge that
    /// fades out over `softness` (half inside `rect`, half outside): a
    /// soft shadow or glow in one draw, with no blur pass. A softness of
    /// 0 or less is `draw_rect_rounded`. The default lays a few
    /// translucent rounded rects over each other, growing outward.
    fn draw_rect_soft(&mut self, rect: Rect, radius: f32, softness: f32, color: Color) {
        if softness.is_nan() || softness <= 0.0 {
            self.draw_rect_rounded(rect, radius, color);
            return;
        }
        // Layers from the outermost in; together they reach `color`'s
        // alpha in the middle.
        const LAYERS: usize = 4;
        let alpha = 1.0 - (1.0 - color.a).powf(1.0 / LAYERS as f32);
        let layer = Color::new(color.r, color.g, color.b, alpha);
        for i in 0..LAYERS {
            let by = softness * (0.5 - (i as f32 + 0.5) / LAYERS as f32);
            let r = Rect::new(
                rect.x - by,
                rect.y - by,
                rect.w + 2.0 * by,
                rect.h + 2.0 * by,
            );
            if r.w > 0.0 && r.h > 0.0 {
                self.draw_rect_rounded(r, (radius + by).max(0.0), layer);
            }
        }
    }

    // --- Shapes (ADR-042). Angles in radians, clockwise on screen. ---

    /// A filled regular polygon with `sides` corners on a circle of
    /// `radius`; `rotation` turns it about `center` (0 puts a corner on
    /// +x).
    fn draw_regular_polygon(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        color: Color,
    );
    fn draw_regular_polygon_outline(
        &mut self,
        center: Vec2,
        sides: u8,
        radius: f32,
        rotation: f32,
        thickness: f32,
        color: Color,
    );
    /// A stroked arc from angle `start` sweeping `sweep`, drawn with
    /// `segments` straight pieces per full turn.
    #[allow(clippy::too_many_arguments)]
    fn draw_arc(
        &mut self,
        center: Vec2,
        radius: f32,
        start: f32,
        sweep: f32,
        thickness: f32,
        segments: u8,
        color: Color,
    );
    /// A filled ellipse with semi-axes `radii`, turned by `rotation`.
    fn draw_ellipse(&mut self, center: Vec2, radii: Vec2, rotation: f32, color: Color);
    fn draw_ellipse_outline(
        &mut self,
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        thickness: f32,
        color: Color,
    );
    fn draw_line(&mut self, a: Vec2, b: Vec2, thickness: f32, color: Color);
    fn draw_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color);

    /// Filled triangles, every three of `vertices` one, each corner with
    /// its own colour blended across the triangle (v0.4 D7.6): a
    /// gradient, a glow that fades to clear, a shape cut into a fan.
    /// Through the camera and the node transform like `draw_triangle`; a
    /// trailing vertex or two that make no triangle are left out. The
    /// default fills each triangle with its corners' average colour; a
    /// backend blends them.
    fn draw_triangles(&mut self, vertices: &[crate::ColorVertex]) {
        for [a, b, c] in vertices.as_chunks::<3>().0 {
            let color = crate::average_color(&[a.color, b.color, c.color]);
            self.draw_triangle(a.pos, b.pos, c.pos, color);
        }
    }

    // --- Sprites ---

    /// Draw `texture` into `dst`. `src = None` means "the whole texture".
    /// `tint` multiplies every channel (use `Color::WHITE` for no tint).
    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color);

    /// [`draw_sprite`](Self::draw_sprite) with a flash or an outline
    /// (v0.4 L2). The default draws it plain.
    fn draw_sprite_fx(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        _fx: SpriteFx,
    ) {
        self.draw_sprite(texture, dst, src, tint);
    }

    // --- Blending, pictures, light (v0.4 L1 and L3, ADR-090) ---

    /// How all subsequent draws are laid over what is there, until
    /// changed. `begin_frame` sets it back to `Alpha`. The default
    /// ignores it.
    fn set_blend(&mut self, _blend: BlendMode) {}
    fn blend(&self) -> BlendMode {
        BlendMode::Alpha
    }

    /// Draw on `picture`, `width` × `height` pixels filled with `clear`,
    /// until [`end_picture`](Self::end_picture): screen pixels are then
    /// the picture's, and the clip and camera start over. Pictures do not
    /// nest. `false` (and nothing changes) without
    /// [`RenderFeature::Pictures`].
    fn begin_picture(
        &mut self,
        _picture: Picture,
        _width: u32,
        _height: u32,
        _clear: Color,
    ) -> bool {
        false
    }

    /// Back to the screen, with the clip and camera from before.
    fn end_picture(&mut self) {}

    /// Draw `picture` over `dst` (screen pixels), its pixels sharp at any
    /// size: they are first grown by a whole number, then brought to size.
    fn draw_picture(&mut self, _picture: Picture, _dst: Rect) {}

    /// Darken everything drawn so far to `ambient`, except where `lights`
    /// shine (world space, through the camera). What is drawn after stays
    /// as bright as it is. `shadows[i]`, when there is one, is what stops
    /// light `i` if its `shadows` is on (ADR-101), with soft edges when
    /// its `blur` is above 0 ([`Outlines::penumbrae`], ADR-105); a
    /// backend without [`RenderFeature::Shadows`] lets it through. The
    /// default does nothing.
    fn draw_lights(&mut self, _ambient: Color, _lights: &[Light], _shadows: &[Outlines]) {}

    // --- Shaders (v0.4 L2, ADR-097) ---

    /// Compile a custom shader. An error says what is wrong, at the
    /// file's line when the compiler names one; the game goes on. The
    /// default supports none.
    fn create_shader(&mut self, _code: &ShaderCode) -> Result<ShaderId, ServerError> {
        Err(ServerError::NotSupported)
    }

    /// Forget a shader. Draws already made with it still show.
    fn destroy_shader(&mut self, _id: ShaderId) {}

    /// [`draw_sprite`](Self::draw_sprite) through `material`: the shader
    /// sees the texture, the frame drawn is its box, and it may draw up
    /// to [`shader::MARGIN`](crate::shader::MARGIN) texture pixels
    /// outside it. The default draws it plain.
    fn draw_sprite_material(
        &mut self,
        texture: TextureId,
        dst: Rect,
        src: Option<Rect>,
        tint: Color,
        _material: &Material,
    ) {
        self.draw_sprite(texture, dst, src, tint);
    }

    /// Draw on a clear layer from now on, until
    /// [`end_layer`](Self::end_layer), which lays it on what was there
    /// through a shader. `area` (screen pixels) is the box the shader
    /// sees; it may draw `MARGIN` pixels outside. Layers nest, a few
    /// deep. `false` (and nothing changes) when the backend has none:
    /// then draw plainly.
    fn begin_layer(&mut self, _area: Rect) -> bool {
        false
    }

    /// Lay the layer on what is under it, through `material`, in the
    /// current blend.
    fn end_layer(&mut self, _material: &Material) {}

    /// Shade what is drawn under `area` (screen pixels) so far through
    /// `material`, which reads it as its picture: a screen effect. The
    /// default leaves it as it is.
    fn draw_screen_material(&mut self, _area: Rect, _material: &Material) {}

    // --- Text ---

    /// Draw text using the current default font.
    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color);

    /// Draw text using a specific font.
    fn draw_text_with_font(&mut self, font: FontId, text: &str, pos: Vec2, size: f32, color: Color);

    /// Measure text with the current default font.
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics;

    /// Measure text with a specific font.
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics;

    /// The width of `text`, with the height and baseline of a full line.
    ///
    /// [`measure_text`](Self::measure_text) gives the ink of the letters
    /// in `text`: "new game" is shorter than "help", so each starts its
    /// baseline elsewhere. Place lines of text with this one, and a lone
    /// symbol to centre with `measure_text`. All 0 for an empty text.
    fn measure_line(&self, font: Option<FontId>, text: &str, size: f32) -> TextMetrics {
        if text.is_empty() {
            return TextMetrics::default();
        }
        let measure = |text: &str| match font {
            Some(font) => self.measure_text_with_font(font, text, size),
            None => self.measure_text(text, size),
        };
        TextMetrics {
            width: measure(text).width,
            ..measure(LINE_SAMPLE)
        }
    }

    /// Use `font` for future `draw_text` / `measure_text` calls until
    /// changed. `None` reverts to the backend's built-in default.
    fn set_default_font(&mut self, font: Option<FontId>);

    // --- Textures and fonts ---

    fn create_texture(&mut self, image: &Image) -> Result<TextureId, ServerError>;
    fn destroy_texture(&mut self, id: TextureId);
    /// How `id` is sampled from now on (ADR-048). An unknown id is
    /// ignored.
    fn set_texture_filter(&mut self, id: TextureId, filter: TextureFilter);
    fn create_font(&mut self, bytes: &[u8]) -> Result<FontId, ServerError>;
    fn destroy_font(&mut self, id: FontId);

    // --- Capability probing ---

    fn supports(&self, feature: RenderFeature) -> bool;

    /// Draw requests made so far (every `draw_*` call, a picture and a
    /// set of lights each count one), counting up from the start: the
    /// profiler takes the difference over a frame (v0.4 D3). Not the
    /// GPU's draw calls, which the backend batches. `0` for a server
    /// that does not count.
    fn draw_count(&self) -> u64 {
        0
    }

    /// Screen pixels per window unit: 2 on a Retina (high-DPI) window,
    /// 1 on others and in an off-screen picture. Art drawn finer than
    /// the window's units picks its size with it (the editor's 1× or 2×
    /// icon sheet, v0.4 D7.2). `1.0` for a server that does not know.
    fn pixel_density(&self) -> f32 {
        1.0
    }

    /// What was drawn so far this frame inside `area` (window units),
    /// top row first, every pixel opaque, at the screen's own pixels (a
    /// Retina window gives twice the size). The editor's bridge reads
    /// the viewport with it (v0.4 D6). `None` for a server that cannot
    /// read back.
    fn read_back(&mut self, _area: Rect) -> Option<Image> {
        None
    }
}

/// The default rounded rect: hard-edged triangles, with as many pieces
/// per corner as the camera's zoom asks for.
fn rounded_by_triangles<R: RenderingServer + ?Sized>(
    r: &mut R,
    rect: Rect,
    radius: f32,
    stroke: Option<f32>,
    color: Color,
) {
    use crate::rounded::{RoundedMesh, corner_segments};
    let zoom = r.camera().zoom.abs();
    let segments = corner_segments(radius * zoom);
    let mesh = RoundedMesh::new(rect, radius, stroke, 0.0, segments);
    for ([a, b, c], _) in mesh.triangles() {
        r.draw_triangle(a, b, c, color);
    }
}
