//! The editor window, headless (session 6.2): select a node in the
//! outline, edit `size` in the inspector, see the preview, save.

mod nodes;

use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorLayout, Inspector, Outline, Toolbar, build_tree, panel};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

/// The fixture, copied so saving does not touch the repo.
fn document() -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/player.escene");
    let path = dir.join("player.escene");
    std::fs::copy(fixture, &path).unwrap();
    Document::open(path, nodes::classes()).unwrap()
}

fn editor() -> Editor {
    let mut e = SceneLoop::new(
        build_tree(document()),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    step(&mut e, Input::default());
    e
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree
        .get(root)
        .unwrap()
        .as_any()
        .downcast_ref::<EditorApp>()
        .unwrap()
}

fn widget<T: 'static>(e: &Editor, id: NodeId) -> &T {
    e.tree
        .get(id)
        .unwrap()
        .as_any()
        .downcast_ref::<T>()
        .unwrap()
}

fn widget_mut<T: 'static>(e: &mut Editor, id: NodeId) -> &mut T {
    e.tree
        .get_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<T>()
        .unwrap()
}

fn label(e: &Editor, id: NodeId) -> String {
    widget::<Label>(e, id).text.clone()
}

fn click_rect(e: &mut Editor, r: Rect) {
    let pos = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let press = Input {
        mouse_pos: pos,
        mouse_left_pressed: true,
        mouse_left_down: true,
        ..Input::default()
    };
    let release = Input {
        mouse_pos: pos,
        mouse_left_released: true,
        ..Input::default()
    };
    step(e, press);
    step(e, release);
    step(e, Input::default()); // intents apply on the next process
    step(e, Input::default()); // rows spawned then are laid out on the next
}

fn click_button(e: &mut Editor, id: NodeId) {
    let r = widget::<Button>(e, id).rect();
    click_rect(e, r);
}

fn press(e: &mut Editor, key: Key) -> bool {
    let running = step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Input::default()
        },
    );
    step(e, Input::default());
    running
}

/// The outline button of the scene node called `name`.
fn outline_button(e: &Editor, name: &str) -> NodeId {
    let rows = app(e).doc.outline();
    let i = rows.iter().position(|r| r.name == name).unwrap();
    panel::<Outline>(&e.tree).unwrap().rows[i].0
}

/// The text fields of the inspector row showing `key` (a `Vec2`
/// has two).
fn row(e: &Editor, key: &str) -> Vec<NodeId> {
    let fields = panel::<Inspector>(&e.tree).unwrap().fields(key);
    assert!(!fields.is_empty(), "no row for {key}");
    fields
}

fn texts(e: &Editor, key: &str) -> Vec<String> {
    row(e, key)
        .iter()
        .map(|&f| widget::<TextInput>(e, f).text().to_string())
        .collect()
}

fn select_sprite(e: &mut Editor) {
    let b = outline_button(e, "Sprite");
    click_button(e, b);
}

/// Type `text` into part `part` of the property row `key` and press Enter.
fn edit(e: &mut Editor, key: &str, part: usize, text: &str) {
    let input = row(e, key)[part];
    let r = widget::<TextInput>(e, input).rect();
    click_rect(e, r); // focus
    widget_mut::<TextInput>(e, input).set_text(text);
    press(e, Key::Enter);
}

fn drawn_sizes(e: &Editor) -> Vec<Vec2> {
    e.rendering()
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRect { rect, .. } => Some(Vec2::new(rect.w, rect.h)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_outline_lists_every_scene_node() {
    let e = editor();
    let rows = app(&e).doc.outline();
    let outline = panel::<Outline>(&e.tree).unwrap();
    assert_eq!(outline.rows.len(), rows.len());
    for (&(button, _), row) in outline.rows.iter().zip(&rows) {
        assert!(widget::<Button>(&e, button).text.ends_with(&row.name));
    }
    let header = panel::<Inspector>(&e.tree).unwrap().header;
    assert_eq!(label(&e, header), "No node selected");
}

#[test]
fn clicking_a_node_fills_the_inspector() {
    let mut e = editor();
    select_sprite(&mut e);
    let i = panel::<Inspector>(&e.tree).unwrap();
    let (header, chip) = (i.header, i.script_chip);
    assert_eq!(label(&e, header), "Block");
    assert_eq!(widget::<Button>(&e, chip).text, "No script");
    assert_eq!(texts(&e, "size"), ["32", "32"]);
    let _texture = row(&e, "texture");
    let b = outline_button(&e, "Sprite");
    assert!(widget::<Button>(&e, b).selected, "the row is highlighted");
}

#[test]
fn editing_size_updates_the_document_and_the_preview() {
    let mut e = editor();
    select_sprite(&mut e);
    edit(&mut e, "size", 0, "64");
    edit(&mut e, "size", 1, "64");
    let a = app(&e);
    assert!(a.doc.is_dirty());
    assert!(a.status.contains("size = 64.0, 64.0"), "{}", a.status);
    assert_eq!(texts(&e, "size"), ["64", "64"]);
    assert!(drawn_sizes(&e).contains(&Vec2::new(64.0, 64.0)));
    let save = panel::<Toolbar>(&e.tree).unwrap().save;
    assert_eq!(widget::<Button>(&e, save).text, "Save ●");
}

#[test]
fn a_bad_value_is_reported_and_the_field_restored() {
    let mut e = editor();
    select_sprite(&mut e);
    edit(&mut e, "size", 0, "huge");
    assert!(!app(&e).doc.is_dirty());
    assert!(app(&e).status.contains("a number"), "{}", app(&e).status);
    assert_eq!(texts(&e, "size"), ["32", "32"]);
}

#[test]
fn save_writes_the_edit_and_clears_dirty() {
    let mut e = editor();
    select_sprite(&mut e);
    edit(&mut e, "size", 0, "64");
    edit(&mut e, "size", 1, "64");
    let save = panel::<Toolbar>(&e.tree).unwrap().save;
    click_button(&mut e, save);
    assert!(!app(&e).doc.is_dirty());
    assert!(app(&e).status.starts_with("Saved"), "{}", app(&e).status);
    let path = app(&e).doc.path().unwrap().to_path_buf();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("Vec2(64.0, 64.0)"), "{text}");
}

#[test]
fn the_preview_is_clipped_to_its_area() {
    let e = editor();
    let area = EditorLayout::default().preview();
    assert!(
        e.rendering()
            .calls()
            .iter()
            .any(|c| matches!(c, RecordedCall::PushClipRect { rect, .. } if *rect == area))
    );
}

#[test]
fn quitting_asks_with_unsaved_changes_and_never_drops_them() {
    let mut e = editor();
    select_sprite(&mut e);
    edit(&mut e, "size", 0, "64");
    let quit = || Input {
        keys_pressed: vec![Key::Q],
        keys_down: vec![Key::LeftSuper, Key::Q],
        ..Input::default()
    };
    // Escape never quits.
    assert!(press(&mut e, Key::Escape));
    assert!(step(&mut e, Input::default()));
    assert!(!app(&e).status.contains("save them before quitting"));
    assert!(step(&mut e, quit()), "Cmd+Q only asks");
    assert!(step(&mut e, Input::default()));
    assert!(app(&e).status.contains("save them before quitting"));
    // In the alert Escape is Cancel (D7.7): the editor stays.
    assert!(press(&mut e, Key::Escape));
    assert!(step(&mut e, Input::default()));
    assert!(app(&e).doc.is_dirty());
    // Asked again, Cmd+Backspace is Don't save: it quits.
    assert!(step(&mut e, quit()));
    assert!(step(&mut e, Input::default()));
    let discard = Input {
        keys_pressed: vec![Key::Backspace],
        keys_down: vec![Key::LeftSuper, Key::Backspace],
        ..Input::default()
    };
    let running = step(&mut e, discard) && step(&mut e, Input::default());
    assert!(!running, "Don't save quits");
}

#[test]
fn the_editor_installs_its_unicode_font_as_the_default() {
    let mut e = SceneLoop::new(
        build_tree(document()),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    let calls = e.rendering().calls();
    let created = calls
        .iter()
        .find_map(|c| match c {
            RecordedCall::CreateFont(id) => Some(*id),
            _ => None,
        })
        .expect("the editor creates its font");
    assert!(calls.contains(&RecordedCall::SetDefaultFont(Some(created))));
}

#[test]
fn the_panels_follow_the_window_when_it_is_resized() {
    let mut e = SceneLoop::new(
        build_tree(document()),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    )
    .with_viewport_following_window();
    assert!(e.init());
    e.draw();
    e.resize(1600.0, 900.0);
    // One frame draws at the new size, the next lays the panels out.
    for _ in 0..3 {
        step(&mut e, Input::default());
    }
    let layout = EditorLayout::new(Vec2::new(1600.0, 900.0));
    assert_eq!(app(&e).layout, layout);
    let inspector = panel::<Inspector>(&e.tree).unwrap().panel;
    let outline = panel::<Outline>(&e.tree).unwrap().panel;
    let near = |a: Rect, b: Rect| {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
            .iter()
            .all(|d| d.abs() < 0.01)
    };
    let (i, o) = (
        widget::<Panel>(&e, inspector).rect(),
        widget::<Panel>(&e, outline).rect(),
    );
    assert!(near(i, layout.inspector()), "{i:?}");
    assert!(near(o, layout.outline()), "{o:?}");
    assert!(e.rendering().calls().iter().any(
        |c| matches!(c, RecordedCall::PushClipRect { rect, .. } if *rect == layout.preview())
    ));
}

#[test]
fn the_edit_view_shows_lights_with_their_shadows() {
    let dir = std::env::temp_dir().join(format!("ember-editor-shadows-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("room.escene");
    std::fs::write(
        &path,
        r#"(
    format: 1,
    uid: "uid://edit_view_shadows",
    nodes: [
        (name: "Room", class: "Node2D"),
        (name: "Pillar", class: "Shape2D", parent: ".", properties: {
            "position": Vec2(60.0, 40.0), "casts_shadow": Bool(true),
        }),
        (name: "Dark", class: "Darkness2D", parent: "."),
        (name: "Lamp", class: "Light2D", parent: ".", properties: {
            "position": Vec2(20.0, 40.0), "radius": Float(80.0), "shadows": Bool(true),
        }),
        (name: "Roof", class: "Occluder2D", parent: ".", properties: {
            "position": Vec2(20.0, 0.0),
            "points": Array([Vec2(-10.0, 0.0), Vec2(10.0, 0.0), Vec2(0.0, 8.0)]),
        }),
    ],
)"#,
    )
    .unwrap();
    let mut renderer = MockRenderer::new();
    renderer.grant(ember_servers::RenderFeature::Shadows);
    let mut e = SceneLoop::new(
        build_tree(Document::open(path, nodes::classes()).unwrap()),
        renderer,
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    let shadows = e
        .rendering()
        .calls()
        .iter()
        .find_map(|c| match c {
            RecordedCall::DrawLights { shadows, .. } => Some(shadows.clone()),
            _ => None,
        })
        .expect("the darkness is drawn in the edit view");
    assert_eq!(shadows.len(), 1);
    assert_eq!(shadows[0].len(), 2, "the pillar and the roof stop the lamp");
    // The game does not draw the roof (ADR-105); the edit view outlines
    // it, faint: one line per side.
    let lines = e
        .rendering()
        .calls()
        .iter()
        .filter(|c| {
            matches!(c, RecordedCall::DrawLine { color, .. }
                if *color == ember_editor::app::preview::occluder())
        })
        .count();
    assert_eq!(lines, 3, "the roof's three sides");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_status_bar_names_the_class_only_when_the_name_does_not_say_it() {
    let mut e = editor();
    select_sprite(&mut e);
    let summary = app(&e).chrome_text().summary;
    assert!(summary.starts_with("Sprite · Block · "), "{summary}");
    // The root is `Player`, of class `Player`: said once.
    let b = outline_button(&e, "Player");
    click_button(&mut e, b);
    let summary = app(&e).chrome_text().summary;
    assert!(
        summary.starts_with("Player · ") && !summary.contains("Player · Player"),
        "{summary}"
    );
}
