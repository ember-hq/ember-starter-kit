//! The profiler (v0.4 D3, ADR-099), headless: a frame's time split into
//! scripts, physics, process, UI and draw, the draw requests and nodes,
//! and the slowest script named, from Rust and from Luau's `perf`.

use ember::ProjectRun;
use ember::assets::project::MemorySource;
use ember::assets::storage::Storage;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};

const PROJECT: &str =
    r#"(format: 1, name: "Profiled", slug: "profiler-test", main_scene: "main.escene")"#;
const SCENE: &str = r#"(format: 1, uid: "uid://profiler_main", nodes: [
    (name: "Main", class: "Node2D", script: "scripts/fast.luau"),
    (name: "Crowd", class: "Node2D", parent: ".", script: "scripts/slow.luau"),
    (name: "Box", class: "Shape2D", parent: "."),
    (name: "Ui", class: "UiRoot", parent: "."),
    (name: "Hi", class: "Label", parent: "Ui", properties: { "text": String("hello") }),
])"#;
const FAST: &str = "export = { n = 0 }\nfunction process(self, dt) self.n += 1 end\n";
/// Busy for a while each frame: the one to name.
const SLOW: &str = "function process(self, dt)\n  local x = 0\n  for i = 1, 200000 do x += i % 7 end\n  self.x = x\nend\n";

type Game = ember::scene::SceneLoop<MockRenderer, MockAudio>;

fn game() -> Game {
    let source = MemorySource::new()
        .with("game.eproject", PROJECT)
        .with("main.escene", SCENE)
        .with("scripts/fast.luau", FAST)
        .with("scripts/slow.luau", SLOW);
    let (p, assets) = ProjectRun::embedded(source)
        .load()
        .expect("the project loads");
    let saves = std::env::temp_dir().join(format!("ember-profiler-{}", std::process::id()));
    let p = p.with_storage(Storage::in_dir("profiler-test", &saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game
}

fn frames(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.process(1.0 / 60.0);
        game.draw();
    }
}

#[test]
fn off_by_default_it_records_nothing() {
    let mut g = game();
    frames(&mut g, 3);
    assert!(!g.tree.profiling());
    assert_eq!(g.tree.profile(), &ember::scene::FrameProfile::default());
}

#[test]
fn a_frame_names_its_slowest_script() {
    let mut g = game();
    g.tree.set_profiling(true);
    frames(&mut g, 3);
    let f = g.tree.profile().clone();
    assert_eq!(
        f.slowest().unwrap().path,
        "scripts/slow.luau",
        "{}",
        f.summary()
    );
    assert_eq!(f.scripts.len(), 2);
    assert_eq!(f.scripts[1].path, "scripts/fast.luau");
    assert_eq!(f.scripts[0].calls, 1);
    assert!(f.scripts_ms >= f.scripts[0].ms + f.scripts[1].ms - 1e-9);
    assert!(f.total_ms >= f.scripts_ms, "{f:?}");
    assert!(f.ui_ms > 0.0, "the label is UI: {f:?}");
    assert!(f.draw_calls >= 2, "the box and the label: {f:?}");
    assert_eq!(f.nodes, 5);
    assert!(f.fps > 0.0);
    // Off again: the last frame stays, no new one closes.
    g.tree.set_profiling(false);
    frames(&mut g, 1);
    assert_eq!(g.tree.profile().frame, f.frame);
}

#[test]
fn perf_in_luau_reads_the_same() {
    let mut g = game();
    // Reading turns it on: zeros first.
    assert_eq!(
        g.run_console("perf.frame().nodes").value.as_deref(),
        Some("0")
    );
    frames(&mut g, 2);
    assert_eq!(
        g.run_console("perf.slowest().path").value.as_deref(),
        Some("\"scripts/slow.luau\"")
    );
    assert_eq!(
        g.run_console("#perf.scripts(1)").value.as_deref(),
        Some("1")
    );
    assert_eq!(
        g.run_console("perf.frame().nodes").value.as_deref(),
        Some("5")
    );
    let ok = g.run_console("perf.frame().total >= perf.frame().scripts");
    assert_eq!(ok.value.as_deref(), Some("true"), "{ok:?}");
    let t = g.run_console("local t = perf.clock(); return perf.clock() - t >= 0");
    assert_eq!(t.value.as_deref(), Some("true"), "{t:?}");
    g.run_console("perf.stop()");
    assert!(!g.tree.profiling());
}

/// What profiling costs: 2000 scripted nodes, off then on. Prints the
/// times; run with `cargo test --release -p ember-player --test profiler
/// -- --ignored --nocapture`.
#[test]
#[ignore]
fn overhead() {
    let mut nodes = String::from(r#"(name: "Main", class: "Node2D"),"#);
    for i in 0..2000 {
        nodes.push_str(&format!(
            r#"(name: "N{i}", class: "Sprite", parent: ".", script: "scripts/fast.luau"),"#
        ));
    }
    let scene = format!(r#"(format: 1, uid: "uid://profiler_many", nodes: [{nodes}])"#);
    let source = MemorySource::new()
        .with("game.eproject", PROJECT)
        .with("main.escene", scene)
        .with("scripts/fast.luau", FAST);
    let (p, assets) = ProjectRun::embedded(source).load().unwrap();
    let saves = std::env::temp_dir().join(format!("ember-profiler-o-{}", std::process::id()));
    let p = p.with_storage(Storage::in_dir("profiler-test", &saves));
    let mut g = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(g.init());
    frames(&mut g, 30);
    let time = |g: &mut Game| {
        let start = std::time::Instant::now();
        frames(g, 300);
        start.elapsed().as_secs_f64() * 1000.0 / 300.0
    };
    let off = time(&mut g);
    g.tree.set_profiling(true);
    let on = time(&mut g);
    g.tree.set_profiling(false);
    let off2 = time(&mut g);
    println!("ms per frame: off {off:.3}, on {on:.3}, off again {off2:.3}");
    println!("{}", g.tree.profile().summary());
}
