//! Layout: anchors, margins and the containers (`VBox`, `HBox`,
//! `Stretch`). One pass per frame, run by `UiRoot`.

mod anchors;
mod boxes;
mod margins;
mod stretch;

pub use anchors::Anchors;
pub use boxes::{HBox, VBox};
pub use margins::Margins;
pub use stretch::{Stretch, StretchMode};

use crate::{ChildLayout, ControlRegistry, Measure, Theme};
use ember_core::math::Rect;
use ember_scene::{NodeId, NodeTree};
use ember_servers::RenderingServer;
use glam::Vec2;
use std::sync::Arc;

/// Desired size of the control `id`, children first (bottom-up):
/// `measure_children(max(measure, min_size), child sizes)`, at least
/// `min_size`. `None` if `id` is not a registered control.
pub fn measure_node(
    tree: &NodeTree,
    registry: &ControlRegistry,
    m: &Measure,
    id: NodeId,
    available: Vec2,
) -> Option<Vec2> {
    let control = registry.cast(tree.get(id)?)?;
    let own = control.measure(available, m).max(control.min_size());
    let children: Vec<Vec2> = tree
        .children(id)
        .iter()
        .filter_map(|&kid| measure_node(tree, registry, m, kid, available))
        .collect();
    Some(
        control
            .measure_children(own, &children)
            .max(control.min_size()),
    )
}

/// Lay out every control under `parent` inside `content`, depth first.
///
/// For each child that is a registered control: measure it (with its
/// subtree), place it (the parent control's
/// [`crate::Control::arrange_children`] if `parent` is a control and
/// returns rects, otherwise the child's anchors), hand it `theme`, then
/// recurse into its [`crate::Control::content_rect`]. Finally the parent
/// control gets [`crate::Control::children_arranged`]. Children that are
/// not registered controls are skipped together with their subtree.
pub fn layout_children(
    tree: &mut NodeTree,
    registry: &ControlRegistry,
    render: &dyn RenderingServer,
    parent: NodeId,
    content: Rect,
    theme: &Arc<Theme>,
) {
    let m = Measure::new(render, theme);
    let kids: Vec<NodeId> = tree.children(parent).to_vec();
    let infos: Vec<ChildLayout> = kids
        .iter()
        .filter_map(|&id| {
            let desired = measure_node(tree, registry, &m, id, content.size())?;
            let control = registry.cast(tree.get(id)?)?;
            Some(ChildLayout {
                id,
                anchors: control.anchors(),
                offset: control.base().offset,
                min_size: control.min_size(),
                desired,
                expand: control.base().expand,
            })
        })
        .collect();

    let arranged = tree
        .get(parent)
        .and_then(|n| registry.cast(n))
        .and_then(|p| p.arrange_children(content, &infos));

    let mut placed = Vec::with_capacity(infos.len());
    for (i, info) in infos.iter().enumerate() {
        let rect = arranged
            .as_ref()
            .and_then(|rects| rects.get(i).copied())
            .unwrap_or_else(|| info.anchored_rect(content));
        let Some(control) = tree.get_mut(info.id).and_then(|n| registry.cast_mut(n)) else {
            continue;
        };
        control.base_mut().theme = Arc::clone(theme);
        control.set_rect(rect);
        placed.push(rect);
        let inner = control.content_rect();
        layout_children(tree, registry, render, info.id, inner, theme);
    }

    if let Some(p) = tree.get_mut(parent).and_then(|n| registry.cast_mut(n)) {
        p.children_arranged(&placed);
    }
}

// --- Centring (was `ember_stdlib::layout`, ADR-065) ---

/// Center a `w × h` rect inside a `vw × vh` viewport.
///
/// Returns the rect positioned so its **top-left corner** is at
/// `((vw - w) / 2, (vh - h) / 2)`. The caller clamps `w`/`h` to
/// `vw`/`vh` if the panel can be larger than the screen.
pub fn centered_rect(vw: f32, vh: f32, w: f32, h: f32) -> Rect {
    Rect::new((vw - w) * 0.5, (vh - h) * 0.5, w, h)
}

#[cfg(test)]
mod centered_rect_tests {
    use super::*;

    #[test]
    fn centered_rect_is_symmetric() {
        let r = centered_rect(1000.0, 800.0, 600.0, 400.0);
        assert!((r.x - 200.0).abs() < 1e-6);
        assert!((r.y - 200.0).abs() < 1e-6);
        assert!((r.w - 600.0).abs() < 1e-6);
        assert!((r.h - 400.0).abs() < 1e-6);
    }

    #[test]
    fn centered_rect_left_margin_equals_right_margin() {
        let r = centered_rect(1000.0, 800.0, 600.0, 400.0);
        let left = r.x;
        let right = 1000.0 - (r.x + r.w);
        assert!((left - right).abs() < 1e-6);
    }

    #[test]
    fn centered_rect_top_margin_equals_bottom_margin() {
        let r = centered_rect(1000.0, 800.0, 600.0, 400.0);
        let top = r.y;
        let bottom = 800.0 - (r.y + r.h);
        assert!((top - bottom).abs() < 1e-6);
    }

    #[test]
    fn centered_rect_same_size_is_at_origin() {
        let r = centered_rect(800.0, 600.0, 800.0, 600.0);
        assert!((r.x).abs() < 1e-6);
        assert!((r.y).abs() < 1e-6);
    }

    #[test]
    fn centered_rect_odd_difference_rounds_to_half_pixel() {
        let r = centered_rect(1001.0, 801.0, 600.0, 400.0);
        assert!((r.x - 200.5).abs() < 1e-6);
        assert!((r.y - 200.5).abs() < 1e-6);
    }
}
