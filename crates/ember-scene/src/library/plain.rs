//! `Node`: the node with nothing (ADR-069).

use crate::Node;
use ember_macros::Node;

/// A node that does nothing and has no place: it groups children (a
/// list of levels, a bag of timers) and, from S1, carries a script.
/// Its class is `Node`; the Rust name avoids the trait.
#[derive(Node, Debug, Clone)]
#[class_name = "Node"]
pub struct PlainNode {
    name: String,
}

impl Default for PlainNode {
    fn default() -> Self {
        Self {
            name: "Node".into(),
        }
    }
}

impl PlainNode {
    pub fn named(name: &str) -> Self {
        Self { name: name.into() }
    }
}

impl Node for PlainNode {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
}
