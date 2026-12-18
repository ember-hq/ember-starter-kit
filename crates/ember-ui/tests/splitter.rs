//! `Splitter`: drags, limits, double clicks and the resize pointer,
//! through a real `UiRoot` (and the routing hooks it needs: drags,
//! double clicks, cursors).

mod common;
use common::*;
use ember_core::{CursorIcon, PlatformRequest};
use ember_input::Input;
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::{Arc, Mutex};

/// A left splitter's grab area at x = 200 (a 200 px side panel), with
/// its signals recorded.
fn setup(edge: SplitterEdge) -> (Ui, NodeIdOf, Arc<Mutex<Vec<f32>>>) {
    let mut ui = Ui::new();
    let (offset, size) = if edge.is_vertical() {
        (Vec2::new(197.0, 0.0), Vec2::new(6.0, 400.0))
    } else {
        (Vec2::new(0.0, 297.0), Vec2::new(600.0, 6.0))
    };
    let id = ui.add(
        Splitter::new(edge, 200.0, 250.0, 120.0, 400.0)
            .with_offset(offset)
            .with_min_size(size),
    );
    let moved = Arc::new(Mutex::new(Vec::new()));
    let m = Arc::clone(&moved);
    ui.tree.connect::<SplitterMoved>(ui.root, move |_ctx, ev| {
        if ev.splitter == id {
            m.lock().unwrap().push(ev.size);
        }
    });
    ui.frame(Input::default()); // lay out
    (ui, id, moved)
}

type NodeIdOf = ember_scene::NodeId;

fn held(pos: Vec2) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_down: true,
        ..Input::default()
    }
}

fn press(pos: Vec2) -> Input {
    Input {
        mouse_left_pressed: true,
        ..held(pos)
    }
}

fn release(pos: Vec2) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_released: true,
        ..Input::default()
    }
}

#[test]
fn dragging_moves_the_size_with_the_pointer_and_signals_it() {
    let (mut ui, id, moved) = setup(SplitterEdge::Right);
    ui.frame(press(Vec2::new(200.0, 100.0)));
    assert!(ui.get::<Splitter>(id).is_dragging());
    ui.frame(held(Vec2::new(260.0, 140.0)));
    assert_eq!(ui.get::<Splitter>(id).size(), 260.0);
    // Off the splitter, the drag goes on.
    ui.frame(held(Vec2::new(150.0, 500.0)));
    assert_eq!(ui.get::<Splitter>(id).size(), 150.0);
    ui.frame(release(Vec2::new(150.0, 500.0)));
    assert!(!ui.get::<Splitter>(id).is_dragging());
    ui.frame(Input {
        mouse_pos: Vec2::new(300.0, 100.0),
        ..Input::default()
    });
    assert_eq!(
        ui.get::<Splitter>(id).size(),
        150.0,
        "a released drag stops"
    );
    assert_eq!(*moved.lock().unwrap(), vec![260.0, 150.0]);
}

#[test]
fn a_drag_is_clamped_to_the_limits() {
    let (mut ui, id, moved) = setup(SplitterEdge::Right);
    ui.frame(press(Vec2::new(200.0, 100.0)));
    ui.frame(held(Vec2::new(900.0, 100.0)));
    assert_eq!(ui.get::<Splitter>(id).size(), 400.0);
    ui.frame(held(Vec2::new(-50.0, 100.0)));
    assert_eq!(ui.get::<Splitter>(id).size(), 120.0);
    assert_eq!(*moved.lock().unwrap(), vec![400.0, 120.0]);
    // New limits clamp what it holds.
    ui.frame(release(Vec2::new(-50.0, 100.0)));
    ui.get_mut::<Splitter>(id).set_limits(150.0, 300.0);
    assert_eq!(ui.get::<Splitter>(id).size(), 150.0);
}

#[test]
fn the_edge_says_which_way_grows() {
    for (edge, to, want) in [
        (SplitterEdge::Left, Vec2::new(150.0, 100.0), 250.0),
        (SplitterEdge::Top, Vec2::new(300.0, 250.0), 250.0),
        (SplitterEdge::Bottom, Vec2::new(300.0, 250.0), 150.0),
    ] {
        let (mut ui, id, _) = setup(edge);
        let from = if edge.is_vertical() {
            Vec2::new(200.0, 100.0)
        } else {
            Vec2::new(300.0, 300.0)
        };
        ui.frame(press(from));
        ui.frame(held(to));
        assert_eq!(ui.get::<Splitter>(id).size(), want, "{edge:?}");
    }
}

#[test]
fn a_double_click_puts_the_default_back() {
    let (mut ui, id, moved) = setup(SplitterEdge::Right);
    let at = Vec2::new(200.0, 100.0);
    ui.frame(press(at));
    ui.frame(release(at));
    ui.frame(press(at));
    assert_eq!(ui.get::<Splitter>(id).size(), 250.0);
    assert!(!ui.get::<Splitter>(id).is_dragging());
    ui.frame(release(at));
    assert_eq!(*moved.lock().unwrap(), vec![250.0]);
}

#[test]
fn presses_far_apart_in_time_or_place_are_not_a_double_click() {
    let (mut ui, id, _) = setup(SplitterEdge::Right);
    let at = Vec2::new(200.0, 100.0);
    ui.frame(press(at));
    ui.frame(release(at));
    for _ in 0..30 {
        ui.frame(Input {
            mouse_pos: at,
            ..Input::default()
        });
    }
    ui.frame(press(at));
    ui.frame(release(at));
    assert_eq!(ui.get::<Splitter>(id).size(), 200.0, "half a second later");
    ui.frame(press(Vec2::new(200.0, 160.0)));
    ui.frame(release(Vec2::new(200.0, 160.0)));
    assert_eq!(ui.get::<Splitter>(id).size(), 200.0, "60 px away");
}

/// The pointer shapes the UI asked the window for since the last call.
fn cursors(ui: &mut Ui) -> Vec<CursorIcon> {
    ui.tree
        .take_platform_requests()
        .into_iter()
        .filter_map(|r| match r {
            PlatformRequest::Cursor(c) => Some(c),
            _ => None,
        })
        .collect()
}

#[test]
fn the_pointer_shows_the_resize_arrows_on_it_and_while_dragging() {
    let (mut ui, _, _) = setup(SplitterEdge::Right);
    assert_eq!(cursors(&mut ui), [], "nothing asked yet");
    let hover = |x: f32| Input {
        mouse_pos: Vec2::new(x, 100.0),
        ..Input::default()
    };
    ui.frame(hover(200.0));
    assert_eq!(cursors(&mut ui), [CursorIcon::ResizeEw]);
    ui.frame(press(Vec2::new(200.0, 100.0)));
    ui.frame(held(Vec2::new(320.0, 100.0)));
    assert_eq!(cursors(&mut ui), [], "still the arrows while dragging");
    let root = ui.root;
    let ui_root = ui.tree.get_as::<UiRoot>(root).unwrap();
    assert_eq!(ui_root.cursor(), CursorIcon::ResizeEw);
    ui.frame(release(Vec2::new(320.0, 100.0)));
    ui.frame(hover(320.0));
    assert_eq!(
        cursors(&mut ui),
        [CursorIcon::Default],
        "asked only when it changes"
    );

    let (mut ui, _, _) = setup(SplitterEdge::Top);
    ui.frame(Input {
        mouse_pos: Vec2::new(300.0, 300.0),
        ..Input::default()
    });
    assert_eq!(cursors(&mut ui), [CursorIcon::ResizeNs]);
}

#[test]
fn an_app_that_picks_the_pointer_reads_it_from_the_ui_root() {
    let (mut ui, _, _) = setup(SplitterEdge::Right);
    let root = ui.root;
    ui.tree
        .get_as_mut::<UiRoot>(root)
        .unwrap()
        .set_drives_cursor(false);
    ui.frame(Input {
        mouse_pos: Vec2::new(200.0, 100.0),
        ..Input::default()
    });
    assert_eq!(cursors(&mut ui), [], "left to the app");
    let ui_root = ui.tree.get_as::<UiRoot>(root).unwrap();
    assert_eq!(ui_root.cursor(), CursorIcon::ResizeEw);
}

#[test]
fn a_ui_without_splitters_never_sets_the_pointer() {
    let mut ui = Ui::new();
    let b = ui.button("Play", 10.0, 10.0);
    ui.frame(Input::default());
    ui.mouse(Vec2::new(20.0, 20.0), true, false);
    ui.mouse(Vec2::new(20.0, 20.0), false, true);
    assert_eq!(ui.clicks(), vec![b]);
    assert_eq!(cursors(&mut ui), []);
}

#[test]
fn it_draws_a_line_and_a_grip_lit_while_dragging() {
    let (mut ui, id, _) = setup(SplitterEdge::Right);
    let s = ui.get::<Splitter>(id);
    assert_eq!(
        s.line_rect(),
        ember_core::math::Rect::new(200.0, 0.0, 1.0, 400.0)
    );
    let grip = s.grip_rect();
    assert_eq!((grip.w, grip.h), (GRIP_THICKNESS_, GRIP_LENGTH_));
    assert!(
        (grip.y + grip.h / 2.0 - 200.0).abs() < 0.01,
        "at the middle"
    );
    ui.frame(press(Vec2::new(200.0, 100.0)));
    let accent = Theme::dark().accent;
    let mut r = ember_servers::MockRenderer::new();
    ui.tree.draw(&mut ember_scene::DrawContext::new(&mut r));
    let lit = r
        .calls()
        .iter()
        .any(|c| format!("{c:?}").contains(&format!("{accent:?}")));
    assert!(lit, "the accent shows while dragging");
}

const GRIP_THICKNESS_: f32 = ember_ui::widgets::GRIP_THICKNESS;
const GRIP_LENGTH_: f32 = ember_ui::widgets::GRIP_LENGTH;

#[test]
fn a_control_can_ask_for_another_pointer_than_its_own() {
    let mut ui = Ui::new();
    let label = ui.add(
        Label::new("Speed")
            .with_offset(Vec2::new(10.0, 10.0))
            .with_min_size(Vec2::new(80.0, 24.0))
            .with_cursor(CursorIcon::ResizeEw),
    );
    let field = ui.add(
        TextInput::new()
            .with_offset(Vec2::new(10.0, 50.0))
            .with_min_size(Vec2::new(80.0, 24.0)),
    );
    ui.frame(Input::default());
    let r = ui.get::<Label>(label).rect();
    ui.frame(Input {
        mouse_pos: Vec2::new(r.x + 5.0, r.y + 5.0),
        ..Input::default()
    });
    assert_eq!(cursors(&mut ui), [CursorIcon::ResizeEw], "the label's own");
    let r = ui.get::<TextInput>(field).rect();
    ui.frame(Input {
        mouse_pos: Vec2::new(r.x + 5.0, r.y + 5.0),
        ..Input::default()
    });
    assert_eq!(
        cursors(&mut ui),
        [CursorIcon::Text],
        "the field keeps its I-beam"
    );
}
