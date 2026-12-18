//! A dev run played from the editor in its own window (v0.4 D7.6)
//! feeds the editor's Profiler tab: the editor writes
//! [`PIPE_ON`](ember_scene::PIPE_ON) or [`PIPE_OFF`](ember_scene::PIPE_OFF)
//! on the player's stdin as its tab opens and closes, and while it is
//! on, each frame's [`FrameProfile`](ember_scene::FrameProfile) goes out
//! on stdout as one line. The editor asks for it with the environment
//! variable [`PROFILE_PIPE_ENV`]; nothing else is changed in the game.

use ember_core::{MainLoop, PlatformRequest};
use ember_input::{Input, InputSink};
use ember_scene::SceneLoop;
use ember_servers::{AudioServer, RenderingServer};
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set (to anything) by the editor when it runs a dev run in a window.
pub use ember_scene::PIPE_ENV as PROFILE_PIPE_ENV;

/// `game`, profiled while the editor asks, its frames written to `out`.
pub struct ProfilePipe<R: RenderingServer, A: AudioServer> {
    pub game: SceneLoop<R, A>,
    /// What the editor last asked.
    wanted: Arc<AtomicBool>,
    /// What this turned on in the tree (a script's `perf` keeps its own).
    on: bool,
    out: Box<dyn Write + Send>,
}

impl<R: RenderingServer, A: AudioServer> ProfilePipe<R, A> {
    /// Over `game`, asked by the lines of `commands` (read on a thread),
    /// writing to `out`.
    pub fn new(
        game: SceneLoop<R, A>,
        commands: impl BufRead + Send + 'static,
        out: impl Write + Send + 'static,
    ) -> Self {
        let wanted = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&wanted);
        std::thread::spawn(move || {
            for line in commands.lines() {
                let Ok(line) = line else { break };
                match line.trim() {
                    ember_scene::PIPE_ON => flag.store(true, Ordering::Relaxed),
                    ember_scene::PIPE_OFF => flag.store(false, Ordering::Relaxed),
                    _ => {}
                }
            }
        });
        Self {
            game,
            wanted,
            on: false,
            out: Box::new(out),
        }
    }

    /// Over `game`, asked on stdin, writing to stdout.
    pub fn over_stdio(game: SceneLoop<R, A>) -> Self {
        Self::new(
            game,
            std::io::BufReader::new(std::io::stdin()),
            std::io::stdout(),
        )
    }

    /// Profiling is on as the editor last asked.
    fn follow(&mut self) {
        let want = self.wanted.load(Ordering::Relaxed);
        if want != self.on {
            if want && !self.game.tree.profiling() {
                self.game.tree.set_profiling(true);
            } else if !want {
                self.game.tree.set_profiling(false);
            }
            self.on = want;
        }
    }
}

impl<R: RenderingServer, A: AudioServer> MainLoop for ProfilePipe<R, A> {
    fn init(&mut self) -> bool {
        self.game.init()
    }
    fn process(&mut self, dt: f32) -> bool {
        self.follow();
        self.game.process(dt)
    }
    fn physics_process(&mut self, fixed_dt: f32) {
        self.game.physics_process(fixed_dt);
    }
    /// The frame, then its profile for the editor.
    fn draw(&mut self) {
        self.game.draw();
        if self.on && self.game.tree.profiling() {
            let line = self.game.tree.profile().pipe_line();
            let _ = writeln!(self.out, "{line}");
            let _ = self.out.flush();
        }
    }
    fn finalize(&mut self) {
        self.game.finalize();
    }
    fn resize(&mut self, width: f32, height: f32) {
        self.game.resize(width, height);
    }
    fn take_errors(&mut self) -> Vec<String> {
        self.game.take_errors()
    }
    fn take_warnings(&mut self) -> Vec<String> {
        self.game.take_warnings()
    }
    fn take_requests(&mut self) -> Vec<PlatformRequest> {
        self.game.take_requests()
    }
}

impl<R: RenderingServer, A: AudioServer> InputSink for ProfilePipe<R, A> {
    fn set_input(&mut self, input: Input) {
        self.game.set_input(input);
    }
}
