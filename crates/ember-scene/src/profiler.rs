//! The profiler (v0.4 D3, ADR-099): where a frame's time went.
//!
//! Off by default, and then each place it would measure costs one
//! `bool` test. Turned on ([`NodeTree::set_profiling`]), it times:
//!
//! - **scripts**: each script callback and signal handler, by script
//!   file, its own time only (a handler it ran counts for its own
//!   script);
//! - **physics**: the fixed steps, without their scripts and UI;
//! - **process**: the frame's `process` pass, without scripts and UI;
//! - **UI**: what UI controls (and `UiRoot`) do in `process` and `draw`;
//! - **draw**: the tree's `draw`, without UI;
//!
//! plus the draw requests sent to the `RenderingServer` and the node
//! count. The loop ([`SceneLoop`](crate::SceneLoop), the editor's Play)
//! closes each frame after drawing; [`NodeTree::profile`] is the last
//! closed frame. Times are the CPU's: what the GPU then does is not in
//! them. On the web the clock is the page's, to the millisecond, so short
//! spans read as 0 or 1 ms there.
//!
//! [`NodeTree::set_profiling`]: crate::NodeTree::set_profiling
//! [`NodeTree::profile`]: crate::NodeTree::profile

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Scripts kept in a frame's list, slowest first.
pub const SCRIPTS_KEPT: usize = 32;

/// One script file's time in a frame.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScriptTime {
    /// The script's path in the project (`scripts/player.luau`).
    pub path: String,
    /// Its own time, in milliseconds (handlers it ran are theirs).
    pub ms: f64,
    /// Callbacks and handlers of it that ran.
    pub calls: u32,
}

/// Where one frame's time went, in milliseconds.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FrameProfile {
    /// The tree's frame number when it closed.
    pub frame: u64,
    /// From the frame's first pass to the end of its draw.
    pub total_ms: f64,
    pub scripts_ms: f64,
    pub physics_ms: f64,
    pub process_ms: f64,
    pub ui_ms: f64,
    pub draw_ms: f64,
    /// Frames per second, from the time between this frame's end and
    /// the one before (waiting for the screen included).
    pub fps: f64,
    /// Draw requests sent to the `RenderingServer`.
    pub draw_calls: u64,
    /// Nodes in the tree.
    pub nodes: usize,
    /// Each script that ran, slowest first (at most [`SCRIPTS_KEPT`]).
    pub scripts: Vec<ScriptTime>,
}

/// A player playing for the editor in its own window (v0.4 D7.6) and
/// the editor talk over its stdin and stdout: the editor writes
/// [`PIPE_ON`] or [`PIPE_OFF`] as a line, the player then writes each
/// frame's profile as a line [`FrameProfile::pipe_line`] makes, which
/// the editor reads back with [`FrameProfile::from_pipe_line`] and keeps
/// out of the Output tab.
pub const PIPE_ON: &str = "ember-profile on";
/// Set (to anything) by the editor when it plays a dev run in a window:
/// the player then listens for [`PIPE_ON`].
pub const PIPE_ENV: &str = "EMBER_PROFILE_PIPE";
/// See [`PIPE_ON`].
pub const PIPE_OFF: &str = "ember-profile off";
/// The start of a profile's line: a record separator no game prints.
pub const PIPE_MARK: &str = "\u{1e}ember-profile ";

impl FrameProfile {
    /// This frame as one line (no line break) for the editor.
    pub fn pipe_line(&self) -> String {
        format!("{PIPE_MARK}{}", ron::to_string(self).unwrap_or_default())
    }

    /// A line [`pipe_line`](Self::pipe_line) made, read back. `None` for
    /// any other line.
    pub fn from_pipe_line(line: &str) -> Option<Self> {
        ron::from_str(line.strip_prefix(PIPE_MARK)?).ok()
    }

    /// The slowest script of the frame, if any ran.
    pub fn slowest(&self) -> Option<&ScriptTime> {
        self.scripts.first()
    }

    /// One line for a log or a status bar:
    /// `16.4 ms (61 fps): scripts 3.1, physics 0.4, … · 42 draws · 120 nodes`.
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{:.1} ms ({:.0} fps): scripts {:.1}, physics {:.1}, process {:.1}, UI {:.1}, draw {:.1} · {} draws · {} nodes",
            self.total_ms,
            self.fps,
            self.scripts_ms,
            self.physics_ms,
            self.process_ms,
            self.ui_ms,
            self.draw_ms,
            self.draw_calls,
            self.nodes
        );
        if let Some(s) = self.slowest() {
            text.push_str(&format!(" · slowest {} {:.2} ms", s.path, s.ms));
        }
        text
    }
}

/// Which part a span of time goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Physics,
    Process,
}

/// What a pass saw when it started: the time and the totals it must not
/// count twice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    at: f64,
    scripts: f64,
    ui: f64,
}

/// The profiler's state, kept by the tree.
#[derive(Debug, Default)]
pub struct Profiler {
    on: bool,
    /// The open frame's sums, in seconds.
    start: Option<f64>,
    scripts: f64,
    physics: f64,
    process: f64,
    ui: f64,
    /// UI drawing, added during `draw(&self)` (f64 bits).
    ui_draw: AtomicU64,
    by_script: HashMap<String, (f64, u32)>,
    /// Script calls running, innermost last: when each started and the
    /// time of the calls it ran.
    stack: Vec<(f64, f64)>,
    last_end: Option<f64>,
    last: FrameProfile,
}

impl Profiler {
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Turn it on or off. Off forgets the open frame (the last closed
    /// one stays readable).
    pub fn set_on(&mut self, on: bool) {
        if self.on != on {
            self.on = on;
            self.reset();
            self.last_end = None;
        }
    }

    /// The last closed frame.
    pub fn last(&self) -> &FrameProfile {
        &self.last
    }

    /// Now, if profiling and there is a clock.
    pub(crate) fn now(&self) -> Option<f64> {
        if self.on {
            ember_core::perf::now()
        } else {
            None
        }
    }

    /// A pass starts.
    pub(crate) fn mark(&mut self) -> Option<Mark> {
        let at = self.now()?;
        self.start.get_or_insert(at);
        Some(Mark {
            at,
            scripts: self.scripts,
            ui: self.ui,
        })
    }

    /// The pass begun at `mark` ended: its time, without the scripts and
    /// UI timed inside it, goes to `part`.
    pub(crate) fn pass_done(&mut self, mark: Option<Mark>, part: Part) {
        let (Some(mark), Some(now)) = (mark, self.now()) else {
            return;
        };
        let inner = (self.scripts - mark.scripts) + (self.ui - mark.ui);
        let own = (now - mark.at - inner).max(0.0);
        match part {
            Part::Physics => self.physics += own,
            Part::Process => self.process += own,
        }
    }

    /// A script call starts.
    pub(crate) fn script_begin(&mut self) -> bool {
        match self.now() {
            Some(at) => {
                self.stack.push((at, 0.0));
                true
            }
            None => false,
        }
    }

    /// The script call begun last ended; it was `path`'s.
    pub(crate) fn script_end(&mut self, path: &str) {
        let (Some((at, inner)), Some(now)) = (self.stack.pop(), ember_core::perf::now()) else {
            return;
        };
        let spent = (now - at).max(0.0);
        let own = (spent - inner).max(0.0);
        if let Some(outer) = self.stack.last_mut() {
            outer.1 += spent;
        } else {
            self.scripts += spent;
        }
        match self.by_script.get_mut(path) {
            Some(entry) => {
                entry.0 += own;
                entry.1 += 1;
            }
            None => {
                self.by_script.insert(path.to_string(), (own, 1));
            }
        }
    }

    /// UI work in `process` took `secs`.
    pub(crate) fn add_ui(&mut self, secs: f64) {
        self.ui += secs.max(0.0);
    }

    /// UI drawing took `secs` (from `draw(&self)`).
    pub(crate) fn add_ui_draw(&self, secs: f64) {
        let bits = self.ui_draw.load(Ordering::Relaxed);
        let sum = f64::from_bits(bits) + secs.max(0.0);
        self.ui_draw.store(sum.to_bits(), Ordering::Relaxed);
    }

    /// Close the frame: its draw took `draw_secs` (UI drawing included)
    /// and made `draw_calls` requests; the tree has `nodes` nodes.
    pub(crate) fn end_frame(&mut self, frame: u64, draw_secs: f64, draw_calls: u64, nodes: usize) {
        if !self.on {
            return;
        }
        let Some(now) = ember_core::perf::now() else {
            return;
        };
        let ui_draw = f64::from_bits(self.ui_draw.load(Ordering::Relaxed));
        let ms = |secs: f64| secs * 1000.0;
        let mut scripts: Vec<ScriptTime> = self
            .by_script
            .drain()
            .map(|(path, (secs, calls))| ScriptTime {
                path,
                ms: ms(secs),
                calls,
            })
            .collect();
        scripts.sort_by(|a, b| b.ms.total_cmp(&a.ms).then_with(|| a.path.cmp(&b.path)));
        scripts.truncate(SCRIPTS_KEPT);
        let fps = match self.last_end {
            Some(before) if now > before => 1.0 / (now - before),
            _ => 0.0,
        };
        self.last = FrameProfile {
            frame,
            total_ms: ms(now - self.start.unwrap_or(now - draw_secs)),
            scripts_ms: ms(self.scripts),
            physics_ms: ms(self.physics),
            process_ms: ms(self.process),
            ui_ms: ms(self.ui + ui_draw),
            draw_ms: ms((draw_secs - ui_draw).max(0.0)),
            fps,
            draw_calls,
            nodes,
            scripts,
        };
        self.last_end = Some(now);
        self.reset();
    }

    fn reset(&mut self) {
        self.start = None;
        self.scripts = 0.0;
        self.physics = 0.0;
        self.process = 0.0;
        self.ui = 0.0;
        self.ui_draw.store(0f64.to_bits(), Ordering::Relaxed);
        self.by_script.clear();
        self.stack.clear();
    }
}

impl Clone for Profiler {
    /// A copy is off and empty, with the last frame kept: profiling
    /// belongs to the tree that runs.
    fn clone(&self) -> Self {
        Self {
            last: self.last.clone(),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin(ms: f64) {
        let start = ember_core::perf::now().unwrap();
        while ember_core::perf::now().unwrap() - start < ms / 1000.0 {}
    }

    #[test]
    fn off_it_measures_nothing() {
        let mut p = Profiler::default();
        assert!(p.mark().is_none());
        assert!(!p.script_begin());
        p.end_frame(1, 0.01, 3, 4);
        assert_eq!(p.last(), &FrameProfile::default());
    }

    #[test]
    fn a_handler_run_by_a_script_counts_for_its_own_script() {
        let mut p = Profiler::default();
        p.set_on(true);
        let pass = p.mark();
        assert!(p.script_begin());
        spin(1.0);
        assert!(p.script_begin());
        spin(25.0);
        p.script_end("scripts/door.luau");
        p.script_end("scripts/player.luau");
        spin(1.0);
        p.pass_done(pass, Part::Process);
        p.end_frame(7, 0.0, 12, 30);
        let f = p.last();
        assert_eq!(f.frame, 7);
        assert_eq!((f.draw_calls, f.nodes), (12, 30));
        assert_eq!(f.slowest().unwrap().path, "scripts/door.luau");
        // The handler's 25 ms are door's alone, not player's too (a wide
        // margin: a busy machine can pause the 1 ms spin for a while).
        assert!(f.scripts[0].ms >= 25.0 && f.scripts[1].ms < 25.0, "{f:?}");
        let sum = f.scripts[0].ms + f.scripts[1].ms;
        assert!((f.scripts_ms - sum).abs() < 0.5, "{f:?}");
        assert!(f.process_ms >= 1.0 && f.process_ms < f.scripts_ms, "{f:?}");
        assert!(f.summary().contains("slowest scripts/door.luau"));
    }

    #[test]
    fn a_profile_goes_down_the_pipe_on_one_line_and_comes_back() {
        let f = FrameProfile {
            frame: 42,
            total_ms: 16.5,
            scripts_ms: 3.25,
            fps: 60.0,
            draw_calls: 12,
            nodes: 30,
            scripts: vec![ScriptTime {
                path: "scripts/a \"b\".luau".into(),
                ms: 1.5,
                calls: 2,
            }],
            ..FrameProfile::default()
        };
        let line = f.pipe_line();
        assert!(!line.contains('\n'));
        assert_eq!(FrameProfile::from_pipe_line(&line), Some(f));
        assert_eq!(FrameProfile::from_pipe_line("frame 42"), None);
        assert_eq!(FrameProfile::from_pipe_line(PIPE_MARK), None);
    }
}
