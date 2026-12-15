//! E2 (ADR-072) in the editor window, headless: the Project tab lists
//! a game made from the Platformer template, creates, renames and
//! deletes files through its prompt, previews an image, imports one,
//! and takes a scene or an image dragged onto the preview.

use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::app::{
    DockTab, EditorApp, EditorLayout, Outline, ProjectTab, build_app_tree, panel, preview_camera,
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
    let home = temp("game");
    let trash = trash();
    let mut g = NewGame::new(&home);
    g.name = "Dock".into();
    g.slug = "dock".into();
    g.template = TEMPLATES.iter().position(|t| t.id == "platformer").unwrap();
    let dir = g.create().unwrap();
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

fn centre(e: &Editor, id: NodeId) -> Vec2 {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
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
    tab(e)
        .rows
        .iter()
        .find(|(_, f)| f.rel == rel)
        .unwrap_or_else(|| panic!("no row {rel}"))
        .0
}

fn rels(e: &Editor) -> Vec<String> {
    tab(e).rows.iter().map(|(_, f)| f.rel.clone()).collect()
}

fn show_project(e: &mut Editor) {
    let b = panel::<Outline>(&e.tree).unwrap().project_tab;
    click(e, b);
    assert_eq!(panel::<Outline>(&e.tree).unwrap().tab, DockTab::Project);
}

/// Type `text` as the prompt's answer and press Enter.
fn answer(e: &mut Editor, text: &str) {
    let field = tab(e).prompt_field;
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
    assert_eq!(
        e.tree
            .get_as::<Button>(row(&e, "scenes/main.escene"))
            .unwrap()
            .hint,
        "● open"
    );

    // Select: details; folders open and close.
    let r = row(&e, "scripts/player.luau");
    click(&mut e, r);
    assert_eq!(tab(&e).selected.as_deref(), Some("scripts/player.luau"));
    assert!(label(&e, tab(&e).details).starts_with("scripts/player.luau · "));
    let r = row(&e, "tiles");
    click(&mut e, r);
    assert!(!rels(&e).contains(&"tiles/ground.etileset".to_string()));
    let r = row(&e, "tiles");
    click(&mut e, r);
    assert!(rels(&e).contains(&"tiles/ground.etileset".to_string()));

    // + Scene in the selected folder: created and opened.
    let r = row(&e, "scenes/main.escene");
    click(&mut e, r);
    let b = tab(&e).new_scene;
    click(&mut e, b);
    assert_eq!(label(&e, tab(&e).prompt_text), "New scene in scenes");
    answer(&mut e, "arena");
    assert!(dir.join("scenes/arena.escene").is_file());
    assert_eq!(opened(&e).as_deref(), Some("scenes/arena.escene"));
    assert_eq!(app(&e).doc.outline()[0].name, "Arena");
    assert_eq!(tab(&e).selected.as_deref(), Some("scenes/arena.escene"));
    assert!(tab(&e).prompt.is_none());

    // Rename a tile set: the main scene's reference follows it.
    let r = row(&e, "tiles/ground.etileset");
    click(&mut e, r);
    let b = tab(&e).rename;
    click(&mut e, b);
    assert_eq!(
        e.tree
            .get_as::<TextInput>(tab(&e).prompt_field)
            .unwrap()
            .text(),
        "tiles/ground.etileset"
    );
    answer(&mut e, "tiles/floor.etileset");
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

    // With unsaved changes, renaming waits for a save.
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
    let b = tab(&e).rename;
    click(&mut e, b);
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

    // Delete asks, names who uses it, and moves it to the trash.
    let b = tab(&e).delete;
    click(&mut e, b);
    assert_eq!(
        label(&e, tab(&e).prompt_text),
        "Move scripts/player.luau to the trash? scenes/main.escene uses it."
    );
    let ok = tab(&e).prompt_ok;
    click(&mut e, ok);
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

    // The open scene cannot be deleted.
    let r = row(&e, "scenes/main.escene");
    click(&mut e, r);
    let b = tab(&e).delete;
    click(&mut e, b);
    let ok = tab(&e).prompt_ok;
    click(&mut e, ok);
    assert!(dir.join("scenes/main.escene").is_file());
    assert!(app(&e).status.contains("is open"), "{}", app(&e).status);

    // Cancel closes the prompt and does nothing.
    let b = tab(&e).new_folder;
    click(&mut e, b);
    assert!(tab(&e).prompt.is_some());
    let cancel = tab(&e).prompt_cancel;
    click(&mut e, cancel);
    assert!(tab(&e).prompt.is_none());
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
        label(&e, tab(&e).prompt_text),
        "Copy a file or folder into the project"
    );
    answer(&mut e, &fixture_png().display().to_string());
    assert!(dir.join("pixel.png").is_file());
    assert_eq!(app(&e).status, "Imported pixel.png");
    assert_eq!(tab(&e).selected.as_deref(), Some("pixel.png"));

    // Selecting it previews it.
    let r = row(&e, "pixel.png");
    click(&mut e, r);
    let t = tab(&e);
    assert!(t.image.is_some(), "an Image under the tree");
    assert!(
        label(&e, t.details).contains('×'),
        "{}",
        label(&e, t.details)
    );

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

fn disabled(e: &Editor, id: NodeId) -> bool {
    e.tree.get_as::<Button>(id).unwrap().is_disabled()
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

    // An image: sharp by default; the button switches it.
    let r = row(&e, "pixel.png");
    click(&mut e, r);
    let t = tab(&e);
    assert_eq!(button_text(&e, t.filter), "Filter: Nearest");
    assert!(disabled(&e, t.looping) && disabled(&e, t.to_ogg));
    click(&mut e, t.filter);
    assert_eq!(button_text(&e, tab(&e).filter), "Filter: Linear");
    assert!(label(&e, tab(&e).details).ends_with("filter Linear"));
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
    assert!(disabled(&e, t.vol_up), "already at 100%");
    click(&mut e, t.vol_down);
    click(&mut e, t.vol_down);
    click(&mut e, t.looping);
    assert_eq!(button_text(&e, tab(&e).looping), "Loop: on");
    assert!(label(&e, tab(&e).details).ends_with("volume 80%, loops"));
    let b = tab(&e).play;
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

    // → OGG: the file, the script, the scene and the settings follow.
    let r = row(&e, "sfx/coin.wav");
    click(&mut e, r);
    let b = tab(&e).to_ogg;
    assert!(!disabled(&e, b));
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
    assert!(label(&e, tab(&e).details).ends_with("volume 80%, loops"));
    assert!(
        disabled(&e, tab(&e).to_ogg),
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

/// The buttons under the list fit the dock, measured with the editor's
/// own font: some rows were wider than it, and the last was cut off.
#[test]
fn every_row_of_buttons_fits_the_dock() {
    let (e, _dir, _) = editor();
    let t = tab(&e);
    let data = include_bytes!("../assets/NotoSans-EditorSubset.ttf");
    let face = ttf_parser::Face::parse(data, 0).unwrap();
    let size = ember_editor::app::style::theme().font_size;
    let width = |id: NodeId| {
        let b = e.tree.get_as::<Button>(id).unwrap();
        // What a selected file turns these two into.
        let text = match id {
            id if id == t.filter => "Filter: Nearest",
            id if id == t.looping => "Loop: off",
            _ => b.text.as_str(),
        };
        let units: u32 = text
            .chars()
            .map(|c| {
                let g = face.glyph_index(c).expect("in the font");
                u32::from(face.glyph_hor_advance(g).unwrap())
            })
            .sum();
        units as f32 * size / f32::from(face.units_per_em()) + 2.0 * b.padding.unwrap().x
    };
    for row in [
        vec![t.open, t.place, t.play, t.filter],
        vec![t.rename, t.duplicate, t.delete, t.reveal],
        vec![t.vol_down, t.vol_up, t.looping, t.to_ogg],
        vec![t.new_scene, t.new_script, t.new_folder, t.import],
    ] {
        let gaps = 2.0 * (row.len() - 1) as f32 + 12.0;
        let total = row.iter().map(|id| width(*id)).sum::<f32>() + gaps;
        assert!(total <= 250.0, "{total} px for a 250 px dock");
    }
}
