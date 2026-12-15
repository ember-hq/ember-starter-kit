//! ADR-055: the tile brush on `Document`. A stroke paints cells
//! of a `TileMap` and becomes one undoable `SetProperty` on its `rows`;
//! the map's tile set is read from the scene's folder or one above it.

mod nodes;

use ember_core::ClassDB;
use ember_editor::{Command, Document, EditorError};
use ember_scene::{ClassDbNodes, NodeId, TileMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// A 4 x 3 board of walls around two floor cells, and its tile set.
pub const TILES: &str = include_str!("fixtures/brush/tiles.etileset");
pub const BOARD: &str = include_str!("fixtures/brush/board.escene");

/// `dir/tiles.etileset` and `dir/levels/board.escene`: the set sits one
/// folder above the scene, as Moon Gate's does.
fn fixture() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-brush-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("levels")).unwrap();
    std::fs::write(dir.join("tiles.etileset"), TILES).unwrap();
    let path = dir.join("levels/board.escene");
    std::fs::write(&path, BOARD).unwrap();
    path
}

fn classes() -> ClassDB {
    let mut db = nodes::classes();
    db.register_node::<TileMap>();
    db
}

fn open() -> (Document, NodeId) {
    let doc = Document::open(fixture(), classes()).unwrap();
    let board = doc.find("Board").unwrap();
    (doc, board)
}

fn rows(doc: &Document, map: NodeId) -> Vec<String> {
    doc.tile_map(map).unwrap().rows()
}

#[test]
fn the_fixture_saves_unchanged() {
    let path = fixture();
    let mut doc = Document::open(&path, classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), BOARD);
}

#[test]
fn the_tile_set_is_found_above_the_scene() {
    let (doc, board) = open();
    let set = doc.tile_map(board).unwrap().tile_set().expect("resolved");
    assert_eq!(set.tiles.len(), 2);
    assert_eq!(set.tile('.').unwrap().name, "floor");
    assert_eq!(doc.tile_maps(), [board]);
    assert!(!doc.is_dirty(), "resolving a set is not an edit");
}

#[test]
fn a_stroke_is_one_undo_step() {
    let (mut doc, board) = open();
    for (c, r) in [(1, 0), (2, 0), (2, 0)] {
        doc.paint_cell(board, c, r, Some('.')).unwrap();
    }
    assert!(doc.is_painting());
    assert_eq!(rows(&doc, board), ["#..#", "#..#", "####"], "painted live");
    assert!(doc.end_stroke());
    assert!(!doc.is_painting());
    assert_eq!(doc.undo_stack().len(), 1);
    assert!(matches!(
        doc.undo_stack()[0],
        Command::SetProperty { key: "rows", .. }
    ));
    assert!(doc.is_dirty());
    doc.undo().unwrap();
    assert_eq!(rows(&doc, board), ["####", "#..#", "####"]);
    assert!(!doc.is_dirty());
    doc.redo().unwrap();
    assert_eq!(rows(&doc, board), ["#..#", "#..#", "####"]);
}

#[test]
fn paint_erase_and_pick() {
    let (mut doc, board) = open();
    assert!(doc.paint(board, &[(0, 1), (3, 1)], Some('.')).unwrap());
    assert!(doc.paint(board, &[(1, 1)], None).unwrap());
    assert_eq!(rows(&doc, board), ["####", ". ..", "####"]);
    assert_eq!(doc.pick_cell(board, 0, 0), Some('#'));
    assert_eq!(doc.pick_cell(board, 1, 1), None, "erased");
    assert_eq!(doc.pick_cell(board, 9, 9), None, "outside");
    assert_eq!(doc.undo_stack().len(), 2);
}

#[test]
fn no_change_pushes_nothing() {
    let (mut doc, board) = open();
    assert!(
        !doc.paint(board, &[(0, 0)], Some('#')).unwrap(),
        "same tile"
    );
    assert!(
        !doc.paint(board, &[(4, 0), (0, 7)], Some('.')).unwrap(),
        "outside"
    );
    assert!(!doc.can_undo());
    assert!(!doc.is_dirty());
}

#[test]
fn unknown_tiles_and_other_nodes_are_refused() {
    let (mut doc, board) = open();
    assert_eq!(
        doc.paint(board, &[(1, 1)], Some('x')),
        Err(EditorError::UnknownTile('x'))
    );
    assert_eq!(
        doc.paint_cell(doc.root(), 0, 0, Some('#')),
        Err(EditorError::NotATileMap)
    );
    assert_eq!(rows(&doc, board), ["####", "#..#", "####"]);
    assert!(!doc.can_undo());
}

#[test]
fn other_edits_close_the_open_stroke_first() {
    let (mut doc, board) = open();
    doc.paint_cell(board, 1, 1, Some('#')).unwrap();
    doc.set_property_text(board, "position", "8, 8").unwrap();
    assert_eq!(doc.undo_stack().len(), 2, "stroke, then position");
    doc.paint_cell(board, 2, 1, Some('#')).unwrap();
    doc.undo().unwrap(); // closes the stroke, then undoes it
    assert_eq!(rows(&doc, board), ["####", "##.#", "####"]);
    assert_eq!(doc.undo_stack().len(), 2);
}

#[test]
fn save_writes_the_rows_and_reopens() {
    let path = fixture();
    let mut doc = Document::open(&path, classes()).unwrap();
    let board = doc.find("Board").unwrap();
    doc.paint_cell(board, 1, 0, Some('.')).unwrap();
    doc.save().unwrap(); // closes the stroke
    assert!(!doc.is_dirty());
    assert_eq!(doc.undo_stack().len(), 1);
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        BOARD.replacen("String(\"####\"),", "String(\"#.##\"),", 1)
    );
    let again = Document::open(&path, classes()).unwrap();
    let board = again.find("Board").unwrap();
    assert_eq!(rows(&again, board), ["#.##", "#..#", "####"]);
}

#[test]
fn without_a_tile_set_any_printable_symbol_paints() {
    let path = fixture();
    std::fs::remove_file(
        path.parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tiles.etileset"),
    )
    .unwrap();
    let mut doc = Document::open(&path, classes()).unwrap();
    let board = doc.find("Board").unwrap();
    assert!(doc.tile_map(board).unwrap().tile_set().is_none());
    assert!(doc.paint(board, &[(1, 1)], Some('x')).unwrap());
    assert_eq!(
        doc.paint(board, &[(1, 1)], Some(' ')),
        Err(EditorError::UnknownTile(' ')),
        "a space is the empty cell: erase with None"
    );
}
