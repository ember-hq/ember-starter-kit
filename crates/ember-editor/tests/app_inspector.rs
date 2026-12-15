//! E4 (ADR-074) in the editor window, headless: the inspector's
//! sections, a script's exports read from the file and edited, groups,
//! the resource picker, attaching a new script, an instance override
//! reset, and the Signals tab connecting a signal to a script function.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{Action, EditorApp, Inspector, NEW_SCRIPT, Page, panel};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Door", class: "Area2D", parent: ".", script: "scripts/door.luau", properties: {"speed": Int(3)}),
        (name: "Timer", class: "Timer", parent: "."),
        (name: "Sky", class: "Sprite", parent: "."),
        (name: "Crate", parent: ".", instance: "crate.escene", properties: {"position": Vec2(5.0, 6.0)}),
    ],
)"#;

const DOOR: &str = r#"
export = { speed = 2, open = false }
signals = { "opened" }

function ready(self) end

function on_enter(self, body) end
"#;

fn project() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-inspector-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(
        dir.join("crate.escene"),
        r#"(format: 1, uid: "uid://crate", nodes: [(name: "Crate", class: "Shape2D")])"#,
    )
    .unwrap();
    std::fs::write(dir.join("scripts/door.luau"), DOOR).unwrap();
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/pixel.png"),
        dir.join("art/sky.png"),
    )
    .unwrap();
    dir
}

fn editor() -> (Editor, PathBuf) {
    let dir = project();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc);
    app.scene_root = Some(dir.clone());
    let mut tree = build_tree_with(app);
    let _ = &mut tree;
    let mut e = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    (e, dir)
}

fn build_tree_with(app: EditorApp) -> ember_scene::NodeTree {
    ember_editor::app::build_app_tree(app)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn inspector(e: &Editor) -> Inspector {
    panel::<Inspector>(&e.tree).unwrap().clone()
}

fn select(e: &mut Editor, path: &str) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let id = app.doc.find(path).unwrap();
    app.select(Some(id));
    idle(e);
    idle(e);
    idle(e);
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    assert!(r.w > 0.0, "laid out");
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    idle(e);
    idle(e);
    idle(e);
}

#[track_caller]
fn action(e: &mut Editor, a: Action) {
    let b = inspector(e)
        .action_button(&a)
        .unwrap_or_else(|| panic!("no button for {a:?}"));
    click(e, b);
}

fn type_enter(e: &mut Editor, field: NodeId, text: &str) {
    let root_ui = panel::<Inspector>(&e.tree).unwrap().panel;
    let _ = root_ui;
    {
        let f = e.tree.get_as_mut::<TextInput>(field).unwrap();
        f.set_text(text);
    }
    // Focus it with a click, then Enter.
    let r = e.tree.get_as::<TextInput>(field).unwrap().rect();
    let pos = Vec2::new(r.x + 4.0, r.y + r.h / 2.0);
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_left_released: true,
            ..Input::default()
        },
    );
    step(
        e,
        Input {
            keys_pressed: vec![Key::Enter],
            keys_down: vec![Key::Enter],
            ..Input::default()
        },
    );
    idle(e);
    idle(e);
    idle(e);
}

fn id(e: &Editor, path: &str) -> NodeId {
    app(e).doc.find(path).unwrap()
}

#[test]
fn script_exports_groups_and_sections() {
    let (mut e, dir) = editor();
    select(&mut e, "Door");
    let i = inspector(&e);
    let script = i.shown.script.clone().unwrap();
    assert_eq!(script.path, "scripts/door.luau");
    assert_eq!(
        script.exports,
        [
            ("open".to_string(), Variant::Bool(false), false),
            ("speed".to_string(), Variant::Int(3), true),
        ]
    );
    assert_eq!(i.captions.len(), 2, "Transform, then Area2D");

    // An export typed in, a bool toggled, a value reset.
    let field = i.export_field("speed").unwrap();
    type_enter(&mut e, field, "7");
    let door = id(&e, "Door");
    let overrides = |e: &Editor| app(e).doc.script_of(door).unwrap().overrides.clone();
    assert_eq!(overrides(&e).get("speed"), Some(&Variant::Int(7)));
    action(&mut e, Action::ToggleExport("open".into()));
    assert_eq!(overrides(&e).get("open"), Some(&Variant::Bool(true)));
    action(&mut e, Action::ResetExport("speed".into()));
    assert_eq!(overrides(&e).get("speed"), None);

    // Groups: typed and added, then removed.
    let field = inspector(&e).group_field.unwrap();
    type_enter(&mut e, field, "doors");
    assert_eq!(app(&e).doc.tree().groups_of(door), ["doors"]);
    action(&mut e, Action::RemoveGroup("doors".into()));
    assert!(app(&e).doc.tree().groups_of(door).is_empty());

    // Detach, then attach a new script made for the node.
    select(&mut e, "Timer");
    action(&mut e, Action::Attach);
    let picker = inspector(&e);
    let names: Vec<_> = picker
        .picker_items
        .iter()
        .map(|(_, r)| r.as_str())
        .collect();
    assert_eq!(names, [NEW_SCRIPT, "scripts/door.luau"]);
    click(&mut e, picker.picker_items[0].0);
    assert!(dir.join("scripts/timer.luau").is_file());
    assert_eq!(
        app(&e).doc.script_of(id(&e, "Timer")).unwrap().path,
        "scripts/timer.luau"
    );
    assert!(inspector(&e).picking.is_none());
    action(&mut e, Action::Detach);
    assert!(app(&e).doc.script_of(id(&e, "Timer")).is_none());
}

#[test]
fn the_picker_overrides_and_signals() {
    let (mut e, _dir) = editor();
    // The texture picker lists the project's images.
    select(&mut e, "Sky");
    action(&mut e, Action::Pick("texture"));
    let i = inspector(&e);
    assert_eq!(i.picker_items.len(), 1);
    click(&mut e, i.picker_items[0].0);
    assert_eq!(
        app(&e).doc.property_text(id(&e, "Sky"), "texture").unwrap(),
        "art/sky.png"
    );

    // An instance's override: marked, and × puts it back.
    select(&mut e, "Crate");
    assert_eq!(inspector(&e).shown.overridden, ["position"]);
    action(&mut e, Action::Reset("position"));
    assert_eq!(
        app(&e)
            .doc
            .property_text(id(&e, "Crate"), "position")
            .unwrap(),
        "0.0, 0.0"
    );
    assert!(inspector(&e).shown.overridden.is_empty());

    // Signals: the class's and the script's; connect one to on_enter.
    select(&mut e, "Door");
    let tab = inspector(&e).signals_tab;
    click(&mut e, tab);
    assert_eq!(inspector(&e).page, Page::Signals);
    let signals: Vec<_> = inspector(&e)
        .shown
        .signals
        .iter()
        .map(|(s, _)| s.clone())
        .collect();
    assert_eq!(signals, ["body_entered", "body_exited", "opened"]);
    action(&mut e, Action::Connect("body_entered".into()));
    let form = inspector(&e).connecting.clone().unwrap();
    assert_eq!(form.targets.len(), 1);
    assert_eq!(form.targets[0].2, ["on_enter", "ready"], "handlers first");
    let ok = inspector(&e).connect_ok;
    click(&mut e, ok);
    let c = &app(&e).doc.connections()[0];
    assert_eq!(
        (c.signal.as_str(), c.method.as_str()),
        ("body_entered", "on_enter")
    );
    assert_eq!(
        inspector(&e).shown.signals[0].1,
        [(0, "→ Door.on_enter".to_string())]
    );
    assert_eq!(
        inspector(&e).shown.incoming,
        [(0, "Door.body_entered → on_enter".to_string())]
    );
    action(&mut e, Action::Disconnect(0));
    assert!(app(&e).doc.connections().is_empty());
}
