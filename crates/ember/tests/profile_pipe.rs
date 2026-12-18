//! The editor's Profiler tab, fed by a game in its own window (v0.4
//! D7.6): asked on one pipe, each frame's profile comes back on another.

use ember::ProjectRun;
use ember::assets::project::MemorySource;
use ember::prelude::*;
use ember::profile_pipe::ProfilePipe;
use ember::scene::{FrameProfile, PIPE_OFF, PIPE_ON};
use ember::servers::{MockAudio, MockRenderer};
use std::io::Write;
use std::sync::{Arc, Mutex};

const PROJECT: &str = r#"(format: 1, name: "Piped", slug: "pipe-test", main_scene: "main.escene")"#;
const SCENE: &str = r#"(format: 1, uid: "uid://pipe_main", nodes: [
    (name: "Main", class: "Node2D"),
    (name: "Box", class: "Shape2D", parent: "."),
])"#;

/// What the game writes, kept to be read.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sink {
    fn profiles(&self) -> Vec<FrameProfile> {
        let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
        text.lines()
            .map(|l| FrameProfile::from_pipe_line(l).expect("only profiles"))
            .collect()
    }
}

#[test]
fn the_game_sends_its_frames_only_while_the_editor_asks() {
    let source = MemorySource::new()
        .with("game.eproject", PROJECT)
        .with("main.escene", SCENE);
    let (p, assets) = ProjectRun::embedded(source).load().unwrap();
    let game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    // The editor's side of stdin: a pipe it writes as its tab opens.
    let (read, mut write) = std::io::pipe().unwrap();
    let sink = Sink::default();
    let mut g = ProfilePipe::new(game, std::io::BufReader::new(read), sink.clone());
    assert!(g.init());
    let frame = |g: &mut ProfilePipe<_, _>| {
        g.process(1.0 / 60.0);
        g.draw();
    };
    for _ in 0..5 {
        frame(&mut g);
    }
    assert!(sink.profiles().is_empty(), "nothing until asked");
    assert!(!g.game.tree.profiling());
    writeln!(write, "{PIPE_ON}").unwrap();
    // The command is read on a thread: it lands within a few frames.
    for _ in 0..200 {
        frame(&mut g);
        if sink.profiles().len() >= 5 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let got = sink.profiles();
    assert!(got.len() >= 5, "{} frames", got.len());
    assert!(got.windows(2).all(|w| w[0].frame < w[1].frame));
    assert!(got.iter().all(|f| f.nodes >= 2 && f.total_ms >= 0.0));
    writeln!(write, "{PIPE_OFF}").unwrap();
    for _ in 0..200 {
        frame(&mut g);
        if !g.game.tree.profiling() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!g.game.tree.profiling(), "off again");
    let n = sink.profiles().len();
    for _ in 0..5 {
        frame(&mut g);
    }
    assert_eq!(sink.profiles().len(), n, "no more frames once off");
}
