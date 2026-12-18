//! The Scene tab's tree (v0.4 D7.5), headless: the filter, folds, the
//! eye flipping `visible` (undoable), the editor-only lock (scene view
//! picks pass over a locked node, the tree still selects it, the scene
//! file never holds it), drags that reparent and reorder (one undo step
//! each), the row menu, and the pause toggle kept in step with the
//! inspector's process mode list.

use ember_assets::AssetServer;
use ember_assets::storage::Storage;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, Inspector, Outline, build_app_tree, panel, preview_camera};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://tree",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Back",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(100.0, 100.0), "size": Vec2(80.0, 80.0)},
        ),
        (name: "Player", class: "Node2D", parent: "."),
        (
            name: "Look",
            class: "Shape2D",
            parent: "Player",
            properties: {"position": Vec2(120.0, 120.0), "size": Vec2(20.0, 20.0)},
        ),
        (name: "Gun", class: "Shape2D", parent: "Player"),
        (name: "Coin", class: "Label2D", parent: "."),
    ],
)"#;

fn dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-tree-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("level.escene"), SCENE).unwrap();
    dir
}

fn editor_in(dir: &PathBuf) -> Editor {
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_storage(Storage::in_dir("ember-editor", dir.join("cfg")));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    idle(&mut e);
    e
}

fn editor() -> (Editor, PathBuf) {
    let dir = dir();
    (editor_in(&dir), dir)
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn idle(e: &mut Editor) -> bool {
    step(e, Input::default())
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn outline(e: &Editor) -> Outline {
    panel::<Outline>(&e.tree).unwrap().clone()
}

fn id(e: &Editor, path: &str) -> NodeId {
    app(e).doc.find(path).unwrap()
}

/// The names of the rows shown, in order.
fn shown(e: &Editor) -> Vec<String> {
    let o = outline(e);
    o.tree_rows
        .iter()
        .map(|r| o.entries[r.entry].name.clone())
        .collect()
}

fn rect(e: &Editor, id: NodeId) -> Rect {
    let n = e.tree.get(id).unwrap().as_any();
    n.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| n.downcast_ref::<OptionButton>().map(|o| o.rect()))
        .or_else(|| n.downcast_ref::<Panel>().map(|p| p.rect()))
        .or_else(|| n.downcast_ref::<TextInput>().map(|p| p.rect()))
        .unwrap()
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        ..Input::default()
    }
}

fn click_at(e: &mut Editor, pos: Vec2) {
    step(e, mouse(pos, true, true, false));
    step(e, mouse(pos, false, false, true));
    idle(e);
    idle(e);
}

fn click(e: &mut Editor, id: NodeId) {
    let r = rect(e, id);
    click_at(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
}

/// The shown row of node `path`.
fn row(e: &Editor, path: &str) -> ember_editor::app::outline::TreeRow {
    let node = id(e, path);
    *outline(e)
        .tree_rows
        .iter()
        .find(|r| r.node == node)
        .unwrap_or_else(|| panic!("{path} is not shown"))
}

/// Press on `from`, move in steps to `to`, release.
fn drag(e: &mut Editor, from: Vec2, to: Vec2) {
    step(e, mouse(from, true, true, false));
    for t in [0.25, 0.5, 0.75, 1.0] {
        step(e, mouse(from.lerp(to, t), false, true, false));
    }
    step(e, mouse(to, false, false, true));
    idle(e);
    idle(e);
}

fn key(e: &mut Editor, held: &[Key], key: Key) -> bool {
    let mut down = held.to_vec();
    down.push(key);
    let running = step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: down,
            ..Input::default()
        },
    );
    running && idle(e)
}

fn undo(e: &mut Editor) {
    key(e, &[Key::LeftControl], Key::Z);
    idle(e);
}

fn type_filter(e: &mut Editor, text: &str) {
    let field = outline(e).filter_field;
    click(e, field);
    step(
        e,
        Input {
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
    idle(e);
}

fn names(e: &Editor) -> Vec<String> {
    app(e).doc.outline().into_iter().map(|r| r.name).collect()
}

#[test]
fn every_row_has_a_fold_arrow_eye_and_lock_where_they_apply() {
    let (e, _) = editor();
    assert_eq!(
        shown(&e),
        ["Level", "Back", "Player", "Look", "Gun", "Coin"]
    );
    let o = outline(&e);
    assert_eq!(o.rows.len(), 6, "rows keep (name button, node)");
    // A fold arrow on nodes with children only.
    assert!(row(&e, "").fold.is_some());
    assert!(row(&e, "Player").fold.is_some());
    assert!(row(&e, "Back").fold.is_none());
    // An eye on every node with `visible`, a lock column on each.
    for path in ["Back", "Player", "Coin"] {
        assert!(row(&e, path).eye.is_some(), "{path}");
        assert!(row(&e, path).lock.is_some(), "{path}");
    }
    // The class shows on hover only in a narrow dock.
    let b = e.tree.get_as::<Button>(row(&e, "Back").button).unwrap();
    assert_eq!(b.hint, "");
    assert!(b.text.ends_with("Back"));
}

#[test]
fn the_filter_keeps_matching_rows_and_their_ancestors_and_escape_clears_it() {
    let (mut e, _) = editor();
    type_filter(&mut e, "gu");
    assert_eq!(shown(&e), ["Level", "Player", "Gun"]);
    // By class too.
    let field = outline(&e).filter_field;
    e.tree.get_as_mut::<TextInput>(field).unwrap().set_text("");
    step(
        &mut e,
        Input {
            chars_typed: "label2".chars().collect(),
            ..Input::default()
        },
    );
    idle(&mut e);
    assert_eq!(shown(&e), ["Level", "Coin"]);
    // Escape clears it, and does not quit.
    assert!(key(&mut e, &[], Key::Escape), "still running");
    assert_eq!(outline(&e).filter, "");
    assert_eq!(shown(&e).len(), 6);
}

#[test]
fn a_fold_hides_the_children_and_is_kept_across_rebuilds() {
    let (mut e, _) = editor();
    let fold = row(&e, "Player").fold.unwrap();
    click(&mut e, fold);
    assert_eq!(shown(&e), ["Level", "Back", "Player", "Coin"]);
    assert_eq!(app(&e).selected, None, "a fold does not select");
    // A structural edit rebuilds the rows: the fold stays.
    let coin = id(&e, "Coin");
    app_mut(&mut e).select(Some(coin));
    key(&mut e, &[Key::LeftControl], Key::D);
    assert!(names(&e).contains(&"Coin2".to_string()), "{:?}", names(&e));
    assert!(!shown(&e).contains(&"Look".to_string()));
    let fold = row(&e, "Player").fold.unwrap();
    click(&mut e, fold);
    assert!(shown(&e).contains(&"Look".to_string()));
}

#[test]
fn the_eye_flips_visible_as_one_undo_step() {
    let (mut e, _) = editor();
    let back = id(&e, "Back");
    let visible = |e: &Editor| app(e).doc.property_text(back, "visible").unwrap();
    assert_eq!(visible(&e), "true");
    let eye = row(&e, "Back").eye.unwrap();
    click(&mut e, eye);
    assert_eq!(visible(&e), "false");
    assert_eq!(app(&e).doc.undo_stack().len(), 1);
    assert_eq!(app(&e).selected, None, "the eye does not select");
    // The row dims and the eye closes.
    let o = outline(&e);
    let b = e.tree.get_as::<Button>(row(&e, "Back").button).unwrap();
    assert!(b.text_color.is_some(), "a hidden node's name dims");
    assert_eq!(
        o.entries.iter().find(|en| en.node == back).unwrap().visible,
        Some(false)
    );
    undo(&mut e);
    assert_eq!(visible(&e), "true");
    let b = e.tree.get_as::<Button>(row(&e, "Back").button).unwrap();
    assert_eq!(b.text_color, None);
}

#[test]
fn a_locked_node_is_not_picked_in_the_scene_but_the_tree_selects_it() {
    let (mut e, dir) = editor();
    let back = id(&e, "Back");
    let look = id(&e, "Player/Look");
    let camera = preview_camera(app(&e).viewport, &app(&e).layout);
    let on_back = camera.world_to_screen(Vec2::new(105.0, 105.0));
    click_at(&mut e, on_back);
    assert_eq!(app(&e).selected, Some(back), "picked before the lock");

    let lock = row(&e, "Back").lock.unwrap();
    click(&mut e, lock);
    assert!(app(&e).is_edit_locked(back));
    assert!(outline(&e).locked.contains(&back));
    // Nothing else under the point: the click picks nothing now.
    click_at(&mut e, camera.world_to_screen(Vec2::new(10.0, 10.0)));
    click_at(&mut e, on_back);
    assert_eq!(app(&e).selected, None, "a locked node is passed over");
    // Over Look, in front of Back: Look still picks.
    click_at(&mut e, camera.world_to_screen(Vec2::new(125.0, 125.0)));
    assert_eq!(app(&e).selected, Some(look));
    // The tree still selects it, and a drag in the view does not move it.
    let b = row(&e, "Back").button;
    click(&mut e, b);
    assert_eq!(app(&e).selected, Some(back));
    let before = app(&e).doc.property_text(back, "position").unwrap();
    drag(&mut e, on_back, on_back + Vec2::new(40.0, 30.0));
    assert_eq!(app(&e).doc.property_text(back, "position").unwrap(), before);

    // Not in the scene file; kept in the editor's data for next time.
    key(&mut e, &[Key::LeftControl], Key::S);
    let saved = std::fs::read_to_string(dir.join("level.escene")).unwrap();
    assert!(!saved.to_lowercase().contains("lock"), "{saved}");
    let again = editor_in(&dir);
    assert!(app(&again).is_edit_locked(app(&again).doc.find("Back").unwrap()));
}

#[test]
fn dragging_a_row_onto_another_reparents_and_between_rows_reorders() {
    let (mut e, _) = editor();
    let coin = id(&e, "Coin");
    let player = id(&e, "Player");
    // Onto the middle of Player: under it, last.
    let from = rect(&e, row(&e, "Coin").button);
    let to = rect(&e, row(&e, "Player").panel);
    drag(
        &mut e,
        Vec2::new(from.x + 40.0, from.y + from.h / 2.0),
        Vec2::new(to.x + 60.0, to.y + to.h / 2.0),
    );
    assert_eq!(app(&e).doc.tree().parent(coin), Some(player));
    assert_eq!(
        names(&e),
        ["Level", "Back", "Player", "Look", "Gun", "Coin"]
    );
    assert_eq!(app(&e).doc.undo_stack().len(), 1, "one undo step");
    undo(&mut e);
    assert_eq!(app(&e).doc.tree().parent(coin), Some(id(&e, "")));

    // Between Level's first rows: the top edge of Back puts Coin before it.
    let from = rect(&e, row(&e, "Coin").button);
    let to = rect(&e, row(&e, "Back").panel);
    drag(
        &mut e,
        Vec2::new(from.x + 40.0, from.y + from.h / 2.0),
        Vec2::new(to.x + 60.0, to.y + 3.0),
    );
    assert_eq!(
        names(&e),
        ["Level", "Coin", "Back", "Player", "Look", "Gun"]
    );
    undo(&mut e);
    assert_eq!(
        names(&e),
        ["Level", "Back", "Player", "Look", "Gun", "Coin"]
    );

    // The bottom edge of Back: after it.
    let from = rect(&e, row(&e, "Coin").button);
    let to = rect(&e, row(&e, "Back").panel);
    drag(
        &mut e,
        Vec2::new(from.x + 40.0, from.y + from.h / 2.0),
        Vec2::new(to.x + 60.0, to.y + to.h - 3.0),
    );
    assert_eq!(
        names(&e),
        ["Level", "Back", "Coin", "Player", "Look", "Gun"]
    );
    // A row is never dropped under itself.
    let from = rect(&e, row(&e, "Player").button);
    let to = rect(&e, row(&e, "Player/Look").panel);
    drag(
        &mut e,
        Vec2::new(from.x + 40.0, from.y + from.h / 2.0),
        Vec2::new(to.x + 60.0, to.y + to.h / 2.0),
    );
    assert_eq!(app(&e).doc.tree().parent(player), Some(id(&e, "")));
}

#[test]
fn a_right_click_opens_the_row_menu_and_its_items_act() {
    let (mut e, _) = editor();
    let r = rect(&e, row(&e, "Player/Gun").button);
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
    idle(&mut e);
    idle(&mut e);
    let gun = id(&e, "Player/Gun");
    assert_eq!(app(&e).selected, Some(gun), "a right click selects");
    let o = outline(&e);
    assert!(o.menu.is_open());
    let item = |e: &Editor, text: &str| {
        let o = outline(e);
        o.menu
            .rows()
            .into_iter()
            .find(|&b| e.tree.get_as::<Button>(b).is_some_and(|x| x.text == text))
            .unwrap_or_else(|| panic!("no {text}"))
    };
    for text in [
        "Rename",
        "Duplicate",
        "Delete",
        "Copy",
        "Paste",
        "Move Up",
        "Move Down",
        "Move Into Node Above",
        "Move Out of Parent",
        "Hide",
        "Lock",
    ] {
        item(&e, text);
    }
    let up = item(&e, "Move Up");
    click(&mut e, up);
    assert_eq!(
        names(&e),
        ["Level", "Back", "Player", "Gun", "Look", "Coin"]
    );
    assert!(!outline(&e).menu.is_open(), "closed");
    // Escape closes it without quitting.
    step(
        &mut e,
        Input {
            mouse_pos: pos,
            mouse_right_pressed: true,
            mouse_right_down: true,
            ..Input::default()
        },
    );
    idle(&mut e);
    assert!(outline(&e).menu.is_open());
    assert!(key(&mut e, &[], Key::Escape), "still running");
    assert!(!outline(&e).menu.is_open());
    // Hide from the menu is the eye's edit.
    step(
        &mut e,
        Input {
            mouse_pos: pos,
            mouse_right_pressed: true,
            mouse_right_down: true,
            ..Input::default()
        },
    );
    idle(&mut e);
    let hide = item(&e, "Hide");
    let target = outline(&e).menu_for.unwrap();
    click(&mut e, hide);
    assert_eq!(
        app(&e)
            .doc
            .tree()
            .get(target)
            .unwrap()
            .get_property("visible"),
        Some(Variant::Bool(false))
    );
}

#[test]
fn the_tree_keys_move_select_and_fold_once_a_row_was_clicked() {
    let (mut e, _) = editor();
    let back = row(&e, "Back").button;
    click(&mut e, back);
    assert!(
        outline(&e).keys,
        "a click on the rows gives the tree the keys"
    );
    // Alt+Down moves the selection down, Alt+Up back.
    key(&mut e, &[Key::LeftAlt], Key::Down);
    assert_eq!(
        names(&e),
        ["Level", "Player", "Look", "Gun", "Back", "Coin"]
    );
    key(&mut e, &[Key::RightAlt], Key::Up);
    assert_eq!(
        names(&e),
        ["Level", "Back", "Player", "Look", "Gun", "Coin"]
    );
    // Down selects the next row, without nudging the node.
    let before = app(&e)
        .doc
        .property_text(id(&e, "Back"), "position")
        .unwrap();
    key(&mut e, &[], Key::Down);
    assert_eq!(app(&e).selected, Some(id(&e, "Player")));
    assert_eq!(
        app(&e)
            .doc
            .property_text(id(&e, "Back"), "position")
            .unwrap(),
        before
    );
    // Left folds, Right unfolds.
    key(&mut e, &[], Key::Left);
    idle(&mut e);
    assert_eq!(shown(&e), ["Level", "Back", "Player", "Coin"]);
    key(&mut e, &[], Key::Right);
    idle(&mut e);
    assert_eq!(shown(&e).len(), 6);
    // Tab moves Coin into the node above (Player), Shift+Tab out again.
    let coin = id(&e, "Coin");
    app_mut(&mut e).select(Some(coin));
    idle(&mut e);
    key(&mut e, &[], Key::Tab);
    assert_eq!(app(&e).doc.tree().parent(coin), Some(id(&e, "Player")));
    key(&mut e, &[Key::LeftShift], Key::Tab);
    assert_eq!(app(&e).doc.tree().parent(coin), Some(id(&e, "")));
    assert_eq!(app(&e).doc.undo_stack().len(), 4, "one step per move");
    // Enter puts the keyboard in the name field.
    key(&mut e, &[], Key::Enter);
    idle(&mut e);
    let field = panel::<ember_editor::app::Inspector>(&e.tree)
        .unwrap()
        .name_input;
    let ui = outline(&e).ui_root;
    assert_eq!(e.tree.get_as::<UiRoot>(ui).unwrap().focused(), Some(field));
    // A click in the scene view gives the arrows back to the nudge.
    e.tree.get_as_mut::<UiRoot>(ui).unwrap().request_focus(None);
    idle(&mut e);
    let camera = preview_camera(app(&e).viewport, &app(&e).layout);
    click_at(&mut e, camera.world_to_screen(Vec2::new(105.0, 105.0)));
    assert!(!outline(&e).keys);
    key(&mut e, &[], Key::Right);
    assert_ne!(
        app(&e)
            .doc
            .property_text(id(&e, "Back"), "position")
            .unwrap(),
        before
    );
}

#[test]
fn folding_hides_rows_in_place_and_slides_them() {
    let (mut e, _d) = editor();
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    let panels: Vec<NodeId> = outline.all_rows.iter().map(|r| r.panel).collect();
    let look = row(&e, "Player/Look").panel;
    let fold = row(&e, "Player").fold.unwrap();
    click(&mut e, fold);
    // Nothing rebuilt: the same rows, Look sliding shut.
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    assert_eq!(
        outline.all_rows.iter().map(|r| r.panel).collect::<Vec<_>>(),
        panels
    );
    assert_eq!(shown(&e), ["Level", "Back", "Player", "Coin"]);
    assert!(outline.sliding.iter().any(|s| s.panel == look && !s.open));
    let mid = rect(&e, look).h;
    assert!(mid < ember_editor::app::style::ROW_H, "{mid}");
    for _ in 0..20 {
        idle(&mut e);
    }
    assert!(!e.tree.get(look).unwrap().visible(), "hidden once shut");
    assert!(panel::<Outline>(&e.tree).unwrap().sliding.is_empty());
    let coin = row(&e, "Coin").panel;
    let player = row(&e, "Player").panel;
    assert_eq!(
        rect(&e, coin).y,
        rect(&e, player).y + ember_editor::app::style::ROW_H,
        "no gap left"
    );
    // Open again: it slides back to full height.
    click(&mut e, fold);
    assert!(e.tree.get(look).unwrap().visible());
    for _ in 0..20 {
        idle(&mut e);
    }
    assert_eq!(rect(&e, look).h, ember_editor::app::style::ROW_H);
    assert_eq!(
        shown(&e),
        ["Level", "Back", "Player", "Look", "Gun", "Coin"]
    );
}

// --- The pause toggle of nodes that draw nothing ---

const QUIET: &str = r#"(
    format: 1,
    uid: "uid://quiet",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Moon", class: "Shape2D", parent: "."),
        (name: "Glow", class: "Tween", parent: "Moon"),
        (name: "Clock", class: "Timer", parent: "."),
    ],
)"#;

fn quiet_editor() -> (Editor, PathBuf) {
    let dir = dir();
    std::fs::write(dir.join("level.escene"), QUIET).unwrap();
    (editor_in(&dir), dir)
}

#[test]
fn only_nodes_that_draw_nothing_get_a_pause_toggle_in_the_eye_column() {
    let (e, _) = quiet_editor();
    for path in ["Moon/Glow", "Clock"] {
        let r = row(&e, path);
        assert!(r.pause.is_some(), "{path}");
        assert!(r.eye.is_none(), "{path}");
    }
    for path in ["", "Moon"] {
        let r = row(&e, path);
        assert!(r.eye.is_some(), "{path}");
        assert!(r.pause.is_none(), "{path}");
    }
    // In the eye's column: the same x, the same width.
    let eye = rect(&e, row(&e, "Moon").eye.unwrap());
    let pause = rect(&e, row(&e, "Clock").pause.unwrap());
    assert_eq!((eye.x, eye.w), (pause.x, pause.w));
    // It says what it does, and why there is no eye.
    let b = e
        .tree
        .get_as::<Button>(row(&e, "Moon/Glow").pause.unwrap())
        .unwrap();
    assert!(
        b.base().tooltip.starts_with("Pause: stops this Tween"),
        "{}",
        b.base().tooltip
    );
    assert!(b.base().tooltip.contains("Draws nothing"));
}

#[test]
fn the_pause_toggle_stops_the_node_as_one_undo_step_and_saves() {
    use ember_scene::ProcessMode;
    let (mut e, dir) = quiet_editor();
    let glow = id(&e, "Moon/Glow");
    let mode = |e: &Editor| app(e).doc.tree().process_mode(glow);
    let pause = row(&e, "Moon/Glow").pause.unwrap();
    click(&mut e, pause);
    assert_eq!(mode(&e), ProcessMode::Disabled);
    assert_eq!(app(&e).doc.undo_stack().len(), 1);
    assert_eq!(app(&e).selected, None, "the toggle does not select");
    // The row dims like a hidden one; the tooltip says how to undo it.
    let b = e
        .tree
        .get_as::<Button>(row(&e, "Moon/Glow").button)
        .unwrap();
    assert!(b.text_color.is_some(), "a paused node's name dims");
    let pause = row(&e, "Moon/Glow").pause.unwrap();
    let p = e.tree.get_as::<Button>(pause).unwrap();
    assert!(
        p.base()
            .tooltip
            .starts_with("Paused: click to run it again")
    );
    // Saved in the scene.
    key(&mut e, &[Key::LeftControl], Key::S);
    let text = std::fs::read_to_string(dir.join("level.escene")).unwrap();
    assert!(text.contains("process_mode: \"disabled\""), "{text}");
    undo(&mut e);
    assert_eq!(mode(&e), ProcessMode::Inherit);
    let b = e
        .tree
        .get_as::<Button>(row(&e, "Moon/Glow").button)
        .unwrap();
    assert_eq!(b.text_color, None);
}

fn inspector(e: &Editor) -> Inspector {
    panel::<Inspector>(&e.tree).unwrap().clone()
}

fn select(e: &mut Editor, path: &str) {
    let node = id(e, path);
    app_mut(e).select(Some(node));
    idle(e);
    idle(e);
}

/// The open option list (the `UiRoot`'s).
fn option_list(e: &Editor) -> Option<PopupList> {
    e.tree
        .get_as::<UiRoot>(inspector(e).ui_root)?
        .option_list()
        .cloned()
}

#[test]
fn the_inspector_s_process_mode_list_sets_the_mode_in_one_undo_step_with_the_tree() {
    use ember_scene::ProcessMode;
    let (mut e, dir) = quiet_editor();
    let clock = id(&e, "Clock");
    let mode = |e: &Editor| app(e).doc.tree().process_mode(clock);
    select(&mut e, "Clock");
    let field = inspector(&e)
        .button("process_mode")
        .expect("a process mode row");
    let o = e.tree.get_as::<OptionButton>(field).unwrap();
    assert_eq!(
        o.options(),
        [
            "As its parent",
            "Pauses with the game",
            "Always runs",
            "Off"
        ]
    );
    assert_eq!(o.selected_text(), Some("As its parent"));
    assert!(
        o.tips().iter().all(|t| !t.is_empty()),
        "a tooltip per choice"
    );
    // Off: the node pauses, in one undo step; the tree's toggle shows it.
    click(&mut e, field);
    let l = option_list(&e).expect("its list opens");
    assert_eq!(l.texts()[3], "Off");
    let off = l.row(3).unwrap();
    let tip = &e.tree.get_as::<Button>(off).unwrap().base().tooltip;
    assert!(tip.starts_with("Never runs"), "{tip}");
    click(&mut e, off);
    assert_eq!(mode(&e), ProcessMode::Disabled);
    assert_eq!(app(&e).doc.undo_stack().len(), 1);
    let pause = row(&e, "Clock").pause.unwrap();
    let p = e.tree.get_as::<Button>(pause).unwrap();
    assert!(
        p.base()
            .tooltip
            .starts_with("Paused: click to run it again")
    );
    // Saved in the scene.
    key(&mut e, &[Key::LeftControl], Key::S);
    let text = std::fs::read_to_string(dir.join("level.escene")).unwrap();
    assert!(text.contains("process_mode: \"disabled\""), "{text}");
    // The tree's toggle runs it again: the list follows.
    click(&mut e, pause);
    assert_eq!(mode(&e), ProcessMode::Inherit);
    let field = inspector(&e).button("process_mode").unwrap();
    let o = e.tree.get_as::<OptionButton>(field).unwrap();
    assert_eq!(o.selected_text(), Some("As its parent"));
    // Always runs, then undo puts Inherit back.
    click(&mut e, field);
    let always = option_list(&e).unwrap().row(2).unwrap();
    click(&mut e, always);
    assert_eq!(mode(&e), ProcessMode::Always);
    undo(&mut e);
    assert_eq!(mode(&e), ProcessMode::Inherit);
    let field = inspector(&e).button("process_mode").unwrap();
    assert_eq!(
        e.tree.get_as::<OptionButton>(field).unwrap().selected(),
        Some(0)
    );
}

#[test]
fn the_process_mode_reset_button_puts_back_as_its_parent() {
    use ember_scene::ProcessMode;
    let (mut e, _) = quiet_editor();
    let clock = id(&e, "Clock");
    select(&mut e, "Clock");
    let reset = inspector(&e)
        .mode_row
        .unwrap()
        .reset
        .expect("a reset button");
    assert!(
        !e.tree.get(reset).unwrap().visible(),
        "nothing to put back yet"
    );
    let field = inspector(&e).button("process_mode").unwrap();
    click(&mut e, field);
    let pausable = option_list(&e).unwrap().row(1).unwrap();
    click(&mut e, pausable);
    assert_eq!(
        app(&e).doc.tree().process_mode(clock),
        ProcessMode::Pausable
    );
    let row = inspector(&e).mode_row.unwrap();
    assert_eq!(row.value, Variant::String("pausable".into()));
    let tip = &e
        .tree
        .get_as::<Button>(row.reset.unwrap())
        .unwrap()
        .base()
        .tooltip;
    assert_eq!(tip, "Back to default: As its parent");
    // The reset shows while the pointer is on the row; a click resets.
    let r = rect(&e, row.reset.unwrap());
    assert!(
        r.x + r.w <= 1100.0,
        "a long choice stays in its column: {r:?}"
    );
    let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    step(&mut e, mouse(at, false, false, false));
    step(&mut e, mouse(at, false, false, false));
    click_at(&mut e, at);
    assert_eq!(app(&e).doc.tree().process_mode(clock), ProcessMode::Inherit);
}

/// Open Editor Settings with Cmd+, (a dialog that needs no project).
fn open_editor_settings(e: &mut Editor) {
    key(e, &[Key::LeftSuper], Key::Comma);
    assert!(app(e).prefs.open, "Cmd+, opens Editor Settings");
}

#[test]
fn a_dialog_keeps_the_pointer_from_the_scene_tree_under_it() {
    let (mut e, _dir) = editor();
    let coin = id(&e, "Coin");
    let r = row(&e, "Coin");
    let at = rect(&e, r.panel);
    let pos = Vec2::new(at.x + 20.0, at.y + at.h / 2.0);
    open_editor_settings(&mut e);
    for _ in 0..3 {
        step(&mut e, mouse(pos, false, false, false));
    }
    assert_eq!(
        outline(&e).hovered,
        None,
        "a row under the dialog does not light"
    );
    click_at(&mut e, pos);
    assert_ne!(
        app(&e).selected,
        Some(coin),
        "a click on the dialog does not pick the row under it"
    );
    // With the dialog closed the row takes the pointer again.
    key(&mut e, &[], Key::Escape);
    for _ in 0..3 {
        step(&mut e, mouse(pos, false, false, false));
    }
    assert_eq!(outline(&e).hovered, Some(coin));
}
