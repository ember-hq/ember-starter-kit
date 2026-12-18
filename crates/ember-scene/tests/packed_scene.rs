use ember_core::{ClassDB, Variant};
use ember_scene::prelude::*;

macro_rules! thing {
    ($t:ident) => {
        #[derive(Default)]
        struct $t {
            name: String,
            hp: f64,
            size: glam::Vec2,
            visible: bool,
            z: f32,
        }

        impl Object for $t {
            fn class_name() -> &'static str {
                stringify!($t)
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }

        impl NodeName for $t {
            fn name(&self) -> &str {
                &self.name
            }
            fn set_name(&mut self, name: String) {
                self.name = name;
            }
            fn set_property(&mut self, key: &str, v: &Variant) -> bool {
                match key {
                    "max_hp" => v.as_f64().map(|x| self.hp = x).is_some(),
                    "speed" => v.as_f64().is_some(),
                    "size" => v.as_vec2().map(|x| self.size = x).is_some(),
                    "visible" => v.as_bool().map(|x| self.visible = x).is_some(),
                    "z" => v.as_f64().map(|x| self.z = x as f32).is_some(),
                    _ => false,
                }
            }
        }

        impl Node for $t {
            fn z(&self) -> f32 {
                self.z
            }
            fn visible(&self) -> bool {
                self.visible
            }
        }
    };
}

thing!(Player);
thing!(Block);

fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    db.register_node_with(|| Player {
        visible: true,
        ..Default::default()
    });
    db.register_node_with(|| Block {
        visible: true,
        ..Default::default()
    });
    db
}

const FIXTURE: &str = include_str!("../../../assets/test_fixtures/player.escene");

#[test]
fn fixture_round_trips() {
    let a = PackedScene::from_ron(FIXTURE).unwrap();
    let b = PackedScene::from_ron(&a.to_ron()).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.root_template_class(), "Player");
}

#[test]
fn fixture_instantiates() {
    let db = classes();
    let scene = PackedScene::from_ron(FIXTURE).unwrap();
    let mut tree = NodeTree::new();
    let root = scene.instantiate(&db, &mut tree).unwrap();
    tree.set_root(root);

    assert_eq!(tree.children(root).len(), 2);
    let sprite = tree.find(root, "Sprite").unwrap();
    assert_eq!(tree.get(sprite).unwrap().z(), 1.0);
    assert!(tree.find(root, "Sprite/Gun").is_some());
    let hitbox = tree.find(root, "Hitbox").unwrap();
    assert!(!tree.get(hitbox).unwrap().visible());
}

#[test]
fn rejects_bad_input() {
    let bad = |s: &str| PackedScene::from_ron(s).unwrap_err();
    assert_eq!(
        bad(r#"(format: 2, uid: "u", nodes: [(name: "A", class: "C")])"#),
        SceneError::UnsupportedFormat(2)
    );
    assert!(matches!(
        bad(r#"(format: 1, uid: "u", nodes: [(name: "A/B", class: "C")])"#),
        SceneError::InvalidName(_)
    ));
    assert!(matches!(
        bad(r#"(format: 1, uid: "u", nodes: [(name: "A", class: "C"),
            (name: "B", class: "C", parent: "."), (name: "B", class: "C", parent: ".")])"#),
        SceneError::InvalidName(_)
    ));
    assert!(matches!(
        bad(
            r#"(format: 1, uid: "u", nodes: [(name: "A", class: "C"), (name: "B", class: "C", parent: "X")])"#
        ),
        SceneError::Parse(_)
    ));
    assert!(matches!(bad("(nonsense"), SceneError::Parse(_)));
}

#[test]
fn unregistered_class_leaves_tree_untouched() {
    let scene = PackedScene::from_ron(FIXTURE).unwrap();
    let mut tree = NodeTree::new();
    let err = scene.instantiate(&ClassDB::new(), &mut tree).unwrap_err();
    assert_eq!(err, SceneError::ClassNotRegistered("Player".into()));
    assert_eq!(tree.len(), 0);
}

#[test]
fn instantiate_into_attaches() {
    let db = classes();
    let scene = PackedScene::from_ron(FIXTURE).unwrap();
    let mut tree = NodeTree::new();
    let host = tree.insert(Player::default());
    tree.set_root(host);
    let sub = scene.instantiate_into(&db, &mut tree, host).unwrap();
    assert_eq!(tree.parent(sub), Some(host));
}

#[test]
fn scene_loads_through_the_asset_server() {
    let dir = std::env::temp_dir().join(format!("ember-scene-assets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("player.escene"), FIXTURE).unwrap();
    let server = ember_assets::AssetServer::new(&dir).unwrap();
    let handle = server.scene("player.escene").unwrap();
    assert_eq!(handle.get().root_template_class(), "Player");
    assert!(server.uid_of("player.escene").is_some());
}

fn scene_dir(tag: &str, files: &[(&str, &str)]) -> ember_assets::AssetServer {
    let dir = std::env::temp_dir().join(format!("ember-inst-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
    ember_assets::AssetServer::new(&dir).unwrap()
}

#[test]
fn nested_instance_is_built_and_overridden() {
    let level = r#"(format: 1, uid: "uid://level_00001", nodes: [
        (name: "Level", class: "Block"),
        (name: "Hero", instance: "player.escene", parent: ".", z: 3.0),
    ])"#;
    let server = scene_dir("ok", &[("player.escene", FIXTURE), ("level.escene", level)]);
    let db = classes();
    let mut tree = NodeTree::new();
    let scene = server.scene("level.escene").unwrap();
    let root = scene
        .get()
        .instantiate_with(&db, &server, &mut tree)
        .unwrap();
    tree.set_root(root);

    let hero = tree.find(root, "Hero").unwrap();
    assert_eq!(tree.get(hero).unwrap().z(), 3.0);
    assert!(tree.find(root, "Hero/Sprite/Gun").is_some());
}

#[test]
fn instance_cycle_is_rejected_and_leaves_tree_empty() {
    let a = r#"(format: 1, uid: "uid://a_00001", nodes: [
        (name: "A", class: "Block"), (name: "B", instance: "b.escene", parent: "."),
    ])"#;
    let b = r#"(format: 1, uid: "uid://b_00001", nodes: [
        (name: "B", class: "Block"), (name: "A", instance: "a.escene", parent: "."),
    ])"#;
    let server = scene_dir("cycle", &[("a.escene", a), ("b.escene", b)]);
    let mut tree = NodeTree::new();
    let scene = server.scene("a.escene").unwrap();
    let err = scene
        .get()
        .instantiate_with(&classes(), &server, &mut tree)
        .unwrap_err();
    assert!(matches!(err, SceneError::InstanceCycle(_)), "{err}");
    assert_eq!(tree.len(), 0);
}

#[test]
fn a_copied_scene_inside_its_original_names_the_shared_uid() {
    // `copy.escene` was copied from `piece.escene` outside the editor,
    // so it kept the uid; the original then got the copy placed in it.
    let level = r#"(format: 1, uid: "uid://level_00001", nodes: [
        (name: "Level", class: "Block"), (name: "Piece", instance: "piece.escene", parent: "."),
    ])"#;
    let piece = r#"(format: 1, uid: "uid://piece_00001", nodes: [
        (name: "Piece", class: "Block"), (name: "Copy", instance: "copy.escene", parent: "."),
    ])"#;
    let copy = r#"(format: 1, uid: "uid://piece_00001", nodes: [(name: "Copy", class: "Block")])"#;
    let server = scene_dir(
        "shared_uid",
        &[
            ("level.escene", level),
            ("piece.escene", piece),
            ("copy.escene", copy),
        ],
    );
    let mut tree = NodeTree::new();
    let err = server
        .scene("level.escene")
        .unwrap()
        .get()
        .instantiate_with(&classes(), &server, &mut tree)
        .unwrap_err();
    assert_eq!(
        err,
        SceneError::SharedUid {
            uid: "uid://piece_00001".into(),
            first: "piece.escene".into(),
            second: "copy.escene".into(),
        }
    );
    let text = err.to_string();
    assert!(
        text.contains("copy.escene") && text.contains("new one"),
        "{text}"
    );
    assert_eq!(tree.len(), 0);

    // From the editor's placement the outer scene has no file name: the
    // cycle error then says it may be a copy, and names the file.
    let mut other = NodeTree::new();
    let err = PackedScene::from_ron(copy)
        .unwrap()
        .instantiate_instance("piece.escene", &classes(), &server, &mut other)
        .unwrap_err();
    let SceneError::InstanceCycle(text) = &err else {
        panic!("{err}");
    };
    assert!(
        text.contains("(piece.escene)") && text.contains("copy"),
        "{text}"
    );
}

#[test]
fn instance_without_asset_server_or_with_both_fields_fails() {
    let s = r#"(format: 1, uid: "u", nodes: [
        (name: "A", class: "Block"), (name: "B", instance: "x.escene", parent: "."),
    ])"#;
    let scene = PackedScene::from_ron(s).unwrap();
    let mut tree = NodeTree::new();
    assert!(matches!(
        scene.instantiate(&classes(), &mut tree),
        Err(SceneError::Asset(_))
    ));
    assert_eq!(tree.len(), 0);
    assert!(
        PackedScene::from_ron(
            r#"(format: 1, uid: "u", nodes: [(name: "A", class: "Block", instance: "x.escene")])"#
        )
        .is_err()
    );
}

/// ADR-060: a `SceneSet` resolves `instance:` from memory, a tracked
/// build marks the instance root and what it owns, and a resave writes
/// the entry back as `instance:` with only its overrides.
#[test]
fn tracked_instances_resave_as_instances() {
    let level = r#"(format: 1, uid: "uid://level_00002", nodes: [
        (name: "Level", class: "Block"),
        (name: "Hero", instance: "player.escene", parent: ".", z: 3.0),
    ])"#;
    let set = SceneSet::new().with("player.escene", FIXTURE).unwrap();
    assert_eq!(set.len(), 1);
    let scene = PackedScene::from_ron(level).unwrap();
    let db = classes();
    let mut tree = NodeTree::new();
    let t = scene
        .instantiate_tracked_with(&db, Some(&set), &mut tree)
        .unwrap();
    let hero = tree.find(t.root, "Hero").unwrap();
    let gun = tree.find(t.root, "Hero/Sprite/Gun").unwrap();
    let inst = t.origins[&hero].instance.as_ref().unwrap();
    assert_eq!(inst.path, "player.escene");
    assert_eq!(t.origins[&gun].owner, Some(hero));
    assert_eq!(t.origins[&hero].owner, None);

    let again = scene.resave(&tree, t.root, &db, &t.origins).unwrap();
    assert_eq!(again, scene, "nothing changed, nothing new written");

    // An override is written; the nested nodes never are.
    tree.get_mut(hero)
        .unwrap()
        .set_property("z", &Variant::Float(5.0));
    let text = scene
        .resave(&tree, t.root, &db, &t.origins)
        .unwrap()
        .to_ron();
    assert!(text.contains("z: 5.0"), "{text}");
    assert!(text.contains("instance: \"player.escene\""), "{text}");
    assert!(!text.contains("Gun"), "{text}");
    // Without origins (`from_tree`) the nodes are written inline.
    let inline = PackedScene::from_tree(&tree, t.root, &db, "uid://x")
        .unwrap()
        .to_ron();
    assert!(
        inline.contains("Gun") && !inline.contains("instance:"),
        "{inline}"
    );

    // A scene the set lacks, and placing a scene into itself.
    let mut other = NodeTree::new();
    assert!(matches!(
        scene.instantiate_instance("none.escene", &db, &set, &mut other),
        Err(SceneError::Asset(_))
    ));
    let selfish = SceneSet::new().with("level.escene", level).unwrap();
    assert!(matches!(
        scene.instantiate_instance("level.escene", &db, &selfish, &mut other),
        Err(SceneError::InstanceCycle(_))
    ));
    let placed = scene
        .instantiate_instance("player.escene", &db, &set, &mut other)
        .unwrap();
    assert!(placed.origins[&placed.root].instance.is_some());
    assert_eq!(other.len(), tree.len() - 1, "the player's nodes, no level");
}

/// An instance entry's keys that its root doesn't have go to the nested
/// scene's script as exported fields, over the nested scene's own, and
/// resave as written (ADR-086).
#[test]
fn an_instance_entry_overrides_the_nested_script_exports() {
    let coin = r#"(format: 1, uid: "uid://coin_00001", nodes: [
        (name: "Coin", class: "Block", script: "scripts/coin.luau",
         properties: {"worth": Int(1), "shine": Bool(true)}),
    ])"#;
    let level = r#"(format: 1, uid: "uid://level_00003", nodes: [
        (name: "Level", class: "Block"),
        (name: "Gold", instance: "coin.escene", parent: ".",
         properties: {"worth": Int(5), "size": Vec2(2.0, 2.0)}),
        (name: "Plain", instance: "coin.escene", parent: "."),
    ])"#;
    let set = SceneSet::new().with("coin.escene", coin).unwrap();
    let scene = PackedScene::from_ron(level).unwrap();
    let db = classes();
    let mut tree = NodeTree::new();
    let t = scene
        .instantiate_tracked_with(&db, Some(&set), &mut tree)
        .unwrap();
    let gold = tree.find(t.root, "Gold").unwrap();
    let script = tree.script(gold).unwrap();
    assert_eq!(script.path, "scripts/coin.luau");
    assert_eq!(script.overrides.get("worth"), Some(&Variant::Int(5)));
    assert_eq!(script.overrides.get("shine"), Some(&Variant::Bool(true)));
    assert!(
        !script.overrides.contains_key("size"),
        "a property of the node"
    );
    let plain = tree.find(t.root, "Plain").unwrap();
    let script = tree.script(plain).unwrap();
    assert_eq!(script.overrides.get("worth"), Some(&Variant::Int(1)));

    let again = scene.resave(&tree, t.root, &db, &t.origins).unwrap();
    assert_eq!(again, scene, "written back as it was");
}
