//! The inspector's tooltips, headless: resting the pointer on a
//! property's name or field shows what it does after a short delay, and
//! leaving hides it; a shader comment and a script comment reach their
//! fields.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, Inspector, Toolbar, panel};
use ember_input::{Input, InputSink};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use ember_ui::{TOOLTIP_DELAY, Tooltip};
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Glow", class: "Sprite", parent: ".", properties: {"material": String("shaders/glow.eshader")}),
        (name: "Door", class: "Area2D", parent: ".", script: "scripts/door.luau"),
    ],
)"#;

const GLOW: &str = "/// How bright the glow is.
uniform float strength = 0.5; // [0, 2] 0: none
uniform bool pulse = false; // Beats with time
vec4 fragment() { return pick(UV); }
";

const DOOR: &str = "
export = {
    -- How fast the door opens, in pixels a second.
    speed = 120,
    locked = false,
}
function ready(self) end
";

fn project() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-tooltips-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("shaders")).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(dir.join("shaders/glow.eshader"), GLOW).unwrap();
    std::fs::write(dir.join("scripts/door.luau"), DOOR).unwrap();
    dir
}

fn editor() -> Editor {
    let dir = project();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc);
    app.scene_root = Some(dir.clone());
    let tree = ember_editor::app::build_app_tree(app);
    let mut e = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 1000.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    e
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn inspector(e: &Editor) -> Inspector {
    panel::<Inspector>(&e.tree).unwrap().clone()
}

fn select(e: &mut Editor, path: &str) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let id = app.doc.find(path).unwrap();
    app.select(Some(id));
    for _ in 0..3 {
        idle(e);
    }
}

/// The tooltip on screen, if any.
fn tooltip(e: &Editor) -> Option<Tooltip> {
    let ui_root = e.tree.parent(inspector(e).panel).unwrap();
    e.tree.get_as::<UiRoot>(ui_root).unwrap().tooltip().cloned()
}

fn rect_of(e: &Editor, id: NodeId) -> Rect {
    let r = e
        .tree
        .get(id)
        .and_then(|n| {
            n.as_any()
                .downcast_ref::<Label>()
                .map(|c| c.rect())
                .or_else(|| n.as_any().downcast_ref::<TextInput>().map(|c| c.rect()))
                .or_else(|| n.as_any().downcast_ref::<Button>().map(|c| c.rect()))
        })
        .expect("a label, field or button");
    assert!(r.w > 0.0 && r.h > 0.0, "laid out: {r:?}");
    r
}

/// Rest the pointer on the middle of `id` for `seconds`.
fn rest(e: &mut Editor, id: NodeId, seconds: f32) {
    let r = rect_of(e, id);
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for _ in 0..(seconds * 60.0).ceil() as usize {
        step(
            e,
            Input {
                mouse_pos: pos,
                ..Input::default()
            },
        );
    }
}

#[test]
fn a_propertys_name_shows_what_it_does_after_a_moment() {
    let mut e = editor();
    select(&mut e, "Glow");
    let row = inspector(&e)
        .rows
        .iter()
        .find(|r| r.key == "z")
        .cloned()
        .unwrap();
    rest(&mut e, row.label, TOOLTIP_DELAY * 0.5);
    assert_eq!(tooltip(&e), None, "not yet");
    rest(&mut e, row.label, TOOLTIP_DELAY * 0.7);
    let tip = tooltip(&e).expect("shown after the delay");
    // The raw key, then what it does (v0.4 D7.5: the label reads "Z").
    assert_eq!(
        tip.text,
        format!("z: {}", ember_scene::common_property_doc("z"))
    );
    assert_eq!(tip.owner, row.label);

    // Leaving hides it.
    step(
        &mut e,
        Input {
            mouse_pos: Vec2::new(5.0, 890.0),
            ..Input::default()
        },
    );
    assert_eq!(tooltip(&e), None, "gone on leaving");

    // The field says the same, and a click into it still focuses it.
    let field = inspector(&e).fields("z")[0];
    rest(&mut e, field, TOOLTIP_DELAY * 1.2);
    assert_eq!(
        tooltip(&e).map(|t| t.text),
        Some(ember_scene::common_property_doc("z").to_string())
    );
    let r = rect_of(&e, field);
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    step(
        &mut e,
        Input {
            mouse_pos: pos,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    assert_eq!(tooltip(&e), None, "a click hides it");
    assert!(e.tree.get_as::<TextInput>(field).unwrap().base().focused);
}

#[test]
fn a_shader_comment_is_its_parameters_tooltip() {
    let mut e = editor();
    select(&mut e, "Glow");
    let m = inspector(&e).shown.material.clone().expect("a material");
    assert_eq!(m.error, None);
    let strength = &m.params[0];
    assert_eq!(strength.0, "strength");
    assert_eq!(
        strength.3,
        "How bright the glow is. 0: none. From 0 to 2. Default 0.5."
    );
    assert_eq!(m.params[1].3, "Beats with time. Default false.");
    let field = inspector(&e).param_field("strength").unwrap();
    rest(&mut e, field, TOOLTIP_DELAY * 1.2);
    assert_eq!(tooltip(&e).map(|t| t.text), Some(strength.3.clone()));
}

#[test]
fn a_script_comment_is_its_exports_tooltip() {
    let mut e = editor();
    select(&mut e, "Door");
    let script = inspector(&e).shown.script.clone().expect("a script");
    assert_eq!(
        script
            .exports
            .iter()
            .map(|(k, ..)| k.as_str())
            .collect::<Vec<_>>(),
        ["locked", "speed"]
    );
    assert_eq!(script.exports[1].1, Variant::Int(120));
    assert_eq!(
        script.docs.get("speed").map(String::as_str),
        Some("How fast the door opens, in pixels a second.")
    );
    assert_eq!(script.docs.get("locked"), None);
    let field = inspector(&e).export_field("speed").unwrap();
    rest(&mut e, field, TOOLTIP_DELAY * 1.2);
    assert_eq!(
        tooltip(&e).map(|t| t.text),
        Some("How fast the door opens, in pixels a second.".into())
    );
}

#[test]
fn the_toolbar_buttons_say_what_they_do() {
    let mut e = editor();
    let play = panel::<Toolbar>(&e.tree).unwrap().play;
    rest(&mut e, play, TOOLTIP_DELAY * 1.2);
    let tip = tooltip(&e).expect("shown").text;
    assert!(tip.starts_with("Play the game"), "{tip}");
    assert!(tip.contains("F5"), "{tip}");
}
