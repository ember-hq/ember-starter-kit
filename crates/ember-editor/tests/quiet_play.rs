//! v0.4 D7.6 in the editor window, headless: quiet Play (nothing moves,
//! Escape does not stop), editing on the Scene tab while the game holds,
//! Restart, Pause and Step, the Play menu and its default, and Play in a
//! window with a stand-in player.

use ember_assets::AssetServer;
use ember_assets::storage::Storage;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorCommand, RunState, Toolbar, build_app_tree, panel};
#[cfg(unix)]
use ember_editor::play::OutputLine;
use ember_editor::prefs::PlayDefault;
use ember_input::{Input, InputSink, Key};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(
    format: 1,
    name: "Quiet",
    slug: "quiet",
    window: (width: 320, height: 180),
    main_scene: "main.escene",
)"#;

/// One step a frame to the right: how many frames the game ran.
const MOVER: &str =
    "function process(self, dt)\n  self.position = vec2(self.position.x + 1, 0)\nend\n";

const SCENE: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/mover.luau"),
])"#;

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-quiet-play-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A game whose root moves one unit a frame, open in the editor, with
/// the editor's settings in `cfg` (the `general` section given).
fn editor_with(general: &str) -> (Editor, PathBuf) {
    let dir = temp("game");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), SCENE).unwrap();
    std::fs::write(dir.join("scripts/mover.luau"), MOVER).unwrap();
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(
        cfg.join("settings.json"),
        format!("{{\"general\": {{{general}}}}}"),
    )
    .unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc)
        .with_project(dir.clone(), "Quiet".into())
        .with_storage(Storage::in_dir("ember-editor", cfg));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    frames(&mut e, 3);
    (e, dir)
}

fn editor() -> (Editor, PathBuf) {
    editor_with("")
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn frames(e: &mut Editor, n: usize) {
    for _ in 0..n {
        step(e, Input::default());
    }
}

fn chord(e: &mut Editor, held: &[Key], k: Key) {
    let mut down = held.to_vec();
    down.push(k);
    step(
        e,
        Input {
            keys_pressed: vec![k],
            keys_down: down,
            ..Input::default()
        },
    );
}

fn key(e: &mut Editor, k: Key) {
    chord(e, &[], k);
}

fn click(e: &mut Editor, id: ember_scene::NodeId) {
    let r = e.tree.get_as::<Button>(id).unwrap().rect();
    assert!(r.w > 0.0, "laid out");
    let pos = Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
    for (pressed, released) in [(true, false), (false, true)] {
        step(
            e,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: pressed,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    // The click's command is carried out at the next frame.
    frames(e, 1);
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree
        .get_mut(root)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}

fn toolbar(e: &Editor) -> Toolbar {
    panel::<Toolbar>(&e.tree).unwrap().clone()
}

/// How far the running game's root moved: its frames.
fn game_x(e: &Editor) -> f32 {
    let play = app(e).play_session_any().expect("a game plays here");
    let tree = play.tree();
    match tree
        .get(tree.root().unwrap())
        .unwrap()
        .get_property("position")
    {
        Some(Variant::Vec2(v)) => v.x,
        other => panic!("{other:?}"),
    }
}

fn doc_x(e: &Editor) -> f32 {
    let doc = &app(e).doc;
    match doc.tree().get(doc.root()).unwrap().get_property("position") {
        Some(Variant::Vec2(v)) => v.x,
        other => panic!("{other:?}"),
    }
}

fn texts(e: &Editor) -> Vec<String> {
    app(e).output.iter().map(|l| l.text().to_string()).collect()
}

#[test]
fn play_is_quiet_and_escape_does_not_stop() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F5);
    assert!(app(&e).game_front(), "{}", app(&e).status);
    frames(&mut e, 5);
    assert!(game_x(&e) >= 5.0);
    // Stop in Play's place, the pill with the frames a second.
    let t = toolbar(&e);
    assert_eq!(e.tree.get_as::<Button>(t.play).unwrap().text, "Stop");
    assert!(e.tree.get(t.pill).unwrap().visible());
    let pill = e.tree.get_as::<Label>(t.pill_text).unwrap().text.clone();
    // "Playing · 60 fps", or "60 fps" when the bar is short of room.
    assert!(pill.ends_with("60 fps"), "{pill}");
    let compact = toolbar(&e).pill_compact;
    assert_eq!(pill.starts_with("Playing · "), !compact, "{pill}");
    assert!(matches!(
        app(&e).chrome_text().run,
        RunState::InEditor { paused: false, fps } if fps > 50.0
    ));
    // Nothing turned green: the status bar keeps its colour.
    let bar = e.tree.get_as::<Panel>(t.status_bar).unwrap();
    assert_eq!(
        bar.background,
        Some(ember_editor::app::style::palette().status_bar)
    );
    key(&mut e, Key::Escape);
    assert!(app(&e).is_playing(), "Escape is not Stop");
    key(&mut e, Key::F5);
    assert!(!app(&e).is_playing());
    assert!(!e.tree.get(t.pill).unwrap().visible());
}

#[test]
fn the_scene_tab_edits_the_document_while_the_game_holds() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F5);
    frames(&mut e, 4);
    let t = toolbar(&e);
    click(&mut e, t.scene_tab);
    assert!(app(&e).is_playing() && !app(&e).game_front());
    let held = game_x(&e);
    frames(&mut e, 10);
    assert_eq!(
        game_x(&e),
        held,
        "general.pause_on_scene_tab: the game holds"
    );
    assert!(matches!(
        app(&e).chrome_text().run,
        RunState::InEditor { paused: true, .. }
    ));
    // An edit goes to the document only, one undo step.
    let root = app(&e).doc.root();
    app_mut(&mut e).request(EditorCommand::Rename("Hero".into()));
    app_mut(&mut e).select(Some(root));
    app_mut(&mut e).request(EditorCommand::Rename("Hero".into()));
    frames(&mut e, 2);
    assert_eq!(
        app(&e).doc.tree().get(root).unwrap().name(),
        "Hero",
        "{}",
        app(&e).status
    );
    let play = app(&e).play_session_any().unwrap();
    let running_root = play.tree().root().unwrap();
    assert_eq!(play.tree().get(running_root).unwrap().name(), "Root");
    app_mut(&mut e).request(EditorCommand::Undo);
    frames(&mut e, 2);
    assert_eq!(app(&e).doc.tree().get(root).unwrap().name(), "Root");
    assert_eq!(doc_x(&e), 0.0, "the document never ran");
    // The console runs on the scene, not the game, from the Scene tab.
    let reply = {
        let mut r = MockRenderer::new();
        app_mut(&mut e).run_console("editor ~= nil", &mut r)
    };
    assert_eq!(reply.value.as_deref(), Some("true"), "{reply:?}");
    // Back to the game: it goes on from where it held.
    click(&mut e, t.game_tab);
    assert!(app(&e).game_front());
    frames(&mut e, 3);
    assert!(game_x(&e) > held);
}

#[test]
fn without_pause_on_scene_tab_the_game_runs_on() {
    let (mut e, _dir) = editor_with("\"pause_on_scene_tab\": false");
    key(&mut e, Key::F5);
    app_mut(&mut e).request(EditorCommand::ViewScene);
    frames(&mut e, 2);
    assert!(!app(&e).game_front());
    let x = game_x(&e);
    frames(&mut e, 5);
    assert!(game_x(&e) >= x + 5.0);
}

#[test]
fn restart_plays_again_from_the_document_as_it_is_now() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F6);
    frames(&mut e, 10);
    assert!(game_x(&e) >= 10.0);
    let root = app(&e).doc.root();
    app_mut(&mut e).request(EditorCommand::ViewScene);
    frames(&mut e, 1);
    app_mut(&mut e)
        .doc
        .set_property_text(root, "position", "100, 0")
        .unwrap();
    chord(&mut e, &[Key::LeftSuper], Key::R);
    assert!(app(&e).game_front(), "{}", app(&e).status);
    let x = game_x(&e);
    assert!((100.0..103.0).contains(&x), "{x}");
    assert!(texts(&e).iter().any(|t| t.starts_with("Playing")));
}

#[test]
fn pause_holds_and_step_runs_one_frame() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F5);
    key(&mut e, Key::F7);
    assert!(app(&e).paused);
    let x = game_x(&e);
    frames(&mut e, 5);
    assert_eq!(game_x(&e), x);
    key(&mut e, Key::F8);
    assert_eq!(game_x(&e), x + 1.0);
    let t = toolbar(&e);
    assert_eq!(e.tree.get_as::<Label>(t.pill_text).unwrap().text, "Paused");
    key(&mut e, Key::F7);
    frames(&mut e, 2);
    assert!(game_x(&e) > x + 1.0);
}

#[test]
fn escape_turns_pick_off_and_keeps_playing() {
    let (mut e, _dir) = editor();
    key(&mut e, Key::F5);
    app_mut(&mut e).request(EditorCommand::TogglePick);
    frames(&mut e, 1);
    assert!(app(&e).picking());
    key(&mut e, Key::Escape);
    assert!(!app(&e).picking());
    assert!(app(&e).is_playing());
}

fn menu(e: &Editor) -> ember_ui::PopupList {
    toolbar(e).play_menu.clone().unwrap()
}

#[test]
fn the_play_menu_checks_the_default_and_its_items_say_where() {
    let (mut e, _dir) = editor_with("\"play_default\": \"window\"");
    frames(&mut e, 2);
    let t = toolbar(&e);
    click(&mut e, t.play_more);
    assert!(toolbar(&e).play_menu_open);
    assert!(menu(&e).is_open());
    assert!(e.tree.get(menu(&e).panel).unwrap().visible());
    assert_eq!(
        menu(&e).texts(),
        [
            "Play in the editor",
            "Play in a window",
            "Play this scene",
            "",
            "Default for the Play button…"
        ]
    );
    let rows: Vec<_> = (0..5).map(|i| menu(&e).row(i)).collect();
    let checked: Vec<bool> = rows
        .iter()
        .map(|r| {
            r.and_then(|b| e.tree.get_as::<Button>(b))
                .is_some_and(|b| b.checked)
        })
        .collect();
    assert_eq!(checked, [false, true, false, false, false]);
    let hint = |i: usize| {
        e.tree
            .get_as::<Button>(rows[i].unwrap())
            .unwrap()
            .hint
            .clone()
    };
    assert_eq!(hint(0), "F5");
    assert_eq!(hint(2), "F6");
    // Under Play's group, as wide as before.
    let group = e.tree.get_as::<Panel>(t.play_group).unwrap().rect();
    let r = menu(&e).rect(&e.tree).unwrap();
    assert_eq!(r.x, group.x);
    assert!(r.y >= group.y + group.h - 8.0 && r.w >= 270.0, "{r:?}");
    assert_eq!(app(&e).play_default(), PlayDefault::Window);
    // "Play in the editor" ignores the default.
    click(&mut e, rows[0].unwrap());
    assert!(!toolbar(&e).play_menu_open);
    assert!(!menu(&e).is_open());
    assert!(app(&e).game_front(), "{}", app(&e).status);
    key(&mut e, Key::F5);
    assert!(!app(&e).is_playing());
    // "Default for…" opens Editor Settings on General.
    assert!(matches!(
        t.play_items[4],
        Some(EditorCommand::OpenEditorSettings {
            page: ember_editor::app::editor_settings::EditorPage::General
        })
    ));
    click(&mut e, t.play_more);
    let settings = menu(&e).row(4).unwrap();
    click(&mut e, settings);
    frames(&mut e, 1);
    assert!(app(&e).prefs.open, "{}", app(&e).status);
    // A press outside closes it; so does Escape.
    key(&mut e, Key::Escape);
    frames(&mut e, 1);
    click(&mut e, t.play_more);
    assert!(menu(&e).is_open());
    key(&mut e, Key::Escape);
    assert!(!menu(&e).is_open());
}

#[test]
fn play_takes_the_accent_and_stop_the_red_each_label_reading() {
    let (mut e, _dir) = editor();
    let t = toolbar(&e);
    let p = ember_editor::app::style::palette();
    let ui = ember_editor::app::style::theme();
    // Play and its ▾ are one split button in the accent: no tint of
    // their own, the label the accent's text that reads best.
    for id in [t.play, t.play_more] {
        let b = e.tree.get_as::<Button>(id).unwrap();
        assert_eq!(b.style, ButtonStyle::Accent);
        assert_eq!(b.tint, None, "the accent");
        assert_eq!(b.text_color, None, "the style picks the label");
    }
    let play = e.tree.get_as::<Button>(t.play).unwrap();
    let more = e.tree.get_as::<Button>(t.play_more).unwrap();
    assert_eq!(play.joined, Joined::RIGHT);
    assert_eq!(more.joined, Joined::LEFT);
    assert!(ember_ui::contrast(ui.accent_text_on(p.accent), p.accent) >= 4.5);
    // Playing: Stop and its ▾ in the red, white on it.
    key(&mut e, Key::F5);
    let t = toolbar(&e);
    for id in [t.play, t.play_more] {
        assert_eq!(e.tree.get_as::<Button>(id).unwrap().tint, Some(p.stop));
    }
    assert_eq!(ui.accent_text_on(p.stop), Color::WHITE);
    assert!(ember_ui::contrast(Color::WHITE, p.stop) >= 4.5);
}

#[test]
fn the_play_groups_parts_share_one_height_and_say_their_keys() {
    let (mut e, _dir) = editor();
    let check = |e: &Editor| {
        let t = toolbar(e);
        let track = e.tree.get_as::<Panel>(t.play_group).unwrap().rect();
        let parts = [t.play, t.play_more, t.pause, t.step];
        let rects: Vec<_> = parts
            .iter()
            .map(|&id| e.tree.get_as::<Button>(id).unwrap().rect())
            .collect();
        let crease = e.tree.get_as::<Panel>(t.play_crease).unwrap().rect();
        for r in rects.iter().chain([&crease]) {
            assert_eq!(r.h, rects[0].h, "{r:?}");
            assert_eq!(r.y, rects[0].y, "{r:?}");
            // Inside the track, as far from its top as from its bottom.
            assert!(track.contains(Vec2::new(r.x, r.y)), "{r:?} in {track:?}");
            assert_eq!(r.y - track.y, track.y + track.h - (r.y + r.h));
        }
        // Play, the crease and ▾ touch: one split button.
        assert_eq!(rects[0].x + rects[0].w, crease.x);
        assert_eq!(crease.x + crease.w, rects[1].x);
        // The track is the toolbar buttons' height.
        let save = e.tree.get_as::<Button>(t.save).unwrap().rect();
        assert_eq!(track.h, save.h);
        // A chip while playing, the track's height and level.
        if let Some(chip) = e
            .tree
            .get_as::<Panel>(t.pill)
            .filter(|c| c.base().visible)
            .map(|c| c.rect())
        {
            assert_eq!((chip.y, chip.h), (track.y, track.h));
            assert!(chip.x > track.x + track.w);
        }
    };
    check(&e);
    let t = toolbar(&e);
    let tip = |e: &Editor, id| e.tree.get_as::<Button>(id).unwrap().base().tooltip.clone();
    assert!(tip(&e, t.play).contains("(F5)"));
    assert!(tip(&e, t.play_more).contains("(F6)"));
    assert!(tip(&e, t.pause).contains("(F7)"));
    assert!(tip(&e, t.step).contains("(F8)"));
    key(&mut e, Key::F5);
    frames(&mut e, 2);
    check(&e);
    // Held: Pause is lit and says how to go on; Step wakes up.
    key(&mut e, Key::F7);
    let t = toolbar(&e);
    let pause = e.tree.get_as::<Button>(t.pause).unwrap();
    assert!(pause.selected);
    assert_eq!(pause.base().tooltip, "Go on (F7)");
    assert!(!e.tree.get_as::<Button>(t.step).unwrap().is_disabled());
    check(&e);
}

/// The player found through `EMBER_PLAYER_DIR`, set once for this
/// binary (the variable is process-wide): a shell script standing in
/// for `ember-player`.
#[cfg(unix)]
fn fake_players() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("players");
        let player = dir.join("ember-player");
        std::fs::write(
            &player,
            "#!/bin/sh\necho \"hello from $2 $3\"\necho 'error: oops' >&2\nexit 3\n",
        )
        .unwrap();
        std::fs::set_permissions(&player, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: set once, before any test of this binary reads it.
        unsafe { std::env::set_var("EMBER_PLAYER_DIR", &dir) };
        dir
    })
    .clone()
}

#[cfg(unix)]
fn wait_for_window_end(e: &mut Editor) {
    for _ in 0..400 {
        frames(e, 1);
        if !app(e).plays_in_window() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the window never ended");
}

#[cfg(unix)]
#[test]
fn shift_f5_plays_in_a_window_and_its_lines_and_exit_code_reach_output() {
    fake_players();
    let (mut e, dir) = editor();
    // Unsaved changes are saved first: the player reads the files.
    let root = app(&e).doc.root();
    app_mut(&mut e)
        .doc
        .set_property_text(root, "position", "7, 0")
        .unwrap();
    chord(&mut e, &[Key::LeftShift], Key::F5);
    assert!(app(&e).plays_in_window(), "{}", app(&e).status);
    assert!(!app(&e).game_front(), "the editor stays free");
    assert_eq!(app(&e).chrome_text().run, RunState::Window);
    assert_eq!(
        e.tree.get_as::<Button>(toolbar(&e).play).unwrap().text,
        "Stop"
    );
    assert!(!app(&e).doc.is_dirty());
    assert!(
        std::fs::read_to_string(dir.join("main.escene"))
            .unwrap()
            .contains('7')
    );
    wait_for_window_end(&mut e);
    let out = texts(&e);
    assert!(out.iter().any(|t| t == "hello from  "), "{out:?}");
    assert!(
        app(&e)
            .output
            .iter()
            .any(|l| matches!(l, OutputLine::Error(t) if t == "error: oops")),
        "{out:?}"
    );
    assert!(out.iter().any(|t| t.contains("exit code 3")), "{out:?}");
    assert_eq!(app(&e).chrome_text().run, RunState::Editing);
}

#[cfg(unix)]
#[test]
fn f5_follows_the_default_and_f6_plays_the_open_scene_there() {
    fake_players();
    let (mut e, _dir) = editor_with("\"play_default\": \"window\"");
    key(&mut e, Key::F6);
    assert!(app(&e).plays_in_window(), "{}", app(&e).status);
    wait_for_window_end(&mut e);
    assert!(
        texts(&e)
            .iter()
            .any(|t| t == "hello from --scene main.escene"),
        "{:?}",
        texts(&e)
    );
}

#[test]
fn a_missing_player_is_said_in_output_and_nothing_breaks() {
    let (mut e, _dir) = editor();
    let players = temp("no-players");
    let missing = ember_editor::play_window::player_in(&players);
    let err =
        ember_editor::play_window::PlayWindow::start(&missing, Path::new("."), None).unwrap_err();
    assert!(err.contains("cargo build -p ember-player"), "{err}");
    // Without a game folder, Play in a window says so.
    let lone_scene = r#"(format: 1, uid: "uid://lone", nodes: [(name: "Root", class: "Node2D")])"#;
    let doc = Document::from_scene(
        &ember_scene::PackedScene::from_ron(lone_scene).unwrap(),
        ember_scene::builtin_classes(),
    )
    .unwrap();
    let mut lone = SceneLoop::new(
        build_app_tree(EditorApp::new(doc)),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(lone.init());
    frames(&mut lone, 2);
    app_mut(&mut lone).request(EditorCommand::PlayIn(PlayDefault::Window));
    frames(&mut lone, 2);
    assert!(!app(&lone).is_playing());
    assert!(
        texts(&lone)
            .iter()
            .any(|t| t.contains("needs a game folder")),
        "{:?}",
        texts(&lone)
    );
    frames(&mut e, 1);
}
