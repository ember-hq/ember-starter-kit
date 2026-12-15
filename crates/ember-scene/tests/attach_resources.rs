//! Tile sets and sprite frames named by path are attached after a build
//! through the `AssetServer` (ADR-067), here over a project in memory.

use ember_assets::AssetServer;
use ember_assets::project::MemorySource;
use ember_core::ClassDB;
use ember_scene::{
    AnimatedSprite, ClassDbNodes, NodeTree, PackedScene, SceneLibrary, TileMap, attach_resources,
};

const SCENE: &str = r##"(
    format: 1,
    uid: "uid://attach_test",
    nodes: [
        (name: "Map", class: "TileMap", properties: {
            "tile_set": String("tiles/ground.etileset"),
            "rows": Array([String("#.")]),
        }),
        (name: "Hero", class: "AnimatedSprite", parent: ".", properties: {
            "frames": String("sprites/hero.esprites"),
        }),
        (name: "Lost", class: "TileMap", parent: ".", properties: {
            "tile_set": String("tiles/missing.etileset"),
        }),
    ],
)"##;

fn assets() -> AssetServer {
    AssetServer::from_source(
        MemorySource::new()
            .with(
                "tiles/ground.etileset",
                r#"(tiles: [(symbol: '#', name: "wall", color: (1.0, 0.0, 0.0, 1.0)), (symbol: '.', name: "floor")])"#,
            )
            .with(
                "sprites/hero.esprites",
                r#"(frame_size: (8.0, 8.0), clips: [(name: "idle", frames: [0], fps: 1.0)])"#,
            ),
    )
    .unwrap()
}

fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    db.register_node::<TileMap>();
    db.register_node::<AnimatedSprite>();
    db
}

#[test]
fn named_resources_are_attached_and_missing_ones_reported() {
    let assets = assets();
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(SCENE)
        .unwrap()
        .instantiate(&classes(), &mut tree)
        .unwrap();
    let failed = attach_resources(&mut tree, root, &assets);
    assert_eq!(failed.len(), 1);
    assert!(
        failed[0].starts_with("tiles/missing.etileset"),
        "{failed:?}"
    );

    let map = tree.get_as::<TileMap>(root).unwrap();
    assert_eq!(map.tile_set().unwrap().tiles.len(), 2);
    let hero = tree.find(root, "Hero").unwrap();
    assert!(
        tree.get_as::<AnimatedSprite>(hero)
            .unwrap()
            .frames()
            .is_some()
    );
    let lost = tree.find(root, "Lost").unwrap();
    assert!(tree.get_as::<TileMap>(lost).unwrap().tile_set().is_none());
}

#[test]
fn a_scene_change_with_assets_attaches_them() {
    let assets = assets();
    let classes = classes();
    let library = SceneLibrary::new(Some(&classes), Some(&assets));
    let mut tree = NodeTree::new();
    let root = library
        .instantiate(&PackedScene::from_ron(SCENE).unwrap(), &mut tree)
        .unwrap();
    assert!(tree.get_as::<TileMap>(root).unwrap().tile_set().is_some());
}
