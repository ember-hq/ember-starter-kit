//! `Node::draw_after_children` (ADR-035): runs after the subtree, with
//! the node's own z restored, and not for hidden nodes. A node that
//! brackets its subtree (`draws_with_children`) keeps it in tree order;
//! otherwise every node goes by its z (v0.3 U3).

use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::prelude::*;
use ember_servers::{MockRenderer, RecordedCall, RenderingServer};
use glam::Vec2;
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<String>>>;

#[derive(Node)]
#[class_name = "Wrap"]
struct Wrap {
    name: String,
    z: f32,
    visible: bool,
    brackets: bool,
    log: Log,
}

impl Wrap {
    fn new(name: &str, z: f32, log: &Log) -> Self {
        Self {
            name: name.into(),
            z,
            visible: true,
            brackets: true,
            log: Arc::clone(log),
        }
    }
}

impl Node for Wrap {
    fn z(&self) -> f32 {
        self.z
    }
    fn visible(&self) -> bool {
        self.visible
    }
    fn draws_with_children(&self) -> bool {
        self.brackets
    }
    fn draw(&self, _ctx: &mut DrawContext) {
        self.log.lock().unwrap().push(format!("{}:draw", self.name));
    }
    fn draw_after_children(&self, _ctx: &mut DrawContext) {
        self.log
            .lock()
            .unwrap()
            .push(format!("{}:after", self.name));
    }
}

fn tree(log: &Log) -> NodeTree {
    let mut tree = NodeTree::with_root(Wrap::new("root", 0.0, log));
    let root = tree.root().unwrap();
    let a = tree.insert(Wrap::new("a", 1.0, log));
    let a1 = tree.insert(Wrap::new("a1", 2.0, log));
    let b = tree.insert(Wrap::new("b", 3.0, log));
    tree.attach(a, root).unwrap();
    tree.attach(a1, a).unwrap();
    tree.attach(b, root).unwrap();
    tree
}

#[test]
fn after_children_runs_once_the_subtree_has_drawn() {
    let log = Log::default();
    let tree = tree(&log);
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    assert_eq!(
        *log.lock().unwrap(),
        [
            "root:draw",
            "a:draw",
            "a1:draw",
            "a1:after",
            "a:after",
            "b:draw",
            "b:after",
            "root:after"
        ]
    );
}

#[test]
fn after_children_restores_the_nodes_z() {
    let log = Log::default();
    let tree = tree(&log);
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    let zs: Vec<f32> = render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::SetZ(z) => Some(*z),
            _ => None,
        })
        .collect();
    // root, a, a1, a again (after a1), b, root again (after b).
    // a1 says 2, over a's 1.
    assert_eq!(zs, [0.0, 1.0, 3.0, 1.0, 3.0, 0.0]);
}

#[test]
fn hidden_nodes_skip_after_children() {
    let log = Log::default();
    let mut tree = NodeTree::with_root(Wrap::new("root", 0.0, &log));
    let root = tree.root().unwrap();
    let mut hidden = Wrap::new("hidden", 0.0, &log);
    hidden.visible = false;
    let h = tree.insert(hidden);
    tree.attach(h, root).unwrap();
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    assert_eq!(*log.lock().unwrap(), ["root:draw", "root:after"]);
}

#[test]
fn without_brackets_every_node_goes_by_its_z() {
    let log = Log::default();
    // root 0 ─ a 1 ─ a1 2
    //        └ b 3       ; b first in z order below a1? No: a1 is 2, b 3.
    // Give a1 the highest z instead: it then draws after b, and its
    // parent's `after` stays at the parent's z, after its subtree there.
    let mut tree = NodeTree::with_root(Wrap::new("root", 0.0, &log));
    let root = tree.root().unwrap();
    let mut a = Wrap::new("a", 1.0, &log);
    let mut a1 = Wrap::new("a1", 5.0, &log);
    let mut b = Wrap::new("b", -1.0, &log);
    for w in [&mut a, &mut a1, &mut b] {
        w.brackets = false;
    }
    let (a, a1, b) = (tree.insert(a), tree.insert(a1), tree.insert(b));
    tree.attach(a, root).unwrap();
    tree.attach(a1, a).unwrap();
    tree.attach(b, root).unwrap();
    // The root brackets its subtree, so the test's root is plain here.
    tree.get_as_mut::<Wrap>(root).unwrap().brackets = false;
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    assert_eq!(
        *log.lock().unwrap(),
        [
            "b:draw",
            "b:after", // z -1
            "root:draw",
            "root:after", // z 0
            "a:draw",
            "a:after", // z 1
            "a1:draw",
            "a1:after", // z 5
        ]
    );
}

#[test]
fn a_childs_z_counts_from_its_parents() {
    // A sky layer at -9 whose picture says nothing, and a forge at -2
    // before it in the tree: the picture stays behind the forge.
    let log = Log::default();
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let mut add = |name: &str, z: f32, parent| {
        let mut w = Wrap::new(name, z, &log);
        w.brackets = false;
        let id = tree.insert(w);
        tree.attach(id, parent).unwrap();
        id
    };
    add("forge", -2.0, root);
    let sky = add("sky", -9.0, root);
    let picture = add("picture", 0.0, sky);
    let star = add("star", 1.0, sky);
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    let drawn: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .filter_map(|l| l.strip_suffix(":draw").map(str::to_string))
        .collect();
    assert_eq!(drawn, ["sky", "picture", "star", "forge"]);
    assert_eq!(tree.global_z(picture), -9.0);
    assert_eq!(tree.global_z(star), -8.0);
}

#[test]
fn a_child_with_a_lower_z_draws_behind_its_parent_in_its_own_space() {
    // A halo under the forge: the forge at z 0, its halo child at -1,
    // both drawn where the forge stands.
    let log = Log::default();
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let forge = tree.insert(Node2D::new().at(Vec2::new(40.0, 0.0)));
    let mut halo = Wrap::new("halo", -1.0, &log);
    halo.brackets = false;
    let halo = tree.insert(halo);
    let mut top = Wrap::new("top", 0.0, &log);
    top.brackets = false;
    let top = tree.insert(top);
    tree.attach(forge, root).unwrap();
    tree.attach(top, forge).unwrap();
    tree.attach(halo, forge).unwrap();
    let mut render = MockRenderer::new();
    render.begin_frame(Rect::new(0.0, 0.0, 100.0, 100.0));
    tree.draw(&mut DrawContext::new(&mut render));
    assert_eq!(
        *log.lock().unwrap(),
        ["halo:draw", "halo:after", "top:draw", "top:after"]
    );
    // Each in the forge's space.
    let pushes: Vec<_> = render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::PushTransform(t) => Some(t.translation),
            _ => None,
        })
        .collect();
    assert!(
        pushes.iter().all(|p| *p == Vec2::new(40.0, 0.0)),
        "{pushes:?}"
    );
}
