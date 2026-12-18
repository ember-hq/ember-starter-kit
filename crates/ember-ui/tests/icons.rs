//! Icons (v0.4 D7.2): the `Icon` control and a button's icon, before its
//! text or in its place. ember-ui takes a texture and a cell; which icon
//! is where is the sheet owner's business.

use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{DrawContext, Node};
use ember_servers::{MockRenderer, RecordedCall, RenderingServer, TextureId};
use ember_ui::prelude::*;
use ember_ui::widgets::{BUTTON_PADDING_H, BUTTON_PADDING_V, ICON_GAP, ICON_SIZE};
use glam::Vec2;
use std::sync::Arc;

const SCREEN: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
/// A 2× sheet's cell: 40 pixels, drawn at 20 units or less.
const CELL: Rect = Rect::new(80.0, 40.0, 40.0, 40.0);

fn image() -> IconImage {
    IconImage::new(TextureId::new(7), CELL)
}

fn draw(node: &dyn Node) -> Vec<RecordedCall> {
    let mut r = MockRenderer::new();
    r.begin_frame(SCREEN);
    node.draw(&mut DrawContext::new(&mut r));
    r.end_frame();
    r.take_calls()
}

fn sprites(calls: &[RecordedCall]) -> Vec<(TextureId, Rect, Option<Rect>, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawSprite {
                texture,
                dst,
                src,
                tint,
                ..
            } => Some((*texture, *dst, *src, *tint)),
            _ => None,
        })
        .collect()
}

fn texts(calls: &[RecordedCall]) -> Vec<(String, Vec2)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, pos, .. } => Some((text.clone(), *pos)),
            _ => None,
        })
        .collect()
}

fn placed(mut b: Button, rect: Rect) -> Button {
    b.set_rect(rect);
    b.base_mut().theme = Arc::new(Theme::dark());
    b
}

#[test]
fn an_icon_draws_its_cell_tinted_and_centred() {
    let orange = Color::new(0.91, 0.65, 0.42, 1.0);
    let mut icon = Icon::new(image()).with_size(20.0).with_tint(orange);
    icon.set_rect(Rect::new(10.0, 10.0, 30.0, 30.0));
    let calls = draw(&icon);
    assert_eq!(
        sprites(&calls),
        vec![(
            TextureId::new(7),
            Rect::new(15.0, 15.0, 20.0, 20.0),
            Some(CELL),
            orange
        )]
    );
}

#[test]
fn an_icon_wants_its_size() {
    let r = MockRenderer::new();
    let theme = Theme::dark();
    let m = Measure::new(&r, &theme);
    assert_eq!(
        Icon::new(image()).measure(SCREEN.size(), &m),
        Vec2::splat(ICON_SIZE)
    );
    let big = Icon::new(image()).with_size(24.0);
    assert_eq!(big.measure(SCREEN.size(), &m), Vec2::splat(24.0));
}

#[test]
fn an_icon_only_button_keeps_its_text_but_draws_the_icon() {
    let b = Button::new("Save")
        .flat()
        .with_align(Alignment::Center)
        .with_icon(image())
        .icon_only()
        .with_icon_size(20.0);
    assert_eq!(b.text, "Save", "found and named by its text");
    let rect = Rect::new(0.0, 0.0, 30.0, 30.0);
    let calls = draw(&placed(b, rect));
    assert!(texts(&calls).is_empty(), "{:?}", texts(&calls));
    let drawn = sprites(&calls);
    assert_eq!(drawn.len(), 1);
    // Centred in the button (narrower than its padding), in the text's
    // colour.
    assert_eq!(drawn[0].1, Rect::new(5.0, 5.0, 20.0, 20.0));
    assert_eq!(drawn[0].3, Theme::dark().button_text(ButtonState::Normal));
}

#[test]
fn a_disabled_icon_greys_like_its_text_unless_tinted() {
    let b = Button::new("Redo")
        .with_icon(image())
        .icon_only()
        .disabled();
    let calls = draw(&placed(b, Rect::new(0.0, 0.0, 30.0, 30.0)));
    let grey = Theme::dark().button_text(ButtonState::Disabled);
    assert_eq!(sprites(&calls)[0].3, grey);
    let green = Color::new(0.2, 0.8, 0.4, 1.0);
    let b = Button::new("Sprite")
        .flat()
        .with_icon(image())
        .with_icon_tint(green);
    let calls = draw(&placed(b, Rect::new(0.0, 0.0, 200.0, 24.0)));
    assert_eq!(sprites(&calls)[0].3, green);
}

#[test]
fn an_icon_and_text_sit_side_by_side() {
    let b = Button::new("Play")
        .with_align(Alignment::Left)
        .with_padding(Vec2::new(8.0, 4.0))
        .with_icon(image());
    let calls = draw(&placed(b, Rect::new(0.0, 0.0, 120.0, 26.0)));
    let icon = sprites(&calls)[0].1;
    assert_eq!(icon, Rect::new(8.0, 5.0, ICON_SIZE, ICON_SIZE));
    let words = texts(&calls);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].0, "Play");
    assert_eq!(words[0].1.x, 8.0 + ICON_SIZE + ICON_GAP);
}

#[test]
fn the_icon_counts_in_the_measured_size() {
    let r = MockRenderer::new();
    let theme = Theme::dark();
    let m = Measure::new(&r, &theme);
    let text = Button::new("Play").measure(SCREEN.size(), &m);
    let both = Button::new("Play")
        .with_icon(image())
        .measure(SCREEN.size(), &m);
    assert_eq!(both.x, text.x + ICON_SIZE + ICON_GAP);
    let only = Button::new("Play")
        .with_icon(image())
        .icon_only()
        .with_icon_size(20.0)
        .measure(SCREEN.size(), &m);
    assert_eq!(
        only,
        Vec2::new(20.0 + BUTTON_PADDING_H * 2.0, 20.0 + BUTTON_PADDING_V * 2.0)
    );
}

#[test]
fn icon_settings_need_an_icon() {
    let b = Button::new("Plain").icon_only().with_icon_size(30.0);
    assert!(b.icon.is_none());
    let mut b = Button::new("Later");
    b.set_icon(Some(ButtonIcon::new(image())));
    assert_eq!(b.icon.map(|i| i.size), Some(ICON_SIZE));
}
