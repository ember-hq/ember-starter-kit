//! Pause, time scale and process modes (v0.3 U3): while the tree is
//! paused only `Always` nodes process, a mode is inherited down the
//! tree, and the time scale multiplies every `dt`.

mod common;

use common::{Harness, Log, Recorder, entries, new_log};
use ember_scene::ProcessMode;
use ember_scene::prelude::*;

/// root ─ game ─ player
///      └ menu ─ button
fn tree(log: &Log) -> (NodeTree, [NodeId; 4]) {
    let mut tree = NodeTree::with_root(Recorder::new("root", log));
    let root = tree.root().unwrap();
    let ids = ["game", "player", "menu", "button"].map(|n| tree.insert(Recorder::new(n, log)));
    let [game, player, menu, button] = ids;
    tree.attach(game, root).unwrap();
    tree.attach(player, game).unwrap();
    tree.attach(menu, root).unwrap();
    tree.attach(button, menu).unwrap();
    (tree, ids)
}

fn processed(log: &Log) -> Vec<String> {
    entries(log)
        .into_iter()
        .filter(|e| e.ends_with(":process") || e.ends_with(":physics"))
        .collect()
}

#[test]
fn paused_only_always_nodes_and_their_children_process() {
    let log = new_log();
    let (mut tree, [_, _, menu, button]) = tree(&log);
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    tree.set_process_mode(menu, ProcessMode::Always);
    assert!(tree.runs_while_paused(button), "inherited from the menu");
    tree.set_paused(true);
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    tree.physics_process(&mut h.servers(), 0.1);
    assert_eq!(
        processed(&log),
        [
            "menu:process",
            "button:process",
            "menu:physics",
            "button:physics"
        ]
    );

    // A child may opt out of its parent's mode.
    tree.set_process_mode(button, ProcessMode::Pausable);
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    assert_eq!(processed(&log), ["menu:process"]);

    // Resumed: everyone again.
    tree.set_paused(false);
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    assert_eq!(processed(&log).len(), 5);
}

#[test]
fn the_time_scale_multiplies_dt_and_the_clock() {
    let log = new_log();
    let (mut tree, _) = tree(&log);
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let s = seen.clone();
    let probe = tree.insert(common::Script::new("probe", move |ctx| {
        s.lock().unwrap().push(ctx.delta());
    }));
    let root = tree.root().unwrap();
    tree.attach(probe, root).unwrap();
    tree.set_time_scale(0.5);
    tree.process(&mut h.servers(), 0.2);
    assert_eq!(*seen.lock().unwrap(), [0.1]);
    assert!((tree.time() - 0.1).abs() < 1e-6);
    // Out-of-range scales freeze time instead of running it backwards.
    tree.set_time_scale(-3.0);
    assert_eq!(tree.time_scale(), 0.0);
    tree.set_time_scale(f32::NAN);
    assert_eq!(tree.time_scale(), 0.0);
}

#[test]
fn a_removed_node_forgets_its_mode() {
    let log = new_log();
    let (mut tree, [_, _, menu, _]) = tree(&log);
    let mut h = Harness::new();
    tree.set_process_mode(menu, ProcessMode::Always);
    tree.remove(menu);
    tree.flush(&mut h.servers());
    assert_eq!(tree.process_mode(menu), ProcessMode::Inherit);
}

#[test]
fn a_disabled_node_and_everything_under_it_stop() {
    let log = new_log();
    let (mut tree, [game, player, menu, button]) = tree(&log);
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    tree.set_process_mode(game, ProcessMode::Disabled);
    assert!(tree.is_process_disabled(player), "inherited from game");
    assert!(!tree.is_process_disabled(menu));
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    tree.physics_process(&mut h.servers(), 0.1);
    assert_eq!(
        processed(&log),
        [
            "root:process",
            "menu:process",
            "button:process",
            "root:physics",
            "menu:physics",
            "button:physics"
        ]
    );

    // A child's own `Always` does not escape a disabled parent, paused
    // tree or not.
    tree.set_process_mode(player, ProcessMode::Always);
    tree.set_paused(true);
    assert!(!tree.runs_while_paused(player));
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    assert_eq!(processed(&log), Vec::<String>::new());

    // Back to `Inherit`: it runs again.
    tree.set_paused(false);
    tree.set_process_mode(game, ProcessMode::Inherit);
    log.lock().unwrap().clear();
    tree.process(&mut h.servers(), 0.1);
    assert_eq!(processed(&log).len(), 5);
    let _ = button;
}

#[test]
fn a_disabled_timer_does_not_count() {
    use ember_scene::Timer;
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let timer = tree.insert(Timer::new(0.5).autostarting());
    tree.attach(timer, root).unwrap();
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    tree.set_process_mode(timer, ProcessMode::Disabled);
    for _ in 0..10 {
        tree.process(&mut h.servers(), 0.1);
    }
    let left = |tree: &NodeTree| tree.get_as::<Timer>(timer).unwrap().time_left();
    assert_eq!(left(&tree), 0.5, "held still while disabled");
    tree.set_process_mode(timer, ProcessMode::Inherit);
    tree.process(&mut h.servers(), 0.1);
    assert!(left(&tree) < 0.5, "counts again");
}

#[test]
fn process_modes_have_names() {
    for mode in ProcessMode::ALL {
        assert_eq!(ProcessMode::from_name(mode.name()), Some(mode));
    }
    assert_eq!(ProcessMode::from_name("sometimes"), None);
}

const PAUSED_SCENE: &str = r#"(
    format: 1,
    uid: "uid://paused",
    nodes: [
        (
            name: "Root",
            class: "Node2D",
        ),
        (
            name: "Glow",
            class: "Tween",
            parent: ".",
            process_mode: "disabled",
        ),
        (
            name: "Clock",
            class: "Timer",
            parent: ".",
        ),
    ],
)"#;

fn builtin() -> ember_core::ClassDB {
    let mut db = ember_core::ClassDB::new();
    ember_scene::register_builtin(&mut db);
    db
}

#[test]
fn the_mode_saves_and_loads() {
    let db = builtin();
    let scene = ember_scene::PackedScene::from_ron(PAUSED_SCENE).unwrap();
    let mut tree = NodeTree::new();
    let tracked = scene.instantiate_tracked(&db, &mut tree).unwrap();
    let root = tracked.root;
    let glow = tree.find(root, "Glow").unwrap();
    let clock = tree.find(root, "Clock").unwrap();
    assert_eq!(tree.process_mode(glow), ProcessMode::Disabled);
    assert_eq!(tree.process_mode(clock), ProcessMode::Inherit);

    // Unchanged, it saves to the same text; only a mode other than
    // `inherit` is written (ADR-092).
    let resaved = scene.resave(&tree, root, &db, &tracked.origins).unwrap();
    assert_eq!(resaved.to_ron(), scene.to_ron());
    tree.set_process_mode(glow, ProcessMode::Inherit);
    tree.set_process_mode(clock, ProcessMode::Always);
    let text = scene
        .resave(&tree, root, &db, &tracked.origins)
        .unwrap()
        .to_ron();
    assert_eq!(text.matches("process_mode").count(), 1, "{text}");
    assert!(text.contains("process_mode: \"always\""), "{text}");

    // `from_tree` writes it too.
    let full = ember_scene::PackedScene::from_tree(&tree, root, &db, "uid://x").unwrap();
    let mut again = NodeTree::new();
    let back = full.instantiate(&db, &mut again).unwrap();
    let clock = again.find(back, "Clock").unwrap();
    assert_eq!(again.process_mode(clock), ProcessMode::Always);
}

#[test]
fn an_unknown_mode_is_a_parse_error() {
    let text = PAUSED_SCENE.replace("\"disabled\"", "\"sleepy\"");
    let err = ember_scene::PackedScene::from_ron(&text).unwrap_err();
    assert!(err.to_string().contains("sleepy"), "{err}");
}
