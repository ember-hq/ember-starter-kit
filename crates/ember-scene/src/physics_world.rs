//! The tree's side of the physics nodes (ADR-070): which body shapes
//! are registered with the `PhysicsServer` under which handle, and what
//! each `Area2D` held after the last step.
//!
//! The tree calls [`PhysicsWorld::sync`] before and after each
//! `physics_process` pass, and [`PhysicsWorld::detect`] after the
//! second sync. Both walk the live tree in pass order; nothing else
//! (a game's own `register` calls) is touched.

use crate::library::physics::{
    Area2D, CollisionShape2D, KinematicBody2D, ShapeOwner, SlideCollision, shape_owner,
};
use crate::{NodeId, NodeTree, TileMap};
use ember_servers::physics::{Contact, Shape};
use ember_servers::{CollisionMask, PhysicsServer};
use glam::Vec2;
use std::collections::{BTreeSet, HashMap, HashSet};

/// A body shape the server holds.
struct Registered {
    handle: u64,
    /// The body the shape belongs to.
    owner: NodeId,
    layer: u32,
}

/// What changed in one area during a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AreaEvent {
    Entered { area: NodeId, body: NodeId },
    Exited { area: NodeId, body: NodeId },
}

/// A tile map's colliding runs, as registered.
struct MapRuns {
    layer: u32,
    /// Each run's shape and centre, in world space.
    runs: Vec<(Shape, Vec2)>,
    handles: Vec<u64>,
}

#[derive(Default)]
pub(crate) struct PhysicsWorld {
    /// By shape node.
    shapes: HashMap<NodeId, Registered>,
    /// By tile map with a `collision_layer`.
    maps: HashMap<NodeId, MapRuns>,
    /// Handle → body.
    owners: HashMap<u64, NodeId>,
    /// Area → the bodies in it after the last step, sorted.
    areas: HashMap<NodeId, Vec<NodeId>>,
    /// Shapes already warned about (no collision object above them).
    warned: HashSet<NodeId>,
}

impl PhysicsWorld {
    /// Register, move or drop body shapes so the server matches the
    /// tree: every enabled `CollisionShape2D` under a body, at its
    /// global place on the body's layer. `order` is the live tree.
    pub(crate) fn sync(
        &mut self,
        tree: &NodeTree,
        order: &[NodeId],
        physics: &mut dyn PhysicsServer,
    ) {
        let mut seen = HashSet::new();
        let mut maps_seen = HashSet::new();
        for &id in order {
            if let Some(map) = tree.get_as::<TileMap>(id) {
                if map.collision_layer != 0 {
                    maps_seen.insert(id);
                    self.sync_map(id, map, tree, physics);
                }
                continue;
            }
            let Some(shape) = tree.get_as::<CollisionShape2D>(id) else {
                continue;
            };
            let parent = tree.parent(id);
            let owner = parent.and_then(|p| Some((p, shape_owner(tree.get(p)?)?)));
            let Some((body, owner)) = owner else {
                if self.warned.insert(id) {
                    ember_core::log_warn!(
                        "⚠️  {}: a CollisionShape2D needs an Area2D or a body as its parent; ignored",
                        shape_name(tree, id)
                    );
                }
                continue;
            };
            let ShapeOwner::Body { layer } = owner else {
                continue;
            };
            if shape.disabled {
                continue;
            }
            seen.insert(id);
            let (s, center) = shape.world_shape(tree.global_transform(id));
            match self.shapes.get(&id) {
                Some(r) if r.owner == body && r.layer == layer => {
                    physics.update(r.handle, s, center);
                }
                _ => {
                    self.drop_shape(id, physics);
                    let handle = physics.register(s, center, CollisionMask::from_bits(layer));
                    self.owners.insert(handle, body);
                    self.shapes.insert(
                        id,
                        Registered {
                            handle,
                            owner: body,
                            layer,
                        },
                    );
                }
            }
        }
        let gone: Vec<NodeId> = self
            .shapes
            .keys()
            .filter(|id| !seen.contains(id))
            .copied()
            .collect();
        for id in gone {
            self.drop_shape(id, physics);
        }
        let gone: Vec<NodeId> = self
            .maps
            .keys()
            .filter(|id| !maps_seen.contains(id))
            .copied()
            .collect();
        for id in gone {
            self.drop_map(id, physics);
        }
        self.warned.retain(|id| tree.contains(*id));
    }

    /// Register `map`'s colliding runs (ADR-070), again only when they,
    /// the map's place or its layer changed.
    fn sync_map(
        &mut self,
        id: NodeId,
        map: &TileMap,
        tree: &NodeTree,
        physics: &mut dyn PhysicsServer,
    ) {
        let global = tree.global_transform(id);
        let scale = Vec2::new(
            global.matrix2.x_axis.length(),
            global.matrix2.y_axis.length(),
        );
        let runs: Vec<(Shape, Vec2)> = map
            .collision_runs()
            .into_iter()
            .map(|r| {
                let center = global.transform_point2(Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
                let half_size = (Vec2::new(r.w, r.h) * scale / 2.0).abs();
                (Shape::Aabb { half_size }, center)
            })
            .collect();
        let layer = map.collision_layer;
        if self
            .maps
            .get(&id)
            .is_some_and(|m| m.layer == layer && m.runs == runs)
        {
            return;
        }
        self.drop_map(id, physics);
        let handles = runs
            .iter()
            .map(|(shape, center)| {
                let h = physics.register(*shape, *center, CollisionMask::from_bits(layer));
                self.owners.insert(h, id);
                h
            })
            .collect();
        self.maps.insert(
            id,
            MapRuns {
                layer,
                runs,
                handles,
            },
        );
    }

    fn drop_map(&mut self, id: NodeId, physics: &mut dyn PhysicsServer) {
        if let Some(m) = self.maps.remove(&id) {
            for h in m.handles {
                physics.unregister(h);
                self.owners.remove(&h);
            }
        }
    }

    fn drop_shape(&mut self, id: NodeId, physics: &mut dyn PhysicsServer) {
        if let Some(r) = self.shapes.remove(&id) {
            physics.unregister(r.handle);
            self.owners.remove(&r.handle);
        }
    }

    /// The server handles of `body`'s shapes, with each shape node.
    pub(crate) fn handles_of(&self, body: NodeId) -> Vec<(NodeId, u64)> {
        self.shapes
            .iter()
            .filter(|(_, r)| r.owner == body)
            .map(|(shape, r)| (*shape, r.handle))
            .collect()
    }

    /// The body a server handle belongs to (`None` for a handle the
    /// game registered itself).
    pub(crate) fn body_of(&self, handle: u64) -> Option<NodeId> {
        self.owners.get(&handle).copied()
    }

    /// Ask the server what each monitoring area overlaps, and return
    /// the bodies that came and went since the last step: areas in tree
    /// order, then bodies in id order (exits before entries per area).
    /// Also returns each live area's new body list.
    pub(crate) fn detect(
        &mut self,
        tree: &NodeTree,
        order: &[NodeId],
        physics: &dyn PhysicsServer,
    ) -> (Vec<AreaEvent>, Vec<(NodeId, Vec<NodeId>)>) {
        let mut now: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        let mut areas = Vec::new();
        for &id in order {
            let Some(area) = tree.get_as::<Area2D>(id) else {
                continue;
            };
            let mut bodies = BTreeSet::new();
            if area.monitoring {
                let mask = CollisionMask::from_bits(area.collision_mask);
                for &child in tree.children(id) {
                    let Some(shape) = tree.get_as::<CollisionShape2D>(child) else {
                        continue;
                    };
                    if shape.disabled {
                        continue;
                    }
                    let (s, center) = shape.world_shape(tree.global_transform(child));
                    for handle in physics.query_overlaps(&s, center, mask) {
                        if let Some(body) = self.body_of(handle)
                            && body != id
                        {
                            bodies.insert(body);
                        }
                    }
                }
            }
            areas.push(id);
            now.insert(id, bodies.into_iter().collect());
        }
        let mut events = Vec::new();
        let mut lists = Vec::new();
        for area in areas {
            let new = now.remove(&area).unwrap_or_default();
            let old = self.areas.remove(&area).unwrap_or_default();
            for &body in old.iter().filter(|b| new.binary_search(b).is_err()) {
                events.push(AreaEvent::Exited { area, body });
            }
            for &body in new.iter().filter(|b| old.binary_search(b).is_err()) {
                events.push(AreaEvent::Entered { area, body });
            }
            lists.push((area, new));
        }
        // Areas no longer in the tree are forgotten with what they held.
        self.areas = lists.iter().cloned().collect();
        (events, lists)
    }
}

fn shape_name(tree: &NodeTree, id: NodeId) -> String {
    tree.get(id)
        .map_or_else(|| format!("{id:?}"), |n| n.name().to_string())
}

/// A contact this shallow is a touch, not an overlap to push out of.
const TOUCH: f32 = 1e-4;
/// At most this many sub-steps per `move_and_slide`.
const MAX_STEPS: usize = 64;

/// `move_and_slide` for `body`, the node `id` (ADR-070). `body` may be
/// checked out of the tree (its own callback is running): its place is
/// built from its parent's transform and its own, never read from the
/// tree. Moves by `velocity × dt` in sub-steps no longer than half its
/// smallest shape, pushing out of the deepest contact up to
/// `max_slides` times per sub-step and removing the velocity going
/// into each surface. Its own registered shapes are moved at once, so
/// the rest of the pass sees where it is. `true` if it hit anything.
pub(crate) fn slide(
    tree: &NodeTree,
    physics: &mut dyn PhysicsServer,
    id: NodeId,
    body: &mut KinematicBody2D,
    dt: f32,
) -> bool {
    let parent = tree.parent_transform(id);
    let global = parent * body.transform.to_affine();
    let origin = global.translation;
    let shapes: Vec<(NodeId, Shape, Vec2)> = tree
        .children(id)
        .iter()
        .filter_map(|&c| {
            let s = tree.get_as::<CollisionShape2D>(c)?;
            if s.disabled {
                return None;
            }
            let (shape, center) = s.world_shape(global * s.transform.to_affine());
            Some((c, shape, center - origin))
        })
        .collect();
    body.on_floor = false;
    body.on_wall = false;
    body.on_ceiling = false;
    body.floor_normal = Vec2::ZERO;
    body.collisions.clear();

    let world = tree.physics_world();
    let own: HashSet<u64> = world.handles_of(id).iter().map(|(_, h)| *h).collect();
    let mask = CollisionMask::from_bits(body.collision_mask);
    let up = body.up_direction.try_normalize().unwrap_or(Vec2::NEG_Y);
    let floor_cos = body.floor_max_angle.to_radians().cos();
    let smallest = shapes
        .iter()
        .map(|(_, s, _)| match s {
            Shape::Aabb { half_size } => half_size.min_element(),
            Shape::Circle { radius } => *radius,
        })
        .fold(f32::INFINITY, f32::min)
        .max(0.5);
    let motion = body.velocity * dt;
    let steps = if shapes.is_empty() {
        1
    } else {
        ((motion.length() / (smallest / 2.0)).ceil() as usize).clamp(1, MAX_STEPS)
    };

    let mut pos = origin;
    let mut velocity = body.velocity;
    for _ in 0..steps {
        pos += velocity * dt / steps as f32;
        for _ in 0..body.max_slides.max(1) {
            let mut deepest: Option<(u64, Contact)> = None;
            for (_, shape, offset) in &shapes {
                for (handle, c) in physics.query_contacts(shape, pos + *offset, mask) {
                    if own.contains(&handle) || c.penetration <= TOUCH {
                        continue;
                    }
                    if deepest.is_none_or(|(_, d)| c.penetration > d.penetration) {
                        deepest = Some((handle, c));
                    }
                }
            }
            let Some((handle, c)) = deepest else {
                break;
            };
            let n = c.normal;
            pos += n * c.penetration;
            let into = velocity.dot(n);
            if into < 0.0 {
                velocity -= n * into;
            }
            let along_up = n.dot(up);
            if along_up >= floor_cos {
                body.on_floor = true;
                body.floor_normal = n;
            } else if along_up <= -floor_cos {
                body.on_ceiling = true;
            } else {
                body.on_wall = true;
            }
            body.collisions.push(SlideCollision {
                collider: world.body_of(handle).unwrap_or_default(),
                normal: n,
            });
        }
    }
    body.velocity = velocity;
    body.transform.position = parent.inverse().transform_point2(pos);
    for (shape_node, handle) in world.handles_of(id) {
        if let Some((_, shape, offset)) = shapes.iter().find(|(n, ..)| *n == shape_node) {
            physics.update(handle, *shape, pos + *offset);
        }
    }
    !body.collisions.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Node2D, Servers, StaticBody2D};
    use ember_servers::{LinearPhysics, MockAudio, MockRenderer};

    /// `slide` on a body checked out of the tree: it moves the copy it
    /// is given, from that copy's place, and leaves the tree's alone.
    #[test]
    fn a_checked_out_body_slides_from_its_own_copy() {
        let mut tree = NodeTree::with_root(Node2D::default());
        let root = tree.root().unwrap();
        let floor = tree.insert(StaticBody2D::new().at(Vec2::new(0.0, 100.0)));
        tree.attach(floor, root).unwrap();
        let shape = tree.insert(CollisionShape2D::rect(Vec2::new(200.0, 20.0)));
        tree.attach(shape, floor).unwrap();
        let id = tree.insert(KinematicBody2D::new().at(Vec2::new(0.0, 80.0)));
        tree.attach(id, root).unwrap();
        let own = tree.insert(CollisionShape2D::rect(Vec2::splat(10.0)));
        tree.attach(own, id).unwrap();

        let (mut r, mut a, mut p) = (MockRenderer::new(), MockAudio::new(), LinearPhysics::new());
        let input = ember_input::Input::default();
        let mut servers = Servers {
            rendering: &mut r,
            audio: &mut a,
            physics: &mut p,
            input: &input,
            assets: None,
            scripts: None,
        };
        tree.flush(&mut servers);
        tree.physics_process(&mut servers, 0.0);

        let mut copy = tree.get_as::<KinematicBody2D>(id).unwrap().clone();
        copy.velocity = Vec2::new(0.0, 600.0);
        // The tree's copy is far away: reading it would miss the floor.
        tree.get_as_mut::<KinematicBody2D>(id)
            .unwrap()
            .transform
            .position
            .x = 5000.0;

        assert!(slide(&tree, &mut p, id, &mut copy, 0.1));
        assert!((copy.transform.position.y - 85.0).abs() < 0.01);
        assert!(copy.is_on_floor());
        assert_eq!(copy.slide_collisions()[0].collider, floor);
        let left = tree.get_as::<KinematicBody2D>(id).unwrap();
        assert_eq!(left.transform.position, Vec2::new(5000.0, 80.0));
    }
}
