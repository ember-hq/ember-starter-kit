//! The UI classes scenes can use (v0.3 U4).

use crate::{
    Button, HBox, Image, Label, OptionButton, Panel, ProgressBar, ScrollContainer, Stretch,
    TextEdit, TextInput, UiRoot, VBox,
};
use ember_core::ClassDB;
use ember_scene::{ClassDbNodes, Node, NodeGroup};

/// The UI classes, in the order Add Node lists them.
pub const UI_CLASSES: &[&str] = &[
    "UiRoot",
    "Panel",
    "VBox",
    "HBox",
    "Stretch",
    "ScrollContainer",
    "Label",
    "Button",
    "OptionButton",
    "Image",
    "ProgressBar",
    "TextInput",
    "TextEdit",
];

/// Register the built-in controls and `UiRoot` in `classes`, under
/// [`NodeGroup::Ui`], so `.escene` files, the editor and scripts can
/// make them (`tree.spawn` of a scene with a menu). A class the game
/// registered under the same name first is kept.
///
/// A control lays out and takes input only under a `UiRoot`; put the
/// `UiRoot` under a `CanvasLayer` to draw it on a layer of its own.
pub fn register_classes(classes: &mut ClassDB) {
    fn add<T: Node + Default>(classes: &mut ClassDB) {
        let class = T::class_name();
        if classes.is_registered(class) {
            return;
        }
        classes.register_node::<T>();
        classes.set_node_group(class, NodeGroup::Ui);
    }
    add::<UiRoot>(classes);
    add::<Panel>(classes);
    add::<VBox>(classes);
    add::<HBox>(classes);
    add::<Stretch>(classes);
    add::<ScrollContainer>(classes);
    add::<Label>(classes);
    add::<Button>(classes);
    add::<OptionButton>(classes);
    add::<Image>(classes);
    add::<ProgressBar>(classes);
    add::<TextInput>(classes);
    add::<TextEdit>(classes);
}
