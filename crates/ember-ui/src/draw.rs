//! `UiDrawContext`: a `DrawContext` plus the theme and focus state.

use crate::Theme;
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::DrawContext;
use ember_servers::RenderingServer;
use glam::Vec2;

/// Passed to [`crate::Control::draw_control`]. Clips pushed through it
/// are popped automatically when it is dropped, so an early return in a
/// control cannot leak a clip into the rest of the frame.
pub struct UiDrawContext<'a, 'b> {
    inner: &'a mut DrawContext<'b>,
    theme: &'a Theme,
    focused: bool,
    hovered: bool,
    focus_visible: bool,
    clips: usize,
}

impl<'a, 'b> UiDrawContext<'a, 'b> {
    pub fn new(
        inner: &'a mut DrawContext<'b>,
        theme: &'a Theme,
        focused: bool,
        hovered: bool,
    ) -> Self {
        Self {
            inner,
            theme,
            focused,
            hovered,
            focus_visible: false,
            clips: 0,
        }
    }

    /// The focus came from the keyboard ([`ControlBase::focus_visible`](crate::ControlBase::focus_visible)).
    pub fn with_focus_visible(mut self, visible: bool) -> Self {
        self.focus_visible = visible;
        self
    }

    /// Focused from the keyboard (Tab, the arrows, a gamepad).
    pub fn is_focus_visible(&self) -> bool {
        self.focused && self.focus_visible
    }

    /// A button-like control shows its focus ring: always when focused
    /// and `Theme::button_focus_ring` is on, else only when the focus
    /// came from the keyboard.
    pub fn shows_focus_ring(&self) -> bool {
        self.focused && (self.theme.button_focus_ring || self.focus_visible)
    }

    /// The theme's focus ring around `rect` (corners of `radius`):
    /// [`FOCUS_RING`] pixels of `Theme::focus_ring` just outside it. It
    /// is a fill [`FOCUS_RING`] larger all round, so draw it *before*
    /// the control's own fill, which covers its middle: the ring then
    /// never covers the control's border or text, and meets its edge
    /// with no gap.
    pub fn draw_focus_ring(&mut self, rect: Rect, radius: f32) {
        let g = FOCUS_RING;
        let ring = Rect::new(rect.x - g, rect.y - g, rect.w + 2.0 * g, rect.h + 2.0 * g);
        let r = if radius > 0.0 { radius + g } else { 0.0 };
        let color = self.theme.focus_ring;
        self.draw_background_rounded(ring, r, color);
    }

    pub fn render(&mut self) -> &mut dyn RenderingServer {
        self.inner.render()
    }

    pub fn theme(&self) -> &Theme {
        self.theme
    }

    /// True if the control being drawn has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// True if the mouse is over the control being drawn.
    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Clip further drawing to `rect` (screen pixels, ADR-031).
    pub fn push_clip(&mut self, rect: Rect) {
        self.inner.render().push_clip_rect(rect);
        self.clips += 1;
    }

    /// Undo the last [`push_clip`](Self::push_clip) of this context.
    /// Ignored when this context pushed nothing.
    pub fn pop_clip(&mut self) {
        if self.clips > 0 {
            self.inner.render().pop_clip_rect();
            self.clips -= 1;
        }
    }

    pub fn draw_background(&mut self, rect: Rect, color: Color) {
        self.inner.render().draw_rect(rect, color);
    }

    pub fn draw_border(&mut self, rect: Rect, thickness: f32, color: Color) {
        self.inner
            .render()
            .draw_rect_outline(rect, thickness, color);
    }

    /// [`draw_background`](Self::draw_background) with corners rounded
    /// to `radius`; square at 0.
    pub fn draw_background_rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        if radius > 0.0 {
            self.inner.render().draw_rect_rounded(rect, radius, color);
        } else {
            self.draw_background(rect, color);
        }
    }

    /// [`draw_border`](Self::draw_border) with corners rounded to
    /// `radius`; square at 0.
    pub fn draw_border_rounded(&mut self, rect: Rect, radius: f32, thickness: f32, color: Color) {
        if radius > 0.0 {
            self.inner
                .render()
                .draw_rect_rounded_outline(rect, radius, thickness, color);
        } else {
            self.draw_border(rect, thickness, color);
        }
    }

    /// A line through `points` (`thickness` wide), its joints and ends
    /// rounded: a mark drawn in strokes.
    pub fn draw_stroke(&mut self, points: &[Vec2], thickness: f32, color: Color) {
        let render = self.inner.render();
        for w in points.windows(2) {
            render.draw_line(w[0], w[1], thickness, color);
        }
        for &p in points {
            render.draw_circle(p, thickness / 2.0, color);
        }
    }

    /// A check mark `size` units wide centred on `centre`.
    pub fn draw_check(&mut self, centre: Vec2, size: f32, color: Color) {
        let p = |x: f32, y: f32| centre + Vec2::new(x, y) * size;
        let points = [p(-0.38, 0.02), p(-0.1, 0.3), p(0.4, -0.28)];
        self.draw_stroke(&points, (size * 0.16).max(1.25), color);
    }

    /// A chevron `size` units wide centred on `centre`, pointing down
    /// (`down`) or up: a dropdown's.
    pub fn draw_chevron(&mut self, centre: Vec2, size: f32, color: Color, down: bool) {
        let dir = if down { 1.0 } else { -1.0 };
        let p = |x: f32, y: f32| centre + Vec2::new(x, y * dir) * size;
        let points = [p(-0.4, -0.18), p(0.0, 0.22), p(0.4, -0.18)];
        self.draw_stroke(&points, (size * 0.15).max(1.25), color);
    }

    /// The theme's soft shadow under `rect` ([`draw_shadow`]).
    pub fn draw_shadow(&mut self, rect: Rect, radius: f32) {
        let color = self.theme.shadow;
        draw_shadow(self.inner.render(), rect, radius, color);
    }

    pub fn draw_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color) {
        self.inner.render().draw_text(text, pos, size, color);
    }

    /// [`draw_text`](Self::draw_text) in `font` (`None`: the default).
    pub fn draw_text_in(
        &mut self,
        font: Option<ember_servers::FontId>,
        text: &str,
        pos: Vec2,
        size: f32,
        color: Color,
    ) {
        match font {
            Some(font) => self
                .inner
                .render()
                .draw_text_with_font(font, text, pos, size, color),
            None => self.inner.render().draw_text(text, pos, size, color),
        }
    }
}

/// The focus ring's width, drawn just outside the control.
pub const FOCUS_RING: f32 = 2.0;

/// How far a shadow's wide layer falls below what casts it, in pixels.
pub const SHADOW_DROP: f32 = 6.0;
/// How far a shadow's wide layer spreads past its edge, in pixels.
pub const SHADOW_SPREAD: f32 = 18.0;
/// The wide layer's share of the shadow colour's alpha: a faint haze.
const SHADOW_AMBIENT: f32 = 0.55;
/// The contact layer, hugging the edge: its drop, spread and share.
const CONTACT_DROP: f32 = 1.0;
const CONTACT_SPREAD: f32 = 3.0;
const CONTACT_ALPHA: f32 = 0.45;

/// A soft shadow of `color` under `rect` (corners of `radius`), in two
/// draws: a faint wide layer that falls [`SHADOW_DROP`] pixels down and
/// fades out over [`SHADOW_SPREAD`] pixels, and a thin contact layer
/// along the edge. A single strong layer reads as a grey band. Draw it
/// before the box it is under. Nothing when `color` is clear.
pub fn draw_shadow(render: &mut dyn RenderingServer, rect: Rect, radius: f32, color: Color) {
    if color.a <= 0.0 || !(rect.w > 0.0 && rect.h > 0.0) {
        return;
    }
    let layers = [
        (SHADOW_DROP, SHADOW_SPREAD, SHADOW_AMBIENT),
        (CONTACT_DROP, CONTACT_SPREAD, CONTACT_ALPHA),
    ];
    for (drop, spread, share) in layers {
        // The fade runs half inside the rect given and half outside:
        // grown by half the spread, it starts at the box's edge.
        let grow = spread / 2.0;
        let r = Rect::new(
            rect.x - grow,
            rect.y - grow + drop,
            rect.w + 2.0 * grow,
            rect.h + 2.0 * grow,
        );
        let c = color.with_alpha(color.a * share);
        render.draw_rect_soft(r, radius.max(0.0) + grow, spread, c);
    }
}

impl Drop for UiDrawContext<'_, '_> {
    fn drop(&mut self) {
        while self.clips > 0 {
            self.pop_clip();
        }
    }
}
