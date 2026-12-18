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
fn a_badge_hint_is_a_pill_with_readable_text() {
    let r = MockRenderer::new();
    let theme = Theme::dark();
    let m = Measure::new(&r, &theme);
    let mut b = Button::new("Output").with_hint("3");
    let plain = b.measure(SCREEN.size(), &m);
    let red = Color::new(0.97, 0.38, 0.34, 1.0);
    b.hint_badge = Some(red);
    let badged = b.measure(SCREEN.size(), &m);
    assert_eq!(badged.x, plain.x + 2.0 * ember_ui::widgets::BADGE_PAD);
    let calls = draw(&placed(b.with_style(ButtonStyle::Tab), RECT));
    let pill = calls.iter().any(|c| {
        matches!(c, RecordedCall::DrawRectRounded { color, .. } if *color == red)
            || matches!(c, RecordedCall::DrawRect { color, .. } if *color == red)
    });
    assert!(pill, "{calls:?}");
    let t = texts(&calls);
    assert_eq!(t[0], ("3".to_string(), Color::BLACK));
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
fn with_the_button_ring_off_only_keyboard_focus_shows_it() {
    let mut ui = Ui::new();
    let b = ui.button("B", 10.0, 10.0);
    let mut t = Theme::dark();
    assert!(t.button_focus_ring);
    t.button_focus_ring = false;
    t.focus_ring = Color::new(0.1, 0.8, 0.6, 0.5);
    let ring = t.focus_ring;
    ui.get_mut::<UiRoot>(ui.root).set_theme(t);
    ui.frame(Input::default());
    let rings = |ui: &mut Ui| {
        let mut r = MockRenderer::new();
        r.begin_frame(SCREEN);
        ui.tree.draw(&mut DrawContext::new(&mut r));
        r.take_calls()
            .iter()
            .filter_map(|c| match c {
                RecordedCall::DrawRect { rect, color, .. } if *color == ring => Some(*rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Focused with Tab: the ring shows, just outside the button.
    ui.keys(&[ember_input::Key::Tab]);
    assert_eq!(ui.focused(), Some(b));
    let r = ui.get::<Button>(b).rect();
    let g = ember_ui::FOCUS_RING;
    assert_eq!(
        rings(&mut ui),
        vec![Rect::new(r.x - g, r.y - g, r.w + 2.0 * g, r.h + 2.0 * g)]
    );
    // A click (the focus stays): no ring.
    let p = Vec2::new(r.x + 2.0, r.y + 2.0);
    ui.mouse(p, true, false);
    ui.mouse(p, false, true);
    assert_eq!(ui.focused(), Some(b));
    assert!(rings(&mut ui).is_empty());
    // A key brings it back.
    ui.keys(&[ember_input::Key::Right]);
    assert_eq!(rings(&mut ui).len(), 1);
}

/// `Theme::dark` with the rounded editor look's radii and colours.
fn rounded() -> Theme {
    let mut t = Theme::dark();
    t.corner_radius = 6.0;
    t.tab_radius = 7.0;
    t.popup_radius = 10.0;
    t.tooltip_radius = 8.0;
    t.selection_text = Color::new(1.0, 0.9, 0.8, 1.0);
    t.tab_selected_bg = Color::new(0.16, 0.14, 0.12, 1.0);
    t.tab_selected_text = Color::new(1.0, 0.83, 0.66, 1.0);
    t.field_border = Color::new(0.17, 0.18, 0.2, 1.0);
    t
}

fn with_theme(mut b: Button, t: &Theme) -> Button {
    b.base_mut().theme = Arc::new(t.clone());
    b
}

fn rounded_fills(calls: &[RecordedCall]) -> Vec<(Rect, f32, Option<f32>, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRectRounded {
                rect,
                radius,
                thickness,
                color,
                ..
            } => Some((*rect, *radius, *thickness, *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rounded_theme_rounds_a_button_and_its_border() {
    let t = rounded();
    let calls = draw(&with_theme(placed(Button::new("Save"), RECT), &t));
    assert_eq!(
        rounded_fills(&calls),
        vec![
            (RECT, 6.0, None, t.button_bg_normal),
            (RECT, 6.0, Some(1.0), t.panel_border),
        ]
    );
    assert!(fills(&calls).is_empty());
    assert_eq!(outlines(&calls), 0);
}

#[test]
fn a_rounded_selected_row_uses_the_selection_text() {
    let t = rounded();
    let calls = draw(&with_theme(
        placed(Button::new("Spirit").flat().with_selected(true), RECT),
        &t,
    ));
    assert_eq!(
        rounded_fills(&calls),
        vec![(RECT, 6.0, None, t.selection_bg)]
    );
    assert_eq!(texts(&calls)[0].1, t.selection_text);
}

#[test]
fn a_rounded_selected_tab_is_a_chip_with_no_underline() {
    let t = rounded();
    let calls = draw(&with_theme(
        placed(
            Button::new("Scene")
                .with_style(ButtonStyle::Tab)
                .with_selected(true),
            RECT,
        ),
        &t,
    ));
    let chip = Rect::new(RECT.x, RECT.y + 4.0, RECT.w, RECT.h - 8.0);
    assert_eq!(
        rounded_fills(&calls),
        vec![(chip, 7.0, None, t.tab_selected_bg)]
    );
    assert!(fills(&calls).is_empty(), "no underline");
    assert_eq!(texts(&calls)[0].1, t.tab_selected_text);
}

#[test]
fn a_floating_panel_is_rounded_over_a_soft_shadow() {
    let t = rounded();
    let mut p = Panel::new().floating();
    p.set_rect(RECT);
    p.base_mut().theme = Arc::new(t.clone());
    let calls = draw(&p);
    let RecordedCall::DrawRectSoft { color, rect, .. } = &calls
        .iter()
        .find(|c| !matches!(c, RecordedCall::SetZ(_)))
        .unwrap()
    else {
        panic!("the shadow comes first: {calls:?}");
    };
    assert_eq!(
        *color,
        t.shadow.with_alpha(t.shadow.a * 0.55),
        "a faint wide haze"
    );
    assert!(rect.y > RECT.y - ember_ui::SHADOW_SPREAD, "it falls down");
    let soft = calls
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawRectSoft { .. }))
        .count();
    assert_eq!(soft, 2, "a wide layer and a contact layer");
    assert_eq!(
        rounded_fills(&calls),
        vec![
            (RECT, 10.0, None, t.panel_bg),
            (RECT, 10.0, Some(1.0), t.panel_border),
        ]
    );
    // Not floating, or under a square theme: square, with no shadow.
    for (floating, theme) in [(false, t.clone()), (true, Theme::dark())] {
        let mut p = Panel::new();
        p.floating = floating;
        p.set_rect(RECT);
        p.base_mut().theme = Arc::new(theme);
        let calls = draw(&p);
        assert!(rounded_fills(&calls).is_empty());
        assert!(
            !calls
                .iter()
                .any(|c| matches!(c, RecordedCall::DrawRectSoft { .. }))
        );
        assert_eq!(fills(&calls).len(), 1);
    }
    // Its own radius wins over the theme's.
    let p = Panel::new().floating().with_corner_radius(3.0);
    assert_eq!(p.radius(&t), 3.0);
}

#[test]
fn a_rounded_field_keeps_its_focus_ring_on_the_rounded_edge() {
    let mut ui = Ui::new();
    let input = ui.add(
        TextInput::new()
            .with_offset(Vec2::new(10.0, 10.0))
            .with_min_size(Vec2::new(120.0, 28.0)),
    );
    ui.get_mut::<UiRoot>(ui.root).set_theme(rounded());
    ui.frame(Input::default());
    let draw_all = |ui: &mut Ui| {
        let mut r = MockRenderer::new();
        r.begin_frame(SCREEN);
        ui.tree.draw(&mut DrawContext::new(&mut r));
        r.take_calls()
    };
    let t = rounded();
    let idle = draw_all(&mut ui);
    assert!(rounded_fills(&idle).contains(&(
        ui.get_mut::<TextInput>(input).rect(),
        6.0,
        Some(1.0),
        t.field_border
    )));
    ui.keys(&[ember_input::Key::Tab]);
    assert_eq!(ui.focused(), Some(input));
    let focused = draw_all(&mut ui);
    // The border takes the focus colour; the ring sits just outside it,
    // rounded 2 px more.
    let fills = rounded_fills(&focused);
    assert!(
        fills
            .iter()
            .any(|(_, r, th, c)| *r == 6.0 && *th == Some(1.0) && *c == t.focus_border)
    );
    let field = ui.get_mut::<TextInput>(input).rect();
    let g = ember_ui::FOCUS_RING;
    let ring = Rect::new(
        field.x - g,
        field.y - g,
        field.w + 2.0 * g,
        field.h + 2.0 * g,
    );
    assert!(fills.contains(&(ring, 8.0, None, t.focus_ring)));
}

#[test]
fn a_tinted_accent_button_takes_the_label_that_reads_better() {
    let mut t = Theme::dark();
    t.accent_text = Color::new(0.1, 0.07, 0.03, 1.0);
    t.accent_text_alt = Color::WHITE;
    let red = Color::new(0.76, 0.27, 0.24, 1.0);
    let calls = draw(&with_theme(
        placed(
            Button::new("Stop")
                .with_style(ButtonStyle::Accent)
                .with_tint(red),
            RECT,
        ),
        &t,
    ));
    assert_eq!(texts(&calls)[0].1, Color::WHITE);
    // The default theme's alternative is its accent text: unchanged.
    let calls = draw(&placed(
        Button::new("Stop")
            .with_style(ButtonStyle::Accent)
            .with_tint(red),
        RECT,
    ));
    assert_eq!(texts(&calls)[0].1, Theme::dark().accent_text);
}

#[test]
fn a_text_colour_replaces_the_styles_but_not_when_disabled() {
    let dim = Color::new(0.4, 0.4, 0.4, 1.0);
    let calls = draw(&placed(
        Button::new("Hidden").flat().with_text_color(dim),
        RECT,
    ));
    assert_eq!(texts(&calls), vec![("Hidden".to_string(), dim)]);
    let calls = draw(&placed(
        Button::new("Picked")
            .flat()
            .with_selected(true)
            .with_text_color(dim),
        RECT,
    ));
    assert_eq!(texts(&calls)[0].1, dim, "over the selection's text too");
    let t = Theme::dark();
    let calls = draw(&placed(
        Button::new("Off").with_text_color(dim).disabled(),
        RECT,
    ));
    assert_eq!(texts(&calls)[0].1, t.button_text_disabled);
}

#[test]
fn a_field_border_colour_shows_until_it_is_focused() {
    let changed = Color::new(0.9, 0.6, 0.2, 1.0);
    let mut f = TextInput::new().with_border_color(changed);
    f.set_rect(RECT);
    f.base_mut().theme = Arc::new(Theme::dark());
    let calls = draw(&f);
    let borders: Vec<Color> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRectOutline { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(borders, vec![changed]);
}

#[test]
fn a_swatch_keeps_its_colour_under_the_pointer_and_rings_instead() {
    let pink = Color::new(0.8, 0.6, 0.95, 1.0);
    let rect = Rect::new(10.0, 10.0, 32.0, 32.0);
    let mut b = placed(
        Button::new("unseen")
            .with_style(ButtonStyle::Swatch)
            .with_tint(pink),
        rect,
    );
    let dot = |calls: &[RecordedCall]| {
        rounded_fills(calls)
            .into_iter()
            .filter(|f| f.2.is_none())
            .collect::<Vec<_>>()
    };
    let rings = |calls: &[RecordedCall]| {
        rounded_fills(calls)
            .into_iter()
            .filter(|f| f.2.is_some())
            .count()
    };
    // At rest: one round dot of its colour, no ring, no text.
    let calls = draw(&b);
    let d = dot(&calls);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].3, pink);
    assert_eq!(d[0].1 * 2.0, d[0].0.w, "round");
    assert_eq!(rings(&calls), 0);
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, RecordedCall::DrawText { .. }))
    );
    // Hovered: the same dot, and a ring around it.
    b.on_mouse_enter();
    b.animate(1.0);
    let calls = draw(&b);
    assert_eq!(dot(&calls), d, "the dot is unchanged");
    assert_eq!(rings(&calls), 1);
    // Picked: a strong ring in the text colour.
    b.on_mouse_leave();
    b.animate(1.0);
    b.selected = true;
    let calls = draw(&b);
    let ring: Vec<_> = rounded_fills(&calls)
        .into_iter()
        .filter(|f| f.2.is_some())
        .collect();
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].3, Theme::dark().text);
}
