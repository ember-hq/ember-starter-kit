//! `Node2D`: the plain transformed node (ADR-064).

use crate::{Node, NodeName, PropertyHint};
use ember_core::math::Transform2D;
use ember_core::{Object, Variant, VariantValue};
use glam::Vec2;
use std::any::Any;

/// A node with a place and nothing else: move, rotate or scale it and
/// its children follow. Draws nothing.
///
/// Saved properties: `position`, `rotation`, `scale`, plus `visible`
/// and `z`. Registered by the game like the other built-ins
/// (`register_node::<Node2D>()`).
#[derive(Debug, Clone)]
pub struct Node2D {
    name: String,
    pub transform: Transform2D,
    pub z: f32,
    pub visible: bool,
}

impl Default for Node2D {
    fn default() -> Self {
        Self {
            name: "Node2D".into(),
            transform: Transform2D::IDENTITY,
            z: 0.0,
            visible: true,
        }
    }
}

impl Node2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    pub fn rotated(mut self, rotation: f32) -> Self {
        self.transform.rotation = rotation;
        self
    }

    pub fn scaled(mut self, scale: Vec2) -> Self {
        self.transform.scale = scale;
        self
    }
}

impl Object for Node2D {
    fn class_name() -> &'static str {
        "Node2D"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

const PROPERTIES: &[&str] = &["position", "rotation", "scale", "visible", "z"];

impl NodeName for Node2D {
    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn property_list(&self) -> &'static [&'static str] {
        PROPERTIES
    }

    fn get_property(&self, key: &str) -> Option<Variant> {
        let t = &self.transform;
        Some(match key {
            "position" => t.position.to_variant(),
            "rotation" => t.rotation.to_variant(),
            "scale" => t.scale.to_variant(),
            "visible" => self.visible.to_variant(),
            "z" => self.z.to_variant(),
            _ => return None,
        })
    }

    fn set_property(&mut self, key: &str, value: &Variant) -> bool {
        fn put<T: VariantValue>(slot: &mut T, value: &Variant) -> bool {
            T::from_variant(value).map(|v| *slot = v).is_some()
        }
        let t = &mut self.transform;
        match key {
            "position" => put(&mut t.position, value),
            "rotation" => put(&mut t.rotation, value),
            "scale" => put(&mut t.scale, value),
            "visible" => put(&mut self.visible, value),
            "z" => put(&mut self.z, value),
            _ => false,
        }
    }

    fn property_hint(&self, _key: &str) -> PropertyHint {
        PropertyHint::None
    }

    fn transform(&self) -> Option<&Transform2D> {
        Some(&self.transform)
    }

    fn transform_mut(&mut self) -> Option<&mut Transform2D> {
        Some(&mut self.transform)
    }
}

impl Node for Node2D {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }
}
