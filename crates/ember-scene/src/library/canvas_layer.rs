//! `CanvasLayer`: a screen-space layer for HUDs and menus (v0.3 U4).

use crate::{Node, NodeName, PropertyHint};
use ember_core::math::Transform2D;
use ember_core::{Object, Variant, VariantValue};
use glam::Vec2;
use std::any::Any;

/// Draws its subtree on a layer of its own, in **screen space**: a
/// `Camera2D` moving or zooming the world does not move it, and the
/// transforms of the nodes above it do not apply. A HUD, a pause menu.
///
/// Layers come before `z`: everything on layer 0 (the world, and nodes
/// outside any `CanvasLayer`) draws first, then layer 1, and so on; a
/// negative layer draws behind the world (a backdrop). Within a layer
/// nodes go by `z` as usual. `offset`, `rotation` and `scale` move the
/// whole layer on the screen.
///
/// Saved properties: `layer` (default 1), `offset`, `rotation`,
/// `scale`, plus `visible`. A `UiRoot` under it lays out against the
/// whole canvas as usual.
#[derive(Debug, Clone)]
pub struct CanvasLayer {
    name: String,
    pub layer: i32,
    /// `position` is the layer's offset on the screen.
    pub transform: Transform2D,
    pub visible: bool,
}

impl Default for CanvasLayer {
    fn default() -> Self {
        Self {
            name: "CanvasLayer".into(),
            layer: 1,
            transform: Transform2D::IDENTITY,
            visible: true,
        }
    }
}

impl CanvasLayer {
    pub fn new(layer: i32) -> Self {
        Self {
            layer,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn offset(mut self, offset: Vec2) -> Self {
        self.transform.position = offset;
        self
    }
}

impl Object for CanvasLayer {
    fn class_name() -> &'static str {
        "CanvasLayer"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

const PROPERTIES: &[&str] = &["layer", "offset", "rotation", "scale", "visible"];

impl NodeName for CanvasLayer {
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
            "layer" => Variant::Int(i64::from(self.layer)),
            "offset" => t.position.to_variant(),
            "rotation" => t.rotation.to_variant(),
            "scale" => t.scale.to_variant(),
            "visible" => self.visible.to_variant(),
            _ => return None,
        })
    }

    fn set_property(&mut self, key: &str, value: &Variant) -> bool {
        fn put<T: VariantValue>(slot: &mut T, value: &Variant) -> bool {
            T::from_variant(value).map(|v| *slot = v).is_some()
        }
        let t = &mut self.transform;
        match key {
            "layer" => match value {
                Variant::Int(i) => i32::try_from(*i).map(|l| self.layer = l).is_ok(),
                _ => false,
            },
            "offset" => put(&mut t.position, value),
            "rotation" => put(&mut t.rotation, value),
            "scale" => put(&mut t.scale, value),
            "visible" => put(&mut self.visible, value),
            _ => false,
        }
    }

    fn property_hint(&self, _key: &str) -> PropertyHint {
        PropertyHint::None
    }

    fn property_doc(&self, key: &str) -> &'static str {
        match key {
            "layer" => {
                "Which layer its children draw on: higher layers draw on top. \
                 The world is layer 0, a HUD is usually 1, and below 0 is behind the world."
            }
            "offset" => "Moves the whole layer, in screen pixels.",
            "rotation" => "Turns the whole layer, in radians.",
            "scale" => "Grows or shrinks the whole layer: 1 is its own size.",
            "visible" => "Off hides the layer and everything on it.",
            _ => crate::common_property_doc(key),
        }
    }

    fn transform(&self) -> Option<&Transform2D> {
        Some(&self.transform)
    }

    fn transform_mut(&mut self) -> Option<&mut Transform2D> {
        Some(&mut self.transform)
    }
}

impl Node for CanvasLayer {
    fn wants_process(&self) -> bool {
        false
    }
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn visible(&self) -> bool {
        self.visible
    }

    fn canvas_layer(&self) -> Option<i32> {
        Some(self.layer)
    }
}
