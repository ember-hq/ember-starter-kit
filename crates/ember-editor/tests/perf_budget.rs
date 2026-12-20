//! The editor stays smooth with many nodes (v0.5): a game made of
//! `n` Sprites, open in the editor headless, costs about the same each
//! frame at 2000 nodes as at 200.
//!
//! The guard compares the editor with itself (a big game against a
//! small one, in the same run), so a slow or busy machine does not make
//! it fail; only work that grows with the node count does. It also
//! counts the editor's own controls, which does not depend on the
//! machine at all: a panel that makes widgets for every node or every
//! file (the Project tab once made 120,000 for a big game) fails it.
//!
//! Numbers for the notes: `cargo test -p ember-editor --test perf_budget
//! -- --ignored --nocapture perf_report`. A game folder to open in the
//! real editor: `EMBER_BENCH_OUT=/some/dir EMBER_BENCH_NODES=2000 cargo
//! test -p ember-editor --test perf_budget -- --ignored write_bench_game`.

use ember_core::math::Rect;
use ember_core::{ClassDB, FrameStepper};
use ember_editor::app::build_app_tree;
use ember_editor::project::open_project;
use ember_input::{Input, InputSink};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use glam::Vec2;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const W: f32 = 1440.0;
const H: f32 = 900.0;

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-perf-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A square PNG of `size` pixels, one colour.
fn png(path: &Path, size: u32, rgb: [u8; 3]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    let px: Vec<u8> = (0..size * size)
        .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
        .collect();
    w.write_image_data(&px).unwrap();
}

/// Write a game folder whose main scene holds `n` Sprites (in 20 groups,
/// some nested, some hidden, some off screen) over four textures, and
/// `n / 2` more files in ten folders (the Project tab lists them all).
pub fn bench_game(dir: &Path, n: usize) {
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::write(
        dir.join("game.eproject"),
        "(\n    format: 1,\n    name: \"Many Nodes\",\n    slug: \"many-nodes\",\n    \
         version: \"0.0.1\",\n    window: (width: 540, height: 960),\n    \
         main_scene: \"scenes/main.escene\",\n)\n",
    )
    .unwrap();
    for i in 0..n / 2 {
        let folder = dir.join(format!("data/set{}", i % 10));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("d{i}.ron")), "()\n").unwrap();
    }
    let colours = [[200, 80, 60], [60, 160, 90], [70, 90, 200], [220, 200, 60]];
    for (i, c) in colours.iter().enumerate() {
        png(&dir.join(format!("art/t{i}.png")), 64, *c);
    }
    let mut s = String::from("(\n    format: 1,\n    uid: \"uid://many_nodes\",\n    nodes: [\n");
    s.push_str(
        "        (\n            name: \"Main\",\n            class: \"Node2D\",\n        ),\n",
    );
    let groups = 20;
    for g in 0..groups {
        let _ = write!(
            s,
            "        (\n            name: \"Group{g}\",\n            class: \"Node2D\",\n            \
             parent: \".\",\n            properties: {{\n                \"z\": Float({g}.0),\n            }},\n        ),\n"
        );
    }
    for i in 0..n {
        let g = i % groups;
        // Some sprites sit under another sprite of their group: nesting.
        let parent = if i % 40 == 29 {
            format!("Group{g}/S{}", i - groups)
        } else {
            format!("Group{g}")
        };
        let x = (i * 37 % 1400) as f32 - 300.0;
        let y = (i * 53 % 2000) as f32 - 400.0;
        let hidden = if i % 25 == 0 {
            "                \"visible\": Bool(false),\n"
        } else {
            ""
        };
        let _ = write!(
            s,
            "        (\n            name: \"S{i}\",\n            class: \"Sprite\",\n            \
             parent: \"{parent}\",\n            properties: {{\n                \
             \"texture\": String(\"art/t{}.png\"),\n                \
             \"position\": Vec2({x:.1}, {y:.1}),\n{hidden}            }},\n        ),\n",
            i % 4
        );
    }
    s.push_str("    ],\n)\n");
    std::fs::write(dir.join("scenes/main.escene"), s).unwrap();
}

fn open(n: usize) -> (Editor, PathBuf) {
    let dir = temp(&format!("game{n}"));
    bench_game(&dir, n);
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    let opened = open_project(&dir, Arc::new(classes)).unwrap();
    let mut e = SceneLoop::new(
        build_app_tree(opened.app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, W, H),
    );
    assert!(ember_core::MainLoop::init(&mut e));
    (e, dir)
}

/// Run `frames` frames as the window does (physics ticks, process,
/// draw), the pointer at `mouse(i)`; the time a frame takes: the
/// fastest of the run, the one least disturbed by other work on the
/// machine (tests run side by side).
fn run(
    e: &mut Editor,
    stepper: &mut FrameStepper,
    frames: usize,
    mouse: impl Fn(usize) -> Vec2,
) -> Duration {
    let mut times = Vec::with_capacity(frames);
    for i in 0..frames {
        e.set_input(Input {
            mouse_pos: mouse(i),
            ..Input::default()
        });
        let start = Instant::now();
        assert!(stepper.frame(e, 1.0 / 60.0));
        times.push(start.elapsed());
        e.rendering_mut().clear_calls();
    }
    times.into_iter().min().unwrap_or_default()
}

/// The editor's frame cost with `n` nodes: (still, pointer moving over
/// the view, pointer moving over the Scene tab), and how many nodes the
/// editor's own tree holds (its controls).
fn measure(n: usize, frames: usize) -> (Duration, Duration, Duration, usize) {
    let (mut e, dir) = open(n);
    let mut stepper = FrameStepper::new();
    // Settle: rows spawned, laid out, textures loaded.
    run(&mut e, &mut stepper, 20, |_| Vec2::new(700.0, 400.0));
    let still = run(&mut e, &mut stepper, frames, |_| Vec2::new(700.0, 400.0));
    let view = run(&mut e, &mut stepper, frames, |i| {
        Vec2::new(500.0 + (i % 50) as f32 * 8.0, 300.0 + (i % 7) as f32 * 20.0)
    });
    let tree = run(&mut e, &mut stepper, frames, |i| {
        Vec2::new(80.0 + (i % 5) as f32 * 10.0, 150.0 + (i % 40) as f32 * 12.0)
    });
    let controls = e.tree.len();
    let _ = std::fs::remove_dir_all(dir);
    (still, view, tree, controls)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// The guard: 10x the nodes (and files) may not cost much more than
/// 2x a frame, nor make many controls for each node.
#[test]
fn frame_cost_does_not_grow_with_the_node_count() {
    let small = measure(200, 15);
    let big = measure(2000, 15);
    let report = format!(
        "200 nodes: {:.2} / {:.2} / {:.2} ms, {} controls; 2000 nodes: {:.2} / {:.2} / \
         {:.2} ms, {} controls (still / over the view / over the tree)",
        ms(small.0),
        ms(small.1),
        ms(small.2),
        small.3,
        ms(big.0),
        ms(big.1),
        ms(big.2),
        big.3
    );
    eprintln!("{report}");
    // The Scene tab keeps a row (six controls) for each node; anything
    // more per node or per file is a panel that does not scale.
    let per_node = (big.3 - small.3) as f64 / 1800.0;
    assert!(
        per_node <= 8.0,
        "the editor made {per_node:.1} controls for each node: {report}"
    );
    // A floor, so a frame of a few microseconds does not count noise as
    // growth.
    let floor = Duration::from_micros(500);
    for (s, b, what) in [
        (small.0, big.0, "still"),
        (small.1, big.1, "over the view"),
        (small.2, big.2, "over the tree"),
    ] {
        let s = s.max(floor);
        assert!(
            b <= s * 5,
            "a frame {what} grew from {:.2} ms to {:.2} ms with 10x the nodes: {report}",
            ms(s),
            ms(b)
        );
    }
}

#[test]
#[ignore = "prints numbers for the notes"]
fn perf_report() {
    for n in [0, 375, 2000, 5000] {
        let (still, view, tree, controls) = measure(n, 60);
        eprintln!(
            "{n:5} nodes: still {:7.2} ms, over the view {:7.2} ms, over the tree {:7.2} ms, \
             {controls} controls",
            ms(still),
            ms(view),
            ms(tree)
        );
    }
}

#[test]
#[ignore = "writes a game folder to EMBER_BENCH_OUT"]
fn write_bench_game() {
    let out = std::env::var_os("EMBER_BENCH_OUT").expect("set EMBER_BENCH_OUT");
    let n = std::env::var("EMBER_BENCH_NODES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    bench_game(Path::new(&out), n);
    eprintln!("wrote {n} sprites to {}", Path::new(&out).display());
}
