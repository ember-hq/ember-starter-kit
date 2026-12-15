//! `KinematicBody2D` and tile collision, N2 session 2 (ADR-070),
//! headless: `move_and_slide` lands on floors, stops at walls and
//! ceilings, slides along them, does not tunnel, and walks a tile floor
//! without catching on its seams.

mod common;

use common::Harness;
use ember_macros::Node;
use ember_scene::{
    Area2D, CollisionShape2D, KinematicBody2D, Node2D, NodeContext, NodeId, NodeTree, StaticBody2D,
    TileMap, TileSet,
};
use glam::Vec2;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;

/// Drives one body: adds `gravity`, keeps `run` as its x speed when
/// set, then calls `ctx.move_and_slide` each physics step.
#[derive(Node, Default)]
#[class_name = "Driver"]
struct Driver {
    name: String,
    body: NodeId,
    gravity: Vec2,
    run: Option<f32>,
    /// What `move_and_slide` returned, step by step.
    hits: Vec<bool>,
    /// `is_on_wall` after each step.
    walls: Vec<bool>,
}

impl ember_scene::Node for Driver {
    fn physics_process(&mut self, dt: f32, ctx: &mut NodeContext) {
        if let Some(b) = ctx.tree().get_as_mut::<KinematicBody2D>(self.body) {
            b.velocity += self.gravity * dt;
            if let Some(x) = self.run {
                b.velocity.x = x;
            }
        }
        let hit = ctx.move_and_slide(self.body).expect("a kinematic body");
        self.hits.push(hit);
        let wall = ctx
            .tree()
            .get_as::<KinematicBody2D>(self.body)
            .unwrap()
            .is_on_wall();
        self.walls.push(wall);
    }
}

struct World {
    tree: NodeTree,
    h: Harness,
    root: NodeId,
}

impl World {
    fn new() -> Self {
        let tree = NodeTree::with_root(Node2D::default());
        let root = tree.root().unwrap();
        Self {
            tree,
            h: Harness::new(),
            root,
        }
    }

    fn add(&mut self, parent: NodeId, node: impl ember_scene::Node) -> NodeId {
        let id = self.tree.insert(node);
        self.tree.attach(id, parent).unwrap();
        id
    }

    fn wall(&mut self, center: Vec2, size: Vec2) -> NodeId {
        let root = self.root;
        let id = self.add(root, StaticBody2D::new().at(center));
        self.add(id, CollisionShape2D::rect(size));
        id
    }

    fn body(&mut self, at: Vec2, shape: CollisionShape2D) -> NodeId {
        let root = self.root;
        let id = self.add(root, KinematicBody2D::new().at(at));
        self.add(id, shape);
        id
    }

    fn driver(&mut self, body: NodeId, gravity: Vec2, run: Option<f32>) -> NodeId {
        let root = self.root;
        self.add(
            root,
            Driver {
                name: "Driver".into(),
                body,
                gravity,
                run,
                ..Default::default()
            },
        )
    }

    fn steps(&mut self, n: usize) {
        self.tree.flush(&mut self.h.servers());
        for _ in 0..n {
            self.tree.physics_process(&mut self.h.servers(), DT);
        }
    }

    fn kb(&self, id: NodeId) -> &KinematicBody2D {
        self.tree.get_as::<KinematicBody2D>(id).unwrap()
    }

    fn kb_mut(&mut self, id: NodeId) -> &mut KinematicBody2D {
        self.tree.get_as_mut::<KinematicBody2D>(id).unwrap()
    }

    fn driven(&self, id: NodeId) -> &Driver {
        self.tree.get_as::<Driver>(id).unwrap()
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn a_falling_body_lands_on_the_floor() {
    let mut w = World::new();
    // Floor top at y = 90.
    let floor = w.wall(Vec2::new(0.0, 100.0), Vec2::new(200.0, 20.0));
    let body = w.body(Vec2::ZERO, CollisionShape2D::rect(Vec2::splat(10.0)));
    w.driver(body, Vec2::new(0.0, 980.0), None);
    w.steps(120);
    let b = w.kb(body);
    assert!(
        close(b.transform.position.y, 85.0),
        "{:?}",
        b.transform.position
    );
    assert!(b.is_on_floor() && !b.is_on_wall() && !b.is_on_ceiling());
    assert_eq!(b.floor_normal(), Vec2::NEG_Y);
    assert!(
        b.velocity.y.abs() < 20.0,
        "landing took the fall out: {:?}",
        b.velocity
    );
    assert_eq!(b.slide_collisions()[0].collider, floor);
}

#[test]
fn a_wall_stops_the_body_and_it_slides_along() {
    let mut w = World::new();
    // Wall's left face at x = 50.
    w.wall(Vec2::new(60.0, 0.0), Vec2::new(20.0, 400.0));
    let body = w.body(Vec2::ZERO, CollisionShape2D::rect(Vec2::splat(10.0)));
    // Run into the wall every step, as held input would.
    w.kb_mut(body).velocity = Vec2::new(0.0, 120.0);
    let d = w.driver(body, Vec2::ZERO, Some(300.0));
    w.steps(30);
    let b = w.kb(body);
    assert!(
        close(b.transform.position.x, 45.0),
        "{:?}",
        b.transform.position
    );
    assert!(b.transform.position.y > 50.0, "kept sliding down");
    assert_eq!(b.velocity.x, 0.0, "the part into the wall is gone");
    assert!(close(b.velocity.y, 120.0));
    assert!(b.is_on_wall() && !b.is_on_floor());
    assert!(w.driven(d).hits.iter().any(|h| *h));
}

#[test]
fn a_ceiling_stops_a_jump() {
    let mut w = World::new();
    // Ceiling's bottom at y = -40.
    w.wall(Vec2::new(0.0, -50.0), Vec2::new(200.0, 20.0));
    let body = w.body(Vec2::ZERO, CollisionShape2D::rect(Vec2::splat(10.0)));
    // Gravity upwards keeps it pressed on the ceiling.
    w.driver(body, Vec2::new(0.0, -980.0), None);
    w.steps(30);
    let b = w.kb(body);
    assert!(
        close(b.transform.position.y, -35.0),
        "{:?}",
        b.transform.position
    );
    assert!(b.is_on_ceiling());
}

#[test]
fn floors_are_told_from_walls_by_floor_max_angle() {
    // A small box pressed onto a big circle at `deg` from straight up.
    let on = |deg: f32| {
        let mut w = World::new();
        let root = w.root;
        let hill = w.add(root, StaticBody2D::new());
        w.add(hill, CollisionShape2D::circle(50.0));
        let dir = Vec2::new(deg.to_radians().sin(), -deg.to_radians().cos());
        let body = w.body(dir * 52.5, CollisionShape2D::rect(Vec2::splat(4.0)));
        w.kb_mut(body).velocity = -dir * 60.0;
        w.driver(body, Vec2::ZERO, None);
        // One step: the hit itself; the slide then carries it off.
        w.steps(1);
        let b = w.kb(body);
        (b.is_on_floor(), b.is_on_wall())
    };
    assert_eq!(on(20.0), (true, false), "20° from up: a floor");
    assert_eq!(on(60.0), (false, true), "60° from up: a wall");
}

#[test]
fn a_fast_body_does_not_tunnel_through_a_thin_wall() {
    let mut w = World::new();
    // A 2-unit wall at x = 100; the body moves 100 units per step.
    w.wall(Vec2::new(101.0, 0.0), Vec2::new(2.0, 200.0));
    let body = w.body(Vec2::ZERO, CollisionShape2D::rect(Vec2::splat(10.0)));
    w.kb_mut(body).velocity = Vec2::new(6000.0, 0.0);
    w.driver(body, Vec2::ZERO, None);
    w.steps(5);
    let b = w.kb(body);
    assert!(
        close(b.transform.position.x, 95.0),
        "{:?}",
        b.transform.position
    );
}

#[test]
fn a_body_stands_on_another_kinematic_body() {
    let mut w = World::new();
    w.wall(Vec2::new(0.0, 100.0), Vec2::new(200.0, 20.0));
    let lower = w.body(
        Vec2::new(0.0, 80.0),
        CollisionShape2D::rect(Vec2::splat(10.0)),
    );
    let upper = w.body(
        Vec2::new(0.0, 40.0),
        CollisionShape2D::rect(Vec2::splat(10.0)),
    );
    w.driver(lower, Vec2::new(0.0, 980.0), None);
    w.driver(upper, Vec2::new(0.0, 980.0), None);
    w.steps(120);
    let (l, u) = (w.kb(lower), w.kb(upper));
    assert!(
        close(l.transform.position.y, 85.0),
        "{:?}",
        l.transform.position
    );
    assert!(
        close(u.transform.position.y, 75.0),
        "{:?}",
        u.transform.position
    );
    assert!(u.is_on_floor());
    assert_eq!(u.slide_collisions()[0].collider, lower);
}

#[test]
fn a_body_under_a_moved_parent_slides_in_its_parent_s_space() {
    let mut w = World::new();
    let root = w.root;
    w.wall(Vec2::new(0.0, 100.0), Vec2::new(400.0, 20.0));
    let group = w.add(root, Node2D::default().at(Vec2::new(50.0, 0.0)));
    let body = w.add(group, KinematicBody2D::new());
    w.add(body, CollisionShape2D::rect(Vec2::splat(10.0)));
    w.driver(body, Vec2::new(0.0, 980.0), None);
    w.steps(120);
    let b = w.kb(body);
    assert!(close(b.transform.position.x, 0.0) && close(b.transform.position.y, 85.0));
    assert!(close(w.tree.global_position(body).x, 50.0));
}

fn tiles(rows: &[&str]) -> TileMap {
    let set = TileSet::from_ron(
        r#"(tile_size: (16.0, 16.0), tiles: [
            (symbol: '#', name: "ground"),
            (symbol: '~', name: "grass", collides: false),
        ])"#,
    )
    .unwrap();
    let mut map = TileMap::new(0, 0, Vec2::splat(16.0));
    map.set_rows(rows);
    map.set_tile_set(Arc::new(set));
    map.collision_layer = 1;
    map
}

#[test]
fn colliding_cells_merge_into_runs_per_row() {
    let map = tiles(&["##..###", "~~~~~~~", "#######"]);
    let runs = map.collision_runs();
    assert_eq!(runs.len(), 3);
    assert_eq!((runs[0].x, runs[0].w), (0.0, 32.0));
    assert_eq!((runs[1].x, runs[1].w), (64.0, 48.0));
    assert_eq!((runs[2].y, runs[2].w, runs[2].h), (32.0, 112.0, 16.0));
}

#[test]
fn a_body_walks_a_tile_floor_without_catching_on_seams() {
    let mut w = World::new();
    let root = w.root;
    // Ground top at y = 96: row 2 of a map at (0, 64).
    let map = w.add(root, {
        let mut m = tiles(&["~~~~~~~~~~~~~~~~~~~~~~~~", "", "########################"]);
        m.transform.position = Vec2::new(0.0, 64.0);
        m
    });
    let body = w.body(
        Vec2::new(20.0, 80.0),
        CollisionShape2D::rect(Vec2::splat(12.0)),
    );
    let d = w.driver(body, Vec2::new(0.0, 980.0), Some(120.0));
    w.steps(150);
    let b = w.kb(body);
    assert!(
        b.transform.position.x > 250.0,
        "walked: {:?}",
        b.transform.position
    );
    assert!(
        close(b.transform.position.y, 90.0),
        "on the ground: {:?}",
        b.transform.position
    );
    assert!(b.is_on_floor());
    assert!(!w.driven(d).walls.iter().any(|x| *x), "never caught a seam");
    assert_eq!(b.slide_collisions()[0].collider, map);
    // One handle per run: the grass row passes through.
    assert_eq!(w.h.physics.len(), 2, "one run and the body");
}

#[test]
fn a_tile_map_without_a_layer_is_not_solid_and_edits_resync() {
    let mut w = World::new();
    let root = w.root;
    let map = w.add(root, {
        let mut m = tiles(&["####"]);
        m.collision_layer = 0;
        m
    });
    w.steps(1);
    assert_eq!(w.h.physics.len(), 0);
    w.tree.get_as_mut::<TileMap>(map).unwrap().collision_layer = 1;
    w.steps(1);
    assert_eq!(w.h.physics.len(), 1);
    w.tree
        .get_as_mut::<TileMap>(map)
        .unwrap()
        .set_rows(&["#.##"]);
    w.steps(1);
    assert_eq!(w.h.physics.len(), 2, "painted cells re-register");
    w.tree.remove(map);
    w.steps(1);
    assert_eq!(w.h.physics.len(), 0);
}

#[test]
fn an_area_sees_a_kinematic_body_move_in() {
    let mut w = World::new();
    let root = w.root;
    let coin = w.add(root, Area2D::new().at(Vec2::new(100.0, 0.0)));
    w.add(coin, CollisionShape2D::circle(8.0));
    let body = w.body(Vec2::ZERO, CollisionShape2D::rect(Vec2::splat(10.0)));
    w.driver(body, Vec2::ZERO, Some(300.0));
    w.steps(20);
    assert!(w.tree.get_as::<Area2D>(coin).unwrap().overlaps_body(body));
}

#[test]
fn tile_sets_save_which_tiles_collide() {
    let set = TileSet::from_ron(
        r#"(tile_size: (8.0, 8.0), tiles: [(symbol: '#', name: "a"), (symbol: '~', name: "b", collides: false)])"#,
    )
    .unwrap();
    assert!(set.tile('#').unwrap().collides);
    assert!(!set.tile('~').unwrap().collides);
    let text = set.to_ron();
    assert_eq!(
        text.matches("collides").count(),
        1,
        "only the exception is written"
    );
    assert_eq!(TileSet::from_ron(&text).unwrap(), set);
}
