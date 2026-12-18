//! Label, Panel and Image drawing; built-in registration.

use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::{DrawContext, Node, NodeName};
use ember_servers::{MockRenderer, RecordedCall, RenderingServer, TextureId};
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::Arc;

const SCREEN: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

/// Draw one node into a fresh `MockRenderer` and return its calls.
fn draw(node: &dyn Node) -> Vec<RecordedCall> {
    let mut r = MockRenderer::new();
    r.begin_frame(SCREEN);
    node.draw(&mut DrawContext::new(&mut r));
    r.end_frame();
    r.take_calls()
}

/// Give a control a rect and a theme, as `UiRoot` would during layout.
fn placed<C: Control>(mut c: C, rect: Rect, theme: Theme) -> C {
    c.set_rect(rect);
    c.base_mut().theme = Arc::new(theme);
    c
}

#[test]
fn label_measures_its_text_with_the_theme_size() {
    let r = MockRenderer::new(); // 0.6 * size per char, height = size
    let theme = Theme::dark(); // font_size 20
    let m = Measure::new(&r, &theme);
    assert_eq!(
        Label::new("Play").measure(SCREEN.size(), &m),
        Vec2::new(48.0, 20.0)
    );
    assert_eq!(
        Label::new("Play")
            .with_size(10.0)
            .measure(SCREEN.size(), &m),
        Vec2::new(24.0, 10.0)
    );
}

#[test]
fn labels_and_buttons_in_a_row_share_a_baseline() {
    fn baseline(node: &dyn Node) -> f32 {
        let mut render = MockRenderer::new();
        render.text_ink = true;
        node.draw(&mut DrawContext::new(&mut render));
        render
            .calls()
            .iter()
            .find_map(|call| match call {
                RecordedCall::DrawText { pos, .. } => Some(pos.y),
                _ => None,
            })
            .expect("the text is drawn")
    }
    let row = Rect::new(0.0, 0.0, 200.0, 40.0);
    let [a, b] = ["new game", "Help"].map(|t| {
        placed(
            Label::new(t).with_align(Alignment::Center),
            row,
            Theme::light(),
        )
    });
    assert_eq!(baseline(&a), baseline(&b), "labels");
    let [a, b] = ["new game", "Help"].map(|t| placed(Button::new(t), row, Theme::light()));
    assert_eq!(baseline(&a), baseline(&b), "buttons");
}

#[test]
fn label_draws_centred_text_on_its_baseline_in_the_theme_colour() {
    let label = placed(
        Label::new("Play").with_align(Alignment::Center),
        Rect::new(0.0, 0.0, 100.0, 40.0),
        Theme::light(),
    );
    // text box 48 x 20, centred: top-left (26, 10); baseline = top + offset_y (20)
    assert_eq!(
        draw(&label),
        vec![RecordedCall::DrawText {
            text: "Play".into(),
            pos: Vec2::new(26.0, 30.0),
            size: 20.0,
            color: Theme::light().text,
            z: 0.0,
        }]
    );
}

#[test]
fn an_empty_label_draws_nothing() {
    let label = placed(Label::new(""), SCREEN, Theme::dark());
    assert!(draw(&label).is_empty());
}

#[test]
fn panel_draws_background_then_border_from_the_theme() {
    let rect = Rect::new(10.0, 10.0, 200.0, 100.0);
    let panel = placed(Panel::new(), rect, Theme::dark());
    assert_eq!(
        draw(&panel),
        vec![
            RecordedCall::DrawRect {
                rect,
                color: Theme::dark().panel_bg,
                z: 0.0,
            },
            RecordedCall::DrawRectOutline {
                rect,
                thickness: 1.0,
                color: Theme::dark().panel_border,
                z: 0.0,
            },
        ]
    );
}

#[test]
fn panel_overrides_and_no_border() {
    let panel = placed(
        Panel::new()
            .with_background(Color::BLUE)
            .with_border(0.0, None),
        SCREEN,
        Theme::dark(),
    );
    assert_eq!(
        draw(&panel),
        vec![RecordedCall::DrawRect {
            rect: SCREEN,
            color: Color::BLUE,
            z: 0.0,
        }]
    );
}

#[test]
fn image_draws_the_texture_letterboxed() {
    let tex = TextureId::new(7);
    let image = placed(
        Image::new(tex, Vec2::new(200.0, 100.0)),
        Rect::new(0.0, 0.0, 100.0, 100.0),
        Theme::dark(),
    );
    assert_eq!(
        draw(&image),
        vec![RecordedCall::DrawSprite {
            texture: tex,
            dst: Rect::new(0.0, 25.0, 100.0, 50.0),
            src: None,
            tint: Color::WHITE,
            z: 0.0,
        }]
    );
}

#[test]
fn widgets_sit_on_the_ui_layer() {
    assert_eq!(Label::new("x").z(), UI_Z);
    assert_eq!(Panel::new().z(), UI_Z);
    assert_eq!(VBox::new().z(), UI_Z);
    assert!(!Label::new("x").hidden().visible());
}

#[test]
fn ui_root_registers_every_builtin() {
    let root = UiRoot::default();
    let reg = root.registry();
    assert!(reg.is_registered::<Label>());
    assert!(reg.is_registered::<Button>());
    assert!(reg.is_registered::<Panel>());
    assert!(reg.is_registered::<Image>());
    assert!(reg.is_registered::<VBox>());
    assert!(reg.is_registered::<HBox>());
    assert!(reg.is_registered::<Stretch>());
    assert!(reg.is_registered::<TextInput>());
    assert!(reg.is_registered::<ScrollContainer>());
    assert!(reg.is_registered::<ProgressBar>());
    assert!(reg.is_registered::<TextEdit>());
    assert!(reg.is_registered::<Splitter>());
    assert!(reg.is_registered::<Switch>());
    assert!(reg.is_registered::<Segmented>());
    assert!(reg.is_registered::<Keycap>());
    assert!(reg.is_registered::<OptionButton>());
    assert_eq!(reg.len(), 17);
}

#[test]
fn builders_set_names_and_anchors() {
    let l = Label::new("Score")
        .with_name("ScoreLabel")
        .with_anchors(Anchors::TOP_RIGHT)
        .with_offset(Vec2::new(-10.0, 10.0));
    assert_eq!(l.name(), "ScoreLabel");
    assert_eq!(l.anchors(), Anchors::TOP_RIGHT);
    assert_eq!(l.base().offset, Vec2::new(-10.0, 10.0));
}

#[test]
fn a_progress_bar_clamps_and_reports_its_ratio() {
    let mut bar = ProgressBar::new(0.0, 50.0);
    bar.set_value(20.0);
    assert_eq!((bar.value(), bar.ratio()), (20.0, 0.4));
    bar.set_value(80.0);
    assert_eq!((bar.value(), bar.ratio()), (50.0, 1.0));
    bar.set_value(-5.0);
    assert_eq!(bar.value(), 0.0);
    bar.set_value(f32::NAN);
    assert_eq!(bar.value(), 0.0, "NaN is ignored");
    // Three moves, three signals; setting the same value again is quiet.
    bar.set_value(0.0);
    assert_eq!(bar.base().queued_signals(), 3);
    assert_eq!(ProgressBar::new(5.0, 5.0).with_value(5.0).ratio(), 0.0);
}

#[test]
fn a_progress_bar_fills_in_its_direction() {
    let rect = Rect::new(10.0, 20.0, 100.0, 40.0);
    let fill = |d: FillDirection| {
        ProgressBar::new(0.0, 4.0)
            .with_value(1.0)
            .with_direction(d)
            .fill_rect(rect)
    };
    assert_eq!(
        fill(FillDirection::LeftToRight),
        Rect::new(10.0, 20.0, 25.0, 40.0)
    );
    assert_eq!(
        fill(FillDirection::RightToLeft),
        Rect::new(85.0, 20.0, 25.0, 40.0)
    );
    assert_eq!(
        fill(FillDirection::TopToBottom),
        Rect::new(10.0, 20.0, 100.0, 10.0)
    );
    assert_eq!(
        fill(FillDirection::BottomToTop),
        Rect::new(10.0, 50.0, 100.0, 10.0)
    );
}

#[test]
fn a_progress_bar_draws_from_the_theme_unless_told() {
    let rect = Rect::new(0.0, 0.0, 200.0, 16.0);
    let themed = placed(
        ProgressBar::new(0.0, 1.0).with_value(0.5),
        rect,
        Theme::dark(),
    );
    assert_eq!(
        draw(&themed),
        vec![
            RecordedCall::DrawRect {
                rect,
                color: Theme::dark().field_bg,
                z: 0.0,
            },
            RecordedCall::DrawRect {
                rect: Rect::new(0.0, 0.0, 100.0, 16.0),
                color: Theme::dark().accent,
                z: 0.0,
            },
        ]
    );
    let empty = placed(
        ProgressBar::new(0.0, 1.0)
            .with_fill(Color::GREEN)
            .with_background(Color::BLACK)
            .with_percent(),
        rect,
        Theme::dark(),
    );
    let calls = draw(&empty);
    assert_eq!(
        calls[0],
        RecordedCall::DrawRect {
            rect,
            color: Color::BLACK,
            z: 0.0,
        }
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, RecordedCall::DrawRect { color, .. } if *color == Color::GREEN)),
        "an empty bar draws no fill"
    );
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, RecordedCall::DrawText { text, .. } if text == "0%"))
    );
}

#[test]
fn a_font_role_draws_in_the_themes_font_and_body_keeps_the_default() {
    let font = ember_servers::FontId::new(7);
    let mut theme = Theme::dark();
    theme.font_strong = Some(font);
    let rect = Rect::new(0.0, 0.0, 100.0, 40.0);
    let strong = placed(
        Label::new("Play").with_font(FontRole::Strong),
        rect,
        theme.clone(),
    );
    assert!(matches!(
        draw(&strong).as_slice(),
        [RecordedCall::DrawTextWithFont { font: f, text, .. }] if *f == font && text == "Play"
    ));
    // Mono has no font in this theme: the default one, as Body.
    for role in [FontRole::Body, FontRole::Mono] {
        let plain = placed(Label::new("Play").with_font(role), rect, theme.clone());
        assert!(
            matches!(draw(&plain).as_slice(), [RecordedCall::DrawText { .. }]),
            "{role:?}"
        );
    }
    let button = placed(
        Button::new("Stop").with_font(FontRole::Strong),
        rect,
        theme.clone(),
    );
    assert!(
        draw(&button).iter().any(
            |c| matches!(c, RecordedCall::DrawTextWithFont { font: f, text, .. } if *f == font && text == "Stop")
        )
    );
    assert_eq!(theme.font(FontRole::Body), None);
    assert_eq!(Theme::dark().font(FontRole::Strong), None);
}

/// `(text, x, color)` of every text call.
fn text_calls(calls: &[RecordedCall]) -> Vec<(String, f32, Color)> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText {
                text, pos, color, ..
            }
            | RecordedCall::DrawTextWithFont {
                text, pos, color, ..
            } => Some((text.clone(), pos.x, *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_text_input_draws_its_prefix_tag_and_its_suffix_unit_inside() {
    use ember_ui::widgets::{PREFIX_W, TEXT_INPUT_PADDING_H};
    let red = Color::new(1.0, 0.0, 0.0, 1.0);
    let theme = Theme::dark();
    let rect = Rect::new(100.0, 10.0, 160.0, 28.0);
    // The mock measures 0.6 × size per character.
    let unit_w = 0.6 * theme.font_size_small;
    let field = placed(
        TextInput::new()
            .with_text("90")
            .with_prefix("X", Some(red))
            .with_suffix("°"),
        rect,
        theme.clone(),
    );
    let texts = text_calls(&draw(&field));
    let find = |t: &str| texts.iter().find(|(s, ..)| s == t).cloned().unwrap();
    let (_, tag_x, tag_colour) = find("X");
    assert_eq!(tag_colour, red);
    let tag_w = 0.6 * theme.font_size_small;
    assert!(
        (tag_x - (rect.x + (PREFIX_W - tag_w) / 2.0)).abs() < 0.01,
        "centred in its strip: {tag_x}"
    );
    let (_, text_x, _) = find("90");
    assert_eq!(text_x, rect.x + PREFIX_W, "the text starts after the tag");
    let (_, unit_x, unit_colour) = find("°");
    assert_eq!(unit_x, rect.x + rect.w - TEXT_INPUT_PADDING_H - unit_w);
    assert_eq!(unit_colour, theme.text_placeholder, "dimmed");
    // Without them the text keeps its padding and nothing else is drawn.
    let plain = placed(TextInput::new().with_text("90"), rect, theme);
    let texts = text_calls(&draw(&plain));
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0].1, rect.x + TEXT_INPUT_PADDING_H);
}
