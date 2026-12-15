//! ADR-055 in the editor window, headless: with a `TileMap`
//! selected, the palette shows its tiles, a drag on the preview paints
//! one stroke (one undo step), right-drag erases, Pick picks, and
//! Escape turns the brush off before it means quit. The palette takes
//! its strip from the preview instead of covering the scene. With an
//! autotile rule on the map's tile set (ADR-079), the Terrain switch
//! paints and erases terrain: each cell takes the tile its neighbours
//! call for.

mod nodes;

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::Document;
use ember_editor::app::{
    EditorApp, EditorLayout, Outline, Palette, ScriptPanel, Tool, build_tree, palette_rect, panel,
    pick, preview_camera,
};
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
    document_with(BOARD, TILES)
}

fn document_with(scene: &str, tiles: &str) -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-brush-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tiles.etileset"), tiles).unwrap();
    let path = dir.join("board.escene");
    std::fs::write(&path, scene).unwrap();
    let mut classes: ClassDB = nodes::classes();
    classes.register_node::<TileMap>();
    Document::open(path, classes).unwrap()
}

fn editor() -> Editor {
    editor_with(document())
}

fn editor_with(doc: Document) -> Editor {
    let mut e = SceneLoop::new(
        build_tree(doc),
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

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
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

#[test]
fn the_palette_shrinks_the_preview_instead_of_covering_it() {
    let mut e = editor();
    let full = EditorLayout::default().preview();
    assert_eq!(app(&e).layout.preview(), full, "no map: the whole column");
    select_board(&mut e);
    let preview = app(&e).layout.preview();
    let strip = e
        .tree
        .get(palette(&e).panel)
        .unwrap()
        .as_any()
        .downcast_ref::<Panel>()
        .unwrap()
        .rect();
    assert_eq!(strip, palette_rect(&app(&e).layout));
    assert_eq!(preview.h, full.h - strip.h);
    assert_eq!(
        preview.y + preview.h,
        strip.y,
        "the palette starts where the preview ends"
    );
    // The scene is clipped to the shorter preview.
    let clip = e
        .rendering()
        .calls()
        .iter()
        .any(|c| matches!(c, RecordedCall::PushClipRect { rect, .. } if *rect == preview));
    assert!(clip, "the scene is drawn in the shorter preview");
    // Selecting a node that is not a map gives the room back.
    let rows = app(&e).doc.outline();
    let i = rows.iter().position(|r| r.id != board(&e)).unwrap();
    let row = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    click_button(&mut e, row);
    assert!(!palette(&e).is_open(&e.tree));
    assert_eq!(app(&e).layout.preview(), full);
}

#[test]
fn the_script_view_keeps_the_whole_column_while_the_palette_is_hidden() {
    let mut e = editor();
    select_board(&mut e);
    let full = EditorLayout::default().preview();
    assert!(app(&e).layout.preview().h < full.h, "the palette shows");
    let script_rect = |e: &Editor| {
        let id = panel::<ScriptPanel>(&e.tree).unwrap().panel;
        e.tree.get_as::<Panel>(id).unwrap().rect()
    };
    assert_eq!(
        script_rect(&e),
        app(&e).layout.preview(),
        "panels over the preview follow its height"
    );
    // The script view hides the palette, so it gets the room back.
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap().script_view = true;
    idle(&mut e);
    assert!(!palette(&e).is_open(&e.tree));
    assert_eq!(app(&e).layout.preview(), full);
    assert_eq!(script_rect(&e), full, "the script view fills the column");
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap().script_view = false;
    idle(&mut e);
    assert!(palette(&e).is_open(&e.tree), "back in the scene view");
    assert!(app(&e).layout.preview().h < full.h);
}

/// A 6 × 3 empty map whose tile set carries an autotile rule: tile `a`
/// to `p` is the one for mask 0 to 15 (up 1, right 2, down 4, left 8).
const GROUND: &str = r#"(
    format: 1,
    uid: "uid://terrain_fixture",
    nodes: [
        (name: "Player", class: "Player"),
        (
            name: "Board",
            class: "TileMap",
            parent: ".",
            properties: {
                "cell_size": Vec2(16.0, 16.0),
                "rows": Array([String("      "), String("      "), String("      ")]),
                "tile_set": String("tiles.etileset"),
            },
        ),
    ],
)"#;

fn ground_tiles() -> String {
    let tiles: String = ('a'..='p')
        .enumerate()
        .map(|(i, c)| format!("        (symbol: '{c}', name: \"t{i}\"),\n"))
        .collect();
    format!(
        "(\n    autotile: Some((edges: \"abcdefghijklmnop\")),\n    tiles: [\n{tiles}    ],\n)\n"
    )
}

fn ground() -> Editor {
    let mut e = editor_with(document_with(GROUND, &ground_tiles()));
    select_board(&mut e);
    e
}

/// The Terrain switch is visible and marked, or not.
fn terrain_switch(e: &Editor) -> (bool, bool) {
    let id = palette(e).terrain;
    let b = e.tree.get_as::<Button>(id).unwrap();
    (b.base().visible, b.selected)
}

#[test]
fn the_terrain_switch_shows_only_for_a_set_with_an_autotile_rule() {
    // No rule: no switch, and asking for it says why.
    let mut e = editor();
    select_board(&mut e);
    assert!(!terrain_switch(&e).0);
    app_mut(&mut e).request(ember_editor::app::EditorCommand::TerrainBrush);
    idle(&mut e);
    assert!(!app(&e).terrain_on());
    assert!(
        app(&e)
            .status
            .starts_with("This tile set has no autotile rule")
    );

    // A rule: the switch shows, off at first; a click turns it on, and
    // another turns it off again.
    let mut e = ground();
    assert_eq!(terrain_switch(&e), (true, false));
    let switch = palette(&e).terrain;
    click_button(&mut e, switch);
    assert!(app(&e).terrain_on());
    assert_eq!(app(&e).tool, Tool::Paint);
    assert_eq!(terrain_switch(&e), (true, true));
    click_button(&mut e, switch);
    assert!(!app(&e).terrain_on());
    assert_eq!(terrain_switch(&e), (true, false));
}

#[test]
fn a_terrain_drag_gives_each_cell_the_tile_its_neighbours_call_for() {
    let mut e = ground();
    let switch = palette(&e).terrain;
    click_button(&mut e, switch);
    // Three cells in a row: right only (mask 2), both sides (10), left
    // only (8). The drag is one stroke, so one undo step.
    drag(&mut e, &[cell(1, 1), cell(3, 1)], false);
    assert_eq!(rows(&e), ["      ", " cki  ", "      "]);
    assert_eq!(app(&e).doc.undo_stack().len(), 1, "one stroke, one step");
    // A cell above the middle one: it has a neighbour below (mask 4,
    // `e`), and the middle gains `up` (1 + 2 + 8 = 11, `l`).
    drag(&mut e, &[cell(2, 0)], false);
    assert_eq!(rows(&e), ["  e   ", " cli  ", "      "]);
    assert_eq!(app(&e).doc.undo_stack().len(), 2);

    // Ctrl+Z takes back the last stroke only.
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Z],
            keys_down: vec![Key::LeftControl, Key::Z],
            ..Input::default()
        },
    );
    idle(&mut e);
    assert_eq!(rows(&e), ["      ", " cki  ", "      "]);
}

#[test]
fn erasing_terrain_retiles_the_cells_around_it() {
    let mut e = ground();
    let switch = palette(&e).terrain;
    click_button(&mut e, switch);
    drag(&mut e, &[cell(1, 1), cell(3, 1)], false);
    assert_eq!(rows(&e)[1], " cki  ");
    // The Erase tool keeps the switch: the middle goes, and both
    // neighbours are alone again (mask 0).
    press(&mut e, Key::E);
    assert!(app(&e).terrain_on(), "Erase keeps terrain on");
    drag(&mut e, &[cell(2, 1)], false);
    assert_eq!(rows(&e)[1], " a a  ");
    // Right-drag with Paint erases terrain the same way.
    press(&mut e, Key::B);
    drag(&mut e, &[cell(1, 1)], true);
    assert_eq!(rows(&e)[1], "   a  ");
}

#[test]
fn choosing_a_tile_goes_back_to_painting_single_tiles() {
    let mut e = ground();
    let switch = palette(&e).terrain;
    click_button(&mut e, switch);
    assert!(app(&e).terrain_on());
    let tile = palette(&e).tiles[4].0; // `e`
    click_button(&mut e, tile);
    assert!(!app(&e).terrain_on());
    assert_eq!(app(&e).tile, Some('e'));
    drag(&mut e, &[cell(0, 0), cell(1, 0)], false);
    assert_eq!(rows(&e)[0], "ee    ", "plain tiles, no neighbour logic");
    // Select and Pick leave terrain too.
    click_button(&mut e, switch);
    assert!(app(&e).terrain_on());
    press(&mut e, Key::I);
    assert!(!app(&e).terrain_on());
}

#[test]
fn a_big_set_wraps_in_the_strip_and_every_tile_can_be_clicked() {
    // 40 tiles: far more than one row of the strip holds.
    let tiles: String = ('A'..='Z')
        .chain('a'..='n')
        .map(|c| format!("(symbol: '{c}', name: \"tile_{c}\", color: (0.5, 0.5, 0.5, 1.0)),"))
        .collect();
    let set = format!("(tiles: [{tiles}])");
    let mut e = editor_with(document_with(BOARD, &set));
    select_board(&mut e);
    let p = palette(&e);
    assert_eq!(p.tiles.len(), 40);
    let strip = palette_rect(&app(&e).layout);
    let button = |e: &Editor, id| {
        let b = e
            .tree
            .get(id)
            .unwrap()
            .as_any()
            .downcast_ref::<Button>()
            .unwrap();
        (b.text.clone(), b.rect())
    };
    let (text, _) = button(&e, p.tiles[0].0);
    assert_eq!(text, "A", "a big set shows symbols only");
    let mut rows = std::collections::BTreeSet::new();
    for &(id, _) in &p.tiles {
        let (_, r) = button(&e, id);
        assert!(
            r.x >= strip.x && r.x + r.w <= strip.x + strip.w,
            "{r:?} in {strip:?}"
        );
        rows.insert(r.y as i32);
    }
    assert!(rows.len() > 1, "wrapped into rows");
    // The last tile is in the strip's first rows: clicking it picks it.
    let last = p.tiles[39].0;
    let (_, r) = button(&e, last);
    assert!(r.y + r.h <= strip.y + strip.h, "{r:?} shows in {strip:?}");
    click_button(&mut e, last);
    assert_eq!(app(&e).tile, Some('n'));
}

#[test]
fn a_click_picks_a_node_in_front_of_a_map_whatever_its_z() {
    // The map covers the level at z 0.5 (like a decor layer); the coin
    // sits on it at z 0. A click on the coin picks the coin; a click on
    // bare map still picks the map.
    let scene = BOARD
        .replace(
            r#""tile_set": String("tiles.etileset"),"#,
            r#""tile_set": String("tiles.etileset"),
                "z": Float(0.5),"#,
        )
        .replace(
            "    ],\n)",
            r#"        (
            name: "Coin",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(20.0, 20.0),
                "size": Vec2(8.0, 8.0),
            },
        ),
    ],
)"#,
        );
    let e = editor_with(document_with(&scene, TILES));
    let doc = &app(&e).doc;
    let layout = EditorLayout::default();
    let at = |world: Vec2| preview_camera(None, &layout).world_to_screen(world);
    let coin = doc.find("Coin").unwrap();
    let board = doc.find("Board").unwrap();
    assert_eq!(
        pick(doc, None, &layout, at(Vec2::new(24.0, 24.0))),
        Some(coin)
    );
    assert_eq!(
        pick(doc, None, &layout, at(Vec2::new(40.0, 40.0))),
        Some(board)
    );
}
