//! Where the panels go for a window size and the docks' arrangement, so
//! the editor follows the window when it is resized.
//!
//! ```text
//! ┌── top bar: brand, menus, file actions · Play · scene, docks ──┐
//! │ left dock    ┃ viewport tabs (Scene / Game)     ┃ right dock   │
//! │ (or a rail)  ┃ preview (the rest)               ┃ (or a rail)  │
//! │              ┃ tile palette (while it shows)    ┃              │
//! │              ┣━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┫              │
//! │              ┃ bottom dock (or its strip)       ┃              │
//! ├─────────────────────── status bar ────────────────────────────┤
//! ```
//!
//! The docks take the sizes the user gave them ([`DockLayout`], v0.4
//! D7.3); a hidden side dock leaves a [`RAIL_W`] rail, a hidden bottom
//! dock a [`STRIP_H`] strip. The preview takes the rest, so a fitted
//! scene view refits.
//!
//! In a window too narrow for both side docks and [`MIN_PREVIEW_W`] of
//! preview, the docks shrink by one ratio down to their minimums, then
//! below them, so the preview keeps its minimum and nothing overlaps.
//! The bottom dock keeps its height while the preview has
//! [`MIN_PREVIEW_H`], then shrinks down to its minimum.

use super::docks::{
    self, BOTTOM_MIN, DockLayout, LEFT_MAX, LEFT_MIN, RAIL_W, RIGHT_MAX, RIGHT_MIN, STRIP_H,
};
use super::zoom::SceneView;
use super::{PALETTE_H, WINDOW_H, WINDOW_W};
use ember_core::math::Rect;
use glam::Vec2;

/// The preview's width before the docks start to shrink.
pub const MIN_PREVIEW_W: f32 = 240.0;
/// The preview's height before the bottom dock starts to shrink.
pub const MIN_PREVIEW_H: f32 = 160.0;
/// The one top bar: the flame, the menus, the file actions, Play in
/// the middle and the dock toggles (v0.4 D7.6; it was a menu bar of 26
/// and a toolbar of 36).
pub const TOP_H: f32 = 44.0;
/// A menu title's height in the top bar: a control's, so the bar's
/// padding is a step of the spacing scale.
pub const MENU_H: f32 = super::style::CONTROL_H;
/// The status bar at the bottom.
pub const STATUS_H: f32 = 24.0;
/// A tab strip (docks, viewport).
pub const TAB_H: f32 = 30.0;

/// The panel rects for one window size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorLayout {
    pub window: Vec2,
    /// The tile palette shows under the preview.
    pub palette: bool,
    /// How the edit view frames the scene (v0.4 D7.4): fitted to the
    /// game's screen, or a zoom and pan.
    pub view: SceneView,
    /// The docks' sizes, which are shown and their tabs (D7.3).
    pub docks: DockLayout,
}

impl Default for EditorLayout {
    /// The window the editor opens with.
    fn default() -> Self {
        Self::new(Vec2::new(WINDOW_W, WINDOW_H))
    }
}

impl EditorLayout {
    pub fn new(window: Vec2) -> Self {
        Self {
            window: window.max(Vec2::ZERO),
            palette: false,
            view: SceneView::fitted(),
            docks: DockLayout::default(),
        }
    }

    /// The same layout with the edit view framed by `view`.
    pub fn with_view(mut self, view: SceneView) -> Self {
        self.view = view;
        self
    }

    /// The same layout with the tile palette shown or hidden.
    pub fn with_palette(mut self, shown: bool) -> Self {
        self.palette = shown;
        self
    }

    /// The same layout with the docks arranged as `docks`.
    pub fn with_docks(mut self, docks: DockLayout) -> Self {
        self.docks = docks;
        self
    }

    /// What moves the panels (the window, the palette, the docks), not
    /// the scene view's zoom: two layouts with the same geometry place
    /// every panel alike.
    pub fn geometry(&self) -> Self {
        self.with_view(SceneView::fitted())
    }

    /// The left and right areas' widths (a dock or a rail), fitted to
    /// the window.
    fn side_widths(&self) -> (f32, f32) {
        let d = &self.docks;
        let rails = [!d.left_shown, !d.right_shown]
            .iter()
            .filter(|h| **h)
            .count() as f32
            * RAIL_W;
        let room = self.window.x - MIN_PREVIEW_W - rails;
        let (mut wants, mut mins) = (Vec::new(), Vec::new());
        if d.left_shown {
            wants.push(d.left_w);
            mins.push(LEFT_MIN);
        }
        if d.right_shown {
            wants.push(d.right_w);
            mins.push(RIGHT_MIN);
        }
        let fitted = docks::fit_widths(&wants, &mins, room);
        let mut it = fitted.into_iter();
        let left = if d.left_shown {
            it.next().unwrap_or(0.0)
        } else {
            RAIL_W
        };
        let right = if d.right_shown {
            it.next().unwrap_or(0.0)
        } else {
            RAIL_W
        };
        // Rails in a window narrower than both: never overlapping.
        let left = left.min(self.window.x);
        let right = right.min(self.window.x - left);
        (left, right)
    }

    /// The left dock's width (0 while hidden).
    pub fn outline_w(&self) -> f32 {
        if self.docks.left_shown {
            self.side_widths().0
        } else {
            0.0
        }
    }

    /// The right dock's width (0 while hidden).
    pub fn inspector_w(&self) -> f32 {
        if self.docks.right_shown {
            self.side_widths().1
        } else {
            0.0
        }
    }

    /// The top bar.
    pub fn top_bar(&self) -> Rect {
        Rect::new(0.0, 0.0, self.window.x, TOP_H.min(self.window.y))
    }

    pub fn status(&self) -> Rect {
        let y = (self.window.y - STATUS_H).max(TOP_H);
        Rect::new(0.0, y, self.window.x, STATUS_H)
    }

    /// Height between the toolbar and the status bar.
    pub fn body_h(&self) -> f32 {
        (self.window.y - TOP_H - STATUS_H).max(0.0)
    }

    /// The left dock (its tab strip included); empty while hidden.
    pub fn outline(&self) -> Rect {
        Rect::new(0.0, TOP_H, self.outline_w(), self.body_h())
    }

    /// The right dock (its tab strip included); empty while hidden.
    pub fn inspector(&self) -> Rect {
        let w = self.inspector_w();
        Rect::new(self.window.x - w, TOP_H, w, self.body_h())
    }

    /// The hidden left dock's rail of tab icons (empty while shown).
    pub fn left_rail(&self) -> Rect {
        let w = if self.docks.left_shown {
            0.0
        } else {
            self.side_widths().0
        };
        Rect::new(0.0, TOP_H, w, self.body_h())
    }

    /// The hidden right dock's rail (empty while shown).
    pub fn right_rail(&self) -> Rect {
        let w = if self.docks.right_shown {
            0.0
        } else {
            self.side_widths().1
        };
        Rect::new(self.window.x - w, TOP_H, w, self.body_h())
    }

    /// The centre column, between the side docks (or rails): viewport
    /// and bottom dock.
    pub fn centre(&self) -> Rect {
        let (left, right) = self.side_widths();
        docks::rect(left, TOP_H, self.window.x - left - right, self.body_h())
    }

    /// The bottom area's height: the dock, or its strip while hidden.
    fn bottom_area_h(&self) -> f32 {
        let body = self.body_h();
        if !self.docks.bottom_shown {
            return STRIP_H.min(body);
        }
        let palette = if self.palette { PALETTE_H } else { 0.0 };
        let room = body - TAB_H - palette - MIN_PREVIEW_H;
        self.docks
            .bottom_h
            .min(room.max(BOTTOM_MIN))
            .min(body)
            .max(0.0)
    }

    /// The bottom dock (its tab row included); empty while hidden.
    pub fn bottom_dock(&self) -> Rect {
        let c = self.centre();
        let h = if self.docks.bottom_shown {
            self.bottom_area_h()
        } else {
            0.0
        };
        Rect::new(c.x, c.y + c.h - h, c.w, h)
    }

    /// The hidden bottom dock's strip of tab names (empty while shown).
    pub fn bottom_strip(&self) -> Rect {
        let c = self.centre();
        let h = if self.docks.bottom_shown {
            0.0
        } else {
            self.bottom_area_h()
        };
        Rect::new(c.x, c.y + c.h - h, c.w, h)
    }

    /// The centre column above the bottom dock: viewport tabs, then the
    /// preview.
    pub fn viewport(&self) -> Rect {
        let c = self.centre();
        docks::rect(c.x, c.y, c.w, c.h - self.bottom_area_h())
    }

    /// The Scene / Game tab strip over the preview.
    pub fn viewport_tabs(&self) -> Rect {
        let v = self.viewport();
        Rect::new(v.x, v.y, v.w, TAB_H.min(v.h))
    }

    /// Where the scene is drawn: the centre column under its tabs, and
    /// above the tile palette while it shows.
    pub fn preview(&self) -> Rect {
        let v = self.viewport();
        let tabs = TAB_H.min(v.h);
        let palette = if self.palette {
            self.palette_strip().h
        } else {
            0.0
        };
        Rect::new(v.x, v.y + tabs, v.w, (v.h - tabs - palette).max(0.0))
    }

    /// The tile palette's slot: the bottom of the viewport, under the
    /// tabs at most (whether or not the palette shows).
    pub fn palette_strip(&self) -> Rect {
        let v = self.viewport();
        let h = PALETTE_H.min((v.h - TAB_H).max(0.0));
        Rect::new(v.x, v.y + v.h - h, v.w, h)
    }

    /// The grab areas of the splitters on the docks' inner edges
    /// (`SPLITTER_GRAB` wide, centred on the edge).
    pub fn left_splitter(&self) -> Rect {
        let g = ember_ui::widgets::SPLITTER_GRAB;
        let r = self.outline();
        Rect::new(r.x + r.w - g / 2.0, r.y, g, r.h)
    }

    pub fn right_splitter(&self) -> Rect {
        let g = ember_ui::widgets::SPLITTER_GRAB;
        let r = self.inspector();
        Rect::new(r.x - g / 2.0, r.y, g, r.h)
    }

    pub fn bottom_splitter(&self) -> Rect {
        let g = ember_ui::widgets::SPLITTER_GRAB;
        let r = self.bottom_dock();
        Rect::new(r.x, r.y - g / 2.0, r.w, g)
    }

    /// Each splitter's (min, max) in this window: a side dock may grow
    /// until the preview has its minimum width, the bottom dock until
    /// it has its minimum height.
    pub fn splitter_limits(&self) -> [(f32, f32); 3] {
        let (left, right) = self.side_widths();
        let room = |other: f32| (self.window.x - MIN_PREVIEW_W - other).max(0.0);
        let left_max = room(right).min(LEFT_MAX).max(LEFT_MIN.min(left));
        let right_max = room(left).min(RIGHT_MAX).max(RIGHT_MIN.min(right));
        let palette = if self.palette { PALETTE_H } else { 0.0 };
        let bottom_room = self.body_h() - TAB_H - palette - MIN_PREVIEW_H;
        let bottom_max = bottom_room.clamp(BOTTOM_MIN, docks::BOTTOM_MAX);
        [
            (LEFT_MIN.min(left_max), left_max),
            (RIGHT_MIN.min(right_max), right_max),
            (BOTTOM_MIN, bottom_max),
        ]
    }

    /// Top-left of a dialog `width` wide: centred, a third of the way
    /// down (never off the left edge).
    pub fn dialog_at(&self, width: f32) -> Vec2 {
        Vec2::new(
            ((self.window.x - width) / 2.0).max(0.0),
            self.window.y / 3.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::docks::{BOTTOM_H, DockSide};

    fn overlap(a: Rect, b: Rect) -> bool {
        a.w > 0.0
            && a.h > 0.0
            && b.w > 0.0
            && b.h > 0.0
            && a.x < b.x + b.w - 0.01
            && b.x < a.x + a.w - 0.01
            && a.y < b.y + b.h - 0.01
            && b.y < a.y + a.h - 0.01
    }

    /// Every area of `l`, none overlapping another, none negative.
    fn check_no_overlap(l: &EditorLayout) {
        let areas = [
            ("outline", l.outline()),
            ("left rail", l.left_rail()),
            ("inspector", l.inspector()),
            ("right rail", l.right_rail()),
            ("viewport", l.viewport()),
            ("bottom dock", l.bottom_dock()),
            ("bottom strip", l.bottom_strip()),
        ];
        for (i, (a, ra)) in areas.iter().enumerate() {
            assert!(ra.w >= 0.0 && ra.h >= 0.0, "{a}: {ra:?}");
            assert!(
                ra.x >= -0.01 && ra.x + ra.w <= l.window.x + 0.01,
                "{a}: {ra:?}"
            );
            for (b, rb) in &areas[i + 1..] {
                assert!(!overlap(*ra, *rb), "{a} {ra:?} overlaps {b} {rb:?}");
            }
        }
    }

    #[test]
    fn the_default_window_keeps_the_default_widths() {
        let l = EditorLayout::default();
        let body = 700.0 - TOP_H - STATUS_H;
        assert_eq!(l.top_bar(), Rect::new(0.0, 0.0, 1100.0, TOP_H));
        assert_eq!(
            l.status(),
            Rect::new(0.0, 700.0 - STATUS_H, 1100.0, STATUS_H)
        );
        assert_eq!(l.outline(), Rect::new(0.0, TOP_H, 250.0, body));
        assert_eq!(l.inspector(), Rect::new(800.0, TOP_H, 300.0, body));
        // The bottom dock starts folded to its strip.
        let view_h = body - STRIP_H;
        assert_eq!(l.viewport(), Rect::new(250.0, TOP_H, 550.0, view_h));
        assert_eq!(l.viewport_tabs(), Rect::new(250.0, TOP_H, 550.0, TAB_H));
        assert_eq!(
            l.preview(),
            Rect::new(250.0, TOP_H + TAB_H, 550.0, view_h - TAB_H)
        );
        assert_eq!(
            l.bottom_strip(),
            Rect::new(250.0, TOP_H + view_h, 550.0, STRIP_H)
        );
        assert_eq!(l.bottom_dock().h, 0.0);
        check_no_overlap(&l);
    }

    #[test]
    fn a_bigger_window_grows_the_preview() {
        let l = EditorLayout::new(Vec2::new(1600.0, 1000.0));
        let body = 1000.0 - TOP_H - STATUS_H;
        assert_eq!(l.outline_w(), 250.0);
        assert_eq!(l.inspector(), Rect::new(1300.0, TOP_H, 300.0, body));
        assert_eq!(l.viewport().w, 1050.0);
    }

    #[test]
    fn the_bottom_dock_takes_its_height_from_the_preview() {
        let mut d = DockLayout::default();
        d.toggle(DockSide::Bottom);
        let l = EditorLayout::default().with_docks(d);
        let (dock, view) = (l.bottom_dock(), l.viewport());
        assert_eq!(dock.h, BOTTOM_H);
        assert_eq!((dock.x, dock.w), (view.x, view.w));
        assert_eq!(view.y + view.h, dock.y, "they touch");
        assert_eq!(dock.y + dock.h, l.status().y);
        assert_eq!(l.bottom_strip().h, 0.0);
        assert_eq!(l.bottom_splitter().y + 3.0, dock.y);
        check_no_overlap(&l);
    }

    #[test]
    fn hidden_side_docks_leave_rails_and_the_preview_grows() {
        let mut d = DockLayout::default();
        d.toggle(DockSide::Left);
        d.toggle(DockSide::Right);
        let l = EditorLayout::default().with_docks(d);
        assert_eq!(l.outline().w, 0.0);
        assert_eq!(l.left_rail(), Rect::new(0.0, TOP_H, RAIL_W, l.body_h()));
        assert_eq!(l.right_rail().x, 1100.0 - RAIL_W);
        assert_eq!(l.preview().x, RAIL_W);
        assert_eq!(l.preview().w, 1100.0 - 2.0 * RAIL_W);
        check_no_overlap(&l);
    }

    #[test]
    fn dragged_sizes_move_the_edges() {
        let mut d = DockLayout::default();
        d.set_size(DockSide::Left, 400.0);
        d.set_size(DockSide::Right, 9000.0);
        let l = EditorLayout::new(Vec2::new(1600.0, 900.0)).with_docks(d);
        assert_eq!(l.outline_w(), 400.0);
        assert_eq!(l.inspector_w(), RIGHT_MAX);
        assert_eq!(l.left_splitter().x, 397.0);
        assert_eq!(l.preview().x, 400.0);
    }

    #[test]
    fn a_narrow_window_shrinks_the_docks_and_keeps_the_preview() {
        let l = EditorLayout::new(Vec2::new(680.0, 500.0));
        let p = l.preview();
        assert!((p.w - MIN_PREVIEW_W).abs() < 0.01, "{p:?}");
        assert!(l.outline_w() < 250.0 && l.inspector_w() < 300.0);
        assert!(l.outline_w() >= LEFT_MIN && l.inspector_w() >= RIGHT_MIN);
        assert!((l.outline_w() + p.w + l.inspector_w() - 680.0).abs() < 0.01);
        check_no_overlap(&l);
        // Narrower than both minimums: the preview still keeps its own.
        let l = EditorLayout::new(Vec2::new(500.0, 400.0));
        assert!((l.preview().w - MIN_PREVIEW_W).abs() < 0.01);
        assert!(l.outline_w() < LEFT_MIN);
        check_no_overlap(&l);
        for w in [0.0, 30.0, 60.0, 100.0, 300.0, 700.0, 900.0] {
            for shown in [true, false] {
                let d = DockLayout {
                    left_shown: shown,
                    bottom_shown: !shown,
                    ..DockLayout::default()
                };
                check_no_overlap(&EditorLayout::new(Vec2::new(w, 380.0)).with_docks(d));
            }
        }
    }

    #[test]
    fn a_short_window_shrinks_the_bottom_dock_down_to_its_minimum() {
        let mut d = DockLayout {
            bottom_shown: true,
            ..DockLayout::default()
        };
        d.set_size(DockSide::Bottom, 600.0);
        let l = EditorLayout::new(Vec2::new(1100.0, 600.0)).with_docks(d);
        assert!(
            (l.preview().h - MIN_PREVIEW_H).abs() < 0.01,
            "{:?}",
            l.preview()
        );
        let l = EditorLayout::new(Vec2::new(1100.0, 300.0)).with_docks(d);
        assert_eq!(l.bottom_dock().h, BOTTOM_MIN);
        check_no_overlap(&l);
    }

    #[test]
    fn splitter_limits_keep_the_preview_minimum() {
        let l = EditorLayout::default();
        let [(lmin, lmax), (rmin, rmax), (bmin, bmax)] = l.splitter_limits();
        assert_eq!((lmin, rmin, bmin), (LEFT_MIN, RIGHT_MIN, BOTTOM_MIN));
        assert_eq!(lmax, 1100.0 - MIN_PREVIEW_W - 300.0);
        assert_eq!(rmax, 1100.0 - MIN_PREVIEW_W - 250.0);
        assert_eq!(bmax, l.body_h() - TAB_H - MIN_PREVIEW_H);
    }

    #[test]
    fn the_palette_takes_its_height_from_the_preview() {
        let l = EditorLayout::default();
        let shown = l.with_palette(true);
        let (full, short, strip) = (l.preview(), shown.preview(), shown.palette_strip());
        assert_eq!(strip, l.palette_strip(), "the slot does not move");
        assert_eq!(strip.h, PALETTE_H);
        assert_eq!(short.h, full.h - PALETTE_H);
        assert_eq!((short.x, short.y, short.w), (full.x, full.y, full.w));
        assert_eq!(short.y + short.h, strip.y, "they touch, no overlap");
        assert_eq!(strip.y + strip.h, l.viewport().y + l.viewport().h);
    }

    #[test]
    fn a_tiny_window_gives_empty_rects_not_negative_ones() {
        let l = EditorLayout::new(Vec2::new(100.0, 20.0)).with_palette(true);
        for r in [
            l.outline(),
            l.preview(),
            l.inspector(),
            l.viewport_tabs(),
            l.palette_strip(),
            l.bottom_dock(),
            l.bottom_strip(),
        ] {
            assert!(r.w >= 0.0 && r.h >= 0.0, "{r:?}");
        }
        assert_eq!(l.dialog_at(420.0).x, 0.0);
    }
}
