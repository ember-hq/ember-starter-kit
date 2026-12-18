//! `make edit GAME=moon-gate`, headless: every level opens in
//! `ember_editor::Document`, saves without changing a byte, and an edit
//! saves, reloads and changes the board the game reads (ADR-039).

use ember::prelude::*;
use ember_editor::{Document, EditorConfig};
use moon_gate::scene::{
    self, Courtyard, LEVEL_FILES, Lantern, MAIN_SCENE, PIECE_FILES, read_level,
};
use std::path::PathBuf;

/// A scratch copy of a level, one per test, laid out as `scenes/` is:
/// `<dir>/levels/<id>.escene` next to `<dir>/pieces/*.escene`.
fn scratch(test: &str, index: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moon-gate-editor-{}-{test}", std::process::id()));
    std::fs::create_dir_all(dir.join("levels")).unwrap();
    std::fs::create_dir_all(dir.join("pieces")).unwrap();
    for &(_, path, text) in PIECE_FILES {
        std::fs::write(dir.join(path.trim_start_matches("scenes/")), text).unwrap();
    }
    let file = &LEVEL_FILES[index];
    let path = dir.join("levels").join(format!("{}.escene", file.id));
    std::fs::write(&path, file.text).unwrap();
    path
}

/// Open a level copy as `make edit` does: instances resolve from the
/// scratch scene folder (ADR-060).
pub(crate) fn open_level(path: &std::path::Path) -> Document {
    let root = path.parent().and_then(std::path::Path::parent).unwrap();
    let assets = ember::assets::AssetServer::new(root).unwrap();
    Document::open_with(path, scene::classes(), assets).unwrap()
}

#[test]
fn every_level_opens_and_saves_unchanged() {
    for (i, file) in LEVEL_FILES.iter().enumerate() {
        let path = scratch("lossless", i);
        let mut doc = open_level(&path);
        let rows: Vec<_> = doc
            .outline()
            .iter()
            .map(|r| (r.depth, r.name.clone()))
            .collect();
        assert_eq!(rows[0], (0, "Courtyard".to_string()), "{}", file.id);
        assert_eq!(rows[1], (1, "Board".to_string()), "{}", file.id);
        assert!(rows.iter().any(|r| r.1 == "Spirit"), "{}", file.id);
        doc.save().unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            file.text,
            "{}",
            file.id
        );
    }
}

#[test]
fn every_piece_template_opens_and_saves_unchanged() {
    let dir = std::env::temp_dir().join(format!("moon-gate-editor-{}-pieces", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for &(class, _, text) in PIECE_FILES {
        let path = dir.join(format!("{class}.escene"));
        std::fs::write(&path, text).unwrap();
        let mut doc = Document::open(&path, scene::classes()).unwrap();
        assert!(doc.property_text(doc.root(), "position").is_ok(), "{class}");
        doc.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "{class}");
    }
}

#[test]
fn the_main_scene_opens_and_saves_unchanged() {
    let dir = std::env::temp_dir().join(format!("moon-gate-editor-{}-main", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.escene");
    std::fs::write(&path, MAIN_SCENE.1).unwrap();
    let mut doc = Document::open(&path, scene::classes()).unwrap();
    assert_eq!(doc.class_of(doc.root()), Some("Title"));
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), MAIN_SCENE.1);
}

#[test]
fn par_and_title_are_editable_exports() {
    let doc = open_level(&scratch("exports", 0));
    let root = doc.root();
    assert_eq!(doc.property_text(root, "par").unwrap(), "3");
    assert!(doc.property_text(root, "title").is_ok());
    let lantern = doc.find("Lantern").unwrap();
    assert_eq!(
        doc.property_text(lantern, "position").unwrap(),
        "312.0, 208.0"
    );
}

#[test]
fn moving_a_lantern_saves_reloads_and_changes_the_board() {
    let path = scratch("edit", 0);
    let mut doc = open_level(&path);
    let lantern = doc.find("Lantern").unwrap();
    // One cell down: (5, 1) -> (5, 2).
    doc.set_property_text(lantern, "position", "312, 256")
        .unwrap();
    doc.set_property_text(doc.root(), "par", "4").unwrap();
    assert!(doc.is_dirty());
    doc.save().unwrap();

    let reopened = open_level(&path);
    let (level, _) = read_level(reopened.tree(), reopened.root()).unwrap();
    assert_eq!(level.lanterns(), &[(5, 2)]);
    let par = reopened
        .tree()
        .get_as::<Courtyard>(reopened.root())
        .unwrap()
        .par;
    assert_eq!(par, 4);
    assert!(moon_gate::solve(&level).is_some(), "still solvable");
}

#[test]
fn painting_the_board_saves_and_changes_the_level() {
    let path = scratch("paint", 0);
    // The level names `courtyard.etileset`; the editor finds it next to
    // the scene (or above), as in `scenes/`.
    std::fs::write(path.with_file_name("courtyard.etileset"), scene::TILES).unwrap();
    let mut doc = open_level(&path);
    let board = doc.find("Board").unwrap();
    let set = doc
        .tile_map(board)
        .unwrap()
        .tile_set()
        .expect("tile set found");
    assert!(set.tile('#').is_some() && set.tile('.').is_some());
    // 1-01: a wall in the middle of the courtyard, at cell (3, 2).
    assert!(doc.paint(board, &[(3, 2)], Some('#')).unwrap());
    assert_eq!(
        doc.paint(board, &[(3, 3)], Some('L')),
        Err(ember_editor::EditorError::UnknownTile('L')),
        "pieces are nodes, not tiles"
    );
    doc.save().unwrap();

    let reopened = open_level(&path);
    let (level, _) = read_level(reopened.tree(), reopened.root()).unwrap();
    assert_eq!(level.tile((3, 2)), Some(moon_gate::Tile::Wall));
    assert_eq!(level.tile((2, 2)), Some(moon_gate::Tile::Floor));
}

/// A stone placed as an instance in the editor saves as an
/// `instance:` entry, and the game reads it as a stone on that cell.
#[test]
fn a_placed_stone_is_an_instance_the_level_reads() {
    let path = scratch("place", 0);
    let mut doc = open_level(&path);
    let board = doc.find("Board").unwrap();
    // 1-01's board sits at (72, 160) with 48-unit cells: cell (2, 3).
    let cell = doc.tile_map(board).unwrap().cell_rect(2, 3);
    let stone = doc
        .add_instance(
            doc.root(),
            "pieces/stone.escene",
            Some(Vec2::new(cell.x, cell.y)),
        )
        .unwrap();
    assert_eq!(doc.tree().get(stone).unwrap().name(), "Stone");
    doc.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("instance: \"pieces/").count(), 4, "{text}");
    assert!(!text.contains("class: \"Stone\""), "{text}");

    let reopened = open_level(&path);
    let (level, _) = read_level(reopened.tree(), reopened.root()).unwrap();
    assert_eq!(level.stones(), &[(2, 3)]);
    doc.undo().unwrap();
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), LEVEL_FILES[0].text);
}

#[test]
fn the_edit_example_parses_its_arguments() {
    let c = EditorConfig::parse(scene::classes(), ["scenes/levels/1-01.escene"]).unwrap();
    assert_eq!(c.scene, PathBuf::from("scenes/levels/1-01.escene"));
    let c = c.with_viewport(scene::CANVAS.x, scene::CANVAS.y);
    assert_eq!(c.viewport, Some(scene::CANVAS));
}

/// The editor window: `ready` runs on the document, so the board gets
/// its tile set and the pieces their state, and the preview draws them.
mod window {
    use super::*;
    use ember::servers::{MockAudio, MockRenderer, RecordedCall};
    use ember_editor::app::{EditorApp, EditorLayout, build_app_tree, preview_camera};

    #[test]
    fn the_preview_draws_the_board_and_pieces() {
        let doc = open_level(&scratch("preview", 1));
        let app = EditorApp::new(doc).with_viewport(Some(scene::CANVAS));
        let mut e = SceneLoop::new(
            build_app_tree(app),
            MockRenderer::new(),
            MockAudio::new(),
            Rect::new(0.0, 0.0, 1100.0, 700.0),
        );
        assert!(e.init());
        let root = e.tree.root().unwrap();
        let app = e.tree.get_as::<EditorApp>(root).unwrap();
        assert!(!app.doc.is_dirty(), "ready does not dirty the level");
        let c = app.doc.tree().get_as::<Courtyard>(app.doc.root()).unwrap();
        assert!(c.error.is_none() && c.game.is_some());
        let lantern = app.doc.find("Lantern1").unwrap();
        assert!(app.doc.tree().get_as::<Lantern>(lantern).is_some());

        e.rendering_mut().clear_calls();
        e.draw();
        let preview = preview_camera(Some(scene::CANVAS), &EditorLayout::default());
        let mut inside = false;
        let mut cells = Vec::new();
        let mut ellipses = 0;
        for call in e.rendering().calls() {
            match call {
                RecordedCall::SetCamera(cam) => inside = *cam == preview,
                // The board's atlas (painted in code).
                RecordedCall::DrawSprite { dst, .. } if inside => cells.push(*dst),
                RecordedCall::DrawEllipse { .. } if inside => ellipses += 1,
                _ => {}
            }
        }
        // Board 1-02 is 8x7 cells at (48, 112), one atlas sprite each.
        assert!(
            cells.contains(&Rect::new(48.0, 112.0, 48.0, 48.0)),
            "{cells:?}"
        );
        assert!(cells.contains(&Rect::new(384.0, 400.0, 48.0, 48.0)));
        assert!(ellipses >= 2, "two lanterns");
    }
}

// --- Play in the editor (ADR-056) --------------------------------------------

mod play {
    use super::{open_level, scratch};
    use ember::prelude::*;
    use ember::servers::{MockAudio, MockRenderer};
    use ember_editor::app::{EditorApp, build_app_tree};
    use moon_gate::Dir;
    use moon_gate::scene::{self, Courtyard, LEVEL_FILES};

    type Editor = SceneLoop<MockRenderer, MockAudio>;

    fn editor(test: &str, index: usize) -> (Editor, std::path::PathBuf) {
        let path = scratch(test, index);
        let doc = open_level(&path);
        let app = EditorApp::new(doc)
            .with_viewport(Some(scene::CANVAS))
            .with_action_map(Some(scene::action_map()));
        let mut e = SceneLoop::new(
            build_app_tree(app),
            MockRenderer::new(),
            MockAudio::new(),
            Rect::new(0.0, 0.0, 1100.0, 700.0),
        );
        assert!(e.init());
        e.draw();
        (e, path)
    }

    fn step(e: &mut Editor, keys: &[Key]) -> bool {
        e.set_input(Input {
            keys_pressed: keys.to_vec(),
            keys_down: keys.to_vec(),
            ..Default::default()
        });
        let running = e.process(1.0 / 60.0);
        e.draw();
        running
    }

    /// `key` pressed for one frame, then released for one.
    fn press(e: &mut Editor, key: Key) -> bool {
        step(e, &[key]) && step(e, &[])
    }

    fn app(e: &Editor) -> &EditorApp {
        let root = e.tree.root().unwrap();
        e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
    }

    /// The level being played.
    fn played(e: &Editor) -> &Courtyard {
        let tree = app(e).play_session().expect("playing").tree();
        tree.get_as::<Courtyard>(tree.root().unwrap()).unwrap()
    }

    fn key(dir: Dir) -> Key {
        match dir {
            Dir::Up => Key::Up,
            Dir::Down => Key::Down,
            Dir::Left => Key::Left,
            Dir::Right => Key::Right,
        }
    }

    #[test]
    fn level_1_01_plays_to_a_win_and_stop_leaves_the_file_alone() {
        let (mut e, path) = editor("play-win", 0);
        press(&mut e, Key::F5);
        assert!(app(&e).is_playing(), "{}", app(&e).status);
        let moves = moon_gate::solve(played(&e).game.as_ref().unwrap().level()).unwrap();
        for dir in moves {
            assert!(press(&mut e, key(dir)));
        }
        let game = played(&e).game.as_ref().unwrap();
        assert!(game.is_won());
        assert!(game.within_par(played(&e).par as usize));
        // Enter: the game's scene change (ADR-054) builds the next level
        // with the editor's classes.
        assert!(press(&mut e, Key::Enter));
        assert!(app(&e).is_playing(), "{}", app(&e).status);
        assert_eq!(played(&e).title, "Two Lanterns");
        assert!(!played(&e).game.as_ref().unwrap().is_won());

        press(&mut e, Key::F5);
        assert!(!app(&e).is_playing());
        assert!(!app(&e).doc.is_dirty());
        assert!(app(&e).doc.undo_stack().is_empty());
        // Nothing was saved, and saving now writes the level unchanged.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), LEVEL_FILES[0].text);
        assert_eq!(
            app(&e).doc.to_scene().unwrap().to_ron(),
            LEVEL_FILES[0].text
        );
    }

    /// Every level, opened as `make edit` does, plays to a win
    /// in par with F5; the (muted) game asked for its sounds, Enter goes
    /// to the level after it, and Stop leaves the file byte-identical.
    #[test]
    fn every_level_plays_to_a_win_with_f5() {
        for (i, file) in LEVEL_FILES.iter().enumerate() {
            let (mut e, path) = editor(&format!("play-all-{i}"), i);
            press(&mut e, Key::F5);
            assert!(app(&e).is_playing(), "{}: {}", file.id, app(&e).status);
            assert_eq!(played(&e).id(), file.id, "found by its title");
            let moves = moon_gate::solve(played(&e).game.as_ref().unwrap().level()).unwrap();
            for dir in moves {
                assert!(press(&mut e, key(dir)), "{}", file.id);
            }
            // Let the last slide and the gate finish.
            for _ in 0..90 {
                step(&mut e, &[]);
            }
            let c = played(&e);
            let game = c.game.as_ref().unwrap();
            assert!(
                game.is_won() && game.within_par(c.par as usize),
                "{}",
                file.id
            );
            let plays = app(&e)
                .play_session()
                .unwrap()
                .audio()
                .calls()
                .iter()
                .filter(|c| matches!(c, ember::servers::RecordedAudioCall::Play { .. }))
                .count();
            assert!(plays >= 3, "{}: step, gate and win at least", file.id);
            assert!(press(&mut e, Key::Enter));
            match LEVEL_FILES.get(i + 1) {
                Some(next) => assert_eq!(played(&e).id(), next.id, "{}", file.id),
                None => {
                    // After the last level, the level select.
                    let tree = app(&e).play_session().unwrap().tree();
                    let root = tree.root().unwrap();
                    assert!(tree.get_as::<moon_gate::menu::LevelSelect>(root).is_some());
                }
            }
            press(&mut e, Key::F5);
            assert!(!app(&e).is_playing());
            assert!(!app(&e).doc.is_dirty(), "{}", file.id);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), file.text);
            assert_eq!(
                app(&e).doc.to_scene().unwrap().to_ron(),
                file.text,
                "{}",
                file.id
            );
        }
    }

    #[test]
    fn f5_stops_play_and_the_editor_keeps_running() {
        // F5 again stops (Escape no longer does since Ember 0.4: it
        // cancels a drag or closes a menu).
        let (mut e, _) = editor("play-stop", 1);
        press(&mut e, Key::F5);
        assert!(app(&e).is_playing());
        assert!(press(&mut e, Key::F5));
        assert!(!app(&e).is_playing());
        assert!(press(&mut e, Key::F5), "plays again");
        assert!(app(&e).is_playing());
    }

    #[test]
    fn play_draws_the_board_in_the_preview() {
        let (mut e, _) = editor("play-draw", 0);
        e.rendering_mut().clear_calls();
        press(&mut e, Key::F5);
        let text = format!("{:?}", e.rendering().calls());
        assert!(text.contains("First Light"), "the HUD title is drawn");
    }
}

/// Every `.escene` under `scenes/` is the main scene, a level or a piece
/// template, so the lossless tests above cover them all.
#[test]
fn every_scene_file_is_a_level_or_a_piece() {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|x| x == "escene") {
                let rel = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap();
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut found = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scenes"),
        &mut found,
    );
    found.sort();
    let mut listed: Vec<String> = LEVEL_FILES
        .iter()
        .map(|l| l.path.to_string())
        .chain(PIECE_FILES.iter().map(|&(_, path, _)| path.to_string()))
        .chain([MAIN_SCENE.0.to_string()])
        .collect();
    listed.sort();
    assert_eq!(
        found, listed,
        "list each new scene in LEVEL_FILES, PIECE_FILES or MAIN_SCENE"
    );
}
