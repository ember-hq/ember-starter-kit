//! E4 (ADR-074), the document side: scripts attached and detached with
//! their export values, groups, scene connections, and an instance's
//! overrides shown and reset. Each is one undo step and saves.

use ember_assets::AssetServer;
use ember_core::Variant;
use ember_editor::Document;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Door", class: "Area2D", parent: ".", script: "door.luau", properties: {"speed": Int(3)}),
        (name: "Timer", class: "Timer", parent: "."),
        (name: "Crate", parent: ".", instance: "crate.escene", properties: {"position": Vec2(5.0, 6.0)}),
    ],
)"#;

const CRATE: &str = r#"(
    format: 1,
    uid: "uid://crate",
    nodes: [(name: "Crate", class: "Shape2D", properties: {"size": Vec2(16.0, 16.0)})],
)"#;

fn doc() -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "ember-editor-extras-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(dir.join("crate.escene"), CRATE).unwrap();
    Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap()
}

fn saved(d: &mut Document) -> String {
    d.save().unwrap();
    std::fs::read_to_string(d.path().unwrap()).unwrap()
}

#[test]
fn scripts_and_their_exports() {
    let mut d = doc();
    let door = d.find("Door").unwrap();
    let timer = d.find("Timer").unwrap();
    assert_eq!(d.script_of(door).unwrap().path, "door.luau");
    assert_eq!(
        d.script_of(door).unwrap().overrides.get("speed"),
        Some(&Variant::Int(3))
    );

    d.set_script_export(door, "speed", Some(Variant::Int(5)))
        .unwrap();
    d.set_script_export(door, "label", Some(Variant::String("hi".into())))
        .unwrap();
    d.set_script(timer, Some("tick.luau")).unwrap();
    assert_eq!(d.undo_stack().len(), 3);
    let text = saved(&mut d);
    assert!(text.contains("script: \"tick.luau\""), "{text}");
    assert!(text.contains("\"speed\": Int(5)"), "{text}");
    assert!(text.contains("\"label\": String(\"hi\")"), "{text}");

    // Same path again: nothing; detach, undo puts it back with values.
    d.set_script(door, Some("door.luau")).unwrap();
    assert_eq!(d.undo_stack().len(), 3);
    d.set_script(door, None).unwrap();
    assert!(d.script_of(door).is_none());
    assert!(!saved(&mut d).contains("door.luau"));
    d.undo().unwrap();
    assert_eq!(
        d.script_of(door).unwrap().overrides.get("speed"),
        Some(&Variant::Int(5))
    );
    // Dropping a value falls back to the script's default.
    d.set_script_export(door, "speed", None).unwrap();
    assert!(!saved(&mut d).contains("\"speed\""));
}

#[test]
fn groups_and_connections() {
    let mut d = doc();
    let door = d.find("Door").unwrap();
    let timer = d.find("Timer").unwrap();
    d.set_group(door, "doors", true).unwrap();
    d.set_group(door, "doors", true).unwrap();
    d.set_group(door, "exits", true).unwrap();
    assert_eq!(d.tree().groups_of(door), ["doors", "exits"]);
    assert_eq!(d.undo_stack().len(), 2);
    assert!(d.set_group(door, "two words", true).is_err());
    d.set_group(door, "doors", false).unwrap();
    assert_eq!(d.tree().groups_of(door), ["exits"]);
    d.undo().unwrap();
    assert_eq!(d.tree().groups_of(door), ["doors", "exits"]);

    d.connect(timer, "timeout", door, "open").unwrap();
    assert!(d.connect(timer, "timeout", door, "open").is_err(), "twice");
    d.connect(door, "body_entered", door, "on_enter").unwrap();
    assert_eq!(d.connections().len(), 2);
    let text = saved(&mut d);
    assert!(text.contains("signal: \"timeout\""), "{text}");
    assert!(text.contains("from: \"Timer\""), "{text}");
    assert!(text.contains("method: \"on_enter\""), "{text}");
    assert!(
        text.contains("groups: [") && text.contains("\"exits\""),
        "{text}"
    );

    d.disconnect(0).unwrap();
    assert_eq!(d.connections().len(), 1);
    assert_eq!(d.connections()[0].method, "on_enter");
    d.undo().unwrap();
    assert_eq!(d.connections()[0].method, "open", "back at its place");

    // The saved scene opens with them.
    let path = d.path().unwrap().to_path_buf();
    saved(&mut d);
    let dir = path.parent().unwrap();
    let again = Document::open_with(
        &path,
        ember_scene::builtin_classes(),
        AssetServer::new(dir).unwrap(),
    )
    .unwrap();
    assert_eq!(again.connections().len(), 2);
}

#[test]
fn instance_overrides_show_and_reset() {
    let mut d = doc();
    let c = d.find("Crate").unwrap();
    let o = d.overrides(c);
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].0, "position");
    assert_eq!(o[0].1, Variant::Vec2(Vec2::ZERO));
    d.set_property(c, "size", &Variant::Vec2(Vec2::splat(20.0)))
        .unwrap();
    assert_eq!(d.overrides(c).len(), 2);
    d.reset_override(c, "size").unwrap();
    assert_eq!(d.property_text(c, "size").unwrap(), "16.0, 16.0");
    assert!(!saved(&mut d).contains("\"size\""));
    assert!(d.reset_override(c, "size").is_err(), "not overridden");
    assert!(d.overrides(d.find("Door").unwrap()).is_empty());
}
