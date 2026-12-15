//! ADR-060: instances in a `Document`. A scene opened with an
//! `AssetServer` keeps its `instance:` entries on save (only overrides
//! written, nested nodes not inline), what is inside an instance is
//! locked, `add_instance` places one with undo / redo, and a cycle of
//! instances is refused.

mod nodes;

use ember_assets::AssetServer;
use ember_core::{ClassDB, Variant};
use ember_editor::{Command, Document, EditorError};
use ember_scene::{ClassDbNodes, SceneError, TileMap};
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub const YARD: &str = include_str!("fixtures/instances/levels/yard.escene");
pub const CRATE: &str = include_str!("fixtures/instances/pieces/crate.escene");

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A scratch scene folder: `levels/yard.escene` and `pieces/crate.escene`.
fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-instances-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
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

fn open_in(dir: &Path, scene: &str) -> Result<Document, EditorError> {
    Document::open_with(dir.join(scene), classes(), AssetServer::new(dir).unwrap())
}

fn open() -> (Document, PathBuf) {
    let dir = scratch();
    let path = dir.join("levels/yard.escene");
    (open_in(&dir, "levels/yard.escene").unwrap(), path)
}

fn saved(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn an_instance_round_trips_byte_for_byte() {
    let (mut doc, path) = open();
    let crate_ = doc.find("Crate").unwrap();
    assert_eq!(doc.instance_of(crate_), Some("pieces/crate.escene"));
    assert!(!doc.is_locked(crate_), "the instance root is editable");
    // The nested scene built its child and its groups.
    let lid = doc.find("Crate/Lid").unwrap();
    assert!(doc.is_locked(lid));
    assert_eq!(doc.owner_of(lid), Some(crate_));
    assert_eq!(doc.tree().groups_of(crate_), ["crates"]);
    let tall = doc.find("Tall").unwrap();
    assert_eq!(doc.tree().groups_of(tall), ["crates", "tall"]);
    assert_eq!(doc.tree().get(tall).unwrap().z(), 2.0);

    doc.save().unwrap();
    assert_eq!(saved(&path), YARD);
    assert_eq!(doc.to_scene().unwrap().to_ron(), YARD);
}

#[test]
fn an_override_is_kept_and_the_rest_comes_from_the_piece() {
    let (mut doc, path) = open();
    let crate_ = doc.find("Crate").unwrap();
    doc.set_property_text(crate_, "position", "48, 16").unwrap();
    doc.set_property(
        crate_,
        "color",
        &Variant::Color(ember_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    )
    .unwrap();
    doc.save().unwrap();
    let text = saved(&path);
    assert!(text.contains("\"position\": Vec2(48.0, 16.0)"), "{text}");
    assert!(
        text.contains("\"color\": Color(1.0, 0.0, 0.0, 1.0)"),
        "{text}"
    );
    // `size` was never written for Crate: it still comes from the piece.
    let entry = &text[text.find("name: \"Crate\"").unwrap()..text.find("name: \"Tall\"").unwrap()];
    assert!(!entry.contains("size"), "{entry}");

    // A change to the piece reaches the instance; its overrides stay.
    let dir = path.parent().unwrap().parent().unwrap();
    std::fs::write(
        dir.join("pieces/crate.escene"),
        CRATE.replace("Vec2(16.0, 16.0)", "Vec2(20.0, 20.0)"),
    )
    .unwrap();
    let back = open_in(dir, "levels/yard.escene").unwrap();
    let crate_ = back.find("Crate").unwrap();
    assert_eq!(back.property_text(crate_, "size").unwrap(), "20.0, 20.0");
    assert_eq!(
        back.property_text(crate_, "position").unwrap(),
        "48.0, 16.0"
    );
    assert_eq!(
        back.property_text(crate_, "color").unwrap(),
        "1.0, 0.0, 0.0, 1.0"
    );
    let tall = back.find("Tall").unwrap();
    assert_eq!(back.property_text(tall, "size").unwrap(), "16.0, 32.0");
}

#[test]
fn nodes_inside_an_instance_are_not_written() {
    let (mut doc, path) = open();
    doc.rename_node(doc.find("Crate").unwrap(), "Box").unwrap();
    doc.save().unwrap();
    let text = saved(&path);
    assert!(!text.contains("Lid"), "{text}");
    assert!(!text.contains("class: \"Sprite\""), "{text}");
    assert!(
        !text.contains("\"crates\""),
        "the piece's own group: {text}"
    );
    assert_eq!(text.matches("instance: \"pieces/crate.escene\"").count(), 2);
    // Reopened, the renamed instance has its child again.
    let back = open_in(
        path.parent().unwrap().parent().unwrap(),
        "levels/yard.escene",
    )
    .unwrap();
    assert!(back.find("Box/Lid").is_some());
}

#[test]
fn locked_nodes_refuse_edits() {
    let (mut doc, _) = open();
    let crate_ = doc.find("Crate").unwrap();
    let lid = doc.find("Crate/Lid").unwrap();
    let root = doc.root();
    let locked = Err(EditorError::Locked);
    assert_eq!(doc.set_property_text(lid, "size", "1, 1"), locked);
    assert_eq!(doc.rename_node(lid, "Top"), locked);
    assert_eq!(doc.remove_node(lid), locked);
    assert_eq!(doc.reparent(lid, root, None), locked);
    // Nothing goes under an instance or inside one.
    assert_eq!(doc.add_node(lid, "Sprite").err(), Some(EditorError::Locked));
    assert_eq!(
        doc.add_node(crate_, "Sprite").err(),
        Some(EditorError::Locked)
    );
    let board = doc.find("Board").unwrap();
    assert_eq!(doc.reparent(board, crate_, None), locked);
    assert!(!doc.can_undo() && !doc.is_dirty());
    // The outline marks them.
    let rows = doc.outline();
    let row = |id| rows.iter().find(|r| r.id == id).unwrap();
    assert!(row(lid).locked && row(lid).instance.is_none());
    assert!(!row(crate_).locked);
    assert_eq!(row(crate_).instance.as_deref(), Some("pieces/crate.escene"));
    // The instance root moves, renames and goes like any node.
    doc.set_property_text(crate_, "position", "0, 0").unwrap();
    doc.remove_node(crate_).unwrap();
    assert!(!doc.is_live(lid));
    doc.undo().unwrap();
    assert!(doc.is_live(lid));
}

#[test]
fn place_undo_redo_an_instance() {
    let (mut doc, path) = open();
    let root = doc.root();
    let id = doc
        .add_instance(root, "pieces/crate.escene", Some(Vec2::new(48.0, 16.0)))
        .unwrap();
    assert_eq!(doc.tree().get(id).unwrap().name(), "Crate2");
    assert_eq!(doc.instance_of(id), Some("pieces/crate.escene"));
    let lid = doc.find("Crate2/Lid").unwrap();
    assert!(doc.is_locked(lid));
    assert!(matches!(
        doc.undo_stack().last(),
        Some(Command::AddInstance { node, path, .. })
            if *node == id && path == "pieces/crate.escene"
    ));
    assert!(doc.is_dirty());
    doc.undo().unwrap();
    assert!(!doc.is_live(id) && !doc.is_dirty());
    doc.redo().unwrap();
    assert!(doc.is_live(id) && doc.is_live(lid));
    doc.save().unwrap();
    let text = saved(&path);
    assert!(
        text.ends_with(
            "        (
            name: \"Crate2\",
            parent: \".\",
            instance: \"pieces/crate.escene\",
            properties: {
                \"position\": Vec2(48.0, 16.0),
            },
        ),
    ],
)"
        ),
        "{text}"
    );
    // Undo after save: dirty again, and the save drops it.
    doc.undo().unwrap();
    assert!(doc.is_dirty());
    doc.save().unwrap();
    assert_eq!(saved(&path), YARD);
}

#[test]
fn placing_needs_an_asset_server_and_an_open_parent() {
    let (mut doc, _) = open();
    let crate_ = doc.find("Crate").unwrap();
    assert_eq!(
        doc.add_instance(crate_, "pieces/crate.escene", None).err(),
        Some(EditorError::Locked)
    );
    assert!(matches!(
        doc.add_instance(doc.root(), "pieces/none.escene", None),
        Err(EditorError::Scene(SceneError::Asset(_)))
    ));
    // Placing the scene into itself is a cycle.
    assert!(matches!(
        doc.add_instance(doc.root(), "levels/yard.escene", None),
        Err(EditorError::Scene(SceneError::InstanceCycle(_)))
    ));
    assert!(!doc.can_undo());

    let dir = scratch();
    std::fs::write(dir.join("plain.escene"), CRATE).unwrap();
    let mut plain = Document::open(dir.join("plain.escene"), classes()).unwrap();
    assert_eq!(
        plain
            .add_instance(plain.root(), "pieces/crate.escene", None)
            .err(),
        Some(EditorError::NoAssets)
    );
    // Without an AssetServer a scene with instances does not open.
    assert!(matches!(
        Document::open(dir.join("levels/yard.escene"), classes()),
        Err(EditorError::Scene(SceneError::Asset(_)))
    ));
}

#[test]
fn a_cycle_is_refused_on_open() {
    let dir = fixtures().join("cycle");
    for scene in ["a.escene", "b.escene"] {
        let r = Document::open_with(
            dir.join(scene),
            nodes::classes(),
            AssetServer::new(&dir).unwrap(),
        );
        assert!(
            matches!(r, Err(EditorError::Scene(SceneError::InstanceCycle(_)))),
            "{scene}"
        );
    }
}

#[test]
fn play_builds_the_instances() {
    let (doc, _) = open();
    let mut rendering = ember_servers::MockRenderer::new();
    let play = ember_editor::PlaySession::start(&doc, None, &mut rendering).unwrap();
    let tree = play.tree();
    let root = tree.root().unwrap();
    assert!(tree.find(root, "Crate/Lid").is_some());
    assert!(tree.find(root, "Tall/Lid").is_some());
}

#[test]
fn the_piece_saves_unchanged() {
    let dir = scratch();
    let path = dir.join("pieces/crate.escene");
    let mut doc = open_in(&dir, "pieces/crate.escene").unwrap();
    assert!(!doc.is_locked(doc.find("Lid").unwrap()), "its own nodes");
    doc.save().unwrap();
    assert_eq!(saved(&path), CRATE);
}

/// M4: a script's values on an instance root are the document's, not
/// only the file's. An edit, a placed instance and a copy all save what
/// the inspector shows.
#[test]
fn an_instance_saves_and_copies_its_script_values() {
    let dir = scratch();
    std::fs::write(
        dir.join("pieces/door.escene"),
        r#"(format: 1, uid: "uid://door", nodes: [
            (name: "Door", class: "Node2D", script: "door.luau",
             properties: {"course": Int(1), "speed": Int(3)}),
        ])"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("levels/hall.escene"),
        r#"(format: 1, uid: "uid://hall", nodes: [
            (name: "Hall", class: "Node2D"),
            (name: "Door10", parent: ".", instance: "pieces/door.escene",
             groups: ["doors"], properties: {"course": Int(10)}),
        ])"#,
    )
    .unwrap();
    let value = |d: &Document, name: &str, key: &str| {
        let id = d.find(name).unwrap();
        d.script_of(id).unwrap().overrides.get(key).cloned()
    };
    let int = |n: i64| Some(Variant::Int(n));

    let mut d = open_in(&dir, "levels/hall.escene").unwrap();
    let ten = d.find("Door10").unwrap();
    let copy = d.duplicate(&[ten]).unwrap()[0];
    assert_eq!(d.tree().get(copy).unwrap().name(), "Door11", "counts on");
    assert_eq!(value(&d, "Door11", "course"), int(10), "copied");
    assert_eq!(d.tree().groups_of(copy), ["doors"]);

    d.set_script_export(copy, "course", Some(Variant::Int(11)))
        .unwrap();
    d.set_script_export(ten, "course", Some(Variant::Int(5)))
        .unwrap();
    let root = d.root();
    let placed = d.add_instance(root, "pieces/door.escene", None).unwrap();
    d.set_script_export(placed, "speed", Some(Variant::Int(9)))
        .unwrap();
    d.save().unwrap();

    let mut d = open_in(&dir, "levels/hall.escene").unwrap();
    assert_eq!(value(&d, "Door11", "course"), int(11), "the copy's own");
    assert_eq!(value(&d, "Door10", "course"), int(5), "the edit");
    assert_eq!(value(&d, "Door", "speed"), int(9), "the placed one");
    let text = saved(&dir.join("levels/hall.escene"));
    assert_eq!(text.matches("\"speed\"").count(), 1, "only its own: {text}");

    // Taken out: the nested scene's value, now and after a save.
    let ten = d.find("Door10").unwrap();
    d.set_script_export(ten, "course", None).unwrap();
    assert_eq!(value(&d, "Door10", "course"), int(1));
    d.save().unwrap();
    let d = open_in(&dir, "levels/hall.escene").unwrap();
    assert_eq!(value(&d, "Door10", "course"), int(1));
}
