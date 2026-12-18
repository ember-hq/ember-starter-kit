//! The spacing system's key alignments, headless (v0.4 editor polish):
//! the left dock, the Inspector and the bottom dock keep their content
//! at the same panel padding, their tab strips start their chips at the
//! same inset, the left dock's filter lines up with the Inspector's
//! name field, and the settings dialogs keep their content at the
//! dialog padding.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::dialog::{self, Shell};

use ember_editor::app::outline::Outline;
use ember_editor::app::style::space;
use ember_editor::app::{
    BottomTab, DockPlace, EditorApp, EditorCommand, EditorPage, EditorSettingsPanel, Inspector,
    MenuBar, OutputPanel, SettingsPanel, build_app_tree, panel,
};
use ember_input::{Input, InputSink};
use ember_scene::{NodeId, NodeTree, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(format: 1, name: "Pads", slug: "pads", main_scene: "main.escene")"#;
const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D"),
    (name: "Child", class: "Node2D", parent: "."),
])"#;

fn temp() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-spacing-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn editor() -> Editor {
    let dir = temp();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_project(dir, "Pads".into());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    frames(&mut e, 3);
    e
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn frames(e: &mut Editor, n: usize) {
    for _ in 0..n {
        step(e, Input::default());
    }
}

fn request(e: &mut Editor, command: EditorCommand) {
    let root = e.tree.root().unwrap();
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .request(command);
    frames(e, 3);
}

fn select(e: &mut Editor, path: &str) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let id = app.doc.find(path).unwrap();
    app.select(Some(id));
    frames(e, 3);
}

fn ui_root(tree: &NodeTree) -> NodeId {
    let root = tree.root().unwrap();
    *tree
        .children(root)
        .iter()
        .find(|&&id| tree.get_as::<UiRoot>(id).is_some())
        .unwrap()
}

/// Any control's rect.
fn rect_of(e: &Editor, id: NodeId) -> Rect {
    let ui = e.tree.get_as::<UiRoot>(ui_root(&e.tree)).unwrap();
    ui.registry().cast(e.tree.get(id).unwrap()).unwrap().rect()
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let r = rect_of(e, id);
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
    frames(e, 3);
}

#[test]
fn the_docks_share_the_panel_padding_and_the_strip_inset() {
    let mut e = editor();
    select(&mut e, "Child");
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Output)),
    );
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    let inspector = panel::<Inspector>(&e.tree).unwrap().clone();
    let output = panel::<OutputPanel>(&e.tree).unwrap().clone();
    let left = rect_of(&e, outline.panel);
    let right = rect_of(&e, inspector.panel);
    let bottom = rect_of(&e, output.panel);

    // Content: the panel padding from each dock's edge.
    let filter = rect_of(&e, outline.filter_field);
    assert_eq!(filter.x - left.x, space::PANEL_PAD, "left dock filter");
    let tile = rect_of(&e, inspector.tile);
    assert_eq!(tile.x - right.x, space::PANEL_PAD, "Inspector card");
    let lines = rect_of(&e, output.scroll);
    assert_eq!(lines.x - bottom.x, space::PANEL_PAD, "bottom dock body");

    // Tab strips: the first chip at the strip inset.
    let scene_tab = rect_of(&e, outline.scene_tab);
    assert_eq!(scene_tab.x - left.x, space::STRIP_PAD, "left dock tabs");
    let props_tab = rect_of(&e, inspector.props_tab);
    assert_eq!(props_tab.x - right.x, space::STRIP_PAD, "Inspector tabs");
    let output_tab = rect_of(&e, output.tabs.output);
    assert_eq!(output_tab.x - bottom.x, space::STRIP_PAD, "bottom tabs");

    // The left dock's filter and the Inspector's name field start on
    // one line.
    let name = rect_of(&e, inspector.name_input);
    assert_eq!(filter.y, name.y, "filter and name field tops");
}

/// The page column and the footer's buttons sit the dialog padding in
/// from the body's edges, and the page header lines up with the page.
fn padded(e: &Editor, shell: &Shell, what: &str) {
    let body = rect_of(e, shell.scroll);
    let page = rect_of(e, shell.pages[shell.page]);
    let title = rect_of(e, shell.header_title);
    let card = rect_of(e, shell.card);
    let primary = rect_of(e, shell.primary);
    assert_eq!(page.x - body.x, space::DIALOG_PAD, "{what}: page left");
    assert_eq!(title.x, page.x, "{what}: header over the page");
    assert_eq!(
        card.x + card.w - (primary.x + primary.w),
        space::DIALOG_PAD,
        "{what}: footer right"
    );
}

#[test]
fn the_settings_dialogs_use_the_dialog_padding() {
    assert_eq!(dialog::PAGE_PAD, space::DIALOG_PAD);

    let mut e = editor();
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let file = m.menus.iter().find(|m| m.title == "File").unwrap().clone();
    click(&mut e, file.button);
    let item = file
        .items
        .iter()
        .map(|(b, _)| *b)
        .find(|&b| e.tree.get_as::<Button>(b).unwrap().text == "Project Settings…")
        .unwrap();
    click(&mut e, item);
    let project = panel::<SettingsPanel>(&e.tree).unwrap().clone();
    assert!(project.is_open(&e.tree));
    padded(&e, &project.shell, "Project Settings");

    let mut e = editor();
    request(
        &mut e,
        EditorCommand::OpenEditorSettings {
            page: EditorPage::General,
        },
    );
    let settings = panel::<EditorSettingsPanel>(&e.tree).unwrap().clone();
    assert!(settings.is_open(&e.tree));
    padded(&e, &settings.shell, "Editor Settings");
}
