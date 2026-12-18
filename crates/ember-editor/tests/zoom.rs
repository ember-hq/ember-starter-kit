//! The edit view's zoom and pan in the window, headless (v0.4 D7.4): it
//! opens fitted, Cmd/Ctrl+scroll zooms about the pointer, scroll and
//! Space+drag pan, the keys and the zoom control step and fit, and
//! picking and the gizmo follow the zoom.

mod nodes;

use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{
    EditorApp, SceneView, ZoomBar, build_app_tree, game_camera, panel, preview_camera,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{PackedScene, SceneLoop};
use ember_servers::{Camera2d, MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;

type Editor = SceneLoop<MockRenderer, MockAudio>;

const VIEWPORT: Vec2 = Vec2::new(320.0, 180.0);

/// A box centred on (100, 60), 20 × 20 (a `Shape2D` is centred on its
/// `position`).
const SCENE: &str = r#"(
    format: 1,
    uid: "uid://zoom_test",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Box",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(100.0, 60.0),
                "size": Vec2(20.0, 20.0),
                "color": Color(1.0, 0.0, 0.0, 1.0),
            },
        ),
    ],
)"#;

fn editor_sized(window: Vec2) -> Editor {
    let doc =
        Document::from_scene(&PackedScene::from_ron(SCENE).unwrap(), nodes::classes()).unwrap();
    let app = EditorApp::new(doc).with_viewport(Some(VIEWPORT));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, window.x, window.y),
    );
    assert!(e.init());
    idle(&mut e);
    idle(&mut e);
    e
}

fn editor() -> Editor {
    editor_sized(Vec2::new(1100.0, 700.0))
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn camera(e: &Editor) -> Camera2d {
    preview_camera(app(e).viewport, &app(e).layout)
}

fn zoom(e: &Editor) -> f32 {
    app(e).scene_zoom()
}

fn view(e: &Editor) -> SceneView {
    app(e).layout.view
}

fn keys(e: &mut Editor, down: &[Key], pressed: Key) {
    let mut held = down.to_vec();
    held.push(pressed);
    step(
        e,
        Input {
            keys_down: held,
            keys_pressed: vec![pressed],
            ..Input::default()
        },
    );
    idle(e);
}

fn wheel(e: &mut Editor, at: Vec2, by: Vec2, down: &[Key]) {
    step(
        e,
        Input {
            mouse_pos: at,
            mouse_wheel: by,
            keys_down: down.to_vec(),
            ..Input::default()
        },
    );
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool, held: &[Key]) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        keys_down: held.to_vec(),
        ..Input::default()
    }
}

fn drag(e: &mut Editor, from: Vec2, to: Vec2, held: &[Key]) {
    step(e, mouse(from, true, true, false, held));
    for t in [0.25, 0.5, 0.75, 1.0] {
        step(e, mouse(from.lerp(to, t), false, true, false, held));
    }
    step(e, mouse(to, false, false, true, held));
    idle(e);
}

fn click(e: &mut Editor, at: Vec2) {
    step(e, mouse(at, true, true, false, &[]));
    step(e, mouse(at, false, false, true, &[]));
    idle(e);
}

fn click_button(e: &mut Editor, id: ember_scene::NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    click(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
}

fn bar(e: &Editor) -> ZoomBar {
    panel::<ZoomBar>(&e.tree).unwrap().clone()
}

fn button_text(e: &Editor, id: ember_scene::NodeId) -> String {
    e.tree.get_as::<Button>(id).unwrap().text.clone()
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 0.75
}

fn command() -> Key {
    if cfg!(target_os = "macos") {
        Key::LeftSuper
    } else {
        Key::LeftControl
    }
}

#[test]
fn it_opens_fitted_with_the_zoom_shown_in_the_control_and_the_status_bar() {
    let e = editor();
    assert!(view(&e).fit);
    let area = app(&e).layout.preview();
    let cam = camera(&e);
    let (tl, br) = (
        cam.world_to_screen(Vec2::ZERO),
        cam.world_to_screen(VIEWPORT),
    );
    assert!(
        tl.x >= area.x && br.x <= area.x + area.w,
        "{tl} {br} in {area:?}"
    );
    assert!(
        br.x - tl.x > area.w - 50.0,
        "the screen fills the view's width"
    );
    let label = format!("{} %", (zoom(&e) * 100.0).round());
    let b = bar(&e);
    assert!(e.tree.get(b.panel).unwrap().visible());
    assert!(button_text(&e, b.level).starts_with(&label), "{label}");
    assert!(e.tree.get_as::<Button>(b.fit).unwrap().selected, "Fit lit");
    assert!(app(&e).chrome_text().summary.ends_with(&label));
}

#[test]
fn command_scroll_zooms_about_the_pointer() {
    let mut e = editor();
    let at = Vec2::new(400.0, 300.0);
    let under = camera(&e).screen_to_world(at);
    let before = zoom(&e);
    wheel(&mut e, at, Vec2::new(0.0, 40.0), &[command()]);
    assert!(zoom(&e) > before);
    assert!(!view(&e).fit, "out of fit mode");
    assert!(close(camera(&e).world_to_screen(under), at));
    wheel(&mut e, at, Vec2::new(0.0, -80.0), &[Key::LeftControl]);
    assert!(zoom(&e) < before);
    assert!(close(camera(&e).world_to_screen(under), at));
}

#[test]
fn scroll_pans_and_shift_scroll_pans_sideways() {
    let mut e = editor();
    let p = Vec2::new(100.0, 60.0);
    let at = camera(&e).world_to_screen(p);
    let z = zoom(&e);
    wheel(&mut e, Vec2::new(400.0, 300.0), Vec2::new(0.0, 12.0), &[]);
    let moved = camera(&e).world_to_screen(p) - at;
    assert_eq!(zoom(&e), z, "no zoom");
    assert!(moved.x.abs() < 0.75 && moved.y > 0.0, "{moved}");
    let at = camera(&e).world_to_screen(p);
    wheel(
        &mut e,
        Vec2::new(400.0, 300.0),
        Vec2::new(0.0, 12.0),
        &[Key::LeftShift],
    );
    let moved = camera(&e).world_to_screen(p) - at;
    assert!(moved.y.abs() < 0.75 && moved.x > 0.0, "{moved}");
    // Outside the view the wheel is not the view's.
    let before = view(&e);
    wheel(&mut e, Vec2::new(50.0, 300.0), Vec2::new(0.0, 12.0), &[]);
    assert_eq!(view(&e), before);
}

#[test]
fn the_keys_step_fit_and_show_actual_size() {
    let mut e = editor();
    keys(&mut e, &[Key::LeftShift], Key::Num1);
    assert_eq!(zoom(&e), 1.0);
    keys(&mut e, &[command()], Key::Equal);
    assert_eq!(zoom(&e), 1.5);
    keys(&mut e, &[command()], Key::Equal);
    assert_eq!(zoom(&e), 2.0);
    keys(&mut e, &[command()], Key::Minus);
    keys(&mut e, &[command()], Key::Minus);
    keys(&mut e, &[command()], Key::Minus);
    assert_eq!(zoom(&e), 0.75);
    keys(&mut e, &[command()], Key::Num0);
    assert!(view(&e).fit);
}

#[test]
fn space_drag_and_middle_drag_pan_without_selecting() {
    let mut e = editor();
    let box_at = camera(&e).world_to_screen(Vec2::new(110.0, 70.0));
    let before = box_at;
    drag(
        &mut e,
        box_at,
        box_at + Vec2::new(40.0, 25.0),
        &[Key::Space],
    );
    assert_eq!(app(&e).selected, None, "Space+drag never selects");
    let pos = app(&e).doc.find("Box").unwrap();
    let props = app(&e).doc.properties(pos).unwrap();
    assert!(
        props
            .iter()
            .any(|(k, v)| *k == "position" && v.as_vec2() == Some(Vec2::new(100.0, 60.0))),
        "the box did not move"
    );
    let now = camera(&e).world_to_screen(Vec2::new(110.0, 70.0));
    assert!(
        close(now - before, Vec2::new(40.0, 25.0)),
        "{}",
        now - before
    );

    let from = Vec2::new(500.0, 400.0);
    step(
        &mut e,
        Input {
            mouse_pos: from,
            mouse_middle_pressed: true,
            mouse_middle_down: true,
            ..Input::default()
        },
    );
    step(
        &mut e,
        Input {
            mouse_pos: from + Vec2::new(-30.0, 10.0),
            mouse_middle_down: true,
            ..Input::default()
        },
    );
    idle(&mut e);
    let later = camera(&e).world_to_screen(Vec2::new(110.0, 70.0));
    assert!(close(later - now, Vec2::new(-30.0, 10.0)));
}

#[test]
fn picking_and_the_gizmo_follow_the_zoom() {
    let mut e = editor();
    keys(&mut e, &[Key::LeftShift], Key::Num1);
    keys(&mut e, &[command()], Key::Equal);
    keys(&mut e, &[command()], Key::Equal);
    keys(&mut e, &[command()], Key::Equal);
    assert_eq!(zoom(&e), 3.0);
    let from = camera(&e).world_to_screen(Vec2::new(105.0, 65.0));
    drag(&mut e, from, from + Vec2::new(30.0, -15.0), &[]);
    let id = app(&e).doc.find("Box").unwrap();
    assert_eq!(app(&e).selected, Some(id));
    let props = app(&e).doc.properties(id).unwrap();
    let pos = props
        .iter()
        .find(|(k, _)| *k == "position")
        .and_then(|(_, v)| v.as_vec2())
        .unwrap();
    // 30 × −15 window points at 300 % is 10 × −5 scene pixels.
    assert!((pos - Vec2::new(110.0, 55.0)).length() < 0.01, "{pos}");
    // The move handle stays 48 points from the pivot at any zoom.
    let cam = camera(&e);
    let handles = ember_editor::app::gizmo::handles(
        &app(&e).doc,
        id,
        ember_editor::app::gizmo::Mode::Move,
        &cam,
    );
    let pivot = cam.world_to_screen(Vec2::new(110.0, 55.0));
    for (_, at) in handles.into_iter().filter(|(h, _)| {
        matches!(
            h,
            ember_editor::app::gizmo::Handle::AxisX | ember_editor::app::gizmo::Handle::AxisY
        )
    }) {
        assert!((at.distance(pivot) - ember_editor::app::gizmo::ARM).abs() < 0.01);
    }
}

#[test]
fn the_zoom_control_steps_fits_and_picks_from_its_menu() {
    let mut e = editor();
    let fitted = zoom(&e);
    let b = bar(&e);
    click_button(&mut e, b.zoom_in);
    assert!(zoom(&e) > fitted);
    assert!(!view(&e).fit);
    assert_eq!(app(&e).selected, None, "the click stayed on the control");
    click_button(&mut e, b.level);
    assert!(e.tree.get(b.menu).unwrap().visible(), "the menu opens");
    let two = b
        .items
        .iter()
        .find(|(_, c)| *c == ember_editor::app::ViewCommand::ZoomTo(2.0))
        .unwrap()
        .0;
    click_button(&mut e, two);
    assert_eq!(zoom(&e), 2.0);
    assert!(!e.tree.get(b.menu).unwrap().visible(), "and closes");
    assert!(button_text(&e, b.level).starts_with("200 %"));
    click_button(&mut e, b.fit);
    assert!(view(&e).fit);
}

#[test]
fn fit_mode_follows_the_window_and_a_set_zoom_stays() {
    let mut e = editor();
    let small = zoom(&e);
    e.set_viewport(Rect::new(0.0, 0.0, 1600.0, 1000.0));
    idle(&mut e);
    idle(&mut e);
    assert!(zoom(&e) > small, "fitted again, larger");
    keys(&mut e, &[Key::LeftShift], Key::Num1);
    e.set_viewport(Rect::new(0.0, 0.0, 1100.0, 700.0));
    idle(&mut e);
    idle(&mut e);
    assert_eq!(zoom(&e), 1.0, "a set zoom stays");
}

#[test]
fn f_frames_the_selection() {
    let mut e = editor();
    let at = camera(&e).world_to_screen(Vec2::new(110.0, 70.0));
    click(&mut e, at);
    assert!(app(&e).selected.is_some());
    keys(&mut e, &[], Key::F);
    let cam = camera(&e);
    let area = app(&e).layout.preview();
    let centre = cam.world_to_screen(Vec2::new(100.0, 60.0));
    let middle = Vec2::new(area.x + area.w / 2.0, area.y + area.h / 2.0);
    assert!(close(centre, middle), "{centre} vs {middle}");
    assert_eq!(zoom(&e), 8.0, "a small box is framed at the cap");
}

#[test]
fn the_game_tab_stays_fitted_whatever_the_edit_view_shows() {
    let mut e = editor();
    keys(&mut e, &[Key::LeftShift], Key::Num1);
    keys(&mut e, &[command()], Key::Equal);
    let layout = app(&e).layout;
    let game = game_camera(Some(VIEWPORT), &layout);
    assert_eq!(game.zoom, 1.0, "the game is never enlarged");
    keys(&mut e, &[], Key::F5);
    assert!(app(&e).is_playing());
    assert!(
        !e.tree.get(bar(&e).panel).unwrap().visible(),
        "no zoom control over the game"
    );
}

#[test]
fn the_keys_are_a_text_fields_while_it_has_them() {
    let mut e = editor();
    let at = camera(&e).world_to_screen(Vec2::new(100.0, 60.0));
    click(&mut e, at);
    keys(&mut e, &[], Key::F2);
    let before = view(&e);
    keys(&mut e, &[Key::LeftShift], Key::Num1);
    keys(&mut e, &[], Key::F);
    assert_eq!(view(&e), before, "typed into the name field");
}
