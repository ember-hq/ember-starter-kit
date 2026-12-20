//! E2 (ADR-072) in the editor window, headless: the Project tab lists
//! a game made from the Platformer template, creates, renames and
//! deletes files from its bar, its row menus and its keys (names typed
//! in place, v0.4 D7), filters the list, previews an image in its card,
//! imports one, and takes a scene or an image dragged onto the preview.

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::app::{
    DockTab, EditorApp, EditorLayout, InlineEdit, NewKind, Outline, ProjectTab, UnsavedAlert,
    build_app_tree, panel, preview_camera,
};
use ember_editor::project::{NewGame, TEMPLATES, open_project};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-project-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// One trash folder for every test of this binary, set once: the
/// variable is process-wide, so two values would race.
fn trash() -> PathBuf {
    static TRASH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    TRASH
        .get_or_init(|| {
            let dir = temp("trash");
            // SAFETY: set once, before any test of this binary reads it.
            unsafe { std::env::set_var("EMBER_TRASH_DIR", &dir) };
            dir
        })
        .clone()
}

/// A Platformer game in a temp folder, open in the editor; deleted files
/// go to a temp trash.
fn editor() -> (Editor, PathBuf, PathBuf) {
    editor_with(|_| {})
}

/// [`editor`], `more` adding files to the game before it opens.
fn editor_with(more: impl FnOnce(&Path)) -> (Editor, PathBuf, PathBuf) {
    let home = temp("game");
    let trash = trash();
    let mut g = NewGame::new(&home);
    g.name = "Dock".into();
    g.slug = "dock".into();
    g.template = TEMPLATES.iter().position(|t| t.id == "platformer").unwrap();
    let dir = g.create().unwrap();
    more(&dir);
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    let opened = open_project(&dir, Arc::new(classes)).unwrap();
    let mut e = SceneLoop::new(
        build_app_tree(opened.app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    idle(&mut e);
    idle(&mut e);
    (e, dir, trash)
}

fn step(e: &mut Editor, input: Input) -> bool {
    e.set_input(input);
    let running = e.process(1.0 / 60.0);
    e.draw();
    running
}

fn idle(e: &mut Editor) -> bool {
    step(e, Input::default())
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn tab(e: &Editor) -> ProjectTab {
    panel::<Outline>(&e.tree).unwrap().project.clone()
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        ..Input::default()
    }
}

/// The middle of a button, a field or a row.
#[track_caller]
fn centre(e: &Editor, id: NodeId) -> Vec2 {
    let r = if let Some(b) = e.tree.get_as::<Button>(id) {
        b.rect()
    } else if let Some(f) = e.tree.get_as::<TextInput>(id) {
        f.rect()
    } else {
        e.tree
            .get_as::<Panel>(id)
            .expect("a button or a row")
            .rect()
    };
    assert!(r.w > 0.0 && r.h > 0.0, "laid out");
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[track_caller]
fn click(e: &mut Editor, id: NodeId) {
    let pos = centre(e, id);
    step(e, mouse(pos, true, true, false));
    step(e, mouse(pos, false, false, true));
    idle(e);
    idle(e);
}

#[track_caller]
fn row(e: &Editor, rel: &str) -> NodeId {
    tab(e).row(rel).unwrap_or_else(|| panic!("no row {rel}"))
}

fn rels(e: &Editor) -> Vec<String> {
    tab(e).rels()
}

/// Right-click the row of `rel`: its menu's items, as `(words, key)`.
#[track_caller]
fn menu(e: &mut Editor, rel: &str) -> Vec<(String, String)> {
    let pos = centre(e, row(e, rel));
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_right_pressed: true,
            mouse_right_down: true,
            ..Input::default()
        },
    );
    step(
        e,
        Input {
            mouse_pos: pos,
            mouse_right_released: true,
            ..Input::default()
        },
    );
    idle(e);
    let t = tab(e);
    assert!(t.menu_open(&e.tree), "the menu of {rel} shows");
    assert_eq!(t.menu_for.as_deref(), Some(rel));
    assert_eq!(t.menu_items.len(), t.menu.rows().len());
    menu_buttons(&t)
        .into_iter()
        .map(|id| {
            let b = e.tree.get_as::<Button>(id).unwrap();
            (b.text.clone(), b.hint.clone())
        })
        .collect()
}

/// The open menu's item rows (not its separators).
fn menu_buttons(t: &ProjectTab) -> Vec<NodeId> {
    t.menu
        .rows()
        .into_iter()
        .zip(&t.menu_items)
        .filter(|(_, a)| a.is_some())
        .map(|(id, _)| id)
        .collect()
}

/// Right-click the row of `rel` and pick `item` in its menu.
#[track_caller]
fn choose(e: &mut Editor, rel: &str, item: &str) {
    let items = menu(e, rel);
    let t = tab(e);
    let at = items
        .iter()
        .position(|(text, _)| text == item)
        .unwrap_or_else(|| panic!("no {item} in {items:?}"));
    let id = menu_buttons(&t)[at];
    click(e, id);
    assert!(!tab(e).menu_open(&e.tree), "picking closes the menu");
}

/// Press `keys` (held together); `false` if the editor quit.
fn press(e: &mut Editor, keys: &[Key]) -> bool {
    let running = step(
        e,
        Input {
            keys_pressed: keys.to_vec(),
            keys_down: keys.to_vec(),
            ..Input::default()
        },
    );
    idle(e) && idle(e) && running
}

fn alert_open(e: &Editor) -> bool {
    panel::<UnsavedAlert>(&e.tree).unwrap().is_open(&e.tree)
}

/// The alert's title and message, joined.
fn alert_text(e: &Editor) -> String {
    let a = panel::<UnsavedAlert>(&e.tree).unwrap().alert.clone();
    std::iter::once(a.title)
        .chain(a.lines.iter().copied())
        .map(|l| e.tree.get_as::<Label>(l).unwrap().text.clone())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Answer the alert with its main button.
fn confirm(e: &mut Editor) {
    let b = panel::<UnsavedAlert>(&e.tree).unwrap().alert.primary;
    click(e, b);
}

fn show_project(e: &mut Editor) {
    let b = panel::<Outline>(&e.tree).unwrap().project_tab;
    click(e, b);
    assert_eq!(panel::<Outline>(&e.tree).unwrap().tab, DockTab::Project);
}

/// Type `text` in the name field typed in place and press Enter.
#[track_caller]
fn answer(e: &mut Editor, text: &str) {
    let field = tab(e).edit_field.expect("a name typed in place");
    e.tree
        .get_as_mut::<TextInput>(field)
        .unwrap()
        .set_text(text);
    step(
        e,
        Input {
            keys_pressed: vec![Key::Enter],
            keys_down: vec![Key::Enter],
            ..Input::default()
        },
    );
    idle(e);
    idle(e);
}

fn label(e: &Editor, id: NodeId) -> String {
    e.tree.get_as::<Label>(id).unwrap().text.clone()
}

fn opened(e: &Editor) -> Option<String> {
    app(e).current_scene()
}

#[test]
fn the_tab_lists_the_game_and_creates_renames_and_deletes() {
    let (mut e, dir, trash) = editor();
    show_project(&mut e);
    assert_eq!(
        rels(&e),
        [
            "scenes",
            "scenes/main.escene",
            "scripts",
            "scripts/player.luau",
            "tiles",
            "tiles/ground.etileset",
            "actions.ron",
            "game.eproject",
        ]
    );
    // The open scene says so; names and extensions are apart.
    let main = tab(&e).row_texts(&e.tree, "scenes/main.escene");
    assert_eq!(main, ["main", ".escene", "open"]);
    // Nothing selected: no card.
    let card = tab(&e).card.panel;
    assert!(!e.tree.get(card).unwrap().visible());

    // Select: the card; folders open and close.
    let r = row(&e, "scripts/player.luau");
    click(&mut e, r);
    let t = tab(&e);
    assert_eq!(t.selected.as_deref(), Some("scripts/player.luau"));
    assert!(e.tree.get(card).unwrap().visible());
    assert_eq!(label(&e, t.card.title), "player.luau");
    assert_eq!(label(&e, t.card.path), "scripts/player.luau");
    assert_eq!(button_text(&e, t.card.primary), "Open");
    let r = row(&e, "tiles");
    click(&mut e, r);
    assert!(!rels(&e).contains(&"tiles/ground.etileset".to_string()));
    let r = row(&e, "tiles");
    click(&mut e, r);
    assert!(rels(&e).contains(&"tiles/ground.etileset".to_string()));

    // New scene beside the selected file: the name typed in a new row
    // in its folder; created and opened.
    let r = row(&e, "scenes/main.escene");
    click(&mut e, r);
    let b = tab(&e).new_scene;
    click(&mut e, b);
    assert_eq!(
        tab(&e).edit,
        Some(InlineEdit::New {
            kind: NewKind::Scene,
            folder: "scenes".into()
        })
    );
    let edit_row = tab(&e).edit_row.unwrap();
    let at = |rel: &str| e.tree.get_as::<Panel>(row(&e, rel)).unwrap().rect().y;
    let new_y = e.tree.get_as::<HBox>(edit_row).map(|h| h.rect().y);
    assert!(
        new_y.is_none_or(|y| y > at("scenes") && y < at("scripts")),
        "the new row is in scenes"
    );
    answer(&mut e, "arena");
    assert!(dir.join("scenes/arena.escene").is_file());
    assert_eq!(opened(&e).as_deref(), Some("scenes/arena.escene"));
    assert_eq!(app(&e).doc.outline()[0].name, "Arena");
    assert_eq!(tab(&e).selected.as_deref(), Some("scenes/arena.escene"));
    assert!(tab(&e).edit.is_none());

    // Rename a tile set from its menu, in place: the main scene's
    // reference follows it.
    show_project(&mut e);
    choose(&mut e, "tiles/ground.etileset", "Rename…");
    assert_eq!(
        tab(&e).edit,
        Some(InlineEdit::Rename("tiles/ground.etileset".into()))
    );
    assert_eq!(
        e.tree
            .get_as::<TextInput>(tab(&e).edit_field.unwrap())
            .unwrap()
            .text(),
        "ground.etileset"
    );
    answer(&mut e, "floor.etileset");
    assert!(dir.join("tiles/floor.etileset").is_file());
    let main = std::fs::read_to_string(dir.join("scenes/main.escene")).unwrap();
    assert!(main.contains("String(\"tiles/floor.etileset\")"), "{main}");
    assert_eq!(
        app(&e).status,
        "Moved tiles/ground.etileset to tiles/floor.etileset (1 file updated)"
    );

    // A double click on a scene opens it; it reads the new path.
    let r = row(&e, "scenes/main.escene");
    let pos = centre(&e, r);
    for _ in 0..2 {
        step(&mut e, mouse(pos, true, true, false));
        step(&mut e, mouse(pos, false, false, true));
    }
    idle(&mut e);
    idle(&mut e);
    assert_eq!(opened(&e).as_deref(), Some("scenes/main.escene"));
    let ground = app(&e).doc.find("Ground").unwrap();
    assert_eq!(
        app(&e).doc.property_text(ground, "tile_set").unwrap(),
        "tiles/floor.etileset"
    );
    // Opening shows the scene's node tree; come back to the files.
    assert_eq!(panel::<Outline>(&e.tree).unwrap().tab, DockTab::Scene);
    show_project(&mut e);

    // With unsaved changes, renaming waits for a save. F2 renames the
    // selected file once the list was clicked.
    let root = e.tree.root().unwrap();
    let doc_root = app(&e).doc.root();
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .doc
        .rename_node(doc_root, "Changed")
        .unwrap();
    let r = row(&e, "scripts/player.luau");
    click(&mut e, r);
    press(&mut e, &[Key::F2]);
    assert_eq!(
        tab(&e).edit,
        Some(InlineEdit::Rename("scripts/player.luau".into()))
    );
    assert_eq!(app(&e).doc.root(), doc_root, "F2 renamed no node");
    answer(&mut e, "scripts/hero.luau");
    assert!(
        app(&e).status.starts_with("Save the scene first"),
        "{}",
        app(&e).status
    );
    assert!(dir.join("scripts/player.luau").is_file());
    let save = Input {
        keys_pressed: vec![Key::S],
        keys_down: vec![Key::LeftControl, Key::S],
        ..Input::default()
    };
    step(&mut e, save);
    idle(&mut e);

    // Move to Trash asks, names who uses it, and moves it there.
    choose(&mut e, "scripts/player.luau", "Move to Trash");
    assert!(alert_open(&e));
    assert_eq!(
        alert_text(&e),
        "Move player.luau to the Trash? scenes/main.escene uses it. \
         You can take it back from the Trash."
    );
    assert!(dir.join("scripts/player.luau").is_file(), "only asked");
    confirm(&mut e);
    assert!(!alert_open(&e));
    assert!(!dir.join("scripts/player.luau").exists());
    assert!(trash.join("player.luau").is_file());
    assert_eq!(
        app(&e).status,
        "Moved scripts/player.luau to the trash; 1 file still uses it"
    );
    assert!(!rels(&e).contains(&"scripts/player.luau".to_string()));
    assert_eq!(
        panel::<Outline>(&e.tree).unwrap().tab,
        DockTab::Project,
        "reopening the scene that used it keeps the files showing"
    );

    // The open scene cannot be deleted; Backspace asks too.
    let r = row(&e, "scenes/main.escene");
    click(&mut e, r);
    let nodes = app(&e).doc.outline().len();
    press(&mut e, &[Key::Backspace]);
    assert!(alert_open(&e));
    assert_eq!(app(&e).doc.outline().len(), nodes, "no node deleted");
    confirm(&mut e);
    assert!(dir.join("scenes/main.escene").is_file());
    assert!(app(&e).status.contains("is open"), "{}", app(&e).status);

    // Escape cancels a new row and makes nothing.
    let b = tab(&e).new_folder;
    click(&mut e, b);
    assert!(tab(&e).edit.is_some());
    let field = tab(&e).edit_field.unwrap();
    e.tree
        .get_as_mut::<TextInput>(field)
        .unwrap()
        .set_text("unused");
    assert!(press(&mut e, &[Key::Escape]), "Escape there is no quit");
    assert!(tab(&e).edit.is_none());
    assert!(!dir.join("scenes/unused").exists());
    assert!(!alert_open(&e));
}

#[test]
fn each_kind_has_its_own_menu() {
    let (mut e, dir, _) = editor();
    std::fs::write(dir.join("scenes/blip.wav"), tone_wav()).unwrap();
    std::fs::copy(fixture_png(), dir.join("scenes/pixel.png")).unwrap();
    show_project(&mut e);
    // Closed and opened again, the folder lists them.
    for _ in 0..2 {
        let r = row(&e, "scenes");
        click(&mut e, r);
    }
    let words =
        |items: &[(String, String)]| items.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>();
    let reveal = ember_editor::app::project_tab::reveal_text();
    let cmd_d = ember_editor::app::style::command_key("D");
    // The open scene: F6 plays it; keys shown where the list has them.
    let items = menu(&mut e, "scenes/main.escene");
    assert_eq!(
        items,
        [
            ("Open", "Enter"),
            ("Place in scene", ""),
            ("Play this scene", "F6"),
            ("Rename…", "F2"),
            ("Duplicate", cmd_d.as_str()),
            ("Copy path", ""),
            (reveal, ""),
            ("Move to Trash", "Del"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
    );
    assert!(press(&mut e, &[Key::Escape]), "Escape closes the menu");
    assert!(!tab(&e).menu_open(&e.tree));
    assert!(!alert_open(&e));
    // The card's ⋯ opens the same menu above it; again closes it.
    let more = tab(&e).card.more;
    click(&mut e, more);
    let t = tab(&e);
    assert!(t.menu_open(&e.tree));
    assert_eq!(t.menu_for.as_deref(), Some("scenes/main.escene"));
    let (m, b) = (
        t.menu.rect(&e.tree).unwrap(),
        e.tree.get_as::<Button>(more).unwrap().rect(),
    );
    assert!(m.y + m.h <= b.y, "above the ⋯: {m:?} {b:?}");
    // Right edges lined up, unless that would push it out at the left.
    let lined_up = (m.x + m.w - (b.x + b.w)).abs() < 0.5;
    assert!(lined_up || m.x <= 4.0, "{m:?} {b:?}");
    assert!(
        e.tree.get_as::<Button>(more).unwrap().selected,
        "shown open"
    );
    // The delete item reads in red.
    let delete = *menu_buttons(&t).last().unwrap();
    let red = ember_editor::app::style::palette().error;
    assert_eq!(
        e.tree.get_as::<Button>(delete).unwrap().text_color,
        Some(red)
    );
    click(&mut e, more);
    assert!(!tab(&e).menu_open(&e.tree), "the ⋯ again closes it");
    // A folder makes things in it; nothing to open or duplicate.
    assert_eq!(
        words(&menu(&mut e, "scenes")),
        [
            "New scene",
            "New script",
            "New folder",
            "Import…",
            "Convert WAVs to OGG",
            "Rename…",
            "Copy path",
            reveal,
            "Move to Trash"
        ]
    );
    press(&mut e, &[Key::Escape]);
    // An image: place it, its filter.
    assert_eq!(
        words(&menu(&mut e, "scenes/pixel.png"))[..2],
        ["Place in scene", "Smooth when scaled (Linear)"]
    );
    press(&mut e, &[Key::Escape]);
    // A sound: play, place, loop, convert.
    assert_eq!(
        words(&menu(&mut e, "scenes/blip.wav"))[..4],
        ["Play", "Place in scene", "Loop", "Convert to OGG"]
    );
    press(&mut e, &[Key::Escape]);
    // The project file: its settings.
    assert_eq!(
        words(&menu(&mut e, "game.eproject"))[0],
        "Project Settings…"
    );
    press(&mut e, &[Key::Escape]);

    // Copy path puts the path on the clipboard.
    choose(&mut e, "scenes/main.escene", "Copy path");
    assert_eq!(app(&e).status, "Copied the path scenes/main.escene");
    // Duplicate makes a copy beside it, selected; ⌘D (Ctrl+D) too.
    choose(&mut e, "scripts/player.luau", "Duplicate");
    assert!(dir.join("scripts/player_copy.luau").is_file());
    assert_eq!(
        tab(&e).selected.as_deref(),
        Some("scripts/player_copy.luau")
    );
    let r = row(&e, "scripts/player.luau");
    click(&mut e, r);
    let nodes = app(&e).doc.outline().len();
    press(&mut e, &[Key::LeftControl, Key::D]);
    assert!(dir.join("scripts/player_copy2.luau").is_file());
    assert_eq!(app(&e).doc.outline().len(), nodes, "no node duplicated");
    // A new script from a folder's menu goes in that folder.
    choose(&mut e, "tiles", "New script");
    assert_eq!(
        tab(&e).edit,
        Some(InlineEdit::New {
            kind: NewKind::Script,
            folder: "tiles".into()
        })
    );
    answer(&mut e, "spin");
    assert!(dir.join("tiles/spin.luau").is_file());
}

/// The rows of a big game have widgets only near the view (v0.5);
/// scrolling gives the others theirs, and the list is as tall as all.
#[test]
fn a_big_list_makes_widgets_only_near_the_view() {
    let (mut e, _dir, _) = editor_with(|dir| {
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        for i in 0..800 {
            std::fs::write(data.join(format!("d{i:03}.ron")), "()\n").unwrap();
        }
    });
    show_project(&mut e);
    let all = rels(&e);
    assert!(all.len() > 800, "every file is listed: {}", all.len());
    let (first, last) = (all[0].clone(), all.last().unwrap().clone());
    assert!(tab(&e).row(&first).is_some());
    assert!(tab(&e).row(&last).is_none(), "no widgets far below");
    let list = tab(&e).list;
    assert!(e.tree.children(list).len() < 200);
    let scroll = tab(&e).scroll;
    let height = e.tree.get_as::<VBox>(list).unwrap().rect().h;
    assert!(height >= all.len() as f32 * 20.0, "as tall as every row");
    // To the bottom: the last rows get theirs, in view.
    e.tree
        .get_as_mut::<ScrollContainer>(scroll)
        .unwrap()
        .set_scroll(1.0e6);
    idle(&mut e);
    idle(&mut e);
    let r = row(&e, &last);
    let view = e.tree.get_as::<ScrollContainer>(scroll).unwrap().rect();
    let rect = e.tree.get_as::<Panel>(r).unwrap().rect();
    assert!(
        rect.y >= view.y - 1.0 && rect.y + rect.h <= view.y + view.h + 1.0,
        "{rect:?} in {view:?}"
    );
    assert!(tab(&e).row(&first).is_none());
    assert_eq!(rels(&e), all, "the same rows");
    // And back to the top.
    e.tree
        .get_as_mut::<ScrollContainer>(scroll)
        .unwrap()
        .set_scroll(0.0);
    idle(&mut e);
    idle(&mut e);
    assert!(tab(&e).row(&first).is_some());
    assert!(tab(&e).row(&last).is_none());
}

#[test]
fn the_filter_and_the_keys_walk_the_list() {
    let (mut e, _dir, _) = editor();
    show_project(&mut e);
    // The filter keeps the matches and their folders, the match lit.
    let field = tab(&e).filter_field;
    click(&mut e, field);
    step(
        &mut e,
        Input {
            chars_typed: "pla".chars().collect(),
            ..Input::default()
        },
    );
    idle(&mut e);
    assert_eq!(tab(&e).filter, "pla");
    assert_eq!(rels(&e), ["scripts", "scripts/player.luau"]);
    assert_eq!(
        tab(&e).row_texts(&e.tree, "scripts/player.luau"),
        ["pla", "yer", ".luau"]
    );
    // Escape clears it, and quits nothing.
    assert!(press(&mut e, &[Key::Escape]));
    assert_eq!(tab(&e).filter, "");
    assert_eq!(rels(&e).len(), 8);
    assert!(!alert_open(&e));

    // The keys, once the list was clicked: ↓ selects the next row, ←
    // closes a folder (then goes up to it), → opens it, Enter opens.
    for _ in 0..2 {
        // Closes it, then opens it again (the rows are made anew).
        let r = row(&e, "scenes");
        click(&mut e, r);
    }
    assert_eq!(tab(&e).selected.as_deref(), Some("scenes"));
    let node = app(&e).selected;
    press(&mut e, &[Key::Down]);
    assert_eq!(tab(&e).selected.as_deref(), Some("scenes/main.escene"));
    assert_eq!(app(&e).selected, node, "the scene's selection stays");
    press(&mut e, &[Key::Down]);
    press(&mut e, &[Key::Down]);
    assert_eq!(tab(&e).selected.as_deref(), Some("scripts/player.luau"));
    press(&mut e, &[Key::Left]);
    assert_eq!(tab(&e).selected.as_deref(), Some("scripts"));
    press(&mut e, &[Key::Left]);
    assert!(!rels(&e).contains(&"scripts/player.luau".to_string()));
    press(&mut e, &[Key::Right]);
    assert!(rels(&e).contains(&"scripts/player.luau".to_string()));
    press(&mut e, &[Key::Up]);
    assert_eq!(tab(&e).selected.as_deref(), Some("scenes/main.escene"));
    press(&mut e, &[Key::Enter]);
    assert_eq!(opened(&e).as_deref(), Some("scenes/main.escene"));
}

fn fixture_png() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/pixel.png")
}

/// Press on `from`, move to `to` with the button held, release there.
fn drag(e: &mut Editor, from: Vec2, to: Vec2) {
    step(e, mouse(from, true, true, false));
    step(e, mouse((from + to) / 2.0, false, true, false));
    step(e, mouse(to, false, true, false));
    step(e, mouse(to, false, false, true));
    idle(e);
    idle(e);
}

#[test]
fn import_preview_and_drop_an_image_and_a_scene() {
    let (mut e, dir, _) = editor();
    show_project(&mut e);
    // Import into the root (nothing selected).
    let b = tab(&e).import;
    click(&mut e, b);
    assert_eq!(
        tab(&e).edit,
        Some(InlineEdit::New {
            kind: NewKind::Import,
            folder: String::new()
        })
    );
    answer(&mut e, &fixture_png().display().to_string());
    assert!(dir.join("pixel.png").is_file());
    assert_eq!(app(&e).status, "Imported pixel.png");
    assert_eq!(tab(&e).selected.as_deref(), Some("pixel.png"));

    // Selecting it previews it in the card, its size in the row too.
    let r = row(&e, "pixel.png");
    click(&mut e, r);
    let t = tab(&e);
    assert!(t.image.is_some(), "an Image under the tree");
    assert!(
        label(&e, t.card.meta).starts_with("2 × 2 · "),
        "{}",
        label(&e, t.card.meta)
    );
    assert_eq!(
        t.row_texts(&e.tree, "pixel.png"),
        ["pixel", ".png", "2 × 2"]
    );
    assert_eq!(button_text(&e, t.card.primary), "Place in scene");

    // Drag it onto the preview: a Sprite at the drop point, one undo.
    let layout = EditorLayout::new(Vec2::new(1100.0, 700.0));
    let p = layout.preview();
    let at = Vec2::new(p.x + p.w * 0.5, p.y + p.h * 0.5);
    let before = app(&e).doc.outline().len();
    let from = centre(&e, row(&e, "pixel.png"));
    drag(&mut e, from, at);
    let doc = &app(&e).doc;
    assert_eq!(doc.outline().len(), before + 1);
    let sprite = app(&e).selected.unwrap();
    assert_eq!(doc.tree().get(sprite).unwrap().name(), "Pixel");
    assert_eq!(doc.property_text(sprite, "texture").unwrap(), "pixel.png");
    let world = preview_camera(app(&e).viewport, &layout)
        .screen_to_world(at)
        .round();
    assert_eq!(
        doc.property_text(sprite, "position").unwrap(),
        format!("{:.1}, {:.1}", world.x, world.y)
    );
    assert_eq!(app(&e).status, "Added pixel.png (Ctrl+Z to undo)");
    assert!(app(&e).dragging.is_none());

    // A scene dropped there becomes an instance.
    std::fs::write(
        dir.join("scenes/coin.escene"),
        "(format: 1, uid: \"uid://coin\", nodes: [(name: \"Coin\", class: \"Node2D\")])",
    )
    .unwrap();
    let r = row(&e, "scenes");
    click(&mut e, r);
    let r = row(&e, "scenes");
    click(&mut e, r);
    let from = centre(&e, row(&e, "scenes/coin.escene"));
    drag(&mut e, from, at + Vec2::new(40.0, 0.0));
    let placed = app(&e).selected.unwrap();
    assert_eq!(app(&e).doc.instance_of(placed), Some("scenes/coin.escene"));

    // A drop outside the preview does nothing.
    let n = app(&e).doc.outline().len();
    let from = centre(&e, row(&e, "pixel.png"));
    drag(&mut e, from, Vec2::new(5.0, 5.0));
    assert_eq!(app(&e).doc.outline().len(), n);
    assert!(app(&e).dragging.is_none());
}

/// A 0.2 s tone as a WAV file.
fn tone_wav() -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 22_050,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
    for i in 0..4410 {
        w.write_sample(((i as f32 * 0.06).sin() * 9000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
    out.into_inner()
}

fn button_text(e: &Editor, id: NodeId) -> String {
    e.tree.get_as::<Button>(id).unwrap().text.clone()
}

#[test]
fn import_settings_drops_and_wav_to_ogg_in_the_dock() {
    let (mut e, dir, _) = editor();
    let outside = temp("sounds");
    std::fs::create_dir_all(outside.join("sfx")).unwrap();
    std::fs::write(outside.join("sfx/coin.wav"), tone_wav()).unwrap();
    std::fs::write(
        dir.join("scripts/coin.luau"),
        "function ready(self)\n  sound.play(\"sfx/coin.wav\")\nend\n",
    )
    .unwrap();
    show_project(&mut e);
    // Nothing selected, then pixel.png: both go to the root.
    for source in [fixture_png(), outside.join("sfx")] {
        let b = tab(&e).import;
        click(&mut e, b);
        answer(&mut e, &source.display().to_string());
    }
    assert!(
        app(&e)
            .status
            .ends_with("(→ OGG makes a WAV about ten times smaller)"),
        "{}",
        app(&e).status
    );
    assert!(dir.join("sfx/coin.wav").is_file() && dir.join("pixel.png").is_file());

    // An image: sharp by default; its menu switches it.
    let r = row(&e, "pixel.png");
    click(&mut e, r);
    let t = tab(&e);
    assert!(label(&e, t.card.meta).ends_with("Nearest"));
    assert!(!e.tree.get(t.card.player).unwrap().visible(), "no player");
    choose(&mut e, "pixel.png", "Smooth when scaled (Linear)");
    assert!(label(&e, tab(&e).card.meta).ends_with("Linear"));
    assert_eq!(
        menu(&mut e, "pixel.png")[1].0,
        "Sharp pixels (Nearest)",
        "the menu offers the way back"
    );
    press(&mut e, &[Key::Escape]);
    let import = std::fs::read_to_string(dir.join("import.ron")).unwrap();
    assert!(import.contains("\"pixel.png\""), "{import}");
    // Dropped, it keeps its filter.
    let layout = EditorLayout::new(Vec2::new(1100.0, 700.0));
    let p = layout.preview();
    let at = Vec2::new(p.x + p.w * 0.5, p.y + p.h * 0.5);
    let from = centre(&e, row(&e, "pixel.png"));
    drag(&mut e, from, at);
    let sprite = app(&e).selected.unwrap();
    assert_eq!(
        app(&e).doc.property_text(sprite, "filter").unwrap(),
        "Linear"
    );

    // A sound: volume down twice, looping on, played at that volume.
    let r = row(&e, "sfx");
    click(&mut e, r);
    if !rels(&e).contains(&"sfx/coin.wav".to_string()) {
        let r = row(&e, "sfx");
        click(&mut e, r);
    }
    let r = row(&e, "sfx/coin.wav");
    click(&mut e, r);
    let t = tab(&e);
    assert!(e.tree.get(t.card.player).unwrap().visible());
    assert!(
        label(&e, t.card.meta).starts_with("0.2 s · 22.0 kHz · "),
        "{}",
        label(&e, t.card.meta)
    );
    assert_eq!(label(&e, t.card.volume_text), "100 %", "full at first");
    // The slider, dragged to 80 %; the loop button.
    let bar = e.tree.get_as::<ProgressBar>(t.card.volume).unwrap().rect();
    let y = bar.y + bar.h / 2.0;
    let from = Vec2::new(bar.x + bar.w, y);
    let to = Vec2::new(bar.x + bar.w * 0.79, y);
    step(&mut e, mouse(from, true, true, false));
    step(&mut e, mouse(to, false, true, false));
    step(&mut e, mouse(to, false, false, true));
    idle(&mut e);
    click(&mut e, t.card.looping);
    let t = tab(&e);
    assert_eq!(label(&e, t.card.volume_text), "80 %");
    assert!(e.tree.get_as::<Button>(t.card.looping).unwrap().selected);
    let import = std::fs::read_to_string(dir.join("import.ron")).unwrap();
    assert!(import.contains("\"sfx/coin.wav\""), "{import}");
    let b = tab(&e).card.play;
    click(&mut e, b);
    assert_eq!(app(&e).status, "Playing sfx/coin.wav");
    let volume = e.audio().calls().iter().rev().find_map(|c| match c {
        ember_servers::RecordedAudioCall::Play { volume, .. } => Some(*volume),
        _ => None,
    });
    assert!(volume.is_some_and(|v| (v - 0.8).abs() < 1e-6), "{volume:?}");
    // A looping sound dropped on the scene is a MusicPlayer.
    let from = centre(&e, row(&e, "sfx/coin.wav"));
    drag(&mut e, from, at + Vec2::new(30.0, 0.0));
    let player = app(&e)
        .selected
        .unwrap_or_else(|| panic!("{}", app(&e).status));
    let doc = &app(&e).doc;
    assert_eq!(doc.class_of(player), Some("MusicPlayer"));
    assert_eq!(doc.property_text(player, "stream").unwrap(), "sfx/coin.wav");
    assert_eq!(doc.property_text(player, "volume").unwrap(), "0.8");
    // The scene must be saved before files that use it are rewritten.
    let save = panel::<ember_editor::app::Toolbar>(&e.tree).unwrap().save;
    let pos = centre(&e, save);
    step(&mut e, mouse(pos, true, true, false));
    step(&mut e, mouse(pos, false, false, true));
    idle(&mut e);
    assert!(!app(&e).doc.is_dirty(), "{}", app(&e).status);

    // Convert to OGG: the file, the script, the scene and the settings
    // follow.
    let r = row(&e, "sfx/coin.wav");
    click(&mut e, r);
    let b = tab(&e).card.primary;
    assert_eq!(button_text(&e, b), "Convert to OGG");
    click(&mut e, b);
    let status = app(&e).status.clone();
    assert!(
        status.starts_with("Converted sfx/coin.wav to OGG:"),
        "{status}"
    );
    assert!(dir.join("sfx/coin.ogg").is_file() && !dir.join("sfx/coin.wav").exists());
    assert!(
        std::fs::read_to_string(dir.join("scripts/coin.luau"))
            .unwrap()
            .contains("\"sfx/coin.ogg\"")
    );
    assert_eq!(tab(&e).selected.as_deref(), Some("sfx/coin.ogg"));
    let t = tab(&e);
    assert_eq!(label(&e, t.card.volume_text), "80 %");
    assert!(e.tree.get_as::<Button>(t.card.looping).unwrap().selected);
    assert_eq!(
        button_text(&e, t.card.primary),
        "Place in scene",
        "an OGG has nothing to convert"
    );
    let player = app(&e)
        .doc
        .outline()
        .iter()
        .find(|r| app(&e).doc.class_of(r.id) == Some("MusicPlayer"))
        .map(|r| r.id)
        .unwrap();
    assert_eq!(
        app(&e).doc.property_text(player, "stream").unwrap(),
        "sfx/coin.ogg"
    );
}

/// The bar and the card's buttons fit the narrowest dock, measured with
/// the editor's own font.
#[test]
fn the_bar_and_the_card_fit_the_dock() {
    let (mut e, dir, _) = editor();
    std::fs::write(dir.join("scenes/blip.wav"), tone_wav()).unwrap();
    show_project(&mut e);
    for _ in 0..2 {
        let r = row(&e, "scenes");
        click(&mut e, r);
    }
    let body = include_bytes!("../assets/NotoSans-EditorSubset.ttf");
    let strong = include_bytes!("../assets/NotoSans-SemiBold-EditorSubset.ttf");
    let body = ttf_parser::Face::parse(body, 0).unwrap();
    let strong = ttf_parser::Face::parse(strong, 0).unwrap();
    let size = ember_editor::app::style::theme().font_size;
    let width = |e: &Editor, id: NodeId| {
        let b = e.tree.get_as::<Button>(id).unwrap();
        if !b.base().visible {
            return 0.0;
        }
        let face = if b.font == FontRole::Strong {
            &strong
        } else {
            &body
        };
        let units: u32 = b
            .text
            .chars()
            .map(|c| {
                let g = face.glyph_index(c).expect("in the font");
                u32::from(face.glyph_hor_advance(g).unwrap())
            })
            .sum();
        let pad = b.padding.map_or(16.0, |p| p.x);
        units as f32 * size / f32::from(face.units_per_em()) + 2.0 * pad
    };
    // Every kind's two buttons and the ⋯, in a 250 px dock.
    for rel in [
        "scenes/main.escene",
        "scripts/player.luau",
        "tiles/ground.etileset",
        "game.eproject",
        "scenes/blip.wav",
    ] {
        let r = row(&e, rel);
        click(&mut e, r);
        let c = tab(&e).card;
        let more = e.tree.get_as::<Button>(c.more).unwrap().min_size().x;
        // The card's sides, two gaps and the ⋯.
        let total = width(&e, c.primary) + width(&e, c.secondary) + 2.0 * 12.0 + 2.0 * 6.0 + more;
        assert!(total <= 250.0, "{rel}: {total} px for a 250 px dock");
    }
    // The bar's four buttons are icons beside the filter.
    let t = tab(&e);
    for b in [t.new_scene, t.new_script, t.new_folder, t.import] {
        let button = e.tree.get_as::<Button>(b).unwrap();
        assert!(button.icon.is_some_and(|i| i.only), "an icon");
        assert!(!button.base().tooltip.is_empty(), "with a tooltip");
    }
}

#[test]
fn picking_another_file_keeps_the_card_in_place_while_its_details_load() {
    let (mut e, _dir, _t) = editor();
    show_project(&mut e);
    let card = |e: &Editor| {
        let t = tab(e);
        let r = e.tree.get_as::<Panel>(t.card.panel).unwrap().rect();
        (r.y, r.h)
    };
    // A first pick settles the card.
    let first = row(&e, "scenes/main.escene");
    click(&mut e, first);
    let settled = card(&e);
    for rel in [
        "scripts/player.luau",
        "tiles/ground.etileset",
        "game.eproject",
    ] {
        let c = centre(&e, row(&e, rel));
        // The press picks the file; its size comes a frame later.
        step(&mut e, mouse(c, true, true, false));
        assert_eq!(card(&e), settled, "{rel}: the press frame");
        step(&mut e, mouse(c, false, false, true));
        assert_eq!(card(&e), settled, "{rel}: once its details came");
        assert!(!label(&e, tab(&e).card.meta).is_empty(), "{rel}");
    }
}

#[test]
fn a_dialog_keeps_the_pointer_from_the_file_list_under_it() {
    let (mut e, _game, _trash) = editor();
    show_project(&mut e);
    let rel = rels(&e).last().cloned().expect("a file to point at");
    let pos = centre(&e, row(&e, &rel));
    press(&mut e, &[Key::LeftSuper, Key::Comma]);
    assert!(app(&e).prefs.open, "Cmd+, opens Editor Settings");
    for _ in 0..3 {
        step(&mut e, mouse(pos, false, false, false));
    }
    assert_eq!(
        tab(&e).hovered,
        None,
        "a file under the dialog does not light"
    );
    step(&mut e, mouse(pos, true, true, false));
    step(&mut e, mouse(pos, false, false, true));
    assert_ne!(
        tab(&e).selected.as_deref(),
        Some(rel.as_str()),
        "nor take the click"
    );
}
