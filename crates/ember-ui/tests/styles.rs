//! Editor-grade pieces of the toolkit: button styles (flat, accent, tab,
//! selected), hints, indent, theme padding, `expanding` children in a
//! box, and controls that block the pointer from the ones below.

mod common;
use common::*;
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::Input;
use ember_scene::{DrawContext, Node};
use ember_servers::{MockRenderer, RecordedCall, RenderingServer};
use ember_ui::prelude::*;
use ember_ui::widgets::{BUTTON_PADDING_H, BUTTON_PADDING_V, HINT_GAP};
use glam::Vec2;
use std::sync::Arc;

const SCREEN: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

fn draw(node: &dyn Node) -> Vec<RecordedCall> {
    let mut r = MockRenderer::new();
    r.begin_frame(SCREEN);
    node.draw(&mut DrawContext::new(&mut r));
    r.end_frame();
    r.take_calls()
}

fn placed(mut b: Button, rect: Rect) -> Button {
    b.set_rect(rect);
    b.base_mut().theme = Arc::new(Theme::dark());
    b
}

fn fills(calls: &[RecordedCall]) -> Vec<(Rect, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRect { rect, color, .. } => Some((*rect, *color)),
            _ => None,
        })
        .collect()
}

fn outlines(calls: &[RecordedCall]) -> usize {
    calls
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawRectOutline { .. }))
        .count()
}

fn texts(calls: &[RecordedCall]) -> Vec<(String, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, color, .. } => Some((text.clone(), *color)),
            _ => None,
        })
        .collect()
}

const RECT: Rect = Rect::new(10.0, 10.0, 200.0, 30.0);

#[test]
fn a_flat_button_draws_nothing_but_its_text_until_hovered() {
    let calls = draw(&placed(Button::new("Save").flat(), RECT));
    assert!(fills(&calls).is_empty());
    assert_eq!(outlines(&calls), 0);
    assert_eq!(texts(&calls).len(), 1);
}

#[test]
fn a_selected_flat_button_is_filled_with_the_selection_colour() {
    let t = Theme::dark();
    let calls = draw(&placed(
        Button::new("Spirit").flat().with_selected(true),
        RECT,
    ));
    assert_eq!(fills(&calls), vec![(RECT, t.selection_bg)]);
}

#[test]
fn an_accent_button_uses_its_tint_and_the_accent_text() {
    let t = Theme::dark();
    let green = Color::new(0.2, 0.6, 0.3, 1.0);
    let calls = draw(&placed(
        Button::new("Play")
            .with_style(ButtonStyle::Accent)
            .with_tint(green),
        RECT,
    ));
    assert_eq!(fills(&calls), vec![(RECT, green)]);
    assert_eq!(texts(&calls)[0].1, t.accent_text);
    let plain = draw(&placed(
        Button::new("Go").with_style(ButtonStyle::Accent),
        RECT,
    ));
    assert_eq!(fills(&plain), vec![(RECT, t.accent)]);
}

#[test]
fn a_selected_tab_is_underlined_and_an_idle_one_is_dim() {
    let t = Theme::dark();
    let on = draw(&placed(
        Button::new("Scene")
            .with_style(ButtonStyle::Tab)
            .with_selected(true),
        RECT,
    ));
    let line = Rect::new(RECT.x, RECT.y + RECT.h - 2.0, RECT.w, 2.0);
    assert_eq!(fills(&on), vec![(RECT, t.panel_bg), (line, t.accent)]);
    assert_eq!(texts(&on)[0].1, t.button_text_normal);
    let off = draw(&placed(
        Button::new("Add").with_style(ButtonStyle::Tab),
        RECT,
    ));
    assert!(fills(&off).is_empty());
    assert_eq!(texts(&off)[0].1, t.text_dim);
}

#[test]
fn a_hint_is_drawn_dim_at_the_right_edge_and_widens_the_button() {
    let r = MockRenderer::new();
    let theme = Theme::dark();
    let m = Measure::new(&r, &theme);
    let plain = Button::new("Undo").measure(SCREEN.size(), &m);
    let hinted = Button::new("Undo")
        .with_hint("Ctrl+Z")
        .measure(SCREEN.size(), &m);
    let hint_w = r.measure_text("Ctrl+Z", theme.font_size_small).width;
    assert_eq!(hinted.x, plain.x + HINT_GAP + hint_w);

    let calls = draw(&placed(
        Button::new("Undo").flat().with_hint("Ctrl+Z"),
        RECT,
    ));
    let t = texts(&calls);
    assert_eq!(t[0], ("Ctrl+Z".to_string(), theme.text_dim));
    assert_eq!(t[1].0, "Undo");
    let hint_x = calls.iter().find_map(|c| match c {
        RecordedCall::DrawText { text, pos, .. } if text == "Ctrl+Z" => Some(pos.x),
        _ => None,
    });
    let right = RECT.x + RECT.w - theme.button_padding.x;
    assert!((hint_x.unwrap() + hint_w - right).abs() < 0.01);
}

#[test]
fn indent_and_the_theme_padding_move_the_text() {
    let mut theme = Theme::dark();
    theme.button_padding = Vec2::new(6.0, 3.0);
    let r = MockRenderer::new();
    let m = Measure::new(&r, &theme);
    let text = r.measure_text("Board", theme.font_size);
    let size = Button::new("Board")
        .with_indent(28.0)
        .measure(SCREEN.size(), &m);
    assert_eq!(size, Vec2::new(text.width + 28.0 + 12.0, text.height + 6.0));

    let mut b = Button::new("Board").flat().with_indent(28.0);
    b.set_rect(RECT);
    b.base_mut().theme = Arc::new(theme);
    let calls = draw(&b);
    let x = calls.iter().find_map(|c| match c {
        RecordedCall::DrawText { pos, .. } => Some(pos.x),
        _ => None,
    });
    assert_eq!(x, Some(RECT.x + 6.0 + 28.0));
}

#[test]
fn the_default_themes_keep_the_old_button_padding() {
    for t in [Theme::dark(), Theme::light()] {
        assert_eq!(
            t.button_padding,
            Vec2::new(BUTTON_PADDING_H, BUTTON_PADDING_V)
        );
    }
}

#[test]
fn an_expanding_child_takes_the_room_left_in_a_box() {
    let mut ui = Ui::new();
    let row = ui.add(
        HBox::new()
            .with_spacing(4.0)
            .with_anchors(Anchors::TOP_WIDE)
            .with_min_size(Vec2::new(0.0, 30.0)),
    );
    let tree = &mut ui.tree;
    let a = tree.insert(Button::new("A"));
    tree.attach(a, row).unwrap();
    let gap = tree.insert(Panel::new().expanding());
    tree.attach(gap, row).unwrap();
    let b = tree.insert(Button::new("B"));
    tree.attach(b, row).unwrap();
    ui.frame(Input::default());
    let rb = ui.get::<Button>(b).rect();
    assert!(
        (rb.x + rb.w - VIEWPORT.w).abs() < 0.01,
        "B sits at the right edge: {rb:?}"
    );
    let rg = ui.get::<Panel>(gap).rect();
    assert!(rg.w > 400.0, "{rg:?}");
}

#[test]
fn two_expanding_children_share_the_room_equally() {
    let mut ui = Ui::new();
    let col = ui.add(VBox::new().with_anchors(Anchors::FULL_RECT));
    let tree = &mut ui.tree;
    let a = tree.insert(Panel::new().expanding());
    tree.attach(a, col).unwrap();
    let b = tree.insert(Panel::new().expanding());
    tree.attach(b, col).unwrap();
    ui.frame(Input::default());
    assert_eq!(ui.get::<Panel>(a).rect().h, VIEWPORT.h / 2.0);
    assert_eq!(ui.get::<Panel>(b).rect().h, VIEWPORT.h / 2.0);
}

#[test]
fn a_blocking_popup_keeps_the_pointer_from_the_controls_below() {
    let mut ui = Ui::new();
    let under = ui.button("Under", 10.0, 10.0);
    let popup = ui.add(
        Panel::new()
            .blocking()
            .with_offset(Vec2::new(0.0, 0.0))
            .with_min_size(Vec2::new(300.0, 200.0)),
    );
    let inside = ui
        .tree
        .insert(Button::new("Inside").with_offset(Vec2::new(150.0, 100.0)));
    ui.tree.attach(inside, popup).unwrap();
    ui.frame(Input::default());

    // A click over both: only the popup's own button gets it.
    let on_under = ui.get::<Button>(under).rect();
    let p = Vec2::new(on_under.x + 2.0, on_under.y + 2.0);
    ui.mouse(p, true, false);
    ui.mouse(p, false, true);
    assert!(
        ui.clicks().is_empty(),
        "the button under the popup is not clicked"
    );
    assert!(!ui.get::<Button>(under).base().hovered);

    let r = ui.get::<Button>(inside).rect();
    let p = Vec2::new(r.x + 2.0, r.y + 2.0);
    ui.mouse(p, true, false);
    ui.mouse(p, false, true);
    assert_eq!(ui.clicks(), vec![inside]);

    // Hidden, it blocks nothing.
    ui.get_mut::<Panel>(popup).base_mut().visible = false;
    let p = Vec2::new(on_under.x + 2.0, on_under.y + 2.0);
    ui.mouse(p, true, false);
    ui.mouse(p, false, true);
    assert_eq!(ui.clicks(), vec![inside, under]);
}

#[test]
fn outside_a_blocking_popup_the_pointer_works_as_before() {
    let mut ui = Ui::new();
    let far = ui.button("Far", 400.0, 400.0);
    ui.add(
        Panel::new()
            .blocking()
            .with_min_size(Vec2::new(100.0, 100.0)),
    );
    ui.frame(Input::default());
    let r = ui.get::<Button>(far).rect();
    let p = Vec2::new(r.x + 2.0, r.y + 2.0);
    ui.mouse(p, true, false);
    ui.mouse(p, false, true);
    assert_eq!(ui.clicks(), vec![far]);
}

#[test]
fn a_transparent_panel_draws_nothing() {
    let mut p = Panel::transparent();
    p.set_rect(RECT);
    assert!(draw(&p).iter().all(|c| !matches!(
        c,
        RecordedCall::DrawRect { .. } | RecordedCall::DrawRectOutline { .. }
    )));
}

#[test]
fn the_button_focus_ring_can_be_turned_off() {
    let mut ui = Ui::new();
    let b = ui.button("B", 10.0, 10.0);
    ui.keys(&[ember_input::Key::Tab]);
    assert_eq!(ui.focused(), Some(b));
    // Focused, with the ring off in the theme: no focus outline drawn.
    let mut t = Theme::dark();
    assert!(t.button_focus_ring);
    t.button_focus_ring = false;
    ui.get_mut::<UiRoot>(ui.root).set_theme(t);
    ui.frame(Input::default());
    let mut r = MockRenderer::new();
    r.begin_frame(SCREEN);
    ui.tree.draw(&mut DrawContext::new(&mut r));
    let focus = Theme::dark().focus_border;
    assert!(!r.take_calls().iter().any(|c| matches!(c,
        RecordedCall::DrawRectOutline { color, .. } if *color == focus)));
}
