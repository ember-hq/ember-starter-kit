//! Editor Settings (v0.4 D7.7) in the editor window, headless: Cmd+,
//! opens it; the theme, the accent and a theme file apply at once and
//! are saved in the editor's folder; Cancel puts them back; a pasted
//! theme is imported; the General page's choices are written.
//!
//! The theme is one for the whole process, and the tests share one
//! settings folder: they take turns (`one_at_a_time`), in a test binary
//! of their own.

use ember_assets::AssetServer;
use ember_assets::storage::Storage;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::style::{self, EditorTheme, parse_hex};
use ember_editor::app::{EditorApp, EditorSettingsPanel, build_app_tree, panel};
use ember_editor::play::OutputLine;
use ember_editor::prefs::{EditorSettings, PlayDefault, ThemeChoice};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

type Editor = SceneLoop<MockRenderer, MockAudio>;

/// Held for a whole test: a new editor applies its saved theme to the
/// process, which would change the palette under another test's checks.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn editor() -> (Editor, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ember-editor-app-prefs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let scene = r#"(format: 1, uid: "uid://main", nodes: [(name: "Main", class: "Node2D")])"#;
    std::fs::write(dir.join("main.escene"), scene).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_storage(Storage::in_dir("ember-editor", config.clone()));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    settle(&mut e);
    (e, config)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        step(e, Input::default());
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn dialog(e: &Editor) -> EditorSettingsPanel {
    panel::<EditorSettingsPanel>(&e.tree).unwrap().clone()
}

fn click_at(e: &mut Editor, pos: Vec2) {
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    settle(e);
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let r = if let Some(b) = e.tree.get_as::<Button>(id) {
        b.rect()
    } else {
        e.tree.get_as::<Switch>(id).unwrap().track_rect()
    };
    assert!(r.w > 0.0, "laid out");
    click_at(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
}

fn command_comma(e: &mut Editor) {
    step(
        e,
        Input {
            keys_pressed: vec![Key::Comma],
            keys_down: vec![Key::LeftSuper, Key::Comma],
            ..Input::default()
        },
    );
    settle(e);
}

fn saved(config: &std::path::Path) -> EditorSettings {
    EditorSettings::load(config)
}

#[test]
fn editor_settings_apply_at_once_cancel_puts_back_and_done_keeps() {
    let _turn = one_at_a_time();
    let (mut e, config) = editor();
    let dark = EditorTheme::ember_dark();
    style::set_palette(dark.clone());
    assert!(!dialog(&e).is_open(&e.tree));
    command_comma(&mut e);
    assert!(dialog(&e).is_open(&e.tree), "Cmd+, opens it");
    assert!(app(&e).prefs.open);

    // Appearance: Ember Light draws at once and is saved.
    let d = dialog(&e);
    click(&mut e, d.shell.nav[1]);
    click(&mut e, d.themes[1].card.button);
    assert_eq!(style::palette().window, EditorTheme::ember_light().window);
    assert_eq!(saved(&config).theme_choice(), ThemeChoice::EmberLight);
    // An accent swatch.
    let blue = parse_hex("#7C9CFF").unwrap();
    click(&mut e, d.accents[2]);
    assert_eq!(style::palette().accent, blue);
    assert_eq!(saved(&config).accent(), Some("#7C9CFF"));
    // Reduce motion is saved, and the controls keep still at once.
    let ui_root = app(&e).panels().unwrap().ui_root;
    let still = |e: &Editor| {
        e.tree
            .get_as::<UiRoot>(ui_root)
            .unwrap()
            .theme()
            .reduce_motion
    };
    assert!(!still(&e));
    click(&mut e, d.reduce_motion);
    assert!(saved(&config).reduce_motion());
    assert!(still(&e), "the switches stop sliding");
    // Cancel: everything as it was at open.
    click(&mut e, d.shell.cancel);
    assert!(!dialog(&e).is_open(&e.tree));
    assert_eq!(style::palette().window, dark.window);
    assert_eq!(style::palette().accent, dark.accent);
    let back = saved(&config);
    assert_eq!(back.theme_choice(), ThemeChoice::EmberDark);
    assert_eq!(back.accent(), None);
    assert!(!back.reduce_motion());
    assert!(!still(&e));

    // General: the Play default and the pause, kept by Done.
    command_comma(&mut e);
    let d = dialog(&e);
    assert_eq!(d.page, ember_editor::app::EditorPage::General);
    let seg = e.tree.get_as::<Segmented>(d.play).unwrap().segment_rect(1);
    click_at(&mut e, Vec2::new(seg.x + seg.w / 2.0, seg.y + seg.h / 2.0));
    click(&mut e, d.pause);
    click(&mut e, d.shell.primary);
    assert!(!dialog(&e).is_open(&e.tree));
    let s = saved(&config);
    assert_eq!(s.play_default(), PlayDefault::Window);
    assert!(!s.pause_on_scene_tab());

    // Layout: Remember off is saved; Reset is View › Reset Layout.
    command_comma(&mut e);
    let d = dialog(&e);
    click(&mut e, d.shell.nav[2]);
    click(&mut e, d.remember);
    assert!(!saved(&config).remember_layout());
    click(&mut e, d.reset);
    assert!(
        app(&e).status.contains("back as they were"),
        "{}",
        app(&e).status
    );
    click(&mut e, d.shell.primary);
    assert!(!saved(&config).remember_layout(), "Done keeps it");

    // A theme file: its colours, and its problems named in Output.
    std::fs::write(
        config.join("theme.json"),
        r##"{ "extends": "ember-light", "colors": { "accent": "#7C9CFF", "nope": "#000000" } }"##,
    )
    .unwrap();
    command_comma(&mut e);
    let d = dialog(&e);
    click(&mut e, d.shell.nav[1]);
    click(&mut e, d.themes[2].card.button);
    assert_eq!(style::palette().accent, blue);
    assert_eq!(style::palette().window, EditorTheme::ember_light().window);
    assert!(
        app(&e)
            .output
            .iter()
            .any(|l| matches!(l, OutputLine::Warning(w) if w.contains("nope"))),
        "{:?}",
        app(&e).output
    );
    // Import…: the next paste is the theme.
    click(&mut e, d.import);
    let pasted = r##"{ "extends": "ember-dark", "colors": { "accent": "#4FB6A0" } }"##;
    step(
        &mut e,
        Input {
            pasted: Some(pasted.into()),
            ..Input::default()
        },
    );
    settle(&mut e);
    assert_eq!(
        std::fs::read_to_string(config.join("theme.json")).unwrap(),
        pasted
    );
    assert_eq!(style::palette().accent, parse_hex("#4FB6A0").unwrap());
    assert_eq!(style::palette().window, dark.window);
    // Esc is Cancel: the theme from before the dialog opened.
    step(
        &mut e,
        Input {
            keys_pressed: vec![Key::Escape],
            keys_down: vec![Key::Escape],
            ..Input::default()
        },
    );
    settle(&mut e);
    assert!(!dialog(&e).is_open(&e.tree));
    assert_eq!(saved(&config).theme_choice(), ThemeChoice::EmberDark);
    assert_eq!(style::palette().accent, dark.accent);
    style::set_palette(dark);
}

#[test]
fn the_cross_closes_editor_settings() {
    let _turn = one_at_a_time();
    let (mut e, _) = editor();
    command_comma(&mut e);
    let d = dialog(&e);
    assert!(d.is_open(&e.tree));
    let close = e.tree.get_as::<Button>(d.shell.close).unwrap();
    assert_eq!(close.base().tooltip, "Close (Esc)");
    click(&mut e, d.shell.close);
    assert!(!dialog(&e).is_open(&e.tree));
}
