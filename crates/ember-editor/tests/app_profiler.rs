//! D3 (ADR-099) in the editor window, headless: the Profiler tab times
//! the playing game and names its slowest script; closing it stops the
//! timing it started.

use ember_assets::AssetServer;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorCommand, ProfilerPanel, build_app_tree, panel};
use ember_input::{Input, InputSink, Key};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::Control;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str =
    r#"(format: 1, name: "Profiled", slug: "profiled", main_scene: "main.escene")"#;
const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/fast.luau"),
    (name: "Crowd", class: "Node2D", parent: ".", script: "scripts/slow.luau"),
])"#;
const FAST: &str = "function process(self, dt) self.n = (self.n or 0) + 1 end\n";
const SLOW: &str = "function process(self, dt)\n  local x = 0\n  for i = 1, 100000 do x += i % 7 end\n  self.x = x\nend\n";

fn editor() -> Editor {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-profiler-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    std::fs::write(dir.join("scripts/fast.luau"), FAST).unwrap();
    std::fs::write(dir.join("scripts/slow.luau"), SLOW).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let app = EditorApp::new(doc).with_project(dir, "Profiled".into());
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    frames(&mut e, 3);
    e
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

fn key(e: &mut Editor, k: Key) {
    step(
        e,
        Input {
            keys_pressed: vec![k],
            keys_down: vec![k],
            ..Input::default()
        },
    );
    frames(e, 3);
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn label(e: &Editor, id: ember_scene::NodeId) -> String {
    e.tree
        .get_as::<ember_ui::Label>(id)
        .map(|l| l.text.clone())
        .unwrap_or_default()
}

#[test]
fn the_profiler_tab_names_the_playing_games_slowest_script() {
    let mut e = editor();
    app_mut(&mut e).request(EditorCommand::ToggleProfiler);
    frames(&mut e, 2);
    assert!(app(&e).profiler_shown());
    let p = panel::<ProfilerPanel>(&e.tree).unwrap().clone();
    assert!(e.tree.get(p.panel).unwrap().visible());
    // Quiet before a Play: a line says how to fill it, no empty boxes.
    assert!(label(&e, p.empty_title).contains("Play the game"));
    assert!(e.tree.get(p.empty).unwrap().visible());
    assert!(!e.tree.get(p.page).unwrap().visible());
    assert!(!e.tree.get(p.pause).unwrap().visible(), "nothing to pause");

    key(&mut e, Key::F5);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    frames(&mut e, 20);
    let play = app(&e).play_session().unwrap();
    assert!(play.tree().profiling());
    let f = play.profile().clone();
    assert_eq!(
        f.slowest().unwrap().path,
        "scripts/slow.luau",
        "{}",
        f.summary()
    );
    assert!(f.draw_ms >= 0.0 && f.nodes == 2, "{f:?}");
    assert!(e.tree.get(p.page).unwrap().visible());
    assert!(!e.tree.get(p.empty).unwrap().visible());
    assert!(e.tree.get(p.pause).unwrap().visible());
    assert_eq!(label(&e, p.summary), "Live");
    // The stat chips: frame time, fps, draws, nodes, peak.
    assert!(
        label(&e, p.chips[0]).ends_with(" ms"),
        "{}",
        label(&e, p.chips[0])
    );
    assert!(label(&e, p.chips[1]).parse::<f64>().is_ok());
    assert_eq!(label(&e, p.chips[3]), "2", "the nodes");
    assert!(
        label(&e, p.scripts[0]).starts_with("scripts/slow.luau"),
        "{}",
        label(&e, p.scripts[0])
    );
    assert!(label(&e, p.values[0]).parse::<f64>().is_ok());
    assert!(label(&e, p.script_ms[0]).parse::<f64>().is_ok());
    assert!(label(&e, p.script_calls[0]).parse::<u64>().unwrap() >= 1);

    // Hiding the tab stops the timing it started.
    app_mut(&mut e).request(EditorCommand::ToggleProfiler);
    frames(&mut e, 2);
    assert!(!app(&e).profiler_shown());
    assert!(!app(&e).play_session().unwrap().tree().profiling());
    // The tab is heard while playing, and the other tabs take its place.
    app_mut(&mut e).request(EditorCommand::ToggleProfiler);
    frames(&mut e, 2);
    assert!(app(&e).profiler_shown());
    app_mut(&mut e).request(EditorCommand::ToggleConsole);
    frames(&mut e, 2);
    assert!(app(&e).console_shown() && !app(&e).profiler_shown());
}

fn graph(e: &Editor) -> ember_editor::app::profiler_view::FrameGraph {
    let id = panel::<ProfilerPanel>(&e.tree).unwrap().graph;
    let g = e
        .tree
        .get_as::<ember_editor::app::profiler_view::FrameGraph>(id)
        .unwrap();
    let mut copy = ember_editor::app::profiler_view::FrameGraph::new();
    copy.bars = g.bars.clone();
    copy.lit = g.lit;
    copy.base_mut().rect = g.rect();
    copy
}

/// The window point over bar `i` of the graph.
fn over_bar(e: &Editor, i: usize) -> glam::Vec2 {
    let g = graph(e);
    let at = g.bar_centre(i).unwrap();
    assert_eq!(g.bar_at(at), Some(i), "the middle of a bar reads it");
    at
}

fn playing_with_profiler() -> Editor {
    let mut e = editor();
    app_mut(&mut e).request(EditorCommand::ToggleProfiler);
    frames(&mut e, 2);
    key(&mut e, Key::F5);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    e
}

#[test]
fn the_graph_keeps_the_last_frames_while_the_tab_is_open() {
    let mut e = playing_with_profiler();
    frames(&mut e, 30);
    let h = app(&e).profiler_history();
    assert!(h.len() >= 25, "{}", h.len());
    let numbers: Vec<u64> = h.frames().map(|f| f.frame).collect();
    assert!(
        numbers.windows(2).all(|w| w[0] < w[1]),
        "each frame once, in order"
    );
    assert!(h.frames().all(|f| f.slowest().is_some()));
    assert_eq!(graph(&e).bars.len(), h.len(), "a bar per frame");
    // Closed, nothing is kept: the profiler is off again.
    let kept = h.len();
    app_mut(&mut e).request(EditorCommand::ToggleProfiler);
    frames(&mut e, 10);
    assert_eq!(app(&e).profiler_history().len(), kept);
    assert!(!app(&e).play_session().unwrap().tree().profiling());
}

#[test]
fn the_history_holds_a_few_seconds_at_most() {
    use ember_editor::app::profiler_view::{FrameHistory, HISTORY_FRAMES};
    let mut h = FrameHistory::default();
    for frame in 1..=(HISTORY_FRAMES as u64 + 50) {
        let f = ember_scene::FrameProfile {
            frame,
            total_ms: frame as f64 / 10.0,
            ..Default::default()
        };
        h.push(&f);
        h.push(&f);
    }
    assert_eq!(h.len(), HISTORY_FRAMES);
    assert_eq!(h.frames().next().unwrap().frame, 51);
    assert_eq!(h.shown().unwrap().frame, HISTORY_FRAMES as u64 + 50);
    h.paused = true;
    h.push(&ember_scene::FrameProfile {
        frame: 10_000,
        ..Default::default()
    });
    assert!(h.find(10_000).is_none(), "paused: nothing comes in");
    h.begin(7);
    assert!(h.is_empty() && !h.paused, "a new Play starts over");
}

#[test]
fn pause_holds_the_graph_still_and_resume_goes_on() {
    let mut e = playing_with_profiler();
    frames(&mut e, 10);
    let p = panel::<ProfilerPanel>(&e.tree).unwrap().clone();
    app_mut(&mut e).request(EditorCommand::PauseProfiler);
    frames(&mut e, 2);
    let held = app(&e).profiler_history().len();
    frames(&mut e, 10);
    assert_eq!(app(&e).profiler_history().len(), held);
    assert!(app(&e).profiler_history().paused);
    let pause = e.tree.get_as::<ember_ui::prelude::Button>(p.pause).unwrap();
    assert_eq!(pause.text, "Resume");
    assert!(
        label(&e, p.summary).starts_with("Paused"),
        "{}",
        label(&e, p.summary)
    );
    app_mut(&mut e).request(EditorCommand::PauseProfiler);
    frames(&mut e, 10);
    assert!(app(&e).profiler_history().len() > held);
}

#[test]
fn hovering_a_bar_shows_its_frame_and_a_click_picks_it() {
    let mut e = playing_with_profiler();
    frames(&mut e, 20);
    app_mut(&mut e).pause_profiler(true);
    frames(&mut e, 2);
    let p = panel::<ProfilerPanel>(&e.tree).unwrap().clone();
    let h = app(&e).profiler_history().clone();
    let target = h.get(3).unwrap().clone();
    let at = over_bar(&e, 3);
    step(
        &mut e,
        Input {
            mouse_pos: at,
            ..Input::default()
        },
    );
    let head = label(&e, p.summary);
    assert!(head.contains(&format!("Frame {}", target.frame)), "{head}");
    assert_eq!(graph(&e).lit, Some(3));
    assert_eq!(label(&e, p.values[0]), format!("{:.2}", target.scripts_ms));
    // A click picks it: it stays when the pointer goes.
    step(
        &mut e,
        Input {
            mouse_pos: at,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    frames(&mut e, 3);
    assert_eq!(app(&e).profiler_history().picked, Some(target.frame));
    assert!(app(&e).profiler_history().paused);
    assert!(label(&e, p.summary).contains(&format!("Frame {}", target.frame)));
    // Resume lets go of it.
    app_mut(&mut e).request(EditorCommand::PauseProfiler);
    frames(&mut e, 3);
    assert_eq!(app(&e).profiler_history().picked, None);
}
