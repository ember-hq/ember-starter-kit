//! A fixed-step timer.

/// A time accumulator for a fixed-step simulation.
///
/// Typical use:
/// ```ignore
/// let mut timer = TickTimer::new(0.1);  // one tick every 100 ms
/// let ticks = timer.advance(dt);
/// for _ in 0..ticks {
///     // simulate one tick
/// }
/// ```
///
/// The timer keeps an internal **accumulator**. Each `advance(dt)` adds
/// `dt` to it, then consumes as many whole ticks as it holds.
#[derive(Debug, Clone)]
pub struct TickTimer {
    accumulator: f32,
    tick_duration: f32,
}

impl TickTimer {
    /// The most ticks one call to [`advance`](Self::advance) consumes.
    ///
    /// Prevents the "spiral of death" when an abnormally large `dt` arrives
    /// (a breakpoint, alt-tab, a long pause): the excess is dropped rather
    /// than caught up, which would only make the next frame slower.
    pub const MAX_TICKS_PER_ADVANCE: u32 = 8;

    /// A timer with the given tick length, in seconds.
    ///
    /// The length is clamped to at least `1e-6`, so there is no division
    /// by zero and no infinitely fast ticks.
    pub fn new(tick_duration: f32) -> Self {
        Self {
            accumulator: 0.0,
            tick_duration: tick_duration.max(1e-6),
        }
    }

    /// Changes the tick length. The accumulated time is kept.
    pub fn set_duration(&mut self, duration: f32) {
        self.tick_duration = duration.max(1e-6);
    }

    /// The tick length, in seconds.
    pub fn duration(&self) -> f32 {
        self.tick_duration
    }

    pub fn advance(&mut self, dt: f32) -> u32 {
        if dt < 0.0 {
            return 0;
        }
        self.accumulator += dt;
        let mut ticks = 0;
        while self.accumulator >= self.tick_duration && ticks < Self::MAX_TICKS_PER_ADVANCE {
            self.accumulator -= self.tick_duration;
            ticks += 1;
        }
        // At the cap, drop the excess. Otherwise it is already
        // < tick_duration and this min() changes nothing.
        self.accumulator = self.accumulator.min(self.tick_duration);
        ticks
    }

    /// Empties the accumulator. The tick length is kept.
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
    }

    /// Progress through the current tick, from 0.0 to 1.0.
    ///
    /// 0.0: a tick just happened; 1.0: the next one is due.
    /// Useful to interpolate a position between two ticks (smooth drawing).
    pub fn progress(&self) -> f32 {
        (self.accumulator / self.tick_duration).clamp(0.0, 1.0)
    }

    /// Time accumulated since the last tick, in seconds.
    pub fn accumulator(&self) -> f32 {
        self.accumulator
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_initializes_zero() {
        let t = TickTimer::new(0.1);
        assert_eq!(t.accumulator(), 0.0);
        assert_eq!(t.duration(), 0.1);
        assert_eq!(t.progress(), 0.0);
    }

    #[test]
    fn test_advance_below_tick_duration_returns_zero() {
        let mut t = TickTimer::new(0.1);
        assert_eq!(t.advance(0.05), 0);
        assert!((t.accumulator() - 0.05).abs() < 1e-6);
    }

    #[test]
    fn test_advance_exactly_one_tick() {
        let mut t = TickTimer::new(0.1);
        assert_eq!(t.advance(0.1), 1);
        assert!(t.accumulator() < 1e-6);
    }

    #[test]
    fn test_advance_two_ticks() {
        let mut t = TickTimer::new(0.1);
        assert_eq!(t.advance(0.25), 2);
        assert!((t.accumulator() - 0.05).abs() < 1e-5);
    }

    #[test]
    fn test_accumulation_across_calls() {
        let mut t = TickTimer::new(0.1);
        assert_eq!(t.advance(0.05), 0);
        assert_eq!(t.advance(0.05), 1); // 0.05 + 0.05 = 0.1 → 1 tick
    }

    #[test]
    fn test_reset_clears_accumulator() {
        let mut t = TickTimer::new(0.1);
        t.advance(0.07);
        assert!(t.accumulator() > 0.0);
        t.reset();
        assert_eq!(t.accumulator(), 0.0);
    }

    #[test]
    fn test_set_duration() {
        let mut t = TickTimer::new(0.1);
        t.set_duration(0.05);
        assert_eq!(t.duration(), 0.05);
    }

    #[test]
    fn test_progress_reaches_one() {
        let mut t = TickTimer::new(0.1);
        t.advance(0.099);
        assert!(t.progress() > 0.9);
        assert!(t.progress() < 1.0);
    }

    #[test]
    fn test_progress_wraps_after_tick() {
        let mut t = TickTimer::new(0.1);
        t.advance(0.15); // 1 tick consumed, 0.05 left
        assert!((t.progress() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_negative_dt_is_safe() {
        let mut t = TickTimer::new(0.1);
        assert_eq!(t.advance(-1.0), 0);
        assert_eq!(t.accumulator(), 0.0);
    }

    #[test]
    fn test_duration_clamped_to_minimum() {
        let t = TickTimer::new(0.0);
        assert!(t.duration() >= 1e-6);
    }

    #[test]
    fn test_advance_caps_ticks() {
        let mut t = TickTimer::new(0.1);
        let ticks = t.advance(1000.0);
        assert_eq!(ticks, TickTimer::MAX_TICKS_PER_ADVANCE);
        // The excess is dropped: no 1000 s backlog builds up.
        assert!(t.accumulator() <= t.duration() + 1e-6);
    }

    #[test]
    fn test_advance_cap_does_not_break_normal_path() {
        let mut t = TickTimer::new(0.1);
        // Below the cap: unchanged.
        assert_eq!(t.advance(0.25), 2);
        assert!((t.accumulator() - 0.05).abs() < 1e-5);
    }
}
