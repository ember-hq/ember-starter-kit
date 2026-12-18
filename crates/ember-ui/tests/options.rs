//! `OptionButton` and its list, run by the `UiRoot` (v0.4 D7): a click
//! opens the choices under it (above it near the bottom), the keys move
//! and pick, a long list scrolls, a pick of another choice emits
//! `OptionPicked` once.

mod common;
use common::*;
use ember_input::{Input, Key};
use ember_scene::NodeId;
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::{Arc, Mutex};

/// The picks an option button emitted: who, which, its name.
type Picks = Arc<Mutex<Vec<(NodeId, usize, String)>>>;

/// A root with an option button at `(x, y)` holding `options`, the
/// second one shown, and the picks it emits.
fn options(options: &[&str], x: f32, y: f32) -> (Ui, NodeId, Picks) {
    let mut ui = Ui::new();
    let field = ui.add(
        OptionButton::new(options.iter().copied(), Some(1))
            .with_tips(["The first"])
            .with_offset(Vec2::new(x, y))
            .with_min_size(Vec2::new(140.0, 28.0)),
    );
    let picks = Arc::new(Mutex::new(Vec::new()));
    let p = Arc::clone(&picks);
    let root = ui.root;
    ui.tree.connect::<OptionPicked>(root, move |_ctx, ev| {
        p.lock()
            .unwrap()
            .push((ev.control, ev.index, ev.text.clone()));
    });
    ui.frame(Input::default());
    (ui, field, picks)
}

fn list(ui: &Ui) -> Option<PopupList> {
    ui.get::<UiRoot>(ui.root).option_list().cloned()
}

fn centre(ui: &Ui, id: NodeId) -> Vec2 {
    let r = ember_ui::Control::rect(ui.get::<Button>(id));
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(ui: &mut Ui, at: Vec2) {
    ui.mouse(at, true, false);
    ui.mouse(at, false, true);
}

fn open(ui: &mut Ui, field: NodeId) {
    let r = ui.get::<OptionButton>(field).rect();
    click(ui, Vec2::new(r.x + 10.0, r.y + 10.0));
}

#[test]
fn a_click_opens_the_choices_under_it_laid_out_with_the_current_one_checked() {
    let (mut ui, field, _) = options(&["Easy", "Medium", "Hard"], 100.0, 40.0);
    open(&mut ui, field);
    let l = list(&ui).expect("open");
    assert_eq!(l.texts(), ["Easy", "Medium", "Hard"]);
    assert_eq!(l.highlight(), Some(1));
    assert_eq!(ui.get::<UiRoot>(ui.root).option_list_owner(), Some(field));
    let f = ui.get::<OptionButton>(field).rect();
    let mut top = f.y + f.h;
    for (i, id) in l.rows().into_iter().enumerate() {
        let b = ui.get::<Button>(id);
        let r = b.rect();
        assert!(r.w >= f.w - 8.0 && r.h > 0.0, "row {i} laid out: {r:?}");
        assert!(r.y > top - 1.0, "rows go down under the field");
        top = r.y + r.h;
        assert_eq!(b.checked, i == 1);
        assert_eq!(b.selected, i == 1, "the current one is lit");
    }
    assert_eq!(
        ui.get::<Button>(l.row(0).unwrap()).base().tooltip,
        "The first"
    );
    let o = ui.get::<OptionButton>(field);
    assert!(
        o.is_open() && o.captures_keys(),
        "it shows open and keeps the keys"
    );
    assert_eq!(ui.focused(), Some(field));
    // A second click closes it.
    open(&mut ui, field);
    assert!(list(&ui).is_none());
    assert!(!ui.get::<OptionButton>(field).is_open());
}

#[test]
fn near_the_bottom_the_list_opens_above() {
    let (mut ui, field, _) = options(&["a", "b", "c", "d"], 100.0, 440.0);
    open(&mut ui, field);
    let l = list(&ui).unwrap();
    let panel = ui.get::<Panel>(l.panel).rect();
    let f = ui.get::<OptionButton>(field).rect();
    assert!(panel.y + panel.h <= f.y, "{panel:?} above {f:?}");
}

#[test]
fn the_keys_move_the_light_and_pick_and_a_pick_emits_once() {
    let (mut ui, field, picks) = options(&["Easy", "Medium", "Hard"], 100.0, 40.0);
    open(&mut ui, field);
    ui.keys(&[Key::Down]);
    assert_eq!(list(&ui).unwrap().highlight(), Some(2));
    ui.keys(&[Key::Down]);
    assert_eq!(list(&ui).unwrap().highlight(), Some(2), "stays at the end");
    ui.keys(&[Key::Home]);
    assert_eq!(list(&ui).unwrap().highlight(), Some(0));
    ui.keys(&[Key::Enter]);
    assert!(list(&ui).is_none(), "a pick closes it");
    assert_eq!(*picks.lock().unwrap(), vec![(field, 0, "Easy".to_string())]);
    let o = ui.get::<OptionButton>(field);
    assert_eq!(o.selected(), Some(0));
    assert_eq!(o.button().text, "Easy");
    assert!(!o.captures_keys(), "closed again");
    // A letter jumps; Escape closes and changes nothing.
    open(&mut ui, field);
    ui.frame(Input {
        chars_typed: vec!['h'],
        keys_pressed: vec![Key::H],
        ..Input::default()
    });
    assert_eq!(list(&ui).unwrap().highlight(), Some(2));
    ui.keys(&[Key::Escape]);
    assert!(list(&ui).is_none());
    assert_eq!(ui.get::<OptionButton>(field).selected(), Some(0));
    // Picking the one shown changes nothing and says nothing.
    open(&mut ui, field);
    ui.keys(&[Key::Space]);
    assert!(list(&ui).is_none());
    assert_eq!(picks.lock().unwrap().len(), 1);
    // Enter on the closed field opens it again.
    ui.keys(&[Key::Enter]);
    assert!(list(&ui).is_some());
}

#[test]
fn a_click_on_a_choice_picks_it_and_is_not_a_button_click() {
    let (mut ui, field, picks) = options(&["Easy", "Medium", "Hard"], 100.0, 40.0);
    open(&mut ui, field);
    let hard = list(&ui).unwrap().row(2).unwrap();
    let at = centre(&ui, hard);
    ui.mouse(at, false, false);
    assert_eq!(list(&ui).unwrap().highlight(), Some(2));
    click(&mut ui, at);
    assert!(list(&ui).is_none());
    assert_eq!(*picks.lock().unwrap(), vec![(field, 2, "Hard".to_string())]);
    assert!(
        ui.clicks().is_empty(),
        "no ButtonClicked: {:?}",
        ui.clicks()
    );
    // A press outside closes it.
    open(&mut ui, field);
    click(&mut ui, Vec2::new(600.0, 400.0));
    assert!(list(&ui).is_none());
    assert_eq!(picks.lock().unwrap().len(), 1);
}

#[test]
fn a_long_list_scrolls_and_follows_the_light() {
    let names: Vec<String> = (0..15).map(|i| format!("Choice {i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut ui, field, _) = options(&refs, 100.0, 20.0);
    open(&mut ui, field);
    let l = list(&ui).unwrap();
    let panel = ui.get::<Panel>(l.panel).rect();
    let row = ui.get::<Button>(l.row(0).unwrap()).rect().h;
    let pad = ember_ui::widgets::POPUP_PAD;
    assert!(
        (panel.h - (10.0 * row + 2.0 * pad)).abs() < 0.5,
        "ten rows shown"
    );
    ui.keys(&[Key::End]);
    let scroll = ui.get::<ScrollContainer>(l.scroll).scroll();
    assert!(scroll > 0.0, "scrolled to the last choice");
    ui.frame(Input::default());
    let last = ui.get::<Button>(l.row(14).unwrap()).rect();
    assert!(
        last.y + last.h <= panel.y + panel.h + 0.5,
        "{last:?} in {panel:?}"
    );
}

#[test]
fn a_hidden_or_disabled_field_does_not_keep_a_list() {
    let (mut ui, field, _) = options(&["a", "b"], 100.0, 40.0);
    open(&mut ui, field);
    assert!(list(&ui).is_some());
    ui.get_mut::<OptionButton>(field).base_mut().visible = false;
    ui.frame(Input::default());
    assert!(list(&ui).is_none(), "its field hid");
    ui.get_mut::<OptionButton>(field).base_mut().visible = true;
    ui.get_mut::<OptionButton>(field).set_disabled(true);
    ui.frame(Input::default());
    open(&mut ui, field);
    assert!(list(&ui).is_none());
}

#[test]
fn a_menu_list_driven_by_its_owner_skips_separators_and_disabled_items() {
    let mut ui = Ui::new();
    let opener = ui.add(
        Button::new("More")
            .dropdown()
            .with_offset(Vec2::new(20.0, 20.0)),
    );
    ui.frame(Input::default());
    let mut menu = PopupList::build(&mut ui.tree, ui.root);
    let items = [
        PopupItem::new("Open").with_hint("Enter"),
        PopupItem::separator(),
        PopupItem::new("Rename").disabled(),
        PopupItem::new("Delete"),
    ];
    let at = ember_ui::Control::rect(ui.get::<Button>(opener));
    let theme = Theme::dark();
    let render = ember_servers::MockRenderer::new();
    let m = Measure::new(&render, &theme);
    let how = PopupOpen::menu(PopupPlace::Under(at), Some(opener));
    menu.open(&mut ui.tree, &m, ui.root, VIEWPORT, &items, how);
    ui.frame(Input::default());
    assert_eq!(menu.highlight(), None, "a menu opens with nothing lit");
    assert_eq!(menu.picked(menu.row(1).unwrap()), None, "a separator");
    assert_eq!(menu.picked(menu.row(2).unwrap()), None, "disabled");
    assert_eq!(menu.picked(menu.row(3).unwrap()), Some(3));
    let keys = |ui: &mut Ui, menu: &mut PopupList, k: Key| {
        ui.keys(&[k]);
        menu.frame(&mut ui.tree, Vec2::ZERO)
    };
    keys(&mut ui, &mut menu, Key::Down);
    assert_eq!(menu.highlight(), Some(0));
    keys(&mut ui, &mut menu, Key::Down);
    assert_eq!(menu.highlight(), Some(3), "past the line and Rename");
    keys(&mut ui, &mut menu, Key::Up);
    assert_eq!(menu.highlight(), Some(0));
    let asked = keys(&mut ui, &mut menu, Key::Enter);
    assert_eq!(asked.pick, Some(0));
    let asked = keys(&mut ui, &mut menu, Key::Escape);
    assert!(asked.close);
    menu.close(&mut ui.tree);
    assert!(!menu.is_open());
    assert!(!ui.get::<Button>(opener).selected);
    assert!(ui.tree.get(menu.panel).is_some(), "the panel stays, hidden");
}

#[test]
fn a_pointer_resting_where_the_list_opens_does_not_take_the_light() {
    let (mut ui, field, _) = options(&["Easy", "Medium", "Hard"], 100.0, 40.0);
    open(&mut ui, field);
    let at = centre(&ui, list(&ui).unwrap().row(2).unwrap());
    ui.keys(&[Key::Escape]);
    ui.mouse(at, false, false);
    // Enter opens it again under the resting pointer.
    let still = |keys: Vec<Key>| Input {
        mouse_pos: at,
        keys_pressed: keys,
        ..Input::default()
    };
    ui.frame(still(vec![Key::Enter]));
    ui.frame(still(vec![]));
    ui.frame(still(vec![]));
    assert_eq!(list(&ui).unwrap().highlight(), Some(1), "Medium stays lit");
    ui.mouse(at + Vec2::new(0.0, 1.0), false, false);
    assert_eq!(list(&ui).unwrap().highlight(), Some(2));
}

#[test]
fn code_opens_and_closes_the_list_as_a_click_would() {
    let (mut ui, field, picks) = options(&["a", "b", "c"], 100.0, 40.0);
    ui.get_mut::<UiRoot>(ui.root).open_option_list(field);
    ui.frame(Input::default());
    let l = list(&ui).expect("it opens on the next frame");
    assert_eq!(l.highlight(), Some(1), "the current choice lit");
    assert_eq!(ui.get::<UiRoot>(ui.root).option_list_owner(), Some(field));
    ui.get_mut::<UiRoot>(ui.root).open_option_list(field);
    ui.frame(Input::default());
    assert!(list(&ui).is_none(), "asked again, it closes");
    ui.get_mut::<OptionButton>(field).set_disabled(true);
    ui.get_mut::<UiRoot>(ui.root).open_option_list(field);
    ui.frame(Input::default());
    assert!(list(&ui).is_none(), "not while disabled");
    assert!(picks.lock().unwrap().is_empty());
}
