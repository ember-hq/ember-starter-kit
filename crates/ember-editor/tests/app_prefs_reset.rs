//! Editor Settings' **Put back the defaults** (v0.4), in the editor
//! window, headless: on General and on Appearance it puts that page's
//! settings back to the defaults at once (the colours too), leaving the
//! other pages alone and the file sparse; Cancel undoes it like any
//! other change, Done keeps it; the button is disabled, with a tooltip,
//! while the page already shows its defaults.
//!
//! The theme is one for the whole process, so every check is in this
//! one test, in a test binary of its own.

use ember_assets::AssetServer;
use ember_assets::storage::Storage;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::style::{self, EditorTheme, parse_hex};
use ember_editor::app::{EditorApp, EditorSettingsPanel, build_app_tree, panel};
use ember_editor::prefs::{EditorSettings, PlayDefault, ThemeChoice};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn editor() -> (Editor, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ember-editor-prefs-reset-{}", std::process::id()));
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

/// `id` is in the page that scrolls (not the nav or the footer).
fn in_page(e: &Editor, id: NodeId, scroll: NodeId) -> bool {
    let mut at = e.tree.parent(id);
    while let Some(p) = at {
        if p == scroll {
            return true;
        }
        at = e.tree.parent(p);
    }
    false
}

/// Click `id` (a button or a switch), the page scrolled to show it.
#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let scroll = dialog(e).shell.scroll;
    if !in_page(e, id, scroll) {
        let r = e.tree.get_as::<Button>(id).unwrap().rect();
        click_at(e, Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0));
        return;
    }
    let rect = |e: &Editor| {
        if let Some(b) = e.tree.get_as::<Button>(id) {
            b.rect()
        } else {
            e.tree.get_as::<Switch>(id).unwrap().track_rect()
        }
    };
    let view = e.tree.get_as::<ScrollContainer>(scroll).unwrap().rect();
    let r = rect(e);
    if r.y + r.h > view.y + view.h || r.y < view.y {
        let c = e.tree.get_as_mut::<ScrollContainer>(scroll).unwrap();
        let to = (c.scroll() + r.y + r.h - (view.y + view.h)).clamp(0.0, c.max_scroll());
        c.set_scroll(to);
        settle(e);
    }
    let r = rect(e);
    assert!(r.w > 0.0, "laid out");
    assert!(
        r.y >= view.y && r.y + r.h <= view.y + view.h + 0.5,
        "{r:?} shows in {view:?}"
    );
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

fn saved(config: &Path) -> EditorSettings {
    EditorSettings::load(config)
}

/// The button is disabled, and its tooltip says why.
fn at_defaults(e: &Editor, id: NodeId) -> bool {
    let b = e.tree.get_as::<Button>(id).unwrap();
    assert_eq!(
        b.is_disabled(),
        b.base().tooltip.contains("already the defaults"),
        "the tooltip says so only while disabled"
    );
    b.is_disabled()
}

#[test]
fn put_back_the_defaults_on_general_and_appearance() {
    let (mut e, config) = editor();
    let dark = EditorTheme::ember_dark();
    let light = EditorTheme::ember_light();
    let blue = parse_hex("#7C9CFF").unwrap();
    style::set_palette(dark.clone());

    // Fresh: both pages show their defaults, so nothing to put back.
    command_comma(&mut e);
    let d = dialog(&e);
    assert!(d.is_open(&e.tree));
    assert!(at_defaults(&e, d.general_defaults));
    assert!(at_defaults(&e, d.appearance_defaults));
    // A Layout choice, to see it is left alone.
    click(&mut e, d.shell.nav[2]);
    click(&mut e, d.remember);
    click(&mut e, d.shell.nav[0]);
    click(&mut e, d.general_defaults);
    assert!(saved(&config).general_is_default(), "a disabled button");

    // Change everything on General and Appearance, kept by Done.
    let seg = e.tree.get_as::<Segmented>(d.play).unwrap().segment_rect(1);
    click_at(&mut e, Vec2::new(seg.x + seg.w / 2.0, seg.y + seg.h / 2.0));
    click(&mut e, d.pause);
    click(&mut e, d.clear_output);
    assert!(!at_defaults(&e, d.general_defaults), "now there is some");
    click(&mut e, d.shell.nav[1]);
    click(&mut e, d.themes[1].card.button);
    click(&mut e, d.accents[2]);
    click(&mut e, d.reduce_motion);
    assert!(!at_defaults(&e, d.appearance_defaults));
    assert_eq!(style::palette().window, light.window);
    assert_eq!(style::palette().accent, blue);
    click(&mut e, d.shell.primary);
    let s = saved(&config);
    assert_eq!(s.play_default(), PlayDefault::Window);
    assert!(!s.remember_layout());
    let ui_root = app(&e).panels().unwrap().ui_root;
    let still = |e: &Editor| {
        e.tree
            .get_as::<UiRoot>(ui_root)
            .unwrap()
            .theme()
            .reduce_motion
    };
    assert!(still(&e));

    // Appearance: put back, then Cancel.
    command_comma(&mut e);
    let d = dialog(&e);
    click(&mut e, d.shell.nav[1]);
    click(&mut e, d.appearance_defaults);
    assert_eq!(style::palette().window, dark.window, "applied at once");
    assert_eq!(style::palette().accent, dark.accent);
    assert!(!still(&e), "motion is back");
    assert!(
        at_defaults(&e, d.appearance_defaults),
        "nothing left to put back"
    );
    let s = saved(&config);
    assert!(s.appearance_is_default());
    assert!(!s.sections.contains_key("appearance"), "sparse: {s:?}");
    assert_eq!(s.play_default(), PlayDefault::Window, "General untouched");
    assert!(!s.pause_on_scene_tab());
    assert!(s.clear_output_on_play());
    assert!(!s.remember_layout(), "Layout untouched");
    click(&mut e, d.shell.cancel);
    let s = saved(&config);
    assert_eq!(
        s.theme_choice(),
        ThemeChoice::EmberLight,
        "Cancel undoes it"
    );
    assert_eq!(s.accent(), Some("#7C9CFF"));
    assert!(s.reduce_motion());
    assert_eq!(style::palette().window, light.window);
    assert_eq!(style::palette().accent, blue);
    assert!(still(&e));

    // A pasted theme, then put back and Done: Ember Dark, the theme
    // file kept on disk.
    command_comma(&mut e);
    let d = dialog(&e);
    click(&mut e, d.shell.nav[1]);
    click(&mut e, d.import);
    let pasted = r##"{ "extends": "ember-light", "colors": { "accent": "#4FB6A0" } }"##;
    step(
        &mut e,
        Input {
            pasted: Some(pasted.into()),
            ..Input::default()
        },
    );
    settle(&mut e);
    assert_eq!(saved(&config).theme_choice(), ThemeChoice::File);
    assert_eq!(style::palette().accent, parse_hex("#4FB6A0").unwrap());
    click(&mut e, d.appearance_defaults);
    assert_eq!(style::palette().window, dark.window);
    assert_eq!(style::palette().accent, dark.accent);
    click(&mut e, d.shell.primary);
    let s = saved(&config);
    assert!(s.appearance_is_default(), "Done keeps it");
    assert!(!s.sections.contains_key("appearance"));
    assert_eq!(
        std::fs::read_to_string(config.join("theme.json")).unwrap(),
        pasted,
        "the theme file stays"
    );

    // General: put back, then Cancel, then put back and Done.
    command_comma(&mut e);
    let d = dialog(&e);
    assert!(!at_defaults(&e, d.general_defaults));
    assert!(at_defaults(&e, d.appearance_defaults));
    click(&mut e, d.general_defaults);
    assert!(at_defaults(&e, d.general_defaults));
    assert!(
        e.tree.get_as::<Switch>(d.pause).unwrap().is_on(),
        "the page shows it"
    );
    assert!(!app(&e).clears_output_on_play(), "the Output's switch too");
    let s = saved(&config);
    assert!(s.general_is_default());
    assert!(!s.sections.contains_key("general"), "sparse: {s:?}");
    assert!(!s.remember_layout(), "Layout untouched");
    click(&mut e, d.shell.cancel);
    let s = saved(&config);
    assert_eq!(s.play_default(), PlayDefault::Window, "Cancel undoes it");
    assert!(!s.pause_on_scene_tab());
    assert!(app(&e).clears_output_on_play());
    command_comma(&mut e);
    let d = dialog(&e);
    click(&mut e, d.general_defaults);
    click(&mut e, d.shell.primary);
    let s = saved(&config);
    assert!(s.general_is_default(), "Done keeps it");
    assert!(!s.sections.contains_key("general"));
    assert!(!s.remember_layout(), "Layout still untouched");
    assert_eq!(style::palette().window, dark.window);
    style::set_palette(dark);
}
