//! F2 (ADR-079) in the editor window, headless: a tile set opened,
//! its atlas cut into cells, tiles added and given their cells by
//! clicking, the autotile slots filled, edits that would break the set
//! refused, undo, the guard on unsaved changes, and the file saved with
//! its comments.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{
    AtlasView, EditorApp, EditorCommand, TileDraft, TileField, TilePanel, build_app_tree, panel,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{SceneLoop, TileSet};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [(name: "Level", class: "Node2D")],
)"#;

const STONE: &str = r#"// The stone (art/tiles.png: 3 x 2 cells of 16 px).
(
    texture: "art/tiles.png",
    filter: Nearest,
    tile_size: (16.0, 16.0),
    tiles: [
        // Solid.
        (symbol: '#', name: "rock", atlas: Some((0, 0))),
        (symbol: '.', name: "floor", atlas: Some((1, 0)), collides: false),
    ],
)
"#;

/// A 48 × 32 PNG: two rows of three 16-pixel cells.
fn atlas_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 48, 32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&[200u8; 48 * 32 * 4]).unwrap();
    drop(w);
    out
}

fn editor() -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-tiles-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::create_dir_all(dir.join("tiles")).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(dir.join("art/tiles.png"), atlas_png()).unwrap();
    std::fs::write(dir.join("tiles/stone.etileset"), STONE).unwrap();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc);
    app.scene_root = Some(dir.clone());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    settle(&mut e);
    (e, dir)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        idle(e);
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn command(e: &mut Editor, c: EditorCommand) {
    app_mut(e).request(c);
    settle(e);
}

fn tiles(e: &Editor) -> TilePanel {
    panel::<TilePanel>(&e.tree).unwrap().clone()
}

fn draft(e: &Editor) -> &TileDraft {
    app(e).tiles.as_ref().unwrap()
}

fn click_at(e: &mut Editor, pos: glam::Vec2) {
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    settle(e);
}

fn centre(r: Rect) -> glam::Vec2 {
    glam::Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(e: &mut Editor, id: ember_scene::NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    assert!(r.w > 0.0, "laid out");
    click_at(e, centre(r));
}

/// Click atlas cell `n` (row by row).
fn click_cell(e: &mut Editor, n: usize) {
    let atlas = tiles(e).atlas;
    let r = e.tree.get_as::<AtlasView>(atlas).unwrap().cell_rect(n);
    click_at(e, centre(r));
}

fn keys(e: &mut Editor, pressed: &[Key]) {
    step(
        e,
        Input {
            keys_down: pressed.to_vec(),
            keys_pressed: pressed.to_vec(),
            ..Input::default()
        },
    );
    settle(e);
}

/// Type `text` into the field for `what` and press Enter.
fn enter(e: &mut Editor, what: TileField, text: &str) {
    let field = tiles(e).field(what);
    let r = e.tree.get_as::<TextInput>(field).unwrap().rect();
    click_at(e, centre(r));
    if let Some(f) = e.tree.get_as_mut::<TextInput>(field) {
        f.set_text(text);
    }
    keys(e, &[Key::Enter]);
}

fn open(e: &mut Editor) {
    command(
        e,
        EditorCommand::OpenTilesFile("tiles/stone.etileset".into()),
    );
}

#[test]
fn a_tile_set_opens_cut_into_cells_and_a_tile_gets_its_cell_by_a_click() {
    let (mut e, dir) = editor();
    assert!(!app(&e).chrome_text().tiles_open);
    open(&mut e);
    assert!(app(&e).tile_view);
    assert!(app(&e).chrome_text().tiles_open);
    assert_eq!(app(&e).status, "Opened tiles/stone.etileset");
    let d = draft(&e);
    assert_eq!(d.grid(), (3, 2), "48 x 32 in 16-px cells");
    assert_eq!(d.tile, Some(0));
    assert!(!d.is_dirty());

    // Each atlas cell is labelled with the symbol that draws it.
    let atlas = e.tree.get_as::<AtlasView>(tiles(&e).atlas).unwrap();
    assert_eq!(atlas.cells.len(), 6);
    assert_eq!(atlas.labels[..3], ["#", ".", ""]);

    // A new tile, then the cell it draws, clicked on the atlas.
    enter(&mut e, TileField::NewTile, "= crust");
    let d = draft(&e);
    assert_eq!(d.tile, Some(2));
    assert_eq!(d.set.tiles[2].name, "crust");
    assert_eq!(d.set.tiles[2].atlas, None);
    click_cell(&mut e, 2);
    assert_eq!(draft(&e).set.tiles[2].atlas, Some((2, 0)));
    click_cell(&mut e, 4);
    assert_eq!(draft(&e).set.tiles[2].atlas, Some((1, 1)));
    assert!(draft(&e).is_dirty());

    // Collision is a button on the selected tile; undo takes it back.
    let collides = tiles(&e).collides;
    assert!(draft(&e).set.tiles[2].collides);
    click(&mut e, collides);
    assert!(!draft(&e).set.tiles[2].collides);
    command(&mut e, EditorCommand::UndoTiles);
    assert!(draft(&e).set.tiles[2].collides);
    command(&mut e, EditorCommand::RedoTiles);
    assert!(!draft(&e).set.tiles[2].collides);

    // A tile that does not collide casts no shadow: its button is off.
    let shadow = tiles(&e).casts_shadow;
    let button = |e: &Editor| e.tree.get_as::<Button>(shadow).unwrap().is_disabled();
    assert!(button(&e));
    command(&mut e, EditorCommand::ToggleTileShadow);
    assert!(draft(&e).set.tiles[2].casts_shadow, "refused");
    assert_eq!(draft(&e).note, "Only a tile that collides casts a shadow");
    // The rock collides: it can let light through (ADR-105).
    command(&mut e, EditorCommand::SelectTile(0));
    assert!(!button(&e));
    click(&mut e, shadow);
    assert!(!draft(&e).set.tiles[0].casts_shadow);
    assert_eq!(draft(&e).note, "# lets light through");
    command(&mut e, EditorCommand::UndoTiles);
    assert!(draft(&e).set.tiles[0].casts_shadow);
    command(&mut e, EditorCommand::RedoTiles);
    assert!(!draft(&e).set.tiles[0].casts_shadow);
    command(&mut e, EditorCommand::SelectTile(2));

    // Saving keeps the file's comments and what it said of the others.
    command(&mut e, EditorCommand::SaveTiles);
    // The scene is open and clean, so it reloads to show the new set.
    assert_eq!(app(&e).status, "Saved tiles/stone.etileset");
    assert!(app(&e).tile_view, "the Tiles tab stays in front");
    let text = std::fs::read_to_string(dir.join("tiles/stone.etileset")).unwrap();
    assert!(text.starts_with("// The stone (art/tiles.png"), "{text}");
    assert!(text.contains("// Solid."), "{text}");
    assert!(
        text.contains(r#"(symbol: '#', name: "rock", atlas: Some((0, 0)), casts_shadow: false),"#),
        "{text}"
    );
    assert_eq!(TileSet::from_ron(&text).unwrap(), draft(&e).set);
    assert!(!draft(&e).is_dirty());
}

#[test]
fn the_autotile_slots_are_filled_by_choosing_a_slot_then_its_tile() {
    let (mut e, _dir) = editor();
    open(&mut e);
    let autotile = tiles(&e).autotile;
    click(&mut e, autotile);
    let d = draft(&e);
    let rule = d.set.autotile.as_ref().expect("autotile on");
    assert_eq!(
        rule.edges, ['#'; 16],
        "every slot starts as the selected tile"
    );
    assert_eq!(d.slot, Some(0), "the first slot is selected");

    // The tile in the list goes in the slot; the next slot is selected.
    command(&mut e, EditorCommand::SelectTile(1));
    let d = draft(&e);
    assert_eq!(d.set.autotile.as_ref().unwrap().edges[0], '.');
    assert_eq!(d.slot, Some(1));
    assert_eq!(d.tile, Some(0), "the tile selection did not move");

    // A click on the atlas cell of a tile does the same.
    click_cell(&mut e, 1);
    let d = draft(&e);
    assert_eq!(d.set.autotile.as_ref().unwrap().edges[1], '.');
    assert_eq!(d.slot, Some(2));

    // A cell no tile draws puts nothing in the slot.
    click_cell(&mut e, 5);
    assert_eq!(draft(&e).slot, Some(2));
    assert_eq!(
        draft(&e).note,
        "No tile draws that cell: give a tile the cell first"
    );

    // Choosing a slot again lets go of it.
    command(&mut e, EditorCommand::SelectSlot(2));
    assert_eq!(draft(&e).slot, None);
    command(&mut e, EditorCommand::SelectSlot(7));
    assert_eq!(draft(&e).slot, Some(7));

    // Variants: `#>. 12` takes 12 % of the `#` cells for `.`.
    enter(&mut e, TileField::Variants, "#>. 12");
    assert_eq!(
        draft(&e).set.autotile.as_ref().unwrap().variants,
        [('#', '.', 120)]
    );

    // Off again, and the whole thing undone step by step.
    click(&mut e, autotile);
    assert!(draft(&e).set.autotile.is_none());
    for _ in 0..5 {
        command(&mut e, EditorCommand::UndoTiles);
    }
    assert!(draft(&e).undo.is_empty());
    assert!(!draft(&e).is_dirty(), "every step undone");
}

#[test]
fn an_edit_that_would_break_the_set_is_refused() {
    let (mut e, _dir) = editor();
    open(&mut e);

    // A symbol is used once.
    enter(&mut e, TileField::NewTile, "# again");
    assert_eq!(draft(&e).note, "There is already a tile #");
    assert_eq!(draft(&e).set.tiles.len(), 2);
    enter(&mut e, TileField::NewTile, "ab");
    assert_eq!(
        draft(&e).note,
        "A new tile is a symbol, then a name: x or x wall"
    );
    enter(&mut e, TileField::TileW, "0");
    assert_eq!(draft(&e).note, "Tile width: a number of pixels, 1 or more");
    assert!(draft(&e).undo.is_empty(), "nothing was changed");

    // A tile the autotile rule uses cannot be removed.
    let autotile = tiles(&e).autotile;
    click(&mut e, autotile);
    command(&mut e, EditorCommand::RemoveTile);
    assert_eq!(draft(&e).note, "autotile edge `#` is not a tile");
    assert_eq!(draft(&e).set.tiles.len(), 2);

    // Renaming its symbol takes the rule along.
    enter(&mut e, TileField::Symbol, "R");
    let d = draft(&e);
    assert_eq!(d.set.tiles[0].symbol, 'R');
    assert_eq!(d.set.autotile.as_ref().unwrap().edges, ['R'; 16]);
}

#[test]
fn unsaved_changes_are_guarded_when_the_tab_is_closed() {
    let (mut e, _dir) = editor();
    open(&mut e);
    enter(&mut e, TileField::Spacing, "2");
    assert!(draft(&e).is_dirty());
    command(&mut e, EditorCommand::CloseTiles);
    assert!(app(&e).tiles.is_some(), "the first × only asks");
    assert!(app(&e).status.contains("has unsaved changes"));
    command(&mut e, EditorCommand::CloseTiles);
    assert!(app(&e).tiles.is_none());
    assert!(!app(&e).tile_view);
    assert!(!app(&e).chrome_text().tiles_open);
}
