//! Physics nodes, N2 session 1 (ADR-070), headless: collision shapes
//! give their parent a shape, static bodies are registered with the
//! `PhysicsServer` where the tree puts them, and areas report bodies
//! entering and leaving, once each.

mod common;

use common::Harness;
use ember_scene::{
    Area2D, BodyEntered, BodyExited, CollisionShape2D, Node2D, NodeId, NodeTree, PackedScene,
    StaticBody2D, builtin_classes,
};
use ember_servers::{CollisionMask, PhysicsServer, PhysicsShape};
use glam::Vec2;
use std::sync::{Arc, Mutex};

/// What the areas said, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    Entered(NodeId, NodeId),
    Exited(NodeId, NodeId),
}

type Log = Arc<Mutex<Vec<Said>>>;

struct World {
    tree: NodeTree,
    h: Harness,
    log: Log,
    root: NodeId,
}

impl World {
    fn new() -> Self {
        let mut tree = NodeTree::with_root(Node2D::default());
        let root = tree.root().unwrap();
        let log: Log = Arc::default();
        let l = log.clone();
        tree.connect::<BodyEntered>(root, move |_, e| {
            l.lock().unwrap().push(Said::Entered(e.area, e.body));
        });
        let l = log.clone();
        tree.connect::<BodyExited>(root, move |_, e| {
            l.lock().unwrap().push(Said::Exited(e.area, e.body));
        });
        let mut w = Self {
            tree,
            h: Harness::new(),
            log,
            root,
        };
        w.tree.flush(&mut w.h.servers());
        w
    }

    /// Add `node` under `parent` with one collision shape; returns both.
    fn add_with_shape(
        &mut self,
        parent: NodeId,
        node: impl ember_scene::Node,
        shape: CollisionShape2D,
    ) -> (NodeId, NodeId) {
        let id = self.tree.insert(node);
        self.tree.attach(id, parent).unwrap();
        let s = self.tree.insert(shape);
        self.tree.attach(s, id).unwrap();
        (id, s)
    }

    fn area_at(&mut self, at: Vec2, size: f32) -> NodeId {
        let root = self.root;
        self.add_with_shape(
            root,
            Area2D::new().at(at),
            CollisionShape2D::rect(Vec2::splat(size)),
        )
        .0
    }

    fn body_at(&mut self, at: Vec2, size: f32) -> NodeId {
        let root = self.root;
        self.add_with_shape(
            root,
            StaticBody2D::new().at(at),
            CollisionShape2D::rect(Vec2::splat(size)),
        )
        .0
    }

    fn step(&mut self) {
        self.tree.physics_process(&mut self.h.servers(), 1.0 / 60.0);
    }

    fn said(&self) -> Vec<Said> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    fn move_body(&mut self, body: NodeId, to: Vec2) {
        self.tree
            .get_as_mut::<StaticBody2D>(body)
            .unwrap()
            .transform
            .position = to;
    }

    fn area(&self, id: NodeId) -> &Area2D {
        self.tree.get_as::<Area2D>(id).unwrap()
    }
}

#[test]
fn a_body_enters_once_and_exits_once() {
    let mut w = World::new();
    let area = w.area_at(Vec2::ZERO, 20.0);
    let body = w.body_at(Vec2::new(100.0, 0.0), 10.0);
    w.step();
    assert_eq!(w.said(), []);

    w.move_body(body, Vec2::new(5.0, 0.0));
    w.step();
    assert_eq!(w.said(), [Said::Entered(area, body)]);
    assert_eq!(w.area(area).overlapping_bodies(), [body]);
    assert!(w.area(area).overlaps_body(body));

    w.step();
    w.step();
    assert_eq!(w.said(), [], "staying in says nothing");

    w.move_body(body, Vec2::new(100.0, 0.0));
    w.step();
    assert_eq!(w.said(), [Said::Exited(area, body)]);
    assert!(w.area(area).overlapping_bodies().is_empty());
}

#[test]
fn an_area_sees_only_the_layers_in_its_mask() {
    let mut w = World::new();
    let area = w.area_at(Vec2::ZERO, 20.0);
    let body = w.body_at(Vec2::ZERO, 10.0);
    w.tree
        .get_as_mut::<StaticBody2D>(body)
        .unwrap()
        .collision_layer = 0b10;
    w.step();
    assert_eq!(w.said(), [], "layer 2 is not in mask 1");

    w.tree.get_as_mut::<Area2D>(area).unwrap().collision_mask = 0b11;
    w.step();
    assert_eq!(w.said(), [Said::Entered(area, body)]);
}

#[test]
fn a_disabled_shape_and_monitoring_off_take_part_in_nothing() {
    let mut w = World::new();
    let root = w.root;
    let (body, shape) = w.add_with_shape(root, StaticBody2D::new(), {
        let mut s = CollisionShape2D::rect(Vec2::splat(10.0));
        s.disabled = true;
        s
    });
    let area = w.area_at(Vec2::ZERO, 20.0);
    w.step();
    assert_eq!(w.said(), []);
    assert_eq!(w.h.physics.len(), 0, "a disabled shape is not registered");

    w.tree
        .get_as_mut::<CollisionShape2D>(shape)
        .unwrap()
        .disabled = false;
    w.step();
    assert_eq!(w.said(), [Said::Entered(area, body)]);

    w.tree.get_as_mut::<Area2D>(area).unwrap().monitoring = false;
    w.step();
    assert_eq!(w.said(), [Said::Exited(area, body)]);
}

#[test]
fn a_body_that_leaves_the_tree_exits_and_is_unregistered() {
    let mut w = World::new();
    let area = w.area_at(Vec2::ZERO, 20.0);
    let body = w.body_at(Vec2::ZERO, 10.0);
    w.step();
    assert_eq!(w.said(), [Said::Entered(area, body)]);
    assert_eq!(w.h.physics.len(), 1);

    w.tree.remove(body);
    w.step();
    assert_eq!(w.said(), [Said::Exited(area, body)]);
    assert_eq!(w.h.physics.len(), 0);

    // An area that leaves says nothing more.
    let body = w.body_at(Vec2::ZERO, 10.0);
    w.step();
    assert_eq!(w.said(), [Said::Entered(area, body)]);
    w.tree.remove(area);
    w.step();
    assert_eq!(w.said(), []);
}

#[test]
fn a_shape_without_a_collision_object_is_ignored() {
    let mut w = World::new();
    let root = w.root;
    w.add_with_shape(root, Node2D::default(), CollisionShape2D::rect(Vec2::ONE));
    let lone = w.tree.insert(CollisionShape2D::circle(4.0));
    w.tree.attach(lone, root).unwrap();
    w.step();
    w.step();
    assert_eq!(w.h.physics.len(), 0);
}

#[test]
fn body_shapes_follow_the_transforms_above_them() {
    let mut w = World::new();
    let root = w.root;
    let group = w.tree.insert(Node2D::default().at(Vec2::new(100.0, 0.0)));
    w.tree.attach(group, root).unwrap();
    w.tree.get_as_mut::<Node2D>(group).unwrap().transform.scale = Vec2::splat(2.0);
    // Shape at (10, 0) under a body at (5, 0), both in the group's
    // space: world centre (130, 0), half size 10.
    w.add_with_shape(
        group,
        StaticBody2D::new().at(Vec2::new(5.0, 0.0)),
        CollisionShape2D::rect(Vec2::splat(10.0)).at(Vec2::new(10.0, 0.0)),
    );
    w.step();
    let probe = PhysicsShape::Aabb {
        half_size: Vec2::splat(0.5),
    };
    let hit = |w: &World, x: f32| {
        !w.h.physics
            .query_overlaps(&probe, Vec2::new(x, 0.0), CollisionMask::ALL)
            .is_empty()
    };
    assert!(hit(&w, 121.0) && hit(&w, 139.0));
    assert!(!hit(&w, 118.0) && !hit(&w, 142.0));

    // Moving the group moves the registered shape at the next step.
    w.tree
        .get_as_mut::<Node2D>(group)
        .unwrap()
        .transform
        .position = Vec2::ZERO;
    w.step();
    assert!(hit(&w, 30.0) && !hit(&w, 130.0));
    assert_eq!(w.h.physics.len(), 1, "moved, not registered twice");
}

#[test]
fn a_changed_layer_re_registers_the_shape() {
    let mut w = World::new();
    let body = w.body_at(Vec2::ZERO, 10.0);
    w.step();
    let probe = PhysicsShape::Circle { radius: 1.0 };
    let on = |w: &World, layer: u32| {
        !w.h.physics
            .query_overlaps(&probe, Vec2::ZERO, CollisionMask::from_bits(layer))
            .is_empty()
    };
    assert!(on(&w, 1) && !on(&w, 4));
    w.tree
        .get_as_mut::<StaticBody2D>(body)
        .unwrap()
        .collision_layer = 4;
    w.step();
    assert!(!on(&w, 1) && on(&w, 4));
    assert_eq!(w.h.physics.len(), 1);
}

#[test]
fn shapes_a_game_registers_itself_are_left_alone() {
    let mut w = World::new();
    let wall = w.h.physics.register(
        PhysicsShape::Aabb {
            half_size: Vec2::splat(50.0),
        },
        Vec2::ZERO,
        CollisionMask::ALL,
    );
    let area = w.area_at(Vec2::ZERO, 20.0);
    w.step();
    w.step();
    assert_eq!(w.said(), [], "not a body node: no signal");
    assert!(w.area(area).overlapping_bodies().is_empty());
    assert_eq!(w.h.physics.len(), 1);
    w.h.physics.unregister(wall);
}

#[test]
fn circles_and_rects_meet() {
    let mut w = World::new();
    let root = w.root;
    let (area, _) = w.add_with_shape(root, Area2D::new(), CollisionShape2D::circle(10.0));
    let body = w.body_at(Vec2::new(14.0, 0.0), 10.0);
    w.step();
    assert_eq!(
        w.said(),
        [Said::Entered(area, body)],
        "5 into a radius of 10"
    );
    w.move_body(body, Vec2::new(16.0, 0.0));
    w.step();
    assert_eq!(w.said(), [Said::Exited(area, body)]);
}

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://physics_nodes",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Coin",
            class: "Area2D",
            parent: ".",
            properties: {
                "collision_mask": Int(2),
                "position": Vec2(40.0, 0.0),
            },
        ),
        (
            name: "Pickup",
            class: "CollisionShape2D",
            parent: "Coin",
            properties: {
                "radius": Float(6.0),
                "shape": String("Circle"),
            },
        ),
        (
            name: "Crate",
            class: "StaticBody2D",
            parent: ".",
            properties: {
                "collision_layer": Int(2),
                "position": Vec2(44.0, 0.0),
            },
        ),
        (
            name: "Box",
            class: "CollisionShape2D",
            parent: "Crate",
            properties: {
                "size": Vec2(4.0, 4.0),
            },
        ),
    ],
)"#;

#[test]
fn a_scene_file_wires_areas_and_bodies_with_no_code() {
    let scene = PackedScene::from_ron(SCENE).unwrap();
    let classes = builtin_classes();
    let mut tree = NodeTree::new();
    let root = scene.instantiate(&classes, &mut tree).unwrap();
    tree.set_root(root);
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    tree.physics_process(&mut h.servers(), 1.0 / 60.0);
    let coin = tree.find(root, "Coin").unwrap();
    let crate_ = tree.find(root, "Crate").unwrap();
    assert_eq!(
        tree.get_as::<Area2D>(coin).unwrap().overlapping_bodies(),
        [crate_]
    );
    let resaved = PackedScene::from_tree(&tree, root, &classes, "uid://physics_nodes")
        .unwrap()
        .to_ron();
    // Saved back and loaded again: the same nodes, the same values.
    let mut again = NodeTree::new();
    let root2 = PackedScene::from_ron(&resaved)
        .unwrap()
        .instantiate(&classes, &mut again)
        .unwrap();
    let pickup = again
        .get_as::<CollisionShape2D>(again.find(root2, "Coin/Pickup").unwrap())
        .unwrap();
    assert_eq!(
        (pickup.shape, pickup.radius),
        (ember_scene::CollisionShapeKind::Circle, 6.0)
    );
    let body = again
        .get_as::<StaticBody2D>(again.find(root2, "Crate").unwrap())
        .unwrap();
    assert_eq!(body.collision_layer, 2);
    let resaved2 = PackedScene::from_tree(&again, root2, &classes, "uid://physics_nodes")
        .unwrap()
        .to_ron();
    assert_eq!(resaved, resaved2);
}
