//! E1 (ADR-071): the start screen, the New Game form and opening a
//! project folder: the templates, creating a game (temp folder, then
//! rename), the recent list, the launch arguments, and the screen itself
//! driven headless by clicks and typing, into the editor and back.

use ember_assets::project::{PROJECT_FILE, Project};
use ember_assets::storage::Storage;
use ember_core::math::Rect;
use ember_core::{ClassDB, MainLoop};
use ember_editor::Launch;
use ember_editor::app::start::{BrowseFor, PATH_CHARS, StartScreen, build_start_tree, short_path};
use ember_editor::app::{EditorApp, MenuBar, panel};
use ember_editor::app::{EditorCommand, start::StartMode};
use ember_editor::project::{
    NewGame, RESOLUTIONS, SlugState, TEMPLATES, is_slug, open_project, project_dir, slugify,
    window_scale,
};
use ember_editor::recent::{MAX_RECENT, RecentGames, ago};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

type Window = SceneLoop<MockRenderer, MockAudio>;

fn temp_dir(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-start-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    ember_scene::register_builtin(&mut db);
    db
}

fn game(location: &Path, name: &str, template: &str) -> NewGame {
    let mut g = NewGame::new(location);
    g.name = name.into();
    g.slug = slugify(name);
    g.template = TEMPLATES.iter().position(|t| t.id == template).unwrap();
    g
}

// --- The model -------------------------------------------------------------

#[test]
fn every_template_is_a_valid_project_as_it_is() {
    assert_eq!(
        TEMPLATES.iter().map(|t| t.id).collect::<Vec<_>>(),
        ["empty", "platformer"]
    );
    for t in TEMPLATES {
        let (_, text) = t.files.iter().find(|(p, _)| *p == PROJECT_FILE).unwrap();
        let project = Project::from_ron(std::str::from_utf8(text).unwrap()).unwrap();
        assert!(
            t.files.iter().any(|(p, _)| *p == project.main_scene),
            "{}: main scene embedded",
            t.id
        );
        assert!(
            t.files
                .iter()
                .any(|(p, _)| Some(*p) == project.actions.as_deref())
        );
        assert!(!t.description.is_empty());
    }
}

#[test]
fn a_name_suggests_a_slug() {
    assert_eq!(slugify("My Game"), "my-game");
    assert_eq!(slugify("  Moon Gate II!  "), "moon-gate-ii");
    assert_eq!(slugify("Été 2026"), "t-2026");
    assert_eq!(slugify("???"), "");
    assert!(is_slug("my-game-2"));
    assert!(!is_slug("My Game"));
    assert!(!is_slug(""));
}

#[test]
fn the_form_says_what_stops_create() {
    let dir = temp_dir("form");
    let mut g = NewGame::new(&dir);
    assert_eq!(g.name, "My Game");
    assert_eq!(g.resolution, (960, 540));
    assert!(!g.pixel, "960 wide is smooth by default");
    assert_eq!(g.problem(), None);
    assert_eq!(g.path(), dir.join("my-game"));

    g.name = "   ".into();
    assert!(g.problem().unwrap().contains("name"));
    g.name = "x".repeat(41);
    assert!(g.problem().unwrap().contains("40"));
    g.name = "Ok".into();
    g.slug = "Not A Slug".into();
    assert_eq!(g.slug_state(), SlugState::Invalid);
    assert!(g.problem().is_some());
    g.slug = "taken".into();
    std::fs::create_dir_all(dir.join("taken")).unwrap();
    assert_eq!(g.slug_state(), SlugState::Exists);
    assert!(g.problem().unwrap().contains("already exists"));
    g.slug = "free".into();
    g.resolution = (0, 180);
    assert!(g.problem().unwrap().contains("resolution"));
    g.resolution = RESOLUTIONS[0];
    assert_eq!(g.problem(), None);
}

#[test]
fn create_writes_the_template_with_the_games_name_and_window() {
    let dir = temp_dir("create");
    let mut g = game(&dir, "Lantern Run", "platformer");
    g.resolution = (320, 180);
    g.pixel = true;
    let path = g.create().unwrap();
    assert_eq!(path, dir.join("lantern-run"));

    let project =
        Project::from_ron(&std::fs::read_to_string(path.join(PROJECT_FILE)).unwrap()).unwrap();
    assert_eq!(project.name, "Lantern Run");
    assert_eq!(project.slug, "lantern-run");
    assert_eq!(project.window.virtual_resolution, Some((320, 180)));
    assert_eq!((project.window.width, project.window.height), (960, 540));
    assert_eq!(window_scale((1280, 720)), 1);

    let scene = std::fs::read_to_string(path.join("scenes/main.escene")).unwrap();
    assert!(scene.contains("uid://lantern_run_main"), "{scene}");
    let tiles = std::fs::read_to_string(path.join("tiles/ground.etileset")).unwrap();
    assert!(tiles.contains("filter: Nearest"));
    assert!(path.join("scripts/player.luau").is_file());

    // Nothing hidden is left next to it, and a second Create refuses.
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["lantern-run"]);
    assert!(
        g.create()
            .unwrap_err()
            .to_string()
            .contains("already exists")
    );
}

#[test]
fn an_empty_game_s_camera_looks_at_the_middle_of_its_canvas() {
    // The scene view frames the canvas from (0, 0); a camera there would
    // show its top-left corner in the middle of the game's screen.
    let dir = temp_dir("camera");
    for ((w, h), at) in [
        ((320, 180), "Vec2(160.0, 90.0)"),
        ((960, 540), "Vec2(480.0, 270.0)"),
    ] {
        let mut g = game(&dir, &format!("Camera {w}"), "empty");
        g.resolution = (w, h);
        let path = g.create().unwrap();
        let scene = std::fs::read_to_string(path.join("scenes/main.escene")).unwrap();
        let camera = &scene[scene.find("name: \"Camera2D\"").unwrap()..];
        assert!(camera.contains(&format!("\"position\": {at}")), "{scene}");
    }
}

#[test]
fn a_smooth_game_gets_linear_tiles_and_a_missing_location_is_made() {
    let dir = temp_dir("smooth").join("not/yet/here");
    let mut g = game(&dir, "Soft", "platformer");
    g.pixel = false;
    let path = g.create().unwrap();
    let tiles = std::fs::read_to_string(path.join("tiles/ground.etileset")).unwrap();
    assert!(tiles.contains("filter: Linear"), "{tiles}");
}

#[test]
fn a_created_game_opens_on_its_main_scene_with_its_canvas_and_actions() {
    let dir = temp_dir("open");
    for (template, nodes) in [
        ("empty", vec!["Main", "Camera2D"]),
        (
            "platformer",
            vec!["Main", "Ground", "Player", "Body", "Look", "Camera2D"],
        ),
    ] {
        let mut g = game(&dir, &format!("Open {template}"), template);
        g.resolution = (640, 360);
        let path = g.create().unwrap();
        let opened = open_project(&path, Arc::new(classes())).unwrap();
        assert_eq!(opened.dir, path);
        let app = &opened.app;
        let names: Vec<String> = app.doc.outline().iter().map(|r| r.name.clone()).collect();
        assert_eq!(names, nodes, "{template}");
        assert_eq!(app.viewport, Some(Vec2::new(640.0, 360.0)));
        let actions = app.action_map.as_ref().unwrap();
        assert!(actions.get("ui_accept").is_some());
        assert_eq!(actions.get("jump").is_some(), template == "platformer");
        // Instance paths are project-relative, as the player reads them.
        assert_eq!(app.scene_root, Some(path.clone()));
        assert_eq!(app.scenes, ["scenes/main.escene"]);
        assert_eq!(app.project.as_ref().unwrap().1, format!("Open {template}"));
    }
}

/// Each template's main scene, as a new game gets it, saves back
/// byte for byte (the lossless check every engine scene has).
#[test]
fn a_new_games_main_scene_saves_back_unchanged() {
    let dir = temp_dir("lossless");
    for t in TEMPLATES {
        let path = game(&dir, &format!("Round {}", t.id), t.id)
            .create()
            .unwrap();
        let scene = path.join("scenes/main.escene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut opened = open_project(&path, Arc::new(classes())).unwrap();
        opened.app.doc.save().unwrap();
        assert_eq!(std::fs::read_to_string(&scene).unwrap(), text, "{}", t.id);
    }
}

#[test]
fn a_folder_without_a_project_does_not_open() {
    let dir = temp_dir("noproject");
    assert_eq!(project_dir(&dir), None);
    let err = open_project(&dir, Arc::new(classes()))
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("game.eproject"), "{err}");
}

// --- The recent list ---------------------------------------------------------

#[test]
fn the_recent_list_keeps_ten_most_recent_first_and_survives_a_restart() {
    let dir = temp_dir("recent");
    let store = Storage::in_dir("ember-editor", &dir);
    let mut recent = RecentGames::load(&store);
    assert!(recent.games.is_empty());
    for i in 0..12 {
        recent.touch(&format!("Game {i}"), &dir.join(format!("g{i}")), 100 + i);
    }
    recent.touch("Game 3", &dir.join("g3"), 500);
    assert_eq!(recent.games.len(), MAX_RECENT);
    assert_eq!(recent.games[0].name, "Game 3");
    assert_eq!(recent.games[1].name, "Game 11");
    assert!(recent.games.iter().all(|g| g.name != "Game 0"));
    assert!(recent.remove(&dir.join("g11")));
    assert!(!recent.remove(&dir.join("g11")));
    recent.last_location = Some(dir.clone());
    assert!(recent.save(&store));
    assert_eq!(RecentGames::load(&store), recent);
}

#[test]
fn ages_read_as_words() {
    assert_eq!(ago(1000, 1010), "just now");
    assert_eq!(ago(0, 300), "5 min ago");
    assert_eq!(ago(0, 3 * 3600), "3 h ago");
    assert_eq!(ago(0, 100_000), "yesterday");
    assert_eq!(ago(0, 3 * 86_400), "3 days ago");
}

// --- Launch ------------------------------------------------------------------

#[test]
fn the_command_opens_the_start_screen_a_project_or_a_scene() {
    let none: [&str; 0] = [];
    assert_eq!(Launch::parse(none), Ok(Launch::Start));
    assert_eq!(
        Launch::parse(["a/b.escene", "--print"]),
        Ok(Launch::Scene {
            scene: "a/b.escene".into(),
            print: true
        })
    );
    let dir = temp_dir("launch");
    let path = game(&dir, "Launch", "empty").create().unwrap();
    let as_string = path.display().to_string();
    assert_eq!(
        Launch::parse([as_string.as_str()]),
        Ok(Launch::Project(path.clone()))
    );
    let file = path.join(PROJECT_FILE).display().to_string();
    assert_eq!(Launch::parse([file.as_str()]), Ok(Launch::Project(path)));
    let bare = dir.display().to_string();
    assert!(
        Launch::parse([bare.as_str()])
            .unwrap_err()
            .contains("not a game folder")
    );
    assert!(Launch::parse(["--print"]).is_err());
    assert!(Launch::parse(["--frobnicate"]).is_err());
}

// --- The screen, headless ------------------------------------------------------

fn step(w: &mut Window, input: Input) -> bool {
    w.set_input(input);
    let running = w.process(1.0 / 60.0);
    w.draw();
    running
}

fn idle(w: &mut Window) -> bool {
    step(w, Input::default())
}

fn open_window(store: Storage) -> Window {
    let screen = StartScreen::new(classes(), store);
    let mut w = SceneLoop::new(
        build_start_tree(screen),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(w.init());
    w.draw();
    idle(&mut w);
    idle(&mut w);
    w
}

fn screen(w: &Window) -> Option<&StartScreen> {
    let root = w.tree.root()?;
    w.tree.get(root)?.as_any().downcast_ref()
}

fn editor(w: &Window) -> Option<&EditorApp> {
    let root = w.tree.root()?;
    w.tree.get(root)?.as_any().downcast_ref()
}

#[track_caller]
fn click(w: &mut Window, id: NodeId) {
    let r = w
        .tree
        .get_as::<Button>(id)
        .unwrap_or_else(|| panic!("{id:?}"))
        .rect();
    assert!(r.w > 0.0 && r.h > 0.0, "laid out: {r:?}");
    let pos = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let at = |pressed, down, released| Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        ..Input::default()
    };
    step(w, at(true, true, false));
    step(w, at(false, false, true));
    // The screen acts on the click; buttons it builds are laid out a
    // frame later.
    idle(w);
    idle(w);
}

/// Focus `field` with a click, clear it and type `text`, as a person.
fn type_into(w: &mut Window, field: NodeId, text: &str) {
    let r = w.tree.get_as::<TextInput>(field).unwrap().rect();
    let pos = Vec2::new(r.x + r.w - 2.0, r.y + r.h / 2.0);
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            w,
            Input {
                mouse_pos: pos,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    let len = w
        .tree
        .get_as::<TextInput>(field)
        .unwrap()
        .text()
        .chars()
        .count();
    for _ in 0..len {
        step(
            w,
            Input {
                keys_pressed: vec![Key::Backspace],
                keys_down: vec![Key::Backspace],
                ..Input::default()
            },
        );
    }
    step(
        w,
        Input {
            chars_typed: text.chars().collect(),
            ..Input::default()
        },
    );
    idle(w);
}

fn press(w: &mut Window, held: &[Key], key: Key) -> bool {
    let mut down = held.to_vec();
    down.push(key);
    let running = step(
        w,
        Input {
            keys_pressed: vec![key],
            keys_down: down,
            ..Input::default()
        },
    );
    idle(w) && running
}

fn label(w: &Window, id: NodeId) -> String {
    w.tree.get_as::<Label>(id).unwrap().text.clone()
}

fn button(w: &Window, id: NodeId) -> &Button {
    w.tree.get_as::<Button>(id).unwrap()
}

#[test]
fn new_game_from_the_start_screen_creates_opens_and_remembers_it() {
    let home = temp_dir("screen");
    let store = Storage::in_dir("ember-editor", home.join("config"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    let location = home.join("games");
    RecentGames {
        games: Vec::new(),
        last_location: Some(location.clone()),
    }
    .save(&store);
    let mut w = open_window(store.clone());
    let ui = screen(&w).unwrap().ui.clone().unwrap();
    // An empty list says so.
    assert_eq!(screen(&w).unwrap().rows.len(), 1);

    click(&mut w, ui.new_game);
    let s = screen(&w).unwrap();
    assert!(s.popup_open(&w.tree));
    assert_eq!(s.form.as_ref().unwrap().location, location);

    // The slug follows the name until it is typed by hand.
    type_into(&mut w, ui.name_field, "Ember Hop");
    let form = screen(&w).unwrap().form.clone().unwrap();
    assert_eq!(form.name, "Ember Hop");
    assert_eq!(form.slug, "ember-hop");
    assert_eq!(
        w.tree.get_as::<TextInput>(ui.slug_field).unwrap().text(),
        "ember-hop"
    );
    assert_eq!(label(&w, ui.slug_state), "✓");
    assert_eq!(
        label(&w, ui.path_text),
        short_path(&location.join("ember-hop"), PATH_CHARS)
    );

    // A bad slug disables Create and says why.
    type_into(&mut w, ui.slug_field, "Bad Slug");
    assert!(button(&w, ui.create).is_disabled());
    assert!(!label(&w, ui.error_text).is_empty());
    type_into(&mut w, ui.slug_field, "hop");
    type_into(&mut w, ui.name_field, "Ember Hop 2");
    assert_eq!(screen(&w).unwrap().form.as_ref().unwrap().slug, "hop");
    assert!(!button(&w, ui.create).is_disabled());

    // Platformer at 320×180: pixel filter by default.
    click(&mut w, ui.templates[1]);
    click(&mut w, ui.resolutions[0]);
    let form = screen(&w).unwrap().form.clone().unwrap();
    assert_eq!(form.template, 1);
    assert_eq!(form.resolution, (320, 180));
    assert!(form.pixel);
    assert!(button(&w, ui.templates[1]).selected);
    assert_eq!(
        w.tree.get_as::<TextInput>(ui.width_field).unwrap().text(),
        "320"
    );
    assert_eq!(label(&w, ui.template_text), TEMPLATES[1].description);

    click(&mut w, ui.create);
    idle(&mut w);
    let app = editor(&w).expect("the editor replaced the start screen");
    assert_eq!(app.status, "Created Ember Hop 2");
    assert_eq!(app.viewport, Some(Vec2::new(320.0, 180.0)));
    assert!(app.doc.path().unwrap().ends_with("hop/scenes/main.escene"));
    assert!(panel::<MenuBar>(&w.tree).is_some());
    let recent = RecentGames::load(&store);
    assert_eq!(recent.games[0].name, "Ember Hop 2");
    assert_eq!(recent.games[0].path, location.join("hop"));

    // File › Close Game comes back to the start screen, listing it.
    let close = menu_item(&w, &EditorCommand::Leave(StartMode::Home));
    click_menu(&mut w, "File", close);
    let s = screen(&w).expect("back on the start screen");
    assert_eq!(s.status, "Closed Ember Hop 2");
    assert_eq!(s.rows.len(), 1);
    assert_eq!(s.rows[0].path, location.join("hop"));
    assert!(s.rows[0].remove.is_none());

    // A recent row opens it again.
    let open = s.rows[0].open;
    assert_eq!(button(&w, open).text, "Ember Hop 2");
    click(&mut w, open);
    idle(&mut w);
    assert_eq!(editor(&w).unwrap().status, "Opened Ember Hop 2");
}

fn menu_item(w: &Window, command: &EditorCommand) -> NodeId {
    let menu = panel::<MenuBar>(&w.tree).unwrap();
    menu.menus
        .iter()
        .flat_map(|m| &m.items)
        .find(|(_, c)| c == command)
        .map(|(b, _)| *b)
        .unwrap()
}

fn click_menu(w: &mut Window, title: &str, item: NodeId) {
    let menu = panel::<MenuBar>(&w.tree).unwrap().clone();
    let title = menu.menus.iter().find(|m| m.title == title).unwrap().button;
    click(w, title);
    click(w, item);
    idle(w);
}

#[test]
fn escape_and_cancel_close_the_form_without_writing() {
    let home = temp_dir("cancel");
    let store = Storage::in_dir("ember-editor", &home);
    RecentGames {
        games: Vec::new(),
        last_location: Some(home.join("games")),
    }
    .save(&store);
    let mut w = open_window(store);
    let ui = screen(&w).unwrap().ui.clone().unwrap();
    press(&mut w, &[Key::LeftControl, Key::LeftShift], Key::N);
    assert!(screen(&w).unwrap().form.is_some());
    press(&mut w, &[], Key::Escape);
    assert!(screen(&w).unwrap().form.is_none());
    assert!(!screen(&w).unwrap().popup_open(&w.tree));
    click(&mut w, ui.new_game);
    click(&mut w, ui.cancel);
    assert!(screen(&w).unwrap().form.is_none());
    assert!(!home.join("games").exists(), "nothing written");
    // Escape on the start screen itself does not quit.
    assert!(press(&mut w, &[], Key::Escape));
}

#[test]
fn browse_picks_the_location_and_open_game_opens_a_project_folder() {
    let home = temp_dir("browse");
    let store = Storage::in_dir("ember-editor", home.join("config"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    let games = home.join("games");
    std::fs::create_dir_all(games.join("plain")).unwrap();
    let made = game(&games, "Found", "empty").create().unwrap();
    RecentGames {
        games: Vec::new(),
        last_location: Some(home.clone()),
    }
    .save(&store);
    let mut w = open_window(store);
    let ui = screen(&w).unwrap().ui.clone().unwrap();

    // Browse… from the form: into games/, choose it.
    click(&mut w, ui.new_game);
    click(&mut w, ui.browse);
    let s = screen(&w).unwrap();
    assert_eq!(s.browse, Some((BrowseFor::Location, home.clone())));
    let into = s.folders.iter().find(|(_, p)| *p == games).unwrap().0;
    click(&mut w, into);
    let s = screen(&w).unwrap();
    assert_eq!(s.browse.as_ref().unwrap().1, games);
    let listed: Vec<_> = s.folders.iter().map(|(_, p)| p.clone()).collect();
    assert_eq!(listed, [made.clone(), games.join("plain")]);
    assert!(button(&w, s.folders[0].0).text.starts_with('◆'));
    click(&mut w, ui.choose);
    let s = screen(&w).unwrap();
    assert!(s.browse.is_none());
    assert_eq!(s.form.as_ref().unwrap().location, games);
    assert_eq!(
        w.tree
            .get_as::<TextInput>(ui.location_field)
            .unwrap()
            .text(),
        games.display().to_string()
    );
    assert!(label(&w, ui.browser_path).chars().count() <= PATH_CHARS);
    click(&mut w, ui.cancel);

    // Open Game…: Open stays disabled until the folder is a game.
    click(&mut w, ui.open_game);
    let s = screen(&w).unwrap();
    assert_eq!(s.browse.as_ref().unwrap().0, BrowseFor::Game);
    assert!(button(&w, ui.choose).is_disabled());
    let into = s.folders.iter().find(|(_, p)| *p == games).unwrap().0;
    click(&mut w, into);
    assert!(button(&w, ui.choose).is_disabled());
    let into = screen(&w).unwrap().folders[0].0;
    click(&mut w, into);
    assert!(!button(&w, ui.choose).is_disabled());
    click(&mut w, ui.choose);
    idle(&mut w);
    let app = editor(&w).expect("opened");
    assert_eq!(app.project.as_ref().unwrap().0, made);
}

#[test]
fn a_missing_game_shows_dim_with_remove_from_list() {
    let home = temp_dir("missing");
    let store = Storage::in_dir("ember-editor", &home);
    let mut recent = RecentGames::default();
    recent.touch("Gone", &home.join("gone"), 1);
    recent.save(&store);
    let mut w = open_window(store.clone());
    let row = screen(&w).unwrap().rows[0].clone();
    assert!(button(&w, row.open).is_disabled());
    assert!(button(&w, row.open).hint.contains("missing"));
    click(&mut w, row.remove.unwrap());
    assert!(RecentGames::load(&store).games.is_empty());
    let s = screen(&w).unwrap();
    assert!(s.status.contains("Removed"));
    assert_eq!(s.rows.len(), 1, "the empty-list caption");
}

#[test]
fn closing_a_dirty_game_asks_first() {
    let home = temp_dir("dirty");
    let store = Storage::in_dir("ember-editor", home.join("config"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    let path = game(&home, "Dirty", "empty").create().unwrap();
    let opened = open_project(&path, Arc::new(classes())).unwrap();
    let mut w = SceneLoop::new(
        ember_editor::app::build_app_tree(opened.app.with_storage(store)),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(w.init());
    w.draw();
    idle(&mut w);
    // Rename the root to dirty the document.
    let root = editor(&w).unwrap().doc.root();
    let tree_root = w.tree.root().unwrap();
    w.tree
        .get_mut(tree_root)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<EditorApp>()
        .unwrap()
        .doc
        .apply(ember_editor::Command::RenameNode {
            node: root,
            before: "Main".into(),
            after: "Renamed".into(),
        })
        .unwrap();
    assert!(editor(&w).unwrap().doc.is_dirty());
    press(&mut w, &[Key::LeftSuper, Key::LeftShift], Key::N);
    let alert = panel::<ember_editor::app::UnsavedAlert>(&w.tree)
        .unwrap()
        .alert
        .clone();
    assert!(alert.is_open(&w.tree), "the unsaved-changes alert");
    assert_eq!(label(&w, alert.title), "Save the changes to main.escene?");
    assert_eq!(
        label(&w, alert.lines[0]),
        "You are making a new game. Without saving, your"
    );
    assert_eq!(button(&w, alert.primary).text, "Save");
    click(&mut w, alert.primary);
    idle(&mut w);
    let s = screen(&w).expect("on the start screen");
    assert!(s.form.is_some(), "New Game… opened the form");
    let saved = std::fs::read_to_string(path.join("scenes/main.escene")).unwrap();
    assert!(saved.contains("Renamed"));
}

#[test]
fn long_paths_are_shortened_from_the_front() {
    let p = Path::new("/a/very/long/path/to/some/deeply/nested/folder/of/games/my-game");
    let short = short_path(p, 24);
    assert_eq!(short.chars().count(), 24);
    assert!(
        short.starts_with('…') && short.ends_with("games/my-game"),
        "{short}"
    );
    assert_eq!(short_path(Path::new("/tmp/x"), 24), "/tmp/x");
}

#[test]
fn a_scene_path_inside_a_game_opens_with_its_game() {
    use ember_editor::project::{open_project_on, project_of_scene};
    let dir = temp_dir("scene-path");
    let path = game(&dir, "Scene Path", "platformer").create().unwrap();
    let nested = path.join("scenes/levels");
    std::fs::create_dir_all(&nested).unwrap();
    let level = nested.join("one.escene");
    std::fs::copy(path.join("scenes/main.escene"), &level).unwrap();

    let found = project_of_scene(&level).expect("the game above the scene");
    assert_eq!(found, path.canonicalize().unwrap());
    let level = level.canonicalize().unwrap();
    let opened = open_project_on(&found, Some(&level), Arc::new(classes())).unwrap();
    assert_eq!(opened.app.doc.path(), Some(level.as_path()));
    // Nested scenes are named from the game folder, not the scene's.
    assert_eq!(opened.app.scene_root, Some(found));

    // A scene outside any game opens on its own, as before.
    let alone = dir.join("alone.escene");
    std::fs::copy(&level, &alone).unwrap();
    assert_eq!(project_of_scene(&alone), None);
}

#[test]
fn removing_a_game_keeps_the_list_in_place_and_names_it() {
    let home = temp_dir("remove-layout");
    let store = Storage::in_dir("ember-editor", &home);
    let mut recent = RecentGames::default();
    // A long path, as a real one: its message must not widen the column.
    let deep = home.join("a-long-folder-name/another-long-folder-name/and-one-more");
    for (i, n) in ["Alpha", "Gone", "Beta"].iter().enumerate() {
        let p = deep.join(n.to_lowercase());
        if *n != "Gone" {
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("game.eproject"), "").unwrap();
        }
        recent.touch(n, &p, i as u64);
    }
    recent.save(&store);
    let mut w = open_window(store.clone());
    let s = screen(&w).unwrap();
    let x = button(&w, s.rows[0].open).rect().x;
    let gone = s.rows.iter().find_map(|r| r.remove).unwrap();
    click(&mut w, gone);
    idle(&mut w);
    let s = screen(&w).unwrap();
    assert_eq!(s.rows.len(), 2);
    for r in &s.rows {
        assert_eq!(
            button(&w, r.open).rect().x,
            x,
            "the list stays where it was"
        );
    }
    assert_eq!(s.status, "Removed Gone from the list");
}

#[test]
fn the_popups_sit_in_the_middle_and_the_folder_list_grows_with_the_window() {
    use ember_editor::app::start::browser_list_height;
    assert_eq!(browser_list_height(700.0), 700.0 - 64.0 - 196.0);
    assert_eq!(browser_list_height(300.0), 260.0, "never below its least");
    assert_eq!(browser_list_height(2000.0), 520.0, "nor above its most");

    let home = temp_dir("popups");
    let store = Storage::in_dir("ember-editor", home.join("config"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    let mut w = open_window(store);
    let ui = screen(&w).unwrap().ui.clone().unwrap();
    let rect = |w: &Window, id| w.tree.get_as::<Panel>(id).unwrap().rect();
    let centred = |r: Rect| {
        assert!((r.x - (1100.0 - r.x - r.w)).abs() <= 1.0, "{r:?}");
        assert!((r.y - (700.0 - r.y - r.h)).abs() <= 1.0, "{r:?}");
    };
    click(&mut w, ui.new_game);
    idle(&mut w);
    centred(rect(&w, ui.card));
    click(&mut w, ui.cancel);
    click(&mut w, ui.open_game);
    idle(&mut w);
    centred(rect(&w, ui.browser_card));
    let list = w
        .tree
        .get_as::<ScrollContainer>(ui.browser_scroll)
        .unwrap()
        .rect();
    assert_eq!(list.h, browser_list_height(700.0));
}

#[test]
fn the_new_game_form_and_the_folder_browser_close_with_their_cross() {
    let home = temp_dir("cross");
    let store = Storage::in_dir("ember-editor", &home);
    RecentGames {
        games: Vec::new(),
        last_location: Some(home.join("games")),
    }
    .save(&store);
    let mut w = open_window(store);
    let ui = screen(&w).unwrap().ui.clone().unwrap();
    click(&mut w, ui.new_game);
    assert_eq!(button(&w, ui.close).base().tooltip, "Close (Esc)");
    // At the card's top right, level with the title.
    let card = w.tree.get_as::<Panel>(ui.card).unwrap().rect();
    let cross = button(&w, ui.close).rect();
    assert!(cross.x > card.x + card.w * 0.8, "{cross:?} in {card:?}");
    assert!(cross.y < card.y + 40.0, "{cross:?} in {card:?}");
    // The fields reach the card's right padding, as the cross's × does.
    let name = w.tree.get_as::<TextInput>(ui.name_field).unwrap().rect();
    assert!(
        (card.x + card.w) - (name.x + name.w) <= 25.0,
        "{name:?} in {card:?}"
    );
    click(&mut w, ui.close);
    assert!(screen(&w).unwrap().form.is_none());
    assert!(!home.join("games").exists(), "nothing written");

    click(&mut w, ui.open_game);
    assert!(screen(&w).unwrap().browse.is_some());
    assert_eq!(button(&w, ui.browser_close).base().tooltip, "Close (Esc)");
    click(&mut w, ui.browser_close);
    assert!(screen(&w).unwrap().browse.is_none());
    assert!(!screen(&w).unwrap().popup_open(&w.tree));
}

#[test]
fn the_start_screen_offers_every_built_in_demo_with_its_length() {
    let home = temp_dir("demos");
    let store = Storage::in_dir("ember-editor", home.join("config"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    let w = open_window(store);
    let ui = screen(&w).unwrap().ui.clone().unwrap();
    let demos = ember_editor::demo::BUILT_IN;
    assert_eq!(ui.demos.len(), demos.len());
    for (&id, demo) in ui.demos.iter().zip(demos) {
        let b = button(&w, id);
        let name = demo.title.strip_prefix("Demo: ").unwrap();
        assert!(b.text.ends_with(name), "{:?} for {:?}", b.text, demo.title);
        assert_eq!(b.hint, demo.length);
    }
    let _ = std::fs::remove_dir_all(home);
}
