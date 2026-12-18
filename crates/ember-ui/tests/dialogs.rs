//! The pieces of a modal dialog (v0.4 D7.7) through a real `UiRoot`: a
//! scrim that keeps the focus among its children, a switch, a
//! segmented control and a closable keycap.

mod common;
use common::*;
use ember_core::Color;
use ember_input::{Input, Key};
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::{Arc, Mutex};

fn click(ui: &mut Ui, pos: Vec2) {
    ui.mouse(pos, true, false);
    ui.mouse(pos, false, true);
}

#[test]
fn a_scrim_keeps_the_focus_inside_while_it_shows() {
    let mut ui = Ui::new();
    let outside = ui.button("Outside", 10.0, 10.0);
    let scrim = ui.add(Panel::scrim(Color::new(0.0, 0.0, 0.0, 0.6)));
    let a = ui
        .tree
        .insert(Button::new("A").with_offset(Vec2::new(100.0, 100.0)));
    ui.tree.attach(a, scrim).unwrap();
    let b = ui
        .tree
        .insert(Button::new("B").with_offset(Vec2::new(100.0, 200.0)));
    ui.tree.attach(b, scrim).unwrap();
    ui.frame(Input::default());

    // Hidden: Tab reaches the button outside.
    ui.keys(&[Key::Tab]);
    assert_eq!(ui.focused(), Some(outside));

    // Shown: the outside button loses the focus, Tab cycles A and B,
    // and a click outside neither focuses nor clicks it.
    ui.get_mut::<Panel>(scrim).base_mut().visible = true;
    ui.frame(Input::default());
    assert_eq!(ui.focused(), None, "focus outside the trap is dropped");
    ui.keys(&[Key::Tab]);
    assert_eq!(ui.focused(), Some(a));
    ui.keys(&[Key::Tab]);
    assert_eq!(ui.focused(), Some(b));
    ui.keys(&[Key::Tab]);
    assert_eq!(ui.focused(), Some(a), "wraps inside");
    let r = ui.get::<Button>(outside).rect();
    click(&mut ui, Vec2::new(r.x + 4.0, r.y + 4.0));
    assert_eq!(ui.focused(), Some(a));
    assert!(
        !ui.clicks().contains(&outside),
        "the scrim blocks the pointer"
    );
}

#[test]
fn a_switch_flips_by_click_and_by_key() {
    let mut ui = Ui::new();
    let id = ui.add(Switch::new(false).with_offset(Vec2::new(20.0, 20.0)));
    let flips = Arc::new(Mutex::new(Vec::new()));
    let f = Arc::clone(&flips);
    ui.tree.connect::<Toggled>(ui.root, move |_ctx, ev| {
        if ev.switch == id {
            f.lock().unwrap().push(ev.on);
        }
    });
    ui.frame(Input::default());
    let t = ui.get::<Switch>(id).track_rect();
    assert_eq!((t.w, t.h), (34.0, 20.0));
    click(&mut ui, Vec2::new(t.x + 5.0, t.y + 5.0));
    assert!(ui.get::<Switch>(id).is_on());
    ui.keys(&[Key::Space]);
    assert!(
        !ui.get::<Switch>(id).is_on(),
        "focused by the click, Space flips it"
    );
    assert_eq!(*flips.lock().unwrap(), [true, false]);
}

#[test]
fn a_segmented_control_picks_the_clicked_segment() {
    let mut ui = Ui::new();
    let id = ui.add(
        Segmented::new(["In the editor", "In a window"], 0)
            .with_offset(Vec2::new(10.0, 10.0))
            .with_min_size(Vec2::new(300.0, 30.0)),
    );
    let picks = Arc::new(Mutex::new(Vec::new()));
    let p = Arc::clone(&picks);
    ui.tree.connect::<SegmentPicked>(ui.root, move |_ctx, ev| {
        if ev.control == id {
            p.lock().unwrap().push(ev.index);
        }
    });
    ui.frame(Input::default());
    let second = ui.get::<Segmented>(id).segment_rect(1);
    click(&mut ui, Vec2::new(second.x + 10.0, second.y + 5.0));
    assert_eq!(ui.get::<Segmented>(id).selected(), 1);
    ui.keys(&[Key::Left]);
    assert_eq!(ui.get::<Segmented>(id).selected(), 0);
    assert_eq!(*picks.lock().unwrap(), [1, 0]);
}

#[test]
fn a_closable_keycap_signals_its_x() {
    let mut ui = Ui::new();
    let id = ui.add(
        Keycap::new("Space")
            .closable()
            .with_offset(Vec2::new(10.0, 10.0)),
    );
    let closed = Arc::new(Mutex::new(0));
    let c = Arc::clone(&closed);
    ui.tree.connect::<KeycapClosed>(ui.root, move |_ctx, ev| {
        if ev.keycap == id {
            *c.lock().unwrap() += 1;
        }
    });
    ui.frame(Input::default());
    let r = ui.get::<Keycap>(id).rect();
    assert!(r.w > 40.0 && r.h >= 24.0, "{r:?}");
    click(&mut ui, Vec2::new(r.x + 6.0, r.y + 10.0));
    assert_eq!(*closed.lock().unwrap(), 0);
    let x = ui.get::<Keycap>(id).close_rect().unwrap();
    click(&mut ui, Vec2::new(x.x + x.w / 2.0, x.y + x.h / 2.0));
    assert_eq!(*closed.lock().unwrap(), 1);
}

#[test]
fn the_default_themes_keep_games_square() {
    // The new widgets' colours have defaults; nothing rounds a game's UI.
    for t in [Theme::dark(), Theme::light()] {
        assert_eq!(t.corner_radius, 0.0);
        assert_eq!(t.popup_radius, 0.0);
        assert!(t.knob.a > 0.0 && t.switch_off.a > 0.0);
    }
}

#[test]
fn a_box_collapsing_hidden_children_closes_their_gap() {
    for collapse in [false, true] {
        let mut ui = Ui::new();
        let mut column = VBox::new().with_spacing(10.0);
        if collapse {
            column = column.collapsing_hidden();
        }
        let col = ui.add(column);
        let kid = |ui: &mut Ui| {
            let id = ui
                .tree
                .insert(Panel::new().with_min_size(Vec2::new(50.0, 20.0)));
            ui.tree.attach(id, col).unwrap();
            id
        };
        let (a, b, c) = (kid(&mut ui), kid(&mut ui), kid(&mut ui));
        ui.frame(Input::default());
        assert_eq!(ui.get::<Panel>(c).rect().y, 60.0);
        ui.get_mut::<Panel>(b).base_mut().visible = false;
        ui.frame(Input::default());
        let y = ui.get::<Panel>(c).rect().y;
        let h = ui.get::<VBox>(col).rect().h;
        if collapse {
            assert_eq!((y, h), (30.0, 50.0), "the hidden one takes no room");
        } else {
            assert_eq!((y, h), (60.0, 80.0), "a hidden child keeps its place");
        }
        assert_eq!(ui.get::<Panel>(a).rect().y, 0.0);
        ui.get_mut::<Panel>(b).base_mut().visible = true;
        ui.frame(Input::default());
        assert_eq!(ui.get::<Panel>(c).rect().y, 60.0);
    }
}
