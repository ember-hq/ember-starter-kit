//! `ScrollContainer`: a scrolling viewport, vertical, and sideways too
//! when asked ([`ScrollContainer::horizontal`]).

use crate::{ChildLayout, Control, ControlBase, KeyMods, UiDrawContext};
use ember_core::math::Rect;
use ember_input::MouseButton;
use glam::Vec2;

/// Width of the scrollbar, in pixels: what the pointer can grab.
/// Reserved on the right only while the content is taller than the
/// container (never with [`ScrollContainer::overlay_bar`]); the same
/// height at the bottom while it is wider ([`ScrollContainer::horizontal`]).
pub const SCROLLBAR_WIDTH: f32 = 10.0;
/// Pixels scrolled per wheel notch (a trackpad scrolls by what it
/// moved, point for point).
pub const SCROLL_STEP: f32 = ember_input::NOTCH_POINTS;
/// Smallest scrollbar thumb, in pixels.
const MIN_THUMB: f32 = 24.0;
/// The thumb's drawn width at rest, under the pointer and held.
const THUMB_REST: f32 = 4.0;
const THUMB_NEAR: f32 = 6.0;
const THUMB_HELD: f32 = 8.0;
/// Content this much wider than the view does not scroll (rounding).
const SLACK: f32 = 0.5;

/// Children are laid out at the container's width and their desired
/// height, from the top of the content, then shifted by the scroll
/// offset. Their drawing and the pointer are clipped to the container
/// (ADR-035). Usually holds a single `VBox`.
///
/// Vertical unless [`horizontal`](Self::horizontal): then a child wider
/// than the container keeps its desired width and the content scrolls
/// sideways too, by a trackpad's sideways swipe, Shift with the wheel,
/// or the bottom scrollbar. The wheel or a trackpad scrolls while the
/// pointer is over it; a scrollbar's thumb can be dragged, and a press
/// on its track brings the thumb there and drags it from its middle.
pub struct ScrollContainer {
    name: String,
    base: ControlBase,
    scroll: f32,
    scroll_x: f32,
    content_height: f32,
    content_width: f32,
    /// While the vertical thumb is held: where on it the pointer took it.
    grab: Option<f32>,
    /// The same for the horizontal thumb.
    grab_x: Option<f32>,
    /// The scrollbar floats over the content's right edge instead of
    /// taking room from it ([`overlay_bar`](Self::overlay_bar)).
    pub overlay: bool,
    /// The content scrolls sideways when wider ([`horizontal`](Self::horizontal)).
    pub horizontal: bool,
    /// A band of the content to bring into view at the next layout
    /// ([`reveal`](Self::reveal)): its top and height.
    reveal: Option<(f32, f32)>,
}

impl ScrollContainer {
    pub fn new() -> Self {
        Self {
            name: "ScrollContainer".into(),
            base: ControlBase::new(),
            scroll: 0.0,
            scroll_x: 0.0,
            content_height: 0.0,
            content_width: 0.0,
            grab: None,
            grab_x: None,
            overlay: false,
            horizontal: false,
            reveal: None,
        }
    }

    /// The scrollbar floats over the content's right edge: the content
    /// keeps its width whether it scrolls or not, so a padded column
    /// (a dialog's page) keeps the same margins either way. The content
    /// should leave the bar's width free at its right.
    pub fn overlay_bar(mut self) -> Self {
        self.overlay = true;
        self
    }

    /// Scroll sideways too: a child wider than the container (its
    /// desired or minimum width) keeps that width, and a bar at the
    /// bottom shows while it does. Narrower children still take the
    /// container's width.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    /// Scroll the least that shows the content from `top` to
    /// `top + height` (pixels from the content's top): a row picked from
    /// the keyboard. Done now, and again at the next layout, so it holds
    /// for content that is not laid out yet (a list that just opened).
    pub fn reveal(&mut self, top: f32, height: f32) {
        self.reveal = Some((top, height));
        self.apply_reveal();
    }

    fn apply_reveal(&mut self) {
        let Some((top, height)) = self.reveal else {
            return;
        };
        let view = self.viewport().h;
        let mut y = self.scroll;
        if top + height > y + view {
            y = top + height - view;
        }
        if top < y {
            y = top;
        }
        self.set_scroll(y);
    }

    /// A scrollbar's thumb is being dragged.
    pub fn dragging(&self) -> bool {
        self.grab.is_some() || self.grab_x.is_some()
    }

    /// Scroll so the thumb's top sits at `top` (screen y).
    fn thumb_to(&mut self, top: f32) {
        let Some(thumb) = self.thumb() else { return };
        let v = self.viewport();
        let travel = v.h - thumb.h;
        if travel > 0.0 {
            self.set_scroll((top - v.y) / travel * self.max_scroll());
        }
    }

    /// Scroll so the horizontal thumb's left sits at `left` (screen x).
    fn thumb_x_to(&mut self, left: f32) {
        let Some(thumb) = self.thumb_x() else { return };
        let v = self.viewport();
        let travel = v.w - thumb.w;
        if travel > 0.0 {
            self.set_scroll_x((left - v.x) / travel * self.max_scroll_x());
        }
    }

    /// Pixels scrolled from the top.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Scroll to `y` pixels from the top, clamped to the content.
    pub fn set_scroll(&mut self, y: f32) {
        self.scroll = y.clamp(0.0, self.max_scroll());
    }

    /// Pixels scrolled from the left (0 unless [`horizontal`](Self::horizontal)).
    pub fn scroll_x(&self) -> f32 {
        self.scroll_x
    }

    /// Scroll to `x` pixels from the left, clamped to the content.
    pub fn set_scroll_x(&mut self, x: f32) {
        self.scroll_x = x.clamp(0.0, self.max_scroll_x());
    }

    /// Height of the content at the last layout.
    pub fn content_height(&self) -> f32 {
        self.content_height
    }

    /// Width of the content at the last layout.
    pub fn content_width(&self) -> f32 {
        self.content_width
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.viewport().h).max(0.0)
    }

    pub fn max_scroll_x(&self) -> f32 {
        if !self.horizontal {
            return 0.0;
        }
        (self.content_width - self.viewport().w).max(0.0)
    }

    /// Which bars show: (vertical, horizontal). The content is taller
    /// (or wider) than the room the other bar leaves.
    fn bars(&self) -> (bool, bool) {
        let r = self.rect();
        let bar = if self.overlay { 0.0 } else { SCROLLBAR_WIDTH };
        let tall = self.content_height > r.h;
        let room_w = r.w - if tall { bar } else { 0.0 };
        let wide = self.horizontal && self.content_width > room_w + SLACK;
        let room_h = r.h - if wide { bar } else { 0.0 };
        let tall = self.content_height > room_h;
        (tall, wide)
    }

    /// The visible area, without the scrollbars.
    fn viewport(&self) -> Rect {
        let r = self.rect();
        let (tall, wide) = self.bars();
        let bar = |on: bool| {
            if on && !self.overlay {
                SCROLLBAR_WIDTH
            } else {
                0.0
            }
        };
        Rect::new(
            r.x,
            r.y,
            (r.w - bar(tall)).max(0.0),
            (r.h - bar(wide)).max(0.0),
        )
    }

    /// Scrollbar thumb, if the content overflows.
    pub fn thumb(&self) -> Option<Rect> {
        if !self.bars().0 {
            return None;
        }
        let r = self.rect();
        let track = self.viewport().h;
        let h = (track * track / self.content_height)
            .max(MIN_THUMB)
            .min(track);
        let t = if self.max_scroll() > 0.0 {
            self.scroll / self.max_scroll()
        } else {
            0.0
        };
        Some(Rect::new(
            r.x + r.w - SCROLLBAR_WIDTH,
            r.y + (track - h) * t,
            SCROLLBAR_WIDTH,
            h,
        ))
    }

    /// The horizontal bar's thumb, if the content is wider.
    pub fn thumb_x(&self) -> Option<Rect> {
        if !self.bars().1 {
            return None;
        }
        let r = self.rect();
        let track = self.viewport().w;
        let w = (track * track / self.content_width)
            .max(MIN_THUMB)
            .min(track);
        let t = if self.max_scroll_x() > 0.0 {
            self.scroll_x / self.max_scroll_x()
        } else {
            0.0
        };
        Some(Rect::new(
            r.x + (track - w) * t,
            r.y + r.h - SCROLLBAR_WIDTH,
            w,
            SCROLLBAR_WIDTH,
        ))
    }
}

impl Default for ScrollContainer {
    fn default() -> Self {
        Self::new()
    }
}

crate::widgets::ui_object!(ScrollContainer, "ScrollContainer");

/// A slim pill at rest that widens under the pointer and while held,
/// over a faint track while it can be grabbed: `thumb` on `track`,
/// standing (`vertical`) or lying.
fn draw_bar(
    ui: &mut UiDrawContext,
    thumb: Rect,
    track: Rect,
    vertical: bool,
    near: bool,
    held: bool,
) {
    let color = ui.theme().scrollbar;
    if near || held {
        let track = if vertical {
            Rect::new(thumb.x + 1.0, track.y + 1.0, thumb.w - 2.0, track.h - 2.0)
        } else {
            Rect::new(track.x + 1.0, thumb.y + 1.0, track.w - 2.0, thumb.h - 2.0)
        };
        let radius = track.w.min(track.h) * 0.5;
        ui.draw_background_rounded(track, radius, color.with_alpha(0.12));
    }
    let (w, alpha) = match (held, near) {
        (true, _) => (THUMB_HELD, 1.0),
        (false, true) => (THUMB_NEAR, 0.85),
        (false, false) => (THUMB_REST, 0.6),
    };
    let pill = if vertical {
        Rect::new(
            thumb.x + (thumb.w - w) * 0.5,
            thumb.y + 2.0,
            w,
            (thumb.h - 4.0).max(w),
        )
    } else {
        Rect::new(
            thumb.x + 2.0,
            thumb.y + (thumb.h - w) * 0.5,
            (thumb.w - 4.0).max(w),
            w,
        )
    };
    ui.draw_background_rounded(pill, w * 0.5, color.with_alpha(color.a * alpha));
}

impl Control for ScrollContainer {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    /// The viewport moved up (and left) by the scroll offsets.
    fn content_rect(&self) -> Rect {
        let v = self.viewport();
        Rect::new(v.x - self.scroll_x, v.y - self.scroll, v.w, v.h)
    }

    /// Wants only its `min_size`: a scroll area takes the room it is given
    /// instead of growing to its content.
    fn measure_children(&self, own: glam::Vec2, _children: &[Vec2]) -> Vec2 {
        own
    }

    fn arrange_children(&self, content: Rect, children: &[ChildLayout]) -> Option<Vec<Rect>> {
        Some(
            children
                .iter()
                .map(|c| {
                    let h = c.desired.y.max(c.min_size.y);
                    let w = if self.horizontal {
                        content.w.max(c.desired.x).max(c.min_size.x)
                    } else {
                        content.w
                    };
                    Rect::new(content.x + c.offset.x, content.y + c.offset.y, w, h)
                })
                .collect(),
        )
    }

    fn children_arranged(&mut self, rects: &[Rect]) {
        let inner = self.content_rect();
        self.content_height = rects
            .iter()
            .map(|r| r.y + r.h - inner.y)
            .fold(0.0, f32::max);
        self.content_width = rects
            .iter()
            .map(|r| r.x + r.w - inner.x)
            .fold(0.0, f32::max);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x());
        self.apply_reveal();
        self.reveal = None;
    }

    fn clip_children(&self) -> Option<Rect> {
        Some(self.viewport())
    }

    /// Wheel up (positive y, in points) scrolls towards the top.
    fn on_mouse_wheel(&mut self, delta: f32) {
        self.set_scroll(self.scroll - delta);
    }

    /// Sideways too when [`horizontal`](Self::horizontal): a swipe to
    /// the left (negative x) shows what is to the right, and Shift turns
    /// the wheel sideways.
    fn on_mouse_wheel_2d(&mut self, delta: Vec2, mods: KeyMods) {
        if !self.horizontal {
            return self.on_mouse_wheel(delta.y);
        }
        let (mut dx, mut dy) = (delta.x, delta.y);
        if mods.shift && dx == 0.0 {
            (dx, dy) = (dy, 0.0);
        }
        self.set_scroll_x(self.scroll_x - dx);
        self.set_scroll(self.scroll - dy);
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        let v = self.viewport();
        if let Some(thumb) = self.thumb()
            && pos.x >= thumb.x
            && pos.y < v.y + v.h
        {
            if (thumb.y..thumb.y + thumb.h).contains(&pos.y) {
                self.grab = Some(pos.y - thumb.y);
            } else {
                let grab = thumb.h * 0.5;
                self.grab = Some(grab);
                self.thumb_to(pos.y - grab);
            }
            return;
        }
        if let Some(thumb) = self.thumb_x()
            && pos.y >= thumb.y
            && pos.x < v.x + v.w
        {
            if (thumb.x..thumb.x + thumb.w).contains(&pos.x) {
                self.grab_x = Some(pos.x - thumb.x);
            } else {
                let grab = thumb.w * 0.5;
                self.grab_x = Some(grab);
                self.thumb_x_to(pos.x - grab);
            }
        }
    }

    fn on_mouse_drag(&mut self, pos: Vec2) {
        if let Some(grab) = self.grab {
            self.thumb_to(pos.y - grab);
        }
        if let Some(grab) = self.grab_x {
            self.thumb_x_to(pos.x - grab);
        }
    }

    fn on_mouse_up(&mut self, _button: MouseButton, _pos: Vec2) {
        self.grab = None;
        self.grab_x = None;
    }

    fn draw_control(&self, _ui: &mut UiDrawContext) {}

    /// The bars: slim pills at rest that widen under the pointer and
    /// while held, over a faint track while they can be grabbed.
    fn draw_overlay(&self, ui: &mut UiDrawContext) {
        let near = self.base.hovered;
        let v = self.viewport();
        if let Some(thumb) = self.thumb() {
            let track = Rect::new(thumb.x, v.y, thumb.w, v.h);
            draw_bar(ui, thumb, track, true, near, self.grab.is_some());
        }
        if let Some(thumb) = self.thumb_x() {
            let track = Rect::new(v.x, thumb.y, v.w, thumb.h);
            draw_bar(ui, thumb, track, false, near, self.grab_x.is_some());
        }
    }
}

crate::control_node!(ScrollContainer);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_scrolls_the_least_to_show_a_band() {
        let mut s = sc(100.0, 400.0);
        s.reveal(150.0, 28.0);
        assert_eq!(s.scroll(), 78.0, "down until its bottom shows");
        s.reveal(160.0, 28.0);
        assert_eq!(s.scroll(), 88.0);
        s.reveal(120.0, 28.0);
        assert_eq!(s.scroll(), 88.0, "already shown: it stays");
        s.reveal(20.0, 28.0);
        assert_eq!(s.scroll(), 20.0, "up until its top shows");
        // Asked before the content is laid out: done at the layout.
        let mut s = sc(100.0, 0.0);
        s.reveal(300.0, 28.0);
        assert_eq!(s.scroll(), 0.0);
        let top = s.content_rect().y;
        s.children_arranged(&[Rect::new(0.0, top, 100.0, 400.0)]);
        assert_eq!(s.scroll(), 228.0);
    }

    fn sc(h: f32, content: f32) -> ScrollContainer {
        let mut s = ScrollContainer::new();
        s.base.rect = Rect::new(0.0, 0.0, 100.0, h);
        s.content_height = content;
        s
    }

    #[test]
    fn scroll_is_clamped_to_the_content() {
        let mut s = sc(100.0, 250.0);
        s.set_scroll(1000.0);
        assert_eq!(s.scroll(), 150.0);
        s.set_scroll(-5.0);
        assert_eq!(s.scroll(), 0.0);
        assert_eq!(sc(100.0, 50.0).max_scroll(), 0.0);
    }

    #[test]
    fn the_wheel_scrolls_point_for_point_up_towards_the_top() {
        let mut s = sc(100.0, 400.0);
        s.on_mouse_wheel(-SCROLL_STEP);
        assert_eq!(s.scroll(), SCROLL_STEP);
        s.on_mouse_wheel(3.0);
        assert_eq!(s.scroll(), SCROLL_STEP - 3.0, "a trackpad's few points");
        s.on_mouse_wheel(100.0);
        assert_eq!(s.scroll(), 0.0);
    }

    #[test]
    fn thumb_only_when_overflowing_and_tracks_the_scroll() {
        assert_eq!(sc(100.0, 100.0).thumb(), None);
        let mut s = sc(100.0, 400.0);
        assert_eq!(s.thumb(), Some(Rect::new(90.0, 0.0, 10.0, 25.0)));
        s.set_scroll(300.0);
        assert_eq!(s.thumb(), Some(Rect::new(90.0, 75.0, 10.0, 25.0)));
    }

    #[test]
    fn an_overlay_bar_leaves_the_content_its_width() {
        let mut s = sc(100.0, 400.0);
        assert_eq!(s.content_rect().w, 100.0 - SCROLLBAR_WIDTH);
        s.overlay = true;
        assert_eq!(s.content_rect().w, 100.0, "the same as without a bar");
        assert_eq!(sc(100.0, 50.0).content_rect().w, 100.0);
        assert_eq!(s.thumb(), Some(Rect::new(90.0, 0.0, 10.0, 25.0)));
    }

    #[test]
    fn dragging_the_thumb_scrolls_with_it() {
        let mut s = sc(100.0, 400.0);
        // Taken 5 points into the thumb, moved down half its travel.
        s.on_mouse_down(MouseButton::Left, Vec2::new(95.0, 5.0));
        assert!(s.dragging());
        s.on_mouse_drag(Vec2::new(95.0, 5.0 + 37.5));
        assert_eq!(s.scroll(), 150.0);
        s.on_mouse_drag(Vec2::new(95.0, 500.0));
        assert_eq!(s.scroll(), 300.0, "held at the end");
        s.on_mouse_up(MouseButton::Left, Vec2::new(95.0, 500.0));
        assert!(!s.dragging());
        s.on_mouse_drag(Vec2::new(95.0, 0.0));
        assert_eq!(s.scroll(), 300.0, "let go");
    }

    /// A horizontal container `w` × `h` over content `cw` × `ch`.
    fn sc2(w: f32, h: f32, cw: f32, ch: f32) -> ScrollContainer {
        let mut s = ScrollContainer::new().horizontal();
        s.base.rect = Rect::new(0.0, 0.0, w, h);
        s.content_width = cw;
        s.content_height = ch;
        s
    }

    #[test]
    fn a_horizontal_container_lays_a_wide_child_out_at_its_width() {
        let child = |w: f32| ChildLayout {
            id: ember_scene::NodeId::default(),
            anchors: crate::Anchors::default(),
            offset: Vec2::ZERO,
            min_size: Vec2::ZERO,
            desired: Vec2::new(w, 50.0),
            expand: false,
        };
        let s = sc2(100.0, 100.0, 0.0, 0.0);
        let content = s.content_rect();
        let rects = s
            .arrange_children(content, &[child(300.0), child(40.0)])
            .unwrap();
        assert_eq!(rects[0].w, 300.0, "wider: its own width");
        assert_eq!(rects[1].w, 100.0, "narrower: the container's");
        let v = sc(100.0, 0.0);
        let rects = v.arrange_children(v.content_rect(), &[child(300.0)]);
        assert_eq!(rects.unwrap()[0].w, 100.0, "vertical only: never wider");
        let mut s = s;
        s.children_arranged(&[Rect::new(0.0, 0.0, 300.0, 50.0)]);
        assert_eq!(s.content_width(), 300.0);
        assert_eq!(s.max_scroll_x(), 200.0);
    }

    #[test]
    fn a_sideways_swipe_and_shift_with_the_wheel_scroll_sideways() {
        let mut s = sc2(100.0, 100.0, 400.0, 50.0);
        let none = KeyMods::default();
        s.on_mouse_wheel_2d(Vec2::new(-30.0, 0.0), none);
        assert_eq!(s.scroll_x(), 30.0, "a swipe to the left shows the right");
        s.on_mouse_wheel_2d(Vec2::new(10.0, 0.0), none);
        assert_eq!(s.scroll_x(), 20.0);
        let shift = KeyMods {
            shift: true,
            ..KeyMods::default()
        };
        s.on_mouse_wheel_2d(Vec2::new(0.0, -SCROLL_STEP), shift);
        assert_eq!(s.scroll_x(), 20.0 + SCROLL_STEP, "Shift turns the wheel");
        assert_eq!(s.scroll(), 0.0);
        s.on_mouse_wheel_2d(Vec2::new(-1000.0, 0.0), none);
        assert_eq!(s.scroll_x(), s.max_scroll_x(), "held at the end");
        // A vertical-only container takes the wheel's y alone.
        let mut v = sc(100.0, 400.0);
        v.on_mouse_wheel_2d(Vec2::new(-30.0, -10.0), shift);
        assert_eq!((v.scroll_x(), v.scroll()), (0.0, 10.0));
        // Both at once: a diagonal trackpad swipe.
        let mut b = sc2(100.0, 100.0, 400.0, 400.0);
        b.on_mouse_wheel_2d(Vec2::new(-5.0, -7.0), none);
        assert_eq!((b.scroll_x(), b.scroll()), (5.0, 7.0));
    }

    #[test]
    fn the_horizontal_bar_shows_when_wider_and_takes_its_height() {
        assert_eq!(sc2(100.0, 100.0, 100.0, 50.0).thumb_x(), None);
        let s = sc2(100.0, 100.0, 400.0, 50.0);
        assert_eq!(s.thumb(), None, "not taller");
        assert_eq!(
            s.thumb_x(),
            Some(Rect::new(0.0, 90.0, 25.0, SCROLLBAR_WIDTH))
        );
        assert_eq!(s.content_rect().h, 100.0 - SCROLLBAR_WIDTH);
        // Content as tall as the box is taller once the bar takes room.
        let s = sc2(100.0, 100.0, 300.0, 95.0);
        assert!(s.thumb().is_some());
        let v = s.thumb().unwrap();
        assert_eq!(v.x, 90.0);
        assert!(v.y + v.h <= 90.0, "the vertical track ends above the bar");
        assert_eq!(s.thumb_x().unwrap().w, 90.0 * 90.0 / 300.0);
    }

    #[test]
    fn dragging_the_horizontal_thumb_scrolls_sideways() {
        let mut s = sc2(100.0, 100.0, 400.0, 50.0);
        // Taken 5 points into the thumb, moved right half its travel.
        s.on_mouse_down(MouseButton::Left, Vec2::new(5.0, 95.0));
        assert!(s.dragging());
        s.on_mouse_drag(Vec2::new(5.0 + 37.5, 95.0));
        assert_eq!(s.scroll_x(), 150.0);
        s.on_mouse_drag(Vec2::new(500.0, 95.0));
        assert_eq!(s.scroll_x(), 300.0, "held at the end");
        s.on_mouse_up(MouseButton::Left, Vec2::new(500.0, 95.0));
        assert!(!s.dragging());
        // A press on the track brings the thumb, centred there.
        s.on_mouse_down(MouseButton::Left, Vec2::new(50.0, 95.0));
        assert_eq!(s.scroll_x(), 150.0);
        // A press on the content does not.
        s.on_mouse_up(MouseButton::Left, Vec2::new(50.0, 95.0));
        s.on_mouse_down(MouseButton::Left, Vec2::new(10.0, 40.0));
        assert!(!s.dragging());
        assert_eq!(s.content_rect().x, -150.0, "the content moved left");
    }

    #[test]
    fn a_press_on_the_track_brings_the_thumb_and_a_press_on_the_list_does_not() {
        let mut s = sc(100.0, 400.0);
        s.on_mouse_down(MouseButton::Left, Vec2::new(40.0, 80.0));
        assert!(!s.dragging());
        assert_eq!(s.scroll(), 0.0);
        // The thumb (25 high) centred on y 50: its top at 37.5, half way.
        s.on_mouse_down(MouseButton::Left, Vec2::new(95.0, 50.0));
        assert_eq!(s.scroll(), 150.0);
        assert!(s.dragging());
    }
}
