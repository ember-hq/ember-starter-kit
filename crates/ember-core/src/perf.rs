//! A clock for measuring short spans: the profiler's (v0.4 D3, ADR-099).
//!
//! Natively it is `std::time::Instant`. On the web (`wasm32`) `Instant`
//! panics, so the runner installs the page's clock with [`set_clock`]
//! (`ember-render-macroquad` gives miniquad's `date::now`, the page's
//! `Date.now()`, to the millisecond); until then [`now`] is `None` and
//! nothing is timed.

use std::sync::OnceLock;

static CLOCK: OnceLock<fn() -> f64> = OnceLock::new();

/// Use `clock` (seconds from any fixed start) instead of the built-in
/// one. The first call wins; later ones change nothing.
pub fn set_clock(clock: fn() -> f64) {
    let _ = CLOCK.set(clock);
}

/// Seconds since a fixed start, or `None` when this platform has no
/// clock (the web, before the runner set one).
pub fn now() -> Option<f64> {
    if let Some(clock) = CLOCK.get() {
        return Some(clock());
    }
    native_now()
}

#[cfg(not(target_arch = "wasm32"))]
fn native_now() -> Option<f64> {
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    Some(START.get_or_init(Instant::now).elapsed().as_secs_f64())
}

#[cfg(target_arch = "wasm32")]
fn native_now() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_clock_moves_forward() {
        let a = super::now().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = super::now().unwrap();
        assert!(b - a >= 0.001, "{a} {b}");
    }
}
