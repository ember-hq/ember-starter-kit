//! D7.5b: every colour the gizmo and the scene view's outlines draw
//! comes from the theme. Alone in its file: it changes the palette,
//! which the whole process shares.

use ember_editor::app::style::{self, EditorTheme};
use ember_servers::RecordedCall;

mod gizmo_common;
use gizmo_common::*;

#[test]
fn the_gizmo_draws_with_the_theme() {
    let mut theme = EditorTheme::ember_dark();
    let (ax, ay, accent, shape, point, multi, collision, occluder) = (
        "#010203",
        "#040506",
        "#070809",
        "#0A0B0C",
        "#0D0E0F",
        "#10111213",
        "#14151617",
        "#18191A1B",
    );
    let json = format!(
        r##"{{"axis_x": "{ax}", "axis_y": "{ay}", "accent": "{accent}",
            "gizmo_shape": "{shape}", "gizmo_point": "{point}", "gizmo_multi": "{multi}",
            "collision": "{collision}", "occluder": "{occluder}"}}"##
    );
    let (t, problems) = theme.with_overrides(&json);
    assert!(problems.is_empty(), "{problems:?}");
    theme = t;
    let p = theme.clone();
    style::set_palette(theme);
    let mut e = editor();
    let has = |e: &Editor, want: ember_core::Color| {
        e.rendering().calls().iter().any(|c| match c {
            RecordedCall::DrawLine { color, .. }
            | RecordedCall::DrawRect { color, .. }
            | RecordedCall::DrawRectOutline { color, .. }
            | RecordedCall::DrawCircle { color, .. }
            | RecordedCall::DrawCircleOutline { color, .. }
            | RecordedCall::DrawTriangle { color, .. } => *color == want,
            _ => false,
        })
    };
    // Unselected: the collision shape and the occluder outlined.
    assert!(has(&e, p.collision), "collision outline");
    assert!(has(&e, p.occluder), "occluder outline");
    select(&mut e, &["A"]);
    assert!(has(&e, p.axis_x) && has(&e, p.axis_y), "the arrows");
    assert!(has(&e, p.accent), "the centre");
    assert!(has(&e, p.accent_alpha(0.7)), "the square");
    select(&mut e, &["Box"]);
    assert!(has(&e, p.gizmo_shape), "a shape handle");
    select(&mut e, &["Rail"]);
    assert!(has(&e, p.gizmo_point), "a path's points");
    select(&mut e, &["A", "Box"]);
    assert!(has(&e, p.gizmo_multi), "the rest of the selection");
    style::set_palette(EditorTheme::ember_dark());
}
