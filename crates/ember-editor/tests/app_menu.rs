//! The menu bar (ADR-061): dropdowns that run editor commands, the
//! scrim that keeps a click outside from reaching the panels, Escape,
//! and the F2 shortcut (Ctrl+A is in `app_add_node.rs`).

mod nodes;

use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, Inspector, MenuBar, Outline, UnsavedAlert, build_tree, panel};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-menu-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/player.escene");
    let path = dir.join("player.escene");
    std::fs::copy(fixture, &path).unwrap();
    path
}

fn editor_at(path: &PathBuf) -> Editor {
    let doc = Document::open(path, nodes::classes()).unwrap();
    let mut e = SceneLoop::new(
        build_tree(doc),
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

fn idle(e: &mut Editor) -> bool {
    step(e, Input::default())
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn widget<T: 'static>(e: &Editor, id: NodeId) -> &T {
    e.tree
        .get(id)
        .unwrap()
        .as_any()
        .downcast_ref::<T>()
        .unwrap()
}

fn click_button(e: &mut Editor, id: NodeId) -> bool {
    let r = widget::<Button>(e, id).rect();
    let pos = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_left_released: true,
            ..Input::default()
        },
    );
    idle(e)
}

/// Press `key` with `held` down.
fn chord(e: &mut Editor, held: &[Key], key: Key) -> bool {
    let mut down = held.to_vec();
    down.push(key);
    let running = step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: down,
            ..Input::default()
        },
    );
    running && idle(e)
}

fn outline_names(e: &Editor) -> Vec<String> {
    app(e).doc.outline().into_iter().map(|r| r.name).collect()
}

/// Click the outline row of `name` (after the outline was rebuilt).
fn select(e: &mut Editor, name: &str) {
    let rows = app(e).doc.outline();
    let i = rows.iter().position(|r| r.name == name).unwrap();
    let button = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    click_button(e, button);
    assert_eq!(app(e).selected, Some(rows[i].id));
}

fn menu(e: &Editor) -> MenuBar {
    panel::<MenuBar>(&e.tree).unwrap().clone()
}

/// The item `text` of menu `title`.
fn item(e: &Editor, title: &str, text: &str) -> NodeId {
    let m = menu(e);
    let menu = m.menus.iter().find(|m| m.title == title).unwrap();
    *menu
        .items
        .iter()
        .map(|(b, _)| b)
        .find(|&&b| widget::<Button>(e, b).text == text)
        .unwrap()
}

fn open_menu(e: &mut Editor, title: &str) {
    let m = menu(e);
    let i = m.menus.iter().position(|m| m.title == title).unwrap();
    click_button(e, m.menus[i].button);
    assert_eq!(menu(e).open, Some(i), "{title} is open");
    assert!(e.tree.get(m.menus[i].panel).unwrap().visible());
}

fn focused(e: &Editor) -> Option<NodeId> {
    let p = app(e).panels().unwrap();
    widget::<UiRoot>(e, p.ui_root).focused()
}

#[test]
fn a_menu_item_runs_its_command_and_closes_the_menu() {
    let mut e = editor_at(&scratch());
    select(&mut e, "Hitbox");
    open_menu(&mut e, "Edit");
    let delete = item(&e, "Edit", "Delete");
    assert!(!widget::<Button>(&e, delete).is_disabled());
    click_button(&mut e, delete);
    assert_eq!(outline_names(&e), ["Player", "Sprite", "Gun"]);
    assert_eq!(menu(&e).open, None);
    open_menu(&mut e, "Edit");
    let undo = item(&e, "Edit", "Undo");
    click_button(&mut e, undo);
    assert_eq!(outline_names(&e), ["Player", "Sprite", "Gun", "Hitbox"]);
}

#[test]
fn items_follow_the_document_state() {
    let mut e = editor_at(&scratch());
    let disabled = |e: &Editor, t, i| widget::<Button>(e, item(e, t, i)).is_disabled();
    assert!(disabled(&e, "Edit", "Undo"), "nothing to undo");
    assert!(disabled(&e, "Edit", "Delete"), "nothing selected");
    assert!(disabled(&e, "Tools", "Paint"), "no map selected");
    assert!(!disabled(&e, "Run", "Play"));
    select(&mut e, "Hitbox");
    assert!(!disabled(&e, "Edit", "Delete"));
}

#[test]
fn a_click_outside_closes_the_menu_without_reaching_the_panels() {
    let mut e = editor_at(&scratch());
    // Run's dropdown is short: the row is under the scrim, not an item.
    open_menu(&mut e, "Run");
    // The Hitbox row is under the scrim: the click only closes the menu.
    let rows = app(&e).doc.outline();
    let i = rows.iter().position(|r| r.name == "Hitbox").unwrap();
    let row = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    click_button(&mut e, row);
    assert_eq!(menu(&e).open, None);
    assert_eq!(app(&e).selected, None, "the row was not clicked");
    let scrim = menu(&e).scrim;
    assert!(!e.tree.get(scrim).unwrap().visible());
}

#[test]
fn escape_closes_an_open_menu_and_never_quits() {
    let mut e = editor_at(&scratch());
    open_menu(&mut e, "Node");
    assert!(chord(&mut e, &[], Key::Escape), "still running");
    assert_eq!(menu(&e).open, None);
    assert!(chord(&mut e, &[], Key::Escape), "Escape never quits");
}

#[test]
fn command_q_quits_a_clean_document() {
    let mut e = editor_at(&scratch());
    assert!(!chord(&mut e, &[Key::LeftSuper], Key::Q), "Cmd+Q quits");
    let mut e = editor_at(&scratch());
    assert!(!chord(&mut e, &[Key::LeftControl], Key::Q), "Ctrl+Q quits");
}

#[test]
fn the_file_menu_rows_and_separators_fill_the_dropdown() {
    let mut e = editor_at(&scratch());
    open_menu(&mut e, "File");
    let m = menu(&e);
    let panel = m.menus[0].panel;
    let pr = e
        .tree
        .get(panel)
        .and_then(|n| n.as_any().downcast_ref::<Panel>())
        .unwrap()
        .rect();
    for &(b, _) in &m.menus[0].items {
        let r = e
            .tree
            .get(b)
            .and_then(|n| n.as_any().downcast_ref::<Button>())
            .unwrap()
            .rect();
        assert!(
            (r.x + r.w - (pr.x + pr.w - 4.0)).abs() < 0.5,
            "a row ends at the dropdown's padding: {r:?} in {pr:?}"
        );
    }
}

#[test]
fn file_quit_asks_first_with_unsaved_changes() {
    let mut e = editor_at(&scratch());
    select(&mut e, "Hitbox");
    chord(&mut e, &[], Key::Delete);
    open_menu(&mut e, "File");
    let quit = item(&e, "File", "Quit");
    assert!(click_button(&mut e, quit));
    let dialog = panel::<UnsavedAlert>(&e.tree).unwrap().alert.scrim;
    assert!(e.tree.get(dialog).unwrap().visible(), "the alert asks");
    let cancel = panel::<UnsavedAlert>(&e.tree).unwrap().alert.cancel;
    assert!(click_button(&mut e, cancel));
    assert!(!e.tree.get(dialog).unwrap().visible());
}

#[test]
fn f2_puts_the_keyboard_in_the_name_field() {
    let mut e = editor_at(&scratch());
    select(&mut e, "Gun");
    chord(&mut e, &[], Key::F2);
    let field = panel::<Inspector>(&e.tree).unwrap().name_input;
    assert_eq!(focused(&e), Some(field));
}

#[test]
fn the_menu_strip_names_the_file_and_marks_it_dirty() {
    let mut e = editor_at(&scratch());
    let file = menu(&e).file;
    assert_eq!(widget::<Label>(&e, file).text, "player.escene");
    select(&mut e, "Hitbox");
    chord(&mut e, &[], Key::Delete);
    assert_eq!(widget::<Label>(&e, file).text, "player.escene ●");
}
