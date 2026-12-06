//! On mocks: the title screen, the level select, and the
//! persistent `Progress` (ADR-059) that remembers bests, stars, open
//! levels and the sound switch across scene changes and runs.

use ember::input::{TouchPhase, TouchPoint};
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer, RecordedAudioCall};
use ember::stdlib::storage::Storage;
use moon_gate::Dir;
use moon_gate::menu::{self, Entry, LevelSelect, TileState, Title};
use moon_gate::progress::{PROGRESS, Progress, SAVE_KEY, SaveData};
use moon_gate::scene::{self, Courtyard, LEVEL_FILES};
use std::path::PathBuf;

type Game = SceneLoop<MockRenderer, MockAudio>;

fn boot(storage: Option<Storage>) -> Game {
    let mut g = SceneLoop::new(
        scene::boot_tree(storage),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, scene::CANVAS.x, scene::CANVAS.y),
    )
    .with_class_db(scene::classes())
    .with_action_map(scene::action_map());
    assert!(g.init());
    g
}

fn temp_storage(name: &str) -> (Storage, PathBuf) {
    let dir = std::env::temp_dir().join(format!("moon_gate_g4_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Storage::in_dir("moon-gate", &dir), dir)
}

fn frame(g: &mut Game, input: Input) {
    g.set_input(input);
    g.process(1.0 / 60.0);
    g.set_input(Input::default());
    g.process(1.0 / 60.0);
}

fn press(g: &mut Game, key: Key) {
    frame(
        g,
        Input {
            keys_pressed: vec![key],
            keys_down: vec![key],
            ..Default::default()
        },
    );
}

fn click(g: &mut Game, at: Vec2) {
    frame(
        g,
        Input {
            mouse_pos: at,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Default::default()
        },
    );
}

fn tap(g: &mut Game, at: Vec2) {
    frame(
        g,
        Input {
            touch_points: vec![TouchPoint::new(1, at, TouchPhase::Started)],
            ..Default::default()
        },
    );
}

fn center(r: Rect) -> Vec2 {
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn root_as<T: Node>(g: &Game) -> Option<&T> {
    g.tree.get_as::<T>(g.tree.root()?)
}

fn progress(g: &Game) -> &Progress {
    g.tree
        .persistent::<Progress>(PROGRESS)
        .expect("booted with Progress")
}

fn key(dir: Dir) -> Key {
    match dir {
        Dir::Up => Key::Up,
        Dir::Down => Key::Down,
        Dir::Left => Key::Left,
        Dir::Right => Key::Right,
    }
}

/// Win the level on screen in par, by its solver's moves.
fn win(g: &mut Game) {
    let level = root_as::<Courtyard>(g)
        .unwrap()
        .game
        .as_ref()
        .unwrap()
        .level()
        .clone();
    for dir in moon_gate::solve(&level).unwrap() {
        press(g, key(dir));
    }
    assert!(
        root_as::<Courtyard>(g)
            .unwrap()
            .game
            .as_ref()
            .unwrap()
            .is_won()
    );
}

fn plays(g: &Game) -> usize {
    g.audio()
        .calls()
        .iter()
        .filter(|c| matches!(c, RecordedAudioCall::Play { .. }))
        .count()
}

// --- Progress rules -----------------------------------------------------------

#[test]
fn a_fresh_game_opens_the_first_level_only() {
    let p = Progress::load(None);
    assert!(p.is_open(0));
    assert!((1..LEVEL_FILES.len()).all(|i| !p.is_open(i)));
    assert_eq!((p.stars(), p.solved(), p.next_to_play()), (0, 0, 0));
    assert!(!p.is_open(LEVEL_FILES.len()));
}

#[test]
fn solving_opens_the_next_two_and_stars_need_par() {
    let mut p = Progress::load(None);
    let info = scene::level_info();
    // Over par: solved, no star.
    assert!(p.record(info[0].id, info[0].par as usize + 3));
    assert!(p.is_solved(0) && !p.has_star(0));
    assert!(p.is_open(1) && p.is_open(2) && !p.is_open(3));
    assert_eq!(p.next_to_play(), 1);
    // A worse count is not kept; a better one is, and wins the star.
    assert!(!p.record(info[0].id, info[0].par as usize + 5));
    assert!(p.record(info[0].id, info[0].par as usize));
    assert_eq!(p.best(info[0].id), Some(info[0].par));
    assert!(p.has_star(0));
    assert_eq!((p.stars(), p.solved()), (1, 1));
    // Skipping level 1: level 2 solved still opens 3 and 4.
    p.record(info[2].id, 99);
    assert!(p.is_open(3) && p.is_open(4) && !p.is_open(5));
    assert_eq!(p.next_to_play(), 1, "the first open level not solved");
}

#[test]
fn when_all_are_solved_next_to_play_is_the_first_without_a_star() {
    let mut p = Progress::load(None);
    for (i, info) in scene::level_info().iter().enumerate() {
        let moves = if i == 7 { info.par + 1 } else { info.par };
        p.record(info.id, moves as usize);
    }
    assert_eq!(p.solved(), LEVEL_FILES.len());
    assert_eq!(p.stars(), LEVEL_FILES.len() - 1);
    assert_eq!(p.next_to_play(), 7);
}

#[test]
fn level_info_has_every_level_with_its_chapter_title_and_par() {
    let info = scene::level_info();
    assert_eq!(info.len(), 25);
    assert_eq!(
        (
            info[0].id,
            info[0].chapter,
            info[0].title.as_str(),
            info[0].par
        ),
        ("1-01", 1, "First Light", 3)
    );
    assert_eq!(info.iter().filter(|l| l.chapter == 3).count(), 8);
    assert!(info.iter().all(|l| l.par > 0 && !l.title.is_empty()));
}

#[test]
fn progress_is_saved_and_loaded_again() {
    let (storage, dir) = temp_storage("save");
    let mut p = Progress::load(Some(storage.clone()));
    p.record("1-01", 3);
    p.record("1-02", 9);
    assert!(p.toggle_mute());
    let saved: SaveData = storage.load(SAVE_KEY).unwrap();
    assert_eq!(saved, p.data);
    let again = Progress::load(Some(storage));
    assert_eq!(again.data, p.data);
    assert!(again.is_muted());
    assert_eq!(again.cursor, again.next_to_play());
    assert_eq!(again.next_to_play(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_broken_save_starts_fresh() {
    let (storage, dir) = temp_storage("broken");
    std::fs::write(dir.join(format!("{SAVE_KEY}.ron")), "not ron (").unwrap();
    let p = Progress::load(Some(storage));
    assert_eq!(p.data, SaveData::default());
    std::fs::remove_dir_all(dir).unwrap();
}

// --- Title and level select ---------------------------------------------------

#[test]
fn the_game_boots_on_the_title_with_a_persistent_progress() {
    let g = boot(None);
    assert!(root_as::<Title>(&g).is_some());
    let id = g.tree.find_persistent(PROGRESS).unwrap();
    assert!(g.tree.is_persistent(id));
    assert!(progress(&g).kit.is_some(), "the kit is made once, at boot");
    let title = root_as::<Title>(&g).unwrap();
    assert!(title.kit.is_some() && title.spirit.is_some());
}

#[test]
fn play_starts_the_next_level_to_play() {
    let mut g = boot(None);
    press(&mut g, Key::Enter);
    let c = root_as::<Courtyard>(&g).expect("Play opens a level");
    assert_eq!(c.id(), "1-01");
    // The level uses the kit of Progress: no second set of textures.
    assert!(std::sync::Arc::ptr_eq(
        c.kit.as_ref().unwrap(),
        progress(&g).kit.as_ref().unwrap()
    ));
}

#[test]
fn the_full_loop_keeps_one_progress_and_records_the_win() {
    let (storage, dir) = temp_storage("loop");
    let mut g = boot(Some(storage.clone()));
    let id = g.tree.find_persistent(PROGRESS).unwrap();
    press(&mut g, Key::Enter); // Play
    win(&mut g);
    assert_eq!(progress(&g).best("1-01"), Some(3));
    assert!(progress(&g).has_star(0));
    assert_eq!(root_as::<Courtyard>(&g).unwrap().best, Some(3));
    // Enter: the next level; Escape: the level select on it.
    press(&mut g, Key::Enter);
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-02");
    press(&mut g, Key::Escape);
    let select = root_as::<LevelSelect>(&g).expect("Escape: level select");
    assert_eq!(select.selected, 1);
    assert_eq!(select.tiles[0], TileState::Star);
    assert_eq!(select.tiles[1], TileState::Open);
    assert_eq!(select.tiles[3], TileState::Locked);
    // Left, Enter: level 1-01 again; Escape twice: the title.
    press(&mut g, Key::Left);
    press(&mut g, Key::Enter);
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-01");
    assert_eq!(root_as::<Courtyard>(&g).unwrap().best, Some(3));
    press(&mut g, Key::Escape);
    press(&mut g, Key::Escape);
    assert!(root_as::<Title>(&g).is_some());
    assert_eq!(g.tree.find_persistent(PROGRESS), Some(id), "the same node");
    assert_eq!(root_as::<Title>(&g).unwrap().stars, 1);
    // Escape on the title quits.
    press(&mut g, Key::Escape);
    assert!(g.tree.quit_requested());
    // A new run reads the save.
    let again = boot(Some(storage));
    assert_eq!(progress(&again).best("1-01"), Some(3));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_locked_level_cannot_be_entered() {
    let mut g = boot(None);
    press(&mut g, Key::Down); // Levels
    press(&mut g, Key::Enter);
    assert!(root_as::<LevelSelect>(&g).is_some());
    press(&mut g, Key::Right);
    assert_eq!(root_as::<LevelSelect>(&g).unwrap().selected, 1);
    press(&mut g, Key::Enter);
    let select = root_as::<LevelSelect>(&g).expect("still on the level select");
    assert!(select.shake > 0.0);
    // Clicking a locked tile of chapter 3 does nothing either.
    let far = LEVEL_FILES.len() - 1;
    click(&mut g, center(LevelSelect::tile_rect(far)));
    assert_eq!(root_as::<LevelSelect>(&g).unwrap().selected, far);
    // A tap on the open first tile plays it.
    tap(&mut g, center(LevelSelect::tile_rect(0)));
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-01");
}

#[test]
fn level_select_rows_are_the_chapters() {
    let rows: Vec<f32> = (0..LEVEL_FILES.len())
        .map(|i| LevelSelect::tile_rect(i).y)
        .collect();
    for (i, info) in scene::level_info().iter().enumerate() {
        assert_eq!(LevelSelect::slot(i).0, info.chapter as usize - 1);
        let r = LevelSelect::tile_rect(i);
        assert!(r.x >= 0.0 && r.x + r.w <= scene::CANVAS.x, "{}", info.id);
    }
    assert!(rows[0] < rows[8] && rows[8] < rows[17]);
    // Down from 1-05 goes to 2-05; down from 2-09 clamps to 3-08.
    let mut p = Progress::load(None);
    for info in scene::level_info() {
        p.record(info.id, 99);
    }
    let mut g = boot(None);
    *g.tree.persistent_mut::<Progress>(PROGRESS).unwrap() = p;
    press(&mut g, Key::Down);
    press(&mut g, Key::Enter);
    for _ in 0..4 {
        press(&mut g, Key::Right);
    }
    press(&mut g, Key::Down);
    assert_eq!(root_as::<LevelSelect>(&g).unwrap().selected, 12);
    for _ in 0..4 {
        press(&mut g, Key::Right);
    }
    press(&mut g, Key::Down);
    assert_eq!(root_as::<LevelSelect>(&g).unwrap().selected, 24);
    let select = root_as::<LevelSelect>(&g).unwrap();
    assert!(select.tiles.iter().all(|t| *t == TileState::Solved));
}

#[test]
fn the_title_menu_works_with_keys_and_the_pointer() {
    let mut g = boot(None);
    // Sound: toggled by its entry and by M; saved in Progress.
    press(&mut g, Key::Down);
    press(&mut g, Key::Down);
    assert_eq!(root_as::<Title>(&g).unwrap().selected, 2);
    press(&mut g, Key::Enter);
    assert!(progress(&g).is_muted());
    press(&mut g, Key::M);
    assert!(!progress(&g).is_muted());
    // Up from the first entry wraps to Quit; a click on Levels opens it.
    press(&mut g, Key::Up);
    press(&mut g, Key::Up);
    press(&mut g, Key::Up);
    assert_eq!(
        Entry::ALL[root_as::<Title>(&g).unwrap().selected],
        Entry::Quit
    );
    click(&mut g, center(Title::entry_rect(1)));
    assert!(root_as::<LevelSelect>(&g).is_some());
    press(&mut g, Key::Escape);
    click(&mut g, center(Title::entry_rect(3)));
    assert!(g.tree.quit_requested());
}

#[test]
fn mute_silences_the_levels_and_menus() {
    let mut g = boot(None);
    press(&mut g, Key::Enter);
    let before = plays(&g);
    press(&mut g, Key::Right);
    assert!(plays(&g) > before, "a move sounds");
    press(&mut g, Key::M);
    assert!(progress(&g).is_muted());
    let before = plays(&g);
    press(&mut g, Key::Left);
    for _ in 0..60 {
        frame(&mut g, Input::default());
    }
    press(&mut g, Key::Escape);
    press(&mut g, Key::Right);
    assert_eq!(plays(&g), before, "muted: no sound at all");
}

// --- Touch: the bottom bar and tap to go on ------------------------------------

/// The centre of the bar item that fires `action`.
fn bar_item(bar: &[menu::BarItem], action: &str) -> Vec2 {
    let i = bar.iter().position(|(a, _)| *a == action).unwrap();
    center(menu::bar_rect(i, bar.len()))
}

fn moves(g: &Game) -> usize {
    root_as::<Courtyard>(g)
        .unwrap()
        .game
        .as_ref()
        .unwrap()
        .moves()
}

#[test]
fn the_bar_items_split_the_bottom_edge_and_are_found_by_a_tap() {
    for bar in [&menu::LEVEL_BAR[..], &menu::SELECT_BAR[..]] {
        let n = bar.len();
        let width: f32 = (0..n).map(|i| menu::bar_rect(i, n).w).sum();
        assert!((width - scene::CANVAS.x).abs() < 0.01);
        for (i, (action, _)) in bar.iter().enumerate() {
            let r = menu::bar_rect(i, n);
            assert!((r.y + r.h - scene::CANVAS.y).abs() < 0.01);
            assert_eq!(menu::bar_hit(bar, center(r)), Some(*action));
        }
        assert_eq!(menu::bar_hit(bar, Vec2::new(240.0, 200.0)), None);
    }
}

#[test]
fn a_level_is_played_to_the_end_with_swipes_and_taps_only() {
    let mut g = boot(None);
    tap(&mut g, center(Title::entry_rect(0))); // Play
    let bar = &menu::LEVEL_BAR;
    // A move, then undo and restart from the bar.
    press(&mut g, Key::Right);
    assert_eq!(moves(&g), 1);
    tap(&mut g, bar_item(bar, "undo"));
    assert_eq!(moves(&g), 0);
    press(&mut g, Key::Right);
    press(&mut g, Key::Down);
    tap(&mut g, bar_item(bar, "restart"));
    assert_eq!(moves(&g), 0);
    // A tap on the board does nothing before the win...
    tap(&mut g, Vec2::new(240.0, 240.0));
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-01");
    // ...and goes to the next level after it; a tap on the bar does not.
    win(&mut g);
    tap(&mut g, bar_item(bar, "mute"));
    assert!(progress(&g).is_muted());
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-01");
    tap(&mut g, Vec2::new(240.0, 240.0));
    assert_eq!(root_as::<Courtyard>(&g).unwrap().id(), "1-02");
    // Levels, then the title, from the bars.
    tap(&mut g, bar_item(bar, "back"));
    assert!(root_as::<LevelSelect>(&g).is_some());
    tap(&mut g, bar_item(&menu::SELECT_BAR, "mute"));
    assert!(!progress(&g).is_muted());
    tap(&mut g, bar_item(&menu::SELECT_BAR, "back"));
    assert!(root_as::<Title>(&g).is_some());
}

#[test]
fn the_title_offers_quit_on_native_only() {
    assert_eq!(
        Entry::ALL.contains(&Entry::Quit),
        cfg!(not(target_arch = "wasm32"))
    );
}
