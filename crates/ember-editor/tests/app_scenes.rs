//! ADR-060 in the editor window, headless: the scene picker (the
//! left dock's Scenes tab, opened by the toolbar's Open, File > Open
//! Scene… or Ctrl+O) lists the game's scenes, opens one (asking first
//! when the document is dirty), and places one as an instance with a
//! click in the preview, snapped to the map's cells.

mod nodes;

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::app::{
    DockTab, EditorApp, EditorLayout, Outline, Toolbar, build_tree, panel, preview_camera,
};
use ember_editor::{Document, default_scene_root, list_scenes};
use ember_input::{Input, InputSink, Key};
use ember_scene::{ClassDbNodes, NodeId, SceneLoop, TileMap};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const YARD: &str = include_str!("fixtures/instances/levels/yard.escene");
const CRATE: &str = include_str!("fixtures/instances/pieces/crate.escene");
const CELL: f32 = 16.0;

/// `scenes/levels/yard.escene` and `scenes/pieces/crate.escene`.
fn scene_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir()
        .join(format!(
            "ember-editor-app-scenes-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ))
        .join("scenes");
    std::fs::create_dir_all(dir.join("levels")).unwrap();
    std::fs::create_dir_all(dir.join("pieces")).unwrap();
    std::fs::write(dir.join("levels/yard.escene"), YARD).unwrap();
    std::fs::write(dir.join("pieces/crate.escene"), CRATE).unwrap();
    dir
}

fn classes() -> ClassDB {
    let mut db = nodes::classes();
    db.register_node::<TileMap>();
    db
}

fn editor() -> (Editor, PathBuf) {
    let dir = scene_dir();
    let doc = Document::open_with(
        dir.join("levels/yard.escene"),
        classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut e = SceneLoop::new(
        build_tree(doc),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    (e, dir)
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

fn outline(e: &Editor) -> Outline {
    panel::<Outline>(&e.tree).unwrap().clone()
}

fn toolbar(e: &Editor) -> Toolbar {
    panel::<Toolbar>(&e.tree).unwrap().clone()
}

fn press(e: &mut Editor, keys: &[Key]) -> bool {
    let running = step(
        e,
        Input {
            keys_pressed: keys.to_vec(),
            keys_down: keys.to_vec(),
            ..Input::default()
        },
    );
    idle(e) && running
}

fn click_at(e: &mut Editor, pos: Vec2) {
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
}

fn click_button(e: &mut Editor, id: NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    click_at(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    idle(e);
}

/// Select `scene` in the Project tab, then click its Open (or Place).
fn pick(e: &mut Editor, scene: &str, place: bool) {
    let open = toolbar(e).open;
    click_button(e, open);
    assert_eq!(outline(e).tab, DockTab::Project);
    let row = row(e, scene);
    click_button(e, row);
    let p = outline(e).project;
    assert_eq!(p.selected.as_deref(), Some(scene));
    click_button(e, if place { p.place } else { p.open });
}

/// The Project tab's row for `rel`.
fn row(e: &Editor, rel: &str) -> NodeId {
    let p = outline(e).project;
    p.rows.iter().find(|(_, f)| f.rel == rel).unwrap().0
}

/// The Project tab's scene rows, in order.
fn scene_rows(e: &Editor) -> Vec<String> {
    outline(e)
        .project
        .rows
        .iter()
        .filter(|(_, f)| f.rel.ends_with(".escene"))
        .map(|(_, f)| f.rel.clone())
        .collect()
}

fn dialog_open(e: &Editor) -> bool {
    toolbar(e).popup_open(&e.tree)
}

fn opened(e: &Editor) -> Option<String> {
    app(e).current_scene()
}

/// The window point at the centre of cell `(col, row)` of the yard's board.
fn cell(col: usize, row: usize) -> Vec2 {
    let world = Vec2::new((col as f32 + 0.5) * CELL, (row as f32 + 0.5) * CELL);
    preview_camera(None, &EditorLayout::default()).world_to_screen(world)
}

/// Make the document dirty: rename the board through the document.
fn dirty(e: &mut Editor) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let board = app.doc.find("Board").unwrap();
    app.doc.rename_node(board, "Floor").unwrap();
    assert!(app.doc.is_dirty());
    idle(e);
}

#[test]
fn the_picker_lists_the_scenes() {
    let (mut e, dir) = editor();
    let expected = ["levels/yard.escene", "pieces/crate.escene"];
    assert_eq!(app(&e).scenes, expected);
    assert_eq!(list_scenes(&dir), expected);
    assert!(list_scenes(&dir.join("missing")).is_empty());
    assert_eq!(default_scene_root(&dir.join("levels/yard.escene")), dir);
    assert_eq!(default_scene_root(Path::new("x/a.escene")), Path::new("x"));
    assert_eq!(opened(&e).as_deref(), Some("levels/yard.escene"));

    // The dock's Project tab lists the folder, the open scene marked.
    let o = outline(&e);
    assert_eq!(scene_rows(&e), expected);
    let marked =
        |e: &Editor, rel: &str| e.tree.get_as::<Button>(row(e, rel)).unwrap().hint == "● open";
    assert!(marked(&e, expected[0]) && !marked(&e, expected[1]));
    // Ctrl+O and the toolbar's Open show it.
    assert_eq!(o.tab, DockTab::Scene);
    assert!(press(&mut e, &[Key::LeftControl, Key::O]));
    assert_eq!(outline(&e).tab, DockTab::Project);

    // A clean switch opens at once; the outline and picker follow.
    pick(&mut e, "pieces/crate.escene", false);
    assert!(!dialog_open(&e));
    assert_eq!(opened(&e).as_deref(), Some("pieces/crate.escene"));
    assert_eq!(app(&e).doc.outline()[0].name, "Crate");
    assert_eq!(app(&e).selected, None);
    assert_eq!(outline(&e).tab, DockTab::Scene);
    assert!(
        app(&e).status.contains("crate.escene"),
        "{}",
        app(&e).status
    );
    assert!(marked(&e, expected[1]) && !marked(&e, expected[0]));
}

#[test]
fn a_dirty_switch_prompts() {
    let (mut e, dir) = editor();
    dirty(&mut e);
    pick(&mut e, "pieces/crate.escene", false);
    assert!(dialog_open(&e), "asks first");
    assert_eq!(opened(&e).as_deref(), Some("levels/yard.escene"));
    let save_label = |e: &Editor| {
        e.tree
            .get_as::<Button>(toolbar(e).save_quit)
            .unwrap()
            .text
            .clone()
    };
    assert_eq!(save_label(&e), "Save and open");

    // Cancel: nothing changes.
    let b = toolbar(&e).cancel_quit;
    click_button(&mut e, b);
    assert!(!dialog_open(&e));
    assert!(app(&e).doc.is_dirty());
    assert_eq!(opened(&e).as_deref(), Some("levels/yard.escene"));

    // Don't save: the other scene opens, the file is as it was.
    pick(&mut e, "pieces/crate.escene", false);
    let b = toolbar(&e).discard_quit;
    click_button(&mut e, b);
    assert!(!dialog_open(&e));
    assert_eq!(opened(&e).as_deref(), Some("pieces/crate.escene"));
    assert!(!app(&e).doc.is_dirty());
    assert_eq!(
        std::fs::read_to_string(dir.join("levels/yard.escene")).unwrap(),
        YARD
    );
    assert!(e.tree.root().is_some(), "the editor keeps running");

    // Save and open: the edit is written, then the other scene opens.
    pick(&mut e, "levels/yard.escene", false);
    assert_eq!(opened(&e).as_deref(), Some("levels/yard.escene"));
    dirty(&mut e);
    pick(&mut e, "pieces/crate.escene", false);
    let b = toolbar(&e).save_quit;
    click_button(&mut e, b);
    assert_eq!(opened(&e).as_deref(), Some("pieces/crate.escene"));
    let saved = std::fs::read_to_string(dir.join("levels/yard.escene")).unwrap();
    assert!(saved.contains("name: \"Floor\""), "{saved}");

    // Quitting afterwards asks about quitting again.
    dirty_crate(&mut e);
    assert!(press(&mut e, &[Key::Escape]));
    assert!(dialog_open(&e));
    assert_eq!(save_label(&e), "Save and quit");
}

fn dirty_crate(e: &mut Editor) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let r = app.doc.root();
    app.doc.set_property_text(r, "size", "8, 8").unwrap();
    idle(e);
}

#[test]
fn a_click_places_an_instance_snapped_to_the_cell() {
    let (mut e, dir) = editor();
    let before = app(&e).doc.outline().len();
    pick(&mut e, "pieces/crate.escene", true);
    assert_eq!(app(&e).placing.as_deref(), Some("pieces/crate.escene"));
    // Hovering outlines the cell under the pointer.
    step(
        &mut e,
        Input {
            mouse_pos: cell(3, 1),
            ..Input::default()
        },
    );
    let board = app(&e).doc.find("Board").unwrap();
    assert_eq!(app(&e).hover, Some((board, (3, 1))));

    // A little off the cell's centre still lands on its top-left.
    click_at(&mut e, cell(3, 1) + Vec2::new(5.0, -4.0));
    idle(&mut e);
    let doc = &app(&e).doc;
    let placed = app(&e).selected.unwrap();
    assert_eq!(doc.instance_of(placed), Some("pieces/crate.escene"));
    assert_eq!(doc.tree().get(placed).unwrap().name(), "Crate2");
    assert_eq!(doc.property_text(placed, "position").unwrap(), "48.0, 16.0");
    assert_eq!(doc.outline().len(), before + 2, "the crate and its lid");
    assert_eq!(app(&e).placing, None, "one click, one instance");

    // Ctrl+Z takes it away, Ctrl+Y puts it back.
    assert!(press(&mut e, &[Key::LeftControl, Key::Z]));
    assert!(!app(&e).doc.is_live(placed));
    assert!(press(&mut e, &[Key::LeftControl, Key::Y]));
    assert!(app(&e).doc.is_live(placed));
    assert!(press(&mut e, &[Key::LeftControl, Key::S]));
    let saved = std::fs::read_to_string(dir.join("levels/yard.escene")).unwrap();
    assert!(saved.contains("name: \"Crate2\""), "{saved}");
    assert_eq!(saved.matches("instance:").count(), 3);

    // Off the map the position is the point itself.
    pick(&mut e, "pieces/crate.escene", true);
    let world = Vec2::new(200.0, 120.0);
    click_at(
        &mut e,
        preview_camera(None, &EditorLayout::default()).world_to_screen(world),
    );
    idle(&mut e);
    let placed = app(&e).selected.unwrap();
    assert_eq!(
        app(&e).doc.property_text(placed, "position").unwrap(),
        "200.0, 120.0"
    );
}

#[test]
fn escape_cancels_placing_before_it_means_quit() {
    let (mut e, _) = editor();
    pick(&mut e, "pieces/crate.escene", true);
    assert!(app(&e).placing.is_some());
    assert!(press(&mut e, &[Key::Escape]), "still running");
    assert_eq!(app(&e).placing, None);
    assert!(!app(&e).doc.can_undo());
    // Clicking a node inside an instance selects the instance root.
    let crate_ = app(&e).doc.find("Crate").unwrap();
    click_at(&mut e, cell(1, 1));
    idle(&mut e);
    assert_eq!(app(&e).selected, Some(crate_));
    // Then Escape quits (nothing to save).
    assert!(!press(&mut e, &[Key::Escape]));
}

#[test]
fn locked_rows_are_greyed_in_the_outline() {
    let (e, _) = editor();
    let doc = &app(&e).doc;
    let lid = doc.find("Crate/Lid").unwrap();
    let crate_ = doc.find("Crate").unwrap();
    let o = outline(&e);
    let button = |id| {
        let (b, _) = o.rows.iter().find(|(_, n)| *n == id).unwrap();
        e.tree.get_as::<Button>(*b).unwrap()
    };
    assert!(button(lid).is_disabled());
    assert!(!button(crate_).is_disabled());
    assert_eq!(button(crate_).hint, "crate.escene");
}

#[test]
fn the_editor_config_finds_the_scene_folder() {
    let c = ember_editor::EditorConfig::new(classes(), "games/x/scenes/levels/1-01.escene");
    assert_eq!(c.scene_root(), PathBuf::from("games/x/scenes"));
    let c = c.with_scene_root("elsewhere");
    assert_eq!(c.scene_root(), PathBuf::from("elsewhere"));
}
