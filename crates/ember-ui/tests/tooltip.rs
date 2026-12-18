//! Tooltips through a real `UiRoot`: the delay, leaving, a press, the
//! window's edge, and that the box never takes the pointer.

mod common;
use common::*;
use ember_input::{Input, Key};
use ember_scene::DrawContext;
use ember_servers::RecordedCall;
use ember_ui::prelude::*;
use ember_ui::{TOOLTIP_DELAY, Tooltip};
use glam::Vec2;

const TIP: &str = "Plays the game from the start.";

fn hover(ui: &mut Ui, pos: Vec2) {
    ui.frame(Input {
        mouse_pos: pos,
        ..Input::default()
    });
}

/// Rest at `pos` for `seconds` (frames of 0.016 s).
fn rest(ui: &mut Ui, pos: Vec2, seconds: f32) {
    for _ in 0..(seconds / 0.016).ceil() as usize {
        hover(ui, pos);
    }
}

fn tip(ui: &Ui) -> Option<Tooltip> {
    ui.get::<UiRoot>(ui.root).tooltip().cloned()
}

fn drawn_texts(ui: &mut Ui) -> Vec<String> {
    ui.render.clear_calls();
    ui.tree.draw(&mut DrawContext::new(&mut ui.render));
    ui.render
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tooltip_shows_after_the_delay_and_hides_on_leaving() {
    let mut ui = Ui::new();
    let play = ui.add(
        Button::new("Play")
            .with_offset(Vec2::new(20.0, 20.0))
            .with_tooltip(TIP),
    );
    let over = Vec2::new(30.0, 30.0);
    rest(&mut ui, over, TOOLTIP_DELAY * 0.5);
    assert_eq!(tip(&ui), None, "not before the delay");
    rest(&mut ui, over, TOOLTIP_DELAY * 0.6);
    let shown = tip(&ui).expect("shown after the delay");
    assert_eq!(shown.owner, play);
    assert_eq!(shown.text, TIP);
    assert!(
        shown.rect.x > over.x && shown.rect.y > over.y,
        "below right"
    );
    let texts = drawn_texts(&mut ui);
    let last = &texts[texts.len() - shown.lines.len()..];
    assert_eq!(last, shown.lines, "drawn last, over every control");
    assert_eq!(shown.lines.join(" "), TIP);

    hover(&mut ui, Vec2::new(400.0, 400.0));
    assert_eq!(tip(&ui), None, "gone on leaving");
    let texts = drawn_texts(&mut ui);
    assert!(shown.lines.iter().all(|l| !texts.contains(l)));
}

#[test]
fn a_press_hides_it_until_the_pointer_comes_back() {
    let mut ui = Ui::new();
    let play = ui.add(
        Button::new("Play")
            .with_offset(Vec2::new(20.0, 20.0))
            .with_tooltip(TIP),
    );
    let over = Vec2::new(30.0, 30.0);
    rest(&mut ui, over, TOOLTIP_DELAY * 1.2);
    assert!(tip(&ui).is_some());

    // The click still reaches the button under the box.
    ui.mouse(over, true, false);
    ui.mouse(over, false, true);
    assert_eq!(ui.clicks(), vec![play]);
    assert_eq!(tip(&ui), None, "a click hides it");
    rest(&mut ui, over, TOOLTIP_DELAY * 2.0);
    assert_eq!(
        tip(&ui),
        None,
        "and it stays hidden while the pointer stays"
    );

    hover(&mut ui, Vec2::new(400.0, 400.0));
    rest(&mut ui, over, TOOLTIP_DELAY * 1.2);
    assert!(tip(&ui).is_some(), "back after leaving and coming back");
    ui.frame(Input {
        mouse_pos: over,
        keys_pressed: vec![Key::A],
        ..Input::default()
    });
    assert_eq!(tip(&ui), None, "a key hides it too");
}

#[test]
fn the_deepest_control_with_a_tooltip_wins_and_others_have_none() {
    let mut ui = Ui::new();
    let outer = ui.add(
        Panel::new()
            .with_offset(Vec2::new(0.0, 0.0))
            .with_min_size(Vec2::new(300.0, 200.0))
            .with_tooltip("The panel."),
    );
    let inner = ui.tree.insert(
        Button::new("Inner")
            .with_offset(Vec2::new(10.0, 10.0))
            .with_tooltip("The button."),
    );
    ui.tree.attach(inner, outer).unwrap();
    let plain = ui.button("No tip", 10.0, 300.0);
    let _ = plain;

    rest(&mut ui, Vec2::new(20.0, 20.0), TOOLTIP_DELAY * 1.2);
    assert_eq!(tip(&ui).map(|t| t.text), Some("The button.".into()));
    rest(&mut ui, Vec2::new(250.0, 150.0), TOOLTIP_DELAY * 1.2);
    assert_eq!(tip(&ui).map(|t| t.text), Some("The panel.".into()));
    rest(&mut ui, Vec2::new(20.0, 310.0), TOOLTIP_DELAY * 1.2);
    assert_eq!(tip(&ui), None, "a control without one shows none");
}

#[test]
fn it_stays_inside_the_window_and_wraps_long_text() {
    let mut ui = Ui::new();
    let long = "A long description that runs on and on, far wider than \
                any tooltip box may be, so that it has to wrap onto more \
                than one line to fit.";
    ui.add(
        Panel::new()
            .with_offset(Vec2::new(VIEWPORT.w - 40.0, VIEWPORT.h - 40.0))
            .with_min_size(Vec2::new(40.0, 40.0))
            .with_tooltip(long),
    );
    let corner = Vec2::new(VIEWPORT.w - 5.0, VIEWPORT.h - 5.0);
    rest(&mut ui, corner, TOOLTIP_DELAY * 1.2);
    let t = tip(&ui).expect("shown");
    assert!(t.lines.len() > 1, "wrapped: {:?}", t.lines);
    let (right, bottom) = (t.rect.x + t.rect.w, t.rect.y + t.rect.h);
    assert!(t.rect.x >= VIEWPORT.x && right <= VIEWPORT.x + VIEWPORT.w);
    assert!(t.rect.y >= VIEWPORT.y && bottom <= VIEWPORT.y + VIEWPORT.h);
    assert!(bottom <= corner.y, "above the pointer near the bottom");
}
