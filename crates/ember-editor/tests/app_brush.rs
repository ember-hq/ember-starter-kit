//! ADR-055 in the editor window, headless: with a `TileMap`
//! selected, the palette shows its tiles, a drag on the preview paints
//! one stroke (one undo step), right-drag erases, Pick picks, and
//! Escape turns the brush off before it means quit.

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::app::{
    EditorApp, EditorLayout, Outline, Palette, Tool, build_tree, palette_rect, panel,
    preview_camera,
};
use ember_editor::{Document, nodes};
use ember_input::{Input, InputSink, Key};
use ember_scene::{ClassDbNodes, NodeId, SceneLoop, TileMap};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const TILES: &str = include_str!("fixtures/brush/tiles.etileset");
const BOARD: &str = include_str!("fixtures/brush/board.escene");
/// The board's cells are 16 units, from the scene origin.
const CELL: f32 = 16.0;

fn document() -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-brush-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tiles.etileset"), TILES).unwrap();
    let path = dir.join("board.escene");
    std::fs::write(&path, BOARD).unwrap();
    let mut classes: ClassDB = nodes::classes();
    classes.register_node::<TileMap>();
    Document::open(path, classes).unwrap()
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
    idle(&mut e);
    e
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn board(e: &Editor) -> NodeId {
    app(e).doc.find("Board").unwrap()
}

fn rows(e: &Editor) -> Vec<String> {
    app(e).doc.tile_map(board(e)).unwrap().rows()
}

fn palette(e: &Editor) -> Palette {
    panel::<Palette>(&e.tree).unwrap().clone()
}

/// The window point at the centre of cell `(col, row)`.
fn cell(col: usize, row: usize) -> Vec2 {
    let world = Vec2::new((col as f32 + 0.5) * CELL, (row as f32 + 0.5) * CELL);
    preview_camera(None, &EditorLayout::default()).world_to_screen(world)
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
    idle(e);
    running
}

fn click_at(e: &mut Editor, pos: Vec2) {
    drag(e, &[pos], false);
}

fn click_button(e: &mut Editor, id: NodeId) {
    let r = e
        .tree
        .get(id)
        .unwrap()
        .as_any()
        .downcast_ref::<Button>()
        .unwrap()
        .rect();
    click_at(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
    idle(e);
}

/// Press at the first point, move through the rest, release at the last.
fn drag(e: &mut Editor, path: &[Vec2], right: bool) {
    for (i, &pos) in path.iter().enumerate() {
        let first = i == 0;
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: first && !right,
                mouse_left_down: !right,
                mouse_right_pressed: first && right,
                mouse_right_down: right,
                ..Input::default()
            },
        );
    }
    let last = *path.last().unwrap();
    step(
        e,
        Input {
            mouse_pos: last,
            mouse_left_released: !right,
            mouse_right_released: right,
            ..Input::default()
        },
    );
    idle(e);
    idle(e);
}

fn select_board(e: &mut Editor) {
    let rows = app(e).doc.outline();
    let i = rows.iter().position(|r| r.name == "Board").unwrap();
    let button = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    click_button(e, button);
    assert_eq!(app(e).selected, Some(board(e)));
}

#[test]
fn the_palette_shows_while_a_map_is_selected() {
    let mut e = editor();
    let p = palette(&e);
    assert!(!p.is_open(&e.tree), "nothing selected");
    select_board(&mut e);
    let p = palette(&e);
    assert!(p.is_open(&e.tree));
    let symbols: Vec<char> = p.tiles.iter().map(|t| t.1).collect();
    assert_eq!(symbols, ['#', '.']);
    assert_eq!(app(&e).tile, Some('#'), "first tile by default");
    assert_eq!(app(&e).tool, Tool::Select);
    let button = |e: &Editor, id| {
        let b = e
            .tree
            .get(id)
            .unwrap()
            .as_any()
            .downcast_ref::<Button>()
            .unwrap();
        (b.text.clone(), b.selected)
    };
    assert_eq!(button(&e, p.tiles[0].0), ("#  wall".to_string(), true));
    assert_eq!(button(&e, p.tiles[1].0), (".  floor".to_string(), false));
}

#[test]
fn a_drag_paints_one_stroke() {
    let mut e = editor();
    select_board(&mut e);
    let floor = palette(&e).tiles[1].0;
    click_button(&mut e, floor); // picks `.` and the Paint tool
    assert_eq!((app(&e).tool, app(&e).tile), (Tool::Paint, Some('.')));
    // From (0, 0) straight to (3, 0): the cells between fill in.
    drag(&mut e, &[cell(0, 0), cell(3, 0)], false);
    assert_eq!(rows(&e), ["....", "#..#", "####"]);
    assert_eq!(app(&e).doc.undo_stack().len(), 1, "one stroke, one step");
    assert!(app(&e).doc.is_dirty());
    assert_eq!(
        app(&e).selected,
        Some(board(&e)),
        "painting keeps the map selected"
    );
    // Ctrl+Z undoes the whole stroke.
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Z],
            keys_down: vec![Key::LeftControl, Key::Z],
            ..Input::default()
        },
    );
    idle(&mut e);
    assert_eq!(rows(&e), ["####", "#..#", "####"]);
}

#[test]
fn right_drag_erases_and_the_erase_tool_too() {
    let mut e = editor();
    select_board(&mut e);
    press(&mut e, Key::B);
    assert_eq!(app(&e).tool, Tool::Paint);
    drag(&mut e, &[cell(0, 2)], true);
    assert_eq!(rows(&e)[2], " ###");
    press(&mut e, Key::E);
    assert_eq!(app(&e).tool, Tool::Erase);
    drag(&mut e, &[cell(3, 2)], false);
    assert_eq!(rows(&e)[2], " ## ");
    assert_eq!(app(&e).doc.undo_stack().len(), 2);
}

#[test]
fn pick_takes_the_cell_tile_then_paints() {
    let mut e = editor();
    select_board(&mut e);
    press(&mut e, Key::I);
    assert_eq!(app(&e).tool, Tool::Pick);
    click_at(&mut e, cell(1, 1));
    assert_eq!((app(&e).tool, app(&e).tile), (Tool::Paint, Some('.')));
    assert!(!app(&e).doc.is_dirty(), "picking is not an edit");
    click_at(&mut e, cell(1, 0));
    assert_eq!(rows(&e)[0], "#.##");
}

#[test]
fn escape_turns_the_brush_off_before_quitting() {
    let mut e = editor();
    select_board(&mut e);
    press(&mut e, Key::B);
    assert!(press(&mut e, Key::Escape), "still running");
    assert_eq!(app(&e).tool, Tool::Select);
    // With the brush off, a preview click selects again.
    click_at(
        &mut e,
        preview_camera(None, &EditorLayout::default()).world_to_screen(Vec2::new(300.0, 300.0)),
    );
    assert_eq!(app(&e).selected, None);
    assert!(!press(&mut e, Key::Escape), "clean document: Escape quits");
}

#[test]
fn clicks_on_the_palette_do_not_paint() {
    let mut e = editor();
    select_board(&mut e);
    press(&mut e, Key::B);
    let r = palette_rect(&EditorLayout::default());
    click_at(&mut e, Vec2::new(r.x + r.w - 4.0, r.y + r.h - 4.0));
    assert!(!app(&e).doc.is_dirty());
    assert_eq!(app(&e).selected, Some(board(&e)));
}

#[test]
fn the_hovered_cell_is_outlined() {
    let mut e = editor();
    select_board(&mut e);
    press(&mut e, Key::B);
    step(
        &mut e,
        Input {
            mouse_pos: cell(2, 1),
            ..Input::default()
        },
    );
    assert_eq!(app(&e).hover, Some((board(&e), (2, 1))));
    e.rendering_mut().clear_calls();
    e.draw();
    let outlined = e.rendering().calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawRectOutline { rect, .. }
            if *rect == Rect::new(2.0 * CELL, CELL, CELL, CELL))
    });
    assert!(outlined);
}
