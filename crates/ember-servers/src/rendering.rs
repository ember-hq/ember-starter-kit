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
    Camera2d, Circle, FontId, RenderFeature, ServerError, TextMetrics, TextureFilter, TextureId,
};
use ember_core::math::Rect;
use ember_core::{Color, Image};
use glam::{Affine2, Vec2};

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

    // --- Sprites ---

    /// Draw `texture` into `dst`. `src = None` means "the whole texture".
    /// `tint` multiplies every channel (use `Color::WHITE` for no tint).
    fn draw_sprite(&mut self, texture: TextureId, dst: Rect, src: Option<Rect>, tint: Color);

    // --- Text ---

    /// Draw text using the current default font.
    fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color);

    /// Draw text using a specific font.
    fn draw_text_with_font(&mut self, font: FontId, text: &str, pos: Vec2, size: f32, color: Color);

    /// Measure text with the current default font.
    fn measure_text(&self, text: &str, size: f32) -> TextMetrics;

    /// Measure text with a specific font.
    fn measure_text_with_font(&self, font: FontId, text: &str, size: f32) -> TextMetrics;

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
}
