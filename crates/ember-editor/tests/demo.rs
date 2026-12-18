//! Demos (v0.4), headless and at full speed: the sample demo plays on a
//! copy of the player's demo game through the real UI and saves what it
//! made; a missing target stops a demo with an error naming its line and
//! the closest texts; Shell steps are skipped without consent; the
//! bridge has no way to start one.

use ember_editor::app::build_app_tree;
use ember_editor::demo::player::{Options, Player, ShellPolicy, Status};
use ember_editor::demo::{self, Headless};
use ember_script::demo::DemoScript;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn engine() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh copy of the player's demo game.
fn game() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-demo-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    demo::copy_game(&engine().join("crates/ember-player/demo"), &dir).unwrap()
}

/// The editor on `game`'s main scene, `source` playing on it, with no
/// window and no editor settings of the user's.
fn demo_on(game: &Path, source: &str, shell: ShellPolicy) -> Headless {
    let opened = ember_editor::project::open_project_on(
        game,
        None,
        std::sync::Arc::new(ember_scene::builtin_classes()),
    )
    .unwrap();
    let script = DemoScript::new("t.luau", source).unwrap();
    let opts = Options {
        fast: true,
        shell,
        ..Options::default()
    };
    demo::headless(
        build_app_tree(opened.app),
        Player::new(script, "t.luau", opts),
    )
}

fn play(game: &Path, source: &str) -> Headless {
    let mut d = demo_on(game, source, ShellPolicy::Skip);
    demo::run_headless(&mut d, 20_000);
    d
}

#[test]
fn the_first_scene_demo_plays_to_its_end_and_saves_its_sprite() {
    let game = game();
    let original =
        std::fs::read_to_string(engine().join("crates/ember-player/demo/scenes/main.escene"))
            .unwrap();
    let source = std::fs::read_to_string(engine().join("demos/first-scene.luau")).unwrap();
    let d = play(&game, &source);
    assert_eq!(*d.player.status(), Status::Finished);
    let saved = std::fs::read_to_string(game.join("scenes/main.escene")).unwrap();
    let at = saved
        .find("name: \"Hero\"")
        .expect("the demo's sprite was saved");
    let hero = &saved[at..];
    assert!(hero.contains("class: \"Sprite\""), "{hero}");
    assert!(hero.contains("\"filter\": String(\"Nearest\")"), "{hero}");
    assert!(
        hero.contains("\"texture\": String(\"art/flame.png\")"),
        "{hero}"
    );
    // Y typed, X dragged with Cmd held (one point a pixel).
    assert!(hero.contains("\"position\": Vec2(75.0, 148.0)"), "{hero}");
    // The game it was copied from is as it was.
    let after =
        std::fs::read_to_string(engine().join("crates/ember-player/demo/scenes/main.escene"))
            .unwrap();
    assert_eq!(original, after);
}

#[test]
fn the_built_in_demos_are_the_files() {
    for d in demo::BUILT_IN {
        let path = engine().join(format!("demos/{}.luau", d.id));
        assert_eq!(d.script, std::fs::read_to_string(path).unwrap(), "{}", d.id);
    }
    // The first plays on the sample game, the tour makes its own.
    assert!(demo::BUILT_IN[0].sample_game);
    assert!(!demo::BUILT_IN[1].sample_game);
}

#[test]
fn a_missing_target_names_the_line_and_the_closest_texts() {
    let d = play(&game(), "demo.wait(0.1)\ndemo.click(\"Add Nod\")\n");
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(
        message.starts_with("t.luau:2: no control shows \"Add Nod\""),
        "{message}"
    );
    assert!(message.contains("Closest:"), "{message}");
}

#[test]
fn two_equal_matches_are_an_error_that_lists_them() {
    let d = play(&game(), "demo.click(\"Scene\")");
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(message.contains("matches 2 places"), "{message}");
    assert!(
        message.contains("left dock") && message.contains("scene view"),
        "{message}"
    );
}

#[test]
fn find_and_wait_for_see_what_shows() {
    let d = play(
        &game(),
        r#"
        assert(demo.find("Inspector").kind == "text")
        assert(demo.find({ tooltip = "Save the scene" }) ~= nil)
        assert(demo.find("Nothing like this") == nil)
        demo.click({ tab = "Console" })
        demo.wait_for({ text = "Type Luau, Enter runs it" }, 1)
        demo.click({ text = "Hide the bottom dock", within = "bottom dock" })
        "#,
    );
    // A tooltip is named by `tooltip`, not `text`: the last click fails.
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(message.contains("t.luau:7:"), "{message}");
    let d = play(
        &game(),
        r#"
        demo.click({ tab = "Console" })
        demo.click({ tooltip = "Hide the bottom dock" })
        demo.wait_gone({ text = "Type Luau, Enter runs it" }, 1)
        "#,
    );
    assert_eq!(*d.player.status(), Status::Finished);
}

#[test]
fn shell_steps_are_skipped_without_consent() {
    let mut d = demo_on(
        &game(),
        "demo.shell(\"echo hello\")\ndemo.wait(0.1)",
        ShellPolicy::Skip,
    );
    assert_eq!(d.player.shell_commands(), ["echo hello"]);
    assert!(demo::run_headless(&mut d, 2_000));
    // Asked in a window: nothing plays until the viewer answers.
    let mut d = demo_on(&game(), "demo.shell(\"echo hello\")", ShellPolicy::Ask);
    demo::run_headless(&mut d, 30);
    assert_eq!(*d.player.status(), Status::Asking);
}

#[test]
fn typing_never_reaches_the_shell_and_shell_needs_its_keys() {
    // The Shell does not have the keys here: demo.shell says how to
    // give them, and does not type.
    let mut d = demo_on(&game(), "demo.shell(\"ls\")", ShellPolicy::Allow);
    demo::run_headless(&mut d, 2_000);
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(
        message.contains("the Shell does not have the keys"),
        "{message}"
    );
}

#[test]
fn the_bridge_cannot_start_a_demo() {
    for op in ember_editor::bridge::OPS {
        assert!(!op.contains("demo"), "{op}");
    }
    // The editor's own Luau (scripts, the console, the bridge's
    // run_luau) has no `demo` table.
    let game = game();
    let mut ws = ember_editor::scripting::Workspace::new(
        game.to_str().unwrap(),
        ember_scene::builtin_classes(),
    )
    .unwrap();
    let mut out = |_: &str| {};
    ember_script::editor::run("t.luau", "assert(demo == nil)", &mut ws, &mut out).unwrap();
    let mut console = ember_script::editor::EditorConsole::new().unwrap();
    let reply = console.run("return demo == nil", &mut ws);
    assert_eq!(reply.value.as_deref(), Some("true"), "{reply:?}");
}

#[test]
fn the_built_in_sample_game_is_the_whole_demo_game() {
    let root = engine().join("crates/ember-player/demo");
    let mut files = Vec::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let rel = path.strip_prefix(&root).unwrap();
                files.push(rel.to_str().unwrap().replace('\\', "/"));
            }
        }
    }
    files.sort();
    let built_in: Vec<&str> = demo::SAMPLE_GAME.iter().map(|(p, _)| *p).collect();
    assert_eq!(files, built_in);
    let out = std::env::temp_dir().join(format!("ember-editor-sample-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let game = demo::write_sample_game(&out).unwrap();
    for (path, bytes) in demo::SAMPLE_GAME {
        assert_eq!(std::fs::read(game.join(path)).unwrap(), *bytes, "{path}");
    }
}

#[test]
fn the_help_menu_lists_the_built_in_demos() {
    let d = play(
        &game(),
        r#"
        demo.click("Help")
        assert(demo.find("Demo: Your First Scene") ~= nil)
        assert(demo.find("Demo: Make a Game from Nothing") ~= nil)
        demo.key("escape")
        "#,
    );
    assert_eq!(*d.player.status(), Status::Finished);
}

#[test]
fn the_guide_names_every_call_and_target_key() {
    let guide = std::fs::read_to_string(engine().join("docs/guides/demos.md")).unwrap();
    for (name, _, _) in ember_script::demo::ENTRIES {
        assert!(guide.contains(&format!("`demo.{name}(")), "demo.{name}");
    }
    for key in ember_script::demo::TARGET_KEYS {
        assert!(guide.contains(&format!("{key} = ")), "{key}");
    }
}

#[test]
fn a_held_key_plays_the_game_and_a_line_break_presses_enter() {
    // The sample game's flame walks right while the arrow is held; the
    // console's `\n` runs each line as Enter would.
    let d = play(
        &game(),
        r#"
        demo.click({ tooltip = "Play the game from its main scene" })
        demo.wait_for({ text = "Stop" })
        demo.click({ tab = "Console" })
        demo.click({ text = "Type Luau, Enter runs it" })
        demo.type("x0 = tree.find(\"Player\").position.x\n")
        demo.click({ within = "scene view" })
        demo.key("right", 1)
        demo.click({ text = "Type Luau, Enter runs it" })
        demo.type("tree.find(\"Player\").position.x - x0 > 40\n")
        demo.wait_for({ text = "true", within = "bottom dock", exact = true }, 2)
        "#,
    );
    assert_eq!(
        *d.player.status(),
        Status::Finished,
        "{:?}",
        d.player.status()
    );
}

#[test]
fn a_node_target_points_at_the_node_in_the_scene_view() {
    let game = game();
    let before = std::fs::read_to_string(game.join("scenes/main.escene")).unwrap();
    let d = play(
        &game,
        r#"
        local at = demo.find({ node = "Player" })
        assert(at ~= nil and at.within == "scene view")
        assert(demo.find({ node = "Demo/Player/Body" }) ~= nil)
        demo.click({ text = "Player", within = "left dock", exact = true })
        demo.drag({ node = "Player" }, { dx = 48 })
        demo.key("cmd+s")
        demo.wait_gone({ text = "main.escene ●" })
        demo.click({ node = "Embers" })
        "#,
    );
    // Two nodes are named Embers: the last step says how to pick one.
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(message.contains("t.luau:9:"), "{message}");
    assert!(message.contains("name a parent too"), "{message}");
    // The drag moved the player to the right, and nothing else.
    let after = std::fs::read_to_string(game.join("scenes/main.escene")).unwrap();
    let x = |scene: &str| -> f32 {
        let at = scene.find("name: \"Player\"").unwrap();
        let p = &scene[at..];
        let v = &p[p.find("Vec2(").unwrap() + 5..];
        v[..v.find(',').unwrap()].parse().unwrap()
    };
    assert!(
        x(&after) > x(&before) + 20.0,
        "{} → {}",
        x(&before),
        x(&after)
    );
    let d = play(
        &game,
        r#"
        demo.click({ tab = "Project" })
        demo.double_click({ text = "flame.luau", within = "left dock" })
        demo.wait_for({ text = "Reload" })
        demo.click({ node = "Player" })
        "#,
    );
    // Behind the script view, no node can be pointed at.
    let Status::Failed(message) = d.player.status() else {
        panic!("{:?}", d.player.status());
    };
    assert!(message.contains("the scene view is not shown"), "{message}");
}

/// The Grand Tour, from the start screen: a work folder with the
/// editor's settings in `home/` and New Game's games in `games/`.
fn tour() -> (Headless, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let work = std::env::temp_dir().join(format!(
        "ember-editor-tour-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&work);
    let games = work.join("games");
    std::fs::create_dir_all(&games).unwrap();
    let store = ember_assets::storage::Storage::in_dir("ember-editor", work.join("home"));
    let (tree, _) = demo::start_tree(ember_scene::builtin_classes(), None, &games, store).unwrap();
    let source = std::fs::read_to_string(engine().join("demos/tour.luau")).unwrap();
    let script = DemoScript::new("tour.luau", &source).unwrap();
    let opts = Options {
        fast: true,
        shell: ShellPolicy::Skip,
        ..Options::default()
    };
    let mut d = demo::headless(tree, Player::new(script, "tour.luau", opts));
    demo::run_headless(&mut d, demo::HEADLESS_FRAMES);
    (d, work)
}

#[test]
fn the_tour_makes_firefly_night_from_the_start_screen() {
    let started = std::time::Instant::now();
    let (d, work) = tour();
    assert_eq!(
        *d.player.status(),
        Status::Finished,
        "{:?}",
        d.player.status()
    );
    let game = work.join("games/firefly-night");
    let project = std::fs::read_to_string(game.join("game.eproject")).unwrap();
    assert!(project.contains("name: \"Firefly Night\""), "{project}");
    assert!(
        project.contains("virtual_resolution: Some((640, 360))"),
        "{project}"
    );
    // The input map: four actions, each on its arrow key.
    let actions = std::fs::read_to_string(game.join("actions.ron")).unwrap();
    for (name, key) in [
        ("left", "Left"),
        ("right", "Right"),
        ("up", "Up"),
        ("down", "Down"),
    ] {
        assert!(
            actions.contains(&format!("(name: \"{name}\", keys: [{key}])")),
            "{actions}"
        );
    }
    // The script, typed in the script view and saved, indented by the
    // editor itself.
    let script = std::fs::read_to_string(game.join("scripts/firefly.luau")).unwrap();
    assert!(
        script.contains(
            "export = { speed = 120 }\n\nfunction physics_process(self, dt)\n  \
             local move = input.vector(\"left\", \"right\", \"up\", \"down\")\n  \
             self.velocity = move * self.speed\n  self:move_and_slide()\nend"
        ),
        "{script}"
    );
    // The scene: every node in its place, and the speed kept from Play.
    let scene = std::fs::read_to_string(game.join("scenes/main.escene")).unwrap();
    let node = |name: &str| -> &str {
        let at = scene
            .find(&format!("name: \"{name}\""))
            .unwrap_or_else(|| panic!("no {name} in\n{scene}"));
        let rest = &scene[at..];
        &rest[..rest[1..].find("name: ").map_or(rest.len(), |n| n + 1)]
    };
    let firefly = node("Firefly");
    assert!(firefly.contains("class: \"KinematicBody2D\""), "{firefly}");
    assert!(
        firefly.contains("script: \"scripts/firefly.luau\""),
        "{firefly}"
    );
    assert!(
        firefly.contains("\"position\": Vec2(160.0, 180.0)"),
        "{firefly}"
    );
    assert!(firefly.contains("\"speed\": Int(240)"), "{firefly}");
    let glow = node("Glow");
    assert!(glow.contains("parent: \"Firefly\""), "{glow}");
    assert!(glow.contains("\"shape\": String(\"Circle\")"), "{glow}");
    assert!(glow.contains("\"blend\": String(\"Add\")"), "{glow}");
    assert!(
        glow.contains("\"color\": Color(1.0, 0.8784314, 0.4, 1.0)"),
        "{glow}"
    );
    let light = node("Light2D");
    assert!(light.contains("parent: \"Firefly\""), "{light}");
    assert!(light.contains("\"radius\": Float(110.0)"), "{light}");
    assert!(node("Particles2D").contains("parent: \"Firefly\""));
    let pond = node("Pond");
    assert!(pond.contains("\"material\": String(\"water\")"), "{pond}");
    assert!(pond.contains("\"amplitude\": Float(2.0)"), "{pond}");
    assert!(pond.contains("\"size\": Vec2(640.0, 60.0)"), "{pond}");
    let waves = node("Waves");
    assert!(waves.contains("class: \"Tween\""), "{waves}");
    assert!(waves.contains("parent: \"Pond\""), "{waves}");
    assert!(
        waves.contains("\"property\": String(\"material_params/amplitude\")"),
        "{waves}"
    );
    assert!(
        waves.contains("\"repeat\": String(\"PingPong\")"),
        "{waves}"
    );
    assert!(waves.contains("process_mode: \"always\""), "{waves}");
    assert!(node("Night").contains("class: \"Darkness2D\""));
    let title = node("Title");
    assert!(
        title.contains("\"text\": String(\"Firefly Night\")"),
        "{title}"
    );
    assert!(title.contains("z: 60.0"), "{title}");
    // The meadow, dragged to the top of the Scene tree, draws first.
    let meadow = node("Meadow");
    assert!(meadow.contains("\"size\": Vec2(640.0, 360.0)"), "{meadow}");
    assert!(scene.find("name: \"Meadow\"") < scene.find("name: \"Firefly\""));
    // Editor Settings put back as they came: the theme, the accent and
    // the docks.
    let settings = std::fs::read_to_string(work.join("home/settings.json")).unwrap_or_default();
    assert!(!settings.contains("ember-light"), "{settings}");
    assert!(!settings.contains("4FB6A0"), "{settings}");
    eprintln!(
        "the tour played in {:.1} s",
        started.elapsed().as_secs_f32()
    );
}

/// Frames (at 60 a second, played in time, not fast) from the first
/// caption going up to `second` showing, and to the demo's end.
fn paced(source: &str, second: &str, speed: f64) -> (usize, usize) {
    use ember_core::MainLoop;
    use ember_input::InputSink;
    let opened = ember_editor::project::open_project_on(
        &game(),
        None,
        std::sync::Arc::new(ember_scene::builtin_classes()),
    )
    .unwrap();
    let script = DemoScript::new("t.luau", source).unwrap();
    let opts = Options {
        fast: false,
        speed,
        shell: ShellPolicy::Skip,
        echo: false,
    };
    let mut d = demo::headless(
        build_app_tree(opened.app),
        Player::new(script, "t.luau", opts),
    );
    assert!(d.init());
    let (mut first, mut changed) = (None, None);
    for frame in 0..1_000 {
        d.set_input(ember_input::Input::default());
        d.process(1.0 / 60.0);
        d.draw();
        d.inner.rendering_mut().inner.clear_calls();
        let caption = d.player.overlay().caption.map(|c| c.text);
        match caption.as_deref() {
            Some(t) if t == second => {
                changed.get_or_insert(frame);
            }
            Some(_) => {
                first.get_or_insert(frame);
            }
            None => {}
        }
        if d.player.status().over() {
            let first = first.unwrap();
            return (changed.unwrap() - first, frame - first);
        }
    }
    panic!("the demo did not end");
}

#[test]
fn a_caption_stays_until_it_is_read_while_the_next_steps_play() {
    // 12 words: 0.4 s each and 1.5 s, 6.3 s. The 4 s wait plays under
    // it, so "Two" comes at 6.3 s, not after 10.3 s; then it is read
    // (2.5 s at least) before the demo ends.
    let source = "demo.say(\"One two three four five six seven eight nine ten eleven twelve.\")\n\
                  demo.wait(4)\n\
                  demo.say(\"Two\")\n";
    let at = |frames: usize| frames as f64 / 60.0;
    let (two, end) = paced(source, "Two", 1.0);
    assert!((at(two) - 6.3).abs() < 0.1, "{}", at(two));
    assert!((at(end) - 8.8).abs() < 0.1, "{}", at(end));
    // --speed 2 is twice as fast.
    let (two, _) = paced(source, "Two", 2.0);
    assert!((at(two) - 3.15).abs() < 0.1, "{}", at(two));
    // A script hurrying through steps (demo.speed) does not hurry the
    // captions: the wait goes by in 1 s, the caption still takes 6.3.
    let (two, _) = paced(&format!("demo.speed(4)\n{source}"), "Two", 1.0);
    assert!((at(two) - 6.3).abs() < 0.1, "{}", at(two));
    // A short caption is up 2.5 s at least.
    let (two, _) = paced("demo.say(\"Hi.\")\ndemo.say(\"Two\")\n", "Two", 1.0);
    assert!((at(two) - 2.5).abs() < 0.1, "{}", at(two));
}

#[test]
fn a_caption_fades_in_once_and_then_holds_steady() {
    use ember_core::MainLoop;
    use ember_input::InputSink;
    let opened = ember_editor::project::open_project_on(
        &game(),
        None,
        std::sync::Arc::new(ember_scene::builtin_classes()),
    )
    .unwrap();
    let source = "demo.say(\"Hello there.\")\ndemo.wait(1)\ndemo.say(\"And again.\")\n";
    let opts = Options {
        fast: false,
        shell: ShellPolicy::Skip,
        echo: false,
        ..Options::default()
    };
    let script = DemoScript::new("t.luau", source).unwrap();
    let mut d = demo::headless(
        build_app_tree(opened.app),
        Player::new(script, "t.luau", opts),
    );
    assert!(d.init());
    let mut seen: Vec<(String, f32)> = Vec::new();
    for _ in 0..600 {
        d.set_input(ember_input::Input::default());
        d.process(1.0 / 60.0);
        d.draw();
        d.inner.rendering_mut().inner.clear_calls();
        if d.player.status().over() {
            break;
        }
        if let Some(c) = d.player.overlay().caption {
            seen.push((c.text, c.alpha));
        }
    }
    // It never dims again once shown (it used to drop a step every other
    // frame: a flicker), and the next caption takes its place with no
    // blank frame between.
    for pair in seen.windows(2) {
        let ((a, x), (b, y)) = (&pair[0], &pair[1]);
        assert!(a != b || y >= x, "{a}: {x} then {y}");
    }
    let swap = seen.iter().position(|(t, _)| t == "And again.").unwrap();
    assert_eq!(seen[swap - 1], ("Hello there.".to_string(), 1.0));
    assert_eq!(seen[swap].1, 1.0);
}

#[test]
fn a_demo_window_grows_to_the_screen_unless_told_its_size() {
    use ember_core::{MainLoop, PlatformRequest};
    use ember_editor::demo::{DemoArgs, WindowSize};
    let args = |extra: &[&str]| {
        let mut v = vec!["t.luau".to_string()];
        v.extend(extra.iter().map(|s| s.to_string()));
        DemoArgs::parse(&v)
    };
    assert_eq!(args(&[]).unwrap().window, WindowSize::Max);
    assert_eq!(
        args(&["--window", "editor"]).unwrap().window,
        WindowSize::Editor
    );
    assert_eq!(
        args(&["--window", "1280x800"]).unwrap().window,
        WindowSize::Points(1280, 800)
    );
    let err = args(&["--window", "big"]).unwrap_err();
    assert!(err.contains("max, editor, or a size"), "{err}");

    // A maximised demo asks the window once, at its first frame.
    let script = DemoScript::new("t.luau", "demo.wait(0.1)").unwrap();
    let opts = Options {
        fast: true,
        shell: ShellPolicy::Skip,
        ..Options::default()
    };
    let opened = ember_editor::project::open_project_on(
        &game(),
        None,
        std::sync::Arc::new(ember_scene::builtin_classes()),
    )
    .unwrap();
    let mut d = demo::headless(
        build_app_tree(opened.app),
        Player::new(script, "t.luau", opts),
    )
    .maximized();
    let count = |r: Vec<PlatformRequest>| {
        r.iter()
            .filter(|r| matches!(r, PlatformRequest::Maximize))
            .count()
    };
    assert_eq!(count(d.take_requests()), 1);
    assert_eq!(count(d.take_requests()), 0);
}
