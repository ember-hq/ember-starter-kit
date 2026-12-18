//! The editor under a moved parent (ADR-064): picking, the selection
//! outline, the brush's cell and instance placement all go through the
//! node's global transform. The fixture's root `Group` is a `Node2D` at
//! (100, 40), scaled ×2; `Crate` and `Board` are its children.

mod nodes;

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorLayout, build_tree, pick, preview, preview_camera};
use ember_input::{Input, InputSink};
use ember_scene::{ClassDbNodes, DrawContext, SceneLoop, TileMap};
use ember_servers::{MockAudio, MockRenderer, RecordedCall, RenderingServer};
use glam::Vec2;
use std::sync::atomic::{AtomicU32, Ordering};

const TILES: &str = include_str!("fixtures/brush/tiles.etileset");
const GROUP: &str = include_str!("fixtures/transforms/group.escene");

fn document(scene: &str) -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-transforms-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tiles.etileset"), TILES).unwrap();
    let path = dir.join("group.escene");
    std::fs::write(&path, scene).unwrap();
    let mut classes: ClassDB = nodes::classes();
    classes.register_node::<TileMap>();
    Document::open(path, classes).unwrap()
}

/// The window point showing scene point `world` in the preview.
fn screen(world: Vec2) -> Vec2 {
    preview_camera(None, &EditorLayout::default()).world_to_screen(world)
}

fn picked(doc: &Document, world: Vec2) -> Option<String> {
    let id = pick(doc, None, &EditorLayout::default(), screen(world))?;
    Some(doc.tree().get(id)?.name().to_string())
}

#[test]
fn test_a_click_picks_a_child_where_its_parent_puts_it() {
    let doc = document(GROUP);
    // Crate: (10, 10) + 20 in Group's space = (120, 60) to (160, 100).
    assert_eq!(
        picked(&doc, Vec2::new(140.0, 80.0)).as_deref(),
        Some("Crate")
    );
    // Where it would be without the parent: nothing (the Group's marker
    // is around (100, 40)).
    assert_eq!(picked(&doc, Vec2::new(20.0, 20.0)), None);
}

#[test]
fn test_a_rotated_parent_turns_the_pick_area() {
    let turned = GROUP.replace(
        "\"scale\": Vec2(2.0, 2.0),",
        "\"rotation\": Float(1.5707964),",
    );
    let doc = document(&turned);
    // (20, 20) in Group's space turns to (-20, 20), then moves by (100, 40).
    assert_eq!(
        picked(&doc, Vec2::new(80.0, 60.0)).as_deref(),
        Some("Crate")
    );
    assert_eq!(picked(&doc, Vec2::new(120.0, 60.0)), None);
}

#[test]
fn test_the_selection_outline_follows_the_parent() {
    let doc = document(GROUP);
    let crate_ = doc.find("Crate").unwrap();
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 1100.0, 700.0));
    preview::draw(
        &mut DrawContext::new(&mut render),
        &doc,
        Some(crate_),
        None,
        &EditorLayout::default(),
    );
    // The crate's (10, 10, 20, 20) in Group's space, ×2 and moved by
    // (100, 40), with a 3-point gap and a 1.5-point band around it: the
    // same on screen at any zoom or scale (a band is half the thickness
    // the backend is given).
    let points = preview::preview_zoom(None, &EditorLayout::default());
    let out = 4.5 / points;
    let outline = Rect::new(120.0 - out, 60.0 - out, 40.0 + 2.0 * out, 40.0 + 2.0 * out);
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    assert!(
        render.calls().iter().any(|c| matches!(
            c,
            RecordedCall::DrawRectOutline { rect, thickness, .. }
                if close(rect.x, outline.x) && close(rect.y, outline.y)
                    && close(rect.w, outline.w) && close(rect.h, outline.h)
                    && close(*thickness, 3.0 / points)
        )),
        "{outline:?} in {:?}",
        render.calls()
    );
}

#[test]
fn test_the_brush_finds_the_cell_through_the_maps_global_transform() {
    let doc = document(GROUP);
    let board = doc.find("Board").unwrap();
    // Cell (1, 1) spans (16, 16) to (32, 32) in the map: (132, 72) to
    // (164, 104) on the scene.
    assert_eq!(
        preview::map_cell_at(&doc, board, Vec2::new(148.0, 88.0)),
        Some((1, 1))
    );
    // The same point without the parent would be cell (1, 1); here it
    // is outside the map.
    assert_eq!(
        preview::map_cell_at(&doc, board, Vec2::new(24.0, 24.0)),
        None
    );
}

#[test]
fn test_placement_is_in_the_roots_space() {
    let mut e = SceneLoop::new(
        build_tree(document(GROUP)),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.set_input(Input::default());
    e.process(1.0 / 60.0);
    let root = e.tree.root().unwrap();
    let app: &EditorApp = e.tree.get(root).unwrap().as_any().downcast_ref().unwrap();
    let board = app.doc.find("Board").unwrap();
    // On cell (1, 1): its corner in Group's space, not on the scene.
    let (at, cell) = app.placement_at(screen(Vec2::new(148.0, 88.0)));
    assert_eq!((at, cell), (Vec2::new(16.0, 16.0), Some((board, (1, 1)))));
    // Off the map: the point itself, in Group's space.
    let (at, cell) = app.placement_at(screen(Vec2::new(300.0, 340.0)));
    assert_eq!((at, cell), (Vec2::new(100.0, 150.0), None));
}

#[test]
fn test_the_group_scene_saves_back_byte_for_byte() {
    let mut doc = document(GROUP);
    let path = doc.path().unwrap().to_path_buf();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), GROUP);
}
