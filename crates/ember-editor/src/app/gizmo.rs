//! Handles on the selection (v0.3 E3, ADR-073): move, rotate and scale
//! any `Node2D`, resize collision and drawn shapes, drag a `Path2D`'s
//! points and a `Camera2D`'s limits. A drag changes the document through
//! a gesture ([`Document::gesture_set`]) and lands as one undo step.
//!
//! ```text
//!   Move (W)            Rotate (E)           Scale (R)
//!      ▲ y                 ╭───╮                ■ y
//!      │                  │  ●  │               │
//!      ●──▶ x              ╰───╯                ●──■ x   (□ centre: both)
//! ```
//!
//! Shift snaps: positions and points to the grid, angles to 15°,
//! scales to tenths.

use super::EditorLayout;
use super::preview::{node_box, preview_camera};
use crate::Document;
use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_scene::{
    Camera2D, CollisionShape2D, CollisionShapeKind, DrawContext, NodeId, Path2D, Shape2D, ShapeKind,
};
use ember_servers::Camera2d;
use glam::{Affine2, Vec2};

/// What a drag on the selection does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Move,
    Rotate,
    Scale,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Move (W)",
            Self::Rotate => "Rotate (E)",
            Self::Scale => "Scale (R)",
        }
    }
}

/// A grabbable part of the gizmo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Handle {
    /// The selection itself: moves (or turns / scales, by mode).
    Body,
    AxisX,
    AxisY,
    Ring,
    ScaleX,
    ScaleY,
    ScaleBoth,
    /// A rect shape's corner: its `size`, about its centre.
    Size,
    /// A circle shape's edge: its `radius`.
    Radius,
    /// One of a `Path2D`'s points.
    Point(usize),
    LimitMin,
    LimitMax,
}

/// Screen pixels from the pivot to an axis handle.
pub const ARM: f32 = 48.0;
/// The ring's radius, in screen pixels.
pub const RING: f32 = 40.0;
/// How near (screen pixels) the pointer must be to grab a handle.
pub const GRAB: f32 = 7.0;
/// A press must move this far (screen pixels) before it drags.
pub const SLOP: f32 = 3.0;

const X_COLOUR: Color = Color::new(0.95, 0.35, 0.35, 1.0);
const Y_COLOUR: Color = Color::new(0.4, 0.85, 0.4, 1.0);
const RING_COLOUR: Color = Color::new(0.4, 0.7, 1.0, 1.0);
const SHAPE_COLOUR: Color = Color::new(1.0, 0.8, 0.2, 1.0);
const POINT_COLOUR: Color = Color::new(0.4, 0.8, 1.0, 1.0);
const MULTI_COLOUR: Color = Color::new(1.0, 0.8, 0.2, 0.55);

/// A node's origin in scene space.
pub fn pivot(doc: &Document, id: NodeId) -> Vec2 {
    doc.tree().global_transform(id).translation
}

/// The node's local x and y axes in scene space, unit length.
fn axes(doc: &Document, id: NodeId) -> (Vec2, Vec2) {
    let m = doc.tree().global_transform(id).matrix2;
    (
        m.x_axis.try_normalize().unwrap_or(Vec2::X),
        m.y_axis.try_normalize().unwrap_or(Vec2::Y),
    )
}

fn has(doc: &Document, id: NodeId, key: &str) -> bool {
    doc.tree()
        .get(id)
        .is_some_and(|n| n.property_list().contains(&key))
}

/// Every handle the primary selection shows in `mode`, at its window
/// point. Shape, path and camera handles come first: they sit on top.
pub fn handles(doc: &Document, id: NodeId, mode: Mode, camera: &Camera2d) -> Vec<(Handle, Vec2)> {
    let tree = doc.tree();
    let mut out = Vec::new();
    if !doc.is_live(id) || doc.is_locked(id) {
        return out;
    }
    let to_scene = tree.global_transform(id);
    let screen = |local: Vec2| camera.world_to_screen(to_scene.transform_point2(local));
    if let Some(s) = tree.get_as::<CollisionShape2D>(id) {
        match s.shape {
            CollisionShapeKind::Rect => out.push((Handle::Size, screen(s.size / 2.0))),
            CollisionShapeKind::Circle => {
                out.push((Handle::Radius, screen(Vec2::new(s.radius, 0.0))))
            }
        }
    }
    if let Some(s) = tree.get_as::<Shape2D>(id) {
        match s.shape {
            ShapeKind::Rect => out.push((Handle::Size, screen(s.size / 2.0))),
            ShapeKind::Circle | ShapeKind::Polygon => {
                out.push((Handle::Radius, screen(Vec2::new(s.radius, 0.0))))
            }
        }
    }
    if let Some(p) = tree.get_as::<Path2D>(id) {
        for (i, &point) in p.points.iter().enumerate() {
            out.push((Handle::Point(i), screen(point)));
        }
    }
    if let Some(c) = tree.get_as::<Camera2D>(id)
        && c.limits
    {
        out.push((Handle::LimitMin, camera.world_to_screen(c.limit_min)));
        out.push((Handle::LimitMax, camera.world_to_screen(c.limit_max)));
    }
    if !has(doc, id, "position") {
        return out;
    }
    let p = camera.world_to_screen(pivot(doc, id));
    let (x, y) = axes(doc, id);
    match mode {
        Mode::Move => {
            out.push((Handle::AxisX, p + x * ARM));
            out.push((Handle::AxisY, p + y * ARM));
        }
        Mode::Rotate => {}
        Mode::Scale => {
            out.push((Handle::ScaleX, p + x * ARM));
            out.push((Handle::ScaleY, p + y * ARM));
            out.push((Handle::ScaleBoth, p));
        }
    }
    out
}

/// The handle under the window point `at`, if any. The rotate ring is
/// grabbed anywhere along it.
pub fn hit(doc: &Document, id: NodeId, mode: Mode, camera: &Camera2d, at: Vec2) -> Option<Handle> {
    let near = handles(doc, id, mode, camera)
        .into_iter()
        .filter(|(_, p)| p.distance(at) <= GRAB)
        .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
        .map(|(h, _)| h);
    if near.is_some() {
        return near;
    }
    if mode == Mode::Rotate && has(doc, id, "rotation") && !doc.is_locked(id) {
        let p = camera.world_to_screen(pivot(doc, id));
        if (p.distance(at) - RING).abs() <= GRAB {
            return Some(Handle::Ring);
        }
    }
    None
}

/// What one node held when a drag began.
#[derive(Debug, Clone)]
pub struct Start {
    pub id: NodeId,
    /// Its origin in scene space.
    pub pivot: Vec2,
    pub position: Option<Vec2>,
    pub rotation: Option<f32>,
    pub scale: Option<Vec2>,
    /// The parent's scene transform, to put a scene point back in the
    /// node's `position` space.
    pub parent: Affine2,
}

/// A drag in progress: what was grabbed, where, and the nodes as they
/// were.
#[derive(Debug, Clone)]
pub struct Drag {
    pub handle: Handle,
    pub mode: Mode,
    /// The press, in window and scene space.
    pub from_screen: Vec2,
    pub from: Vec2,
    pub nodes: Vec<Start>,
    /// Past [`SLOP`]: the document is being changed.
    pub live: bool,
    /// A Shift-press on a selected node: if it never moves, the click
    /// takes that node out of the selection.
    pub unselect: Option<NodeId>,
}

impl Drag {
    pub fn new(
        doc: &Document,
        handle: Handle,
        mode: Mode,
        ids: &[NodeId],
        camera: &Camera2d,
        at: Vec2,
    ) -> Self {
        let tree = doc.tree();
        let nodes = ids
            .iter()
            .filter(|&&id| doc.is_live(id) && !doc.is_locked(id))
            .map(|&id| {
                let n = tree.get(id);
                let get = |k| n.and_then(|n| n.get_property(k));
                Start {
                    id,
                    pivot: pivot(doc, id),
                    position: get("position").and_then(|v| v.as_vec2()),
                    rotation: get("rotation").and_then(|v| v.as_f64()).map(|f| f as f32),
                    scale: get("scale").and_then(|v| v.as_vec2()),
                    parent: tree.parent_transform(id),
                }
            })
            .collect();
        Self {
            handle,
            mode,
            from_screen: at,
            from: camera.screen_to_world(at),
            nodes,
            live: false,
            unselect: None,
        }
    }

    /// Follow the pointer at window point `at`: set what the handle
    /// changes through the document's gesture.
    pub fn update(
        &mut self,
        doc: &mut Document,
        camera: &Camera2d,
        at: Vec2,
        snap: bool,
        grid: f32,
    ) {
        if !self.live && at.distance(self.from_screen) < SLOP {
            return;
        }
        self.live = true;
        let now = camera.screen_to_world(at);
        let delta = now - self.from;
        let Some(first) = self.nodes.first().cloned() else {
            return;
        };
        let snap_to = |v: Vec2| {
            if snap && grid > 0.0 {
                (v / grid).round() * grid
            } else {
                v
            }
        };
        let handle = match (self.handle, self.mode) {
            (Handle::Body, Mode::Rotate) => Handle::Ring,
            (Handle::Body, Mode::Scale) => Handle::ScaleBoth,
            (h, _) => h,
        };
        match handle {
            Handle::Body | Handle::AxisX | Handle::AxisY => {
                let (x, y) = axes(doc, first.id);
                let delta = match handle {
                    Handle::AxisX => x * delta.dot(x),
                    Handle::AxisY => y * delta.dot(y),
                    _ => delta,
                };
                // Snap the first node's new origin; the rest keep their
                // offsets from it.
                let target = snap_to(first.pivot + delta);
                let delta = target - first.pivot;
                for n in &self.nodes {
                    if n.position.is_none() {
                        continue;
                    }
                    let local = n.parent.inverse().transform_point2(n.pivot + delta);
                    let _ = doc.gesture_set(n.id, "position", &Variant::Vec2(local));
                }
            }
            Handle::Ring => {
                let a = (self.from - first.pivot).to_angle();
                let b = (now - first.pivot).to_angle();
                let mut turn = b - a;
                if snap {
                    let step = 15f32.to_radians();
                    turn = (turn / step).round() * step;
                }
                for n in &self.nodes {
                    if let Some(r) = n.rotation {
                        let _ =
                            doc.gesture_set(n.id, "rotation", &Variant::Float((r + turn).into()));
                    }
                }
            }
            Handle::ScaleX | Handle::ScaleY | Handle::ScaleBoth => {
                let (x, y) = axes(doc, first.id);
                let along = |axis: Vec2| {
                    let was = (self.from - first.pivot).dot(axis);
                    if was.abs() < 1e-3 {
                        1.0
                    } else {
                        (now - first.pivot).dot(axis) / was
                    }
                };
                let factor = match handle {
                    Handle::ScaleX => Vec2::new(along(x), 1.0),
                    Handle::ScaleY => Vec2::new(1.0, along(y)),
                    _ => {
                        let was = self
                            .from_screen
                            .distance(camera.world_to_screen(first.pivot));
                        let is = at.distance(camera.world_to_screen(first.pivot));
                        let f = if was < 1.0 {
                            1.0 + delta.x / 50.0
                        } else {
                            is / was
                        };
                        Vec2::splat(f)
                    }
                };
                for n in &self.nodes {
                    if let Some(s) = n.scale {
                        let mut v = s * factor;
                        if snap {
                            v = (v * 10.0).round() / 10.0;
                        }
                        let _ = doc.gesture_set(n.id, "scale", &Variant::Vec2(v));
                    }
                }
            }
            Handle::Size | Handle::Radius => {
                let local = doc
                    .tree()
                    .global_transform(first.id)
                    .inverse()
                    .transform_point2(now);
                if handle == Handle::Size {
                    let size = snap_to((local * 2.0).abs()).max(Vec2::ONE);
                    let _ = doc.gesture_set(first.id, "size", &Variant::Vec2(size));
                } else {
                    let mut r = local.length().max(1.0);
                    if snap && grid > 0.0 {
                        r = ((r / grid * 2.0).round() * grid / 2.0).max(1.0);
                    }
                    let _ = doc.gesture_set(first.id, "radius", &Variant::Float(r.into()));
                }
            }
            Handle::Point(i) => {
                let local = doc
                    .tree()
                    .global_transform(first.id)
                    .inverse()
                    .transform_point2(now);
                let Some(path) = doc.tree().get_as::<Path2D>(first.id) else {
                    return;
                };
                let mut points: Vec<Variant> =
                    path.points.iter().map(|&p| Variant::Vec2(p)).collect();
                if let Some(p) = points.get_mut(i) {
                    *p = Variant::Vec2(snap_to(local));
                }
                let _ = doc.gesture_set(first.id, "points", &Variant::Array(points));
            }
            Handle::LimitMin | Handle::LimitMax => {
                let key = if handle == Handle::LimitMin {
                    "limit_min"
                } else {
                    "limit_max"
                };
                let _ = doc.gesture_set(first.id, key, &Variant::Vec2(snap_to(now)));
            }
        }
    }
}

/// Draw the gizmo: the other selected nodes outlined, then the primary
/// one's handles.
pub fn draw(
    ctx: &mut DrawContext,
    doc: &Document,
    primary: Option<NodeId>,
    others: &[NodeId],
    mode: Mode,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) {
    let camera = preview_camera(viewport, layout);
    let r = ctx.render();
    r.push_clip_rect(layout.preview());
    let saved = r.camera();
    r.set_camera(camera);
    for &id in others {
        if let Some((to_scene, rect)) = node_box(doc, id) {
            let r = ctx.render();
            r.push_transform(to_scene);
            let rect = Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0);
            r.draw_rect_outline(rect, 1.5, MULTI_COLOUR);
            r.pop_transform();
        }
    }
    let r = ctx.render();
    r.set_camera(saved);
    if let Some(id) = primary {
        let path_points: Vec<Vec2> = doc.tree().get_as::<Path2D>(id).map_or_else(Vec::new, |p| {
            let t = doc.tree().global_transform(id);
            p.points
                .iter()
                .map(|&q| camera.world_to_screen(t.transform_point2(q)))
                .collect()
        });
        for pair in path_points.windows(2) {
            r.draw_line(pair[0], pair[1], 1.0, POINT_COLOUR);
        }
        let has_position = has(doc, id, "position") && !doc.is_locked(id);
        let p = camera.world_to_screen(pivot(doc, id));
        if has_position && mode == Mode::Rotate {
            r.draw_circle_outline(p, RING, 2.0, RING_COLOUR);
        }
        for (handle, at) in handles(doc, id, mode, &camera) {
            match handle {
                Handle::AxisX | Handle::AxisY => {
                    let c = if handle == Handle::AxisX {
                        X_COLOUR
                    } else {
                        Y_COLOUR
                    };
                    r.draw_line(p, at, 2.0, c);
                    let d = (at - p).normalize_or_zero();
                    let n = d.perp() * 5.0;
                    r.draw_triangle(at + d * 8.0, at + n, at - n, c);
                }
                Handle::ScaleX | Handle::ScaleY => {
                    let c = if handle == Handle::ScaleX {
                        X_COLOUR
                    } else {
                        Y_COLOUR
                    };
                    r.draw_line(p, at, 2.0, c);
                    r.draw_rect(Rect::new(at.x - 4.0, at.y - 4.0, 8.0, 8.0), c);
                }
                Handle::ScaleBoth => {
                    r.draw_rect_outline(
                        Rect::new(at.x - 5.0, at.y - 5.0, 10.0, 10.0),
                        2.0,
                        Color::WHITE,
                    );
                }
                Handle::Size | Handle::Radius => {
                    r.draw_rect(Rect::new(at.x - 4.0, at.y - 4.0, 8.0, 8.0), SHAPE_COLOUR);
                }
                Handle::Point(_) => r.draw_circle(at, 4.0, POINT_COLOUR),
                Handle::LimitMin | Handle::LimitMax => {
                    r.draw_rect_outline(
                        Rect::new(at.x - 5.0, at.y - 5.0, 10.0, 10.0),
                        2.0,
                        POINT_COLOUR,
                    );
                }
                Handle::Body | Handle::Ring => {}
            }
        }
        if has_position {
            r.draw_circle(p, 3.0, Color::WHITE);
        }
    }
    // The mode, in the preview's corner.
    let area = layout.preview();
    r.draw_text(
        mode.label(),
        Vec2::new(area.x + 8.0, area.y + area.h - 8.0),
        14.0,
        Color::new(1.0, 1.0, 1.0, 0.6),
    );
    ctx.render().pop_clip_rect();
}

/// Draw a `grid`-pixel grid over the preview (G toggles it).
pub fn draw_grid(ctx: &mut DrawContext, grid: f32, viewport: Option<Vec2>, layout: &EditorLayout) {
    let camera = preview_camera(viewport, layout);
    let area = layout.preview();
    let step = grid * camera.zoom;
    if step < 4.0 {
        return;
    }
    let r = ctx.render();
    r.push_clip_rect(area);
    let colour = Color::new(1.0, 1.0, 1.0, 0.07);
    let origin = camera.world_to_screen(Vec2::ZERO);
    let first = |o: f32, start: f32| o - ((o - start) / step).floor() * step;
    let mut x = first(origin.x, area.x);
    while x <= area.x + area.w {
        r.draw_line(
            Vec2::new(x, area.y),
            Vec2::new(x, area.y + area.h),
            1.0,
            colour,
        );
        x += step;
    }
    let mut y = first(origin.y, area.y);
    while y <= area.y + area.h {
        r.draw_line(
            Vec2::new(area.x, y),
            Vec2::new(area.x + area.w, y),
            1.0,
            colour,
        );
        y += step;
    }
    r.pop_clip_rect();
}
