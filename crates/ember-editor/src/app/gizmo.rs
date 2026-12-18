//! Handles on the selection (v0.3 E3, ADR-073; v0.4 D7.5b): move,
//! rotate and scale any `Node2D`, resize collision and drawn shapes, drag
//! the points of a `Path2D` or an `Occluder2D` (ADR-105) and a
//! `Camera2D`'s limits. A drag changes the document through a gesture
//! ([`Document::gesture_set`]) and lands as one undo step, however many
//! nodes it moves.
//!
//! ```text
//!   Move (W)            Rotate (E)           Scale (R)
//!      ▲ y                 ╭───╮                ■ y
//!      │                  │  ●  │               │
//!      ●──▶ x              ╰───╯                ●──■ x   (□ centre: both)
//!       ■  both axes
//! ```
//!
//! **One gizmo for the selection.** One node: the gizmo sits on its
//! origin, turned with it, with its shape, point and limit handles. Two
//! or more: one gizmo at the centre of their combined box, along the
//! scene's axes; it moves them, turns them about that centre and scales
//! them from it, each in its own parent's space. A node without a
//! `position` is left as it is, and the readout says how many moved.
//!
//! **Feedback.** The handle under the pointer brightens and thickens
//! (the both-axes square lights both arrows), the pointer takes the
//! drag's shape, a node under the pointer shows its outline, and a small
//! label by the pointer reads out the drag in scene units ("+12, −4",
//! "35°", "×1.5, ×1.5", "32 × 18", "r 12", "Point 3: 40, 12").
//!
//! Shift snaps: one node's origin and points to the grid, a group's move
//! by whole grid steps, angles to 15°, scales to tenths.
//!
//! Every colour comes from the theme ([`style::palette`]): the axes are
//! `axis_x` / `axis_y`, the centre, ring and both-axes square the accent,
//! shape handles `gizmo_shape`, points and limits `gizmo_point`, the
//! rest of a multi-selection `gizmo_multi`.

use super::EditorLayout;
use super::preview::{node_box, outline_box, pick, preview_camera};
use super::style;
use crate::Document;
use ember_core::math::Rect;
use ember_core::{Color, CursorIcon, Variant};
use ember_scene::{
    Camera2D, CollisionShape2D, CollisionShapeKind, DrawContext, Light2D, NodeId, Occluder2D,
    Path2D, Shape2D, ShapeKind,
};
use ember_servers::{Camera2d, FontId, RenderingServer};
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
    /// The small square between the arrows: moves on both axes.
    MoveBoth,
    Ring,
    ScaleX,
    ScaleY,
    ScaleBoth,
    /// A rect shape's corner: its `size`, about its centre.
    Size,
    /// A circle shape's edge: its `radius`.
    Radius,
    /// One of the points of a `Path2D` or an `Occluder2D`.
    Point(usize),
    LimitMin,
    LimitMax,
}

impl Handle {
    /// The handles that act on the whole selection (the rest act on the
    /// primary node only).
    pub fn moves_selection(self) -> bool {
        matches!(
            self,
            Self::Body
                | Self::AxisX
                | Self::AxisY
                | Self::MoveBoth
                | Self::Ring
                | Self::ScaleX
                | Self::ScaleY
                | Self::ScaleBoth
        )
    }
}

/// What the pointer is over in the scene view while nothing is dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hover {
    /// A handle of the gizmo.
    Handle(Handle),
    /// A node (the one a click would pick).
    Node(NodeId),
}

/// Screen pixels from the pivot to an axis handle.
pub const ARM: f32 = 48.0;
/// The ring's radius, in screen pixels.
pub const RING: f32 = 40.0;
/// How near (screen pixels) the pointer must be to grab a handle.
pub const GRAB: f32 = 7.0;
/// A press must move this far (screen pixels) before it drags.
pub const SLOP: f32 = 3.0;
/// The both-axes square: its near corner this many screen pixels out
/// along each axis from the pivot, and its side.
pub const SQUARE_AT: f32 = 10.0;
pub const SQUARE: f32 = 12.0;
/// An arrow's shaft can be grabbed from this far out (inside it, the
/// pivot and the square are nearer).
const SHAFT_FROM: f32 = 14.0;

/// A node's origin in scene space: its `position`, in its parent's
/// space. The same as its transform's origin for a node with a
/// transform; a node that keeps `position` as a plain export (no
/// `#[transform]`, so its global transform is its parent's) has its
/// gizmo there too, not at the parent's origin.
pub fn pivot(doc: &Document, id: NodeId) -> Vec2 {
    let tree = doc.tree();
    let position = tree
        .get(id)
        .and_then(|n| n.get_property("position"))
        .and_then(|v| v.as_vec2());
    match position {
        Some(p) => tree.parent_transform(id).transform_point2(p),
        None => tree.global_transform(id).translation,
    }
}

/// The node's local x and y axes in scene space, unit length.
fn axes(doc: &Document, id: NodeId) -> (Vec2, Vec2) {
    let m = doc.tree().global_transform(id).matrix2;
    (
        m.x_axis.try_normalize().unwrap_or(Vec2::X),
        m.y_axis.try_normalize().unwrap_or(Vec2::Y),
    )
}

/// The points a node has handles for, in its own space, and whether
/// the last joins back to the first: a `Path2D`'s line, an
/// `Occluder2D`'s polygon (always closed).
pub fn points_of(doc: &Document, id: NodeId) -> Option<(&[Vec2], bool)> {
    let tree = doc.tree();
    if let Some(p) = tree.get_as::<Path2D>(id) {
        return Some((&p.points, p.closed));
    }
    tree.get_as::<Occluder2D>(id)
        .map(|o| (o.points.as_slice(), true))
}

fn has(doc: &Document, id: NodeId, key: &str) -> bool {
    doc.tree()
        .get(id)
        .is_some_and(|n| n.property_list().contains(&key))
}

/// The nodes of `ids` a move, turn or scale changes: live, not locked,
/// with a `position`, and without an ancestor in `ids` (that one carries
/// them along already).
pub fn movable(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let tree = doc.tree();
    let ok = |id: NodeId| doc.is_live(id) && !doc.is_locked(id) && has(doc, id, "position");
    let picked: Vec<NodeId> = ids.iter().copied().filter(|&id| ok(id)).collect();
    picked
        .iter()
        .copied()
        .filter(|&id| {
            !std::iter::successors(tree.parent(id), |&p| tree.parent(p))
                .any(|a| picked.contains(&a))
        })
        .collect()
}

/// The box around `ids` in scene space: each node's box (see
/// [`node_box`]), or its origin for one without.
pub fn bounds(doc: &Document, ids: &[NodeId]) -> Option<Rect> {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for &id in ids {
        let corners = match node_box(doc, id) {
            Some((to_scene, r)) => [
                Vec2::new(r.x, r.y),
                Vec2::new(r.x + r.w, r.y),
                Vec2::new(r.x, r.y + r.h),
                Vec2::new(r.x + r.w, r.y + r.h),
            ]
            .map(|c| to_scene.transform_point2(c)),
            None => [pivot(doc, id); 4],
        };
        for p in corners.into_iter().filter(|p| p.is_finite()) {
            min = min.min(p);
            max = max.max(p);
        }
    }
    (min.x <= max.x && min.y <= max.y).then(|| Rect::from_min_size(min, max - min))
}

/// Where the gizmo sits and how it is turned, in scene space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The pivot: one node's origin, or the centre of a group's box.
    pub pivot: Vec2,
    /// Unit axes: the node's own, or the scene's for a group.
    pub x: Vec2,
    pub y: Vec2,
    /// Two or more nodes share the gizmo.
    pub group: bool,
}

/// The gizmo's frame for the selection `ids` (primary first): `None`
/// when nothing in it can move.
pub fn frame(doc: &Document, ids: &[NodeId]) -> Option<Frame> {
    let live: Vec<NodeId> = ids.iter().copied().filter(|&id| doc.is_live(id)).collect();
    match live.as_slice() {
        [] => None,
        [id] => {
            if !has(doc, *id, "position") || doc.is_locked(*id) {
                return None;
            }
            let (x, y) = axes(doc, *id);
            Some(Frame {
                pivot: pivot(doc, *id),
                x,
                y,
                group: false,
            })
        }
        _ => {
            let nodes = movable(doc, &live);
            if nodes.is_empty() {
                return None;
            }
            let centre = bounds(doc, &nodes).map(|r| r.center())?;
            Some(Frame {
                pivot: centre,
                x: Vec2::X,
                y: Vec2::Y,
                group: true,
            })
        }
    }
}

/// Every handle the primary selection shows in `mode`, at its window
/// point. Shape, path and camera handles come first: they sit on top.
pub fn handles(doc: &Document, id: NodeId, mode: Mode, camera: &Camera2d) -> Vec<(Handle, Vec2)> {
    handles_for(doc, &[id], mode, camera)
}

/// [`handles`] for a whole selection (primary first): one node's shape
/// handles and gizmo, or a group's gizmo at its centre.
pub fn handles_for(
    doc: &Document,
    ids: &[NodeId],
    mode: Mode,
    camera: &Camera2d,
) -> Vec<(Handle, Vec2)> {
    let tree = doc.tree();
    let mut out = Vec::new();
    let live: Vec<NodeId> = ids.iter().copied().filter(|&id| doc.is_live(id)).collect();
    let Some(&id) = live.first() else {
        return out;
    };
    if live.len() == 1 {
        if doc.is_locked(id) {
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
        if let Some(l) = tree.get_as::<Light2D>(id) {
            out.push((Handle::Radius, screen(Vec2::new(l.radius, 0.0))));
        }
        if let Some((points, _)) = points_of(doc, id) {
            for (i, &point) in points.iter().enumerate() {
                out.push((Handle::Point(i), screen(point)));
            }
        }
        if let Some(c) = tree.get_as::<Camera2D>(id)
            && c.limits
        {
            out.push((Handle::LimitMin, camera.world_to_screen(c.limit_min)));
            out.push((Handle::LimitMax, camera.world_to_screen(c.limit_max)));
        }
    }
    let Some(f) = frame(doc, &live) else {
        return out;
    };
    let p = camera.world_to_screen(f.pivot);
    match mode {
        Mode::Move => {
            out.push((Handle::AxisX, p + f.x * ARM));
            out.push((Handle::AxisY, p + f.y * ARM));
            out.push((Handle::MoveBoth, square_centre(p, f)));
        }
        Mode::Rotate => {}
        Mode::Scale => {
            out.push((Handle::ScaleX, p + f.x * ARM));
            out.push((Handle::ScaleY, p + f.y * ARM));
            out.push((Handle::ScaleBoth, p));
        }
    }
    out
}

/// The both-axes square's centre on screen, for a pivot at window
/// point `p`.
fn square_centre(p: Vec2, f: Frame) -> Vec2 {
    p + (f.x + f.y) * (SQUARE_AT + SQUARE / 2.0)
}

/// The both-axes square's corners on screen.
fn square_corners(p: Vec2, f: Frame, grow: f32) -> [Vec2; 4] {
    let (a, b) = (SQUARE_AT - grow, SQUARE_AT + SQUARE + grow);
    [
        p + f.x * a + f.y * a,
        p + f.x * b + f.y * a,
        p + f.x * b + f.y * b,
        p + f.x * a + f.y * b,
    ]
}

fn distance_to_segment(at: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 {
        ((at - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    at.distance(a + ab * t)
}

/// The handle under the window point `at`, if any. The rotate ring is
/// grabbed anywhere along it.
pub fn hit(doc: &Document, id: NodeId, mode: Mode, camera: &Camera2d, at: Vec2) -> Option<Handle> {
    hit_for(doc, &[id], mode, camera, at)
}

/// [`hit`] for a whole selection (primary first). A shape or point
/// handle wins over the gizmo when both are as near; an arrow is
/// grabbed along its shaft too, the square anywhere inside it.
pub fn hit_for(
    doc: &Document,
    ids: &[NodeId],
    mode: Mode,
    camera: &Camera2d,
    at: Vec2,
) -> Option<Handle> {
    let f = frame(doc, ids);
    let p = f.map(|f| camera.world_to_screen(f.pivot));
    let mut best: Option<(f32, Handle)> = None;
    for (handle, q) in handles_for(doc, ids, mode, camera) {
        let d = match (handle, p, f) {
            (Handle::AxisX | Handle::AxisY | Handle::ScaleX | Handle::ScaleY, Some(p), _) => {
                let dir = (q - p).normalize_or_zero();
                // A little behind a handle at the same distance.
                distance_to_segment(at, p + dir * SHAFT_FROM, q + dir * 8.0) + 0.5
            }
            (Handle::MoveBoth, Some(p), Some(f)) => {
                let inside = point_in_quad(at, square_corners(p, f, 2.0));
                if inside {
                    (q.distance(at) * 0.5).min(GRAB)
                } else {
                    q.distance(at)
                }
            }
            _ => q.distance(at),
        };
        if d <= GRAB && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, handle));
        }
    }
    if let Some((_, h)) = best {
        return Some(h);
    }
    if mode == Mode::Rotate
        && let (Some(f), Some(p)) = (f, p)
        && (f.group || ids.first().is_some_and(|&id| has(doc, id, "rotation")))
        && (p.distance(at) - RING).abs() <= GRAB
    {
        return Some(Handle::Ring);
    }
    None
}

fn point_in_quad(at: Vec2, q: [Vec2; 4]) -> bool {
    let side = |a: Vec2, b: Vec2| (b - a).perp_dot(at - a);
    let s: Vec<f32> = (0..4).map(|i| side(q[i], q[(i + 1) % 4])).collect();
    s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0)
}

/// What the pointer is over at window point `at` in the edit view: a
/// handle of the selection `ids`, else the node a click would pick.
pub fn hover_at(
    doc: &Document,
    ids: &[NodeId],
    mode: Mode,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    at: Vec2,
) -> Option<Hover> {
    let camera = preview_camera(viewport, layout);
    if let Some(h) = hit_for(doc, ids, mode, &camera, at) {
        return Some(Hover::Handle(h));
    }
    pick(doc, viewport, layout, at).map(Hover::Node)
}

/// The pointer's shape over `hover` or while `drag` goes on.
pub fn cursor(
    doc: &Document,
    ids: &[NodeId],
    mode: Mode,
    camera: &Camera2d,
    hover: Option<Hover>,
    drag: Option<&Drag>,
) -> CursorIcon {
    let handle = match (drag, hover) {
        (Some(d), _) => d.handle,
        (None, Some(Hover::Handle(h))) => h,
        (None, Some(Hover::Node(id))) if ids.contains(&id) => Handle::Body,
        (None, Some(Hover::Node(_))) => return CursorIcon::Pointer,
        (None, None) => return CursorIcon::Default,
    };
    let mode = drag.map_or(mode, |d| d.mode);
    let along = |h: Handle| {
        let pivot = frame(doc, ids).map(|f| camera.world_to_screen(f.pivot));
        let at = handles_for(doc, ids, mode, camera)
            .into_iter()
            .find(|(k, _)| *k == h)
            .map(|(_, q)| q);
        match (pivot, at) {
            (Some(p), Some(q)) => resize_cursor(q - p),
            _ => CursorIcon::ResizeNwse,
        }
    };
    match handle {
        Handle::Body => match mode {
            Mode::Move => CursorIcon::Move,
            Mode::Rotate => CursorIcon::Pointer,
            Mode::Scale => CursorIcon::ResizeNwse,
        },
        Handle::AxisX | Handle::AxisY | Handle::MoveBoth => CursorIcon::Move,
        Handle::Point(_) | Handle::LimitMin | Handle::LimitMax => CursorIcon::Move,
        Handle::Ring => CursorIcon::Pointer,
        Handle::ScaleBoth => CursorIcon::ResizeNwse,
        Handle::ScaleX | Handle::ScaleY | Handle::Size | Handle::Radius => along(handle),
    }
}

/// The resize arrows nearest the screen direction `dir` (y down).
pub fn resize_cursor(dir: Vec2) -> CursorIcon {
    if dir.length_squared() < 1e-6 {
        return CursorIcon::ResizeNwse;
    }
    // The angle folded onto a half turn, in eighths of a turn.
    let a = dir.y.atan2(dir.x).rem_euclid(std::f32::consts::PI);
    match (a / std::f32::consts::FRAC_PI_4).round() as i32 % 4 {
        0 => CursorIcon::ResizeEw,
        1 => CursorIcon::ResizeNwse,
        2 => CursorIcon::ResizeNs,
        _ => CursorIcon::ResizeNesw,
    }
}

// --- Readout values ---------------------------------------------------

/// The readout's minus sign (U+2212): the monospace font has it, the
/// editor font does not (written escaped so the font check passes).
pub const MINUS: char = '\u{2212}';

/// A scene value as the readout shows it: a tenth at most, no `.0`, a
/// real minus sign.
pub fn num(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let text = if r.fract() == 0.0 {
        format!("{}", r.abs() as i64)
    } else {
        format!("{:.1}", r.abs())
    };
    if r < 0.0 {
        format!("{MINUS}{text}")
    } else {
        text
    }
}

/// A change: [`num`] with its sign, `+` too.
pub fn signed(v: f32) -> String {
    let text = num(v);
    if text.starts_with(MINUS) || text == "0" {
        text
    } else {
        format!("+{text}")
    }
}

/// A scale factor: `×` and up to two decimals.
pub fn factor(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    let text = format!("{r:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let text = text.replace('-', &MINUS.to_string());
    format!("×{text}")
}

fn pair(v: Vec2) -> String {
    format!("{}, {}", num(v.x), num(v.y))
}

/// What a drag reads out by the pointer: a main line, and a dimmer one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Readout {
    pub text: String,
    pub detail: Option<String>,
}

// --- Dragging ---------------------------------------------------------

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
    /// Its own axes in scene space, unit length.
    pub axes: (Vec2, Vec2),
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
    /// The gizmo's frame when the drag began: a group turns and scales
    /// about its centre.
    pub frame: Option<Frame>,
    /// How many live nodes the drag was asked to change.
    pub asked: usize,
    /// How many it changed so far.
    pub moved: usize,
    /// The pointer now, in window space.
    pub pointer: Vec2,
    /// What the drag has done, for the label by the pointer.
    pub readout: Option<Readout>,
    /// The turn so far (radians, unsnapped), followed step by step so a
    /// drag past half a turn keeps going.
    turned: f32,
    last_angle: Option<f32>,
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
        let live: Vec<NodeId> = ids.iter().copied().filter(|&id| doc.is_live(id)).collect();
        // A child goes along with a selected parent: moving it as well
        // would move it twice.
        let carried = |id: NodeId| {
            handle.moves_selection()
                && std::iter::successors(tree.parent(id), |&p| tree.parent(p))
                    .any(|a| live.contains(&a))
        };
        let nodes = live
            .iter()
            .copied()
            .filter(|&id| !doc.is_locked(id) && !carried(id))
            .map(|id| {
                let n = tree.get(id);
                let get = |k| n.and_then(|n| n.get_property(k));
                Start {
                    id,
                    pivot: pivot(doc, id),
                    position: get("position").and_then(|v| v.as_vec2()),
                    rotation: get("rotation").and_then(|v| v.as_f64()).map(|f| f as f32),
                    scale: get("scale").and_then(|v| v.as_vec2()),
                    parent: tree.parent_transform(id),
                    axes: axes(doc, id),
                }
            })
            .collect();
        let frame = if handle.moves_selection() {
            frame(doc, &live)
        } else {
            live.first().and_then(|&id| frame(doc, &[id]))
        };
        Self {
            handle,
            mode,
            from_screen: at,
            from: camera.screen_to_world(at),
            nodes,
            live: false,
            unselect: None,
            frame,
            asked: live.len(),
            moved: 0,
            pointer: at,
            readout: None,
            turned: 0.0,
            last_angle: None,
        }
    }

    /// Two or more nodes share the gizmo.
    pub fn group(&self) -> bool {
        self.frame.is_some_and(|f| f.group)
    }

    /// The handle with `Body` read by the mode.
    fn acting(&self) -> Handle {
        match (self.handle, self.mode) {
            (Handle::Body, Mode::Rotate) => Handle::Ring,
            (Handle::Body, Mode::Scale) => Handle::ScaleBoth,
            (h, _) => h,
        }
    }

    /// "3 nodes", or "2 of 3 nodes" when some had nothing to change.
    fn count(&self) -> String {
        if self.moved == self.asked {
            format!("{} nodes", self.moved)
        } else {
            format!("{} of {} nodes", self.moved, self.asked)
        }
    }

    /// What the drag did, for the status bar once it lands.
    pub fn done_text(&self) -> String {
        let what = match self.handle {
            Handle::Size | Handle::Radius => "Resized",
            Handle::Point(_) => "Moved the point",
            Handle::LimitMin | Handle::LimitMax => "Moved the limit",
            _ => match self.mode {
                Mode::Move => "Moved",
                Mode::Rotate => "Turned",
                Mode::Scale => "Scaled",
            },
        };
        if self.group() {
            format!("{what} {}", self.count())
        } else {
            what.to_string()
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
        self.pointer = at;
        if !self.live && at.distance(self.from_screen) < SLOP {
            return;
        }
        self.live = true;
        let now = camera.screen_to_world(at);
        let delta = now - self.from;
        let Some(first) = self.nodes.first().cloned() else {
            return;
        };
        let group = self.group();
        let frame = self.frame.unwrap_or(Frame {
            pivot: first.pivot,
            x: first.axes.0,
            y: first.axes.1,
            group: false,
        });
        let (x, y) = (frame.x, frame.y);
        let snap_to = |v: Vec2| {
            if snap && grid > 0.0 {
                (v / grid).round() * grid
            } else {
                v
            }
        };
        let handle = self.acting();
        let mut moved = 0;
        let readout = match handle {
            Handle::Body | Handle::AxisX | Handle::AxisY | Handle::MoveBoth => {
                let d = match handle {
                    Handle::AxisX => x * delta.dot(x),
                    Handle::AxisY => y * delta.dot(y),
                    _ => delta,
                };
                // One node: its new origin on the grid. A group: moved by
                // whole grid steps, keeping its own layout.
                let d = if group {
                    snap_to(d)
                } else {
                    snap_to(first.pivot + d) - first.pivot
                };
                let mut position = None;
                for n in &self.nodes {
                    if n.position.is_none() {
                        continue;
                    }
                    let local = n.parent.inverse().transform_point2(n.pivot + d);
                    if doc
                        .gesture_set(n.id, "position", &Variant::Vec2(local))
                        .is_ok()
                    {
                        moved += 1;
                        position.get_or_insert(local);
                    }
                }
                Readout {
                    text: format!("{}, {}", signed(d.x), signed(d.y)),
                    detail: position.map(pair),
                }
            }
            Handle::Ring => {
                let c = frame.pivot;
                let b = (now - c).to_angle();
                let a = self
                    .last_angle
                    .unwrap_or_else(|| (self.from - c).to_angle());
                let step = (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                self.turned += step;
                self.last_angle = Some(b);
                let mut turn = self.turned;
                if snap {
                    let step = 15f32.to_radians();
                    turn = (turn / step).round() * step;
                }
                let (sin, cos) = turn.sin_cos();
                let rotate = |v: Vec2| Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
                for n in &self.nodes {
                    let mut changed = false;
                    if group && n.position.is_some() {
                        let p = c + rotate(n.pivot - c);
                        let local = n.parent.inverse().transform_point2(p);
                        changed |= doc
                            .gesture_set(n.id, "position", &Variant::Vec2(local))
                            .is_ok();
                    }
                    if let Some(r) = n.rotation {
                        // A mirrored parent turns its children the other way.
                        let sign = n.parent.matrix2.determinant().signum();
                        let v = Variant::Float((r + turn * sign).into());
                        changed |= doc.gesture_set(n.id, "rotation", &v).is_ok();
                    }
                    moved += changed as usize;
                }
                Readout {
                    text: format!("{}°", num(turn.to_degrees().round())),
                    detail: None,
                }
            }
            Handle::ScaleX | Handle::ScaleY | Handle::ScaleBoth => {
                let c = frame.pivot;
                let along = |axis: Vec2| {
                    let was = (self.from - c).dot(axis);
                    if was.abs() < 1e-3 {
                        1.0
                    } else {
                        (now - c).dot(axis) / was
                    }
                };
                let mut f = match handle {
                    Handle::ScaleX => Vec2::new(along(x), 1.0),
                    Handle::ScaleY => Vec2::new(1.0, along(y)),
                    _ => {
                        let was = self.from_screen.distance(camera.world_to_screen(c));
                        let is = at.distance(camera.world_to_screen(c));
                        let f = if was < 1.0 {
                            1.0 + delta.x / 50.0
                        } else {
                            is / was
                        };
                        Vec2::splat(f)
                    }
                };
                if group && snap {
                    f = (f * 10.0).round() / 10.0;
                }
                let mut shown = f;
                for (i, n) in self.nodes.iter().enumerate() {
                    let mut changed = false;
                    if group && n.position.is_some() {
                        let p = c + (n.pivot - c) * f;
                        let local = n.parent.inverse().transform_point2(p);
                        changed |= doc
                            .gesture_set(n.id, "position", &Variant::Vec2(local))
                            .is_ok();
                    }
                    if let Some(s) = n.scale {
                        let v = if group {
                            // The scene's stretch read along the node's own
                            // axes: exact unturned, swapped turned 90°.
                            let (ax, ay) = n.axes;
                            let lf = Vec2::new(
                                f.x * ax.x * ax.x + f.y * ax.y * ax.y,
                                f.x * ay.x * ay.x + f.y * ay.y * ay.y,
                            );
                            s * lf
                        } else {
                            let mut v = s * f;
                            if snap {
                                v = (v * 10.0).round() / 10.0;
                            }
                            if i == 0 {
                                let part =
                                    |v: f32, s: f32, f: f32| if s != 0.0 { v / s } else { f };
                                shown = Vec2::new(part(v.x, s.x, f.x), part(v.y, s.y, f.y));
                            }
                            v
                        };
                        changed |= doc.gesture_set(n.id, "scale", &Variant::Vec2(v)).is_ok();
                    }
                    moved += changed as usize;
                }
                Readout {
                    text: format!("{}, {}", factor(shown.x), factor(shown.y)),
                    detail: None,
                }
            }
            Handle::Size | Handle::Radius => {
                let local = doc
                    .tree()
                    .global_transform(first.id)
                    .inverse()
                    .transform_point2(now);
                moved = 1;
                if handle == Handle::Size {
                    let size = snap_to((local * 2.0).abs()).max(Vec2::ONE);
                    let _ = doc.gesture_set(first.id, "size", &Variant::Vec2(size));
                    Readout {
                        text: format!("{} × {}", num(size.x), num(size.y)),
                        detail: None,
                    }
                } else {
                    let mut r = local.length().max(1.0);
                    if snap && grid > 0.0 {
                        r = ((r / grid * 2.0).round() * grid / 2.0).max(1.0);
                    }
                    let _ = doc.gesture_set(first.id, "radius", &Variant::Float(r.into()));
                    Readout {
                        text: format!("r {}", num(r)),
                        detail: None,
                    }
                }
            }
            Handle::Point(i) => {
                let local = doc
                    .tree()
                    .global_transform(first.id)
                    .inverse()
                    .transform_point2(now);
                let Some((points, _)) = points_of(doc, first.id) else {
                    return;
                };
                let mut points: Vec<Variant> = points.iter().map(|&p| Variant::Vec2(p)).collect();
                let point = snap_to(local);
                if let Some(p) = points.get_mut(i) {
                    *p = Variant::Vec2(point);
                }
                let _ = doc.gesture_set(first.id, "points", &Variant::Array(points));
                moved = 1;
                Readout {
                    text: format!("Point {}: {}", i + 1, pair(point)),
                    detail: None,
                }
            }
            Handle::LimitMin | Handle::LimitMax => {
                let (key, name) = if handle == Handle::LimitMin {
                    ("limit_min", "Limit min")
                } else {
                    ("limit_max", "Limit max")
                };
                let at = snap_to(now);
                let _ = doc.gesture_set(first.id, key, &Variant::Vec2(at));
                moved = 1;
                Readout {
                    text: format!("{name}: {}", pair(at)),
                    detail: None,
                }
            }
        };
        self.moved = moved;
        let mut readout = readout;
        // A group says how many it moved.
        if group && handle.moves_selection() {
            readout.detail = Some(self.count());
        }
        self.readout = Some(readout);
    }
}

/// The edits that move `ids` by `by` scene pixels (an arrow-key nudge):
/// each node's `position` in its own parent's space, a child of another
/// moved node left to go along with it.
pub fn nudge_edits(
    doc: &Document,
    ids: &[NodeId],
    by: Vec2,
) -> Vec<(NodeId, &'static str, Variant)> {
    let tree = doc.tree();
    movable(doc, ids)
        .into_iter()
        .filter_map(|id| {
            let p = tree.get(id)?.get_property("position")?.as_vec2()?;
            let m = tree.parent_transform(id).matrix2;
            let local = if m.determinant().abs() > 1e-6 {
                m.inverse() * by
            } else {
                by
            };
            Some((id, "position", Variant::Vec2(p + local)))
        })
        .collect()
}

/// Where the readout goes: by the pointer, away from every point of
/// `clear` (the handle being dragged, the pointer), inside `area`.
pub fn readout_rect(pointer: Vec2, size: Vec2, clear: &[Vec2], area: Rect) -> Rect {
    const GAP: f32 = 16.0;
    const EDGE: f32 = 4.0;
    let fit = |x: f32, y: f32| {
        let max_x = (area.x + area.w - EDGE - size.x).max(area.x + EDGE);
        let max_y = (area.y + area.h - EDGE - size.y).max(area.y + EDGE);
        Rect::new(
            x.clamp(area.x + EDGE, max_x),
            y.clamp(area.y + EDGE, max_y),
            size.x,
            size.y,
        )
    };
    let candidates = [
        (pointer.x + GAP, pointer.y + GAP),
        (pointer.x + GAP, pointer.y - GAP - size.y),
        (pointer.x - GAP - size.x, pointer.y + GAP),
        (pointer.x - GAP - size.x, pointer.y - GAP - size.y),
    ];
    let keeps_clear = |r: &Rect| {
        let m = GRAB + 3.0;
        let grown = Rect::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m);
        !clear.iter().any(|&c| grown.contains(c))
    };
    candidates
        .iter()
        .map(|&(x, y)| fit(x, y))
        .find(keeps_clear)
        .unwrap_or_else(|| fit(candidates[0].0, candidates[0].1))
}

// --- Drawing ----------------------------------------------------------

/// What the gizmo draws from the editor's state.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    /// The selection, primary first.
    pub selection: &'a [NodeId],
    pub mode: Mode,
    /// What the pointer is over (nothing while dragging).
    pub hover: Option<Hover>,
    pub drag: Option<&'a Drag>,
    /// The font of the readout's values (the editor's monospace one).
    pub font: Option<FontId>,
}

/// A handle's colour, brightened while hovered or dragged.
fn lit(c: Color, on: bool) -> Color {
    if on {
        style::mix(c, style::palette().text_strong, 0.4)
    } else {
        c
    }
}

/// Draw the gizmo: the other selected nodes outlined, a hovered node's
/// outline, the handles, and the readout of a drag.
pub fn draw(
    ctx: &mut DrawContext,
    doc: &Document,
    view: &View,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) {
    let p = style::palette();
    let camera = preview_camera(viewport, layout);
    let ids = view.selection;
    let r = ctx.render();
    r.push_clip_rect(layout.preview());
    let saved = r.camera();
    r.set_camera(camera);
    for &id in ids.iter().skip(1) {
        if let Some((to_scene, rect)) = node_box(doc, id) {
            let hovered = view.hover == Some(Hover::Node(id));
            let c = lit(p.gizmo_multi, hovered);
            outline_box(ctx, camera, to_scene, rect, 3.0, 1.0, c);
        }
    }
    if let Some(Hover::Node(id)) = view.hover
        && !ids.contains(&id)
        && view.drag.is_none()
        && let Some((to_scene, rect)) = node_box(doc, id)
    {
        outline_box(ctx, camera, to_scene, rect, 3.0, 1.0, p.accent_alpha(0.45));
    }
    ctx.render().set_camera(saved);
    let active = view.drag.map(|d| d.acting()).or(match view.hover {
        Some(Hover::Handle(h)) => Some(h),
        _ => None,
    });
    let on = |h: Handle| active == Some(h);
    let group = ids.len() > 1;
    let r = ctx.render();
    if let Some(&id) = ids.first()
        && !group
    {
        let (mut line, closed) = points_of(doc, id).map_or((Vec::new(), false), |(pts, closed)| {
            let t = doc.tree().global_transform(id);
            let line: Vec<Vec2> = pts
                .iter()
                .map(|&q| camera.world_to_screen(t.transform_point2(q)))
                .collect();
            (line, closed)
        });
        if closed && line.len() > 2 {
            line.push(line[0]);
        }
        for pair in line.windows(2) {
            r.draw_line(pair[0], pair[1], 1.0, p.gizmo_point);
        }
    }
    let frame = frame(doc, ids);
    let pivot = frame.map(|f| camera.world_to_screen(f.pivot));
    if let (Some(f), Some(c), Mode::Rotate) = (frame, pivot, view.mode)
        && (f.group || ids.first().is_some_and(|&id| has(doc, id, "rotation")))
    {
        let ring = on(Handle::Ring);
        let colour = lit(p.accent, ring);
        r.draw_circle_outline(c, RING, if ring { 3.0 } else { 2.0 }, colour);
    }
    let both = on(Handle::MoveBoth);
    for (handle, at) in handles_for(doc, ids, view.mode, &camera) {
        let hot = on(handle);
        match (handle, pivot, frame) {
            (Handle::AxisX | Handle::AxisY, Some(c), _) => {
                let base = if handle == Handle::AxisX {
                    p.axis_x
                } else {
                    p.axis_y
                };
                let hot = hot || both;
                let colour = lit(base, hot);
                r.draw_line(c, at, if hot { 3.0 } else { 2.0 }, colour);
                let d = (at - c).normalize_or_zero();
                let (len, half) = if hot { (10.0, 6.5) } else { (8.0, 5.0) };
                let n = d.perp() * half;
                r.draw_triangle(at + d * len, at + n, at - n, colour);
            }
            (Handle::MoveBoth, Some(c), Some(f)) => {
                let fill = if hot {
                    lit(p.accent, true)
                } else {
                    p.accent_alpha(0.7)
                };
                let q = square_corners(c, f, if hot { 1.0 } else { 0.0 });
                r.draw_triangle(q[0], q[1], q[2], fill);
                r.draw_triangle(q[0], q[2], q[3], fill);
            }
            (Handle::ScaleX | Handle::ScaleY, Some(c), _) => {
                let base = if handle == Handle::ScaleX {
                    p.axis_x
                } else {
                    p.axis_y
                };
                let colour = lit(base, hot);
                r.draw_line(c, at, if hot { 3.0 } else { 2.0 }, colour);
                let s = if hot { 5.0 } else { 4.0 };
                r.draw_rect(Rect::new(at.x - s, at.y - s, 2.0 * s, 2.0 * s), colour);
            }
            (Handle::ScaleBoth, _, _) => {
                let s = if hot { 6.0 } else { 5.0 };
                r.draw_rect_outline(
                    Rect::new(at.x - s, at.y - s, 2.0 * s, 2.0 * s),
                    if hot { 3.0 } else { 2.0 },
                    lit(p.accent, hot),
                );
            }
            (Handle::Size | Handle::Radius, _, _) => {
                let s = if hot { 5.0 } else { 4.0 };
                let rect = Rect::new(at.x - s, at.y - s, 2.0 * s, 2.0 * s);
                r.draw_rect(rect, lit(p.gizmo_shape, hot));
            }
            (Handle::Point(_), _, _) => {
                r.draw_circle(at, if hot { 5.0 } else { 4.0 }, lit(p.gizmo_point, hot));
            }
            (Handle::LimitMin | Handle::LimitMax, _, _) => {
                let s = if hot { 6.0 } else { 5.0 };
                r.draw_rect_outline(
                    Rect::new(at.x - s, at.y - s, 2.0 * s, 2.0 * s),
                    if hot { 3.0 } else { 2.0 },
                    lit(p.gizmo_point, hot),
                );
            }
            _ => {}
        }
    }
    if let Some(c) = pivot {
        r.draw_circle(c, 4.5, p.scene_view);
        r.draw_circle(c, 3.0, p.accent);
    }
    if let Some(drag) = view.drag.filter(|d| d.live) {
        draw_readout(r, doc, view, drag, &camera, layout.preview());
    }
    // The mode shows in the tool strip over the view's corner (D7).
    r.pop_clip_rect();
}

/// The label by the pointer while dragging: the raised surface, the
/// tooltip's corners, values in the monospace font.
fn draw_readout(
    r: &mut dyn RenderingServer,
    doc: &Document,
    view: &View,
    drag: &Drag,
    camera: &Camera2d,
    area: Rect,
) {
    const PAD: Vec2 = Vec2::new(8.0, 5.0);
    const LINE_GAP: f32 = 2.0;
    let Some(readout) = &drag.readout else {
        return;
    };
    let p = style::palette();
    let size = ember_ui::tooltip::tooltip_text_size(&style::theme());
    // The editor font has no real minus sign; the monospace one does.
    let shown = |s: &str| match view.font {
        Some(_) => s.to_string(),
        None => s.replace(MINUS, "-"),
    };
    let lines: Vec<(String, Color)> = std::iter::once((shown(&readout.text), p.text_strong))
        .chain(readout.detail.as_deref().map(|d| (shown(d), p.text_muted)))
        .collect();
    let metrics: Vec<_> = lines
        .iter()
        .map(|(l, _)| r.measure_line(view.font, l, size))
        .collect();
    let line_h = metrics.iter().map(|m| m.height).fold(0.0, f32::max) + LINE_GAP;
    let w = metrics.iter().map(|m| m.width).fold(0.0, f32::max) + 2.0 * PAD.x;
    let h = lines.len() as f32 * line_h - LINE_GAP + 2.0 * PAD.y;
    // Away from the pointer and from the handle being dragged.
    let mut clear = vec![drag.pointer];
    let ids: Vec<NodeId> = if drag.handle.moves_selection() {
        view.selection.to_vec()
    } else {
        view.selection.iter().copied().take(1).collect()
    };
    if let Some((_, q)) = handles_for(doc, &ids, drag.mode, camera)
        .into_iter()
        .find(|(h, _)| *h == drag.handle)
    {
        clear.push(q);
    }
    let rect = readout_rect(drag.pointer, Vec2::new(w, h), &clear, area);
    let radius = p.radius_tooltip;
    ember_ui::draw_shadow(r, rect, radius, p.shadow);
    r.draw_rect_rounded(rect, radius, p.raised);
    r.draw_rect_rounded_outline(rect, radius, 1.0, p.raised_border);
    for (i, ((line, colour), m)) in lines.iter().zip(&metrics).enumerate() {
        let at = Vec2::new(
            rect.x + PAD.x,
            rect.y + PAD.y + i as f32 * line_h + m.offset_y,
        );
        match view.font {
            Some(font) => r.draw_text_with_font(font, line, at, size, *colour),
            None => r.draw_text(line, at, size, *colour),
        }
    }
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
    let colour = style::palette().text.with_alpha(0.07);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_colour_is_written_in_this_file() {
        let source = include_str!("gizmo.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        for needle in [
            ["Color", "::new("].concat(),
            ["Color", "::rgb"].concat(),
            ["Color", "::WHITE"].concat(),
            ["Color", "::BLACK"].concat(),
            ["_COLOUR", ""].concat(),
        ] {
            assert!(
                !code.contains(&needle),
                "gizmo.rs writes a colour: {needle}"
            );
        }
    }

    #[test]
    fn readout_numbers_are_short_and_signed() {
        assert_eq!(num(12.0), "12");
        assert_eq!(num(-4.04), "\u{2212}4");
        assert_eq!(num(-0.01), "0");
        assert_eq!(num(3.25), "3.3");
        assert_eq!(signed(12.0), "+12");
        assert_eq!(signed(-4.0), "\u{2212}4");
        assert_eq!(signed(0.0), "0");
        assert_eq!(factor(1.5), "×1.5");
        assert_eq!(factor(2.0), "×2");
        assert_eq!(factor(0.254), "×0.25");
        assert_eq!(factor(-1.0), "×\u{2212}1");
    }

    #[test]
    fn resize_arrows_follow_the_direction() {
        assert_eq!(resize_cursor(Vec2::X), CursorIcon::ResizeEw);
        assert_eq!(resize_cursor(-Vec2::X), CursorIcon::ResizeEw);
        assert_eq!(resize_cursor(Vec2::Y), CursorIcon::ResizeNs);
        assert_eq!(resize_cursor(Vec2::new(1.0, 1.0)), CursorIcon::ResizeNwse);
        assert_eq!(resize_cursor(Vec2::new(1.0, -1.0)), CursorIcon::ResizeNesw);
        assert_eq!(resize_cursor(Vec2::new(-1.0, 1.0)), CursorIcon::ResizeNesw);
    }

    #[test]
    fn the_readout_stays_inside_and_off_the_handle() {
        let area = Rect::new(0.0, 0.0, 400.0, 300.0);
        let size = Vec2::new(80.0, 30.0);
        // Room below right of the pointer.
        let r = readout_rect(
            Vec2::new(100.0, 100.0),
            size,
            &[Vec2::new(100.0, 100.0)],
            area,
        );
        assert_eq!((r.x, r.y), (116.0, 116.0));
        // In the corner: it flips to stay inside.
        let at = Vec2::new(390.0, 290.0);
        let r = readout_rect(at, size, &[at], area);
        assert!(
            r.x >= 0.0 && r.x + r.w <= 400.0 && r.y + r.h <= 300.0,
            "{r:?}"
        );
        assert!(r.y + r.h + GRAB < at.y, "above the pointer: {r:?}");
        // A handle where the label would go: it moves elsewhere.
        let at = Vec2::new(100.0, 100.0);
        let handle = Vec2::new(150.0, 130.0);
        let r = readout_rect(at, size, &[at, handle], area);
        let m = GRAB + 3.0;
        let grown = Rect::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m);
        assert!(!grown.contains(handle) && !grown.contains(at), "{r:?}");
    }
}
