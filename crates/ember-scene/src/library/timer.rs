//! `Timer`: counts down, then emits `Timeout` (ADR-069).

use crate::{Node, NodeContext, NodeId};
use ember_macros::Node;

/// Emitted by a [`Timer`] each time it runs out; `node` is the timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeout {
    pub node: NodeId,
}

/// Counts `wait_time` seconds down in `process`, then emits [`Timeout`].
/// A `one_shot` timer stops there; otherwise it starts over, keeping the
/// time it overshot by (at most one timeout per frame). `autostart`
/// starts it in `ready`; else call [`Self::start`].
#[derive(Node, Debug, Clone)]
#[class_name = "Timer"]
pub struct Timer {
    name: String,
    /// Seconds it counts down before it emits timeout.
    #[export]
    pub wait_time: f32,
    /// On: it stops after one timeout. Off: it starts over each time.
    #[export]
    pub one_shot: bool,
    /// Starts counting as soon as the node enters the tree. Off: a script calls
    /// start.
    #[export]
    pub autostart: bool,
    time_left: f32,
    running: bool,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            name: "Timer".into(),
            wait_time: 1.0,
            one_shot: false,
            autostart: false,
            time_left: 0.0,
            running: false,
        }
    }
}

impl Timer {
    /// A repeating timer of `wait_time` seconds, stopped.
    pub fn new(wait_time: f32) -> Self {
        Self {
            wait_time,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// Builder: stop after the first timeout.
    pub fn once(mut self) -> Self {
        self.one_shot = true;
        self
    }

    /// Builder: start in `ready`.
    pub fn autostarting(mut self) -> Self {
        self.autostart = true;
        self
    }

    /// Start (or restart) a full `wait_time`.
    pub fn start(&mut self) {
        self.time_left = self.wait_time.max(0.0);
        self.running = true;
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.time_left = 0.0;
    }

    pub fn is_stopped(&self) -> bool {
        !self.running
    }

    /// Seconds until the next timeout; `0` when stopped.
    pub fn time_left(&self) -> f32 {
        self.time_left
    }

    /// Count `dt` down; `true` when the timer ran out in it.
    pub fn advance(&mut self, dt: f32) -> bool {
        if !self.running {
            return false;
        }
        self.time_left -= dt.max(0.0);
        if self.time_left > 0.0 {
            return false;
        }
        if self.one_shot {
            self.stop();
        } else {
            let carry = self.time_left; // <= 0: the overshoot
            self.time_left = self.wait_time + carry;
            if self.time_left <= 0.0 {
                self.time_left = self.wait_time.max(0.0);
            }
        }
        true
    }
}

impl Node for Timer {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn ready(&mut self, _ctx: &mut NodeContext) {
        if self.autostart && !self.running {
            self.start();
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        if self.advance(dt) {
            ctx.emit(Timeout {
                node: ctx.current_id(),
            });
        }
    }
}
