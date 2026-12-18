//! Node construction through `ClassDB`. `ember-core` cannot name `Node`,
//! so the node constructor rides along as a `ClassDB` extension (ADR-024).

use crate::signal::Signal;
use crate::{Node, NodeId, NodeTree};
use ember_core::ClassDB;

type NodeCtor = Box<dyn Fn() -> Box<dyn Node> + Send + Sync>;

struct NodeFactory(NodeCtor);

type Wire = Box<dyn Fn(&mut NodeTree, NodeId) + Send + Sync>;

struct Receiver {
    signal: String,
    method: String,
    wire: Wire,
}

/// The methods of one class that scene connections can call.
#[derive(Default)]
struct Receivers(Vec<Receiver>);

pub trait ClassDbNodes {
    /// Register a node class built with `T::default()`.
    fn register_node<T: Node + Default>(&mut self);
    /// Register a node class with a custom constructor.
    fn register_node_with<T: Node>(&mut self, ctor: fn() -> T);
    /// A fresh node of `class_name`; `None` if unregistered or if the
    /// class was registered as a plain `Object`.
    fn instantiate_node(&self, class_name: &str) -> Option<Box<dyn Node>>;
    /// Let a scene connection `(signal: <signal>, to: <an N>, method:
    /// <method>)` call `f` on the target with each `T` emitted.
    /// `N` must be registered first.
    fn register_receiver<N: Node, T: Signal>(
        &mut self,
        signal: &str,
        method: &str,
        f: fn(&mut N, &T),
    );
    /// Connect `target` (of class `class_name`) to `signal`, calling
    /// `method`. `false` if the class has no such receiver.
    fn wire_connection(
        &self,
        class_name: &str,
        signal: &str,
        method: &str,
        tree: &mut NodeTree,
        target: NodeId,
    ) -> bool;
    /// File a registered class under `group` in the editor's Add Node
    /// list. `false` if the class is not registered.
    fn set_node_group(&mut self, class_name: &str, group: NodeGroup) -> bool;
    /// The group `class_name` is filed under; `None` for a class that
    /// set none (a game's own, listed under "Game").
    fn node_group(&self, class_name: &str) -> Option<NodeGroup>;
}

/// The families the editor's Add Node list groups classes by
/// (ADR-069), in the order it shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeGroup {
    /// No place of its own: groups children, counts time, plays sound.
    Node,
    /// A place in the world, nothing drawn.
    Node2D,
    /// Draws something.
    CanvasItem,
    /// Collides: collision objects and their shapes (ADR-070).
    Physics,
    /// Screen-space layers and UI controls (v0.3 U4).
    Ui,
}

impl NodeGroup {
    pub const ALL: [Self; 5] = [
        Self::Node,
        Self::Node2D,
        Self::CanvasItem,
        Self::Physics,
        Self::Ui,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::Node2D => "Node2D",
            Self::CanvasItem => "CanvasItem",
            Self::Physics => "Physics",
            Self::Ui => "UI",
        }
    }
}

impl ClassDbNodes for ClassDB {
    fn register_node<T: Node + Default>(&mut self) {
        self.register_node_with::<T>(T::default);
    }

    fn register_node_with<T: Node>(&mut self, ctor: fn() -> T) {
        self.register_with::<T>(ctor);
        self.set_extension(
            T::class_name(),
            NodeFactory(Box::new(move || Box::new(ctor()))),
        );
    }

    fn instantiate_node(&self, class_name: &str) -> Option<Box<dyn Node>> {
        Some((self.extension::<NodeFactory>(class_name)?.0)())
    }

    fn register_receiver<N: Node, T: Signal>(
        &mut self,
        signal: &str,
        method: &str,
        f: fn(&mut N, &T),
    ) {
        let class = N::class_name();
        assert!(
            self.is_registered(class),
            "register_receiver: register the node class `{class}` first"
        );
        self.set_extension(class, Receivers::default());
        let wire: Wire = Box::new(move |tree: &mut NodeTree, target: NodeId| {
            tree.connect::<T>(target, move |ctx, payload| {
                let id = ctx.current_id();
                let node = ctx.tree().get_mut(id);
                if let Some(n) = node.and_then(|n| n.as_any_mut().downcast_mut::<N>()) {
                    f(n, payload);
                }
            });
        });
        let Some(receivers) = self.extension_mut::<Receivers>(class) else {
            return; // unreachable: the class was checked above
        };
        receivers.0.push(Receiver {
            signal: signal.to_string(),
            method: method.to_string(),
            wire,
        });
    }

    fn wire_connection(
        &self,
        class_name: &str,
        signal: &str,
        method: &str,
        tree: &mut NodeTree,
        target: NodeId,
    ) -> bool {
        let Some(receivers) = self.extension::<Receivers>(class_name) else {
            return false;
        };
        let Some(r) = receivers
            .0
            .iter()
            .find(|r| r.signal == signal && r.method == method)
        else {
            return false;
        };
        (r.wire)(tree, target);
        true
    }

    fn set_node_group(&mut self, class_name: &str, group: NodeGroup) -> bool {
        self.set_extension(class_name, group)
    }

    fn node_group(&self, class_name: &str) -> Option<NodeGroup> {
        self.extension::<NodeGroup>(class_name).copied()
    }
}

/// The engine's own node classes, by class name, with their Add Node
/// group (ADR-069): what [`register_builtin`] registers, in Add Node
/// order.
pub const BUILTIN_GROUPS: &[(&str, NodeGroup)] = &[
    ("Node", NodeGroup::Node),
    ("Timer", NodeGroup::Node),
    ("Tween", NodeGroup::Node),
    ("AudioPlayer", NodeGroup::Node),
    ("MusicPlayer", NodeGroup::Node),
    ("Node2D", NodeGroup::Node2D),
    ("Camera2D", NodeGroup::Node2D),
    ("Path2D", NodeGroup::Node2D),
    ("PathFollow2D", NodeGroup::Node2D),
    ("Sprite", NodeGroup::CanvasItem),
    ("AnimatedSprite", NodeGroup::CanvasItem),
    ("TileMap", NodeGroup::CanvasItem),
    ("Shape2D", NodeGroup::CanvasItem),
    ("Label2D", NodeGroup::CanvasItem),
    ("Particles2D", NodeGroup::CanvasItem),
    ("Darkness2D", NodeGroup::CanvasItem),
    ("Light2D", NodeGroup::CanvasItem),
    ("Occluder2D", NodeGroup::CanvasItem),
    ("ScreenEffect", NodeGroup::CanvasItem),
    ("CollisionShape2D", NodeGroup::Physics),
    ("Area2D", NodeGroup::Physics),
    ("StaticBody2D", NodeGroup::Physics),
    ("KinematicBody2D", NodeGroup::Physics),
    ("CanvasLayer", NodeGroup::Ui),
];

/// The class names of [`BUILTIN_GROUPS`], in the same order.
pub const BUILTIN_CLASSES: &[&str] = &[
    "Node",
    "Timer",
    "Tween",
    "AudioPlayer",
    "MusicPlayer",
    "Node2D",
    "Camera2D",
    "Path2D",
    "PathFollow2D",
    "Sprite",
    "AnimatedSprite",
    "TileMap",
    "Shape2D",
    "Label2D",
    "Particles2D",
    "Darkness2D",
    "Light2D",
    "Occluder2D",
    "ScreenEffect",
    "CollisionShape2D",
    "Area2D",
    "StaticBody2D",
    "KinematicBody2D",
    "CanvasLayer",
];

/// Register the engine's own node classes ([`BUILTIN_CLASSES`]), each
/// filed under its [`NodeGroup`]. A project's scenes can use them with
/// no game code (ADR-067, ADR-069). A class a game registered under
/// the same name first is kept, and gets no group.
pub fn register_builtin(classes: &mut ClassDB) {
    fn add<T: Node + Default>(classes: &mut ClassDB) {
        let class = T::class_name();
        if classes.is_registered(class) {
            return;
        }
        classes.register_node::<T>();
        if let Some(&(_, group)) = BUILTIN_GROUPS.iter().find(|(c, _)| *c == class) {
            classes.set_node_group(class, group);
        }
    }
    add::<crate::PlainNode>(classes);
    add::<crate::Timer>(classes);
    add::<crate::Tween>(classes);
    add::<crate::AudioPlayer>(classes);
    add::<crate::MusicPlayer>(classes);
    add::<crate::Node2D>(classes);
    add::<crate::Camera2D>(classes);
    add::<crate::Path2D>(classes);
    add::<crate::PathFollow2D>(classes);
    add::<crate::Sprite>(classes);
    add::<crate::AnimatedSprite>(classes);
    add::<crate::TileMap>(classes);
    add::<crate::Shape2D>(classes);
    add::<crate::Label2D>(classes);
    add::<crate::Particles2D>(classes);
    add::<crate::Darkness2D>(classes);
    add::<crate::Light2D>(classes);
    add::<crate::Occluder2D>(classes);
    add::<crate::ScreenEffect>(classes);
    add::<crate::CollisionShape2D>(classes);
    add::<crate::Area2D>(classes);
    add::<crate::StaticBody2D>(classes);
    add::<crate::KinematicBody2D>(classes);
    add::<crate::CanvasLayer>(classes);
}

/// A `ClassDB` holding the [built-in classes](register_builtin).
pub fn builtin_classes() -> ClassDB {
    let mut db = ClassDB::new();
    register_builtin(&mut db);
    db
}

#[cfg(test)]
mod builtin_tests {
    use super::*;

    #[test]
    fn the_builtin_classes_instantiate() {
        let db = builtin_classes();
        for class in BUILTIN_CLASSES {
            let node = db.instantiate_node(class);
            assert!(node.is_some(), "{class}");
        }
    }

    #[test]
    fn every_builtin_class_has_its_group_and_the_lists_agree() {
        let db = builtin_classes();
        let names: Vec<_> = BUILTIN_GROUPS.iter().map(|(c, _)| *c).collect();
        assert_eq!(names, BUILTIN_CLASSES);
        for &(class, group) in BUILTIN_GROUPS {
            assert_eq!(db.node_group(class), Some(group), "{class}");
        }
        let mut sorted = db.names();
        sorted.sort_unstable();
        let mut expected = BUILTIN_CLASSES.to_vec();
        expected.sort_unstable();
        assert_eq!(sorted, expected);
    }

    #[test]
    fn a_game_class_of_the_same_name_is_kept_and_ungrouped() {
        #[derive(ember_macros::Node, Default)]
        #[class_name = "Sprite"]
        struct GameSprite {
            name: String,
            #[export]
            size: glam::Vec2,
        }
        impl Node for GameSprite {}

        let mut db = ClassDB::new();
        db.register_node::<GameSprite>();
        register_builtin(&mut db);
        let node = db.instantiate_node("Sprite").expect("registered");
        assert!(node.as_any().downcast_ref::<GameSprite>().is_some());
        assert_eq!(db.node_group("Sprite"), None);
        assert_eq!(db.node_group("Shape2D"), Some(NodeGroup::CanvasItem));
    }
}
