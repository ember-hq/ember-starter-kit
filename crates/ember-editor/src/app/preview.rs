//! The preview: the scene's own nodes drawn in a clipped area through
//! [`preview_camera`] (ADR-040), the selection outlined, and click to
//! select ([`pick`]: screen → scene through the same camera).

use super::EditorLayout;
use crate::{Document, PlaySession};
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{
    CollisionShape2D, CollisionShapeKind, DrawContext, NodeId, NodeTree, Occluder2D, Sprite,
    TileMap,
};
use ember_servers::{BoundsRecorder, Camera2d, Picture, RenderingServer};
use glam::{Affine2, Vec2};

/// The Game tab's margin around the game's canvas.
const PREVIEW_MARGIN: f32 = 20.0;
/// The square a node with a `position` but no `size` covers.
const MARKER: f32 = 12.0;

/// The edit view's camera (ADR-040): the layout's [`SceneView`](super::zoom::SceneView)
/// in the preview, fitted to the game's `viewport` or zoomed and panned
/// (v0.4 D7.4). Every screen ↔ scene conversion of the edit view goes
/// through it: picking, the gizmo, the brush, placing.
pub fn preview_camera(viewport: Option<Vec2>, layout: &EditorLayout) -> Camera2d {
    layout.view.camera(viewport, layout.preview())
}

/// The edit view's scale: window points per scene pixel.
pub fn preview_zoom(viewport: Option<Vec2>, layout: &EditorLayout) -> f32 {
    layout.view.zoom(viewport, layout.preview())
}

/// The Game tab's camera: the running game's resolution scaled down to
/// fit the preview (never up) and centred; without one, the canvas's
/// origin near the top-left at 1. The edit view's zoom does not apply.
pub fn game_camera(viewport: Option<Vec2>, layout: &EditorLayout) -> Camera2d {
    let area = layout.preview();
    let corner = Vec2::new(area.x, area.y);
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return Camera2d::placing_origin_at(corner + Vec2::splat(PREVIEW_MARGIN), 1.0);
    };
    let zoom = game_zoom(Some(size), layout);
    let origin = corner + (Vec2::new(area.w, area.h) - size * zoom) / 2.0;
    Camera2d::placing_origin_at(origin, zoom)
}

/// The Game tab's scale (see [`game_camera`]).
pub fn game_zoom(viewport: Option<Vec2>, layout: &EditorLayout) -> f32 {
    let area = layout.preview();
    let room = Vec2::new(area.w, area.h) - Vec2::splat(2.0 * PREVIEW_MARGIN);
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return 1.0;
    };
    (room.x / size.x).min(room.y / size.y).clamp(0.0, 1.0)
}

/// One window point in the space `to_scene` maps to scene space, seen
/// through `camera`: a line this wide looks the same at any zoom.
pub fn screen_unit(camera: Camera2d, to_scene: Affine2) -> f32 {
    let scale = camera.zoom * to_scene.matrix2.determinant().abs().sqrt();
    if scale.is_finite() && scale > 0.0 {
        1.0 / scale
    } else {
        1.0
    }
}

/// What the whole scene covers, in scene space: every node's box (see
/// [`node_box`]) and the game's screen from the origin. `None` for an
/// empty scene without a screen.
pub fn scene_bounds(doc: &Document, viewport: Option<Vec2>) -> Option<Rect> {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    if let Some(v) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) {
        min = Vec2::ZERO;
        max = v;
    }
    for &id in doc.node_ids().iter() {
        let Some((to_scene, r)) = node_box(doc, id) else {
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
    (min.x < max.x && min.y < max.y).then(|| Rect::new(min.x, min.y, max.x - min.x, max.y - min.y))
}

/// The area a node covers, and the transform from that rect's space to
/// scene space: picked and outlined in that space, so the outline turns
/// and scales with the node.
///
/// A node that knows what it draws ([`Node::local_bounds`](ember_scene::Node::local_bounds):
/// a `Sprite`, a `Shape2D`, a `TileMap`…) covers that, in its own space
/// (its global transform). One without bounds or `size` covers what it
/// drew in the last frame ([`Document::drawn_bounds`]). Any other covers
/// [`node_rect`], in its parent's space.
pub fn node_box(doc: &Document, id: NodeId) -> Option<(Affine2, Rect)> {
    let tree = doc.tree();
    if let Some(bounds) = tree.get(id).and_then(|n| n.local_bounds()) {
        return Some((tree.global_transform(id), bounds));
    }
    // No bounds and no `size`: what it drew last frame (a HUD's text).
    if let Some(bounds) = doc.drawn_bounds(id) {
        return Some((tree.global_transform(id), bounds));
    }
    Some((tree.parent_transform(id), node_rect(doc, id)?))
}

/// The rect a node covers **in its parent's space** (ADR-064), from its
/// exported `position` and `size` (top-left + size; a node without
/// `size` covers a small square centred on `position`). `None` without
/// a `position`. [`NodeTree::parent_transform`](ember_scene::NodeTree::parent_transform)
/// maps it to scene space. See [`node_box`] for nodes that know their
/// bounds.
pub fn node_rect(doc: &Document, id: NodeId) -> Option<Rect> {
    let props = doc.properties(id).ok()?;
    let get = |k: &str| {
        props
            .iter()
            .find(|(key, _)| *key == k)
            .and_then(|(_, v)| v.as_vec2())
    };
    let pos = get("position")?;
    Some(match get("size") {
        Some(size) => Rect::new(pos.x, pos.y, size.x, size.y),
        None => Rect::new(pos.x - MARKER / 2.0, pos.y - MARKER / 2.0, MARKER, MARKER),
    })
}

/// The topmost visible node whose rect holds `screen` (a window point):
/// highest `z`, then latest in draw (outline) order. A `TileMap` covers
/// its whole level, so it is picked only when no other node is under
/// the point: a click on a mote in front of the ground picks the mote,
/// whatever the map's `z`.
pub fn pick(
    doc: &Document,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    screen: Vec2,
) -> Option<NodeId> {
    pick_unless(doc, viewport, layout, screen, |_| false)
}

/// [`pick`], passing over the nodes `skip` names (locked in the scene
/// view, v0.4 D7.5): the click reaches what is under them.
pub fn pick_unless(
    doc: &Document,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    screen: Vec2,
    skip: impl Fn(NodeId) -> bool,
) -> Option<NodeId> {
    let p = preview_camera(viewport, layout).screen_to_world(screen);
    let tree = doc.tree();
    // `(not a map, z)`: anything else beats a map, then the higher z.
    let mut best: Option<((bool, f32), NodeId)> = None;
    for &id in doc.node_ids().iter() {
        let hidden = std::iter::successors(Some(id), |&id| tree.parent(id))
            .any(|id| tree.get(id).is_some_and(|n| !n.visible()));
        if hidden || skip(id) || doc.owner_of(id).is_some_and(&skip) {
            continue;
        }
        // The click in the space the node's rect lives in.
        let Some((to_scene, rect)) = node_box(doc, id) else {
            continue;
        };
        if !rect.contains(to_scene.inverse().transform_point2(p)) {
            continue;
        }
        let rank = (doc.tile_map(id).is_none(), tree.global_z(id));
        let wins = best
            .is_none_or(|((solid, z), _)| (rank.0 && !solid) || (rank.0 == solid && rank.1 >= z));
        if wins {
            best = Some((rank, id));
        }
    }
    // A click inside an instance selects its root (ADR-060).
    best.map(|(_, id)| doc.owner_of(id).unwrap_or(id))
}

/// Outline `rect` (in the space `to_scene` maps to scene space) with a
/// band `width` window points wide, `gap` points outside it, the same on
/// screen at any zoom and node scale. A line thinner than a screen pixel
/// is skipped by the GPU wherever it falls between pixel centres, so a
/// fixed scene width lost edges when zoomed out.
#[allow(clippy::too_many_arguments)]
pub fn outline_box(
    ctx: &mut DrawContext,
    camera: Camera2d,
    to_scene: Affine2,
    rect: Rect,
    gap: f32,
    width: f32,
    colour: Color,
) {
    let unit = screen_unit(camera, to_scene);
    let (gap, width) = (gap * unit, width * unit);
    let out = gap + width;
    let r = ctx.render();
    r.push_transform(to_scene);
    // The backend's band is half the thickness it is given, inside.
    r.draw_rect_outline(
        Rect::new(
            rect.x - out,
            rect.y - out,
            rect.w + 2.0 * out,
            rect.h + 2.0 * out,
        ),
        2.0 * width,
        colour,
    );
    r.pop_transform();
}

/// Draw the scene, the viewport frame and the selection outline.
pub fn draw(
    ctx: &mut DrawContext,
    doc: &Document,
    selected: Option<NodeId>,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) {
    let area = layout.preview();
    let r = ctx.render();
    r.draw_rect(area, super::style::palette().scene_view);
    r.push_clip_rect(area);
    let camera = r.camera();
    let view = preview_camera(viewport, layout);
    r.set_camera(view);
    if let Some(size) = viewport {
        r.draw_rect(Rect::new(0.0, 0.0, size.x, size.y), Color::BLACK);
    }
    doc.tree().draw(ctx);
    draw_placeholders(ctx, doc);
    if let Some(size) = viewport {
        let frame = Rect::new(0.0, 0.0, size.x, size.y);
        let faint = Color::new(1.0, 1.0, 1.0, 0.25);
        outline_box(ctx, view, Affine2::IDENTITY, frame, 0.0, 1.0, faint);
    }
    if let Some((to_scene, rect)) = selected.and_then(|id| node_box(doc, id)) {
        // Drawn in the rect's own space, so it turns and scales with it.
        outline_box(ctx, view, to_scene, rect, 3.0, 1.5, selection());
    }
    let r = ctx.render();
    r.set_camera(camera);
    r.pop_clip_rect();
}

/// What the game does not draw but the edit view shows: a faint frame
/// where a `Sprite` with no texture yet sits, so it can be seen and
/// clicked, each `CollisionShape2D` (ADR-070), outlined, and each
/// `Occluder2D`'s polygon (ADR-105), faint. A frame or outline hides
/// with its node, or a hidden node above it.
fn draw_placeholders(ctx: &mut DrawContext, doc: &Document) {
    let tree = doc.tree();
    for &id in doc.node_ids().iter() {
        if let Some(o) = tree.get_as::<Occluder2D>(id) {
            let colour = if o.visible {
                occluder()
            } else {
                occluder_hidden()
            };
            let points = &o.points;
            let to_scene = tree.global_transform(id);
            let r = ctx.render();
            // One window point wide at any zoom, as `outline_box`.
            let width = screen_unit(r.camera(), to_scene);
            r.push_transform(to_scene);
            for (i, &a) in points.iter().enumerate() {
                let b = points[(i + 1) % points.len()];
                if points.len() > 2 || i + 1 < points.len() {
                    r.draw_line(a, b, width, colour);
                }
            }
            r.pop_transform();
            continue;
        }
        // A sprite with its texture, the common case, has no frame:
        // passed over first (v0.5).
        if tree
            .get_as::<Sprite>(id)
            .is_some_and(|s| s.loaded_texture().is_some())
        {
            continue;
        }
        // Hidden with its eye, or under a hidden node: no frame.
        let hidden = std::iter::successors(Some(id), |&id| tree.parent(id))
            .any(|id| tree.get(id).is_some_and(|n| !n.visible()));
        if hidden {
            continue;
        }
        let colour = if let Some(sprite) = tree.get_as::<Sprite>(id) {
            if sprite.loaded_texture().is_some() {
                continue;
            }
            PLACEHOLDER
        } else if let Some(shape) = tree.get_as::<CollisionShape2D>(id) {
            if shape.disabled {
                collision_disabled()
            } else {
                collision()
            }
        } else {
            continue;
        };
        let Some((to_scene, rect)) = node_box(doc, id) else {
            continue;
        };
        let circle = tree
            .get_as::<CollisionShape2D>(id)
            .is_some_and(|s| s.shape == CollisionShapeKind::Circle);
        let r = ctx.render();
        // The same width on screen at any zoom.
        let width = screen_unit(r.camera(), to_scene);
        r.push_transform(to_scene);
        if circle {
            let c = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            r.draw_circle_outline(c, rect.w / 2.0, width, colour);
        } else {
            r.draw_rect_outline(rect, width, colour);
        }
        r.pop_transform();
    }
}

/// The frame of an empty `Sprite` in the edit view.
pub const PLACEHOLDER: Color = Color::new(1.0, 1.0, 1.0, 0.35);
/// A `CollisionShape2D` in the edit view: the theme's `collision`.
pub fn collision() -> Color {
    super::style::palette().collision
}

/// A disabled `CollisionShape2D`: the plain-node grey, faint.
pub fn collision_disabled() -> Color {
    super::style::palette().kind_base.with_alpha(0.45)
}

/// An `Occluder2D`'s polygon in the edit view: the theme's `occluder`.
pub fn occluder() -> Color {
    super::style::palette().occluder
}

/// A hidden `Occluder2D`: the plain-node grey, fainter.
pub fn occluder_hidden() -> Color {
    super::style::palette().kind_base.with_alpha(0.35)
}

/// Draw the running Play (ADR-056) in the preview: the play tree through
/// the same camera, clipped to the game's viewport when it has one, and
/// a thin frame in the theme's `playing_frame` so Play is not mistaken
/// for the edit view (D7.6: the frame is all that turns green).
pub fn draw_play(
    ctx: &mut DrawContext,
    play: &PlaySession,
    viewport: Option<Vec2>,
    sharp_pixels: bool,
    layout: &EditorLayout,
) {
    let area = layout.preview();
    let r = ctx.render();
    r.draw_rect(area, super::style::palette().scene_view);
    r.push_clip_rect(area);
    let camera = r.camera();
    let preview = game_camera(viewport, layout);
    r.set_camera(preview);
    if let Some(size) = viewport {
        r.draw_rect(Rect::new(0.0, 0.0, size.x, size.y), Color::BLACK);
        // The game sees only its canvas, as with a virtual resolution.
        let top_left = preview.world_to_screen(Vec2::ZERO);
        let bottom_right = preview.world_to_screen(size);
        let canvas = Rect::new(
            top_left.x,
            top_left.y,
            bottom_right.x - top_left.x,
            bottom_right.y - top_left.y,
        );
        r.push_clip_rect(canvas);
        // Sharp pixels: the same picture the player draws (v0.4 L1).
        let (w, h) = (size.x as u32, size.y as u32);
        let picture = sharp_pixels && r.begin_picture(Picture::Canvas, w, h, Color::BLACK);
        draw_in_canvas(ctx, viewport, layout, |ctx| play.draw(ctx));
        if picture {
            ctx.render().end_picture();
            ctx.render().set_camera(Camera2d::IDENTITY);
            ctx.render().draw_picture(Picture::Canvas, canvas);
        }
        ctx.render().pop_clip_rect();
    } else {
        draw_in_canvas(ctx, viewport, layout, |ctx| play.draw(ctx));
    }
    let r = ctx.render();
    r.set_camera(camera);
    let frame = Rect::new(area.x + 1.0, area.y + 1.0, area.w - 2.0, area.h - 2.0);
    r.draw_rect_outline(frame, 1.5, play_frame());
    r.pop_clip_rect();
}

/// Run `draw` with the game's canvas as the viewport, so a `Camera2D`
/// centres on the game's screen, not the editor's window.
fn draw_in_canvas(
    ctx: &mut DrawContext,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    draw: impl FnOnce(&mut DrawContext),
) {
    let canvas = super::game_canvas(viewport, layout);
    let mut rendering = ember_servers::Canvas::new(ctx.render(), canvas);
    let mut inner = DrawContext::new(&mut rendering);
    draw(&mut inner);
}

/// The outline of the selected node in the edit view: the accent.
pub fn selection() -> Color {
    super::style::palette().accent
}

/// The outline of the running node picked in the game.
pub fn picked() -> Color {
    super::style::palette().picked
}

/// The area a **running** node covers (ADR-106), and the transform from
/// that rect's space to the game's space (the world, or the screen for a
/// node in a canvas layer or the UI; see [`live_camera`]). The same
/// steps as [`node_box`] in the edit view: the node's own bounds, else
/// what it draws (measured now on a [`BoundsRecorder`], text by
/// `fonts`), else its `position` and `size`, else a small marker.
pub fn live_box(
    tree: &NodeTree,
    id: NodeId,
    fonts: &dyn RenderingServer,
) -> Option<(Affine2, Rect)> {
    let node = tree.get(id)?;
    if let Some(bounds) = node.local_bounds() {
        return Some((tree.global_transform(id), bounds));
    }
    let size = node.get_property("size").and_then(|v| v.as_vec2());
    if size.is_none()
        && let Some(bounds) = drawn_by(tree, id, fonts)
    {
        return Some((tree.global_transform(id), bounds));
    }
    let pos = node.get_property("position")?.as_vec2()?;
    let rect = match size {
        Some(size) => Rect::new(pos.x, pos.y, size.x, size.y),
        None => Rect::new(pos.x - MARKER / 2.0, pos.y - MARKER / 2.0, MARKER, MARKER),
    };
    Some((tree.parent_transform(id), rect))
}

/// What running node `id` draws itself, in its own space; `None` if
/// nothing.
fn drawn_by(tree: &NodeTree, id: NodeId, fonts: &dyn RenderingServer) -> Option<Rect> {
    let mut recorder = BoundsRecorder::new(fonts);
    tree.get(id)?.draw(&mut DrawContext::new(&mut recorder));
    recorder.bounds()
}

/// The node or one above it starts screen space: a canvas layer, or UI
/// (a `UiRoot` and its controls draw on the screen, not the world).
fn in_screen_space(tree: &NodeTree, id: NodeId) -> bool {
    std::iter::successors(Some(id), |&n| tree.parent(n))
        .filter_map(|n| tree.get(n))
        .any(|n| n.is_ui() || n.canvas_layer().is_some())
}

/// The canvas layer `id` draws on (the world is 0).
fn layer_of(tree: &NodeTree, id: NodeId) -> i32 {
    std::iter::successors(Some(id), |&n| tree.parent(n))
        .filter_map(|n| tree.get(n)?.canvas_layer())
        .next()
        .unwrap_or(0)
}

/// The camera from the space of [`live_box`] to the window, as the game
/// was drawn in the preview: the preview's camera, after the game's own
/// world view (a current `Camera2D`) for a node in the world.
pub fn live_camera(
    tree: &NodeTree,
    id: NodeId,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) -> Camera2d {
    let preview = game_camera(viewport, layout);
    if in_screen_space(tree, id) {
        return preview;
    }
    match tree.view() {
        Some(view) => {
            let canvas = super::game_canvas(viewport, layout);
            view.camera(Vec2::new(canvas.w, canvas.h)).then(preview)
        }
        None => preview,
    }
}

/// The running node under the window point `screen` (ADR-106): the
/// topmost visible one whose box holds it, by canvas layer, then `z`,
/// then the later in draw order. A `TileMap`, and a node that draws
/// nothing itself (a layout box of the HUD, a bare `Node2D`), is picked
/// only when nothing else is under the point, so a click on the player
/// in front of the ground or under a full-screen HUD picks the player.
pub fn pick_live(
    tree: &NodeTree,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    screen: Vec2,
    fonts: &dyn RenderingServer,
) -> Option<NodeId> {
    if !layout.preview().contains(screen) {
        return None;
    }
    let tops = tree.root().into_iter().chain(
        tree.persistent_nodes()
            .iter()
            .copied()
            .filter(|&p| tree.parent(p).is_none()),
    );
    let mut best: Option<((bool, i32, f32), NodeId)> = None;
    for top in tops {
        for id in std::iter::once(top).chain(tree.descendants(top)) {
            let hidden = std::iter::successors(Some(id), |&n| tree.parent(n))
                .any(|n| tree.get(n).is_some_and(|n| !n.visible()));
            if hidden {
                continue;
            }
            let Some((to_space, rect)) = live_box(tree, id, fonts) else {
                continue;
            };
            let at = live_camera(tree, id, viewport, layout).screen_to_world(screen);
            if !rect.contains(to_space.inverse().transform_point2(at)) {
                continue;
            }
            // A control's bounds are its laid-out rect, drawn or not.
            let draws = tree.get(id).is_some_and(|n| {
                (!n.is_ui() && (n.local_bounds().is_some() || n.get_property("size").is_some()))
                    || drawn_by(tree, id, fonts).is_some()
            });
            let solid = draws && tree.get_as::<TileMap>(id).is_none();
            let rank = (solid, layer_of(tree, id), tree.global_z(id));
            let wins = best.is_none_or(|(b, _)| {
                (rank.0, rank.1)
                    .cmp(&(b.0, b.1))
                    .then(rank.2.total_cmp(&b.2))
                    .is_ge()
            });
            if wins {
                best = Some((rank, id));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Outline running node `id` in the game view, as the edit view
/// outlines the selection: a band of fixed width on screen at any zoom.
pub fn draw_live_selection(
    ctx: &mut DrawContext,
    tree: &NodeTree,
    id: NodeId,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) {
    let Some((to_space, rect)) = live_box(tree, id, ctx.render()) else {
        return;
    };
    let hidden = std::iter::successors(Some(id), |&n| tree.parent(n))
        .any(|n| tree.get(n).is_some_and(|n| !n.visible()));
    if hidden {
        return;
    }
    let r = ctx.render();
    r.push_clip_rect(layout.preview());
    let camera = r.camera();
    let view = live_camera(tree, id, viewport, layout);
    r.set_camera(view);
    outline_box(ctx, view, to_space, rect, 3.0, 1.5, picked());
    let r = ctx.render();
    r.set_camera(camera);
    r.pop_clip_rect();
}

/// The frame around the preview while playing: the theme's
/// `playing_frame`.
pub fn play_frame() -> Color {
    super::style::palette().playing_frame
}

/// Outline `rect`, in the space `transform` maps to scene space, in the
/// preview: the brush's cell, drawn in its map's own space (ADR-064).
pub fn draw_cell_outline(
    ctx: &mut DrawContext,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    transform: Affine2,
    rect: Rect,
) {
    let r = ctx.render();
    r.push_clip_rect(layout.preview());
    let camera = r.camera();
    let view = preview_camera(viewport, layout);
    r.set_camera(view);
    r.push_transform(transform);
    // Two window points wide at any zoom.
    let width = 2.0 * screen_unit(view, transform);
    r.draw_rect_outline(rect, width, super::style::palette().accent_fg);
    r.pop_transform();
    r.set_camera(camera);
    r.pop_clip_rect();
}

/// The cell of `map` under the scene point `world`, through the map's
/// global transform (ADR-064).
pub fn map_cell_at(doc: &Document, map: NodeId, world: Vec2) -> Option<(usize, usize)> {
    let local = doc
        .tree()
        .global_transform(map)
        .inverse()
        .transform_point2(world);
    doc.tile_map(map)?.local_to_cell(local)
}
