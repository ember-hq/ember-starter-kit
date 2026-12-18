//! The Add Node dialog (v0.4 D7.8), headless: each way to open it, the
//! search ranking, the keys, adding as one undo step, closing without
//! adding, Recent, and the dock without its old Add Node tab.

mod nodes;

use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::add_node::ListRow;
use ember_editor::app::{
    AddNodeDialog, ClassList, EditorApp, LeftTab, MenuBar, Outline, Toolbar, build_tree, panel,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-add-node-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/player.escene");
    let path = dir.join("player.escene");
    std::fs::copy(fixture, &path).unwrap();
    path
}

fn editor() -> Editor {
    let doc = Document::open(scratch(), nodes::classes()).unwrap();
    let mut e = SceneLoop::new(
        build_tree(doc),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    step(&mut e, Input::default());
    e
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn widget<T: 'static>(e: &Editor, id: NodeId) -> &T {
    e.tree
        .get(id)
        .unwrap()
        .as_any()
        .downcast_ref::<T>()
        .unwrap()
}

fn dialog(e: &Editor) -> AddNodeDialog {
    panel::<AddNodeDialog>(&e.tree).unwrap().clone()
}

fn is_open(e: &Editor) -> bool {
    dialog(e).is_open(&e.tree)
}

fn focused(e: &Editor) -> Option<NodeId> {
    let p = app(e).panels().unwrap();
    widget::<UiRoot>(e, p.ui_root).focused()
}

fn click_at(e: &mut Editor, pos: Vec2) {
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
    idle(e);
}

fn click_button(e: &mut Editor, id: NodeId) {
    let r = widget::<Button>(e, id).rect();
    click_at(e, Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5));
}

/// Press `key` with `held` down.
fn chord(e: &mut Editor, held: &[Key], key: Key) {
    let mut down = held.to_vec();
    down.push(key);
    step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: down,
            ..Input::default()
        },
    );
    idle(e);
}

/// Type `text` into the focused control.
fn type_text(e: &mut Editor, text: &str) {
    step(
        e,
        Input {
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
    idle(e);
}

fn outline_names(e: &Editor) -> Vec<String> {
    app(e).doc.outline().into_iter().map(|r| r.name).collect()
}

/// Click the outline row of `name`.
fn select(e: &mut Editor, name: &str) {
    let rows = app(e).doc.outline();
    let i = rows.iter().position(|r| r.name == name).unwrap();
    let button = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    click_button(e, button);
    assert_eq!(app(e).selected, Some(rows[i].id));
}

/// The node `name` and its parent's name.
fn parent_of(e: &Editor, name: &str) -> Option<String> {
    let doc = &app(e).doc;
    let id = doc.find(name).or_else(|| {
        doc.outline()
            .into_iter()
            .find(|r| r.name == name)
            .map(|r| r.id)
    })?;
    let parent = doc.tree().parent(id)?;
    doc.tree().get(parent).map(|n| n.name().to_string())
}

fn ctrl() -> Key {
    if cfg!(target_os = "macos") {
        Key::LeftSuper
    } else {
        Key::LeftControl
    }
}

#[test]
fn the_dock_has_no_add_node_tab() {
    let e = editor();
    assert_eq!(LeftTab::ALL, [LeftTab::Scene, LeftTab::Project]);
    let o = panel::<Outline>(&e.tree).unwrap();
    let mut stack = vec![o.strip];
    let mut tabs = Vec::new();
    while let Some(id) = stack.pop() {
        stack.extend(e.tree.children(id).iter().copied());
        if let Some(b) = e
            .tree
            .get(id)
            .and_then(|n| n.as_any().downcast_ref::<Button>())
        {
            tabs.push(b.text.clone());
        }
    }
    assert!(tabs.contains(&"Scene".to_string()), "{tabs:?}");
    assert!(!tabs.iter().any(|t| t == "Add Node"), "{tabs:?}");
}

#[test]
fn the_toolbar_button_opens_it_with_the_search_focused() {
    let mut e = editor();
    assert!(!is_open(&e));
    let add = panel::<Toolbar>(&e.tree).unwrap().add;
    click_button(&mut e, add);
    assert!(is_open(&e));
    let d = dialog(&e);
    assert_eq!(focused(&e), Some(d.search));
    // Empty search: by group, the first class lit.
    assert_eq!(d.rows[0], ListRow::Group("Node".into()));
    assert_eq!(d.highlighted(), Some("Node"));
    assert!(app(&e).status.contains("Player"), "{}", app(&e).status);
}

#[test]
fn node_menu_add_node_opens_it() {
    let mut e = editor();
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let i = m.menus.iter().position(|m| m.title == "Node").unwrap();
    click_button(&mut e, m.menus[i].button);
    let item = *m.menus[i]
        .items
        .iter()
        .map(|(b, _)| b)
        .find(|&&b| widget::<Button>(&e, b).text == "Add Node…")
        .unwrap();
    click_button(&mut e, item);
    assert!(is_open(&e));
}

#[test]
fn ctrl_a_opens_it_but_not_while_typing_and_a_alone_does_nothing() {
    let mut e = editor();
    chord(&mut e, &[], Key::A);
    assert!(!is_open(&e), "A alone no longer opens it");
    // In the Scene tab's filter, Ctrl+A belongs to the field.
    let field = panel::<Outline>(&e.tree).unwrap().filter_field;
    let r = widget::<TextInput>(&e, field).rect();
    click_at(&mut e, Vec2::new(r.x + 10.0, r.y + r.h / 2.0));
    assert_eq!(focused(&e), Some(field));
    chord(&mut e, &[ctrl()], Key::A);
    assert!(!is_open(&e), "a text field keeps Ctrl+A");
    // With the tree's rows: it opens.
    select(&mut e, "Gun");
    chord(&mut e, &[ctrl()], Key::A);
    assert!(is_open(&e));
    chord(&mut e, &[Key::RightControl], Key::A);
    assert!(is_open(&e), "Ctrl+A again in the search does not close it");
}

#[test]
fn the_row_menu_add_child_node_opens_it_for_that_row() {
    let mut e = editor();
    let rows = app(&e).doc.outline();
    let i = rows.iter().position(|r| r.name == "Hitbox").unwrap();
    let button = panel::<Outline>(&e.tree).unwrap().rows[i].0;
    let r = widget::<Button>(&e, button).rect();
    let pos = Vec2::new(r.x + 30.0, r.y + r.h / 2.0);
    step(
        &mut e,
        Input {
            mouse_pos: pos,
            mouse_right_pressed: true,
            mouse_right_down: true,
            ..Input::default()
        },
    );
    step(
        &mut e,
        Input {
            mouse_pos: pos,
            mouse_right_released: true,
            ..Input::default()
        },
    );
    idle(&mut e);
    let o = panel::<Outline>(&e.tree).unwrap().clone();
    let item = o
        .menu
        .rows()
        .into_iter()
        .find(|&b| {
            e.tree
                .get_as::<Button>(b)
                .is_some_and(|x| x.text == "Add Child Node…")
        })
        .expect("the row menu has Add Child Node…");
    click_button(&mut e, item);
    assert!(is_open(&e));
    chord(&mut e, &[], Key::Enter);
    assert_eq!(parent_of(&e, "Node").as_deref(), Some("Hitbox"));
}

#[test]
fn typing_ranks_the_best_class_first() {
    let mut e = editor();
    chord(&mut e, &[ctrl()], Key::A);
    type_text(&mut e, "kin");
    let d = dialog(&e);
    assert_eq!(d.query, "kin");
    assert_eq!(d.highlighted(), Some("KinematicBody2D"));
    assert!(d.rows.iter().all(ListRow::is_class), "flat while searching");
    // The list control shows the same rows, the matched letters lit.
    let list = widget::<ClassList>(&e, d.list);
    match &list.rows[0] {
        ListRow::Class { class, hits, .. } => {
            assert_eq!(*class, "KinematicBody2D");
            assert_eq!(hits, &[0, 1, 2]);
        }
        other => panic!("{other:?}"),
    }
    // Words from a description find a class too.
    let field = d.search;
    e.tree
        .get_mut(field)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<TextInput>()
        .unwrap()
        .set_text("");
    type_text(&mut e, "counts down");
    assert_eq!(dialog(&e).highlighted(), Some("Timer"));
    // Nothing found: no highlight, Return adds nothing.
    type_text(&mut e, "zzz");
    assert_eq!(dialog(&e).highlighted(), None);
    let before = outline_names(&e);
    chord(&mut e, &[], Key::Enter);
    assert_eq!(outline_names(&e), before);
    assert!(is_open(&e));
}

#[test]
fn keys_move_and_return_adds_under_the_selection_in_one_undo_step() {
    let mut e = editor();
    select(&mut e, "Sprite");
    chord(&mut e, &[ctrl()], Key::A);
    assert_eq!(dialog(&e).highlighted(), Some("Node"));
    chord(&mut e, &[], Key::Down);
    chord(&mut e, &[], Key::Down);
    assert_eq!(dialog(&e).highlighted(), Some("Tween"));
    assert_eq!(focused(&e), Some(dialog(&e).search), "↓ keeps the search");
    chord(&mut e, &[], Key::Up);
    assert_eq!(dialog(&e).highlighted(), Some("Timer"));
    // Up from the first wraps to the last.
    chord(&mut e, &[], Key::Up);
    chord(&mut e, &[], Key::Up);
    let last = dialog(&e)
        .rows
        .iter()
        .rev()
        .find_map(|r| match r {
            ListRow::Class { class, .. } => Some(*class),
            ListRow::Group(_) => None,
        })
        .unwrap();
    assert_eq!(dialog(&e).highlighted(), Some(last));
    chord(&mut e, &[], Key::Down);
    chord(&mut e, &[], Key::Down);
    chord(&mut e, &[], Key::Down);
    assert_eq!(dialog(&e).highlighted(), Some("Tween"));
    let before = outline_names(&e);
    chord(&mut e, &[], Key::Enter);
    assert!(!is_open(&e), "Return adds and closes");
    assert_eq!(parent_of(&e, "Tween").as_deref(), Some("Sprite"));
    let added = app(&e).doc.find("Sprite/Tween");
    assert!(added.is_some());
    assert_eq!(app(&e).selected, added, "the new node is selected");
    chord(&mut e, &[ctrl()], Key::Z);
    assert_eq!(outline_names(&e), before, "one undo takes it back");
}

#[test]
fn escape_and_a_click_beside_close_without_adding() {
    let mut e = editor();
    let before = outline_names(&e);
    chord(&mut e, &[ctrl()], Key::A);
    type_text(&mut e, "spr");
    chord(&mut e, &[], Key::Escape);
    assert!(!is_open(&e));
    assert_eq!(outline_names(&e), before);
    assert!(!app(&e).doc.is_dirty());
    // Again, the search starts empty; a click beside the card closes.
    chord(&mut e, &[ctrl()], Key::A);
    assert_eq!(dialog(&e).query, "");
    click_at(&mut e, Vec2::new(20.0, 690.0));
    assert!(!is_open(&e));
    assert_eq!(outline_names(&e), before);
}

#[test]
fn a_double_click_adds_and_recent_lists_it_first() {
    let mut e = editor();
    chord(&mut e, &[ctrl()], Key::A);
    type_text(&mut e, "area");
    let d = dialog(&e);
    let r = widget::<ClassList>(&e, d.list).row_rect(0).unwrap();
    let pos = Vec2::new(r.x + 60.0, r.y + r.h / 2.0);
    for _ in 0..2 {
        step(
            &mut e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: true,
                mouse_left_down: true,
                ..Input::default()
            },
        );
        step(
            &mut e,
            Input {
                mouse_pos: pos,
                mouse_left_released: true,
                ..Input::default()
            },
        );
    }
    idle(&mut e);
    assert!(!is_open(&e));
    // Nothing selected: under the root.
    assert_eq!(parent_of(&e, "Area2D").as_deref(), Some("Player"));
    chord(&mut e, &[ctrl()], Key::A);
    let d = dialog(&e);
    assert_eq!(d.rows[0], ListRow::Group("Recent".into()));
    assert!(matches!(
        d.rows[1],
        ListRow::Class {
            class: "Area2D",
            ..
        }
    ));
    assert_eq!(d.highlighted(), Some("Area2D"));
}

#[test]
fn a_click_lights_a_row_and_the_wheel_scrolls_the_list() {
    let mut e = editor();
    chord(&mut e, &[ctrl()], Key::A);
    let d = dialog(&e);
    let r = widget::<ClassList>(&e, d.list).row_rect(3).unwrap();
    click_at(&mut e, Vec2::new(r.x + 60.0, r.y + r.h / 2.0));
    assert!(is_open(&e), "one click only lights");
    assert_eq!(dialog(&e).highlighted(), Some("Tween"));
    assert_eq!(focused(&e), Some(d.search), "the keys stay in the search");
    let s = widget::<ScrollContainer>(&e, d.scroll).rect();
    step(
        &mut e,
        Input {
            mouse_pos: Vec2::new(s.x + 40.0, s.y + 40.0),
            mouse_wheel: Vec2::new(0.0, -3.0),
            ..Input::default()
        },
    );
    idle(&mut e);
    assert!(widget::<ScrollContainer>(&e, d.scroll).scroll() > 0.0);
    // ↓ to a row below the view scrolls it into view.
    for _ in 0..20 {
        chord(&mut e, &[], Key::Down);
    }
    let d = dialog(&e);
    let row = d.highlight.unwrap();
    let r = widget::<ClassList>(&e, d.list).row_rect(row).unwrap();
    let s = widget::<ScrollContainer>(&e, d.scroll).rect();
    assert!(
        r.y >= s.y - 0.5 && r.y + r.h <= s.y + s.h + 0.5,
        "{r:?} in {s:?}"
    );
}

#[test]
fn the_cross_closes_it_without_adding() {
    let mut e = editor();
    let before = outline_names(&e);
    chord(&mut e, &[ctrl()], Key::A);
    let d = dialog(&e);
    let close = widget::<Button>(&e, d.close);
    assert_eq!(close.base().tooltip, "Close (Esc)");
    // At the header's right, beside the search, centred on its height.
    let (c, s) = (close.rect(), widget::<TextInput>(&e, d.search).rect());
    assert!(c.x > s.x + s.w, "{c:?} {s:?}");
    assert!(((c.y + c.h / 2.0) - (s.y + s.h / 2.0)).abs() <= 0.5);
    click_button(&mut e, d.close);
    assert!(!is_open(&e));
    assert_eq!(outline_names(&e), before);
}

#[test]
fn the_magnifier_sits_inside_the_search_centred_on_its_text() {
    let mut e = editor();
    chord(&mut e, &[ctrl()], Key::A);
    let d = dialog(&e);
    let field = widget::<TextInput>(&e, d.search);
    assert!(field.icon.is_some(), "the sheet's magnifier");
    let (icon, r) = (field.icon_rect().unwrap(), field.rect());
    assert!(r.contains(Vec2::new(icon.x, icon.y)), "inside the field");
    // Centred on the field's height (snapped to whole units), and as far
    // from its left edge as it is from its top and bottom: no button
    // beside it any more.
    let gap_top = icon.y - r.y;
    let gap_bottom = r.y + r.h - (icon.y + icon.h);
    assert!((gap_top - gap_bottom).abs() <= 1.0, "{icon:?} {r:?}");
    assert!(
        icon.x - r.x >= 6.0 && icon.x - r.x <= gap_top + 1.0,
        "{icon:?} {r:?}"
    );
}

/// The dev aid behind `scripts/ui-shots.py`: the UI's parts by name,
/// the dialog among them once it is open.
#[test]
fn the_ui_parts_name_the_bars_docks_and_the_open_dialog() {
    let mut e = editor();
    let names = |e: &Editor| -> Vec<&'static str> {
        app(e)
            .ui_parts(&e.tree)
            .into_iter()
            .map(|(n, _)| n)
            .collect()
    };
    let before = names(&e);
    for part in [
        "top-bar",
        "status-bar",
        "left-dock",
        "right-dock",
        "scene-view",
        "zoom-bar",
    ] {
        assert!(before.contains(&part), "{part}: {before:?}");
    }
    assert!(!before.contains(&"dialog"));
    let add = panel::<Toolbar>(&e.tree).unwrap().add;
    click_button(&mut e, add);
    let parts = app(&e).ui_parts(&e.tree);
    let card = parts
        .iter()
        .find(|(n, _)| *n == "dialog")
        .expect("the dialog")
        .1;
    assert!(card.w > 200.0 && card.h > 200.0, "{card:?}");
    let json: serde_json::Value = serde_json::from_str(&app(&e).ui_parts_json(&e.tree)).unwrap();
    assert_eq!(json["window"][0], 1100.0);
    assert_eq!(json["parts"]["dialog"][2], card.w);
}
