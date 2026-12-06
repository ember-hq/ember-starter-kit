//! `ember_stdlib::tween` (ADR-057): easing endpoints and shapes, value
//! tweens over `f32` / `Vec2` / `Color`, delay, yoyo, loop, ping-pong.

use ember_stdlib::Color;
use ember_stdlib::tween::{Ease, Lerp, Repeat, Tween, ease, lerp};
use glam::Vec2;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn samples() -> impl Iterator<Item = f32> {
    (0..=100).map(|i| i as f32 / 100.0)
}

// --- Ease ---

#[test]
fn every_ease_starts_at_zero_and_ends_at_one() {
    for e in Ease::ALL {
        assert_eq!(e.apply(0.0), 0.0, "{e:?}");
        assert_eq!(e.apply(1.0), 1.0, "{e:?}");
    }
}

#[test]
fn input_is_clamped_and_nan_is_zero() {
    for e in Ease::ALL {
        assert_eq!(e.apply(-3.0), 0.0, "{e:?}");
        assert_eq!(e.apply(7.0), 1.0, "{e:?}");
        assert_eq!(e.apply(f32::NAN), 0.0, "{e:?}");
    }
}

#[test]
fn non_overshooting_eases_are_monotonic_and_stay_in_range() {
    for e in Ease::ALL {
        if matches!(e, Ease::BackOut | Ease::ElasticOut | Ease::BounceOut) {
            continue;
        }
        let mut prev = 0.0;
        for t in samples() {
            let v = e.apply(t);
            assert!((0.0..=1.0).contains(&v), "{e:?}({t}) = {v}");
            assert!(v >= prev - 1e-6, "{e:?} not monotonic at {t}");
            prev = v;
        }
    }
}

#[test]
fn bounce_stays_in_range_back_and_elastic_overshoot() {
    assert!(samples().all(|t| (0.0..=1.0).contains(&Ease::BounceOut.apply(t))));
    let max = |e: Ease| samples().map(|t| e.apply(t)).fold(0.0, f32::max);
    assert!(max(Ease::BackOut) > 1.05);
    assert!(max(Ease::ElasticOut) > 1.05);
}

#[test]
fn ins_lag_outs_lead_in_outs_cross_at_half() {
    for (i, o, io) in [
        (Ease::QuadIn, Ease::QuadOut, Ease::QuadInOut),
        (Ease::CubicIn, Ease::CubicOut, Ease::CubicInOut),
        (Ease::SineIn, Ease::SineOut, Ease::SineInOut),
    ] {
        assert!(i.apply(0.5) < 0.5, "{i:?}");
        assert!(o.apply(0.5) > 0.5, "{o:?}");
        assert!(close(io.apply(0.5), 0.5), "{io:?}");
        for t in samples() {
            // In-outs are symmetric: f(t) + f(1 − t) = 1.
            assert!(close(io.apply(t) + io.apply(1.0 - t), 1.0), "{io:?} at {t}");
        }
    }
    assert!(close(Ease::Smoothstep.apply(0.5), 0.5));
}

#[test]
fn known_values() {
    assert!(close(Ease::QuadIn.apply(0.5), 0.25));
    assert!(close(Ease::QuadOut.apply(0.5), 0.75));
    assert!(close(Ease::CubicOut.apply(0.5), 0.875));
    assert!(close(Ease::Smoothstep.apply(0.25), 0.15625));
    assert!(close(
        Ease::SineOut.apply(0.5),
        std::f32::consts::FRAC_1_SQRT_2
    ));
}

#[test]
fn ease_round_trips_through_ron() {
    for e in Ease::ALL {
        let text = ron::to_string(&e).unwrap();
        assert_eq!(ron::from_str::<Ease>(&text).unwrap(), e);
    }
    assert_eq!(
        ron::from_str::<Repeat>("PingPong").unwrap(),
        Repeat::PingPong
    );
}

// --- Lerp ---

#[test]
fn lerp_covers_f32_vec2_and_color() {
    assert_eq!(lerp(0.0, 10.0, 0.25), 2.5);
    assert_eq!(
        lerp(Vec2::ZERO, Vec2::new(4.0, -8.0), 0.5),
        Vec2::new(2.0, -4.0)
    );
    let c = lerp(Color::BLACK, Color::new(1.0, 0.5, 0.0, 0.0), 0.5);
    assert_eq!(c, Color::new(0.5, 0.25, 0.0, 0.5));
    // Unclamped: an overshooting ease overshoots the value.
    assert_eq!(1.0f32.lerp(2.0, 1.5), 2.5);
    assert!(close(ease(0.0, 100.0, 0.5, Ease::QuadOut), 75.0));
}

// --- Tween: once ---

#[test]
fn a_tween_moves_from_start_to_end_and_finishes_once() {
    let mut t = Tween::new(0.0, 10.0, 1.0);
    assert_eq!(t.value(), 0.0);
    assert!(!t.is_finished());
    assert!(!t.tick(0.5));
    assert!(close(t.value(), 5.0));
    assert!(t.tick(0.5), "the finishing tick says so");
    assert_eq!(t.value(), 10.0);
    assert!(t.is_finished());
    assert!(!t.tick(0.5), "only once");
    assert_eq!(t.value(), 10.0);
}

#[test]
fn overshooting_dt_clamps_at_the_end() {
    let mut t = Tween::new(Vec2::ZERO, Vec2::new(100.0, 50.0), 0.2).ease(Ease::CubicOut);
    assert!(t.tick(5.0));
    assert_eq!(t.value(), Vec2::new(100.0, 50.0));
    assert_eq!(t.progress(), 1.0);
}

#[test]
fn ease_shapes_the_value() {
    let mut t = Tween::new(0.0, 10.0, 1.0).ease(Ease::QuadIn);
    t.tick(0.5);
    assert!(close(t.value(), 2.5));
    assert!(close(t.progress(), 0.5), "progress is raw");
}

#[test]
fn colors_fade() {
    let mut fade = Tween::new(Color::WHITE, Color::WHITE.with_alpha(0.0), 1.0);
    fade.tick(0.25);
    assert!(close(fade.value().a, 0.75));
    assert_eq!(fade.value().r, 1.0);
}

#[test]
fn a_delay_holds_the_start_value() {
    let mut t = Tween::new(1.0, 3.0, 1.0).delay(0.5);
    assert_eq!(t.total(), Some(1.5));
    t.tick(0.4);
    assert_eq!(t.value(), 1.0);
    assert!(!t.is_running());
    t.tick(0.6); // 0.5 s into the leg
    assert!(t.is_running());
    assert!(close(t.value(), 2.0));
    assert!(t.tick(0.5));
    assert_eq!(t.value(), 3.0);
}

#[test]
fn zero_and_bad_durations_jump() {
    let t = Tween::new(0.0, 5.0, 0.0);
    assert!(t.is_finished());
    assert_eq!(t.value(), 5.0);
    let t = Tween::new(0.0, 5.0, -1.0).delay(f32::NAN);
    assert_eq!((t.duration, t.delay), (0.0, 0.0));
    let mut t = Tween::new(0.0, 5.0, f32::INFINITY).delay(0.1);
    assert_eq!(t.value(), 0.0);
    assert!(t.tick(0.1));
    assert_eq!(t.value(), 5.0);
}

#[test]
fn negative_or_nan_dt_changes_nothing() {
    let mut t = Tween::new(0.0, 10.0, 1.0);
    t.tick(0.3);
    let before = t;
    assert!(!t.tick(-1.0));
    assert!(!t.tick(f32::NAN));
    assert_eq!(t, before);
}

#[test]
fn restart_finish_and_done() {
    let mut t = Tween::new(0.0, 10.0, 1.0).delay(0.2);
    t.finish();
    assert!(t.is_finished());
    assert_eq!(t.value(), 10.0);
    t.restart();
    assert_eq!(t.elapsed(), 0.0);
    assert_eq!(t.value(), 0.0);

    let rest = Tween::done(Vec2::new(3.0, 4.0));
    assert!(rest.is_finished());
    assert_eq!(rest.value(), Vec2::new(3.0, 4.0));
    assert_eq!(Tween::<f32>::default().value(), 0.0);
}

#[test]
fn retarget_starts_from_the_current_value() {
    let mut score = Tween::new(0.0, 100.0, 1.0);
    score.tick(0.5); // 50
    score.retarget(200.0, 1.0);
    assert!(close(score.from, 50.0));
    assert_eq!(score.value(), 50.0, "no jump");
    score.tick(0.5);
    assert!(close(score.value(), 125.0));
    // Retargeting a finished tween runs again.
    score.finish();
    score.retarget(0.0, 0.5);
    assert!(!score.is_finished());
}

// --- Tween: repeats ---

#[test]
fn yoyo_goes_there_and_back_then_finishes_at_from() {
    let mut pop = Tween::new(1.0, 1.5, 0.1).yoyo();
    assert_eq!(pop.total(), Some(0.2));
    pop.tick(0.05);
    assert!(close(pop.value(), 1.25));
    pop.tick(0.05);
    assert!(close(pop.value(), 1.5), "peak at one leg");
    assert!(!pop.tick(0.05));
    assert!(close(pop.value(), 1.25), "on the way back");
    assert!(pop.tick(0.06));
    assert_eq!(pop.value(), 1.0);
    assert!(pop.is_finished());
}

#[test]
fn the_way_back_mirrors_the_ease() {
    let mut t = Tween::new(0.0, 1.0, 1.0).ease(Ease::QuadIn).yoyo();
    t.tick(0.25);
    let out = t.value();
    t.tick(1.5); // 0.25 s before the end: mirror of 0.25
    assert!(close(t.value(), out));
}

#[test]
fn loop_restarts_from_the_start_and_never_finishes() {
    let mut t = Tween::new(0.0, 10.0, 1.0).looping();
    assert_eq!(t.total(), None);
    t.tick(0.75);
    assert!(close(t.value(), 7.5));
    assert!(!t.tick(0.5));
    assert!(close(t.value(), 2.5), "wrapped");
    for _ in 0..10_000 {
        assert!(!t.tick(0.37));
    }
    assert!(!t.is_finished());
    assert!(t.elapsed() < 1.0, "elapsed wraps, no drift");
}

#[test]
fn ping_pong_bounces_between_the_ends() {
    let mut t = Tween::new(0.0, 10.0, 1.0).ping_pong().delay(1.0);
    t.tick(1.0);
    assert_eq!(t.value(), 0.0, "delay first");
    t.tick(0.5);
    assert!(close(t.value(), 5.0));
    t.tick(0.5);
    assert!(close(t.value(), 10.0));
    t.tick(0.25);
    assert!(close(t.value(), 7.5), "coming back");
    t.tick(1.0);
    assert!(close(t.value(), 2.5), "going out again");
    assert!(!t.is_finished());
    assert!(t.elapsed() >= 1.0, "the delay is not repeated");
}

#[test]
fn pulse_is_a_sine_ping_pong() {
    let mut glow = Tween::pulse(0.4, 1.0, 0.5);
    assert_eq!(
        (glow.ease, glow.repeat),
        (Ease::SineInOut, Repeat::PingPong)
    );
    glow.tick(0.5);
    assert!(close(glow.value(), 1.0));
    glow.tick(0.5);
    assert!(close(glow.value(), 0.4));
}

#[test]
fn endless_tweens_with_zero_duration_do_not_divide_by_zero() {
    let mut l = Tween::new(0.0, 1.0, 0.0).looping();
    l.tick(0.1);
    assert_eq!(l.value(), 1.0);
    let mut p = Tween::new(0.0, 1.0, 0.0).ping_pong();
    p.tick(0.1);
    assert!(p.value().is_finite());
}
