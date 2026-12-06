//! How one move looks and sounds: the rules' [`Event`]s turned
//! into a timeline of delayed [`Tween`]s and sound [`Cue`]s.
//!
//! The rules apply a move at once; the view catches up. A [`Motion`] is
//! built from the events of one move, in world units, and ticked every
//! frame. Each beat is a tween whose `delay` is the time it starts:
//!
//! - **slide**: consecutive steps form one slide, eased out (`QuadOut`),
//!   longer for more cells;
//! - **lantern**: lights when the spirit reaches the cell next to it
//!   (the eased slide inverted), with a flare;
//! - **teleport**: the spirit shrinks into a pool and grows out of its
//!   twin;
//! - **push**: the stone moves one cell where the slide stops;
//! - **gate**: opens when the last lantern lights;
//! - **win**: the spirit shrinks into the gate.
//!
//! Input never waits for a motion: a new move, undo or restart calls
//! [`Motion::finish`] and the view snaps to the rules' state.

use crate::level::Cell;
use crate::rules::Event;
use ember::prelude::Vec2;
use ember::stdlib::tween::{Ease, Tween};

/// Seconds for a slide of `cells` cells.
pub fn slide_duration(cells: usize) -> f32 {
    SLIDE_BASE + SLIDE_PER_CELL * cells as f32
}

const SLIDE_BASE: f32 = 0.06;
const SLIDE_PER_CELL: f32 = 0.05;
/// Shrink into a pool, then grow out of its twin (each half).
pub const WARP_HALF: f32 = 0.11;
pub const PUSH: f32 = 0.14;
pub const GATE_OPEN: f32 = 0.6;
pub const ENTER: f32 = 0.4;
pub const FLARE: f32 = 0.5;

/// A sound the view plays (see [`crate::sound`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// A slide starts.
    Step,
    /// A stone is pushed.
    Push,
    /// A lantern lights (its index picks the note).
    Light(usize),
    /// The spirit enters a pool.
    Teleport,
    /// The gate opens.
    Gate,
    /// The spirit passes the gate.
    Win,
}

impl Cue {
    /// Cues still worth hearing when a motion is skipped.
    pub fn is_milestone(self) -> bool {
        matches!(self, Cue::Gate | Cue::Win)
    }
}

/// The animation of one move. Times are seconds from the move.
#[derive(Debug, Clone)]
pub struct Motion {
    clock: f32,
    total: f32,
    /// Where the spirit started, until the first spirit tween begins.
    spirit_start: Vec2,
    /// Spirit position tweens, in start order.
    spirit: Vec<Tween<Vec2>>,
    /// Spirit scale tweens (pools, gate), in start order.
    scale: Vec<Tween<f32>>,
    /// Pushed stones: the cell they end on and their position tween.
    stones: Vec<(Cell, Tween<Vec2>)>,
    /// Lanterns lit by this move: index, flare tween (starts as it lights).
    lights: Vec<(usize, Tween<f32>)>,
    /// Bridges torn by this move, and when.
    tears: Vec<(usize, f32)>,
    gate: Option<Tween<f32>>,
    /// Sounds by start time; `played` of them are out.
    cues: Vec<(f32, Cue)>,
    played: usize,
}

impl Motion {
    /// The motion of `events`, played from `start` (the spirit's cell
    /// before the move). `world` maps a cell to its top-left corner.
    pub fn new(start: Cell, events: &[Event], world: impl Fn(Cell) -> Vec2) -> Self {
        let mut m = Self {
            clock: 0.0,
            total: 0.0,
            spirit_start: world(start),
            spirit: Vec::new(),
            scale: Vec::new(),
            stones: Vec::new(),
            lights: Vec::new(),
            tears: Vec::new(),
            gate: None,
            cues: Vec::new(),
            played: 0,
        };
        let slides = slides(events);
        let mut now = 0.0_f32;
        let mut slide = 0;
        let mut k = 0; // steps done in the current slide
        let mut slide_start = 0.0;
        for (i, event) in events.iter().enumerate() {
            match *event {
                Event::Step { .. } => {
                    let (first, cells, from, to) = slides[slide];
                    if i == first {
                        slide_start = now;
                        k = 0;
                        let d = slide_duration(cells);
                        m.spirit.push(
                            Tween::new(world(from), world(to), d)
                                .ease(Ease::QuadOut)
                                .delay(now),
                        );
                        m.cue(now, Cue::Step);
                    }
                    k += 1;
                    now = slide_start + slide_duration(cells) * arrival(k, cells);
                    if k == cells {
                        slide += 1;
                    }
                }
                Event::Teleport { from, to } => {
                    m.cue(now, Cue::Teleport);
                    m.scale.push(
                        Tween::new(1.0, 0.0, WARP_HALF)
                            .ease(Ease::QuadIn)
                            .delay(now),
                    );
                    now += WARP_HALF;
                    m.spirit
                        .push(Tween::new(world(from), world(to), 0.0).delay(now));
                    m.scale.push(
                        Tween::new(0.0, 1.0, WARP_HALF)
                            .ease(Ease::BackOut)
                            .delay(now),
                    );
                    now += WARP_HALF;
                }
                Event::Push { from, to } => {
                    m.cue(now, Cue::Push);
                    let t = Tween::new(world(from), world(to), PUSH)
                        .ease(Ease::CubicOut)
                        .delay(now);
                    m.stones.push((to, t));
                    m.total = m.total.max(now + PUSH);
                }
                Event::Lit { lantern } => {
                    m.cue(now, Cue::Light(lantern));
                    m.lights.push((
                        lantern,
                        Tween::new(1.0, 0.0, FLARE).ease(Ease::QuadOut).delay(now),
                    ));
                }
                Event::Tore { bridge } => m.tears.push((bridge, now)),
                Event::GateOpened => {
                    m.cue(now, Cue::Gate);
                    m.gate = Some(
                        Tween::new(0.0, 1.0, GATE_OPEN)
                            .ease(Ease::CubicOut)
                            .delay(now),
                    );
                    m.total = m.total.max(now + GATE_OPEN);
                }
                Event::Won => {
                    m.cue(now, Cue::Win);
                    m.scale
                        .push(Tween::new(1.0, 0.0, ENTER).ease(Ease::QuadIn).delay(now));
                    now += ENTER;
                }
            }
        }
        m.total = m.total.max(now);
        if !m.lights.is_empty() {
            let last = m.lights.iter().map(|(_, t)| t.delay).fold(0.0, f32::max);
            m.total = m.total.max(last + FLARE);
        }
        m.cues.sort_by(|a, b| a.0.total_cmp(&b.0));
        m
    }

    fn cue(&mut self, at: f32, cue: Cue) {
        self.cues.push((at, cue));
    }

    /// Advance by `dt`; the cues that start in this tick, in order.
    pub fn tick(&mut self, dt: f32) -> Vec<Cue> {
        if dt.is_finite() && dt > 0.0 {
            self.clock += dt;
            self.spirit.iter_mut().for_each(|t| {
                t.tick(dt);
            });
            self.scale.iter_mut().for_each(|t| {
                t.tick(dt);
            });
            self.stones.iter_mut().for_each(|(_, t)| {
                t.tick(dt);
            });
            self.lights.iter_mut().for_each(|(_, t)| {
                t.tick(dt);
            });
            if let Some(g) = &mut self.gate {
                g.tick(dt);
            }
        }
        self.due()
    }

    fn due(&mut self) -> Vec<Cue> {
        let n = self.cues[self.played..]
            .iter()
            .take_while(|(at, _)| *at <= self.clock)
            .count();
        let out = self.cues[self.played..self.played + n]
            .iter()
            .map(|&(_, c)| c)
            .collect();
        self.played += n;
        out
    }

    /// Jump to the end. Returns the milestone cues ([`Cue::is_milestone`])
    /// that had not played yet; the others are dropped.
    pub fn finish(&mut self) -> Vec<Cue> {
        let rest = (self.total - self.clock).max(0.0) + f32::EPSILON;
        let skipped = self.tick(rest);
        skipped.into_iter().filter(|c| c.is_milestone()).collect()
    }

    pub fn is_done(&self) -> bool {
        self.clock >= self.total
    }

    /// Seconds from the move to the end of the motion.
    pub fn duration(&self) -> f32 {
        self.total
    }

    pub fn elapsed(&self) -> f32 {
        self.clock
    }

    /// The spirit's top-left now.
    pub fn spirit(&self) -> Vec2 {
        started(&self.spirit).map_or(self.spirit_start, Tween::value)
    }

    /// The spirit's scale now (1 outside pools and the gate).
    pub fn spirit_scale(&self) -> f32 {
        started(&self.scale).map_or(1.0, Tween::value)
    }

    /// Where the stone pushed onto `cell` is drawn now, if this move
    /// pushed one there.
    pub fn stone(&self, cell: Cell) -> Option<Vec2> {
        self.stones
            .iter()
            .find(|(c, _)| *c == cell)
            .map(|(_, t)| t.value())
    }

    /// Lantern `i` lit by this move but not reached yet.
    pub fn is_dark(&self, lantern: usize) -> bool {
        self.lights
            .iter()
            .any(|(i, t)| *i == lantern && t.elapsed() < t.delay)
    }

    /// The flare of lantern `i` (1 as it lights, fading to 0).
    pub fn flare(&self, lantern: usize) -> f32 {
        self.lights
            .iter()
            .find(|(i, t)| *i == lantern && t.elapsed() >= t.delay)
            .map_or(0.0, |(_, t)| t.value())
    }

    /// Bridge `i` torn by this move but not yet.
    pub fn is_whole(&self, bridge: usize) -> bool {
        self.tears
            .iter()
            .any(|&(b, at)| b == bridge && self.clock < at)
    }

    /// How open the gate is drawn (0–1), if this move opens it.
    pub fn gate(&self) -> Option<f32> {
        self.gate.as_ref().map(Tween::value)
    }
}

/// The latest tween that has started (past its delay).
fn started<T: ember::stdlib::tween::Lerp>(tweens: &[Tween<T>]) -> Option<&Tween<T>> {
    tweens.iter().rev().find(|t| t.elapsed() >= t.delay)
}

/// Each slide of `events`: (index of its first step, cells, from, to).
/// Steps form one slide until a teleport, push or win breaks it.
fn slides(events: &[Event]) -> Vec<(usize, usize, Cell, Cell)> {
    let mut out: Vec<(usize, usize, Cell, Cell)> = Vec::new();
    let mut open = false;
    for (i, event) in events.iter().enumerate() {
        match *event {
            Event::Step { from, to } => match out.last_mut() {
                Some(s) if open => {
                    s.1 += 1;
                    s.3 = to;
                }
                _ => {
                    out.push((i, 1, from, to));
                    open = true;
                }
            },
            Event::Teleport { .. } | Event::Push { .. } | Event::Won => open = false,
            Event::Lit { .. } | Event::Tore { .. } | Event::GateOpened => {}
        }
    }
    out
}

/// Fraction of a `QuadOut` slide's time at which `k` of `cells` cells are
/// covered: the inverse of `1 − (1 − t)²`.
fn arrival(k: usize, cells: usize) -> f32 {
    let p = (k as f32 / cells as f32).clamp(0.0, 1.0);
    1.0 - (1.0 - p).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dir;
    use crate::Level;
    use crate::rules::{State, apply};

    fn world(cell: Cell) -> Vec2 {
        Vec2::new(cell.0 as f32 * 10.0, cell.1 as f32 * 10.0)
    }

    fn motion(board: &str, dir: Dir) -> Motion {
        let level = Level::parse(board).unwrap();
        let s = State::initial(&level);
        let (_, events) = apply(&level, &s, dir).unwrap();
        Motion::new(s.spirit, &events, world)
    }

    #[test]
    fn arrival_inverts_quad_out() {
        assert_eq!(arrival(0, 4), 0.0);
        assert_eq!(arrival(4, 4), 1.0);
        for k in 1..4 {
            let t = arrival(k, 4);
            let p = Ease::QuadOut.apply(t);
            assert!((p - k as f32 / 4.0).abs() < 1e-5);
        }
    }

    #[test]
    fn a_slide_is_one_eased_tween() {
        let mut m = motion("@...#\n...LG", Dir::Right);
        assert_eq!(m.spirit(), Vec2::ZERO);
        assert_eq!(m.tick(0.001), vec![Cue::Step]);
        assert!(m.spirit().x > 0.0 && m.spirit().x < 30.0);
        m.tick(slide_duration(3));
        assert_eq!(m.spirit(), Vec2::new(30.0, 0.0));
    }

    #[test]
    fn a_lantern_lights_when_the_spirit_reaches_it() {
        // The lantern below cell (2, 0) lights on the 2nd of 3 cells.
        let mut m = motion("@...#\n..L.G", Dir::Right);
        assert!(m.is_dark(0));
        let at = slide_duration(3) * arrival(2, 3);
        assert_eq!(m.tick(at - 0.01), vec![Cue::Step]);
        assert!(m.is_dark(0));
        assert_eq!(m.tick(0.02), vec![Cue::Light(0), Cue::Gate]);
        assert!(!m.is_dark(0));
        assert!(m.flare(0) > 0.9);
        assert!(m.gate().unwrap() < 0.1);
        m.tick(GATE_OPEN + FLARE);
        assert_eq!(m.gate(), Some(1.0));
        assert_eq!(m.flare(0), 0.0);
        assert!(m.is_done());
    }

    #[test]
    fn a_push_moves_the_stone_after_the_slide() {
        let mut m = motion("@..o.#\nL...G#", Dir::Right);
        assert_eq!(m.stone((4, 0)), Some(Vec2::new(30.0, 0.0)));
        let cues = m.tick(slide_duration(2) + 0.001);
        assert_eq!(cues, vec![Cue::Step, Cue::Push]);
        m.tick(PUSH);
        assert_eq!(m.stone((4, 0)), Some(Vec2::new(40.0, 0.0)));
        assert_eq!(m.spirit(), Vec2::new(20.0, 0.0));
    }

    #[test]
    fn a_pool_shrinks_and_grows_the_spirit() {
        let mut m = motion("@.1#1.#\n###L###\n####G##", Dir::Right);
        m.tick(slide_duration(2) + WARP_HALF * 0.5);
        assert!(m.spirit_scale() < 1.0);
        assert_eq!(m.spirit(), Vec2::new(20.0, 0.0), "still at the first pool");
        m.tick(WARP_HALF);
        assert_eq!(m.spirit().x, 40.0, "out of the twin");
        m.tick(10.0);
        assert_eq!(m.spirit_scale(), 1.0);
        assert_eq!(m.spirit(), Vec2::new(50.0, 0.0));
    }

    #[test]
    fn the_win_shrinks_the_spirit_into_the_gate() {
        let mut m = motion("@.G", Dir::Right);
        let cues: Vec<Cue> = (0..60).flat_map(|_| m.tick(1.0 / 60.0)).collect();
        assert_eq!(cues, vec![Cue::Step, Cue::Win]);
        assert!(m.is_done());
        assert_eq!(m.spirit_scale(), 0.0);
    }

    #[test]
    fn finish_jumps_to_the_end_and_keeps_only_milestones() {
        let mut m = motion("@...#\n..L.G", Dir::Right);
        m.tick(0.001);
        assert_eq!(m.finish(), vec![Cue::Gate]);
        assert!(m.is_done());
        assert_eq!(m.gate(), Some(1.0));
        assert_eq!(m.spirit(), Vec2::new(30.0, 0.0));
        assert!(m.tick(1.0).is_empty());
    }

    #[test]
    fn a_torn_bridge_tears_as_the_spirit_leaves_it() {
        let mut m = motion("@=..#\nL...G", Dir::Right);
        assert!(m.is_whole(0));
        m.tick(slide_duration(3) * arrival(1, 3) + 0.001);
        assert!(!m.is_whole(0));
    }
}
