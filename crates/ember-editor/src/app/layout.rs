//! Where the panels go for a window size, so the editor follows the
//! window when it is resized.
//!
//! ```text
//! ┌─────────────────────── menu bar ──────────────────────────────┐
//! ├─────────────────────── toolbar ───────────────────────────────┤
//! │ outline dock │ viewport tabs (Scene / Game)     │ inspector    │
//! │ (Scene / Add │ preview (the rest)               │ dock         │
//! │  tabs)       ├──────────────────────────────────┤              │
//! │              │ tile palette (while it shows)    │              │
//! ├─────────────────────── status bar ────────────────────────────┤
//! ```
//!
//! While the tile palette shows (a `TileMap` is selected), the preview
//! ends where the palette starts, so the palette never covers the scene.
//!
//! The docks keep their widths while the preview has at least
//! [`MIN_PREVIEW_W`]; in a narrower window both shrink by the same ratio.

use super::{INSPECTOR_W, OUTLINE_W, PALETTE_H, WINDOW_H, WINDOW_W};
use ember_core::math::Rect;
use glam::Vec2;

/// The preview's width before the docks start to shrink.
pub const MIN_PREVIEW_W: f32 = 240.0;
/// The menu bar strip.
pub const MENU_H: f32 = 26.0;
/// The toolbar row under the menu bar.
pub const TOOLBAR_H: f32 = 36.0;
/// Menu bar + toolbar.
pub const TOP_H: f32 = MENU_H + TOOLBAR_H;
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
    /// The scene rect the edit view frames (Tools › Frame Whole Scene):
    /// `None` shows the game's screen, as the game starts.
    pub view: Option<Rect>,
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
            view: None,
        }
    }

    /// The same layout framing `view` in the edit view (`None`: the
    /// game's screen).
    pub fn with_view(mut self, view: Option<Rect>) -> Self {
        self.view = view.filter(|r| r.w > 0.0 && r.h > 0.0);
        self
    }

    /// The same layout with the tile palette shown or hidden.
    pub fn with_palette(mut self, shown: bool) -> Self {
        self.palette = shown;
        self
    }

    /// How much the docks shrink: 1 when they fit.
    fn side_scale(&self) -> f32 {
        let room = (self.window.x - MIN_PREVIEW_W).max(0.0);
        (room / (OUTLINE_W + INSPECTOR_W)).min(1.0)
    }

    pub fn outline_w(&self) -> f32 {
        OUTLINE_W * self.side_scale()
    }

    pub fn inspector_w(&self) -> f32 {
        INSPECTOR_W * self.side_scale()
    }

    pub fn menu(&self) -> Rect {
        Rect::new(0.0, 0.0, self.window.x, MENU_H.min(self.window.y))
    }

    pub fn toolbar(&self) -> Rect {
        Rect::new(0.0, MENU_H, self.window.x, TOOLBAR_H)
    }

    pub fn status(&self) -> Rect {
        let y = (self.window.y - STATUS_H).max(TOP_H);
        Rect::new(0.0, y, self.window.x, STATUS_H)
    }

    /// Height between the toolbar and the status bar.
    pub fn body_h(&self) -> f32 {
        (self.window.y - TOP_H - STATUS_H).max(0.0)
    }

    /// The left dock (its tab strip included).
    pub fn outline(&self) -> Rect {
        Rect::new(0.0, TOP_H, self.outline_w(), self.body_h())
    }

    /// The right dock (its tab strip included).
    pub fn inspector(&self) -> Rect {
        let w = self.inspector_w();
        Rect::new(self.window.x - w, TOP_H, w, self.body_h())
    }

    /// The centre column: viewport tabs, then the preview.
    pub fn viewport(&self) -> Rect {
        let x = self.outline_w();
        let w = (self.window.x - x - self.inspector_w()).max(0.0);
        Rect::new(x, TOP_H, w, self.body_h())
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

    /// The tile palette's slot: the bottom of the centre column, under
    /// the tabs at most (whether or not the palette shows).
    pub fn palette_strip(&self) -> Rect {
        let v = self.viewport();
        let h = PALETTE_H.min((v.h - TAB_H).max(0.0));
        Rect::new(v.x, v.y + v.h - h, v.w, h)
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

    #[test]
    fn the_default_window_keeps_the_fixed_widths() {
        let l = EditorLayout::default();
        let body = 700.0 - TOP_H - STATUS_H;
        assert_eq!(l.menu(), Rect::new(0.0, 0.0, 1100.0, MENU_H));
        assert_eq!(l.toolbar(), Rect::new(0.0, MENU_H, 1100.0, TOOLBAR_H));
        assert_eq!(
            l.status(),
            Rect::new(0.0, 700.0 - STATUS_H, 1100.0, STATUS_H)
        );
        assert_eq!(l.outline(), Rect::new(0.0, TOP_H, 250.0, body));
        assert_eq!(l.inspector(), Rect::new(800.0, TOP_H, 300.0, body));
        assert_eq!(l.viewport(), Rect::new(250.0, TOP_H, 550.0, body));
        assert_eq!(l.viewport_tabs(), Rect::new(250.0, TOP_H, 550.0, TAB_H));
        assert_eq!(
            l.preview(),
            Rect::new(250.0, TOP_H + TAB_H, 550.0, body - TAB_H)
        );
    }

    #[test]
    fn a_bigger_window_grows_the_preview() {
        let l = EditorLayout::new(Vec2::new(1600.0, 1000.0));
        let body = 1000.0 - TOP_H - STATUS_H;
        assert_eq!(l.outline_w(), 250.0);
        assert_eq!(l.inspector(), Rect::new(1300.0, TOP_H, 300.0, body));
        assert_eq!(l.viewport(), Rect::new(250.0, TOP_H, 1050.0, body));
    }

    #[test]
    fn a_narrow_window_shrinks_the_side_panels_and_keeps_the_preview() {
        let l = EditorLayout::new(Vec2::new(680.0, 500.0));
        let p = l.preview();
        assert!((p.w - MIN_PREVIEW_W).abs() < 0.01, "{p:?}");
        assert!(l.outline_w() < 250.0 && l.inspector_w() < 300.0);
        assert!((l.outline_w() + p.w + l.inspector_w() - 680.0).abs() < 0.01);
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
        ] {
            assert!(r.w >= 0.0 && r.h >= 0.0, "{r:?}");
        }
        assert_eq!(l.dialog_at(420.0).x, 0.0);
    }
}
