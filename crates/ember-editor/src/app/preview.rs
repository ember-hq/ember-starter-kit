//! The preview: the scene's own nodes drawn in a clipped area through
//! [`preview_camera`] (ADR-040), the selection outlined, and click to
//! select ([`pick`]: screen → scene through the same camera).

use super::EditorLayout;
use crate::{Document, PlaySession};
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{DrawContext, NodeId};
use ember_servers::Camera2d;
use glam::Vec2;

/// Scene origin inside the preview.
const PREVIEW_MARGIN: f32 = 20.0;
/// The square a node with a `position` but no `size` covers.
const MARKER: f32 = 12.0;

/// The camera that fits a scene into the preview (ADR-040). With the
/// game's `viewport`, the whole resolution is scaled down to fit (never
/// up) and centred; without, the scene's origin sits near the top-left
/// at zoom 1.
pub fn preview_camera(viewport: Option<Vec2>, layout: &EditorLayout) -> Camera2d {
    let area = layout.preview();
    let corner = Vec2::new(area.x, area.y);
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return Camera2d::placing_origin_at(corner + Vec2::splat(PREVIEW_MARGIN), 1.0);
    };
    let zoom = preview_zoom(Some(size), layout);
    let origin = corner + (Vec2::new(area.w, area.h) - size * zoom) / 2.0;
    Camera2d::placing_origin_at(origin, zoom)
}

/// The preview's scale: the game's resolution fitted into the preview
/// (never enlarged), or 1 without one.
pub fn preview_zoom(viewport: Option<Vec2>, layout: &EditorLayout) -> f32 {
    let Some(size) = viewport.filter(|s| s.x > 0.0 && s.y > 0.0) else {
        return 1.0;
    };
    let area = layout.preview();
    let room = Vec2::new(area.w, area.h) - Vec2::splat(2.0 * PREVIEW_MARGIN);
    (room.x / size.x).min(room.y / size.y).clamp(0.0, 1.0)
}

/// The scene-space rect a node covers, from its exported `position`
/// and `size` (top-left + size; a node without `size` covers a small
/// square centred on `position`). `None` without a `position`.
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
/// highest `z`, then latest in draw (outline) order.
pub fn pick(
    doc: &Document,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    screen: Vec2,
) -> Option<NodeId> {
    let p = preview_camera(viewport, layout).screen_to_world(screen);
    let tree = doc.tree();
    let mut best: Option<(f32, NodeId)> = None;
    for row in doc.outline() {
        let Some(node) = tree.get(row.id) else {
            continue;
        };
        let hidden = std::iter::successors(Some(row.id), |&id| tree.parent(id))
            .any(|id| tree.get(id).is_some_and(|n| !n.visible()));
        if hidden || !node_rect(doc, row.id).is_some_and(|r| r.contains(p)) {
            continue;
        }
        if best.is_none_or(|(z, _)| node.z() >= z) {
            best = Some((node.z(), row.id));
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
    if let Some(size) = viewport {
        ctx.render().draw_rect_outline(
            Rect::new(0.0, 0.0, size.x, size.y),
            1.0,
            Color::new(1.0, 1.0, 1.0, 0.25),
        );
    }
    if let Some(rect) = selected.and_then(|id| node_rect(doc, id)) {
        let rect = Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0);
        ctx.render()
            .draw_rect_outline(rect, 2.0, Color::new(1.0, 0.8, 0.2, 1.0));
    }
    let r = ctx.render();
    r.set_camera(camera);
    r.pop_clip_rect();
}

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
        play.draw(ctx);
        ctx.render().pop_clip_rect();
    } else {
        play.draw(ctx);
    }
    let r = ctx.render();
    r.set_camera(camera);
    r.draw_rect_outline(area, 2.0, PLAY_FRAME);
    r.pop_clip_rect();
}

/// The frame around the preview while playing.
pub const PLAY_FRAME: Color = Color::new(0.3, 0.85, 0.45, 1.0);

/// Outline `rect` (scene space) in the preview: the brush's cell.
pub fn draw_cell_outline(
    ctx: &mut DrawContext,
    viewport: Option<Vec2>,
    layout: &EditorLayout,
    rect: Rect,
) {
    let r = ctx.render();
    r.push_clip_rect(layout.preview());
    let camera = r.camera();
    r.set_camera(preview_camera(viewport, layout));
    r.draw_rect_outline(rect, 2.0, Color::new(0.4, 0.9, 1.0, 1.0));
    r.set_camera(camera);
    r.pop_clip_rect();
}
