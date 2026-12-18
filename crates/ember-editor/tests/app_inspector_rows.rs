//! The inspector's rows (v0.4 D7.5), headless: readable names, a
//! checkbox, an enum list, a colour's hex field and picker, degrees for
//! `rotation`, a label scrub and a reset to the class default (one undo
//! step each), and folds kept per class.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{Color, MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, Inspector, PropRow, build_app_tree, panel};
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
    uid: "uid://rows",
    nodes: [
        (name: "Level", class: "Node2D"),
        (
            name: "Back",
            class: "Shape2D",
            parent: ".",
            properties: {"position": Vec2(100.0, 100.0), "radius": Float(30.0)},
        ),
        (name: "Look", class: "Shape2D", parent: "."),
    ],
)"#;

fn editor() -> Editor {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "ember-editor-rows-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("level.escene"), SCENE).unwrap();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut e = SceneLoop::new(
        build_app_tree(EditorApp::new(doc)),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1200.0, 1100.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    e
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
    e.tree.get_as::<EditorApp>(root).unwrap()
}

fn select(e: &mut Editor, path: &str) {
    let root = e.tree.root().unwrap();
    let app = e.tree.get_as_mut::<EditorApp>(root).unwrap();
    let id = app.doc.find(path).unwrap();
    app.select(Some(id));
    idle(e);
    idle(e);
}

fn inspector(e: &Editor) -> Inspector {
    panel::<Inspector>(&e.tree).unwrap().clone()
}

/// The open option list (the `UiRoot`'s), if one is.
fn list(e: &Editor) -> Option<PopupList> {
    let ui_root = inspector(e).ui_root;
    e.tree
        .get_as::<UiRoot>(ui_root)
        .unwrap()
        .option_list()
        .cloned()
}

fn is_open(e: &Editor) -> bool {
    list(e).is_some()
}

fn highlight(e: &Editor) -> Option<usize> {
    list(e).and_then(|l| l.highlight())
}

fn row(e: &Editor, key: &str) -> PropRow {
    inspector(e)
        .rows
        .iter()
        .find(|r| r.key == key)
        .cloned()
        .unwrap_or_else(|| panic!("no row {key}"))
}

fn prop(e: &Editor, path: &str, key: &str) -> Variant {
    let id = app(e).doc.find(path).unwrap();
    app(e)
        .doc
        .properties(id)
        .unwrap()
        .into_iter()
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
}

fn undo_len(e: &Editor) -> usize {
    app(e).doc.undo_stack().len()
}

fn rect(e: &Editor, id: NodeId) -> Rect {
    let n = e.tree.get(id).unwrap().as_any();
    n.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| n.downcast_ref::<OptionButton>().map(|o| o.rect()))
        .or_else(|| n.downcast_ref::<Label>().map(|p| p.rect()))
        .or_else(|| n.downcast_ref::<TextInput>().map(|p| p.rect()))
        .or_else(|| n.downcast_ref::<ProgressBar>().map(|p| p.rect()))
        .or_else(|| n.downcast_ref::<HBox>().map(|p| p.rect()))
        .or_else(|| n.downcast_ref::<Panel>().map(|p| p.rect()))
        .unwrap()
}

fn centre(e: &Editor, id: NodeId) -> Vec2 {
    let r = rect(e, id);
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool, held: &[Key]) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        keys_down: held.to_vec(),
        ..Input::default()
    }
}

fn click(e: &mut Editor, id: NodeId) {
    let at = centre(e, id);
    step(e, mouse(at, true, true, false, &[]));
    step(e, mouse(at, false, false, true, &[]));
    idle(e);
}

/// Drag from `from` by `dx`, in a few moves, with `held` keys down.
fn drag(e: &mut Editor, from: Vec2, dx: f32, held: &[Key]) {
    step(e, mouse(from, true, true, false, held));
    for i in 1..=4 {
        let at = from + Vec2::new(dx * i as f32 / 4.0, 0.0);
        step(e, mouse(at, false, true, false, held));
    }
    step(
        e,
        mouse(from + Vec2::new(dx, 0.0), false, false, true, held),
    );
    idle(e);
}

fn type_enter(e: &mut Editor, field: NodeId, text: &str) {
    click(e, field);
    e.tree
        .get_as_mut::<TextInput>(field)
        .unwrap()
        .set_text(text);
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
}

fn field_text(e: &Editor, id: NodeId) -> String {
    e.tree.get_as::<TextInput>(id).unwrap().text().to_string()
}

#[test]
fn rows_read_as_words_with_a_checkbox_a_list_and_a_hex_colour() {
    let mut e = editor();
    select(&mut e, "Back");
    let shadow_label = e
        .tree
        .get_as::<Label>(row(&e, "casts_shadow").label)
        .unwrap();
    assert_eq!(shadow_label.text, "Casts shadow");
    assert!(shadow_label.base().tooltip.starts_with("casts_shadow: "));
    // A bool is a checkbox with no words: a tick when on.
    let filled = inspector(&e).button("filled").unwrap();
    let b = e.tree.get_as::<Button>(filled).unwrap();
    assert!(b.checked && b.text.is_empty(), "a drawn check");
    let shadow = inspector(&e).button("casts_shadow").unwrap();
    assert!(!e.tree.get_as::<Button>(shadow).unwrap().checked);
    // An enum shows its name with a list arrow.
    let shape = inspector(&e).button("shape").unwrap();
    let o = e.tree.get_as::<OptionButton>(shape).unwrap();
    assert_eq!(o.button().text, "Rect");
    assert_eq!(o.options(), ["Rect", "Circle", "Polygon"]);
    assert!(o.button().chevron, "drawn as a dropdown field");
    // A colour is a swatch and one hex field.
    assert_eq!(inspector(&e).fields("color").len(), 1);
    assert_eq!(field_text(&e, inspector(&e).fields("color")[0]), "#FFFFFF");
    assert!(inspector(&e).swatch("color").is_some());
    // A vector has X and Y letters; numbers drop trailing zeros.
    assert_eq!(row(&e, "position").axes.len(), 2);
    assert_eq!(field_text(&e, inspector(&e).fields("radius")[0]), "30");
    // A click on the checkbox flips the bool, one undo step.
    let before = undo_len(&e);
    click(&mut e, filled);
    assert_eq!(prop(&e, "Back", "filled"), Variant::Bool(false));
    assert_eq!(undo_len(&e), before + 1);
    let filled = inspector(&e).button("filled").unwrap();
    assert!(!e.tree.get_as::<Button>(filled).unwrap().checked);
}

#[test]
fn a_list_opens_under_its_button_and_a_pick_is_one_undo_step() {
    let mut e = editor();
    select(&mut e, "Back");
    let shape = inspector(&e).button("shape").unwrap();
    click(&mut e, shape);
    let l = list(&e).expect("open");
    assert_eq!(l.texts(), ["Rect", "Circle", "Polygon"]);
    let circle = l.row(1).unwrap();
    let before = undo_len(&e);
    click(&mut e, circle);
    assert_eq!(prop(&e, "Back", "shape"), Variant::String("Circle".into()));
    assert_eq!(undo_len(&e), before + 1);
    assert!(!is_open(&e), "a pick closes it");
    // Escape closes an open list, and does not quit.
    let shape = inspector(&e).button("shape").unwrap();
    click(&mut e, shape);
    assert!(is_open(&e));
    let running = step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Escape],
            keys_down: vec![Key::Escape],
            ..Input::default()
        },
    );
    assert!(running && idle(&mut e));
    assert!(!is_open(&e));
}

fn press(e: &mut Editor, key: Key) {
    step(
        e,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Input::default()
        },
    );
}

#[test]
fn an_open_list_is_laid_out_on_its_first_frame_with_the_current_name_checked() {
    let mut e = editor();
    select(&mut e, "Back");
    let shape = inspector(&e).button("shape").unwrap();
    // Press and release only: the frame the list opens is drawn as is.
    let at = centre(&e, shape);
    step(&mut e, mouse(at, true, true, false, &[]));
    step(&mut e, mouse(at, false, false, true, &[]));
    let l = list(&e).expect("open");
    let field = rect(&e, shape);
    let mut top = field.y + field.h;
    for (i, b) in l.rows().iter().enumerate() {
        let r = rect(&e, *b);
        assert!(r.w >= field.w - 8.0 && r.h > 0.0, "row {i} laid out: {r:?}");
        assert!(r.y > top - 1.0, "rows go down under the field");
        top = r.y + r.h;
        let item = e.tree.get_as::<Button>(*b).unwrap();
        assert_eq!(item.checked, i == 0, "Rect is the current one");
        assert_eq!(item.selected, i == 0, "and lit");
    }
    // The field shows it is open, and takes the keys.
    let o = e.tree.get_as::<OptionButton>(shape).unwrap();
    assert!(o.is_open() && o.captures_keys());
}

#[test]
fn the_arrows_and_enter_pick_from_an_open_list() {
    let mut e = editor();
    select(&mut e, "Back");
    let shape = inspector(&e).button("shape").unwrap();
    click(&mut e, shape);
    press(&mut e, Key::Down);
    press(&mut e, Key::Down);
    assert_eq!(highlight(&e), Some(2));
    press(&mut e, Key::Down);
    assert_eq!(highlight(&e), Some(2), "stays at the end");
    press(&mut e, Key::Up);
    let lit = list(&e).unwrap().row(1).unwrap();
    assert!(e.tree.get_as::<Button>(lit).unwrap().selected);
    let before = undo_len(&e);
    press(&mut e, Key::Enter);
    idle(&mut e);
    assert_eq!(prop(&e, "Back", "shape"), Variant::String("Circle".into()));
    assert_eq!(undo_len(&e), before + 1);
    assert!(!is_open(&e));
    let shape = inspector(&e).button("shape").unwrap();
    let o = e.tree.get_as::<OptionButton>(shape).unwrap();
    assert!(!o.is_open() && !o.captures_keys(), "closed again");
    // A letter jumps to the name starting with it; Escape closes and
    // changes nothing.
    click(&mut e, shape);
    step(
        &mut e,
        Input {
            chars_typed: vec!['p'],
            keys_pressed: vec![Key::P],
            keys_down: vec![Key::P],
            ..Input::default()
        },
    );
    assert_eq!(highlight(&e), Some(2));
    press(&mut e, Key::Escape);
    idle(&mut e);
    assert!(!is_open(&e));
    assert_eq!(prop(&e, "Back", "shape"), Variant::String("Circle".into()));
}

#[test]
fn the_pointer_lights_the_row_it_moves_over() {
    let mut e = editor();
    select(&mut e, "Back");
    let shape = inspector(&e).button("shape").unwrap();
    click(&mut e, shape);
    let third = list(&e).unwrap().row(2).unwrap();
    let at = centre(&e, third);
    step(&mut e, mouse(at, false, false, false, &[]));
    step(
        &mut e,
        mouse(at + Vec2::new(1.0, 0.0), false, false, false, &[]),
    );
    assert_eq!(highlight(&e), Some(2));
}

#[test]
fn a_hex_colour_sets_the_colour_and_a_picker_bar_drag_is_one_undo_step() {
    let mut e = editor();
    select(&mut e, "Back");
    let before = undo_len(&e);
    let f = inspector(&e).fields("color")[0];
    type_enter(&mut e, f, "#FF0000");
    assert_eq!(
        prop(&e, "Back", "color"),
        Variant::Color(Color::new(1.0, 0.0, 0.0, 1.0))
    );
    assert_eq!(undo_len(&e), before + 1);
    // The swatch opens the picker; dragging its green bar is one step.
    let swatch = inspector(&e).swatch("color").unwrap();
    click(&mut e, swatch);
    let picker = inspector(&e).ui.color;
    assert!(picker.is_open());
    assert_eq!(field_text(&e, picker.hex), "#FF0000");
    // Opened from the inspector at the window's right edge (1200 wide
    // here), the picker stays whole on screen: its field, bars, values.
    for part in [picker.panel, picker.hex, picker.bars[0], picker.values[0]] {
        let r = rect(&e, part);
        assert!(r.x + r.w <= 1200.5, "{r:?} runs off the window");
    }
    let bar = rect(&e, picker.bars[1]);
    let from = Vec2::new(bar.x + 1.0, bar.y + bar.h / 2.0);
    drag(&mut e, from, bar.w - 2.0, &[]);
    let Variant::Color(c) = prop(&e, "Back", "color") else {
        panic!()
    };
    assert!(c.g > 0.95 && c.r > 0.95, "{c:?}");
    assert_eq!(undo_len(&e), before + 2, "the whole drag is one step");
}

#[test]
fn rotation_shows_degrees_and_takes_them() {
    let mut e = editor();
    select(&mut e, "Back");
    let f = inspector(&e).fields("rotation")[0];
    type_enter(&mut e, f, "90");
    let Variant::Float(r) = prop(&e, "Back", "rotation") else {
        panic!()
    };
    assert!((r - std::f64::consts::FRAC_PI_2).abs() < 1e-6, "{r}");
    assert_eq!(field_text(&e, inspector(&e).fields("rotation")[0]), "90");
}

#[test]
fn dragging_a_label_scrubs_the_number_as_one_undo_step() {
    let mut e = editor();
    select(&mut e, "Back");
    let before = undo_len(&e);
    let label = row(&e, "radius").label;
    let at = centre(&e, label);
    drag(&mut e, at, 40.0, &[]);
    assert_eq!(prop(&e, "Back", "radius"), Variant::Float(34.0));
    assert_eq!(undo_len(&e), before + 1);
    // Shift is ten times finer.
    let label = row(&e, "radius").label;
    let at = centre(&e, label);
    drag(&mut e, at, 40.0, &[Key::LeftShift]);
    let Variant::Float(r) = prop(&e, "Back", "radius") else {
        panic!()
    };
    assert!((r - 34.4).abs() < 1e-4, "{r}");
    // A vector's Y letter scrubs y only.
    let y = row(&e, "position").axes[1];
    let at = centre(&e, y);
    drag(&mut e, at, -20.0, &[]);
    assert_eq!(
        prop(&e, "Back", "position"),
        Variant::Vec2(Vec2::new(100.0, 98.0))
    );
    assert_eq!(undo_len(&e), before + 3);
    // Undo takes the whole last scrub back.
    let root = e.tree.root().unwrap();
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .doc
        .undo()
        .unwrap();
    assert_eq!(
        prop(&e, "Back", "position"),
        Variant::Vec2(Vec2::new(100.0, 100.0))
    );
}

fn visible(e: &Editor, id: NodeId) -> bool {
    e.tree.get(id).unwrap().visible()
}

#[test]
fn the_reset_button_shows_on_changed_rows_only_and_puts_the_default_back() {
    let mut e = editor();
    select(&mut e, "Back");
    let r = row(&e, "radius");
    let reset = r.reset.unwrap();
    assert!(r.differs(), "30 is not Shape2D's 16");
    assert!(!row(&e, "sides").differs());
    // Shown on the changed row, away from the pointer too, with what it
    // puts back; not on a row at its default.
    assert!(visible(&e, reset), "shown where the value changed");
    let b = e.tree.get_as::<Button>(reset).unwrap();
    assert_eq!(b.base().tooltip, "Back to default: 16");
    assert!(b.icon.is_some() || !b.text.is_empty(), "it has a mark");
    let sides = row(&e, "sides").reset.unwrap();
    assert!(!visible(&e, sides), "none at the default");
    // Its column stays: both rows' fields end at the same x.
    let edge = |e: &Editor, key: &str| {
        let f = rect(e, inspector(e).fields(key)[0]);
        f.x + f.w
    };
    let field_edge = edge(&e, "radius");
    assert_eq!(field_edge, edge(&e, "sides"));
    // Brighter while the pointer is on the row.
    let tint = |e: &Editor| {
        let b = e.tree.get_as::<Button>(reset).unwrap();
        b.icon.and_then(|i| i.tint).or(b.text_color).unwrap()
    };
    let resting = tint(&e);
    let at = centre(&e, r.row);
    step(&mut e, mouse(at, false, false, false, &[]));
    step(&mut e, mouse(at, false, false, false, &[]));
    assert!(
        inspector(&e)
            .ui
            .hovered
            .as_ref()
            .is_some_and(|(_, k)| k == "radius")
    );
    assert_ne!(tint(&e), resting, "lit on hover");
    // A click puts the default back as one undo step; the button goes,
    // nothing moves.
    let before = undo_len(&e);
    click(&mut e, reset);
    assert_eq!(prop(&e, "Back", "radius"), Variant::Float(16.0));
    assert_eq!(undo_len(&e), before + 1);
    assert!(!row(&e, "radius").differs());
    idle(&mut e);
    assert!(!visible(&e, reset), "gone once at the default");
    assert_eq!(edge(&e, "radius"), field_edge, "the field did not move");
    // Undo brings the value and the button back.
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap().undo();
    idle(&mut e);
    idle(&mut e);
    assert_eq!(prop(&e, "Back", "radius"), Variant::Float(30.0));
    assert!(visible(&e, row(&e, "radius").reset.unwrap()));
}

#[test]
fn a_folded_section_is_kept_for_its_class() {
    let mut e = editor();
    select(&mut e, "Back");
    let i = inspector(&e);
    let titles: Vec<String> = i
        .captions
        .iter()
        .map(|&c| e.tree.get_as::<Button>(c).unwrap().text.clone())
        .collect();
    assert!(titles[0].contains("TRANSFORM"), "{titles:?}");
    assert!(titles[1].contains("SHAPE 2D"), "{titles:?}");
    assert!(titles[2].contains("NODE"), "the process mode: {titles:?}");
    click(&mut e, i.captions[1]);
    assert!(inspector(&e).fields("radius").is_empty(), "folded");
    assert!(!inspector(&e).fields("position").is_empty());
    // Another node of the class shows it folded too; the root's class
    // has its own.
    select(&mut e, "");
    assert_eq!(
        inspector(&e).captions.len(),
        2,
        "Node2D: Transform and Node only"
    );
    assert!(!inspector(&e).fields("position").is_empty());
    select(&mut e, "Look");
    assert!(inspector(&e).fields("radius").is_empty());
    let header = inspector(&e).captions[1];
    click(&mut e, header);
    assert!(!inspector(&e).fields("radius").is_empty(), "unfolded");
}

#[test]
fn folding_a_section_hides_its_rows_in_place_and_slides_them() {
    let mut e = editor();
    select(&mut e, "Back");
    let i = inspector(&e);
    let ids: Vec<NodeId> = i.rows.iter().map(|r| r.row).collect();
    let shape = i.sections[1].clone();
    assert_eq!(shape.header, i.captions[1]);
    let position = row(&e, "position").row;
    let before = rect(&e, position);
    let full = rect(&e, shape.body).h;
    assert!(full > 0.0);
    click(&mut e, shape.header);
    // Nothing rebuilt or moved above it: the same rows, Transform's
    // where they were, the body sliding shut.
    let i = inspector(&e);
    assert_eq!(i.rows.iter().map(|r| r.row).collect::<Vec<_>>(), ids);
    assert_eq!(rect(&e, position), before);
    assert!(i.sliding.iter().any(|s| s.body == shape.body && !s.open));
    let mid = rect(&e, shape.body).h;
    assert!(mid > 0.0 && mid < full, "part way: {mid} of {full}");
    assert!(i.fields("radius").is_empty(), "folded rows are left out");
    for _ in 0..20 {
        idle(&mut e);
    }
    assert!(!visible(&e, shape.body), "hidden once shut");
    assert!(inspector(&e).sliding.is_empty());
    assert_eq!(rect(&e, position), before);
    // Open again: it slides back to its full height, the rows where
    // they were.
    let radius = inspector(&e)
        .rows
        .iter()
        .find(|r| r.key == "radius")
        .unwrap()
        .row;
    click(&mut e, shape.header);
    assert!(visible(&e, shape.body));
    // Laid out on the frame it opens: no row at a stale or empty place.
    for r in &inspector(&e).rows {
        let at = rect(&e, r.row);
        assert!(at.w > 0.0 && at.h > 0.0, "{} laid out: {at:?}", r.key);
    }
    for _ in 0..20 {
        idle(&mut e);
    }
    assert_eq!(rect(&e, shape.body).h, full);
    assert!(rect(&e, radius).y > before.y);
    assert!(!inspector(&e).fields("radius").is_empty());
    assert_eq!(
        inspector(&e).rows.iter().map(|r| r.row).collect::<Vec<_>>(),
        ids,
        "still nothing rebuilt"
    );
}

#[test]
fn single_and_paired_values_share_one_grid() {
    let mut e = editor();
    select(&mut e, "Back");
    let i = inspector(&e);
    let field = |key: &str, n: usize| rect(&e, i.fields(key)[n]);
    let (x, y) = (field("position", 0), field("position", 1));
    for single in ["rotation", "z", "radius"] {
        let f = field(single, 0);
        assert_eq!(f.x, x.x, "{single} starts with X");
        assert_eq!(f.x + f.w, y.x + y.w, "{single} ends with Y");
    }
    assert_eq!(x.w, y.w, "the pair splits the column");
    // Labels in one column; the checkbox at the fields' edge.
    let label_x = rect(&e, row(&e, "position").label).x;
    for key in ["rotation", "z", "visible", "radius"] {
        assert_eq!(rect(&e, row(&e, key).label).x, label_x, "{key}");
    }
    let check = rect(&e, i.button("visible").unwrap());
    assert_eq!(check.x, x.x);
    let r = rect(&e, row(&e, "visible").row);
    assert_eq!(
        check.y + check.h / 2.0,
        r.y + r.h / 2.0,
        "centred in its row"
    );
    // The axis tags are inside the fields, coloured; the degrees too.
    let tag = |n: usize| {
        let f = e.tree.get_as::<TextInput>(i.fields("position")[n]).unwrap();
        (f.prefix.clone(), f.prefix_color)
    };
    let p = ember_editor::app::style::palette();
    assert_eq!(tag(0), ("X".to_string(), Some(p.axis_x)));
    assert_eq!(tag(1), ("Y".to_string(), Some(p.axis_y)));
    let rot = e.tree.get_as::<TextInput>(i.fields("rotation")[0]).unwrap();
    assert_eq!(rot.suffix, "°");
    // A tag's handle covers the tag, inside its field.
    let handle = rect(&e, row(&e, "position").axes[0]);
    assert_eq!((handle.x, handle.y, handle.h), (x.x, x.y, x.h));
    assert_eq!(handle.w, ember_ui::widgets::PREFIX_W);
}

#[test]
fn the_script_chip_names_the_script_or_attaches_one() {
    let mut e = editor();
    select(&mut e, "Back");
    let chip = inspector(&e).script_chip;
    let b = e.tree.get_as::<Button>(chip).unwrap();
    assert_eq!(b.text, "No script");
    assert_eq!(b.base().tooltip, "Attach a script…");
    click(&mut e, chip);
    assert!(inspector(&e).picking.is_some(), "the script picker opened");
}
