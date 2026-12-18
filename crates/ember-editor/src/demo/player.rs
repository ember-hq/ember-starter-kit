//! [`Player`]: plays a demo script on the editor, one frame at a time.
//!
//! Each `demo.*` call becomes a short list of [`Op`]s (find the target,
//! glide the pointer there, press, hold, let go, settle…). Every frame
//! the player runs ops until one needs the frame, and hands the editor
//! the [`Input`] that frame would have had from a person's hands: the
//! same path real input takes, so the demo uses the real UI.
//!
//! The viewer's own keys stay theirs: Space pauses and resumes, Escape
//! stops, + and − change the speed. When the demo ends, stops or fails,
//! real input goes to the editor again.

use super::find::{Hit, Screen};
use super::keys;
use super::overlay::{Caption, Dialog, Overlay, Tone};
use super::tap::Seen;
use crate::app::shell_view::TerminalView;
use ember_input::{Input, Key};
use ember_scene::NodeTree;
use ember_script::demo::{Button, DemoCall, DemoScript, Found, Point, Reply, Step, Target};
use ember_ui::prelude::*;
use glam::Vec2;
use std::collections::VecDeque;

/// Frames a headless run simulates a second, for timeouts.
const FAST_FPS: f64 = 60.0;
/// How long the end caption stays.
const END_CAPTION: f64 = 4.0;

// The pace at speed 1, for a first-time viewer to follow (a fast run
// skips every wait).
/// A pointer move, shortest and longest, in seconds (eased).
const GLIDE: (f64, f64) = (0.6, 0.9);
/// Moves shorter than this many points glide quicker than [`GLIDE`].
const SHORT_MOVE: f64 = 80.0;
/// The rest on a target before the click.
const REST: f64 = 0.25;
/// After a click: a menu, a field or a tab shows.
const AFTER_CLICK: f64 = 0.7;
/// After a key, a drag: a value set, a node moved.
const AFTER_CHANGE: f64 = 1.1;
/// After a scroll.
const AFTER_SCROLL: f64 = 0.35;
/// A character typed: 12 a second, code 10.
const TYPE_CHAR: f64 = 0.085;
const TYPE_CODE: f64 = 0.1;

/// What a demo may do with its Shell steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellPolicy {
    /// Show the commands and ask (a window).
    Ask,
    /// Skip them, saying so (headless runs, tests).
    Skip,
    /// Type them without asking: tests only, with no real shell.
    Allow,
}

/// How a demo plays.
#[derive(Debug, Clone)]
pub struct Options {
    /// Headless: no easing, no waits, as fast as frames go (a test).
    pub fast: bool,
    /// Times the script's own speed.
    pub speed: f64,
    pub shell: ShellPolicy,
    /// Print the script's `print` lines and its end to stdout.
    pub echo: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            fast: false,
            speed: 1.0,
            shell: ShellPolicy::Ask,
            echo: true,
        }
    }
}

/// Where the demo is.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// The Shell dialog is open.
    Asking,
    Playing,
    Paused,
    /// The script returned.
    Finished,
    /// Escape, or the window's close button.
    Stopped,
    /// An error stopped it: the message names the script's line.
    Failed(String),
}

impl Status {
    pub fn over(&self) -> bool {
        matches!(self, Self::Finished | Self::Stopped | Self::Failed(_))
    }
}

/// One step of acting out a call.
#[derive(Debug, Clone)]
enum Op {
    /// Find the target (waiting for it up to the timeout); the hit goes
    /// to `self.hit`. `then_glide`: glide there next.
    Locate(Target),
    /// Glide the pointer to the hit (or `to`), over a time set by the
    /// distance; `min_frames` frames at least (a drag must move).
    Glide {
        to: Option<Vec2>,
        min_frames: u32,
    },
    /// Glide to the drag's start plus this.
    GlideBy(Vec2),
    Down(Button),
    Up(Button),
    /// Keys held from here (a modifier).
    Hold(Vec<Key>),
    Release,
    KeyDown(Key),
    KeyUp(Key),
    /// One character typed. `shell`: a `demo.shell` step.
    Char {
        c: char,
        shell: bool,
    },
    Wheel(f32),
    /// Wait; at least `min_frames` frames even when fast.
    Pause {
        secs: f64,
        min_frames: u32,
    },
    Chip(String),
    Caption(Option<String>, Tone),
    /// Fail unless the Shell has the keys (`true`), or unless it does
    /// not (`false`).
    ShellFocus(bool),
    WaitFor {
        target: Target,
        secs: f64,
        gone: bool,
    },
    Find(Target),
    Dump(Option<String>),
}

/// The running op's state.
#[derive(Debug, Clone, Default)]
struct Running {
    /// Seconds (real, for timeouts) and frames spent on it.
    waited: f64,
    frames: u32,
    /// Demo seconds since it started (scaled by the speed).
    t: f64,
    glide: Option<(Vec2, Vec2, f64)>,
}

/// What the op did with the frame.
enum Done {
    /// Finished without needing the frame: run the next op too.
    Next,
    /// Finished; the frame is used.
    Frame,
    /// Needs more frames.
    Again,
    Fail(String),
}

/// This frame's events, gathered by the ops.
#[derive(Debug, Default)]
struct Events {
    pressed: Option<Button>,
    released: Option<Button>,
    keys_pressed: Vec<Key>,
    keys_released: Vec<Key>,
    chars: Vec<char>,
    wheel: f32,
}

pub struct Player {
    script: DemoScript,
    path: String,
    opts: Options,
    status: Status,
    ops: VecDeque<Op>,
    running: Running,
    /// The reply to resume the script with once the ops are done.
    reply: Reply,
    started: bool,
    hit: Option<Hit>,
    drag_from: Vec2,
    pointer: Vec2,
    pointer_shown: bool,
    left: bool,
    right: bool,
    held: Vec<Key>,
    /// Demo seconds, scaled by the speed.
    clock: f64,
    /// Real seconds.
    real: f64,
    /// Seconds at the viewer's speed (`--speed`, `+` and `-`) but not
    /// the script's own `demo.speed`: captions are read on it, so a
    /// script hurrying through repeated steps does not hurry them.
    read_clock: f64,
    script_speed: f64,
    live_speed: f64,
    timeout: f64,
    shell_ok: bool,
    viewport: glam::Vec4,
    // What the overlay shows.
    caption: Option<(String, Tone)>,
    /// When (demo seconds) the caption came up, and how long it takes to
    /// read: the next caption waits for that, so none is cut short.
    caption_since: f64,
    caption_read: f64,
    /// The script is over; its last caption is still being read.
    ending: bool,
    caption_alpha: f32,
    caption_top: bool,
    want_top: bool,
    chip: Option<(String, f64)>,
    ripples: Vec<(Vec2, f64)>,
    badge: Option<(String, f64, f64)>,
    ended_at: Option<f64>,
    error_shown: bool,
    /// Where the overlay drew the Shell dialog's buttons.
    pub dialog_buttons: Vec<ember_core::math::Rect>,
    dialog_hover: Option<usize>,
    /// Lines for stdout: prints, the end, errors.
    log: Vec<String>,
}

impl Player {
    pub fn new(script: DemoScript, path: &str, opts: Options) -> Self {
        let commands = !script.shell_commands().is_empty();
        let (status, shell_ok) = match (opts.shell, commands) {
            (_, false) => (Status::Playing, false),
            (ShellPolicy::Ask, true) => (Status::Asking, false),
            (ShellPolicy::Skip, true) => (Status::Playing, false),
            (ShellPolicy::Allow, true) => (Status::Playing, true),
        };
        let mut p = Self {
            script,
            path: path.to_string(),
            opts,
            status,
            ops: VecDeque::new(),
            running: Running::default(),
            reply: Reply::Done,
            started: false,
            hit: None,
            drag_from: Vec2::ZERO,
            pointer: Vec2::new(-100.0, -100.0),
            pointer_shown: false,
            left: false,
            right: false,
            held: Vec::new(),
            clock: 0.0,
            real: 0.0,
            read_clock: 0.0,
            script_speed: 1.0,
            live_speed: 1.0,
            timeout: 3.0,
            shell_ok,
            viewport: glam::Vec4::ZERO,
            caption: None,
            caption_since: 0.0,
            caption_read: 0.0,
            ending: false,
            caption_alpha: 0.0,
            caption_top: false,
            want_top: false,
            chip: None,
            ripples: Vec::new(),
            badge: None,
            ended_at: None,
            error_shown: false,
            dialog_buttons: Vec::new(),
            dialog_hover: None,
            log: Vec::new(),
        };
        if !p.opts.fast && p.status == Status::Playing {
            p.show_hint();
        }
        p
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The script has begun: the editor is laid out and the window has
    /// its size.
    pub fn started(&self) -> bool {
        self.started
    }

    /// The commands the demo types in the Shell.
    pub fn shell_commands(&self) -> &[String] {
        self.script.shell_commands()
    }

    /// Lines to print since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The demo is over and its last caption gone: a recording ends.
    pub fn done_showing(&self) -> bool {
        self.status.over()
            && self
                .ended_at
                .is_none_or(|at| self.real - at > END_CAPTION * 0.6)
    }

    fn speed(&self) -> f64 {
        self.opts.speed * self.script_speed * self.live_speed
    }

    /// Demo seconds the caption on screen still needs to be read (0
    /// when fast).
    fn reading_left(&self) -> f64 {
        if self.opts.fast || self.caption.is_none() {
            return 0.0;
        }
        (self.caption_read - (self.read_clock - self.caption_since)).max(0.0)
    }

    fn show_hint(&mut self) {
        self.badge = Some((
            "Demo · Space pauses · Esc stops · + − speed".into(),
            self.real,
            4.0,
        ));
    }

    /// One frame: `real` is what the viewer's hands did, `dt` the last
    /// frame's length. Returns what the editor gets.
    pub fn frame(&mut self, real: &Input, dt: f32, tree: &NodeTree, seen: &Seen) -> Input {
        let real_dt = if self.opts.fast {
            1.0 / FAST_FPS
        } else {
            f64::from(dt.clamp(0.0, 0.25))
        };
        self.real += real_dt;
        self.viewport = glam::Vec4::new(
            seen.viewport.x,
            seen.viewport.y,
            seen.viewport.w,
            seen.viewport.h,
        );
        if self.status.over() {
            return self.after(real);
        }
        if real.close_requested {
            self.stop(Status::Stopped);
            return real.clone();
        }
        if self.status == Status::Asking {
            self.ask(real);
            self.tick_overlay(real_dt);
            return Input {
                mouse_pos: self.pointer,
                ..Input::default()
            };
        }
        if real.is_key_pressed(Key::Escape) {
            self.stop(Status::Stopped);
            return self.release_all();
        }
        if real.is_key_pressed(Key::Space) {
            if self.status == Status::Paused {
                self.status = Status::Playing;
                self.badge = None;
            } else {
                self.status = Status::Paused;
                self.badge = Some(("Paused · Space resumes".into(), self.real, f64::INFINITY));
            }
        }
        for (key, by) in [(Key::Equal, 1.25), (Key::Minus, 0.8)] {
            if real.is_key_pressed(key) {
                self.live_speed = (self.live_speed * by).clamp(0.25, 4.0);
                let text = format!("Speed {:.2}×", self.speed())
                    .replace(".00×", "×")
                    .replace("0×", "×");
                self.badge = Some((text, self.real, 1.5));
            }
        }
        if self.status == Status::Paused {
            self.tick_overlay(real_dt);
            return self.idle();
        }
        let demo_dt = if self.opts.fast {
            1.0 / FAST_FPS
        } else {
            real_dt * self.speed()
        };
        self.clock += demo_dt;
        self.read_clock += if self.opts.fast {
            demo_dt
        } else {
            real_dt * self.opts.speed * self.live_speed
        };
        // The editor's first frames lay it out and open the scene.
        if !self.started
            && (self.real < if self.opts.fast { 0.1 } else { 0.8 } || seen.runs.is_empty())
        {
            self.tick_overlay(real_dt);
            return self.idle();
        }
        let mut ev = Events::default();
        let mut screen: Option<Screen> = None;
        for _ in 0..200 {
            if self.ops.is_empty() && !self.next_call() {
                break;
            }
            let Some(op) = self.ops.front().cloned() else {
                break;
            };
            let outcome = self.run(&op, &mut ev, tree, seen, &mut screen, real_dt, demo_dt);
            match outcome {
                Done::Next => {
                    self.ops.pop_front();
                    self.running = Running::default();
                }
                Done::Frame => {
                    self.ops.pop_front();
                    self.running = Running::default();
                    break;
                }
                Done::Again => break,
                Done::Fail(message) => {
                    self.ops.clear();
                    self.running = Running::default();
                    self.reply = Reply::Error(message);
                }
            }
        }
        self.tick_overlay(real_dt);
        self.input(ev)
    }

    /// Resume the script for its next call; `false` when it is over.
    fn next_call(&mut self) -> bool {
        if self.status != Status::Playing {
            return false;
        }
        if self.ending {
            self.stop(Status::Finished);
            return false;
        }
        let reply = std::mem::replace(&mut self.reply, Reply::Done);
        let step = self
            .script
            .resume(if self.started { reply } else { Reply::Done });
        self.started = true;
        for line in self.script.take_printed() {
            self.log.push(line);
        }
        match step {
            Ok(Step::Call(call)) => {
                self.expand(call);
                true
            }
            Ok(Step::Done) => {
                // The last caption is read to the end before the demo
                // says it is over.
                let left = self.reading_left() * self.script_speed;
                if left > 0.0 {
                    self.ending = true;
                    self.ops.push_back(Op::Pause {
                        secs: left,
                        min_frames: 0,
                    });
                    true
                } else {
                    self.stop(Status::Finished);
                    false
                }
            }
            Err(e) => {
                self.stop(Status::Failed(e.message));
                false
            }
        }
    }

    fn stop(&mut self, status: Status) {
        let (text, tone) = match &status {
            Status::Finished => (
                "The demo is over. The editor is yours.".to_string(),
                Tone::Quiet,
            ),
            Status::Stopped => (
                "Demo stopped. The editor is yours.".to_string(),
                Tone::Quiet,
            ),
            Status::Failed(m) => (format!("The demo stopped: {m}"), Tone::Error),
            _ => return,
        };
        if self.opts.echo {
            match &status {
                Status::Failed(m) => self.log.push(format!("demo failed: {m}")),
                Status::Finished => self.log.push(format!("demo finished: {}", self.path)),
                _ => self.log.push(format!("demo stopped: {}", self.path)),
            }
        }
        self.error_shown = matches!(status, Status::Failed(_));
        self.status = status;
        self.ops.clear();
        self.caption = Some((text, tone));
        self.badge = None;
        self.chip = None;
        self.ended_at = Some(self.real);
    }

    /// After the demo: real input goes through; the end caption fades
    /// (an error stays until the viewer clicks or presses a key).
    fn after(&mut self, real: &Input) -> Input {
        let touched = real.mouse_left_pressed || !real.keys_pressed.is_empty();
        if self.error_shown && touched {
            self.error_shown = false;
            self.ended_at = Some(self.real - END_CAPTION + 0.3);
        }
        if let Some(at) = self.ended_at
            && !self.error_shown
            && self.real - at > END_CAPTION
        {
            self.caption = None;
        }
        self.pointer_shown = false;
        self.tick_overlay(0.0);
        let mut input = real.clone();
        // Keys and buttons the demo held are let go once.
        if self.left || self.right || !self.held.is_empty() {
            let released = self.release_all();
            input.mouse_left_released |= released.mouse_left_released;
            input.mouse_right_released |= released.mouse_right_released;
            input.keys_released.extend(released.keys_released);
        }
        input
    }

    fn release_all(&mut self) -> Input {
        let input = Input {
            mouse_pos: self.pointer,
            mouse_left_released: self.left,
            mouse_right_released: self.right,
            keys_released: std::mem::take(&mut self.held),
            ..Input::default()
        };
        self.left = false;
        self.right = false;
        input
    }

    /// The Shell dialog: the viewer's pointer and keys answer it.
    fn ask(&mut self, real: &Input) {
        self.dialog_hover = self
            .dialog_buttons
            .iter()
            .position(|r| r.contains(real.mouse_pos));
        let choice = if real.is_key_pressed(Key::Escape) {
            Some(0)
        } else if real.mouse_left_pressed {
            self.dialog_hover
        } else {
            None
        };
        if let Some(choice) = choice {
            self.shell_ok = choice == 1;
            self.status = Status::Playing;
            self.dialog_buttons.clear();
            if self.opts.echo {
                self.log.push(if self.shell_ok {
                    "demo: the viewer let the Shell steps run".into()
                } else {
                    "demo: Shell steps skipped".into()
                });
            }
            self.show_hint();
        }
    }

    /// The editor's input when nothing happens: the pointer where it is,
    /// what is held still held.
    fn idle(&self) -> Input {
        Input {
            mouse_pos: self.pointer,
            mouse_left_down: self.left,
            mouse_right_down: self.right,
            keys_down: self.held.clone(),
            ..Input::default()
        }
    }

    fn input(&mut self, ev: Events) -> Input {
        let mut input = self.idle();
        match ev.pressed {
            Some(Button::Left) => input.mouse_left_pressed = true,
            Some(Button::Right) => input.mouse_right_pressed = true,
            None => {}
        }
        match ev.released {
            Some(Button::Left) => input.mouse_left_released = true,
            Some(Button::Right) => input.mouse_right_released = true,
            None => {}
        }
        input.keys_pressed = ev.keys_pressed;
        input.keys_released = ev.keys_released;
        input.chars_typed = ev.chars;
        if ev.wheel != 0.0 {
            input.mouse_wheel = Vec2::new(0.0, backend_wheel(ev.wheel));
        }
        input
    }

    /// Turn a call into ops.
    fn expand(&mut self, call: DemoCall) {
        use Op::*;
        // After a step, time to see what it changed.
        let settle = |secs: f64| Pause {
            secs,
            min_frames: 2,
        };
        // The pointer rests on its target before it clicks.
        let rest = || Pause {
            secs: REST,
            min_frames: 0,
        };
        let mut ops: Vec<Op> = Vec::new();
        let mods = |m: &Option<String>| -> Result<Vec<Key>, String> {
            m.as_deref()
                .map(keys::parse_mods)
                .transpose()
                .map(Option::unwrap_or_default)
        };
        match call {
            DemoCall::Say { text, seconds } => {
                // The caption goes up (once the one before has been
                // read) and the next steps play under it; `seconds`
                // also waits that long.
                ops.push(Caption(text, Tone::Plain));
                if let Some(secs) = seconds.filter(|s| *s > 0.0) {
                    ops.push(Pause {
                        secs,
                        min_frames: 0,
                    });
                }
            }
            DemoCall::Wait(s) => ops.push(Pause {
                secs: s,
                min_frames: 1,
            }),
            DemoCall::Speed(x) => self.script_speed = x,
            DemoCall::Timeout(s) => self.timeout = s,
            DemoCall::Click {
                target,
                button,
                count,
                mods: m,
            } => {
                let held = match mods(&m) {
                    Ok(h) => h,
                    Err(e) => return self.fail_call(e),
                };
                ops.extend(reach(target));
                ops.push(rest());
                if !held.is_empty() {
                    ops.push(Hold(held));
                }
                ops.push(Pause {
                    secs: 0.08,
                    min_frames: 0,
                });
                for i in 0..count {
                    if i > 0 {
                        ops.push(Pause {
                            secs: 0.07,
                            min_frames: 1,
                        });
                    }
                    ops.push(Down(button));
                    ops.push(Pause {
                        secs: 0.08,
                        min_frames: 0,
                    });
                    ops.push(Up(button));
                }
                ops.push(Release);
                ops.push(settle(AFTER_CLICK));
            }
            DemoCall::Hover { target, seconds } => {
                ops.extend(reach(target));
                ops.push(Pause {
                    secs: seconds.unwrap_or(1.2),
                    min_frames: 1,
                });
            }
            DemoCall::Drag { from, to, mods: m } => {
                let held = match mods(&m) {
                    Ok(h) => h,
                    Err(e) => return self.fail_call(e),
                };
                ops.extend(reach(from));
                ops.push(rest());
                if !held.is_empty() {
                    ops.push(Hold(held));
                }
                ops.push(Down(Button::Left));
                ops.push(Pause {
                    secs: 0.15,
                    min_frames: 1,
                });
                match to {
                    Point::By(dx, dy) => ops.push(GlideBy(Vec2::new(dx, dy))),
                    Point::Target(t) => {
                        ops.push(Locate(t));
                        ops.push(Glide {
                            to: None,
                            min_frames: 6,
                        });
                    }
                }
                ops.push(Pause {
                    secs: 0.15,
                    min_frames: 1,
                });
                ops.push(Up(Button::Left));
                ops.push(Release);
                ops.push(settle(AFTER_CHANGE));
            }
            DemoCall::Scroll { target, notches } => {
                ops.extend(reach(target));
                let steps = notches.abs().ceil().max(1.0) as usize;
                let each = (notches / steps as f64) as f32;
                for _ in 0..steps {
                    ops.push(Wheel(each));
                    ops.push(Pause {
                        secs: 0.06,
                        min_frames: 0,
                    });
                }
                ops.push(settle(AFTER_SCROLL));
            }
            DemoCall::Type(text) => {
                ops.push(ShellFocus(false));
                // Lines of code go a little slower than a word.
                let each = if text.contains('\n') {
                    TYPE_CODE
                } else {
                    TYPE_CHAR
                };
                for c in text.chars() {
                    // A line break is the Enter key, a tab the Tab key
                    // and `\b` Backspace, as a person types them: a code
                    // field indents a new line itself, and `\b` takes a
                    // level back before an `end`.
                    let key = match c {
                        '\n' => Some(Key::Enter),
                        '\t' => Some(Key::Tab),
                        '\u{8}' => Some(Key::Backspace),
                        _ => None,
                    };
                    match key {
                        Some(k) => {
                            ops.push(KeyDown(k));
                            ops.push(KeyUp(k));
                        }
                        None => ops.push(Char { c, shell: false }),
                    }
                    ops.push(Pause {
                        secs: if c == '\n' { each * 3.0 } else { each },
                        min_frames: 0,
                    });
                }
                ops.push(Pause {
                    secs: 0.4,
                    min_frames: 1,
                });
            }
            DemoCall::Key { chord: text, hold } => {
                let chord = match keys::parse(&text) {
                    Ok(c) => c,
                    Err(e) => return self.fail_call(e),
                };
                let Some(key) = chord.key else {
                    return self.fail_call(format!(
                        "{text:?} holds modifiers only: name a key too (\"cmd+s\")"
                    ));
                };
                ops.push(ShellFocus(false));
                ops.push(Chip(keys::label(&chord)));
                if !chord.mods.is_empty() {
                    ops.push(Hold(chord.mods.clone()));
                }
                ops.push(KeyDown(key));
                if let Some(secs) = hold {
                    // Held in game time even when fast: a player moved
                    // by it goes as far in a test as on screen.
                    let frames = if self.opts.fast {
                        (secs * FAST_FPS).round() as u32
                    } else {
                        1
                    };
                    ops.push(Pause {
                        secs,
                        min_frames: frames,
                    });
                }
                ops.push(KeyUp(key));
                ops.push(Release);
                ops.push(settle(AFTER_CHANGE));
            }
            DemoCall::Shell(command) => {
                if !self.script.shell_commands().contains(&command) {
                    return self.fail_call(format!(
                        "{command:?} is not one of the Shell commands written in the script"
                    ));
                }
                if !self.shell_ok {
                    let before = self.caption.clone();
                    ops.push(Caption(
                        Some(format!("Skipped a Shell step: {command}")),
                        Tone::Quiet,
                    ));
                    ops.push(Pause {
                        secs: 1.6,
                        min_frames: 0,
                    });
                    let (text, tone) =
                        before.map_or((None, Tone::Plain), |(t, tone)| (Some(t), tone));
                    ops.push(Caption(text, tone));
                } else {
                    ops.push(ShellFocus(true));
                    for c in command.chars() {
                        ops.push(Char { c, shell: true });
                        ops.push(Pause {
                            secs: TYPE_CHAR,
                            min_frames: 0,
                        });
                    }
                    ops.push(Chip(keys::label(&keys::Chord {
                        mods: Vec::new(),
                        key: Some(Key::Enter),
                    })));
                    ops.push(KeyDown(Key::Enter));
                    ops.push(KeyUp(Key::Enter));
                    ops.push(Pause {
                        secs: AFTER_CHANGE + 0.5,
                        min_frames: 2,
                    });
                }
            }
            DemoCall::Find(target) => ops.push(Find(target)),
            DemoCall::WaitFor {
                target,
                seconds,
                gone,
            } => ops.push(WaitFor {
                target,
                secs: seconds.unwrap_or(5.0),
                gone,
            }),
            DemoCall::Dump(within) => ops.push(Dump(within)),
        }
        self.ops.extend(ops);
    }

    fn fail_call(&mut self, message: String) {
        self.ops.clear();
        self.reply = Reply::Error(message);
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        op: &Op,
        ev: &mut Events,
        tree: &NodeTree,
        seen: &Seen,
        screen: &mut Option<Screen>,
        real_dt: f64,
        demo_dt: f64,
    ) -> Done {
        let fast = self.opts.fast;
        let r = &mut self.running;
        r.frames += 1;
        r.waited += real_dt;
        r.t += demo_dt;
        let read = |s: &mut Option<Screen>| -> Screen {
            s.take().unwrap_or_else(|| Screen::read(tree, seen))
        };
        match op {
            Op::Locate(target) => {
                let s = read(screen);
                let found = s.find(target);
                let waited = self.running.waited;
                let out = match found {
                    Ok(hit) => {
                        self.aim(hit.point);
                        self.hit = Some(hit);
                        Done::Next
                    }
                    // The UI may need a few frames to show it.
                    Err(_) if waited < self.timeout => Done::Again,
                    Err(e) => Done::Fail(e),
                };
                *screen = Some(s);
                out
            }
            Op::Glide { to, min_frames } => {
                let Some(dest) = to.or_else(|| self.hit.as_ref().map(|h| h.point)) else {
                    return Done::Next;
                };
                self.glide(dest, *min_frames, fast)
            }
            Op::GlideBy(by) => {
                let dest = self.drag_from + *by;
                self.glide(dest, 6, fast)
            }
            Op::Down(b) => {
                self.drag_from = self.pointer;
                match b {
                    Button::Left => self.left = true,
                    Button::Right => self.right = true,
                }
                ev.pressed = Some(*b);
                self.ripples.push((self.pointer, self.clock));
                Done::Frame
            }
            Op::Up(b) => {
                match b {
                    Button::Left => self.left = false,
                    Button::Right => self.right = false,
                }
                ev.released = Some(*b);
                Done::Frame
            }
            Op::Hold(keys) => {
                for k in keys {
                    if !self.held.contains(k) {
                        self.held.push(*k);
                        ev.keys_pressed.push(*k);
                    }
                }
                Done::Frame
            }
            Op::Release => {
                if self.held.is_empty() {
                    return Done::Next;
                }
                ev.keys_released = std::mem::take(&mut self.held);
                Done::Frame
            }
            Op::KeyDown(k) => {
                self.held.push(*k);
                ev.keys_pressed.push(*k);
                Done::Frame
            }
            Op::KeyUp(k) => {
                self.held.retain(|h| h != k);
                ev.keys_released.push(*k);
                Done::Frame
            }
            Op::Char { c, shell } => {
                if !*shell && shell_has_keys(tree) {
                    return Done::Fail(SHELL_KEYS.into());
                }
                ev.chars.push(*c);
                Done::Frame
            }
            Op::Wheel(notches) => {
                ev.wheel = -*notches * ember_input::NOTCH_POINTS;
                Done::Frame
            }
            Op::Pause { secs, min_frames } => {
                let r = &self.running;
                let enough = if fast { true } else { r.t >= *secs };
                if enough && r.frames > *min_frames {
                    Done::Next
                } else if enough && r.frames == *min_frames {
                    Done::Frame
                } else {
                    Done::Again
                }
            }
            Op::Chip(label) => {
                self.chip = Some((label.clone(), self.real));
                Done::Next
            }
            Op::Caption(text, tone) => {
                if self.reading_left() > 0.0 {
                    return Done::Again;
                }
                // A new caption comes up on the side the pointer leaves
                // free at once, rather than showing and then moving.
                if text.is_some() {
                    if self.pointer_shown {
                        self.aim(self.pointer);
                    }
                    self.caption_top = self.want_top;
                }
                self.caption = text.clone().map(|t| (t, *tone));
                self.caption_since = self.read_clock;
                self.caption_read = text.as_deref().map_or(0.0, reading_time);
                Done::Next
            }
            Op::ShellFocus(want) => {
                let has = shell_has_keys(tree);
                match (want, has) {
                    (true, false) => Done::Fail(
                        "the Shell does not have the keys: click it first \
                         (demo.click({ tab = \"Shell\" }), then its text)"
                            .into(),
                    ),
                    (false, true) => Done::Fail(SHELL_KEYS.into()),
                    _ => Done::Next,
                }
            }
            Op::Find(target) => {
                let s = read(screen);
                self.reply = Reply::Found(s.find(target).ok().map(|h| Found {
                    text: h.label.clone(),
                    kind: h.kind.word().into(),
                    rect: (h.rect.x, h.rect.y, h.rect.w, h.rect.h),
                    within: h.region.clone(),
                    count: h.count,
                }));
                *screen = Some(s);
                Done::Next
            }
            Op::WaitFor { target, secs, gone } => {
                let s = read(screen);
                let found = s.find(target);
                *screen = Some(s);
                let waited = self.running.waited;
                match (found, gone) {
                    (Ok(_), false) | (Err(_), true) => Done::Next,
                    _ if waited < *secs => Done::Again,
                    (Err(e), false) => Done::Fail(format!("waited {secs} s: {e}")),
                    (Ok(h), true) => Done::Fail(format!(
                        "waited {secs} s, and {target} still shows ({})",
                        h.label
                    )),
                }
            }
            Op::Dump(within) => {
                let s = read(screen);
                let out = match s.dump(within.as_deref()) {
                    Ok(lines) => {
                        self.log.extend(lines);
                        Done::Next
                    }
                    Err(e) => Done::Fail(e),
                };
                *screen = Some(s);
                out
            }
        }
    }

    /// Keep the caption out of the way of where the pointer works
    /// (`point`: where it goes, or where it is).
    fn aim(&mut self, point: Vec2) {
        let vp = ember_core::math::Rect::new(
            self.viewport.x,
            self.viewport.y,
            self.viewport.z,
            self.viewport.w,
        );
        let bottom = Overlay::caption_band(vp, false);
        let top = Overlay::caption_band(vp, true);
        let near = |band: ember_core::math::Rect| {
            // Where the pointer goes, with room for the pointer itself
            // and a small target around it.
            let grown = ember_core::math::Rect::new(
                band.x - 24.0,
                band.y - 24.0,
                band.w + 48.0,
                band.h + 48.0,
            );
            grown.contains(point)
        };
        // Out of the pointer's way: it moves only when the pointer
        // works where it is, and never back and forth on its own.
        let (here, there) = if self.want_top {
            (top, bottom)
        } else {
            (bottom, top)
        };
        if near(here) && !near(there) {
            self.want_top = !self.want_top;
        }
    }

    /// Move the pointer toward `dest` along a gentle arc, eased.
    fn glide(&mut self, dest: Vec2, min_frames: u32, fast: bool) -> Done {
        if !self.pointer_shown {
            // It comes in from the middle of the window the first time.
            self.pointer = Vec2::new(
                self.viewport.x + self.viewport.z * 0.5,
                self.viewport.y + self.viewport.w * 0.55,
            );
            self.pointer_shown = true;
        }
        let from = match self.running.glide {
            Some((from, _, _)) => from,
            None => {
                let d = (dest - self.pointer).length();
                let d = f64::from(d);
                let secs = if d < 1.0 {
                    0.0
                } else if d < SHORT_MOVE {
                    // A nudge (the next notch, the field beside) is quick.
                    GLIDE.0 * (0.4 + 0.6 * d / SHORT_MOVE)
                } else {
                    (GLIDE.0 + d / 2000.0).clamp(GLIDE.0, GLIDE.1)
                };
                self.running.glide = Some((self.pointer, dest, secs));
                self.pointer
            }
        };
        let secs = self.running.glide.map_or(0.0, |g| g.2);
        let frames = self.running.frames;
        let t = if fast {
            if min_frames > 0 {
                (frames as f64 / f64::from(min_frames)).min(1.0)
            } else {
                1.0
            }
        } else if secs <= 0.0 {
            1.0
        } else {
            (self.running.t / secs).min(1.0)
        };
        let e = ease(t) as f32;
        let d = dest - from;
        let bend = Vec2::new(-d.y, d.x) * 0.06 * (std::f32::consts::PI * e).sin();
        self.pointer = from + d * e + bend;
        if t >= 1.0 && frames >= min_frames.max(1) {
            self.pointer = dest;
            Done::Frame
        } else {
            Done::Again
        }
    }

    /// Advance what the overlay animates.
    fn tick_overlay(&mut self, dt: f64) {
        let rate = (dt * 7.0) as f32;
        let target = if self.caption.is_some() { 1.0 } else { 0.0 };
        // A caption only just up moves at once: it looks as if it came
        // up there; one being read fades out and comes back there.
        if self.caption_top != self.want_top && self.read_clock - self.caption_since < 0.3 {
            self.caption_top = self.want_top;
        }
        if self.caption_top != self.want_top && !self.status.over() {
            self.caption_alpha = (self.caption_alpha - rate * 1.5).max(0.0);
            if self.caption_alpha <= 0.02 {
                self.caption_top = self.want_top;
            }
        } else if self.caption_alpha < target {
            self.caption_alpha = (self.caption_alpha + rate).min(target);
        } else if self.caption_alpha > target {
            // Only when above: a caption fully shown stays as it is
            // (fading it a step each time it was at 1 made it flicker
            // every other frame).
            self.caption_alpha = (self.caption_alpha - rate).max(target);
        }
        if self.opts.fast {
            self.caption_alpha = target;
        }
        let clock = self.clock;
        self.ripples.retain(|(_, at)| clock - at < 0.5);
        // A held key's chip stays while it is down.
        if !self.held.is_empty()
            && let Some((_, at)) = &mut self.chip
        {
            *at = self.real;
        }
        if let Some((_, at)) = &self.chip
            && self.real - at > 1.5
        {
            self.chip = None;
        }
        if let Some((_, at, secs)) = &self.badge
            && self.real - at > *secs
        {
            self.badge = None;
        }
    }

    /// What the overlay draws this frame.
    pub fn overlay(&self) -> Overlay {
        let fade = |at: f64, secs: f64| -> f32 {
            let left = secs - (self.real - at);
            (left / 0.3).clamp(0.0, 1.0) as f32
        };
        let caption_text = self.caption.as_ref().filter(|_| self.caption_alpha > 0.0);
        let dialog = (self.status == Status::Asking).then(|| Dialog {
            title: "This demo types in your Shell".into(),
            body: "The Shell runs commands as you, on this computer. Before it starts, \
                   here is every command the demo will type there. Skip them and the \
                   rest of the demo still plays."
                .into(),
            commands: self.script.shell_commands().to_vec(),
            buttons: vec![
                ("Skip Shell Steps".into(), false),
                ("Type Them".into(), true),
            ],
            hovered: self.dialog_hover,
        });
        Overlay {
            pointer: (self.pointer_shown && !self.status.over()).then_some(self.pointer),
            pressed: self.left || self.right,
            ripples: self
                .ripples
                .iter()
                .map(|(p, at)| (*p, ((self.clock - at) / 0.5) as f32))
                .collect(),
            chip: self
                .chip
                .as_ref()
                .map(|(text, at)| (text.clone(), fade(*at, 1.5))),
            caption: caption_text.map(|(text, tone)| Caption {
                text: text.clone(),
                alpha: self.caption_alpha,
                top: self.caption_top,
                tone: *tone,
            }),
            badge: self
                .badge
                .as_ref()
                .map(|(text, at, secs)| (text.clone(), fade(*at, *secs))),
            dialog,
            dialog_buttons: Vec::new(),
        }
    }
}

const SHELL_KEYS: &str = "the Shell has the keys, and only demo.shell types there \
     (click elsewhere first, or use demo.shell(\"…\"))";

/// The steps that bring the pointer onto a target: find it, glide, find
/// it again (it may have moved as the pointer came), glide the rest.
fn reach(target: Target) -> [Op; 4] {
    [
        Op::Locate(target.clone()),
        Op::Glide {
            to: None,
            min_frames: 1,
        },
        Op::Locate(target),
        Op::Glide {
            to: None,
            min_frames: 0,
        },
    ]
}

/// Long enough to read `text` without hurrying, and look at what it
/// points at: 0.4 s a word (150 words a minute) and 1.5 s more, at
/// least 2.5 s.
pub fn reading_time(text: &str) -> f64 {
    (1.5 + 0.4 * text.split_whitespace().count() as f64).max(2.5)
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Screen points of wheel in the backend's own units (the inverse of
/// `ember_input::wheel_points`), so a notch scrolls a notch everywhere.
fn backend_wheel(points: f32) -> f32 {
    if cfg!(any(target_os = "macos", target_arch = "wasm32")) {
        points
    } else if cfg!(windows) {
        points / ember_input::NOTCH_POINTS * 120.0
    } else {
        points / ember_input::NOTCH_POINTS
    }
}

/// The focused control of some UI root is the Shell's terminal.
pub fn shell_has_keys(tree: &NodeTree) -> bool {
    let mut stack: Vec<_> = tree.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        if let Some(root) = tree
            .get(id)
            .and_then(|n| n.as_any().downcast_ref::<UiRoot>())
            && let Some(focused) = root.focused()
            && tree
                .get(focused)
                .is_some_and(|n| n.as_any().downcast_ref::<TerminalView>().is_some())
        {
            return true;
        }
        stack.extend(tree.children(id).iter().copied());
    }
    false
}
