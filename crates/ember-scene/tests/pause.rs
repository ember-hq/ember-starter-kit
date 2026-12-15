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
