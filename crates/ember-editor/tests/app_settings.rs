//! E6 (ADR-076) in the editor window, headless: File > Project
//! Settings… edits `game.eproject` and the action map, comments kept;
//! a key and a gamepad button bound by pressing them; bad values
//! refused with a note; Escape stops listening, then closes.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::dialog::{FIELD_W, MARGIN, MAX_SIZE, MIN_SIZE, PAGE_PAD, Shell};
use ember_editor::app::setting_row::{
    DESC_GAP, DESCRIPTION_ROLE, GAP, LINE_H, PAD_X, PAD_Y, SettingRow, TITLE_ROLE,
};
use ember_editor::app::{
    EditorApp, MenuBar, SettingsPage, SettingsPanel, UnsavedAlert, build_app_tree, panel,
};
use ember_input::{ActionMap, GamepadButton, Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer, RenderingServer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"// The test game.
(
    format: 1,
    name: "Tester",
    slug: "tester",
    version: "0.1.0",
    window: (
        width: 960,
        height: 540,
        virtual_resolution: Some((320, 180)),
    ),
    main_scene: "main.escene",
    actions: Some("actions.ron"),
)
"#;

const ACTIONS: &str = r#"// Inputs.
(
    actions: [
        // Walking.
        (name: "left", keys: [Left]),
    ],
)
"#;

fn editor() -> (Editor, PathBuf) {
    editor_sized(1100.0, 700.0)
}

/// The editor in a window `w` × `h`.
fn editor_sized(w: f32, h: f32) -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-settings-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("actions.ron"), ACTIONS).unwrap();
    let scene = r#"(format: 1, uid: "uid://main", nodes: [(name: "Main", class: "Node2D")])"#;
    std::fs::write(dir.join("main.escene"), scene).unwrap();
    std::fs::write(dir.join("other.escene"), scene.replace("main", "other")).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc)
        .with_action_map(Some(ActionMap::from_ron(ACTIONS).unwrap()))
        .with_project(dir.clone(), "Tester".into());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, w, h),
    );
    assert!(e.init());
    e.draw();
    settle(&mut e);
    (e, dir)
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

fn settings(e: &Editor) -> SettingsPanel {
    panel::<SettingsPanel>(&e.tree).unwrap().clone()
}

/// A button's, a switch's or a keycap's rect.
fn rect_of(e: &Editor, id: NodeId) -> ember_core::math::Rect {
    if let Some(b) = e.tree.get_as::<Button>(id) {
        return b.rect();
    }
    if let Some(s) = e.tree.get_as::<Switch>(id) {
        return s.track_rect();
    }
    e.tree.get_as::<Keycap>(id).unwrap().close_rect().unwrap()
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let r = rect_of(e, id);
    assert!(r.w > 0.0, "laid out");
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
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

fn press(e: &mut Editor, input: Input) {
    step(e, input);
    settle(e);
}

fn key(k: Key) -> Input {
    Input {
        keys_pressed: vec![k],
        keys_down: vec![k],
        ..Input::default()
    }
}

fn set(e: &mut Editor, id: NodeId, text: &str) {
    e.tree.get_as_mut::<TextInput>(id).unwrap().set_text(text);
}

fn open_settings(e: &mut Editor) {
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let file = m.menus.iter().find(|m| m.title == "File").unwrap().clone();
    click(e, file.button);
    let item = file
        .items
        .iter()
        .map(|(b, _)| *b)
        .find(|&b| e.tree.get_as::<Button>(b).unwrap().text == "Project Settings…")
        .unwrap();
    click(e, item);
    assert!(settings(e).is_open(&e.tree));
}

#[test]
fn general_settings_save_in_place() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let f = settings(&e).fields;
    let text = |e: &Editor, id| e.tree.get_as::<TextInput>(id).unwrap().text().to_string();
    assert_eq!(text(&e, f.name), "Tester");
    assert_eq!(text(&e, f.canvas_w), "320");

    // A missing scene is refused, with a note.
    set(&mut e, f.main_scene, "nope.escene");
    let save = settings(&e).save;
    click(&mut e, save);
    assert!(settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.as_ref().unwrap().note.contains("no scene"));

    set(&mut e, f.main_scene, "other.escene");
    set(&mut e, f.name, "Tester II");
    set(&mut e, f.canvas_w, "");
    set(&mut e, f.canvas_h, "");
    set(&mut e, f.width, "1280");
    click(&mut e, f.resizable);
    click(&mut e, save);
    assert!(!settings(&e).is_open(&e.tree), "{:?}", app(&e).settings);
    let written = std::fs::read_to_string(dir.join("game.eproject")).unwrap();
    assert!(written.starts_with("// The test game.\n(\n"));
    assert!(written.contains("    name: \"Tester II\",\n"));
    assert!(written.contains("        width: 1280,\n"));
    assert!(written.contains("        virtual_resolution: None,\n"));
    assert!(written.contains("        resizable: false,\n"), "{written}");
    assert!(written.contains("    main_scene: \"other.escene\",\n"));
    // The preview frames the new size; the actions file is untouched.
    assert_eq!(app(&e).viewport, Some(Vec2::new(1280.0, 540.0)));
    assert_eq!(
        std::fs::read_to_string(dir.join("actions.ron")).unwrap(),
        ACTIONS
    );
}

#[test]
fn the_input_map_binds_by_pressing() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let tab = settings(&e).input_tab;
    click(&mut e, tab);
    assert_eq!(settings(&e).page, SettingsPage::Input);
    assert_eq!(settings(&e).rows.len(), 1);

    // "+ Key", then A.
    let row = settings(&e).rows[0].clone();
    click(&mut e, row.key);
    press(&mut e, key(Key::A));
    // "+ Pad", then the D-pad.
    let row = settings(&e).rows[0].clone();
    click(&mut e, row.pad);
    press(
        &mut e,
        Input {
            gamepad_pressed: vec![GamepadButton::DPadLeft],
            ..Input::default()
        },
    );
    // A new action listens for its key at once.
    let s = settings(&e);
    set(&mut e, s.new_action, "jump");
    click(&mut e, s.add_action);
    assert_eq!(
        app(&e).settings.as_ref().unwrap().listening.map(|l| l.0),
        Some(1)
    );
    press(&mut e, key(Key::Space));
    // A bad name is refused.
    let s = settings(&e);
    set(&mut e, s.new_action, "two words");
    click(&mut e, s.add_action);
    assert!(
        app(&e)
            .settings
            .as_ref()
            .unwrap()
            .note
            .contains("no spaces")
    );
    let save = settings(&e).save;
    click(&mut e, save);
    assert!(!settings(&e).is_open(&e.tree));
    assert_eq!(
        std::fs::read_to_string(dir.join("actions.ron")).unwrap(),
        "// Inputs.\n(\n    actions: [\n        // Walking.\n        (name: \"left\", keys: [Left, A], gamepad: [DPadLeft]),\n        (name: \"jump\", keys: [Space]),\n    ],\n)\n"
    );
    let map = app(&e).action_map.clone().unwrap();
    assert_eq!(map.actions.len(), 2, "Play uses the new map");
    assert_eq!(
        std::fs::read_to_string(dir.join("game.eproject")).unwrap(),
        PROJECT,
        "no general change: same bytes"
    );

    // Escape stops listening first, then closes without saving.
    open_settings(&mut e);
    let tab = settings(&e).input_tab;
    click(&mut e, tab);
    let row = settings(&e).rows[1].clone();
    click(&mut e, row.key);
    press(&mut e, key(Key::Escape));
    assert!(settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.as_ref().unwrap().listening.is_none());
    let row = settings(&e).rows[1].clone();
    click(&mut e, row.remove);
    // Something changed: Esc asks first; Don't save closes.
    press(&mut e, key(Key::Escape));
    let alert = panel::<UnsavedAlert>(&e.tree).unwrap().alert.clone();
    assert!(alert.is_open(&e.tree), "asks before dropping the change");
    let title = e.tree.get_as::<Label>(alert.title).unwrap().text.clone();
    assert_eq!(title, "Save the changes to actions.ron?");
    assert!(settings(&e).is_open(&e.tree));
    click(&mut e, alert.danger);
    assert!(!alert.is_open(&e.tree));
    assert!(!settings(&e).is_open(&e.tree));
    assert!(app(&e).settings.is_none());
    assert!(
        std::fs::read_to_string(dir.join("actions.ron"))
            .unwrap()
            .contains("jump"),
        "cancelled: nothing written"
    );
}

#[test]
fn a_clean_dialog_closes_on_escape_and_the_footer_counts_changes() {
    let (mut e, _dir) = editor();
    open_settings(&mut e);
    let footer = |e: &Editor| {
        let s = settings(e);
        e.tree
            .get_as::<Label>(s.shell.footer_hint)
            .unwrap()
            .text
            .clone()
    };
    assert_eq!(footer(&e), "No changes yet");
    let f = settings(&e).fields;
    click(&mut e, f.fullscreen);
    assert!(app(&e).settings.as_ref().unwrap().project.window.fullscreen);
    set(&mut e, f.name, "Tester II");
    settle(&mut e);
    assert_eq!(footer(&e), "2 changes not saved yet");
    // A window-shape card picks its fit (the body scrolled to it).
    let scroll = settings(&e).shell.scroll;
    e.tree
        .get_as_mut::<ScrollContainer>(scroll)
        .unwrap()
        .set_scroll(10_000.0);
    settle(&mut e);
    let wider = settings(&e).fields.fits[2];
    click(&mut e, wider);
    assert_eq!(
        app(&e).settings.as_ref().unwrap().project.window.fit,
        ember_assets::project::CanvasFit::Wider
    );
    assert_eq!(footer(&e), "3 changes not saved yet");
    // Back as read: Escape closes at once.
    set(&mut e, f.name, "Tester");
    // The first row of shapes sits a card higher.
    let sc = e.tree.get_as_mut::<ScrollContainer>(scroll).unwrap();
    sc.set_scroll(sc.scroll() - 120.0);
    settle(&mut e);
    let bars = settings(&e).fields.fits[0];
    click(&mut e, bars);
    e.tree
        .get_as_mut::<ScrollContainer>(scroll)
        .unwrap()
        .set_scroll(0.0);
    settle(&mut e);
    click(&mut e, f.fullscreen);
    assert_eq!(footer(&e), "No changes yet");
    press(&mut e, key(Key::Escape));
    assert!(!settings(&e).is_open(&e.tree));
    let alert = panel::<UnsavedAlert>(&e.tree).unwrap().alert.clone();
    assert!(!alert.is_open(&e.tree));
}

#[test]
fn actions_unbind_by_keycap_and_rename_in_place() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let tab = settings(&e).input_tab;
    click(&mut e, tab);
    // left: [Left]; its keycap's × unbinds it.
    let caps = settings(&e).rows[0].caps.clone();
    assert_eq!(caps.len(), 1);
    click(&mut e, caps[0]);
    let left = app(&e).settings.as_ref().unwrap().actions.clone().unwrap();
    assert!(left.actions[0].keys.is_empty());
    assert!(settings(&e).rows[0].caps.is_empty());
    // Rename: the name becomes a field; Return keeps the new one.
    let row = settings(&e).rows[0].clone();
    click(&mut e, row.rename);
    let field = settings(&e).rows[0]
        .name_field
        .expect("a field while renamed");
    set(&mut e, field, "walk_left");
    press(&mut e, key(Key::Enter));
    let d = app(&e).settings.clone().unwrap();
    assert_eq!(d.actions.as_ref().unwrap().actions[0].name, "walk_left");
    assert!(d.renaming.is_none());
    // Cmd+S saves.
    press(
        &mut e,
        Input {
            keys_pressed: vec![Key::S],
            keys_down: vec![Key::LeftSuper, Key::S],
            ..Input::default()
        },
    );
    assert!(!settings(&e).is_open(&e.tree));
    let written = std::fs::read_to_string(dir.join("actions.ron")).unwrap();
    assert!(written.contains("name: \"walk_left\""), "{written}");
}

#[test]
fn the_search_filters_rows_and_moves_to_the_page_that_has_them() {
    let (mut e, _dir) = editor();
    open_settings(&mut e);
    let s = settings(&e);
    let rows = s.shell.rows.clone();
    let shown = |e: &Editor, words: &str| {
        let r = rows.iter().find(|r| r.words.starts_with(words)).unwrap();
        e.tree.get(r.row).unwrap().visible()
    };
    assert!(shown(&e, "name") && shown(&e, "sharp pixels"));
    set(&mut e, s.shell.search, "pixel");
    let mut sp = settings(&e);
    sp.shell.filter(&mut e.tree, "pixel");
    assert!(shown(&e, "sharp pixels"));
    assert!(!shown(&e, "name"), "Name has no pixel");
    sp.shell.filter(&mut e.tree, "");
    assert!(shown(&e, "name"));
}

#[test]
fn the_title_icon_sits_in_the_middle_of_its_tile() {
    let (mut e, _dir) = editor();
    open_settings(&mut e);
    settle(&mut e);
    let icon = settings(&e).shell.title_icon;
    let tile = e.tree.parent(icon).unwrap();
    let tile = e
        .tree
        .get_as::<ember_ui::prelude::Panel>(tile)
        .unwrap()
        .rect();
    let b = e.tree.get_as::<Button>(icon).unwrap();
    assert_eq!(b.rect(), tile);
    assert_eq!(b.align, ember_ui::prelude::Alignment::Center);
}

// --- The dialog's layout (v0.4 dialogs round) ---------------------------

fn panel_rect(e: &Editor, id: NodeId) -> Rect {
    e.tree.get_as::<Panel>(id).unwrap().rect()
}

fn setting_row<'a>(e: &'a Editor, s: &SettingsPanel, words: &str) -> &'a SettingRow {
    let id = s
        .shell
        .rows
        .iter()
        .find(|r| r.words.starts_with(words))
        .unwrap()
        .row;
    e.tree.get_as::<SettingRow>(id).unwrap()
}

#[test]
fn the_dialog_grows_with_the_window_within_its_bounds() {
    let mut widths = Vec::new();
    for (w, h) in [
        (760.0, 480.0),
        (1100.0, 700.0),
        (1130.0, 760.0),
        (1800.0, 1100.0),
    ] {
        let (mut e, _dir) = editor_sized(w, h);
        open_settings(&mut e);
        settle(&mut e);
        let s = settings(&e);
        let card = panel_rect(&e, s.shell.card);
        assert_eq!(card, Shell::rect_for(Vec2::new(w, h)), "{w}×{h}");
        // Centred.
        assert_eq!(card.x, ((w - card.w) / 2.0).round());
        assert_eq!(card.y, ((h - card.h) / 2.0).round());
        assert!(card.w >= MIN_SIZE.x && card.w <= MAX_SIZE.x);
        assert!(card.h >= MIN_SIZE.y && card.h <= MAX_SIZE.y);
        // The page fills it: the scroll area runs from the header to
        // the footer.
        let scroll = e
            .tree
            .get_as::<ScrollContainer>(s.shell.scroll)
            .unwrap()
            .rect();
        assert_eq!(scroll.x + scroll.w, card.x + card.w);
        widths.push(card.w);
    }
    assert!(widths.windows(2).all(|p| p[0] < p[1]), "{widths:?}");
    assert_eq!(widths[1], 1100.0 - 2.0 * MARGIN);
}

#[test]
fn cards_span_the_page_with_the_same_margins_scrolled_or_not() {
    let (mut e, _dir) = editor();
    open_settings(&mut e);
    settle(&mut e);
    let s = settings(&e);
    let dialog = panel_rect(&e, s.shell.card);
    let scroll = e.tree.get_as::<ScrollContainer>(s.shell.scroll).unwrap();
    assert!(scroll.max_scroll() > 0.0, "General scrolls");
    assert!(scroll.thumb().is_some());
    let general: Vec<Rect> = s
        .shell
        .rows
        .iter()
        .filter(|r| r.page == 0)
        .map(|r| panel_rect(&e, r.card))
        .collect();
    let right = dialog.x + dialog.w - PAGE_PAD;
    for card in &general {
        assert_eq!(card.x + card.w, right, "a card reaches the margin");
        assert_eq!(card.w, Shell::content_width(dialog.w));
    }
    // Input map does not scroll: its table has the same edges.
    let tab = s.input_tab;
    click(&mut e, tab);
    settle(&mut e);
    let scroll = e.tree.get_as::<ScrollContainer>(s.shell.scroll).unwrap();
    assert_eq!(scroll.max_scroll(), 0.0, "Input map fits");
    let table = e.tree.parent(e.tree.parent(s.list).unwrap()).unwrap();
    let table = panel_rect(&e, table);
    assert_eq!((table.x, table.w), (general[0].x, general[0].w));
}

#[test]
fn a_row_s_words_take_all_the_room_its_control_leaves() {
    let (mut e, _dir) = editor();
    open_settings(&mut e);
    settle(&mut e);
    let s = settings(&e);
    // A field: right-aligned, a field's width.
    let row = setting_row(&e, &s, "name").rect();
    let field = e.tree.get_as::<TextInput>(s.fields.name).unwrap().rect();
    assert_eq!(field.x + field.w, row.x + row.w - PAD_X);
    assert_eq!(field.w, FIELD_W);
    assert_eq!(
        SettingRow::text_width(row.w, field.w),
        field.x - GAP - (row.x + PAD_X),
        "the words reach the control's gap"
    );
    // A switch: right-aligned at its own width.
    let row = setting_row(&e, &s, "resizable").rect();
    let switch = e.tree.get_as::<Switch>(s.fields.resizable).unwrap().rect();
    assert_eq!(switch.x + switch.w, row.x + row.w - PAD_X);
    assert_eq!(switch.w, ember_ui::widgets::SWITCH_SIZE.x);
    // The window's and the canvas's size fields line up with the
    // text fields above them.
    let width = e.tree.get_as::<TextInput>(s.fields.width).unwrap().rect();
    assert_eq!(width.x, field.x);
}

/// The rows of the General page, top to bottom, in order: none overlaps
/// the next, and each is as tall as its words or its control.
fn rows_fit_their_words(e: &Editor, s: &SettingsPanel) {
    let r = MockRenderer::new();
    let measure = |t: &str, size: f32| r.measure_line(None, t, size);
    let theme = ember_editor::app::style::theme();
    let hint = theme.text_style(DESCRIPTION_ROLE).0;
    let title_size = theme.text_style(TITLE_ROLE).0;
    for sr in s.shell.rows.iter().filter(|r| r.page == 0) {
        let row = e.tree.get_as::<SettingRow>(sr.row).unwrap();
        let rect = row.rect();
        let control = e.tree.children(sr.row)[0];
        let control = e.tree.get_as::<HBox>(control).unwrap().rect();
        let space = measure("a a", hint).width - measure("aa", hint).width;
        let max = SettingRow::text_width(rect.w, control.w);
        let lines = SettingRow::lines(&row.description, max, space, |w| measure(w, hint).width);
        for l in &lines {
            assert!(
                measure(l, hint).width <= max || !l.contains(' '),
                "{l:?} fits {max}"
            );
        }
        let title = measure(&row.title, title_size).height;
        let words = if lines.is_empty() {
            title
        } else {
            title + DESC_GAP + lines.len() as f32 * LINE_H
        };
        assert_eq!(rect.h, words.max(control.h) + 2.0 * PAD_Y, "{}", row.title);
    }
}

#[test]
fn descriptions_wrap_to_the_room_and_the_rows_grow_to_fit() {
    let height = |w: f32, h: f32| {
        let (mut e, _dir) = editor_sized(w, h);
        open_settings(&mut e);
        settle(&mut e);
        let s = settings(&e);
        rows_fit_their_words(&e, &s);
        setting_row(&e, &s, "canvas size").rect().h
    };
    let wide = height(1600.0, 900.0);
    let narrow = height(760.0, 480.0);
    assert!(
        narrow > wide,
        "fewer words a line: more lines ({narrow} > {wide})"
    );
}

#[test]
fn the_cross_closes_project_settings() {
    let (mut e, _) = editor();
    open_settings(&mut e);
    let close = settings(&e).shell.close;
    let b = e.tree.get_as::<Button>(close).unwrap();
    assert_eq!(b.base().tooltip, "Close (Esc)");
    // At the header's top right.
    let card = e
        .tree
        .get_as::<Panel>(settings(&e).shell.card)
        .unwrap()
        .rect();
    let r = rect_of(&e, close);
    assert!(r.x + r.w > card.x + card.w - PAGE_PAD, "{r:?} in {card:?}");
    click(&mut e, close);
    assert!(!settings(&e).is_open(&e.tree));
}

#[test]
fn the_canvas_growth_limit_saves_and_clears() {
    let (mut e, dir) = editor();
    open_settings(&mut e);
    let f = settings(&e).fields;
    let save = settings(&e).save;
    set(&mut e, f.max_w, "830");
    click(&mut e, save);
    assert!(settings(&e).is_open(&e.tree), "a width alone is refused");
    assert!(
        app(&e)
            .settings
            .as_ref()
            .unwrap()
            .note
            .contains("Grow up to, height"),
        "{:?}",
        app(&e).settings
    );
    set(&mut e, f.max_h, "1280");
    click(&mut e, save);
    assert!(!settings(&e).is_open(&e.tree), "{:?}", app(&e).settings);
    let written = std::fs::read_to_string(dir.join("game.eproject")).unwrap();
    assert_eq!(
        ember_assets::project::Project::from_ron(&written)
            .unwrap()
            .window
            .max_canvas,
        Some((830, 1280)),
        "{written}"
    );

    open_settings(&mut e);
    let text = |e: &Editor, id| e.tree.get_as::<TextInput>(id).unwrap().text().to_string();
    assert_eq!(text(&e, f.max_w), "830", "opens on the saved limit");
    set(&mut e, f.max_w, "");
    set(&mut e, f.max_h, "");
    click(&mut e, save);
    let written = std::fs::read_to_string(dir.join("game.eproject")).unwrap();
    assert_eq!(
        ember_assets::project::Project::from_ron(&written)
            .unwrap()
            .window
            .max_canvas,
        None,
        "{written}"
    );
}
