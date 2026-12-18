//! F1 (ADR-078) in the editor window, headless: a sprite sheet opened
//! from the Project tab, its texture cut into frames, a clip made by
//! clicking frames, its fps and loop set, the preview playing it,
//! undo, the guard on unsaved changes, and the file saved with its
//! comments.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{
    AtlasView, EditorApp, EditorCommand, MenuBar, SpriteField, SpritePanel, build_app_tree, panel,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{SceneLoop, SpriteFrames};
use ember_servers::{MockAudio, MockRenderer, TextureFilter};
use ember_ui::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const LEVEL: &str = r#"(
    format: 1,
    uid: "uid://level",
    nodes: [(name: "Level", class: "Node2D")],
)"#;

const HERO: &str = r#"// The hero (art/hero.png: 4 x 2 frames of 16 px).
(
    texture: "art/hero.png",
    filter: Nearest,
    frame_size: (16.0, 16.0),
    columns: 4,
    clips: [
        // Standing.
        (name: "idle", frames: [0, 1], fps: 4.0),
    ],
)
"#;

/// A 64 × 32 PNG: two rows of four 16-pixel frames.
fn sheet_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 64, 32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&[200u8; 64 * 32 * 4]).unwrap();
    drop(w);
    out
}

fn editor() -> (Editor, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-app-sprites-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::create_dir_all(dir.join("sprites")).unwrap();
    std::fs::write(dir.join("level.escene"), LEVEL).unwrap();
    std::fs::write(dir.join("art/hero.png"), sheet_png()).unwrap();
    std::fs::write(dir.join("sprites/hero.esprites"), HERO).unwrap();
    let doc = Document::open_with(
        dir.join("level.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc);
    app.scene_root = Some(dir.clone());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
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

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        idle(e);
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn command(e: &mut Editor, c: EditorCommand) {
    app_mut(e).request(c);
    settle(e);
}

fn sprites(e: &Editor) -> SpritePanel {
    panel::<SpritePanel>(&e.tree).unwrap().clone()
}

fn click_at(e: &mut Editor, pos: glam::Vec2) {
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

fn centre(r: Rect) -> glam::Vec2 {
    glam::Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(e: &mut Editor, id: ember_scene::NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    assert!(r.w > 0.0, "laid out");
    click_at(e, centre(r));
}

fn keys(e: &mut Editor, down: &[Key], pressed: &[Key]) {
    let mut keys_down = down.to_vec();
    keys_down.extend_from_slice(pressed);
    step(
        e,
        Input {
            keys_down,
            keys_pressed: pressed.to_vec(),
            ..Input::default()
        },
    );
    settle(e);
}

/// Type `text` into the field for `what` and press Enter.
fn enter(e: &mut Editor, what: SpriteField, text: &str) {
    let field = sprites(e).field(what);
    let r = e.tree.get_as::<TextInput>(field).unwrap().rect();
    click_at(e, centre(r));
    if let Some(f) = e.tree.get_as_mut::<TextInput>(field) {
        f.set_text(text);
    }
    keys(e, &[], &[Key::Enter]);
}

fn draft(e: &Editor) -> &ember_editor::app::SpriteDraft {
    app(e).sprites.as_ref().unwrap()
}

#[test]
fn a_sprite_sheet_is_cut_into_frames_and_clips_are_made_by_clicking() {
    let (mut e, dir) = editor();
    command(
        &mut e,
        EditorCommand::OpenSpritesFile("sprites/hero.esprites".into()),
    );
    let p = sprites(&e);
    assert!(p.is_open(&e.tree));
    let d = draft(&e);
    assert_eq!(d.count(), 8, "64 x 32 in 16-px frames");
    assert_eq!(d.clip, Some(0));
    assert_eq!(app(&e).status, "Opened sprites/hero.esprites");

    // The sheet shows the selected clip's frames; the preview plays it.
    let sheet = e.tree.get_as::<AtlasView>(p.sheet).unwrap();
    assert_eq!(sheet.marks, [(0, "#1".to_string()), (1, "#2".to_string())]);
    assert_eq!(sheet.cells.len(), 8);
    for _ in 0..20 {
        idle(&mut e);
    }
    assert!(draft(&e).preview_frame().is_some());

    // A new clip, its frames clicked on the sheet.
    enter(&mut e, SpriteField::NewClip, "run");
    assert_eq!(draft(&e).clip, Some(1));
    let sheet = e.tree.get_as::<AtlasView>(p.sheet).unwrap();
    let (f5, f6) = (sheet.cell_rect(5), sheet.cell_rect(6));
    click_at(&mut e, centre(f5));
    click_at(&mut e, centre(f6));
    let run = &draft(&e).frames.clips[1];
    assert_eq!(
        (run.name.as_str(), run.frames.as_slice()),
        ("run", &[5u32, 6][..])
    );
    enter(&mut e, SpriteField::ClipFps, "12");
    click(&mut e, p.looping);
    assert!(!draft(&e).frames.clips[1].looping);
    enter(&mut e, SpriteField::ClipFrames, "4-7");
    assert_eq!(draft(&e).frames.clips[1].frames, [4, 5, 6, 7]);

    // A bad number is refused and said.
    enter(&mut e, SpriteField::ClipFps, "fast");
    assert_eq!(draft(&e).frames.clips[1].fps, 12.0);
    assert!(draft(&e).note.contains("FPS"), "{}", draft(&e).note);

    // Undo, redo.
    click(&mut e, p.undo);
    assert_eq!(draft(&e).frames.clips[1].frames, [5, 6]);
    click(&mut e, p.redo);
    assert_eq!(draft(&e).frames.clips[1].frames, [4, 5, 6, 7]);

    // The sheet's grid: spacing changes the frame count.
    enter(&mut e, SpriteField::Spacing, "2");
    assert_eq!(
        draft(&e).count(),
        3,
        "(64 + 2) / 18 = 3 columns, (32 + 2) / 18 = 1 row"
    );
    enter(&mut e, SpriteField::Spacing, "0");
    click(&mut e, p.filter);
    assert_eq!(draft(&e).frames.filter, TextureFilter::Linear);
    click(&mut e, p.filter);

    // An empty clip cannot be saved.
    enter(&mut e, SpriteField::NewClip, "wait");
    keys(&mut e, &[Key::LeftControl], &[Key::S]);
    assert!(
        app(&e).status.contains("wait has no frames"),
        "{}",
        app(&e).status
    );
    click(&mut e, p.remove_clip);
    assert_eq!(draft(&e).frames.clips.len(), 2);

    // The title says unsaved; Ctrl+S saves with the comments kept.
    let title = e.tree.get_as::<Label>(p.title).unwrap().text.clone();
    assert!(title.ends_with('•'), "{title}");
    keys(&mut e, &[Key::LeftControl], &[Key::S]);
    assert!(!draft(&e).is_dirty());
    let text = std::fs::read_to_string(dir.join("sprites/hero.esprites")).unwrap();
    assert!(text.starts_with("// The hero"), "{text}");
    assert!(
        text.contains("        // Standing.\n        (name: \"idle\""),
        "{text}"
    );
    assert!(
        text.contains("(name: \"run\", frames: [4, 5, 6, 7], fps: 12.0, loop: false),"),
        "{text}"
    );
    let back = SpriteFrames::from_ron(&text).unwrap();
    assert_eq!(back, draft(&e).frames);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unsaved_sheets_are_guarded_and_the_tabs_switch() {
    let (mut e, dir) = editor();
    command(
        &mut e,
        EditorCommand::OpenSpritesFile("sprites/hero.esprites".into()),
    );
    command(&mut e, EditorCommand::RemoveClip);
    assert!(draft(&e).frames.clips.is_empty());
    assert_eq!(draft(&e).clip, None);

    // The Scene tab hides the editor; the Sprites tab brings it back.
    command(&mut e, EditorCommand::ViewScene);
    assert!(!sprites(&e).is_open(&e.tree));
    command(&mut e, EditorCommand::ViewSprites);
    assert!(sprites(&e).is_open(&e.tree));

    // Closing with changes asks once.
    command(&mut e, EditorCommand::CloseSprites);
    assert!(app(&e).sprites.is_some());
    assert!(app(&e).status.contains("unsaved"), "{}", app(&e).status);
    command(&mut e, EditorCommand::CloseSprites);
    assert!(app(&e).sprites.is_none());
    assert!(!sprites(&e).is_open(&e.tree));
    // The file was not touched.
    assert_eq!(
        std::fs::read_to_string(dir.join("sprites/hero.esprites")).unwrap(),
        HERO
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn many_clips_scroll_and_menus_open_over_the_sheet() {
    let (mut e, dir) = editor();
    // 20 clips, as Afterglow's spark has 17.
    let clips: String = (0..20)
        .map(|i| format!("        (name: \"c{i}\", frames: [0], fps: 4.0),\n"))
        .collect();
    std::fs::write(
        dir.join("sprites/many.esprites"),
        format!("(\n    texture: \"art/hero.png\",\n    frame_size: (16.0, 16.0),\n    columns: 4,\n    clips: [\n{clips}    ],\n)\n"),
    )
    .unwrap();
    command(
        &mut e,
        EditorCommand::OpenSpritesFile("sprites/many.esprites".into()),
    );
    let p = sprites(&e);
    assert_eq!(p.clips.len(), 20);
    let window = 700.0;
    for id in [p.remove_clip, p.add_clip] {
        let r = e.tree.get_as::<Button>(id).unwrap().rect();
        assert!(r.h > 0.0 && r.y + r.h <= window, "{r:?} inside the window");
    }
    let last = e.tree.get_as::<Button>(p.clips[19].0).unwrap().rect();
    let list = e
        .tree
        .get_as::<ScrollContainer>(e.tree.parent(p.clip_list).unwrap())
        .unwrap();
    assert!(list.max_scroll() > 0.0, "the clip list scrolls");
    assert!(
        last.y > list.rect().y + list.rect().h,
        "the last clip is below the fold"
    );

    // Run › Output is clickable over the sprite editor.
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let run = m.menus.iter().find(|m| m.title == "Run").unwrap().clone();
    click(&mut e, run.button);
    let output = *run
        .items
        .iter()
        .map(|(b, _)| b)
        .find(|&&b| e.tree.get_as::<Button>(b).unwrap().text == "Output")
        .unwrap();
    click(&mut e, output);
    assert!(app(&e).output_shown(), "the Output item took the click");
    // ...and drawn over it: later children of the UI root draw on top.
    let ui_root = app(&e).panels().unwrap().ui_root;
    let order = e.tree.children(ui_root);
    let at = |id| order.iter().position(|c| *c == id).unwrap();
    assert!(
        at(run.panel) > at(p.panel),
        "the Run menu draws over the sprite editor"
    );
    let _ = std::fs::remove_dir_all(dir);
}
