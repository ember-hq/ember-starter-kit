//! Play in a window (v0.4 D7.6): the game runs in its own `ember-player`
//! process, as an exported game would, while the editor stays free. What
//! the game prints (its stdout and stderr) comes back line by line for
//! the Output tab; Stop ends the process.
//!
//! The player is found where Export finds it ([`crate::export::player_dir`]:
//! `EMBER_PLAYER_DIR`, else next to the editor's own program, as in
//! `target/debug` under `cargo run` and in an installed build).

use crate::play::OutputLine;
use ember_scene::FrameProfile;
use std::io::Write;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

/// A game running in its own window.
#[derive(Debug)]
pub struct PlayWindow {
    child: Child,
    /// In a lock only so the editor's node stays `Sync`.
    lines: Mutex<Receiver<OutputLine>>,
    /// The threads reading its stdout and stderr.
    readers: Vec<std::thread::JoinHandle<()>>,
    /// The scene it started from (project-relative), when not the main.
    pub scene: Option<String>,
    /// Its stdin: the Profiler tab asks for frames there.
    stdin: Option<ChildStdin>,
    /// What was last asked.
    profiling: bool,
    /// Its frames' profiles, picked out of its stdout.
    profiles: Mutex<Receiver<FrameProfile>>,
}

/// What [`PlayWindow::poll`] found: the process runs on, or ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    Running,
    /// It ended by itself, with this exit code (`None`: by a signal).
    Exited(Option<i32>),
}

/// The player program in `dir`.
pub fn player_in(dir: &Path) -> PathBuf {
    dir.join(format!("ember-player{}", std::env::consts::EXE_SUFFIX))
}

impl PlayWindow {
    /// Run `player` on the game in `project`, from `scene` (relative to
    /// the project) or its main scene. Errors say what to do.
    pub fn start(player: &Path, project: &Path, scene: Option<&str>) -> Result<Self, String> {
        if !player.is_file() {
            return Err(format!(
                "cannot find the player at {}: build it with `cargo build -p ember-player` \
                 (or set EMBER_PLAYER_DIR)",
                player.display()
            ));
        }
        let mut command = Command::new(player);
        command.arg(project).env(ember_scene::PIPE_ENV, "1");
        if let Some(scene) = scene {
            command.arg("--scene").arg(scene);
        }
        let mut child = command
            .current_dir(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", player.display()))?;
        let (send, lines) = channel();
        let (send_profile, profiles) = channel();
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(read_lines(
                out,
                send.clone(),
                OutputLine::Print,
                Some(send_profile),
            ));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(read_lines(err, send, stderr_line, None));
        }
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            lines: Mutex::new(lines),
            readers,
            scene: scene.map(str::to_string),
            stdin,
            profiling: false,
            profiles: Mutex::new(profiles),
        })
    }

    /// Ask the game for each frame's profile (the Profiler tab is open)
    /// or to stop. Said once per change.
    pub fn set_profiling(&mut self, on: bool) {
        if on == self.profiling {
            return;
        }
        self.profiling = on;
        let line = if on {
            ember_scene::PIPE_ON
        } else {
            ember_scene::PIPE_OFF
        };
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = writeln!(stdin, "{line}").and_then(|()| stdin.flush());
        }
    }

    /// Whether the game was asked for its frames.
    pub fn profiling(&self) -> bool {
        self.profiling
    }

    /// The frames' profiles that came since the last call.
    pub fn take_profiles(&mut self) -> Vec<FrameProfile> {
        match self.profiles.get_mut() {
            Ok(p) => p.try_iter().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The lines the game wrote since the last call.
    pub fn take_output(&mut self) -> Vec<OutputLine> {
        match self.lines.get_mut() {
            Ok(lines) => lines.try_iter().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Once it ended: the lines still on their way (the readers get a
    /// moment to reach the end of its output).
    pub fn finish(&mut self) -> Vec<OutputLine> {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while self.readers.iter().any(|r| !r.is_finished()) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.take_output()
    }

    /// Whether the game still runs.
    pub fn poll(&mut self) -> WindowState {
        match self.child.try_wait() {
            Ok(Some(status)) => WindowState::Exited(code(status)),
            Ok(None) => WindowState::Running,
            Err(_) => WindowState::Exited(None),
        }
    }

    /// End the game (Stop) and wait for the process, so none is left.
    pub fn stop(mut self) -> Vec<OutputLine> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.finish()
    }

    /// The process id, for tests and tools.
    pub fn id(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for PlayWindow {
    /// Closing the editor ends its game too.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn code(status: ExitStatus) -> Option<i32> {
    status.code()
}

/// A line of the player's stderr: one that speaks of an error is an
/// error (the Output tab's badge counts it), of a warning a warning; the
/// rest is print.
fn stderr_line(text: String) -> OutputLine {
    let lower = text.to_ascii_lowercase();
    if lower.contains("error") || lower.contains("panicked") {
        OutputLine::Error(text)
    } else if lower.contains("warn") {
        OutputLine::Warning(text)
    } else {
        OutputLine::Print(text)
    }
}

/// Send each line of `from` as `kind` until it closes, on a thread; a
/// frame's profile goes to `profiles` instead, never to Output.
fn read_lines(
    from: impl Read + Send + 'static,
    to: Sender<OutputLine>,
    kind: fn(String) -> OutputLine,
    profiles: Option<Sender<FrameProfile>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { break };
            let line = line.trim_end_matches('\r').to_string();
            if let Some(p) = &profiles
                && line.starts_with(ember_scene::PIPE_MARK)
            {
                if let Some(f) = FrameProfile::from_pipe_line(&line) {
                    let _ = p.send(f);
                }
                continue;
            }
            if to.send(kind(line)).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_player_is_named_and_says_how_to_build_it() {
        let dir = std::env::temp_dir().join("ember-d7top-no-player");
        let err = PlayWindow::start(&player_in(&dir), &dir, None).unwrap_err();
        assert!(err.contains("ember-player"), "{err}");
        assert!(err.contains("cargo build -p ember-player"), "{err}");
    }

    #[test]
    fn stderr_errors_and_warnings_keep_their_kind() {
        assert!(matches!(
            stderr_line("error: boom".into()),
            OutputLine::Error(_)
        ));
        assert!(matches!(
            stderr_line("warning: odd".into()),
            OutputLine::Warning(_)
        ));
        assert!(matches!(stderr_line("hello".into()), OutputLine::Print(_)));
    }

    /// A stand-in player (a shell script) prints to both streams, then
    /// exits with a code: each line arrives, then the code.
    #[cfg(unix)]
    #[test]
    fn the_games_lines_arrive_and_its_exit_code_is_seen() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ember-d7top-pw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let player = dir.join("fake-player");
        std::fs::write(
            &player,
            "#!/bin/sh\necho \"args: $1 $2 $3\"\necho 'error: a bad thing' >&2\nexit 3\n",
        )
        .unwrap();
        std::fs::set_permissions(&player, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut w = PlayWindow::start(&player, &dir, Some("scenes/b.escene")).unwrap();
        let mut lines = Vec::new();
        let state = loop {
            lines.extend(w.take_output());
            match w.poll() {
                WindowState::Running => std::thread::sleep(std::time::Duration::from_millis(5)),
                done => break done,
            }
        };
        lines.extend(w.finish());
        assert_eq!(state, WindowState::Exited(Some(3)));
        let texts: Vec<&str> = lines.iter().map(OutputLine::text).collect();
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("args: ") && t.ends_with("--scene scenes/b.escene")),
            "{texts:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, OutputLine::Error(t) if t == "error: a bad thing")),
            "{lines:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Profiler tab asks a stand-in player for its frames on its
    /// stdin; the frame it sends comes back as a profile, kept out of
    /// the Output lines.
    #[cfg(unix)]
    #[test]
    fn the_profiler_asks_the_game_and_its_frames_stay_out_of_output() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ember-pipe-pw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let player = dir.join("fake-player");
        let frame = FrameProfile {
            frame: 7,
            total_ms: 4.5,
            nodes: 3,
            ..FrameProfile::default()
        };
        std::fs::write(
            &player,
            format!(
                "#!/bin/sh\necho \"pipe=${}\"\nread cmd\necho \"got $cmd\"\necho '{}'\n",
                ember_scene::PIPE_ENV,
                frame.pipe_line()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&player, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut w = PlayWindow::start(&player, &dir, None).unwrap();
        w.set_profiling(true);
        assert!(w.profiling());
        let (mut lines, mut frames) = (Vec::new(), Vec::new());
        while w.poll() == WindowState::Running {
            lines.extend(w.take_output());
            frames.extend(w.take_profiles());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        lines.extend(w.finish());
        frames.extend(w.take_profiles());
        let texts: Vec<&str> = lines.iter().map(OutputLine::text).collect();
        assert_eq!(texts, ["pipe=1", &format!("got {}", ember_scene::PIPE_ON)]);
        assert_eq!(frames, [frame]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Stop ends a game that would run on.
    #[cfg(unix)]
    #[test]
    fn stop_ends_the_process() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ember-d7top-pw2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let player = dir.join("fake-player");
        std::fs::write(&player, "#!/bin/sh\necho started\nsleep 30\n").unwrap();
        std::fs::set_permissions(&player, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut w = PlayWindow::start(&player, &dir, None).unwrap();
        assert_eq!(w.poll(), WindowState::Running);
        let started = std::time::Instant::now();
        w.stop();
        assert!(started.elapsed().as_secs() < 5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
