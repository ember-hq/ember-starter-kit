//! The editor's icons (v0.4 D7.2), headless: the toolbar's tools show
//! icons alone and keep their words as names; Play has its icon and
//! turns to Stop's; outline rows and the Add Node dialog show their
//! class's icon in its kind's colour.

mod nodes;

use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{AddNodeDialog, Outline, Toolbar, build_tree, panel};
use ember_editor::icons::{Icon, IconSheet, NodeKind, cell_rect};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer, RecordedCall};
use ember_ui::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn document() -> Document {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-icons-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/player.escene");
    let path = dir.join("player.escene");
    std::fs::copy(fixture, &path).unwrap();
    Document::open(path, nodes::classes()).unwrap()
}

fn editor_with(render: MockRenderer) -> Editor {
    let mut e = SceneLoop::new(
        build_tree(document()),
        render,
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    step(&mut e, Input::default());
    e
}

fn editor() -> Editor {
    editor_with(MockRenderer::new())
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn button(e: &Editor, id: NodeId) -> &Button {
    e.tree.get_as::<Button>(id).unwrap()
}

fn toolbar(e: &Editor) -> Toolbar {
    panel::<Toolbar>(&e.tree).unwrap().clone()
}

/// The icon a button shows, by its cell in the 1× sheet.
fn shows(e: &Editor, id: NodeId) -> Option<Icon> {
    let cell = button(e, id).icon?.image.cell;
    Icon::ALL.into_iter().find(|&i| cell_rect(i, 1) == cell)
}

#[test]
fn the_tools_show_icons_and_keep_their_names_and_tooltips() {
    let mut e = editor();
    let t = toolbar(&e);
    assert!(t.icons.is_some(), "the sheet loaded");
    for (id, icon, text) in [
        (t.open, Icon::Open, "Open"),
        (t.save, Icon::Save, "Save"),
        (t.undo, Icon::Undo, "Undo"),
        (t.redo, Icon::Redo, "Redo"),
        (t.add, Icon::AddNode, "+ Add Node"),
        (t.delete, Icon::Delete, "Delete"),
    ] {
        let b = button(&e, id);
        assert_eq!(b.text, text);
        assert!(b.icon.is_some_and(|i| i.only), "{text}: icon alone");
        assert_eq!(shows(&e, id), Some(icon), "{text}");
        assert!(!b.base().tooltip.is_empty(), "{text} keeps its tooltip");
    }
    // The words are not drawn; the icons are, from one texture.
    let sheet = t.icons.unwrap().texture;
    e.rendering_mut().clear_calls();
    e.draw();
    let calls = e.rendering().calls();
    let drawn = calls
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawSprite { texture, .. } if texture == &sheet))
        .count();
    assert!(drawn >= 7, "{drawn} icons drawn");
    let words: Vec<&str> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawText { text, .. } => Some(text.as_str()),
            // Play's word is SemiBold (D7.6).
            RecordedCall::DrawTextWithFont { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(!words.contains(&"Undo"), "{words:?}");
    assert!(words.contains(&"Play"), "{words:?}");
}

#[test]
fn play_shows_its_icon_then_stops_icon() {
    let mut e = editor();
    let t = toolbar(&e);
    assert_eq!(shows(&e, t.play), Some(Icon::Play));
    assert!(button(&e, t.play).icon.is_some_and(|i| !i.only));
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::F5],
            keys_down: vec![Key::F5],
            ..Input::default()
        },
    );
    assert_eq!(button(&e, t.play).text, "Stop");
    assert_eq!(shows(&e, t.play), Some(Icon::Stop));
}

#[test]
fn outline_rows_and_classes_show_their_kind_in_colour() {
    let e = editor();
    let outline = panel::<Outline>(&e.tree).unwrap().clone();
    // The fixture: Player (a game class, placed) and Block children.
    let first = outline.rows[0].0;
    assert_eq!(button(&e, first).text, "Player");
    assert!(matches!(
        shows(&e, first),
        Some(Icon::Node2D) | Some(Icon::Node)
    ));
    // The Add Node dialog draws each class's icon in its kind's
    // colour (D7.8).
    let mut e = e;
    let t = toolbar(&e);
    let sheet = t.icons.unwrap();
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::A],
            keys_down: vec![Key::LeftControl, Key::LeftSuper, Key::A],
            ..Input::default()
        },
    );
    step(&mut e, Input::default());
    let dialog = panel::<AddNodeDialog>(&e.tree).unwrap().clone();
    assert!(dialog.is_open(&e.tree));
    e.rendering_mut().clear_calls();
    e.draw();
    let tinted = |icon: Icon, kind: NodeKind| {
        e.rendering().calls().iter().any(|c| {
            matches!(c, RecordedCall::DrawSprite { texture, src, tint, .. }
                if *texture == sheet.texture
                    && *src == Some(cell_rect(icon, sheet.scale))
                    && *tint == kind.color())
        })
    };
    assert!(tinted(Icon::Sprite, NodeKind::Visual));
    assert!(tinted(Icon::Timer, NodeKind::Base) || tinted(Icon::Timer, NodeKind::Motion));
}

#[test]
fn a_retina_screen_gets_the_2x_sheet() {
    let mut render = MockRenderer::new();
    render.pixel_density = 2.0;
    let e = editor_with(render);
    let t = toolbar(&e);
    assert_eq!(t.icons.map(|s: IconSheet| s.scale), Some(2));
    let cell = button(&e, t.undo).icon.unwrap().image.cell;
    assert_eq!(cell, cell_rect(Icon::Undo, 2));
    // Still drawn at 20 units.
    assert_eq!(button(&e, t.undo).icon.unwrap().size, 20.0);
}
