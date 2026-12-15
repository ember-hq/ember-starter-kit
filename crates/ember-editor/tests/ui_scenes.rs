//! UI in the editor (v0.3 U4): a scene with a `CanvasLayer`, a
//! `UiRoot` and controls opens laid out on the game's canvas, its
//! controls can be picked, Add Node lists them under UI, and Play runs
//! them.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, build_app_tree};
use ember_input::{Input, InputSink, Key};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use std::sync::atomic::{AtomicU32, Ordering};

const SCENE: &str = r#"(format: 1, uid: "uid://menu", nodes: [
    (name: "Menu", class: "Node2D"),
    (name: "Hud", class: "CanvasLayer", parent: "."),
    (name: "Ui", class: "UiRoot", parent: "Hud"),
    (name: "Title", class: "Label", parent: "Hud/Ui", properties: {
        "text": String("Afterglow"),
        "anchors": String("center"),
    }),
])"#;

fn classes() -> std::sync::Arc<ember_core::ClassDB> {
    let mut c = ember_scene::builtin_classes();
    ember_ui::register_classes(&mut c);
    std::sync::Arc::new(c)
}

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn editor() -> Editor {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-ui-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("menu.escene"), SCENE).unwrap();
    let doc = Document::open_with(
        dir.join("menu.escene"),
        classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_viewport(Some(glam::Vec2::new(320.0, 180.0)));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    for _ in 0..3 {
        e.process(1.0 / 60.0);
        e.draw();
    }
    e
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

#[test]
fn a_ui_scene_opens_laid_out_on_the_games_canvas() {
    let e = editor();
    let doc = &app(&e).doc;
    let title = doc.tree().find(doc.root(), "Hud/Ui/Title").unwrap();
    let bounds = doc
        .tree()
        .get(title)
        .unwrap()
        .local_bounds()
        .expect("laid out");
    // Anchored at the centre of the 320 × 180 canvas (its top-left
    // there, as `center` anchors do), sized by its text.
    assert_eq!((bounds.x, bounds.y), (160.0, 90.0), "{bounds:?}");
    assert!(bounds.w > 0.0 && bounds.h > 0.0);
    assert!(!doc.is_dirty(), "laying out is not an edit");
}

#[test]
fn add_node_lists_the_ui_classes() {
    let e = editor();
    let groups = &app(&e).doc.addable_groups();
    let ui = groups.iter().find(|(g, _)| *g == "UI").expect("a UI group");
    for class in ["CanvasLayer", "UiRoot", "Panel", "Label", "Button", "VBox"] {
        assert!(ui.1.contains(&class), "{class} in {:?}", ui.1);
    }
}

#[test]
fn play_runs_the_scenes_ui() {
    let mut e = editor();
    e.set_input(Input {
        keys_pressed: vec![Key::F6],
        keys_down: vec![Key::F6],
        ..Input::default()
    });
    e.process(1.0 / 60.0);
    e.draw();
    e.set_input(Input::default());
    e.process(1.0 / 60.0);
    e.draw();
    let play = app(&e).play_session().expect("playing");
    let tree = play.tree();
    let title = tree.find(tree.root().unwrap(), "Hud/Ui/Title").unwrap();
    let label = tree.get_as::<ember_ui::Label>(title).unwrap();
    assert_eq!(label.text, "Afterglow");
    assert!(
        tree.get(title).unwrap().local_bounds().is_some(),
        "laid out in Play"
    );
}
