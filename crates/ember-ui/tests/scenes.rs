//! UI in scene files (v0.3 U4): controls are classes with properties,
//! load from `.escene`, lay out under their `UiRoot`, take clicks, and
//! save back.

use ember_core::math::Rect;
use ember_core::{ClassDB, Color, MainLoop, Variant};
use ember_input::{Input, InputSink};
use ember_scene::{NodeName, NodeTree, PackedScene, SceneLoop, register_builtin};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use ember_ui::{Button, ButtonClicked, Label, Panel, ProgressBar, UI_CLASSES, VBox};
use glam::Vec2;
use std::sync::{Arc, Mutex};

const HUD: &str = r#"(
    format: 1,
    uid: "uid://hud",
    nodes: [
        (name: "Game", class: "Node2D"),
        (name: "Hud", class: "CanvasLayer", parent: "."),
        (name: "Ui", class: "UiRoot", parent: "Hud", properties: { "keyboard": Bool(false) }),
        (name: "Box", class: "Panel", parent: "Hud/Ui", properties: {
            "anchors": String("top_right"),
            "offset": Vec2(-210.0, 10.0),
            "min_size": Vec2(200.0, 0.0),
            "padding": String("8"),
            "background": Color(0.1, 0.1, 0.2, 1.0),
        }),
        (name: "Column", class: "VBox", parent: "Hud/Ui/Box", properties: { "spacing": Float(4.0) }),
        (name: "Score", class: "Label", parent: "Hud/Ui/Box/Column", properties: {
            "text": String("Embers 0"),
            "align": String("center"),
            "color": Color(1.0, 0.8, 0.2, 1.0),
        }),
        (name: "Heat", class: "ProgressBar", parent: "Hud/Ui/Box/Column", properties: { "value": Float(40.0) }),
        (name: "Shop", class: "Button", parent: "Hud/Ui/Box/Column", properties: {
            "text": String("Shop"),
            "style": String("accent"),
        }),
    ],
)"#;

fn classes() -> ClassDB {
    let mut c = ClassDB::new();
    register_builtin(&mut c);
    ember_ui::register_classes(&mut c);
    c
}

fn game() -> SceneLoop<MockRenderer, MockAudio> {
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(HUD)
        .unwrap()
        .instantiate(&classes(), &mut tree)
        .unwrap();
    tree.set_root(root);
    let mut game = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    );
    game.init();
    // The mock renderer knows its canvas from the first frame on.
    game.draw();
    game
}

fn find(game: &SceneLoop<MockRenderer, MockAudio>, path: &str) -> ember_scene::NodeId {
    let root = game.tree.root().unwrap();
    game.tree.find(root, path).unwrap()
}

#[test]
fn every_ui_class_is_registered_with_its_properties() {
    let c = classes();
    use ember_scene::ClassDbNodes;
    for class in UI_CLASSES {
        let node = c
            .instantiate_node(class)
            .unwrap_or_else(|| panic!("{class}"));
        assert_eq!(
            c.node_group(class),
            Some(ember_scene::NodeGroup::Ui),
            "{class}"
        );
        for key in node.property_list() {
            assert!(node.get_property(key).is_some(), "{class}.{key}");
        }
    }
}

#[test]
fn a_hud_scene_loads_lays_out_and_draws_its_controls() {
    let mut game = game();
    game.process(1.0 / 60.0);
    let box_id = find(&game, "Hud/Ui/Box");
    let panel = game.tree.get_as::<Panel>(box_id).unwrap();
    // From the top-right corner of the 800-wide canvas, (-210, 10);
    // as wide as the bar (200) plus its padding.
    let r = ember_ui::Control::rect(panel);
    assert_eq!((r.x, r.y, r.w), (590.0, 10.0, 216.0));
    let score = game
        .tree
        .get_as::<Label>(find(&game, "Hud/Ui/Box/Column/Score"))
        .unwrap();
    assert_eq!(score.text, "Embers 0");
    assert_eq!(score.color, Some(Color::new(1.0, 0.8, 0.2, 1.0)));
    let heat = game
        .tree
        .get_as::<ProgressBar>(find(&game, "Hud/Ui/Box/Column/Heat"))
        .unwrap();
    assert_eq!(heat.value(), 40.0);
    game.draw();
    let texts: Vec<String> = game
        .rendering()
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Embers 0".to_string()), "{texts:?}");
    assert!(texts.contains(&"Shop".to_string()), "{texts:?}");
}

#[test]
fn a_button_from_a_scene_is_clicked() {
    let mut game = game();
    game.process(1.0 / 60.0);
    let shop = find(&game, "Hud/Ui/Box/Column/Shop");
    let clicked = Arc::new(Mutex::new(Vec::new()));
    let c = clicked.clone();
    let root = game.tree.root().unwrap();
    game.tree
        .connect::<ButtonClicked>(root, move |_, ev| c.lock().unwrap().push(ev.button));
    let at = ember_ui::Control::rect(game.tree.get_as::<Button>(shop).unwrap()).center();
    for (pressed, released) in [(true, false), (false, true)] {
        game.set_input(Input {
            mouse_pos: at,
            mouse_left_pressed: pressed,
            mouse_left_down: pressed,
            mouse_left_released: released,
            ..Input::default()
        });
        game.process(1.0 / 60.0);
    }
    assert_eq!(*clicked.lock().unwrap(), [shop]);
}

#[test]
fn a_ui_scene_saves_what_it_loaded() {
    let game = game();
    let root = game.tree.root().unwrap();
    let saved = PackedScene::from_tree(&game.tree, root, &classes(), "uid://hud").unwrap();
    let text = saved.to_ron();
    for wanted in [
        "\"anchors\": String(\"top_right\")",
        "\"padding\": String(\"8\")",
        "\"style\": String(\"accent\")",
        "\"keyboard\": Bool(false)",
        "class: \"CanvasLayer\"",
    ] {
        assert!(text.contains(wanted), "{wanted} in {text}");
    }
    // A size left to the theme is written as nil and reads back so.
    assert!(text.contains("\"size\": Nil"), "{text}");
    // Controls draw at z 100 by default: that is no z to write.
    assert!(!text.contains("z: 100"), "{text}");
    let mut tree = NodeTree::new();
    let again = PackedScene::from_ron(&text)
        .unwrap()
        .instantiate(&classes(), &mut tree)
        .unwrap();
    tree.set_root(again);
    let resaved = PackedScene::from_tree(&tree, again, &classes(), "uid://hud").unwrap();
    assert_eq!(resaved.to_ron(), text);
}

#[test]
fn bad_values_are_refused() {
    let mut l = Label::new("x");
    assert!(!l.set_property("align", &Variant::String("middle".into())));
    assert!(!l.set_property("anchors", &Variant::String("somewhere".into())));
    assert!(l.set_property("anchors", &Variant::String("0, 0, 1, 0".into())));
    assert!(l.set_property("color", &Variant::Nil));
    let mut b = VBox::new();
    assert!(b.set_property("spacing", &Variant::Int(3)));
    assert_eq!(b.spacing, 3.0);
    assert!(!b.set_property("min_size", &Variant::Vec2(Vec2::new(-1.0, 0.0))));
}
