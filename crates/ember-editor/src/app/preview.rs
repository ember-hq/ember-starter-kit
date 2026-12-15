//! The preview: the scene's own nodes drawn in a clipped area through
//! [`preview_camera`] (ADR-040), the selection outlined, and click to
//! select ([`pick`]: screen → scene through the same camera).

use super::EditorLayout;
use crate::{Document, PlaySession};
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{CollisionShape2D, CollisionShapeKind, DrawContext, NodeId, Sprite};
use ember_servers::Camera2d;
use glam::{Affine2, Vec2};

/// Scene origin inside the preview.
const PREVIEW_MARGIN: f32 = 20.0;
/// The square a node with a `position` but no `size` covers.
const MARKER: f32 = 12.0;

/// The camera that fits a scene into the preview (ADR-040). With a
/// framed rect (Tools › Frame Whole Scene), that rect is fitted and
/// centred. With the game's `viewport`, the whole resolution is scaled
/// down to fit (never up) and centred; without, the scene's origin sits
/// near the top-left at zoom 1.
pub fn preview_camera(viewport: Option<Vec2>, layout: &EditorLayout) -> Camera2d {
    let area = layout.preview();
    let corner = Vec2::new(area.x, area.y);
    if let Some(frame) = layout.view {
        let zoom = preview_zoom(viewport, layout);
        let centre = Vec2::new(area.x + area.w / 2.0, area.y + area.h / 2.0);
        let middle = Vec2::new(frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
        return Camera2d::placing_origin_at(centre - middle * zoom, zoom);
    }
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return Camera2d::placing_origin_at(corner + Vec2::splat(PREVIEW_MARGIN), 1.0);
    };
    let zoom = preview_zoom(Some(size), layout);
    let origin = corner + (Vec2::new(area.w, area.h) - size * zoom) / 2.0;
    Camera2d::placing_origin_at(origin, zoom)
}

/// The preview's scale: a framed rect fitted into the preview (never
/// above 4), the game's resolution fitted (never enlarged), or 1
/// without either.
pub fn preview_zoom(viewport: Option<Vec2>, layout: &EditorLayout) -> f32 {
    let area = layout.preview();
    let room = Vec2::new(area.w, area.h) - Vec2::splat(2.0 * PREVIEW_MARGIN);
    if let Some(frame) = layout.view {
        return (room.x / frame.w).min(room.y / frame.h).clamp(0.0, 4.0);
    }
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return 1.0;
    };
    (room.x / size.x).min(room.y / size.y).clamp(0.0, 1.0)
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
    for row in doc.outline() {
        let Some((to_scene, r)) = node_box(doc, row.id) else {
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
/// (its global transform). Any other covers [`node_rect`], in its
/// parent's space.
pub fn node_box(doc: &Document, id: NodeId) -> Option<(Affine2, Rect)> {
    let tree = doc.tree();
    if let Some(bounds) = tree.get(id).and_then(|n| n.local_bounds()) {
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
    let p = preview_camera(viewport, layout).screen_to_world(screen);
    let tree = doc.tree();
    // `(not a map, z)`: anything else beats a map, then the higher z.
    let mut best: Option<((bool, f32), NodeId)> = None;
    for row in doc.outline() {
        let hidden = std::iter::successors(Some(row.id), |&id| tree.parent(id))
            .any(|id| tree.get(id).is_some_and(|n| !n.visible()));
        if hidden {
            continue;
        }
        // The click in the space the node's rect lives in.
        let Some((to_scene, rect)) = node_box(doc, row.id) else {
            continue;
        };
        if !rect.contains(to_scene.inverse().transform_point2(p)) {
            continue;
        }
        let rank = (doc.tile_map(row.id).is_none(), tree.global_z(row.id));
        let wins = best
            .is_none_or(|((solid, z), _)| (rank.0 && !solid) || (rank.0 == solid && rank.1 >= z));
        if wins {
            best = Some((rank, row.id));
        }
    }
    // A click inside an instance selects its root (ADR-060).
    best.map(|(_, id)| doc.owner_of(id).unwrap_or(id))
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
    r.draw_rect(area, super::style::VIEWPORT_BG);
    r.push_clip_rect(area);
    let camera = r.camera();
    r.set_camera(preview_camera(viewport, layout));
    if let Some(size) = viewport {
        r.draw_rect(Rect::new(0.0, 0.0, size.x, size.y), Color::BLACK);
    }
    doc.tree().draw(ctx);
    draw_placeholders(ctx, doc);
    if let Some(size) = viewport {
        ctx.render().draw_rect_outline(
            Rect::new(0.0, 0.0, size.x, size.y),
            1.0,
            Color::new(1.0, 1.0, 1.0, 0.25),
        );
    }
    if let Some((to_scene, rect)) = selected.and_then(|id| node_box(doc, id)) {
        // Drawn in the rect's own space, so it turns and scales with it.
        let r = ctx.render();
        r.push_transform(to_scene);
        let rect = Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0);
        r.draw_rect_outline(rect, 2.0, Color::new(1.0, 0.8, 0.2, 1.0));
        r.pop_transform();
    }
    let r = ctx.render();
    r.set_camera(camera);
    r.pop_clip_rect();
}

/// What the game does not draw but the edit view shows: a faint frame
/// where a `Sprite` with no texture yet sits, so it can be seen and
/// clicked, and each `CollisionShape2D` (ADR-070), outlined.
fn draw_placeholders(ctx: &mut DrawContext, doc: &Document) {
    let tree = doc.tree();
    for row in doc.outline() {
        let colour = if let Some(sprite) = tree.get_as::<Sprite>(row.id) {
            if sprite.loaded_texture().is_some() || !sprite.visible {
                continue;
            }
            PLACEHOLDER
        } else if let Some(shape) = tree.get_as::<CollisionShape2D>(row.id) {
            if shape.disabled {
                COLLISION_DISABLED
            } else {
                COLLISION
            }
        } else {
            continue;
        };
        let Some((to_scene, rect)) = node_box(doc, row.id) else {
            continue;
        };
        let circle = tree
            .get_as::<CollisionShape2D>(row.id)
            .is_some_and(|s| s.shape == CollisionShapeKind::Circle);
        let r = ctx.render();
        r.push_transform(to_scene);
        if circle {
            let c = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            r.draw_circle_outline(c, rect.w / 2.0, 1.0, colour);
        } else {
            r.draw_rect_outline(rect, 1.0, colour);
        }
        r.pop_transform();
    }
}

/// The frame of an empty `Sprite` in the edit view.
pub const PLACEHOLDER: Color = Color::new(1.0, 1.0, 1.0, 0.35);
/// A `CollisionShape2D` in the edit view, and a disabled one.
pub const COLLISION: Color = Color::new(0.3, 0.75, 1.0, 0.8);
pub const COLLISION_DISABLED: Color = Color::new(0.5, 0.5, 0.5, 0.5);

/// Draw the running Play (ADR-056) in the preview: the play tree through
/// the same camera, clipped to the game's viewport when it has one, and
/// a green frame so Play is not mistaken for the edit view.
pub fn draw_play(
    ctx: &mut DrawContext,
    play: &PlaySession,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
) {
    let area = layout.preview();
    let r = ctx.render();
    r.draw_rect(area, super::style::VIEWPORT_BG);
    r.push_clip_rect(area);
    let camera = r.camera();
    let preview = preview_camera(viewport, layout);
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
        draw_in_canvas(ctx, viewport, layout, |ctx| play.draw(ctx));
        ctx.render().pop_clip_rect();
    } else {
        draw_in_canvas(ctx, viewport, layout, |ctx| play.draw(ctx));
    }
    let r = ctx.render();
    r.set_camera(camera);
    r.draw_rect_outline(area, 2.0, PLAY_FRAME);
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

/// The frame around the preview while playing.
pub const PLAY_FRAME: Color = Color::new(0.3, 0.85, 0.45, 1.0);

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
    r.set_camera(preview_camera(viewport, layout));
    r.push_transform(transform);
    r.draw_rect_outline(rect, 2.0, Color::new(0.4, 0.9, 1.0, 1.0));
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
