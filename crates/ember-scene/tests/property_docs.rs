//! A property's description: `#[derive(Node)]` takes the first
//! paragraph of an `#[export]` field's `///` comment; a field without one
//! (and a `#[transform]`) gets the engine's words for a common key.

use ember_core::math::Transform2D;
use ember_macros::Node;
use ember_scene::{NodeName, common_property_doc};

#[derive(Node, Default)]
#[class_name = "Lamp"]
struct Lamp {
    name: String,
    #[transform]
    place: Transform2D,
    /// How bright the lamp is: 0 is off, 1 is full.
    /// Above 1 it glows.
    ///
    /// This second paragraph is for the code's readers only.
    #[export]
    energy: f32,
    /// The `colour` of its light.
    #[export]
    tint: ember_core::Color,
    #[export]
    z: f32,
    #[export]
    flicker: bool,
}

impl ember_scene::Node for Lamp {}

#[test]
fn a_fields_doc_comment_is_its_description() {
    let lamp = Lamp::default();
    assert_eq!(
        lamp.property_doc("energy"),
        "How bright the lamp is: 0 is off, 1 is full. Above 1 it glows."
    );
    assert_eq!(lamp.property_doc("tint"), "The colour of its light.");
}

#[test]
fn common_keys_fall_back_to_the_engines_words() {
    let lamp = Lamp::default();
    assert_eq!(lamp.property_doc("z"), common_property_doc("z"));
    assert!(!lamp.property_doc("z").is_empty());
    for key in ["position", "rotation", "scale"] {
        assert_eq!(lamp.property_doc(key), common_property_doc(key), "{key}");
        assert!(!lamp.property_doc(key).is_empty(), "{key}");
    }
    assert_eq!(lamp.property_doc("flicker"), "", "nothing known");
    assert_eq!(lamp.property_doc("nope"), "");
}
