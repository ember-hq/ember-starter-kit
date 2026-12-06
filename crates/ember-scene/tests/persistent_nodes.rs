//! Persistent nodes across a scene change (ADR-059), headless on mocks.
//!
//! A persistent node is a floating subtree the tree keeps through every
//! `apply_scene_change`. It is readied, processed and drawn before the
//! scene, persistent nodes in the order they were made persistent, and
//! any scene reaches it by name: `ctx.persistent::<T>("Progress")`.

mod common;
use common::*;
use ember_core::math::Rect;
use ember_core::{MainLoop, Object};
use ember_scene::prelude::*;
use ember_servers::{MockAudio, MockRenderer};
use std::any::Any;

type Loop = SceneLoop<MockRenderer, MockAudio>;

fn scene_loop(tree: NodeTree) -> Loop {
    SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    )
}

/// What Moon Gate's `Progress` will be: stars that outlive each level.
struct Progress {
    name: String,
    stars: u32,
    log: Log,
}

impl Progress {
    fn new(log: &Log) -> Self {
        Self {
            name: "Progress".into(),
            stars: 0,
            log: log.clone(),
        }
    }

    fn push(&self, event: &str) {
        self.log.lock().unwrap().push(format!("Progress:{event}"));
    }
}

impl Object for Progress {
    fn class_name() -> &'static str {
        "Progress"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl NodeName for Progress {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl Node for Progress {
    fn ready(&mut self, _ctx: &mut NodeContext) {
        self.push("ready");
    }
    fn process(&mut self, _dt: f32, _ctx: &mut NodeContext) {
        self.push("process");
    }
    fn draw(&self, _ctx: &mut DrawContext) {
        self.push("draw");
    }
    fn finalize(&mut self) {
        self.push("finalize");
    }
}

/// A star earned in a level, heard by `Progress`.
struct StarEarned;

fn stars(l: &Loop) -> u32 {
    l.tree.persistent::<Progress>("Progress").unwrap().stars
}

fn count(log: &Log, entry: &str) -> usize {
    entries(log).iter().filter(|e| *e == entry).count()
}

/// Level `n` of `last`: each `process` it logs `level<n>:process`, adds
/// a star through `ctx.persistent_mut`, and moves on to the next level
/// once (the last level stays).
fn level(n: u32, last: u32, log: &Log) -> SceneChange {
    let log = log.clone();
    SceneChange::build(move |tree, _| {
        let name = format!("level{n}");
        let mut moved = false;
        let script = Script::new(&name.clone(), move |ctx| {
            log.lock().unwrap().push(format!("{name}:process"));
            ctx.persistent_mut::<Progress>("Progress").unwrap().stars += 1;
            if n < last && !moved {
                moved = true;
                ctx.change_scene(level(n + 1, last, &log));
            }
        });
        Ok(tree.insert(script))
    })
}

/// A tree with a persistent `Progress` (and a child), whose scene is
/// level 1 of `last`.
fn game(last: u32, log: &Log) -> (NodeTree, NodeId, NodeId) {
    let mut t = NodeTree::new();
    let progress = t.insert(Progress::new(log));
    let music = t.insert(Recorder::new("music", log));
    t.attach(music, progress).unwrap();
    t.make_persistent(progress).unwrap();
    t.change_scene(level(1, last, log));
    (t, progress, music)
}

#[test]
fn it_survives_a_chain_of_scene_changes() {
    let log = new_log();
    let (tree, progress, music) = game(4, &log);
    let mut l = scene_loop(tree);
    assert!(l.init());
    let first = l.tree.root().unwrap();
    for _ in 0..4 {
        assert!(l.process(0.016));
    }
    assert!(l.take_scene_error().is_none());
    assert_eq!(l.tree.get(l.tree.root().unwrap()).unwrap().name(), "level4");
    assert!(!l.tree.contains(first), "the old levels are gone");
    // the same node, with its child, its state built across the levels
    assert_eq!(l.tree.persistent_nodes(), [progress]);
    assert_eq!(l.tree.children(progress), [music]);
    assert_eq!(stars(&l), 4);
    assert_eq!(count(&log, "Progress:finalize"), 0);
    assert_eq!(count(&log, "music:finalize"), 0);
    assert_eq!(l.tree.len(), 3);
}

#[test]
fn it_keeps_its_groups_and_signal_connections() {
    let log = new_log();
    let mut t = NodeTree::new();
    let progress = t.insert(Progress::new(&log));
    t.make_persistent(progress).unwrap();
    t.add_to_group(progress, "saved");
    t.connect::<StarEarned>(progress, |ctx, _| {
        let me = ctx.current_id();
        ctx.tree().get_as_mut::<Progress>(me).unwrap().stars += 1;
    });
    // every level emits a star, then asks for the next level
    fn emitter(n: u32) -> SceneChange {
        SceneChange::build(move |tree, _| {
            let mut moved = false;
            let s = Script::new(&format!("level{n}"), move |ctx| {
                ctx.emit(StarEarned);
                if !moved {
                    moved = true;
                    ctx.change_scene(emitter(n + 1));
                }
            });
            let id = tree.insert(s);
            tree.add_to_group(id, "level");
            Ok(id)
        })
    }
    t.change_scene(emitter(1));
    let mut l = scene_loop(t);
    l.init();
    for _ in 0..3 {
        l.process(0.016);
    }
    assert_eq!(stars(&l), 3, "the handler ran in each of the 3 levels");
    assert_eq!(l.tree.nodes_in_group("saved"), [progress]);
    assert_eq!(l.tree.groups_of(progress), ["saved"]);
    // the old levels left their group; only the current one is in it
    assert_eq!(l.tree.nodes_in_group("level"), [l.tree.root().unwrap()]);
}

#[test]
fn ready_runs_once() {
    let log = new_log();
    let (tree, progress, _) = game(3, &log);
    let mut l = scene_loop(tree);
    l.init();
    for _ in 0..3 {
        l.process(0.016);
    }
    assert_eq!(count(&log, "Progress:ready"), 1);
    assert_eq!(count(&log, "music:ready"), 1);

    // a node it gets later is readied, once, without readying it again
    let spawned = l.tree.insert(Recorder::new("jingle", &log));
    l.tree.attach(spawned, progress).unwrap();
    l.process(0.016);
    l.process(0.016);
    assert_eq!(count(&log, "jingle:ready"), 1);
    assert_eq!(count(&log, "Progress:ready"), 1);
}

#[test]
fn persistent_nodes_run_before_the_scene_in_the_order_added() {
    let log = new_log();
    let mut t = NodeTree::new();
    let root = t.insert(Recorder::new("scene", &log));
    t.set_root(root);
    let progress = t.insert(Recorder::new("progress", &log));
    let music = t.insert(Recorder::new("music", &log));
    let track = t.insert(Recorder::new("track", &log));
    t.attach(track, music).unwrap();
    t.make_persistent(music).unwrap();
    t.make_persistent(progress).unwrap();
    let mut l = scene_loop(t);

    l.init();
    assert_eq!(
        entries(&log),
        [
            "track:ready",
            "music:ready",
            "progress:ready",
            "scene:ready"
        ]
    );
    log.lock().unwrap().clear();

    l.physics_process(1.0 / 60.0);
    l.process(0.016);
    l.draw();
    let order = ["music", "track", "progress", "scene"];
    let expect: Vec<String> = ["physics", "process", "draw"]
        .iter()
        .flat_map(|pass| order.iter().map(move |n| format!("{n}:{pass}")))
        .collect();
    assert_eq!(entries(&log), expect);
}

#[test]
fn it_can_be_removed_explicitly() {
    let log = new_log();
    let (tree, progress, music) = game(1, &log);
    let mut l = scene_loop(tree);
    l.init();

    // from code
    assert!(l.tree.remove(progress).is_some());
    assert_eq!(
        entries(&log)[entries(&log).len() - 2..],
        ["music:finalize", "Progress:finalize"]
    );
    assert!(l.tree.persistent_nodes().is_empty());
    assert!(!l.tree.contains(music));
    assert!(l.tree.persistent::<Progress>("Progress").is_none());

    // from a node, with ctx.despawn
    let log = new_log();
    let mut t = NodeTree::new();
    let progress = t.insert(Progress::new(&log));
    t.make_persistent(progress).unwrap();
    let mut asked = false;
    t.change_scene(SceneChange::build(move |tree, _| {
        Ok(tree.insert(Script::new("quit_to_title", move |ctx| {
            if !asked {
                asked = true;
                let id = ctx.tree().find_persistent("Progress").unwrap();
                ctx.despawn(id);
            }
        })))
    }));
    let mut l = scene_loop(t);
    l.init();
    l.process(0.016);
    assert_eq!(count(&log, "Progress:finalize"), 1);
    assert!(l.tree.persistent_nodes().is_empty());
    l.process(0.016);
    assert_eq!(
        count(&log, "Progress:process"),
        1,
        "not processed once gone"
    );
}

#[test]
fn a_failed_scene_change_leaves_it_alone() {
    let log = new_log();
    let (tree, progress, music) = game(1, &log);
    let mut l = scene_loop(tree);
    l.init();
    l.process(0.016);
    let level = l.tree.root().unwrap();
    l.tree.change_scene(SceneChange::build(|tree, _| {
        let _half = tree.insert(Recorder::new("half", &new_log()));
        Err(SceneError::Parse("level 2 is missing".into()))
    }));
    log.lock().unwrap().clear();
    l.process(0.016);

    assert!(matches!(l.take_scene_error(), Some(SceneError::Parse(_))));
    assert_eq!(l.tree.root(), Some(level));
    assert_eq!(l.tree.persistent_nodes(), [progress]);
    assert_eq!(l.tree.children(progress), [music]);
    assert_eq!(stars(&l), 2);
    assert_eq!(
        entries(&log),
        ["Progress:process", "music:process", "level1:process"]
    );
}

#[test]
fn a_boot_scene_makes_its_node_persistent_from_ctx() {
    let log = new_log();
    let l2 = log.clone();
    let mut booted = false;
    let tree = NodeTree::with_root(Script::new("boot", move |ctx| {
        if booted {
            return;
        }
        booted = true;
        let progress = ctx.spawn(Progress::new(&l2));
        ctx.make_persistent(progress);
        ctx.change_scene(level(1, 2, &l2));
    }));
    let mut l = scene_loop(tree);
    l.init();
    l.process(0.016); // boot: spawns Progress, asks for level 1
    l.process(0.016); // level 1: a star, asks for level 2
    l.process(0.016); // level 2: a star
    assert_eq!(l.tree.get(l.tree.root().unwrap()).unwrap().name(), "level2");
    assert_eq!(stars(&l), 2);
    assert_eq!(count(&log, "Progress:ready"), 1);
    assert_eq!(count(&log, "Progress:finalize"), 0);
}

#[test]
fn make_persistent_rules() {
    let log = new_log();
    let mut t = NodeTree::new();
    let root = t.insert(Recorder::new("scene", &log));
    t.set_root(root);
    let child = t.insert(Recorder::new("hud", &log));
    t.attach(child, root).unwrap();

    // the root cannot be persistent; an attached node leaves its parent
    assert_eq!(t.make_persistent(root), Err(SceneError::IsRoot(root)));
    t.make_persistent(child).unwrap();
    assert_eq!(t.parent(child), None);
    assert!(t.children(root).is_empty());
    assert!(t.is_persistent(child));
    // again: a no-op that keeps its place
    t.make_persistent(child).unwrap();
    assert_eq!(t.persistent_nodes(), [child]);

    // names are unique among persistent nodes
    let twin = t.insert(Recorder::new("hud", &log));
    assert_eq!(
        t.make_persistent(twin),
        Err(SceneError::DuplicatePersistent("hud".into()))
    );
    assert!(!t.is_persistent(twin));

    // it stays outside the scene: no attach, no reparent, never the root
    assert_eq!(t.attach(child, root), Err(SceneError::IsPersistent(child)));
    assert_eq!(
        t.reparent(child, root),
        Err(SceneError::IsPersistent(child))
    );
    t.set_root(child);
    assert_eq!(t.root(), Some(root));

    // nor the root of a new scene
    let mut h = Harness::new();
    let lib = SceneLibrary::default();
    t.change_scene(SceneChange::build(move |_, _| Ok(child)));
    let result = t.apply_scene_change(&mut h.servers(), &lib).unwrap();
    assert!(matches!(result, Err(SceneError::SceneChange(_))));
    assert_eq!(t.root(), Some(root));
    assert!(t.is_persistent(child));

    // typed access is by name and type
    assert!(t.persistent::<Recorder>("hud").is_some());
    assert!(t.persistent::<Progress>("hud").is_none());
    assert!(t.persistent::<Recorder>("nope").is_none());
    assert_eq!(t.find_persistent("hud"), Some(child));
}

#[test]
fn clear_removes_persistent_nodes_too() {
    let log = new_log();
    let (mut tree, _, _) = game(1, &log);
    tree.clear();
    assert!(tree.is_empty());
    assert!(tree.persistent_nodes().is_empty());
    assert_eq!(count(&log, "Progress:finalize"), 1);
}
