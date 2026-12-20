//! D5 (ADR-100): `ember-editor render` and `play`, pictures made with no
//! window to see.
//!
//! The parsers are tested here as plain tests. The runs open a hidden
//! window, so they need a display: they are `#[ignore]`d, and run with
//!
//! ```text
//! cargo test -p ember-editor --test pictures -- --ignored
//! ```
//!
//! (on Linux with no display, under `xvfb-run`).

use ember_editor::cli::Command;
use ember_editor::pictures::{Control, Hands, InputEvent, InputScript, Shoot, TouchStep};
use ember_input::{ActionMap, GamepadAxis, GamepadButton, Key, MouseButton};
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::{AtomicU32, Ordering};

fn args(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

fn shoot(render: bool, s: &str) -> Result<Shoot, String> {
    Shoot::parse(render, &args(s))
}

#[test]
fn render_and_play_are_commands() {
    let Some(Ok(Command::Pictures(r))) = Command::parse(&args("render games/mila -o a.png")) else {
        panic!("render is a command");
    };
    assert!(r.render);
    assert_eq!(r.project, "games/mila");
    assert_eq!(r.out.as_deref(), Some("a.png"));
    assert!(matches!(
        Command::parse(&args("play games/mila --frames 3")),
        Some(Ok(Command::Pictures(Shoot { render: false, .. })))
    ));
    assert!(matches!(
        Command::parse(&args("play --help")),
        Some(Ok(Command::Help(_)))
    ));
    assert!(matches!(
        Command::parse(&args("render")),
        Some(Err(e)) if e.contains("render takes a game folder")
    ));
    // `./play` still opens a folder of that name.
    assert_eq!(Command::parse(&args("./play")), None);
}

#[test]
fn play_reads_its_options() {
    let s = shoot(
        false,
        "games/mila scenes/hall.escene --frames 120 --snap 30,60,30 --input hands.txt \
         -o shots --size 640x360 --seed 7",
    )
    .unwrap();
    assert_eq!(
        s,
        Shoot {
            render: false,
            project: "games/mila".into(),
            scene: Some("scenes/hall.escene".into()),
            frames: Some(120),
            snaps: vec![30, 60],
            input: Some("hands.txt".into()),
            out: Some("shots".into()),
            size: Some((640, 360)),
            seed: 7,
        }
    );
    // `--flag=value`, and `--scene` instead of the second word.
    let s = shoot(false, "g --scene=scenes/a.escene --snap=5 --frames=9").unwrap();
    assert_eq!(s.scene.as_deref(), Some("scenes/a.escene"));
    assert_eq!((s.frames, s.snaps), (Some(9), vec![5]));
    assert_eq!(s.seed, 1, "the seed is 1 unless given");
}

#[test]
fn bad_options_say_what_is_wrong() {
    let err = |render, s| shoot(render, s).unwrap_err();
    assert!(err(false, "g --frames 0").contains("from 1"));
    assert!(err(false, "g --frames ten").contains("whole numbers"));
    assert!(err(false, "g --snap 0").contains("from 1"));
    assert!(err(false, "g --frames 10 --snap 5,20").contains("after the last frame"));
    assert!(err(false, "g --size 640").contains("like 640x360"));
    assert!(err(false, "g --size 0x10").contains("each side 1 to"));
    assert!(err(false, "g --size 9000x10").contains("each side 1 to"));
    assert!(err(false, "g --frames").contains("--frames needs a value"));
    assert!(err(false, "g --wat 3").contains("unknown option --wat"));
    assert!(err(false, "g a.escene --scene b.escene").contains("two scenes"));
    assert!(err(false, "g a.escene b.escene").contains("not b.escene"));
    // render takes one picture: no snaps, no hands.
    assert!(err(true, "g --snap 3").contains("unknown option --snap"));
    assert!(err(true, "g --input f").contains("unknown option --input"));
}

#[test]
fn frames_default_to_what_was_asked() {
    let none = InputScript::default();
    let hands = InputScript::parse("90 tap jump").unwrap();
    assert_eq!(shoot(true, "g").unwrap().frame_count(&none), 1);
    assert_eq!(shoot(true, "g --frames 30").unwrap().frame_count(&none), 30);
    assert_eq!(shoot(false, "g").unwrap().frame_count(&none), 60);
    assert_eq!(
        shoot(false, "g --snap 10,200").unwrap().frame_count(&none),
        200
    );
    assert_eq!(shoot(false, "g --snap 10").unwrap().frame_count(&hands), 90);
    assert_eq!(shoot(false, "g --frames 5").unwrap().frame_count(&hands), 5);
}

#[test]
fn an_input_file_reads_line_by_line() {
    let script = InputScript::parse(
        "# the first room\n\
         \n\
         10 press jump\n\
         20 release jump   # let go\n\
         30 tap key:Space\n\
         40 hold right 25\n\
         50 mouse 160 90.5\n\
         60 click 200 120\n\
         70 type Mila the dog\n\
         80 snap\n",
    )
    .unwrap();
    let got: Vec<(usize, u32, InputEvent)> = script
        .lines
        .iter()
        .map(|l| (l.line, l.frame, l.what.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (3, 10, InputEvent::Press("jump".into())),
            (4, 20, InputEvent::Release("jump".into())),
            (5, 30, InputEvent::Tap("key:Space".into())),
            (6, 40, InputEvent::Hold("right".into(), 25)),
            (7, 50, InputEvent::Mouse(Vec2::new(160.0, 90.5))),
            (8, 60, InputEvent::Click(Vec2::new(200.0, 120.0))),
            (9, 70, InputEvent::Type("Mila the dog".into())),
            (10, 80, InputEvent::Snap),
        ]
    );
    assert_eq!(script.snaps(), vec![80]);
    assert_eq!(script.last_frame(), Some(80));
}

#[test]
fn a_wrong_input_line_is_named() {
    let err = |text: &str| InputScript::parse(text).unwrap_err();
    assert!(err("press jump").starts_with("line 1: `press`: a line starts with its frame"));
    assert!(err("0 press jump").contains("from 1"));
    assert!(err("\n5").starts_with("line 2: what happens"));
    assert!(err("5 pres jump").contains("did you mean `press`?"));
    assert!(err("5 press").contains("`press` takes one name"));
    assert!(err("5 hold right").contains("a name and a number of frames"));
    assert!(err("5 hold right 0").contains("1 frame or more"));
    assert!(err("5 mouse 10").contains("x and y"));
    assert!(err("5 click 10 y").contains("x and y"));
    assert!(err("5 type").contains("the text to type"));
    assert!(err("5 snap now").contains("`snap` takes nothing"));
}

fn map() -> ActionMap {
    ActionMap::from_ron(
        r#"(actions: [
            (name: "jump", keys: [Space, W], gamepad: [South]),
            (name: "fire", gamepad: [RightTrigger]),
            (name: "aim", mouse: [Right]),
            (name: "walk", axes: [LeftStickRight]),
            (name: "dash", swipe: [Left]),
        ])"#,
    )
    .unwrap()
}

#[test]
fn a_name_is_an_action_then_a_key() {
    let map = map();
    let named = |n: &str| Control::named(n, Some(&map));
    // An action holds its first binding: a key, a button, the mouse, a stick.
    assert_eq!(named("jump"), Ok(Control::Key(Key::Space)));
    assert_eq!(named("fire"), Ok(Control::Pad(GamepadButton::RightTrigger)));
    assert_eq!(named("aim"), Ok(Control::Mouse(MouseButton::Right)));
    assert_eq!(
        named("walk"),
        Ok(Control::Axis(GamepadAxis::LeftStickRight))
    );
    assert!(named("dash").unwrap_err().contains("swipes only"));
    // Else a key, as the action map writes it, or with a small letter.
    assert_eq!(named("Left"), Ok(Control::Key(Key::Left)));
    assert_eq!(named("enter"), Ok(Control::Key(Key::Enter)));
    // A prefix names a control directly.
    assert_eq!(named("key:W"), Ok(Control::Key(Key::W)));
    assert_eq!(named("pad:North"), Ok(Control::Pad(GamepadButton::North)));
    assert_eq!(named("mouse:Left"), Ok(Control::Mouse(MouseButton::Left)));
    assert_eq!(
        named("axis:LeftTrigger"),
        Ok(Control::Axis(GamepadAxis::LeftTrigger))
    );
    assert!(
        named("pad:Jump")
            .unwrap_err()
            .contains("no pad is called `Jump`")
    );
    assert!(
        named("foot:Left")
            .unwrap_err()
            .contains("key:, pad:, mouse: or axis:")
    );
    let wrong = named("jmp").unwrap_err();
    assert!(wrong.contains("did you mean `jump`?"), "{wrong}");
    assert!(
        wrong.contains("its actions: jump, fire, aim, walk, dash"),
        "{wrong}"
    );
    assert!(
        Control::named("jump", None)
            .unwrap_err()
            .contains("this game has no actions")
    );
}

#[test]
fn hands_press_hold_and_let_go_frame_by_frame() {
    let script = InputScript::parse(
        "2 press jump\n4 release jump\n3 tap pad:South\n5 hold walk 2\n6 click 10 20\n6 type hé",
    )
    .unwrap();
    let mut hands = Hands::new(&script, Some(&map())).unwrap();
    let frames: Vec<_> = (1..=8).map(|f| hands.input(f)).collect();
    let [f1, f2, f3, f4, f5, f6, f7, f8] = &frames[..] else {
        unreachable!()
    };
    assert!(f1.keys_down.is_empty() && f1.keys_pressed.is_empty());
    assert_eq!(
        (&f2.keys_pressed, &f2.keys_down),
        (&vec![Key::Space], &vec![Key::Space])
    );
    assert!(f3.keys_pressed.is_empty() && f3.keys_down == vec![Key::Space]);
    assert_eq!(f3.gamepad_pressed, vec![GamepadButton::South]);
    assert_eq!(f4.gamepad_released, vec![GamepadButton::South]);
    assert_eq!(
        (&f4.keys_released, f4.keys_down.is_empty()),
        (&vec![Key::Space], true)
    );
    assert_eq!(f5.gamepad_left_stick, Vec2::new(1.0, 0.0));
    assert_eq!(f6.gamepad_left_stick, Vec2::new(1.0, 0.0));
    assert_eq!(
        f7.gamepad_left_stick,
        Vec2::ZERO,
        "held for 2 frames: 5 and 6"
    );
    assert!(f6.mouse_left_pressed && f6.mouse_left_down && f6.mouse_pos == Vec2::new(10.0, 20.0));
    assert_eq!(f6.chars_typed, vec!['h', 'é']);
    assert!(f7.mouse_left_released && !f7.mouse_left_down);
    assert_eq!(
        f8.mouse_pos,
        Vec2::new(10.0, 20.0),
        "the mouse stays where it went"
    );
    let wrong = Hands::new(&InputScript::parse("1 tap jmup").unwrap(), Some(&map()));
    assert!(wrong.unwrap_err().starts_with("line 1: `jmup`"));
}

#[test]
fn touch_lines_read_with_or_without_a_finger_id() {
    let script = InputScript::parse(
        "1 touch down 100 50\n\
         2 touch move 2 110 55.5\n\
         3 touch drag 140 50 8\n\
         4 touch drag 3 10 20 2\n\
         5 touch up\n\
         6 touch cancel 2\n\
         7 touch tap 4 30 40\n\
         8 touch hold 30 40 12\n",
    )
    .unwrap();
    let got: Vec<InputEvent> = script.lines.iter().map(|l| l.what.clone()).collect();
    let v = Vec2::new;
    assert_eq!(
        got,
        vec![
            InputEvent::Touch(1, TouchStep::Down(v(100.0, 50.0))),
            InputEvent::Touch(2, TouchStep::Move(v(110.0, 55.5))),
            InputEvent::Touch(1, TouchStep::Drag(v(140.0, 50.0), 8)),
            InputEvent::Touch(3, TouchStep::Drag(v(10.0, 20.0), 2)),
            InputEvent::Touch(1, TouchStep::Up),
            InputEvent::Touch(2, TouchStep::Cancel),
            InputEvent::Touch(4, TouchStep::Tap(v(30.0, 40.0))),
            InputEvent::Touch(1, TouchStep::Hold(v(30.0, 40.0), 12)),
        ]
    );
}

#[test]
fn a_wrong_touch_line_says_what_it_takes() {
    let err = |text: &str| InputScript::parse(text).unwrap_err();
    assert!(err("5 touch").contains("what the finger does"));
    assert!(err("5 touch dwn 1 2").contains("did you mean `down`?"));
    assert!(err("5 touch down 10").contains("`touch down` takes [id] x y"));
    assert!(err("5 touch down 1 2 3 4").contains("[id] x y"));
    assert!(err("5 touch down 0 10 20").contains("whole number from 1"));
    assert!(err("5 touch down 1.5 10 20").contains("whole number from 1"));
    assert!(err("5 touch move x 20").contains("takes numbers"));
    assert!(err("5 touch drag 10 20").contains("[id] x y frames"));
    assert!(err("5 touch drag 10 20 0").contains("1 frame or more"));
    assert!(err("5 touch up 1 2").contains("at most a finger's id"));
    assert!(err("5 pinch").contains("or touch"));
}

#[test]
fn a_finger_touches_before_it_moves_or_lifts() {
    let wrong = |text: &str| Hands::new(&InputScript::parse(text).unwrap(), None).unwrap_err();
    assert!(
        wrong("1 touch up").starts_with("line 1: finger 1 is not down on frame 1"),
        "{}",
        wrong("1 touch up")
    );
    assert!(
        wrong("3 touch down 1 1\n2 touch move 5 5").starts_with("line 2: finger 1 is not down")
    );
    assert!(wrong("1 touch down 1 1\n2 touch down 2 2").contains("already down (since frame 1)"));
    assert!(wrong("1 touch down 1 1\n1 touch up").contains("the frame it touched"));
    assert!(wrong("1 touch tap 1 1\n2 touch move 3 3").starts_with("line 2: finger 1 is not down"));
    // Lines in any order: frame order decides.
    let fine = "4 touch up\n1 touch down 1 1\n2 touch hold 2 5 5 3\n6 touch tap 9 9";
    assert!(Hands::new(&InputScript::parse(fine).unwrap(), None).is_ok());
}

#[test]
fn fingers_touch_slide_and_lift_frame_by_frame() {
    use ember_input::{TouchPhase as P, TouchPoint};
    let script = InputScript::parse(
        "2 touch down 100 50\n\
         4 touch drag 140 50 4\n\
         7 touch up\n\
         9 touch tap 2 30 40\n",
    )
    .unwrap();
    let mut hands = Hands::new(&script, None).unwrap();
    let frames: Vec<Vec<TouchPoint>> = (1..=11).map(|f| hands.input(f).touch_points).collect();
    let one = |x: f32, phase| vec![TouchPoint::new(1, Vec2::new(x, 50.0), phase)];
    assert!(frames[0].is_empty(), "frame 1: no finger yet");
    assert_eq!(frames[1], one(100.0, P::Started));
    assert_eq!(frames[2], one(100.0, P::Stationary));
    // Over 4 frames (4 to 7), 10 a frame; lifted on 7, where it arrives.
    assert_eq!(frames[3], one(110.0, P::Moved));
    assert_eq!(frames[4], one(120.0, P::Moved));
    assert_eq!(frames[5], one(130.0, P::Moved));
    assert_eq!(frames[6], one(140.0, P::Ended), "arrives, then lifts");
    assert!(frames[7].is_empty());
    let two = |phase| vec![TouchPoint::new(2, Vec2::new(30.0, 40.0), phase)];
    assert_eq!(frames[8], two(P::Started));
    assert_eq!(frames[9], two(P::Ended), "a tap lifts on the next frame");
    assert!(frames[10].is_empty());
    assert_eq!(
        hands.input(12).mouse_pos,
        Vec2::ZERO,
        "the mouse does not follow a finger"
    );
}

#[test]
fn two_fingers_pinch() {
    use ember_input::TouchPhase as P;
    let script = InputScript::parse(
        "1 touch down 1 100 50\n\
         1 touch down 2 140 50\n\
         2 touch drag 1 110 50 2\n\
         2 touch drag 2 130 50 2\n\
         4 touch up 1\n\
         4 touch up 2\n",
    )
    .unwrap();
    let mut hands = Hands::new(&script, None).unwrap();
    let at = |f: &[ember_input::TouchPoint]| -> Vec<(u64, f32, P)> {
        f.iter().map(|t| (t.id, t.position.x, t.phase)).collect()
    };
    let f: Vec<_> = (1..=4).map(|n| hands.input(n).touch_points).collect();
    assert_eq!(
        at(&f[0]),
        vec![(1, 100.0, P::Started), (2, 140.0, P::Started)]
    );
    assert_eq!(at(&f[1]), vec![(1, 105.0, P::Moved), (2, 135.0, P::Moved)]);
    assert_eq!(at(&f[2]), vec![(1, 110.0, P::Moved), (2, 130.0, P::Moved)]);
    assert_eq!(at(&f[3]), vec![(1, 110.0, P::Ended), (2, 130.0, P::Ended)]);
}

// —— Runs (a hidden window: need a display) ——————————————————————————

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-pictures-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A small lit game: a pixel-art canvas, a box the arrows move, a floor
/// under a lamp in the dark, and a script that prints.
fn lit_game() -> PathBuf {
    let dir = temp("lit");
    write(
        &dir,
        "game.eproject",
        r#"(
    format: 1,
    name: "Lit",
    slug: "lit",
    window: (width: 160, height: 90, virtual_resolution: Some((80, 45)), sharp_pixels: true),
    main_scene: "scenes/main.escene",
    actions: Some("actions.ron"),
)"#,
    );
    write(
        &dir,
        "actions.ron",
        r#"(actions: [(name: "left", keys: [Left]), (name: "right", keys: [Right]), (name: "jump", keys: [Space])])"#,
    );
    write(
        &dir,
        "scenes/main.escene",
        r#"(
    format: 1,
    uid: "uid://lit_main",
    nodes: [
        (name: "World", class: "Node2D", script: "scripts/main.luau"),
        (name: "Floor", class: "Shape2D", parent: ".", properties: {
            "position": Vec2(40.0, 40.0), "size": Vec2(80.0, 10.0),
            "color": Color(0.2, 0.6, 0.3, 1.0),
        }),
        (name: "Box", class: "Shape2D", parent: ".", script: "scripts/box.luau", properties: {
            "position": Vec2(20.0, 20.0), "size": Vec2(10.0, 10.0),
        }),
        (name: "Dark", class: "Darkness2D", parent: "."),
        (name: "Lamp", class: "Light2D", parent: ".", properties: {
            "position": Vec2(40.0, 22.0), "radius": Float(30.0),
            "color": Color(1.0, 0.8, 0.5, 1.0),
        }),
    ],
)"#,
    );
    write(
        &dir,
        "scripts/main.luau",
        "function ready(self)\n  print(\"ready\", math.random(1, 1000))\nend\n",
    );
    write(
        &dir,
        "scripts/box.luau",
        "function physics_process(self, dt)\n  \
           self.position = self.position + vec2(input.axis(\"left\", \"right\"), 0)\n  \
           if input.pressed(\"jump\") then print(\"jump at\", self.position.x) end\n\
         end\n",
    );
    write(&dir, "hands.txt", "1 hold right 20\n10 tap jump\n25 snap\n");
    dir
}

fn editor(args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_ember-editor"))
        .args(args)
        .output()
        .expect("ember-editor runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A PNG's size and pixels.
fn picture(path: &Path) -> (u32, u32, Vec<[u8; 4]>) {
    let decoder = png::Decoder::new(std::fs::File::open(path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    let pixels = buf[..info.buffer_size()]
        .chunks(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    (info.width, info.height, pixels)
}

fn colours(pixels: &[[u8; 4]]) -> usize {
    let mut seen: Vec<[u8; 4]> = pixels.to_vec();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

#[test]
fn a_missing_game_or_scene_fails_before_any_window() {
    let out = editor(&["render", "/no/such/game"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a game folder"));
    let dir = lit_game();
    let game = dir.to_str().unwrap();
    let out = editor(&["render", game, "scenes/mian.escene"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("did you mean scenes/main.escene?"), "{err}");
    write(&dir, "bad.txt", "5 tap jmup\n");
    let bad = dir.join("bad.txt");
    let out = editor(&["play", game, "--input", bad.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "a bad input file is a bad command"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 1: `jmup`"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn render_and_play_leave_the_game_as_it_was() {
    // No registry yet: the scene's files get uids in memory only.
    let dir = lit_game();
    let _ = std::fs::remove_file(dir.join("uid_registry.ron"));
    let out_dir = temp("out");
    let snapshot = |dir: &Path| {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    all.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        all.sort();
        all
    };
    let before = snapshot(&dir);
    let game = dir.to_str().unwrap();
    let shot = out_dir.join("shot.png");
    let out = editor(&["render", game, "-o", shot.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let out = editor(&[
        "play",
        game,
        "--frames",
        "5",
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(snapshot(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn render_draws_the_scene_as_the_player_does() {
    let dir = lit_game();
    let shot = dir.join("shot.png");
    let out = editor(&[
        "render",
        dir.to_str().unwrap(),
        "-o",
        shot.to_str().unwrap(),
    ]);
    let log = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{log}");
    assert!(
        log.contains(&format!("[1] snap: {}", shot.display())),
        "{log}"
    );
    assert!(log.contains("[0] print: ready"), "{log}");
    assert!(
        log.ends_with("done: 1 frame, 1 picture, 0 errors\n"),
        "{log}"
    );
    let (w, h, pixels) = picture(&shot);
    assert_eq!((w, h), (160, 90), "the game's window size");
    assert!(
        colours(&pixels) > 3,
        "not blank: the floor, the box and the light"
    );
    assert!(
        pixels.iter().all(|p| p[3] == 255),
        "opaque, as the window shows it"
    );
    // The box (white, half lit) is at the top-left, on black; the
    // bottom-left corner, away from the lamp, is dark but not black: the
    // floor's green.
    let at = |x: u32, y: u32| pixels[(y * w + x) as usize];
    let sum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
    assert!(sum(at(40, 40)) > 300, "the box: {:?}", at(40, 40));
    assert_eq!(at(150, 10), [0, 0, 0, 255], "nothing drawn there");
    let corner = at(2, 88);
    assert!(
        corner[1] > corner[0] && corner[1] > 0,
        "the floor, darkened: {corner:?}"
    );

    let big = dir.join("big.png");
    let out = editor(&[
        "render",
        dir.to_str().unwrap(),
        "--size",
        "320x240",
        "-o",
        big.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(picture(&big).0, 320);
    assert_eq!(picture(&big).1, 240);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn play_moves_fingers_and_a_drag_swipes() {
    let dir = temp("touch");
    write(
        &dir,
        "game.eproject",
        r#"(
    format: 1,
    name: "Touch",
    slug: "touch",
    window: (width: 160, height: 90, virtual_resolution: Some((80, 45)), sharp_pixels: true),
    main_scene: "scenes/main.escene",
    actions: Some("actions.ron"),
)"#,
    );
    write(
        &dir,
        "actions.ron",
        r#"(actions: [(name: "flick", swipe: [Right])], swipe_distance: 10.0)"#,
    );
    write(
        &dir,
        "scenes/main.escene",
        r#"(format: 1, uid: "uid://touch_main", nodes: [
        (name: "World", class: "Node2D", script: "scripts/main.luau"),
    ])"#,
    );
    write(
        &dir,
        "scripts/main.luau",
        "function physics_process(self, dt)\n  \
           for _, t in ipairs(input.touches()) do\n    \
             print(\"touch\", t.id, t.phase, t.position.x, t.position.y)\n  \
           end\n  \
           if input.pressed(\"flick\") then print(\"flick\") end\n\
         end\n",
    );
    write(
        &dir,
        "hands.txt",
        "2 touch down 100 50\n4 touch drag 140 50 4\n7 touch up\n9 touch tap 2 30 40\n",
    );
    let out = editor(&[
        "play",
        dir.to_str().unwrap(),
        "--frames",
        "11",
        "--input",
        dir.join("hands.txt").to_str().unwrap(),
        "-o",
        dir.join("out").to_str().unwrap(),
    ]);
    let log = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{log}");
    // Window pixels on an 80×45 canvas twice smaller: halved.
    let want = "[2] print: touch\t1\tstarted\t50\t25\n\
                [3] print: touch\t1\theld\t50\t25\n\
                [4] print: touch\t1\tmoved\t55\t25\n\
                [5] print: touch\t1\tmoved\t60\t25\n\
                [5] print: flick\n\
                [6] print: touch\t1\tmoved\t65\t25\n\
                [7] print: touch\t1\tended\t70\t25\n\
                [9] print: touch\t2\tstarted\t15\t20\n\
                [10] print: touch\t2\tended\t15\t20\n\
                done: 11 frames, 0 pictures, 0 errors\n";
    assert!(log.ends_with(want), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn play_follows_the_hands_and_runs_the_same_twice() {
    let dir = lit_game();
    let game = dir.to_str().unwrap();
    let hands = dir.join("hands.txt");
    let run = |out: &Path| {
        editor(&[
            "play",
            game,
            "--snap",
            "1",
            "--input",
            hands.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
    };
    let (a, b) = (dir.join("a"), dir.join("b"));
    let first = run(&a);
    let log = stdout(&first);
    assert_eq!(first.status.code(), Some(0), "{log}");
    let lines: Vec<&str> = log.lines().collect();
    assert!(
        lines[0].starts_with("play: scenes/main.escene of Lit"),
        "{log}"
    );
    assert!(lines[0].ends_with("160×90, 25 frames, seed 1"), "{log}");
    assert!(lines[1].starts_with("[0] print: ready\t"), "{log}");
    assert!(log.contains(&format!("[1] snap: {}", a.join("main-0001.png").display())));
    // Held right from frame 1: the box went 1 unit a frame.
    assert!(log.contains("[10] print: jump at\t30\n"), "{log}");
    assert!(log.contains(&format!("[25] snap: {}", a.join("main-0025.png").display())));
    assert!(
        log.ends_with("done: 25 frames, 2 pictures, 0 errors\n"),
        "{log}"
    );
    let second = run(&b);
    assert_eq!(
        stdout(&second).replace(b.to_str().unwrap(), a.to_str().unwrap()),
        log
    );
    for name in ["main-0001.png", "main-0025.png"] {
        let (x, y) = (picture(&a.join(name)), picture(&b.join(name)));
        assert!(x == y, "{name} is the same both times");
    }
    assert!(
        picture(&a.join("main-0001.png")).2 != picture(&a.join("main-0025.png")).2,
        "the box moved"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn a_script_error_is_logged_with_its_frame_and_fails() {
    let dir = lit_game();
    write(
        &dir,
        "scripts/box.luau",
        "local n = 0\nfunction process(self, dt)\n  n += 1\n  if n == 3 then error(\"boom\") end\nend\n",
    );
    let out = editor(&["play", dir.to_str().unwrap(), "--frames", "5"]);
    let log = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{log}");
    assert!(log.contains("[3] error: "), "{log}");
    assert!(log.contains("boom"), "{log}");
    assert!(
        log.ends_with("done: 5 frames, 0 pictures, 1 error\n"),
        "{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A white room in the dark with a lamp in the middle: a wall of tiles
/// on its left, a box with `casts_shadow` on its right (v0.4 L3).
fn shadow_game(sharp: bool) -> PathBuf {
    let dir = temp("shadows");
    let canvas = if sharp {
        "virtual_resolution: Some((160, 90)), sharp_pixels: true"
    } else {
        "virtual_resolution: None"
    };
    write(
        &dir,
        "game.eproject",
        &format!(
            r#"(format: 1, name: "Shadows", slug: "shadows", window: (width: 160, height: 90, {canvas}), main_scene: "scenes/main.escene")"#
        ),
    );
    write(
        &dir,
        "tiles/walls.etileset",
        r#"(tile_size: (10.0, 10.0), tiles: [(symbol: '#', name: "wall", color: (0.5, 0.5, 0.5, 1.0))])"#,
    );
    let scene = |script: &str, blur: f32| {
        format!(
            r##"(
    format: 1,
    uid: "uid://shadows_main",
    nodes: [
        (name: "Room", class: "Node2D"{script}),
        (name: "Floor", class: "Shape2D", parent: ".", properties: {{
            "position": Vec2(80.0, 45.0), "size": Vec2(160.0, 90.0),
        }}),
        (name: "Wall", class: "TileMap", parent: ".", properties: {{
            "cell_size": Vec2(10.0, 10.0), "collision_layer": Int(1),
            "position": Vec2(50.0, 30.0), "tile_set": String("tiles/walls.etileset"),
            "rows": Array([String("#"), String("#"), String("#")]),
        }}),
        (name: "Box", class: "Shape2D", parent: ".", properties: {{
            "position": Vec2(105.0, 45.0), "size": Vec2(6.0, 30.0),
            "color": Color(0.5, 0.5, 0.5, 1.0), "casts_shadow": Bool(true),
        }}),
        (name: "Dark", class: "Darkness2D", parent: ".", properties: {{
            "color": Color(0.0, 0.0, 0.0, 1.0),
        }}),
        (name: "Lamp", class: "Light2D", parent: ".", properties: {{
            "position": Vec2(80.0, 45.0), "radius": Float(75.0), "energy": Float(3.0),
            "shadows": Bool(true), "shadow_blur": Float({blur:?}),
        }}),
    ],
)"##
        )
    };
    write(&dir, "scenes/main.escene", &scene("", 0.0));
    write(
        &dir,
        "scenes/off.escene",
        &scene(r#", script: "scripts/off.luau""#, 0.0),
    );
    write(&dir, "scenes/soft.escene", &scene("", 6.0));
    write(
        &dir,
        "scripts/off.luau",
        "function ready(self)\n  tree.set_shadows(false)\nend\n",
    );
    dir
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn walls_and_shapes_cast_shadows_that_can_be_turned_off() {
    for sharp in [false, true] {
        let dir = shadow_game(sharp);
        let shoot = |scene: &str| {
            let shot = dir.join(format!("{scene}.png"));
            let out = editor(&[
                "render",
                dir.to_str().unwrap(),
                &format!("scenes/{scene}.escene"),
                "-o",
                shot.to_str().unwrap(),
            ]);
            assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
            let (w, _, pixels) = picture(&shot);
            move |x: u32, y: u32| {
                let p = pixels[(y * w + x) as usize];
                u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
            }
        };
        let on = shoot("main");
        let msg = format!("sharp pixels: {sharp}");
        assert!(on(80, 15) > 600, "lit above the lamp ({msg})");
        assert!(
            on(40, 45) < 60,
            "dark behind the wall ({msg}): {}",
            on(40, 45)
        );
        assert!(
            on(125, 45) < 60,
            "dark behind the box ({msg}): {}",
            on(125, 45)
        );
        assert!(
            on(52, 45) > 150,
            "the wall's face is lit ({msg}): {}",
            on(52, 45)
        );
        assert!(on(40, 5) > 150, "beside the shadow ({msg}): {}", on(40, 5));
        let off = shoot("off");
        assert!(off(40, 45) > 300, "no shadow when turned off ({msg})");
        assert!(off(125, 45) > 300, "no shadow when turned off ({msg})");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[ignore = "opens a hidden window: run with -- --ignored where there is a display"]
fn a_blurred_light_softens_its_shadows_edges() {
    // v0.4 L3b (ADR-105): the box's shadow, crossed above its upper edge,
    // goes from dark to lit over more pixels with `shadow_blur`; its core
    // stays dark and the light beside it stays lit.
    for sharp in [false, true] {
        let dir = shadow_game(sharp);
        let shoot = |scene: &str| {
            let shot = dir.join(format!("{scene}.png"));
            let out = editor(&[
                "render",
                dir.to_str().unwrap(),
                &format!("scenes/{scene}.escene"),
                "-o",
                shot.to_str().unwrap(),
            ]);
            assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
            let (w, h, pixels) = picture(&shot);
            (w, h, pixels)
        };
        let msg = format!("sharp pixels: {sharp}");
        // Down the column x = 120 (of 160) from the top to the middle:
        // lit, then the shadow's upper edge, then dark. The steepest step
        // between two pixels is the edge: much gentler when blurred.
        let column = |(w, h, pixels): &(u32, u32, Vec<[u8; 4]>)| {
            let x = 120 * w / 160;
            (0..h / 2)
                .map(|y| {
                    let p = pixels[(y * w + x) as usize];
                    u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
                })
                .collect::<Vec<u32>>()
        };
        let steepest = |v: &[u32]| v.windows(2).map(|p| p[0].abs_diff(p[1])).max().unwrap();
        let hard = shoot("main");
        let soft = shoot("soft");
        let (hard_values, soft_values) = (column(&hard), column(&soft));
        let both = format!("{hard_values:?}\n{soft_values:?}");
        assert!(soft_values[0] > 150, "lit above ({msg}): {both}");
        assert!(
            soft_values[0].abs_diff(hard_values[0]) < 30,
            "the same far from the edge ({msg}): {both}"
        );
        assert!(
            steepest(&soft_values) * 2 < steepest(&hard_values),
            "a softer edge ({msg}): {both}"
        );
        assert_eq!(
            soft_values.last(),
            Some(&0),
            "dark behind the box ({msg}): {both}"
        );
        let at = |(w, _, pixels): &(u32, u32, Vec<[u8; 4]>), x: u32, y: u32| {
            let p = pixels[((y * w / 160) * w + x * w / 160) as usize];
            u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
        };
        assert!(at(&soft, 125, 45) < 60, "its core is dark ({msg})");
        assert!(at(&soft, 40, 45) < 60, "the wall's too ({msg})");
        assert!(at(&soft, 80, 15) > 600, "lit above the lamp ({msg})");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
