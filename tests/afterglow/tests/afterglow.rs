//! Afterglow is a project folder with no Rust:
//! Luau scripts on built-in nodes. These tests play it headless on mocks,
//! through the same path as `ember-player`: the hearth opens, a bot runs
//! course 1 through its door, the route is saved, an afterglow is bought
//! at the door and earns while the spark is elsewhere; Bellows' decks
//! carry the spark; the Chimney is too tall for one jump; Slag Run's
//! floor crumbles and its tunnels need the dash; Flue is climbed by
//! wall-jumps; a Kindle trades the run for heat; Cinder Sky needs the
//! glide, Updraft the vents, Crown the blink; three Kindles light the
//! forge (the ending); the balance bot's table.

use ember::ProjectRun;
use ember::assets::storage::Storage;
use ember::core::Variant;
use ember::prelude::*;
use ember::scene::{AnimatedSprite, KinematicBody2D, Node2D, PathFollow2D, SceneLoop, TileMap};
use ember::servers::{MockAudio, MockRenderer};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const AFTERGLOW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/afterglow");
const DT: f32 = 1.0 / 60.0;

type Game = SceneLoop<MockRenderer, MockAudio>;

/// The game, past the title screen and the intro: in the hearth.
fn start() -> Game {
    let mut game = title();
    goto(&mut game, "scenes/hearth.escene");
    game
}

/// The game as it opens: the title screen, with saves of its own (a
/// fresh folder: no save yet).
fn title() -> Game {
    title_in(&saves_dir())
}

/// A new, empty save folder for one game (or one test's games).
fn saves_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "afterglow-saves-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The game as it opens, saving in `saves`: what the last game there
/// saved is read by the title screen.
fn title_in(saves: &Path) -> Game {
    let (p, assets) = ProjectRun::new(AFTERGLOW).load().expect("afterglow loads");
    let p = p.with_storage(Storage::in_dir("afterglow", saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game
}

/// The game in the hearth, where F1 opens the dev panel.
fn start_dev() -> Game {
    let mut game = start();
    goto(&mut game, "scenes/hearth.escene");
    game
}

fn node(game: &Game, path: &str) -> NodeId {
    let root = game.tree.root().unwrap();
    game.tree
        .find(root, path)
        .unwrap_or_else(|| panic!("{path}"))
}

fn has(game: &Game, path: &str) -> bool {
    game.tree
        .root()
        .and_then(|r| game.tree.find(r, path))
        .is_some()
}

/// Changes scene the way a door does, and lets it settle.
fn goto(game: &mut Game, scene: &str) {
    game.tree.change_scene(scene);
    for _ in 0..3 {
        frame(game, &[], &[]);
    }
    settle(game);
}

fn idle(game: &mut Game, frames: usize) {
    for _ in 0..frames {
        frame(game, &[], &[]);
    }
}

/// Walks to `path`'s x, stops, and presses Use.
fn walk_and_use(game: &mut Game, path: &str) {
    let target = game.tree.global_position(node(game, path)).x;
    for _ in 0..600 {
        let x = spark(game).transform.position.x;
        if (x - target).abs() < 3.0 {
            break;
        }
        let dir = if x < target { "right" } else { "left" };
        frame(game, &[dir], &[]);
    }
    idle(game, 20);
    frame(game, &[], &["use"]);
    idle(game, 3);
    settle(game);
}

/// Closes any story card on screen (a card pauses the game the first
/// time a course opens, at the first afterglow, at each act).
fn settle(game: &mut Game) {
    for _ in 0..4 {
        if !visible(game, "Hud/Overlay/Ui/Card") {
            break;
        }
        frame(game, &[], &["ok"]);
        idle(game, 20);
    }
}

fn visible(game: &Game, path: &str) -> bool {
    if !has(game, path) {
        return false;
    }
    // Any node: 2D nodes and the overlay's UI controls alike.
    prop(game, path, "visible") == Some(Variant::Bool(true))
}

/// A node's property, by name.
fn prop(game: &Game, path: &str, key: &str) -> Option<Variant> {
    game.tree.get(node(game, path)).unwrap().get_property(key)
}

/// The upgrade tree (TAB): opens it on `tab` (MOVES, EMBERS, AFTERGLOWS,
/// HEARTH), with the cursor moved by the arrows onto the node whose box
/// reads `glyph`. Returns the node's cost line.
fn tree_select(game: &mut Game, tab: &str, glyph: &str) -> String {
    settle(game);
    if !visible(game, "Hud/Overlay/Ui/Tree") {
        frame(game, &[], &["upgrades"]);
    }
    assert!(visible(game, "Hud/Overlay/Ui/Tree"), "TAB opens the tree");
    let first = match tab {
        "MOVES" => "2J",
        "EMBERS" => "+1",
        "AFTERGLOWS" => "1",
        "HEARTH" => "KI",
        _ => panic!("{tab}"),
    };
    for _ in 0..4 {
        if text(game, "Hud/Overlay/Ui/Tree/Slot1/Glyph") == first {
            break;
        }
        frame(game, &[], &["tab_next"]);
    }
    assert_eq!(
        text(game, "Hud/Overlay/Ui/Tree/Slot1/Glyph"),
        first,
        "on {tab}"
    );
    let slot = (1..=11)
        .find(|i| {
            let p = format!("Hud/Overlay/Ui/Tree/Slot{i}");
            visible(game, &p) && text(game, &format!("{p}/Glyph")) == glyph
        })
        .unwrap_or_else(|| panic!("no {glyph} on {tab}"));
    for _ in 0..12 {
        // The overlay's controls are placed by `offset` (in the same Tree).
        let at = |game: &Game, p: &str| match prop(game, p, "offset") {
            Some(Variant::Vec2(v)) => v,
            other => panic!("{p}: {other:?}"),
        };
        let d = at(game, &format!("Hud/Overlay/Ui/Tree/Slot{slot}"))
            - at(game, "Hud/Overlay/Ui/Tree/Cursor");
        let key = if d.x > 1.0 {
            "right"
        } else if d.x < -1.0 {
            "left"
        } else if d.y > 1.0 {
            "less"
        } else if d.y < -1.0 {
            "more"
        } else {
            break;
        };
        frame(game, &[], &[key]);
    }
    idle(game, 1);
    text(game, "Hud/Overlay/Ui/Tree/Cost")
}

/// Buys the node (one press of Space) and returns its cost line after.
fn tree_buy(game: &mut Game, tab: &str, glyph: &str) -> String {
    tree_select(game, tab, glyph);
    frame(game, &[], &["ok"]);
    idle(game, 2);
    text(game, "Hud/Overlay/Ui/Tree/Cost")
}

fn tree_close(game: &mut Game) {
    if visible(game, "Hud/Overlay/Ui/Tree") {
        frame(game, &[], &["upgrades"]);
        idle(game, 2);
    }
    settle(game);
}

/// One frame with `down` held and `pressed` pressed this frame.
fn frame(game: &mut Game, down: &[&str], pressed: &[&str]) {
    frame_released(game, down, pressed, &[]);
}

fn frame_released(game: &mut Game, down: &[&str], pressed: &[&str], released: &[&str]) {
    let strings = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
    let actions = &mut game.input_mut().actions;
    actions.down = strings(down);
    actions.pressed = strings(pressed);
    actions.released = strings(released);
    game.process(DT);
    game.physics_process(DT);
}

fn spark_mut(game: &mut Game) -> &mut KinematicBody2D {
    let id = node(game, "Spark");
    game.tree.get_as_mut::<KinematicBody2D>(id).unwrap()
}

fn spark(game: &Game) -> &KinematicBody2D {
    game.tree
        .get_as::<KinematicBody2D>(node(game, "Spark"))
        .unwrap()
}

fn text(game: &Game, path: &str) -> String {
    // A Label2D or a UI Label.
    match prop(game, path, "text") {
        Some(Variant::String(t)) => t,
        other => panic!("{path} has no text: {other:?}"),
    }
}

/// The HUD's embers, with `num.format`'s K and M read back.
fn embers(game: &Game) -> u64 {
    let label = text(game, "Hud/Embers");
    let n = label
        .strip_prefix("EMBERS ")
        .unwrap_or_else(|| panic!("{label:?}"));
    let (digits, scale) = match n.chars().last() {
        Some('K') => (&n[..n.len() - 1], 1e3),
        Some('M') => (&n[..n.len() - 1], 1e6),
        _ => (n, 1.0),
    };
    let value: f64 = digits.parse().unwrap_or_else(|_| panic!("{label:?}"));
    (value * scale) as u64
}

fn no_errors(game: &mut Game) {
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
}

/// The ground's height in tiles under each column of course 1 (0 is a
/// pit), and whether the column is soot.
fn ground(game: &Game) -> Vec<(usize, bool)> {
    let map = game.tree.get_as::<TileMap>(node(game, "Ground")).unwrap();
    let rows = map.rows();
    let width = rows.iter().map(|r| r.chars().count()).max().unwrap();
    (0..width)
        .map(|col| {
            let mut h = 0;
            let mut soot = false;
            for row in (0..rows.len()).rev() {
                match map.cell(col, row) {
                    Some('s') => {
                        soot = true;
                        h += 1;
                    }
                    Some(_) => h += 1,
                    None => break,
                }
            }
            (h, soot)
        })
        .collect()
}

/// Holds right and jumps when a step, a pit or soot is just ahead: a
/// short hop (the button let go early) up a step, a full jump over a pit
/// or soot. Stops when the run is banked (the spark is sent home to the
/// hearth) or `limit` seconds pass, and returns the seconds the run
/// took, gate to gate.
fn bot_run(game: &mut Game, limit: f32) -> Option<f32> {
    let ground = ground(game);
    let mut t = 0.0;
    let mut run_started = None;
    let mut holding = 0; // frames left to hold the jump button
    while t < limit {
        let s = spark(game);
        let x = s.transform.position.x;
        let here = ground[(x / 12.0) as usize].0;
        let ahead = ground[((x + 14.0) / 12.0) as usize];
        let pit = ahead.0 == 0 || ahead.1;
        let step = !pit && ahead.0 > here;
        if s.is_on_floor() && holding == 0 && (pit || step) {
            holding = if pit {
                40
            } else {
                9 + 8 * (ahead.0 - here - 1)
            };
            frame(game, &["right", "jump"], &["jump"]);
        } else if holding > 1 {
            holding -= 1;
            frame(game, &["right", "jump"], &[]);
        } else if holding == 1 {
            holding = 0;
            frame_released(game, &["right"], &[], &["jump"]);
        } else {
            frame(game, &["right"], &[]);
        }
        t += DT;
        if has(game, "Doors") {
            return run_started.map(|s| t - s);
        }
        let running = !text(game, "Hud/Clock").is_empty();
        match run_started {
            None if running => run_started = Some(t),
            Some(_) if !running => run_started = None,
            _ => {}
        }
    }
    None
}

#[test]
fn the_hearth_opens_with_its_doors_and_shop() {
    let mut game = start();
    idle(&mut game, 120);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor(), "the spark stands in the hearth");
    // An AnimatedSprite draws from its frame's top-left: the spark's
    // 24 x 24 frame must be centred on its 10 x 14 body, base at the
    // feet (once drawn 6 px right and 8 px low). It
    // hangs from a Pivot at the feet, which the script squashes.
    let pivot = game
        .tree
        .get_as::<Node2D>(node(&game, "Spark/Pivot"))
        .unwrap()
        .transform
        .position;
    assert_eq!(pivot, Vec2::new(0.0, 7.0), "the pivot is at the feet");
    let look = game
        .tree
        .get_as::<AnimatedSprite>(node(&game, "Spark/Pivot/Look"))
        .unwrap();
    let top_left = look.transform.position;
    assert_eq!(top_left.x + 12.0, 0.0, "centred");
    assert_eq!(pivot.y + top_left.y + 24.0, 7.0, "base at the feet");
    assert_eq!(embers(&game), 0);
    assert!(
        !has(&game, "Shop"),
        "no pedestals: the upgrades are in the tree"
    );
    assert_eq!(tree_select(&mut game, "EMBERS", "+1"), "10 embers");
    assert_eq!(tree_select(&mut game, "MOVES", "2J"), "150 embers");
    assert_eq!(tree_select(&mut game, "MOVES", ">>"), "needs double jump");
    assert_eq!(tree_select(&mut game, "MOVES", "GL"), "after a kindle");
    assert_eq!(tree_select(&mut game, "MOVES", "BL"), "after two kindles");
    assert_eq!(tree_select(&mut game, "MOVES", "WJ"), "find it in slag run");
    assert_eq!(
        tree_select(&mut game, "AFTERGLOWS", "1"),
        "finish a run there first"
    );
    assert_eq!(tree_select(&mut game, "HEARTH", "KI"), "finish flue");
    // Nothing to buy: Space is refused.
    assert_eq!(tree_buy(&mut game, "MOVES", "2J"), "150 embers");
    tree_close(&mut game);
    assert!(!visible(&game, "Hud/Overlay/Ui/Tree"));
    assert_eq!(text(&game, "Doors/Door1/Name"), "1 ASH STEPS");
    assert_eq!(text(&game, "Doors/Door1/Card/Info"), "no route yet");
    assert_eq!(text(&game, "Doors/Door2/Card/Info"), "finish ash steps");
    assert_eq!(text(&game, "Doors/Door3/Card/Info"), "finish bellows");
    assert_eq!(text(&game, "Doors/Door4/Card/Info"), "finish chimney");
    assert_eq!(text(&game, "Doors/Door5/Card/Info"), "finish slag run");
    assert_eq!(text(&game, "Doors/Door6/Card/Info"), "finish flue");
    assert_eq!(text(&game, "Doors/Door7/Card/Info"), "finish cinder sky");
    assert_eq!(text(&game, "Doors/Door8/Card/Info"), "finish updraft");
    // A shut door does not open.
    walk_and_use(&mut game, "Doors/Door2");
    no_errors(&mut game);
    assert!(has(&game, "Doors"), "still in the hearth");
}

#[test]
fn a_run_through_door_one_buys_an_afterglow_that_earns_everywhere() {
    let mut game = start();
    walk_and_use(&mut game, "Doors/Door1");
    no_errors(&mut game);
    assert!(has(&game, "StartGate"), "in course 1");
    assert!(game.tree.nodes_in_group("motes").len() >= 20);

    let took = bot_run(&mut game, 40.0);
    no_errors(&mut game);
    let took = took.unwrap_or_else(|| {
        panic!(
            "the bot did not finish; the spark is at {:?}",
            spark(&game).transform.position
        )
    });
    assert!(took < 30.0, "{took}");
    idle(&mut game, 3);
    let after_run = embers(&game);
    assert!(after_run >= 15, "motes and the finish bonus: {after_run}");
    // Home, at door 1, which shows the best time; door 2 opens.
    let door = game.tree.global_position(node(&game, "Doors/Door1")).x;
    assert!((spark(&game).transform.position.x - door).abs() < 4.0);
    assert!(text(&game, "Doors/Door1/Card/Info").contains(" in "));
    assert!(
        !text(&game, "Doors/Door1/Card/Info").contains('+'),
        "no income yet"
    );
    assert_eq!(text(&game, "Doors/Door2/Card/Info"), "no route yet");

    // Buy course 1's first afterglow in the tree (TAB).
    assert_eq!(tree_select(&mut game, "AFTERGLOWS", "1"), "15 embers");
    tree_buy(&mut game, "AFTERGLOWS", "1");
    no_errors(&mut game);
    assert!(text(&game, "Hud/Overlay/Ui/Tree/State").starts_with("x1"));
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/Slot1/Count"), "x1");
    tree_close(&mut game);
    let bought = embers(&game);
    assert_eq!(bought, after_run - 15, "the first afterglow costs 15");
    assert_eq!(
        game.tree.nodes_in_group("glows").len(),
        0,
        "none in the hearth"
    );

    // In the hearth, course 1 earns by the formula: two loops of its route.
    idle(&mut game, (60.0 * took * 2.0) as usize);
    no_errors(&mut game);
    let off_screen = embers(&game);
    assert!(
        off_screen >= bought + 10,
        "earned off screen: {bought} → {off_screen}"
    );
    assert!(text(&game, "Doors/Door1/Card/Pay").contains("/s"));
    assert!(text(&game, "Hud/Rate").contains("1 afterglow"));

    // In course 1 the afterglow runs the route for real, and earns.
    walk_and_use(&mut game, "Doors/Door1");
    assert!(has(&game, "StartGate"));
    idle(&mut game, 3);
    assert_eq!(game.tree.nodes_in_group("glows").len(), 1);
    let entered = embers(&game);
    idle(&mut game, (60.0 * took * 2.0) as usize);
    no_errors(&mut game);
    assert!(
        embers(&game) >= entered + 10,
        "the afterglow gathered motes: {entered} → {}",
        embers(&game)
    );

    // R: home, to door 1.
    frame(&mut game, &[], &["restart"]);
    idle(&mut game, 3);
    assert!(has(&game, "Doors"));

    // Save up and buy the double jump: a second jump in the air climbs
    // higher than one jump.
    let single = jump_height(&mut game, false);
    for _ in 0..60 * 600 {
        if embers(&game) >= 150 {
            break;
        }
        frame(&mut game, &[], &[]);
    }
    // Owned, the node offers the move's first upgrade.
    assert_eq!(tree_buy(&mut game, "MOVES", "2J"), "900 embers");
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/State"), "upgrades 0 / 3");
    assert!(text(&game, "Hud/Overlay/Ui/Tree/Name").ends_with("+higher air jump"));
    tree_close(&mut game);
    no_errors(&mut game);
    let double = jump_height(&mut game, true);
    assert!(single < 45.0, "one jump: {single}");
    assert!(double > single + 20.0, "{single} → {double}");
}

/// Jumps from where the spark stands (holding the button), and with
/// `twice` jumps again at the top. Returns the height climbed in pixels.
fn jump_height(game: &mut Game, twice: bool) -> f32 {
    idle(game, 10);
    let y0 = spark(game).transform.position.y;
    let mut top = y0;
    frame(game, &["jump"], &["jump"]);
    let mut jumped_again = !twice;
    for _ in 0..90 {
        let rising = spark(game).velocity.y < 0.0;
        if !jumped_again && !rising {
            jumped_again = true;
            frame(game, &["jump"], &["jump"]);
        } else {
            frame(game, &["jump"], &[]);
        }
        top = top.min(spark(game).transform.position.y);
    }
    frame_released(game, &[], &[], &["jump"]);
    idle(game, 30);
    y0 - top
}

#[test]
fn bellows_decks_move_and_carry_the_spark() {
    let mut game = start();
    goto(&mut game, "scenes/course2.escene");
    idle(&mut game, 60);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert!(game.tree.nodes_in_group("motes").len() >= 15);

    let lift = node(&game, "Bellows1/Lift");
    let deck_x = |game: &Game| {
        game.tree
            .global_position(node(game, "Bellows1/Lift/Deck"))
            .x
    };
    let before = game.tree.get_as::<PathFollow2D>(lift).unwrap().progress;
    let x0 = deck_x(&game);
    idle(&mut game, 30);
    assert!(game.tree.get_as::<PathFollow2D>(lift).unwrap().progress != before);
    assert!(deck_x(&game) != x0, "the deck slides");

    // Drop the spark onto the deck: it rides along, above the pit.
    let deck = game.tree.global_position(node(&game, "Bellows1/Lift/Deck"));
    let s = spark_mut(&mut game);
    s.transform.position = deck - Vec2::new(0.0, 12.0);
    s.velocity = Vec2::ZERO;
    idle(&mut game, 10);
    assert!(spark(&game).is_on_floor(), "standing on the deck");
    let (sx, dx) = (spark(&game).transform.position.x, deck_x(&game));
    idle(&mut game, 40);
    no_errors(&mut game);
    let moved = spark(&game).transform.position.x - sx;
    let deck_moved = deck_x(&game) - dx;
    assert!(deck_moved.abs() > 10.0, "{deck_moved}");
    assert!(
        (moved - deck_moved).abs() < 2.0,
        "the spark rode {moved}, the deck went {deck_moved}"
    );
    assert!(spark(&game).is_on_floor());
}

#[test]
fn the_chimney_is_taller_than_one_jump() {
    let mut game = start();
    goto(&mut game, "scenes/course3.escene");
    idle(&mut game, 60);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    let y = spark(&game).transform.position.y;
    assert!(y > 400.0, "the spark starts at the bottom: {y}");
    // Without the double jump, a second press in the air does nothing,
    // and one jump falls short of a shelf (four tiles up).
    let h = jump_height(&mut game, true);
    no_errors(&mut game);
    assert!(h < 48.0, "{h}");
    // R takes the spark home.
    frame(&mut game, &[], &["restart"]);
    idle(&mut game, 3);
    assert!(has(&game, "Doors"));
    // So does the door every course starts at: the spark spawns in it.
    goto(&mut game, "scenes/course3.escene");
    idle(&mut game, 10);
    assert_eq!(text(&game, "Exit/Sign"), "[up] hearth");
    frame(&mut game, &[], &["use"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(
        has(&game, "Doors"),
        "back in the hearth, the run unfinished"
    );
}

/// Owns every move and adds 100K embers, through the test-only action.
fn grant(game: &mut Game) {
    frame(game, &[], &["test_grant"]);
    idle(game, 2);
}

fn place(game: &mut Game, x: f32, y: f32) {
    let s = spark_mut(game);
    s.transform.position = Vec2::new(x, y);
    s.velocity = Vec2::ZERO;
}

const T: f32 = 12.0;

#[test]
fn slag_run_crumbles_and_its_tunnels_need_the_dash() {
    let mut game = start();
    goto(&mut game, "scenes/course4.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert_eq!(game.tree.nodes_in_group("motes").len(), 23);
    assert_eq!(game.tree.nodes_in_group("crumbles").len(), 9);

    // A crumbling block holds the spark a moment, then drops it.
    let block = |game: &Game| game.tree.global_position(node(game, "Crumbles/Bridge1")).y;
    let home_y = block(&game);
    place(&mut game, 12.0 * T, 149.0);
    idle(&mut game, 12);
    assert!(spark(&game).is_on_floor(), "on the block");
    let mut lowest = home_y;
    for _ in 0..45 {
        frame(&mut game, &[], &[]);
        lowest = lowest.max(block(&game));
    }
    assert!(lowest > home_y + 10.0, "the block fell");
    idle(&mut game, 120);
    assert!(
        spark(&game).transform.position.x < 40.0,
        "the spark fell and went back to the start"
    );
    assert_eq!(block(&game), home_y, "a fall puts the blocks back");
    no_errors(&mut game);

    // Tunnel 1 (a 5-tile pit under a low ceiling): without the dash the
    // spark falls in; a jump hits the ceiling. Returns the furthest x.
    let tunnel = |game: &mut Game, dash: bool| -> f32 {
        place(game, 27.0 * T, 137.0);
        idle(game, 10);
        let mut furthest: f32 = 0.0;
        for _ in 0..90 {
            let x = spark(game).transform.position.x;
            let pressed: &[&str] = if dash && (29.0 * T - 2.0..29.0 * T + 6.0).contains(&x) {
                &["dash"]
            } else {
                &[]
            };
            frame(game, &["right"], pressed);
            let x = spark(game).transform.position.x;
            if x < furthest - 50.0 {
                break; // fell, and went back to the start
            }
            furthest = furthest.max(x);
        }
        idle(game, 10);
        furthest
    };
    let x = tunnel(&mut game, true);
    assert!(x < 34.0 * T, "no dash yet: it falls in the pit, {x}");
    place(&mut game, 27.0 * T, 137.0);
    let h = jump_height(&mut game, false);
    assert!(h < 14.0, "the ceiling: {h}");

    // The cache on the high shelf grants the wall-jump.
    let cache = game.tree.global_position(node(&game, "Cache"));
    place(&mut game, cache.x, cache.y);
    idle(&mut game, 3);
    no_errors(&mut game);
    let gem = game
        .tree
        .get_as::<Node2D>(node(&game, "Cache/Gem"))
        .unwrap();
    assert!(!gem.visible, "the cache is taken");
    assert!(text(&game, "Hud/Hint").contains("wall-jump"));

    grant(&mut game);
    let x = tunnel(&mut game, true);
    no_errors(&mut game);
    assert!(x > 34.0 * T, "dashed across: {x}");
    assert!(spark(&game).is_on_floor());
}

/// Climbs a shaft by wall-jumps: pushes into a wall, jumps when it is
/// stopped against it in the air, then pushes the other way. Returns the
/// highest point (smallest y) and the frames it ran.
fn wall_climb(game: &mut Game, frames: usize) -> f32 {
    let mut dir = "right";
    let mut top = f32::MAX;
    frame(game, &[dir, "jump"], &["jump"]);
    for _ in 0..frames {
        let s = spark(game);
        let stuck = !s.is_on_floor() && s.velocity.x.abs() < 0.01 && s.velocity.y > -60.0;
        if stuck {
            dir = if dir == "right" { "left" } else { "right" };
            frame(game, &[dir, "jump"], &["jump"]);
        } else if s.is_on_floor() {
            frame(game, &[dir, "jump"], &["jump"]);
        } else {
            frame(game, &[dir, "jump"], &[]);
        }
        top = top.min(spark(game).transform.position.y);
        if top < 90.0 {
            break; // out of the shaft
        }
    }
    top
}

#[test]
fn flue_is_climbed_by_wall_jumps() {
    let mut game = start();
    goto(&mut game, "scenes/course5.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert_eq!(game.tree.nodes_in_group("motes").len(), 21);

    // Shaft A, between the hanging wall and pillar A (top at y 96).
    let floor = 28.0 * T - 7.0;
    place(&mut game, 13.0 * T + 6.0, floor);
    idle(&mut game, 10);
    let top = wall_climb(&mut game, 240);
    assert!(top > 200.0, "no wall-jump yet: {top}");

    grant(&mut game);
    place(&mut game, 13.0 * T + 6.0, floor);
    idle(&mut game, 10);
    let top = wall_climb(&mut game, 400);
    no_errors(&mut game);
    assert!(top < 96.0, "climbed out: {top}");
    // Sliding: a fall along a wall is slow.
    place(&mut game, 14.0 * T, 150.0);
    for _ in 0..30 {
        frame(&mut game, &["right"], &[]);
    }
    let vy = spark(&game).velocity.y;
    assert!(vy > 0.0 && vy <= 56.0, "sliding at {vy}");
}

#[test]
fn a_kindle_trades_embers_and_upgrades_for_heat() {
    let mut game = start();
    goto(&mut game, "scenes/course5.escene");
    grant(&mut game);
    // A route on Flue, through its gates (the climb is tested above).
    let gate = |game: &Game, g: &str| game.tree.global_position(node(game, g));
    let start_gate = gate(&game, "StartGate");
    place(&mut game, start_gate.x, start_gate.y + 11.0);
    idle(&mut game, 30);
    let finish = gate(&game, "FinishGate");
    place(&mut game, finish.x, finish.y + 11.0);
    idle(&mut game, 5);
    no_errors(&mut game);
    assert!(has(&game, "Doors"), "home after the finish");
    assert!(text(&game, "Hud/Hint").starts_with("route saved"));
    assert!(embers(&game) >= 100_000);

    assert_eq!(
        tree_select(&mut game, "HEARTH", "KI"),
        "+3 heat",
        "10M embers: 100K is 1 heat, each x10 one more"
    );
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/Name"), "KINDLE");
    // Kindling asks twice.
    assert_eq!(
        tree_buy(&mut game, "HEARTH", "KI"),
        "press SPACE again to kindle"
    );
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Tree/State"),
        "heat 3  income x8"
    );
    assert_eq!(embers(&game), 0);
    // Moves stay; afterglows go; the next Kindle needs more courses.
    assert_eq!(tree_select(&mut game, "MOVES", ">>"), "8.0K embers");
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/State"), "upgrades 0 / 3");
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/Slot1/Count"), "");
    assert!(tree_select(&mut game, "AFTERGLOWS", "5").ends_with("embers"));
    assert!(text(&game, "Hud/Overlay/Ui/Tree/State").starts_with("x0"));
    // Closing the tree tells act II.
    tree_close(&mut game);
    no_errors(&mut game);
}

/// Runs right from `x` on Cinder Sky's first island, jumps at its edge,
/// jumps again at the top and holds jump (a glide, once owned). Returns
/// the furthest x reached before landing or falling.
fn glide_gap(game: &mut Game) -> f32 {
    let floor = 14.0 * T - 7.0;
    place(game, 9.0 * T, floor);
    idle(game, 10);
    let mut furthest: f32 = 0.0;
    let mut jumped = 0;
    for _ in 0..240 {
        let s = spark(game);
        let x = s.transform.position.x;
        let press = (jumped == 0 && x > 12.0 * T + 4.0)
            || (jumped == 1 && !s.is_on_floor() && s.velocity.y >= 0.0);
        if press {
            jumped += 1;
            frame(game, &["right", "jump"], &["jump"]);
        } else if x > 29.0 * T {
            // Over the next island: let go and land.
            frame_released(game, &[], &[], &["jump"]);
        } else {
            frame(game, &["right", "jump"], &[]);
        }
        let s = spark(game);
        if s.transform.position.x < furthest - 50.0 {
            break; // fell, back at the start
        }
        furthest = furthest.max(s.transform.position.x);
        if jumped == 2 && s.is_on_floor() {
            break;
        }
    }
    furthest
}

#[test]
fn cinder_sky_is_crossed_by_gliding() {
    let mut game = start();
    goto(&mut game, "scenes/course6.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert_eq!(game.tree.nodes_in_group("motes").len(), 25);
    // A double jump is not enough for a 14-tile gap.
    frame(&mut game, &[], &["test_grant"]);
    let x = glide_gap(&mut game);
    no_errors(&mut game);
    assert!(x > 27.0 * T, "glided across: {x}");
    assert!(spark(&game).is_on_floor(), "landed");
}

#[test]
fn cinder_sky_without_the_glide_falls_short() {
    let mut game = start();
    goto(&mut game, "scenes/course6.escene");
    idle(&mut game, 30);
    let x = glide_gap(&mut game);
    assert!(x < 27.0 * T, "no glide: {x}");
}

#[test]
fn updraft_vents_lift_a_gliding_spark() {
    let mut game = start();
    goto(&mut game, "scenes/course7.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert_eq!(game.tree.nodes_in_group("motes").len(), 22);
    let vent = 13.0 * T;
    let floor = 28.0 * T - 7.0;
    let ride = |game: &mut Game| -> f32 {
        place(game, vent, floor);
        idle(game, 10);
        frame(game, &["jump"], &["jump"]);
        let mut top = f32::MAX;
        for _ in 0..180 {
            frame(game, &["jump"], &[]);
            top = top.min(spark(game).transform.position.y);
        }
        frame_released(game, &[], &[], &["jump"]);
        idle(game, 30);
        top
    };
    let top = ride(&mut game);
    assert!(top > floor - 50.0, "no updraft yet: {top}");
    grant(&mut game);
    let top = ride(&mut game);
    no_errors(&mut game);
    assert!(top < 192.0 - 14.0, "rode above the wall (192): {top}");
}

#[test]
fn crown_has_thin_walls_only_a_blink_passes() {
    let mut game = start();
    goto(&mut game, "scenes/course8.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert_eq!(game.tree.nodes_in_group("motes").len(), 31);
    assert_eq!(game.tree.nodes_in_group("crumbles").len(), 5);
    let floor = 28.0 * T - 7.0;
    let blink_at = |game: &mut Game, x: f32| -> f32 {
        place(game, x, floor);
        for _ in 0..20 {
            frame(game, &["right"], &[]); // push against the wall
        }
        frame(game, &["right"], &["blink"]);
        idle(game, 5);
        spark(game).transform.position.x
    };
    // The first wall is the 1-tile column at c12.
    let x = blink_at(&mut game, 10.0 * T);
    assert!(x < 12.0 * T, "no blink yet: {x}");
    grant(&mut game);
    let x = blink_at(&mut game, 10.0 * T);
    assert!(x > 13.0 * T, "blinked through: {x}");
    // The 2-tile wall at c19-20.
    let x = blink_at(&mut game, 17.0 * T);
    assert!(x > 21.0 * T, "blinked through: {x}");
    assert!(spark(&game).is_on_floor());
    no_errors(&mut game);
}

/// A route on the course playing, through its gates; ends in the hearth.
fn route_by_gates(game: &mut Game) {
    let gate = |game: &Game, g: &str| game.tree.global_position(node(game, g));
    let start_gate = gate(game, "StartGate");
    place(game, start_gate.x, start_gate.y + 11.0);
    idle(game, 30);
    let finish = gate(game, "FinishGate");
    place(game, finish.x, finish.y + 11.0);
    idle(game, 5);
    assert!(has(game, "Doors"), "home after the finish");
}

fn kindle_now(game: &mut Game) {
    assert_eq!(
        tree_buy(game, "HEARTH", "KI"),
        "press SPACE again to kindle"
    );
    frame(game, &[], &["ok"]);
    idle(game, 3);
    if has(game, "Doors") {
        tree_close(game);
    }
}

#[test]
fn three_kindles_light_the_forge() {
    let mut game = start();
    for (course, grants) in [(5, 1), (7, 10), (8, 100)] {
        goto(&mut game, &format!("scenes/course{course}.escene"));
        for _ in 0..grants {
            frame(&mut game, &[], &["test_grant"]);
        }
        route_by_gates(&mut game);
        no_errors(&mut game);
        kindle_now(&mut game);
        no_errors(&mut game);
    }
    // The ending: the forge catches, the afterglows fly home, the
    // story's last lines, then the numbers.
    idle(&mut game, 3);
    assert!(has(&game, "Ring"), "the ending");
    assert_eq!(text(&game, "Text/Title"), "", "the forge is still cold");
    idle(&mut game, 60 * 2);
    assert_eq!(text(&game, "Text/Title"), "THE FORGE IS LIT");
    idle(&mut game, 60 * 3);
    assert!(!game.tree.nodes_in_group("glows").is_empty());
    assert!(!text(&game, "Text/Line1").is_empty(), "the story goes on");
    idle(&mut game, 60 * 13);
    assert!(text(&game, "Text/Time").starts_with("relit in "));
    assert_eq!(text(&game, "Text/Back"), "SPACE  back to the hearth");
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Doors"));
    assert_eq!(tree_select(&mut game, "HEARTH", "KI"), "the forge is lit");
    tree_close(&mut game);
}

#[test]
fn the_balance_bot_lights_the_forge_in_about_two_hours() {
    let mut game = start();
    goto(&mut game, "scenes/balance.escene");
    no_errors(&mut game);
    let minutes = |line: &str, key: &str| -> Option<f32> {
        let mut words = line.split_whitespace();
        words.position(|w| w == key)?;
        words.next()?.strip_suffix('m')?.parse().ok()
    };
    for (i, who) in ["good", "average", "slow"].iter().enumerate() {
        let line = text(&game, &format!("Line{}", i + 1));
        println!("{line}");
        assert!(line.starts_with(who), "{line}");
        for key in ["k1", "k2", "k3"] {
            assert!(
                minutes(&line, key).is_some(),
                "{who} never reaches {key}: {line}"
            );
        }
    }
    // The bot buys perfectly, so a real player is slower than its
    // "average" and faster than its "slow": the forge is lit in about two
    // hours between them. Act 1 ends as soon as Flue has a route (the
    // Kindle's 100K embers are never what a player waits for).
    let average = text(&game, "Line2");
    let slow = text(&game, "Line3");
    let kindle = minutes(&average, "k1").unwrap();
    let end = minutes(&average, "k3").unwrap();
    let slow_end = minutes(&slow, "k3").unwrap();
    assert!((25.0..=45.0).contains(&kindle), "{kindle} min");
    assert!((60.0..=100.0).contains(&end), "{end} min");
    assert!((110.0..=180.0).contains(&slow_end), "{slow_end} min");
    let flue = minutes(&average, "courses").unwrap(); // course 2, the first listed
    assert!(flue < kindle);
}

/// Opens the Bench from the hearth (B) and adds `steps` × 50 afterglows.
fn bench(steps: usize) -> Game {
    let mut game = start();
    frame(&mut game, &[], &["bench"]);
    for _ in 0..3 {
        frame(&mut game, &[], &[]);
    }
    for _ in 0..steps {
        frame(&mut game, &[], &["more"]);
    }
    // Let the swarm spawn them (100 a frame) and the stats fill.
    for _ in 0..120 {
        frame(&mut game, &[], &[]);
    }
    game
}

#[test]
fn the_bench_opens_from_the_hearth_and_spawns_afterglows() {
    let mut game = bench(6);
    no_errors(&mut game);
    assert_eq!(game.tree.nodes_in_group("glows").len(), 300);
    assert_eq!(game.tree.nodes_in_group("motes").len(), 48);
    assert!(
        text(&game, "Overlay/Stats").starts_with("300 afterglows"),
        "{}",
        text(&game, "Overlay/Stats")
    );
    assert_eq!(text(&game, "Overlay/Mode"), "one script each, trails off");

    // Trails, one script for all, fewer: all without a script error.
    frame(&mut game, &[], &["trails"]);
    frame(&mut game, &[], &["mode"]);
    frame(&mut game, &[], &["less"]);
    for _ in 0..30 {
        frame(&mut game, &[], &[]);
    }
    no_errors(&mut game);
    assert_eq!(game.tree.nodes_in_group("glows").len(), 250);
    assert_eq!(text(&game, "Overlay/Mode"), "one script for all, trails on");
    let circles = |game: &mut Game| {
        game.rendering_mut().clear_calls();
        game.draw();
        game.rendering()
            .calls()
            .iter()
            .map(|c| match c {
                ember::servers::RecordedCall::DrawCircle { .. } => 1,
                // Particles draw as one batch since engine U5.
                ember::servers::RecordedCall::DrawCircles { circles, .. } => circles.len(),
                _ => 0,
            })
            .sum::<usize>()
    };
    assert!(
        circles(&mut game) > 250 * 4,
        "trails: {}",
        circles(&mut game)
    );

    // Escape: back to the hearth, the game's state as it was.
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Doors"));
    assert_eq!(game.tree.nodes_in_group("glows").len(), 0);
}

/// Frame time on mocks for the game's own mode (one script per
/// afterglow): the physics pass (scripts, the `PhysicsWorld` sync and
/// mote overlaps), the process pass and the draw (draw calls recorded,
/// not rendered). Prints the table; fails if 300 afterglows with
/// trails do not fit in a 60 FPS frame. Timed only in release.
#[test]
#[cfg_attr(debug_assertions, ignore = "timing needs --release")]
fn bench_frame_time_on_mocks() {
    use std::time::Instant;
    println!("afterglows  trails  physics ms  process ms  draw ms  total ms");
    let mut at_300_trails = f64::MAX;
    for (count, trails) in [
        (300, false),
        (300, true),
        (1000, false),
        (1000, true),
        (2000, true),
    ] {
        let mut game = bench(count / 50);
        if trails {
            frame(&mut game, &[], &["trails"]);
        }
        for _ in 0..60 {
            frame(&mut game, &[], &[]);
        }
        assert_eq!(game.tree.nodes_in_group("glows").len(), count);
        let frames = 120;
        let (mut physics, mut process, mut draw) = (0.0, 0.0, 0.0);
        for _ in 0..frames {
            let t = Instant::now();
            game.physics_process(DT);
            physics += t.elapsed().as_secs_f64();
            let t = Instant::now();
            game.process(DT);
            process += t.elapsed().as_secs_f64();
            let t = Instant::now();
            game.draw();
            draw += t.elapsed().as_secs_f64();
            game.rendering_mut().clear_calls();
        }
        let ms = |s: f64| s * 1000.0 / frames as f64;
        let total = ms(physics + process + draw);
        println!(
            "{count:10}  {:6}  {:10.2}  {:10.2}  {:7.2}  {total:8.2}",
            if trails { "on" } else { "off" },
            ms(physics),
            ms(process),
            ms(draw)
        );
        no_errors(&mut game);
        if count == 300 && trails {
            at_300_trails = total;
        }
    }
    assert!(
        at_300_trails < 16.7,
        "300 afterglows with trails: {at_300_trails:.2} ms"
    );
}

/// Every Bellows deck, ridden for five seconds (through its turns) at a
/// 120 Hz display's pacing (two frames a physics step): the spark's feet
/// stay on the deck's top, and the deck never turns (a turned deck is
/// drawn turned but collides as an unturned box).
#[test]
fn every_bellows_deck_carries_the_spark_through_its_turns() {
    for n in 1..=5 {
        let mut game = start();
        goto(&mut game, "scenes/course2.escene");
        let deck = format!("Bellows{n}/Lift/Deck");
        let lift = node(&game, &format!("Bellows{n}/Lift"));
        let d = game.tree.global_position(node(&game, &deck));
        place(&mut game, d.x, d.y - 12.0);
        idle(&mut game, 10);
        let (mut lowest, mut highest) = (f32::MAX, f32::MIN);
        let mut travel = Vec2::ZERO;
        let mut last = d;
        for i in 0..300 {
            game.process(DT / 2.0);
            game.process(DT / 2.0);
            game.physics_process(DT);
            let d = game.tree.global_position(node(&game, &deck));
            let s = spark(&game);
            let gap = (d.y - 4.0) - (s.transform.position.y + 7.0);
            assert!(
                gap.abs() < 1.0,
                "deck {n}, frame {i}: feet {gap} px off the deck"
            );
            assert!(s.is_on_floor(), "deck {n}, frame {i}: off the deck");
            let rotation = game
                .tree
                .get_as::<PathFollow2D>(lift)
                .unwrap()
                .transform
                .rotation;
            assert_eq!(rotation, 0.0, "deck {n} turned");
            lowest = lowest.min(d.x + d.y);
            highest = highest.max(d.x + d.y);
            travel += (d - last).abs();
            last = d;
        }
        no_errors(&mut game);
        assert!(
            highest - lowest > 30.0,
            "deck {n} moved {}",
            highest - lowest
        );
        // No jumps back to the start: the deck goes there and back, so
        // its travel is about its speed x time.
        let speed = game.tree.get_as::<PathFollow2D>(lift).unwrap().speed;
        let expected = speed * 5.0;
        let total = travel.x + travel.y;
        assert!(
            (total - expected).abs() < expected * 0.05,
            "deck {n} travelled {total}, expected {expected}"
        );
    }
}

/// Every moving deck is 36 px wide, as drawn and as stood on (a refactor once made
/// them 2 px: the path's own line `width` hid the script's).
#[test]
fn moving_decks_are_as_wide_as_they_should_be() {
    for (course, decks) in [(2, 5), (8, 1), (10, 1)] {
        let mut game = start();
        goto(&mut game, &format!("scenes/course{course}.escene"));
        let lifts: Vec<_> = game
            .tree
            .iter()
            .filter(|(_, n)| n.name() == "Seam")
            .map(|(id, _)| id)
            .collect();
        assert_eq!(lifts.len(), decks, "course {course}");
        for seam in lifts {
            let deck = game.tree.parent(seam).unwrap();
            for (name, height) in [("Shape", 8.0), ("Stone", 8.0), ("Seam", 2.0)] {
                let part = game.tree.find(deck, name).unwrap();
                assert_eq!(
                    game.tree.get(part).unwrap().get_property("size"),
                    Some(Variant::Vec2(Vec2::new(36.0, height))),
                    "course {course}: {name}"
                );
            }
        }
        no_errors(&mut game);
    }
}

// --- Dev tools (scripts/dev.luau, the F1 panel) ---------------------------

fn dev_open(game: &Game) -> bool {
    has(game, "Hud/Dev/Panel")
        && game
            .tree
            .get_as::<Node2D>(node(game, "Hud/Dev/Panel"))
            .unwrap()
            .visible
}

/// Runs a dev command the way a person does: F1, Left / Right to its
/// page, Up / Down to its row, Space; then F1 again if the panel is
/// still open (a warp changes scene and closes it).
fn dev_run(game: &mut Game, page: &str, label: &str) {
    if !dev_open(game) {
        frame(game, &[], &["dev"]);
    }
    assert!(dev_open(game), "F1 opens the panel");
    for _ in 0..4 {
        if text(game, "Hud/Dev/Panel/Title").contains(page) {
            break;
        }
        frame(game, &[], &["right"]);
    }
    let title = text(game, "Hud/Dev/Panel/Title");
    assert!(title.contains(page), "{title:?}");
    let row = (1..=11)
        .find(|i| text(game, &format!("Hud/Dev/Panel/Row{i}")).ends_with(label))
        .unwrap_or_else(|| panic!("no row {label:?} on {page}"));
    let cursor_row = |game: &Game| {
        let y = game
            .tree
            .global_position(node(game, "Hud/Dev/Panel/Cursor"))
            .y
            - game.tree.global_position(node(game, "Hud")).y;
        ((y - 34.0) / 10.0).round() as usize + 1
    };
    for _ in 0..12 {
        if cursor_row(game) == row {
            break;
        }
        frame(game, &[], &["less"]);
    }
    assert_eq!(cursor_row(game), row, "the cursor reaches {label:?}");
    frame(game, &[], &["jump"]);
    idle(game, 3);
    if dev_open(game) {
        frame(game, &[], &["dev"]);
        idle(game, 1);
    }
    no_errors(game);
}

#[test]
fn the_dev_panel_opens_on_f1_and_freezes_the_spark() {
    let mut game = start_dev();
    idle(&mut game, 30);
    assert!(
        has(&game, "Hud/Dev"),
        "every scene with a HUD gets the panel"
    );
    assert!(!dev_open(&game), "closed at start");
    frame(&mut game, &[], &["dev"]);
    assert!(dev_open(&game));
    assert!(text(&game, "Hud/Dev/Panel/Title").contains("PROGRESS"));
    assert_eq!(text(&game, "Hud/Dev/Panel/Row1"), "unlock every move");
    // The spark ignores the input under the panel, and Use opens no door.
    let x = spark(&game).transform.position.x;
    for _ in 0..30 {
        frame(&mut game, &["right"], &["jump", "use"]);
    }
    assert_eq!(spark(&game).transform.position.x, x, "frozen");
    assert!(has(&game, "Doors"), "still in the hearth");
    // Escape closes it, and the spark moves again.
    frame(&mut game, &[], &["back"]);
    assert!(!dev_open(&game));
    for _ in 0..20 {
        frame(&mut game, &["right"], &[]);
    }
    assert!(spark(&game).transform.position.x > x + 5.0, "moves again");
    no_errors(&mut game);
}

/// Puts the spark at a prop in the hearth and presses Use `times`.
fn strike(game: &mut Game, x: f32, times: usize) {
    place(game, x, 149.0);
    idle(game, 5);
    for _ in 0..times {
        frame(game, &[], &["use"]);
        idle(game, 10);
    }
}

#[test]
fn the_anvil_struck_seven_times_opens_the_dev_panel() {
    let mut game = start_dev();
    strike(&mut game, 198.0, 6);
    idle(&mut game, 60);
    assert!(!dev_open(&game), "six blows are not enough");
    // Too slow: the count starts again.
    idle(&mut game, 180);
    strike(&mut game, 198.0, 1);
    idle(&mut game, 60);
    assert!(!dev_open(&game), "the count was forgotten");
    strike(&mut game, 198.0, 6);
    idle(&mut game, 60);
    assert!(dev_open(&game), "the seventh opens it");
    assert_eq!(
        text(&game, "Hud/Dev/Panel/Row1"),
        "unlock every move",
        "on its first page"
    );
    assert!(has(&game, "Doors"), "still in the hearth");
    no_errors(&mut game);
}

#[test]
fn the_bellows_pumped_seven_times_open_the_bench() {
    let mut game = start();
    strike(&mut game, 74.0, 7);
    idle(&mut game, 60);
    assert!(has(&game, "Overlay/Stats"), "the Bench");
    assert_eq!(text(&game, "Overlay/Title"), "BENCH");
    // Back in the hearth, a line names the key.
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 5);
    assert!(has(&game, "Doors"));
    assert!(text(&game, "Hud/Hint").contains("B opens the bench"));
    no_errors(&mut game);
}

#[test]
fn dev_commands_unlock_every_door_and_upgrade() {
    let mut game = start_dev();
    idle(&mut game, 10);
    assert_eq!(text(&game, "Doors/Door8/Card/Info"), "finish updraft");

    dev_run(&mut game, "PROGRESS", "embers x10");
    assert_eq!(embers(&game), 1000, "+1K from zero");
    dev_run(&mut game, "PROGRESS", "embers x10");
    assert_eq!(embers(&game), 10000, "then x10");

    dev_run(&mut game, "PROGRESS", "open every door");
    assert_eq!(text(&game, "Hud/Dev/Panel/Row6"), "[x] open every door");
    for c in 2..=8 {
        assert_eq!(
            text(&game, &format!("Doors/Door{c}/Card/Info")),
            "no route yet",
            "door {c}"
        );
    }

    dev_run(&mut game, "PROGRESS", "max every upgrade");
    assert_eq!(tree_select(&mut game, "EMBERS", "+1"), "max");
    assert_eq!(tree_select(&mut game, "MOVES", "2J"), "fully upgraded");
    assert_eq!(tree_select(&mut game, "MOVES", "BL"), "fully upgraded");
    assert_eq!(text(&game, "Hud/Overlay/Ui/Tree/Slot1/Count"), "+3");
    assert_eq!(tree_select(&mut game, "EMBERS", "ST"), "max");
    tree_close(&mut game);

    dev_run(&mut game, "PROGRESS", "free shop");
    // The tree's afterglows are free now (the course has a route? no:
    // still "finish a run there first", the shop can't make a route).
    assert_eq!(
        tree_select(&mut game, "AFTERGLOWS", "1"),
        "finish a run there first"
    );
    tree_close(&mut game);

    // A door that was shut opens now.
    walk_and_use(&mut game, "Doors/Door8");
    assert!(!has(&game, "Doors"), "in the Crown");
    no_errors(&mut game);
}

#[test]
fn dev_warps_kindles_and_new_game() {
    let mut game = start_dev();
    idle(&mut game, 10);
    dev_run(&mut game, "WARP", "6 CINDER SKY");
    idle(&mut game, 3);
    assert!(
        visible(&game, "Hud/Overlay/Ui/Card"),
        "cinder sky's story card"
    );
    settle(&mut game);
    assert!(!has(&game, "Doors"), "left the hearth");
    assert!(has(&game, "Hud/Dev"), "the course has the panel too");
    assert!(!dev_open(&game), "a warp closes the panel");
    // The panel reopens on the page it was left on.
    frame(&mut game, &[], &["dev"]);
    assert!(text(&game, "Hud/Dev/Panel/Title").contains("WARP"));
    frame(&mut game, &[], &["dev"]);

    dev_run(&mut game, "WARP", "HEARTH");
    idle(&mut game, 3);
    assert!(has(&game, "Doors"));
    dev_run(&mut game, "PROGRESS", "kindle now (next act)");
    assert_eq!(
        tree_select(&mut game, "MOVES", "GL"),
        "needs dash",
        "act 2: glide waits on the dash"
    );
    tree_close(&mut game);
    dev_run(&mut game, "PROGRESS", "kindle now (next act)");
    dev_run(&mut game, "PROGRESS", "kindle now (next act)");
    idle(&mut game, 3);
    assert!(has(&game, "Ring"), "the third kindle plays the ending");

    game.tree.change_scene("scenes/hearth.escene");
    idle(&mut game, 3);
    // It wipes the save: the panel asks for a second press.
    dev_run(&mut game, "PROGRESS", "embers x10");
    let kept = embers(&game);
    assert!(kept > 0);
    dev_run(&mut game, "PROGRESS", "new game");
    idle(&mut game, 3);
    assert_eq!(embers(&game), kept, "one press asks");
    // (dev_run closed the panel, which takes the first press back.)
    frame(&mut game, &[], &["dev"]);
    frame(&mut game, &[], &["jump"]);
    idle(&mut game, 1);
    let row = text(&game, "Hud/Dev/Panel/Row10");
    assert_eq!(row, "press again: progress is lost");
    frame(&mut game, &[], &["jump"]);
    idle(&mut game, 3);
    assert_eq!(embers(&game), 0);
    assert_eq!(
        tree_select(&mut game, "MOVES", "GL"),
        "after a kindle",
        "back to act 1"
    );
    tree_close(&mut game);
    no_errors(&mut game);
}

#[test]
fn dev_fly_passes_walls_and_god_mode_keeps_the_run() {
    let mut game = start_dev();
    goto(&mut game, "scenes/course1.escene");
    idle(&mut game, 30);
    dev_run(&mut game, "SPARK", "fly through walls");
    let p = spark(&game).transform.position;
    for _ in 0..60 {
        frame(&mut game, &["right", "more"], &[]);
    }
    let q = spark(&game).transform.position;
    assert!(q.x > p.x + 120.0, "flies right: {p:?} -> {q:?}");
    assert!(q.y < p.y - 120.0, "and up, no gravity: {p:?} -> {q:?}");
    dev_run(&mut game, "SPARK", "fly through walls");

    // God mode: a fall puts the spark back on its last floor, not at the
    // start, and it stays in the course.
    dev_run(&mut game, "SPARK", "god mode (no falls)");
    idle(&mut game, 60);
    assert!(spark(&game).is_on_floor());
    let floor = spark(&game).transform.position;
    place(&mut game, floor.x, 1000.0);
    idle(&mut game, 2);
    let back = spark(&game).transform.position;
    assert!(
        (back.x - floor.x).abs() < 2.0 && (back.y - floor.y).abs() < 14.0,
        "{floor:?} vs {back:?}"
    );

    dev_run(&mut game, "SPARK", "debug info");
    idle(&mut game, 2);
    let info = text(&game, "Hud/Dev/Info");
    assert!(info.starts_with("1  x"), "{info:?}");
    assert!(info.contains("GOD"), "{info:?}");
    no_errors(&mut game);
}

// --- The spark's clips, facing and juice ------------------------------

fn look(game: &Game) -> &AnimatedSprite {
    game.tree
        .get_as::<AnimatedSprite>(node(game, "Spark/Pivot/Look"))
        .unwrap()
}

fn clip(game: &Game) -> String {
    look(game).clip().to_string()
}

fn pivot_scale(game: &Game) -> Vec2 {
    game.tree
        .get_as::<Node2D>(node(game, "Spark/Pivot"))
        .unwrap()
        .transform
        .scale
}

#[test]
fn the_spark_has_a_clip_for_each_move_and_faces_its_way() {
    let mut game = start();
    goto(&mut game, "scenes/course1.escene");
    grant(&mut game);
    idle(&mut game, 40);
    assert_eq!(clip(&game), "idle");

    // Running right faces right (the sheet faces right: no flip).
    for _ in 0..20 {
        frame(&mut game, &["right"], &[]);
    }
    assert_eq!(clip(&game), "run");
    assert!(!look(&game).flip_h);
    // Turning around skids first, then faces left.
    frame(&mut game, &["left"], &[]);
    assert_eq!(clip(&game), "skid");
    for _ in 0..20 {
        frame(&mut game, &["left"], &[]);
    }
    assert_eq!(clip(&game), "run");
    assert!(look(&game).flip_h, "faces left");

    // A jump stretches and rises; the top hangs; the fall lands squashed.
    idle(&mut game, 30);
    frame(&mut game, &["jump"], &["jump"]);
    frame(&mut game, &["jump"], &[]);
    assert_eq!(clip(&game), "jump_rise");
    assert!(
        pivot_scale(&game).y > 1.05,
        "stretched: {:?}",
        pivot_scale(&game)
    );
    let mut seen = vec![];
    // Held through the top (it hangs there), let go before the fall (or
    // the glide, owned, would take over).
    for i in 0..90 {
        let held: &[&str] = if i < 20 { &["jump"] } else { &[] };
        frame(&mut game, held, &[]);
        let c = clip(&game);
        if seen.last() != Some(&c) {
            seen.push(c);
        }
    }
    assert!(seen.contains(&"apex".to_string()), "{seen:?}");
    assert!(seen.contains(&"fall".to_string()), "{seen:?}");
    assert!(seen.contains(&"land".to_string()), "{seen:?}");

    // A double jump has its own one-shot.
    frame(&mut game, &[], &["jump"]);
    idle(&mut game, 8);
    frame(&mut game, &[], &["jump"]);
    idle(&mut game, 1);
    assert_eq!(clip(&game), "double_jump");
    idle(&mut game, 60);

    // A dash: the clip, a squash, and afterimages in the Fx layer.
    frame(&mut game, &["right"], &["dash"]);
    idle(&mut game, 4);
    assert_eq!(clip(&game), "dash");
    assert!(
        game.tree.children(node(&game, "Fx")).len() >= 2,
        "afterimages"
    );
    no_errors(&mut game);
}

#[test]
fn on_a_wall_the_spark_slides_facing_away_from_it() {
    let mut game = start();
    goto(&mut game, "scenes/course1.escene");
    grant(&mut game);
    idle(&mut game, 30);
    // Mid-air beside the course's left wall, pushing into it.
    place(&mut game, 18.0, 60.0);
    for _ in 0..12 {
        frame(&mut game, &["left"], &[]);
    }
    assert_eq!(clip(&game), "wall_slide");
    assert!(
        !look(&game).flip_h,
        "the wall is on the left: it faces right"
    );
    no_errors(&mut game);
}

#[test]
fn afterglows_replay_the_new_clips() {
    let mut game = start();
    walk_and_use(&mut game, "Doors/Door1");
    let t = bot_run(&mut game, 40.0).expect("the bot clears course 1");
    assert!(t < 30.0);
    idle(&mut game, 3);
    // Back in the hearth: buy an afterglow, then watch it in the course.
    tree_buy(&mut game, "AFTERGLOWS", "1");
    tree_close(&mut game);
    walk_and_use(&mut game, "Doors/Door1");
    idle(&mut game, 30);
    let glows = game.tree.nodes_in_group("glows");
    assert_eq!(glows.len(), 1);
    let mut clips = std::collections::BTreeSet::new();
    for _ in 0..600 {
        frame(&mut game, &[], &[]);
        let id = game.tree.nodes_in_group("glows")[0];
        let look = game.tree.find(id, "Look").expect("an afterglow has a Look");
        let look = game.tree.get_as::<AnimatedSprite>(look).unwrap();
        clips.insert(look.clip().to_string());
    }
    assert!(
        clips.contains("run") && clips.contains("jump_rise"),
        "{clips:?}"
    );
    no_errors(&mut game);
}

#[test]
fn the_title_starts_the_intro_which_tells_the_story_and_ends_in_the_hearth() {
    let mut game = title();
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Logo"));
    assert_eq!(text(&game, "Menu/Item1"), "start");
    assert_eq!(text(&game, "Menu/Item2"), "help");
    assert!(
        !visible(&game, "Overlay/Ui/Hint"),
        "no tutorial on the title"
    );
    // "help" opens help and it stays open (the SPACE that picked it does
    // not close it again); ESC closes it.
    frame(&mut game, &[], &["less"]);
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 2);
    assert!(visible(&game, "Overlay/Ui/Help"), "help stays open");
    assert!(visible(&game, "Overlay/Ui/Help/Page1"));
    assert!(!visible(&game, "Overlay/Ui/Help/Page2"));
    frame(&mut game, &[], &["right"]);
    assert!(visible(&game, "Overlay/Ui/Help/Page2"));
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 2);
    assert!(!visible(&game, "Overlay/Ui/Help"));
    frame(&mut game, &[], &["more"]);
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Line1"), "the intro");
    idle(&mut game, 60 * 3);
    assert!(text(&game, "Line1").starts_with("the forge at the foot"));
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 5);
    assert_eq!(text(&game, "Line1"), "th", "typed out, a letter at a time");
    idle(&mut game, 60 * 2);
    assert!(text(&game, "Line1").starts_with("then the mountain wind"));
    // ESC skips the rest.
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Doors"), "the hearth");
    assert!(visible(&game, "Hud/Overlay/Ui/Hint"), "the tutorial starts");
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Hint/Line1"),
        "LEFT / RIGHT move     SPACE jump"
    );
    // Back on the title: "continue" and "new game".
    game.tree.change_scene("scenes/title.escene");
    idle(&mut game, 3);
    assert_eq!(text(&game, "Menu/Item1"), "continue");
    assert_eq!(text(&game, "Menu/Item2"), "new game");
}

#[test]
fn the_pause_menu_switches_music_and_sounds_and_opens_help() {
    let mut game = start();
    idle(&mut game, 5);
    assert!(has(&game, "Music"), "the hearth's music plays");
    frame(&mut game, &[], &["pause"]);
    assert!(visible(&game, "Hud/Overlay/Ui/Menu"));
    assert!(visible(&game, "Hud/Overlay/Ui/Dim"));
    assert_eq!(text(&game, "Hud/Overlay/Ui/Menu/Title"), "PAUSED");
    let items: Vec<String> = (1..=8)
        .map(|i| text(&game, &format!("Hud/Overlay/Ui/Menu/Item{i}")))
        .collect();
    assert_eq!(
        items,
        [
            "resume",
            "upgrades",
            "help",
            "music:  on",
            "sounds:  on",
            "title screen",
            "",
            ""
        ]
    );
    // The spark is frozen while the menu is open.
    let x = game.tree.global_position(node(&game, "Spark")).x;
    for _ in 0..20 {
        frame(&mut game, &["right"], &[]);
    }
    assert_eq!(game.tree.global_position(node(&game, "Spark")).x, x);

    // Music off: the player is gone; on: it is back.
    for _ in 0..3 {
        frame(&mut game, &[], &["less"]);
    }
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 2);
    assert_eq!(text(&game, "Hud/Overlay/Ui/Menu/Item4"), "music:  off");
    assert!(!has(&game, "Music"), "no music");
    frame(&mut game, &[], &["right"]);
    idle(&mut game, 2);
    assert!(has(&game, "Music"), "music back");
    frame(&mut game, &[], &["right"]);
    idle(&mut game, 2);
    // Music stays off in the next scene.
    frame(&mut game, &[], &["pause"]);
    goto(&mut game, "scenes/course1.escene");
    idle(&mut game, 3);
    assert!(!has(&game, "Music"), "still off in a course");
    // Sounds off, from the menu again.
    frame(&mut game, &[], &["pause"]);
    for _ in 0..4 {
        frame(&mut game, &[], &["less"]);
    }
    frame(&mut game, &[], &["ok"]);
    assert_eq!(text(&game, "Hud/Overlay/Ui/Menu/Item5"), "sounds:  off");
    // In a course the menu can take the spark home.
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Menu/Item6"),
        "next run sets route:  no"
    );
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Menu/Item7"),
        "back to the hearth"
    );
    // Help, from the menu: three pages.
    frame(&mut game, &[], &["more"]);
    frame(&mut game, &[], &["more"]);
    frame(&mut game, &[], &["ok"]);
    assert!(visible(&game, "Hud/Overlay/Ui/Help"));
    assert!(!visible(&game, "Hud/Overlay/Ui/Menu"));
    assert!(text(&game, "Hud/Overlay/Ui/Help/Title").contains("CONTROLS"));
    frame(&mut game, &[], &["right"]);
    assert!(text(&game, "Hud/Overlay/Ui/Help/Title").contains("THE GAME"));
    frame(&mut game, &[], &["back"]);
    assert!(!visible(&game, "Hud/Overlay/Ui/Help"));
    // H opens help anywhere.
    frame(&mut game, &[], &["help"]);
    assert!(visible(&game, "Hud/Overlay/Ui/Help"));
    frame(&mut game, &[], &["help"]);
    // Back to the hearth from the menu.
    frame(&mut game, &[], &["pause"]);
    for _ in 0..6 {
        frame(&mut game, &[], &["less"]);
    }
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Doors"));
    // Both switches come back on from the title screen's menu (shared).
    game.tree.change_scene("scenes/title.escene");
    idle(&mut game, 3);
    // (No run and no intro yet: "start", without "new game".)
    assert_eq!(text(&game, "Menu/Item1"), "start");
    assert_eq!(text(&game, "Menu/Item3"), "music:  off");
    assert_eq!(text(&game, "Menu/Item4"), "sounds:  off");
    for _ in 0..2 {
        frame(&mut game, &[], &["less"]);
    }
    frame(&mut game, &[], &["ok"]);
    frame(&mut game, &[], &["less"]);
    frame(&mut game, &[], &["ok"]);
    assert_eq!(text(&game, "Menu/Item3"), "music:  on");
    assert_eq!(text(&game, "Menu/Item4"), "sounds:  on");
    no_errors(&mut game);
}

#[test]
fn story_cards_show_once_and_the_tutorial_follows_the_player() {
    let mut game = start_dev();
    idle(&mut game, 3);
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Hint/Line1"),
        "LEFT / RIGHT move     SPACE jump"
    );
    for _ in 0..20 {
        frame(&mut game, &["right"], &[]);
    }
    idle(&mut game, 2);
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Hint/Line1"),
        "walk to door 1 and press UP"
    );
    // Course 1's card, typed out; the first press shows it all.
    game.tree.change_scene("scenes/course1.escene");
    idle(&mut game, 5);
    assert!(visible(&game, "Hud/Overlay/Ui/Card"));
    assert_eq!(text(&game, "Hud/Overlay/Ui/Card/Title"), "1  ASH STEPS");
    assert!(
        !visible(&game, "Hud/Overlay/Ui/Hint"),
        "no hint over a card"
    );
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 1);
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Card/Line1"),
        "the lowest slopes."
    );
    assert_eq!(text(&game, "Hud/Overlay/Ui/Card/Prompt"), "SPACE");
    idle(&mut game, 20);
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 2);
    assert!(!visible(&game, "Hud/Overlay/Ui/Card"));
    assert_eq!(
        text(&game, "Hud/Overlay/Ui/Hint/Line1"),
        "cross START, grab the embers,"
    );
    // Once only.
    goto(&mut game, "scenes/hearth.escene");
    game.tree.change_scene("scenes/course1.escene");
    idle(&mut game, 5);
    assert!(!visible(&game, "Hud/Overlay/Ui/Card"), "told once");
    // The dev tool unreads them.
    dev_run(&mut game, "STORY", "unread every story card");
    frame(&mut game, &[], &["dev"]);
    game.tree.change_scene("scenes/course1.escene");
    idle(&mut game, 5);
    assert!(visible(&game, "Hud/Overlay/Ui/Card"), "told again");
    // F1 takes over from a card.
    frame(&mut game, &[], &["dev"]);
    assert!(dev_open(&game));
    assert!(!visible(&game, "Hud/Overlay/Ui/Card"));
    no_errors(&mut game);
}

#[test]
fn dev_glows_time_skip_hud_and_screens() {
    let mut game = start_dev();
    walk_and_use(&mut game, "Doors/Door1");
    bot_run(&mut game, 40.0).expect("the bot clears course 1");
    idle(&mut game, 3);
    dev_run(&mut game, "PROGRESS", "+10 afterglows (routed courses)");
    assert!(text(&game, "Hud/Rate").contains("10 afterglows"));
    let before = embers(&game);
    dev_run(&mut game, "PROGRESS", "skip 10 minutes of income");
    assert!(
        embers(&game) > before + 1000,
        "{before} → {}",
        embers(&game)
    );
    dev_run(&mut game, "STORY", "hide the HUD");
    frame(&mut game, &[], &["dev"]);
    idle(&mut game, 2);
    assert!(!visible(&game, "Hud/Embers"));
    assert_eq!(text(&game, "Hud/Dev/Panel/Row7"), "[x] music");
    dev_run(&mut game, "STORY", "] music");
    assert_eq!(text(&game, "Hud/Dev/Panel/Row7"), "[ ] music");
    dev_run(&mut game, "STORY", "] music");
    assert_eq!(text(&game, "Hud/Dev/Panel/Row7"), "[x] music");
    dev_run(&mut game, "STORY", "play the intro");
    idle(&mut game, 3);
    assert!(has(&game, "Skip"), "the intro");
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 3);
    assert!(has(&game, "Doors"));
    no_errors(&mut game);
}

#[test]
fn the_glass_mine_has_lifts_spikes_jets_and_a_relic() {
    let mut game = start();
    goto(&mut game, "scenes/course9.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    // Lift 1: stand on its deck at the bottom, and it rises to floor B
    // (its top at y 216), carrying the spark; stepping off, it sinks.
    let (lx, fa, fb) = (32.0 * T + 6.0, 336.0, 216.0);
    place(&mut game, lx, fa - 8.0);
    idle(&mut game, 20);
    assert!(spark(&game).is_on_floor());
    let start_y = spark(&game).transform.position.y;
    idle(&mut game, 60 * 3);
    no_errors(&mut game);
    let y = spark(&game).transform.position.y;
    assert!(
        y < start_y - 100.0,
        "the lift carried the spark up: {start_y} -> {y}"
    );
    assert!((y - (fb - 7.0)).abs() < 3.0, "it stops at floor B: {y}");
    // Off the deck onto floor B: the lift goes back down.
    for _ in 0..40 {
        frame(&mut game, &["right"], &[]);
    }
    idle(&mut game, 60 * 3);
    let car = game.tree.global_position(node(&game, "Lift1/Shaft/Car")).y;
    assert!(car > fa - 2.0, "the lift sank back: {car}");

    // Spikes and fire send the spark back to the start, mid-run.
    goto(&mut game, "scenes/course9.escene");
    idle(&mut game, 10);
    place(&mut game, 12.0 * T, fa - 30.0);
    idle(&mut game, 40);
    no_errors(&mut game);
    assert!(
        spark(&game).transform.position.x < 5.0 * T,
        "spikes: back to the start"
    );
    // A jet: wait for it to burn, standing in it.
    place(&mut game, 17.0 * T + 6.0, fa - 8.0);
    let mut burned = false;
    for _ in 0..60 * 3 {
        frame(&mut game, &[], &[]);
        if spark(&game).transform.position.x < 5.0 * T {
            burned = true;
            break;
        }
    }
    assert!(burned, "the jet's flame sends the spark back");

    // The relic: +10% income, kept.
    let before = text(&game, "Hud/Overlay/Ui/Hint/Line1");
    let relic = game.tree.global_position(node(&game, "Relic"));
    place(&mut game, relic.x, relic.y);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(
        text(&game, "Hud/Hint").starts_with("relic found"),
        "{before}"
    );
}

#[test]
fn the_furnace_heart_builds_and_starts_on_the_floor() {
    let mut game = start();
    goto(&mut game, "scenes/course10.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert!(game.tree.nodes_in_group("motes").len() >= 40);
    assert_eq!(text(&game, "Exit/Sign"), "[up] hearth");
}

// --- Saves, the released game's dev tools, OGG ---

#[test]
fn a_closed_game_comes_back_where_it_was() {
    let saves = saves_dir();
    let mut game = start_in(&saves);
    walk_and_use(&mut game, "Doors/Door1");
    bot_run(&mut game, 40.0).expect("the bot clears course 1");
    idle(&mut game, 3);
    tree_buy(&mut game, "AFTERGLOWS", "1");
    tree_close(&mut game);
    // The pause menu's music switch is saved too.
    frame(&mut game, &[], &["pause"]);
    let music = (1..=8)
        .find(|i| text(&game, &format!("Hud/Overlay/Ui/Menu/Item{i}")).starts_with("music"))
        .unwrap();
    for _ in 1..music {
        frame(&mut game, &[], &["less"]);
    }
    frame(&mut game, &[], &["ok"]);
    assert_eq!(
        text(&game, &format!("Hud/Overlay/Ui/Menu/Item{music}")),
        "music:  off"
    );
    frame(&mut game, &[], &["pause"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    // "[up] " marks a door the spark stands at with something to buy.
    let door_info = |game: &Game| {
        text(game, "Doors/Door1/Card/Info")
            .trim_start_matches("[up] ")
            .to_string()
    };
    let door = door_info(&game);
    // What 8 seconds earn, to compare after loading.
    let from = embers(&game);
    idle(&mut game, 60 * 8);
    let earned = embers(&game) - from;
    assert!(earned > 0);
    // A scene opening writes the save: into course 1 and home again.
    // (Income after the last save is lost on closing: up to 30 s.)
    walk_and_use(&mut game, "Doors/Door1");
    frame(&mut game, &[], &["restart"]);
    idle(&mut game, 3);
    let kept = embers(&game);
    drop(game);
    for file in ["save.ron", "route1.ron"] {
        assert!(saves.join(file).is_file(), "{file} written");
    }
    assert!(!saves.join("route2.ron").exists(), "no route, no file");

    // Opened again: the title offers to continue; the hearth is as it was.
    let mut game = title_in(&saves);
    idle(&mut game, 3);
    assert_eq!(text(&game, "Menu/Item1"), "continue");
    assert_eq!(text(&game, "Menu/Item2"), "new game");
    assert_eq!(text(&game, "Menu/Item4"), "music:  off");
    goto(&mut game, "scenes/hearth.escene");
    no_errors(&mut game);
    let now = embers(&game);
    assert_eq!(door_info(&game), door, "the route and its afterglow");
    assert!(text(&game, "Hud/Rate").ends_with("1 afterglow"));
    let from = embers(&game);
    idle(&mut game, 60 * 8);
    let again = embers(&game) - from;
    assert!(
        again.abs_diff(earned) <= 1,
        "earns as before: {earned} → {again}"
    );
    assert!(!has(&game, "Music"), "music stays off");
    // No offline gains: what was saved, plus a few frames of income.
    assert!(now >= kept && now <= kept + 2, "{kept} → {now}");
    // The afterglow replays the saved route in course 1.
    walk_and_use(&mut game, "Doors/Door1");
    idle(&mut game, 3);
    assert_eq!(game.tree.nodes_in_group("glows").len(), 1);
    idle(&mut game, 120);
    no_errors(&mut game);
}

#[test]
fn a_new_game_from_the_title_wipes_the_save() {
    let saves = saves_dir();
    let mut game = start_in(&saves);
    walk_and_use(&mut game, "Doors/Door1");
    bot_run(&mut game, 40.0).expect("course 1");
    idle(&mut game, 3);
    drop(game);
    assert!(saves.join("route1.ron").is_file());
    let mut game = title_in(&saves);
    idle(&mut game, 3);
    assert_eq!(text(&game, "Menu/Item2"), "new game");
    // The first press asks; moving away takes it back.
    frame(&mut game, &[], &["less"]);
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    assert_eq!(text(&game, "Menu/Item2"), "erase everything? again");
    frame(&mut game, &[], &["more"]);
    idle(&mut game, 1);
    assert_eq!(text(&game, "Menu/Item2"), "new game");
    assert!(saves.join("route1.ron").is_file());
    frame(&mut game, &[], &["less"]);
    frame(&mut game, &[], &["ok"]);
    frame(&mut game, &[], &["ok"]);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(has(&game, "Line1"), "the intro");
    assert!(!saves.join("route1.ron").exists(), "the route is gone");
    drop(game);
    let mut game = title_in(&saves);
    idle(&mut game, 3);
    assert_eq!(text(&game, "Menu/Item1"), "start");
}

#[test]
fn a_broken_or_newer_save_starts_a_new_game() {
    for text_saved in [
        "not ron at all",
        "Map({\"version\": Int(99), \"embers\": Int(5)})",
    ] {
        let saves = saves_dir();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("save.ron"), text_saved).unwrap();
        std::fs::write(saves.join("route1.ron"), "Int(3)").unwrap();
        let mut game = title_in(&saves);
        idle(&mut game, 3);
        no_errors(&mut game);
        assert_eq!(text(&game, "Menu/Item1"), "start", "{text_saved}");
    }
    // A save from an older shape keeps what it has; a bad route is dropped.
    let saves = saves_dir();
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(
        saves.join("save.ron"),
        "Map({\"version\": Int(1), \"embers\": Float(987.0), \"lifetime\": Float(2000.0)})",
    )
    .unwrap();
    std::fs::write(saves.join("route1.ron"), "Map({\"x\": Array([Int(1)])})").unwrap();
    let mut game = title_in(&saves);
    idle(&mut game, 3);
    no_errors(&mut game);
    assert_eq!(text(&game, "Menu/Item1"), "continue");
    goto(&mut game, "scenes/hearth.escene");
    no_errors(&mut game);
    assert_eq!(embers(&game), 987);
    assert_eq!(text(&game, "Doors/Door1/Card/Info"), "no route yet");
}

/// "relit in 0:23" read as 23 seconds: the ending names its units.
#[test]
fn the_ending_tells_the_time_in_minutes_and_hours() {
    for (seconds, line) in [
        (20, "relit in 1 min"),
        (1424, "relit in 23 min"),
        (3900, "relit in 1 h 05 min"),
    ] {
        let saves = saves_dir();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(
            saves.join("save.ron"),
            format!("Map({{\"version\": Int(1), \"play_time\": Float({seconds}.0)}})"),
        )
        .unwrap();
        let mut game = title_in(&saves);
        idle(&mut game, 3);
        goto(&mut game, "scenes/ending.escene");
        idle(&mut game, 60 * 4);
        frame(&mut game, &[], &["back"]);
        idle(&mut game, 3);
        no_errors(&mut game);
        assert_eq!(text(&game, "Text/Time"), line);
    }
}

/// The released game ships its tools: the dev panel (every cheat off)
/// and the Bench.
#[test]
fn the_released_game_has_its_dev_tools_and_bench() {
    let mut game = start();
    idle(&mut game, 10);
    assert!(!dev_open(&game), "closed until F1");
    frame(&mut game, &[], &["dev"]);
    idle(&mut game, 1);
    assert!(dev_open(&game));
    for row in 1..=11 {
        let line = text(&game, &format!("Hud/Dev/Panel/Row{row}"));
        assert!(!line.starts_with("[x]"), "a cheat is on: {line}");
    }
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 1);
    assert!(!dev_open(&game));
    frame(&mut game, &[], &["bench"]);
    idle(&mut game, 3);
    assert_eq!(text(&game, "Overlay/Title"), "BENCH");
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 3);
    assert!(has(&game, "Doors"), "back in the hearth");
    no_errors(&mut game);
}

/// A fast machine ramps for minutes: G stops it, Escape leaves at once.
#[test]
fn the_bench_ramp_can_be_stopped() {
    let mut game = start();
    frame(&mut game, &[], &["bench"]);
    idle(&mut game, 3);
    frame(&mut game, &[], &["ramp"]);
    idle(&mut game, 70);
    assert!(text(&game, "Overlay/Mode").ends_with("ramping"));
    frame(&mut game, &[], &["ramp"]);
    idle(&mut game, 1);
    assert!(!text(&game, "Overlay/Mode").ends_with("ramping"));
    assert!(text(&game, "Overlay/Line1").starts_with("ramp ("));
    frame(&mut game, &[], &["ramp"]);
    idle(&mut game, 10);
    frame(&mut game, &[], &["back"]);
    idle(&mut game, 3);
    assert!(has(&game, "Doors"), "back in the hearth");
    no_errors(&mut game);
}

/// One button, one thing at a time: Select opened the upgrade tree and
/// left the course at once.
#[test]
fn the_upgrade_button_does_not_leave_the_course() {
    let text = std::fs::read_to_string(format!("{AFTERGLOW}/actions.ron")).unwrap();
    let map = ember::input::ActionMap::from_ron(&text).unwrap();
    let pads = |name: &str| {
        let a = map.actions.iter().find(|a| a.name == name).unwrap();
        a.gamepad.clone()
    };
    for during_play in ["jump", "dash", "blink", "use", "restart"] {
        for panel in ["upgrades", "pause"] {
            assert!(
                !pads(during_play).iter().any(|b| pads(panel).contains(b)),
                "{during_play} and {panel} share a button"
            );
        }
    }
}

#[test]
fn every_sound_is_ogg_and_every_one_named_exists() {
    let root = Path::new(AFTERGLOW);
    let mut named = std::collections::BTreeSet::new();
    for dir in ["scenes", "scenes/music", "scripts", "scripts/ui"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            assert!(!text.contains(".wav\""), "{} names a WAV", path.display());
            for part in text.split('"').skip(1).step_by(2) {
                if part.starts_with("sfx/") && part.ends_with(".ogg") {
                    named.insert(part.to_string());
                }
            }
        }
    }
    assert!(named.len() >= 20, "{named:?}");
    for rel in &named {
        let bytes = std::fs::read(root.join(rel)).unwrap_or_else(|_| panic!("{rel} missing"));
        assert_eq!(&bytes[..4], b"OggS", "{rel}");
    }
    let wavs: Vec<_> = std::fs::read_dir(root.join("sfx"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
        .collect();
    assert!(wavs.is_empty(), "WAVs left: {wavs:?}");
}

/// [`start`], saving in `saves`.
fn start_in(saves: &Path) -> Game {
    let mut game = title_in(saves);
    goto(&mut game, "scenes/hearth.escene");
    game
}

/// The editor's F6 plays one scene, without the title screen that reads
/// the save: it once wrote an empty game over it.
#[test]
fn a_scene_played_alone_keeps_the_save() {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            if e.path().is_dir() {
                copy(&e.path(), &to.join(e.file_name()));
            } else {
                std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
            }
        }
    }
    let saves = saves_dir();
    let mut game = start_in(&saves);
    frame(&mut game, &[], &["test_grant"]);
    goto(&mut game, "scenes/hearth.escene");
    let kept = embers(&game);
    assert!(kept > 0);
    drop(game);

    let alone = saves_dir();
    copy(Path::new(AFTERGLOW), &alone);
    let file = alone.join("game.eproject");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("title.escene", "hearth.escene")).unwrap();
    let (p, assets) = ProjectRun::new(&alone).load().unwrap();
    let p = p.with_storage(Storage::in_dir("afterglow", &saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    idle(&mut game, 3);
    no_errors(&mut game);
    assert!(embers(&game) >= kept, "the save is played");
    drop(game);
    let mut game = start_in(&saves);
    idle(&mut game, 3);
    assert!(embers(&game) >= kept, "and kept");
}

/// Course 11 was built in the editor alone. It plays like the rest:
/// the bot runs it gate to gate, banks its motes and takes the route.
#[test]
fn the_course_built_in_the_editor_is_run_gate_to_gate() {
    let mut game = start();
    goto(&mut game, "scenes/course11.escene");
    idle(&mut game, 30);
    no_errors(&mut game);
    assert!(spark(&game).is_on_floor());
    assert_eq!(game.tree.nodes_in_group("motes").len(), 25);
    let took = bot_run(&mut game, 60.0);
    no_errors(&mut game);
    let took = took.unwrap_or_else(|| {
        panic!(
            "the bot did not finish; the spark is at {:?}",
            spark(&game).transform.position
        )
    });
    assert!(took < 30.0, "{took}");
    idle(&mut game, 3);
    assert!(embers(&game) > 0, "the run is banked");
    let door = text(&game, "Doors/Door11/Name");
    assert_eq!(door, "11 DEEP SEAM");
    // Its route has an afterglow to buy, on the tree's second row.
    let cost = tree_select(&mut game, "AFTERGLOWS", "11");
    assert!(cost.ends_with("embers"), "{cost}");
    tree_close(&mut game);
    no_errors(&mut game);
    println!("{took:.1} s, {} embers", embers(&game));
}

/// What the play-test of 2026-12-15 found: a sky layer's pictures drew at
/// `z` 0, over the fireplace, the anvil and every afterglow.
#[test]
fn the_sky_draws_behind_everything_else() {
    let mut game = start();
    let scenes = std::iter::once("scenes/hearth.escene".to_string())
        .chain((1..=11).map(|c| format!("scenes/course{c}.escene")));
    for scene in scenes {
        goto(&mut game, &scene);
        for layer in ["Far", "Near"] {
            let layer = node(&game, layer);
            for picture in game.tree.children(layer) {
                let z = game.tree.global_z(*picture);
                assert!(z <= -8.0, "{scene}: a sky picture draws at {z}");
            }
        }
    }
    goto(&mut game, "scenes/hearth.escene");
    let fire = game.tree.global_z(node(&game, "Forge"));
    let wall = game.tree.global_z(node(&game, "Back"));
    assert!(wall < fire, "the fireplace is before the wall");
}

#[test]
fn the_first_relic_takes_one_jump() {
    let mut game = start();
    goto(&mut game, "scenes/course1.escene");
    let relic = game.tree.global_position(node(&game, "Relic"));
    // On the ledge under it, with no move bought.
    place(&mut game, relic.x, 124.0);
    idle(&mut game, 20);
    assert!(!text(&game, "Hud/Hint").starts_with("relic found"));
    jump_height(&mut game, false);
    assert!(
        text(&game, "Hud/Hint").starts_with("relic found"),
        "{:?}",
        text(&game, "Hud/Hint")
    );
    no_errors(&mut game);
}

#[test]
fn only_the_door_the_spark_is_at_shows_its_card() {
    let mut game = start();
    goto(&mut game, "scenes/hearth.escene");
    for at in 1..=11 {
        let door = game
            .tree
            .global_position(node(&game, &format!("Doors/Door{at}")));
        place(&mut game, door.x, door.y);
        idle(&mut game, 5);
        let shown: Vec<i32> = (1..=11)
            .filter(|d| {
                prop(&game, &format!("Doors/Door{d}/Card"), "visible") == Some(Variant::Bool(true))
            })
            .collect();
        assert_eq!(shown, [at]);
    }
    no_errors(&mut game);
}
