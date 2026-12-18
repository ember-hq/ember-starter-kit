//! The edit view's zoom and pan (v0.4 D7.4).
//!
//! The Scene tab shows the scene through a [`SceneView`]: a zoom and the
//! scene point at the centre of the view. It opens **fitted**: the
//! game's screen fills the view, with a small margin. Fit is a mode, not
//! a number: while it is on, the view fits again whenever the window or
//! a dock changes its size. Zooming or panning by hand leaves it.
//!
//! ```text
//!   Cmd/Ctrl+scroll   zoom about the pointer     Cmd/Ctrl+=  zoom in
//!   scroll            pan (Shift: sideways)      Cmd/Ctrl+−  zoom out
//!   Space+drag        pan                        Cmd/Ctrl+0  fit the screen
//!   middle drag       pan                        Shift+1     actual size
//!                                                F           frame selection
//! ```
//!
//! Every screen ↔ scene conversion of the edit view goes through
//! [`SceneView::camera`] (by way of
//! [`preview_camera`](super::preview_camera)), so picking, the gizmo,
//! the brush and placing follow the zoom. The Game tab does not use it:
//! the running game stays fitted ([`game_camera`](super::preview::game_camera)).
//!
//! The view is the session's: each scene keeps its own while the editor
//! is open (switching scenes and back finds it as it was), and nothing
//! of it is written to the game's files.

use super::EditorApp;
use super::preview::{node_box, scene_bounds};
use ember_core::math::Rect;
use ember_input::Input;
use ember_servers::Camera2d;
use glam::Vec2;

/// The smallest and largest zoom (5 % to 3200 %).
pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 32.0;
/// The zooms the buttons and keys step through.
pub const STEPS: [f32; 12] = [
    0.1, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0,
];
/// The zooms the zoom control's menu offers, after Fit.
pub const MENU_ZOOMS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];
/// Room left around what is fitted or framed, in window points.
pub const FIT_MARGIN: f32 = 20.0;
/// Framing a small selection zooms in no further than this.
pub const FRAME_MAX: f32 = 8.0;
/// Cmd+scroll: the zoom doubles every this many wheel points.
const POINTS_PER_DOUBLING: f32 = 120.0;

/// How the edit view frames the scene: fitted to the game's screen, or a
/// zoom and the scene point at the view's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneView {
    /// Fit mode: the game's screen fitted, for whatever size the view
    /// has. `zoom` and `centre` are not used while it is on.
    pub fit: bool,
    /// Window points per scene pixel.
    pub zoom: f32,
    /// The scene point shown at the view's centre.
    pub centre: Vec2,
}

impl Default for SceneView {
    /// Fitted, as the editor opens.
    fn default() -> Self {
        Self::fitted()
    }
}

impl SceneView {
    /// Fit mode.
    pub const fn fitted() -> Self {
        Self {
            fit: true,
            zoom: 1.0,
            centre: Vec2::ZERO,
        }
    }

    /// `zoom` (clamped) with `centre` at the view's centre.
    pub fn at(zoom: f32, centre: Vec2) -> Self {
        Self {
            fit: false,
            zoom: clamp_zoom(zoom),
            centre,
        }
    }

    /// The zoom and centre in `area` (the view's window rect), for a game
    /// whose screen is `screen` (`None`: it has no fixed size). Fitted
    /// without a screen, the scene's origin sits near the view's
    /// top-left at 100 %.
    pub fn resolve(&self, screen: Option<Vec2>, area: Rect) -> (f32, Vec2) {
        if !self.fit {
            return (self.zoom, self.centre);
        }
        match screen.filter(|s| s.x > 0.0 && s.y > 0.0) {
            Some(size) => (fit_zoom(size, area), size / 2.0),
            None => (
                1.0,
                Vec2::new(area.w, area.h) / 2.0 - Vec2::splat(FIT_MARGIN),
            ),
        }
    }

    /// The zoom in `area`.
    pub fn zoom(&self, screen: Option<Vec2>, area: Rect) -> f32 {
        self.resolve(screen, area).0
    }

    /// The camera from scene space to the window: the one conversion
    /// the edit view uses. The scene's origin lands on a whole window
    /// point, so pixel art stays sharp at whole zooms.
    pub fn camera(&self, screen: Option<Vec2>, area: Rect) -> Camera2d {
        let (zoom, centre) = self.resolve(screen, area);
        let middle = Vec2::new(area.x + area.w / 2.0, area.y + area.h / 2.0);
        let origin = (middle - centre * zoom).round();
        Camera2d::placing_origin_at(origin, zoom)
    }

    /// What is shown now, out of fit mode.
    pub fn pinned(&self, screen: Option<Vec2>, area: Rect) -> Self {
        let (zoom, centre) = self.resolve(screen, area);
        Self::at(zoom, centre)
    }

    /// Zoom to `zoom` (clamped) keeping the scene point under the window
    /// point `at` where it is.
    pub fn zoom_at(&self, screen: Option<Vec2>, area: Rect, at: Vec2, zoom: f32) -> Self {
        let zoom = clamp_zoom(zoom);
        // The scene point under `at` as drawn, kept: at = middle + (p - c) * z.
        let p = self.camera(screen, area).screen_to_world(at);
        Self::at(zoom, p - (at - middle(area)) / zoom)
    }

    /// Zoom by `factor` about the window point `at`.
    pub fn zoom_by(&self, screen: Option<Vec2>, area: Rect, at: Vec2, factor: f32) -> Self {
        let zoom = self.zoom(screen, area) * factor;
        self.zoom_at(screen, area, at, zoom)
    }

    /// The next step of [`STEPS`] in (`up`) or out, about the view's
    /// centre.
    pub fn step(&self, screen: Option<Vec2>, area: Rect, up: bool) -> Self {
        let zoom = next_step(self.zoom(screen, area), up);
        self.zoom_at(screen, area, middle(area), zoom)
    }

    /// Move the scene by `by` window points (the scene follows the
    /// pointer of a drag).
    pub fn pan(&self, screen: Option<Vec2>, area: Rect, by: Vec2) -> Self {
        let (zoom, centre) = self.resolve(screen, area);
        Self::at(zoom, centre - by / zoom)
    }

    /// The scene rect `rect` fitted into `area` with a margin, never
    /// zoomed past [`FRAME_MAX`].
    pub fn framing(rect: Rect, area: Rect) -> Self {
        let size = Vec2::new(rect.w.max(1.0), rect.h.max(1.0));
        let zoom = fit_zoom(size, area).min(FRAME_MAX);
        Self::at(
            zoom,
            Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
        )
    }
}

/// The centre of `area`.
fn middle(area: Rect) -> Vec2 {
    Vec2::new(area.x + area.w / 2.0, area.y + area.h / 2.0)
}

/// `zoom` within [`MIN_ZOOM`]..[`MAX_ZOOM`] (a bad value is 1).
pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

/// The zoom that fits `size` scene pixels into `area` with
/// [`FIT_MARGIN`] around it, clamped.
pub fn fit_zoom(size: Vec2, area: Rect) -> f32 {
    let room = (Vec2::new(area.w, area.h) - Vec2::splat(2.0 * FIT_MARGIN)).max(Vec2::ONE);
    clamp_zoom((room.x / size.x).min(room.y / size.y))
}

/// The step of [`STEPS`] after `zoom` going in (`up`) or out; past the
/// last step, the limit.
pub fn next_step(zoom: f32, up: bool) -> f32 {
    // A zoom a hair off a step counts as on it.
    let near = 1.001;
    if up {
        STEPS
            .iter()
            .copied()
            .find(|&s| s > zoom * near)
            .unwrap_or(MAX_ZOOM)
    } else {
        STEPS
            .iter()
            .rev()
            .copied()
            .find(|&s| s < zoom / near)
            .unwrap_or(MIN_ZOOM)
    }
}

/// `zoom` as the editor writes it: `150 %`, `12.5 %` below 20 %.
pub fn percent(zoom: f32) -> String {
    let p = zoom * 100.0;
    if p < 20.0 && (p - p.round()).abs() > 0.05 {
        format!("{p:.1} %")
    } else {
        format!("{} %", p.round())
    }
}

pub use ember_input::wheel_points;

/// The zoom factor for `points` of Cmd+scroll (up zooms in).
pub fn wheel_factor(points: f32) -> f32 {
    2f32.powf(points / POINTS_PER_DOUBLING)
}

/// A View menu or zoom control request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewCommand {
    ZoomIn,
    ZoomOut,
    /// Fit the game's screen (fit mode).
    Fit,
    /// 100 %.
    ActualSize,
    ZoomTo(f32),
    /// Fit the selection (the whole scene without one).
    FrameSelection,
    FrameScene,
}

/// What the edit view keeps for the session: a drag that pans, and each
/// scene's view.
#[derive(Debug, Clone, Default)]
pub struct ViewState {
    /// The pointer's last window point while a drag pans.
    pub pan: Option<Vec2>,
    /// The view of each scene opened before, by file.
    pub scenes: std::collections::HashMap<std::path::PathBuf, SceneView>,
}

/// The modifier keys the view reads, as `process` found them.
#[derive(Debug, Clone, Copy, Default)]
pub struct ViewKeys {
    /// Cmd or Ctrl.
    pub command: bool,
    pub shift: bool,
    /// A text field, the shell or a dialog has the keys.
    pub typing: bool,
}

impl EditorApp {
    /// The edit view's zoom.
    pub fn scene_zoom(&self) -> f32 {
        self.layout.view.zoom(self.viewport, self.layout.preview())
    }

    /// Set the edit view's framing.
    pub fn set_scene_view(&mut self, view: SceneView) {
        self.layout = self.layout.with_view(view);
    }

    /// Do a View menu or zoom control request.
    pub fn view_command(&mut self, command: ViewCommand) {
        let (screen, area) = (self.viewport, self.layout.preview());
        let view = self.layout.view;
        match command {
            ViewCommand::ZoomIn => self.set_scene_view(view.step(screen, area, true)),
            ViewCommand::ZoomOut => self.set_scene_view(view.step(screen, area, false)),
            ViewCommand::Fit => self.set_scene_view(SceneView::fitted()),
            ViewCommand::ActualSize | ViewCommand::ZoomTo(_) => {
                let zoom = match command {
                    ViewCommand::ZoomTo(z) => z,
                    _ => 1.0,
                };
                self.set_scene_view(view.zoom_at(screen, area, middle(area), zoom));
            }
            ViewCommand::FrameSelection => return self.frame_selection(),
            ViewCommand::FrameScene => return self.frame_scene(),
        }
        self.status = if self.layout.view.fit {
            format!(
                "Fitted: {} (Cmd+scroll zooms, Space+drag pans)",
                percent(self.scene_zoom())
            )
        } else {
            format!("Zoom {} ({} fits)", percent(self.scene_zoom()), fit_key())
        };
    }

    /// F: fit the selected nodes in the view; the whole scene when
    /// nothing is selected.
    pub fn frame_selection(&mut self) {
        let ids = self.selection();
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for id in &ids {
            let Some((to_scene, r)) = node_box(&self.doc, *id) else {
                continue;
            };
            for corner in [
                Vec2::new(r.x, r.y),
                Vec2::new(r.x + r.w, r.y),
                Vec2::new(r.x, r.y + r.h),
                Vec2::new(r.x + r.w, r.y + r.h),
            ] {
                let p = to_scene.transform_point2(corner);
                if p.is_finite() {
                    min = min.min(p);
                    max = max.max(p);
                }
            }
        }
        if min.x > max.x || min.y > max.y {
            return self.frame_scene();
        }
        let rect = Rect::new(min.x, min.y, max.x - min.x, max.y - min.y);
        self.set_scene_view(SceneView::framing(rect, self.layout.preview()));
        let what = if ids.len() == 1 {
            "the selection".to_string()
        } else {
            format!("{} nodes", ids.len())
        };
        self.status = format!(
            "Framed {what} at {} ({} fits the screen)",
            percent(self.scene_zoom()),
            fit_key()
        );
    }

    /// Fit every node and the game's screen in the view.
    pub fn frame_scene(&mut self) {
        let Some(rect) = scene_bounds(&self.doc, self.viewport) else {
            self.set_scene_view(SceneView::fitted());
            self.status = "Nothing to frame: the scene is empty".into();
            return;
        };
        self.set_scene_view(SceneView::framing(rect, self.layout.preview()));
        self.status = format!(
            "Whole scene framed: {} × {} at {} ({} fits the screen)",
            rect.w,
            rect.h,
            percent(self.scene_zoom()),
            fit_key()
        );
    }

    /// The edit view's own input, before the pointer reaches the tools:
    /// the zoom keys, the wheel, and a drag that pans (Space+drag or the
    /// middle button). `over` says the pointer is on the view, with no
    /// panel or menu over it. Returns `true` while the pointer pans (or
    /// Space is held to pan), so it neither selects nor moves nodes.
    pub fn view_input(&mut self, input: &Input, keys: ViewKeys, over: bool) -> bool {
        use ember_input::Key;
        let pressed = |k| input.is_key_pressed(k);
        if !keys.typing {
            let command = if keys.command && pressed(Key::Equal) {
                Some(ViewCommand::ZoomIn)
            } else if keys.command && pressed(Key::Minus) {
                Some(ViewCommand::ZoomOut)
            } else if keys.command && pressed(Key::Num0) {
                Some(ViewCommand::Fit)
            } else if keys.shift && !keys.command && pressed(Key::Num1) {
                Some(ViewCommand::ActualSize)
            } else if !keys.command && !keys.shift && pressed(Key::F) {
                Some(ViewCommand::FrameSelection)
            } else {
                None
            };
            if let Some(c) = command {
                self.view_command(c);
            }
        }
        let (screen, area) = (self.viewport, self.layout.preview());
        let at = input.mouse_pos;
        if over && input.wheel_moved() {
            let points = wheel_points(input.mouse_wheel);
            let view = self.layout.view;
            let view = if keys.command {
                view.zoom_by(screen, area, at, wheel_factor(points.y))
            } else if keys.shift && points.x == 0.0 {
                view.pan(screen, area, Vec2::new(points.y, 0.0))
            } else {
                view.pan(screen, area, points)
            };
            self.set_scene_view(view);
        }
        let space = !keys.typing && input.is_key_down(Key::Space);
        if let Some(last) = self.view_state.pan {
            if input.mouse_middle_down || (input.mouse_left_down && space) {
                let view = self.layout.view.pan(screen, area, at - last);
                self.set_scene_view(view);
                self.view_state.pan = Some(at);
                return true;
            }
            self.view_state.pan = None;
        }
        let grab = input.mouse_middle_pressed || (input.mouse_left_pressed && space);
        if over && grab && self.gizmo_drag.is_none() {
            self.view_state.pan = Some(at);
            return true;
        }
        space && over && self.gizmo_drag.is_none()
    }

    /// Where the zoom control sits: the edit view, which ends above the
    /// bottom dock (D7.3), so nothing covers it.
    pub fn scene_open_area(&self) -> Rect {
        self.layout.preview()
    }

    /// [`view_input`](Self::view_input) with the pointer's place found:
    /// on the preview, and no menu, dialog, strip or the zoom control
    /// over it.
    pub(crate) fn scene_view_input(
        &mut self,
        input: &Input,
        keys: ViewKeys,
        tree: &mut ember_scene::NodeTree,
        panels: super::Panels,
    ) -> bool {
        let at = input.mouse_pos;
        let over = self.layout.preview().contains(at) && !self.covered(tree, panels, at);
        self.view_input(input, keys, over)
    }

    /// Switching from the scene in `from` to the open one: keep the
    /// view `from` had, and show the open scene's as it was left (fitted
    /// the first time).
    pub fn swap_scene_view(&mut self, from: Option<std::path::PathBuf>) {
        if let Some(from) = from {
            self.view_state.scenes.insert(from, self.layout.view);
        }
        let view = self
            .doc
            .path()
            .and_then(|p| self.view_state.scenes.get(p).copied())
            .unwrap_or_default();
        self.view_state.pan = None;
        self.set_scene_view(view);
    }
}

/// The shortcut text for Shift+`key` ("⇧1" on macOS, "Shift+1"
/// elsewhere).
pub fn shift_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⇧{key}")
    } else {
        format!("Shift+{key}")
    }
}

/// The Fit key, as the platform writes it.
fn fit_key() -> String {
    super::style::command_key("0")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(250.0, 92.0, 550.0, 584.0);
    const SCREEN: Option<Vec2> = Some(Vec2::new(320.0, 180.0));

    fn close(a: Vec2, b: Vec2) -> bool {
        // The origin lands on a whole point: half a point off on each axis.
        (a - b).length() < 0.71
    }

    #[test]
    fn it_opens_fitted_to_the_game_screen_with_a_margin() {
        let v = SceneView::default();
        assert!(v.fit);
        let cam = v.camera(SCREEN, AREA);
        let tl = cam.world_to_screen(Vec2::ZERO);
        let br = cam.world_to_screen(Vec2::new(320.0, 180.0));
        // Width-bound: the margin left and right, centred up and down.
        assert!((tl.x - (AREA.x + FIT_MARGIN)).abs() < 0.6, "{tl}");
        assert!((br.x - (AREA.x + AREA.w - FIT_MARGIN)).abs() < 0.6, "{br}");
        let mid = (tl.y + br.y) / 2.0;
        assert!((mid - (AREA.y + AREA.h / 2.0)).abs() < 0.6);
        // A small game is enlarged to fit.
        assert!(v.zoom(SCREEN, AREA) > 1.5);
    }

    #[test]
    fn fit_mode_refits_on_resize_and_a_pinned_view_does_not() {
        let small = Rect::new(250.0, 92.0, 300.0, 300.0);
        let fitted = SceneView::fitted();
        assert!(fitted.zoom(SCREEN, small) < fitted.zoom(SCREEN, AREA));
        let pinned = fitted.pinned(SCREEN, AREA);
        assert!(!pinned.fit);
        assert_eq!(pinned.zoom(SCREEN, small), pinned.zoom(SCREEN, AREA));
        assert_eq!(pinned.resolve(SCREEN, small).1, Vec2::new(160.0, 90.0));
    }

    #[test]
    fn without_a_screen_the_origin_sits_near_the_top_left_at_100() {
        let cam = SceneView::fitted().camera(None, AREA);
        assert_eq!(cam.zoom, 1.0);
        assert_eq!(
            cam.world_to_screen(Vec2::ZERO),
            Vec2::new(AREA.x + FIT_MARGIN, AREA.y + FIT_MARGIN)
        );
    }

    #[test]
    fn zooming_about_a_point_keeps_the_scene_point_under_it() {
        let v = SceneView::fitted();
        for at in [
            Vec2::new(300.0, 120.0),
            Vec2::new(700.0, 600.0),
            middle(AREA),
        ] {
            let before = v.camera(SCREEN, AREA).screen_to_world(at);
            for zoom in [0.05, 0.33, 1.0, 4.0, 32.0] {
                let z = v.zoom_at(SCREEN, AREA, at, zoom);
                assert!(!z.fit);
                let cam = z.camera(SCREEN, AREA);
                assert!(close(cam.world_to_screen(before), at), "{at} at {zoom}");
            }
        }
    }

    #[test]
    fn steps_go_up_and_down_through_the_list_and_stop_at_the_limits() {
        assert_eq!(next_step(1.0, true), 1.5);
        assert_eq!(next_step(1.0, false), 0.75);
        assert_eq!(next_step(1.2, true), 1.5);
        assert_eq!(next_step(1.2, false), 1.0);
        assert_eq!(next_step(0.9995, true), 1.5, "a hair off a step is on it");
        assert_eq!(next_step(16.0, true), MAX_ZOOM);
        assert_eq!(next_step(0.1, false), MIN_ZOOM);
        let mut v = SceneView::at(1.0, Vec2::ZERO);
        let mut seen = Vec::new();
        for _ in 0..14 {
            v = v.step(SCREEN, AREA, true);
            seen.push(v.zoom);
        }
        assert_eq!(&seen[..5], &[1.5, 2.0, 3.0, 4.0, 6.0]);
        assert_eq!(*seen.last().unwrap(), MAX_ZOOM);
        // Stepping keeps the view's centre.
        assert_eq!(v.centre, Vec2::ZERO);
    }

    #[test]
    fn zoom_is_clamped() {
        assert_eq!(SceneView::at(100.0, Vec2::ZERO).zoom, MAX_ZOOM);
        assert_eq!(SceneView::at(0.001, Vec2::ZERO).zoom, MIN_ZOOM);
        assert_eq!(SceneView::at(f32::NAN, Vec2::ZERO).zoom, 1.0);
        let v = SceneView::at(30.0, Vec2::ZERO).zoom_by(SCREEN, AREA, middle(AREA), 4.0);
        assert_eq!(v.zoom, MAX_ZOOM);
        let v = SceneView::at(0.06, Vec2::ZERO).zoom_by(SCREEN, AREA, middle(AREA), 0.1);
        assert_eq!(v.zoom, MIN_ZOOM);
    }

    #[test]
    fn screen_and_scene_round_trip_at_any_zoom_and_pan() {
        for v in [
            SceneView::fitted(),
            SceneView::at(0.1, Vec2::new(-500.0, 30.0)),
            SceneView::at(3.0, Vec2::new(17.3, 900.0)),
            SceneView::at(16.0, Vec2::new(1.0, 1.0)),
        ] {
            let cam = v.camera(SCREEN, AREA);
            for p in [Vec2::new(260.0, 100.0), Vec2::new(799.0, 675.0)] {
                assert!((cam.world_to_screen(cam.screen_to_world(p)) - p).length() < 1e-3);
            }
        }
    }

    #[test]
    fn panning_moves_the_scene_with_the_drag() {
        let v = SceneView::at(2.0, Vec2::new(100.0, 100.0));
        let p = Vec2::new(40.0, 50.0);
        let before = v.camera(SCREEN, AREA).world_to_screen(p);
        let moved = v.pan(SCREEN, AREA, Vec2::new(30.0, -10.0));
        let after = moved.camera(SCREEN, AREA).world_to_screen(p);
        assert!(close(after - before, Vec2::new(30.0, -10.0)));
        assert_eq!(moved.zoom, 2.0);
        // Panning a fitted view leaves fit mode where it was.
        let f = SceneView::fitted().pan(SCREEN, AREA, Vec2::ZERO);
        assert!(!f.fit);
        assert_eq!(f.zoom, SceneView::fitted().zoom(SCREEN, AREA));
    }

    #[test]
    fn framing_fits_the_rect_and_caps_the_zoom() {
        let rect = Rect::new(1000.0, 300.0, 200.0, 100.0);
        let v = SceneView::framing(rect, AREA);
        let cam = v.camera(SCREEN, AREA);
        let tl = cam.world_to_screen(Vec2::new(rect.x, rect.y));
        let br = cam.world_to_screen(Vec2::new(rect.x + rect.w, rect.y + rect.h));
        assert!(tl.x >= AREA.x + FIT_MARGIN - 0.6 && br.x <= AREA.x + AREA.w - FIT_MARGIN + 0.6);
        assert!(tl.y >= AREA.y && br.y <= AREA.y + AREA.h);
        assert!(
            (br.x - tl.x - (AREA.w - 2.0 * FIT_MARGIN)).abs() < 1.0,
            "width-bound"
        );
        let tiny = SceneView::framing(Rect::new(0.0, 0.0, 4.0, 4.0), AREA);
        assert_eq!(tiny.zoom, FRAME_MAX);
        assert_eq!(tiny.centre, Vec2::new(2.0, 2.0));
    }

    #[test]
    fn percentages_read_simply() {
        assert_eq!(percent(1.0), "100 %");
        assert_eq!(percent(1.5), "150 %");
        assert_eq!(percent(0.125), "12.5 %");
        assert_eq!(percent(0.05), "5 %");
        assert_eq!(percent(0.3333), "33 %");
    }

    #[test]
    fn the_wheel_zooms_in_going_up() {
        assert!(wheel_factor(10.0) > 1.0);
        assert!(wheel_factor(-10.0) < 1.0);
        assert!((wheel_factor(POINTS_PER_DOUBLING) - 2.0).abs() < 1e-5);
        assert_eq!(wheel_factor(0.0), 1.0);
    }
}
