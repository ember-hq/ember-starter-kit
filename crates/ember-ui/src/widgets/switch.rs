//! `Switch`: an on / off control drawn as a track with a round knob
//! (v0.4 D7.7), for a setting that takes effect as it is flipped.
//!
//! ```text
//!   off  (●   )        on  (   ●)   the track in the accent
//! ```
//!
//! A click, Enter or Space (while focused) flips it and emits
//! [`Toggled`]. Its owner may also set it from outside with
//! [`set_on`](Switch::set_on), which emits nothing.
//!
//! Flipped by the user, the knob slides across in [`MOTION_TIME`](crate::MOTION_TIME)
//! (eased) while the track fades from `Theme::switch_off` to the
//! accent; with `Theme::reduce_motion` it jumps. Set from outside, it
//! is simply there. Under the pointer the track lightens a little; a
//! press stretches the knob; keyboard focus rings it.

use crate::theme::{ease, mix, step_toward, with_alpha};
use crate::{Control, ControlBase, UiDrawContext};
use ember_core::math::Rect;
use ember_input::MouseButton;
use ember_scene::NodeId;
use glam::Vec2;

/// The default size of a switch: track width and height.
pub const SWITCH_SIZE: Vec2 = Vec2::new(34.0, 20.0);
/// Room between the knob and the track's edge.
const KNOB_INSET: f32 = 2.0;

/// A switch was flipped by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toggled {
    pub switch: NodeId,
    pub on: bool,
}

/// See the [module docs](self).
pub struct Switch {
    name: String,
    base: ControlBase,
    on: bool,
    disabled: bool,
    /// Where the knob is: 0 at the off end, 1 at the on end. It follows
    /// `on` over [`MOTION_TIME`](crate::MOTION_TIME).
    travel: f32,
}

/// How much wider the knob grows while pressed.
const KNOB_STRETCH: f32 = 4.0;

impl Switch {
    pub fn new(on: bool) -> Self {
        Self {
            name: "Switch".into(),
            base: ControlBase::new(),
            on,
            disabled: false,
            travel: if on { 1.0 } else { 0.0 },
        }
    }

    /// Where the knob is between the off end (0) and the on end (1):
    /// part way while it slides.
    pub fn travel(&self) -> f32 {
        self.travel
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Set it from outside, without a signal (and without a slide: the
    /// knob is at once where `on` puts it, unless it is still sliding
    /// there).
    pub fn set_on(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            self.travel = if on { 1.0 } else { 0.0 };
        }
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    /// Flip it, as a click does: emits [`Toggled`] (nothing when
    /// disabled).
    pub fn toggle(&mut self) {
        if self.disabled {
            return;
        }
        self.on = !self.on;
        let on = self.on;
        self.base.emit(move |switch| Toggled { switch, on });
    }

    /// The track: [`SWITCH_SIZE`] at the left middle of its rect.
    pub fn track_rect(&self) -> Rect {
        let r = self.rect();
        let w = SWITCH_SIZE.x.min(r.w);
        let h = SWITCH_SIZE.y.min(r.h);
        Rect::new(r.x + r.w - w, r.y + (r.h - h) / 2.0, w, h)
    }

    /// The knob: at the left while off, at the right while on, part way
    /// while it slides (eased); a little wider while pressed, growing
    /// toward the middle.
    pub fn knob_rect(&self) -> Rect {
        let t = self.track_rect();
        let side = (t.h - 2.0 * KNOB_INSET).max(0.0);
        let stretch = if self.base.pressed && !self.disabled {
            KNOB_STRETCH.min((t.w - 2.0 * KNOB_INSET - side).max(0.0))
        } else {
            0.0
        };
        let w = side + stretch;
        let from = t.x + KNOB_INSET;
        let to = t.x + t.w - KNOB_INSET - w;
        let x = from + (to - from) * ease(self.travel);
        Rect::new(x, t.y + KNOB_INSET, w, side)
    }
}

impl Default for Switch {
    fn default() -> Self {
        Self::new(false)
    }
}

crate::widgets::ui_object!(Switch, "Switch");

impl Control for Switch {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, _m: &crate::Measure) -> Vec2 {
        SWITCH_SIZE.max(self.min_size())
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn on_mouse_up(&mut self, button: MouseButton, pos: Vec2) {
        if button == MouseButton::Left && self.base.pressed && self.track_rect().contains(pos) {
            self.toggle();
        }
    }

    fn on_activate(&mut self) {
        self.toggle();
    }

    /// The knob slides toward the side it is on.
    fn animate(&mut self, dt: f32) {
        let target = if self.on { 1.0 } else { 0.0 };
        if self.travel != target {
            self.travel = step_toward(self.travel, target, dt, self.base.theme.reduce_motion);
        }
    }

    /// The track from `Theme::switch_off` to the accent as the knob
    /// travels (lighter under the pointer, faded when disabled); the
    /// knob in `Theme::knob` over a faint shadow.
    fn draw_control(&self, ui: &mut UiDrawContext) {
        let theme = ui.theme().clone();
        let track = self.track_rect();
        if track.w <= 0.0 || track.h <= 0.0 {
            return;
        }
        let hover = ui.is_hovered() && !self.disabled;
        let lift = |c| if hover { mix(c, theme.text, 0.12) } else { c };
        let mut fill = mix(
            lift(theme.switch_off),
            lift(theme.accent),
            ease(self.travel),
        );
        if self.disabled {
            fill.a *= 0.45;
        }
        let round = track.h / 2.0;
        if ui.shows_focus_ring() {
            ui.draw_focus_ring(track, round);
        }
        ui.draw_background_rounded(track, round, fill);
        let knob = self.knob_rect();
        let mut color = theme.knob;
        if self.disabled {
            color.a *= 0.6;
        } else {
            // A faint shadow a half unit under the knob.
            let under = Rect::new(knob.x, knob.y + 0.75, knob.w, knob.h);
            ui.draw_background_rounded(under, knob.h / 2.0, with_alpha(theme.shadow, 0.6));
        }
        ui.draw_background_rounded(knob, knob.h / 2.0, color);
    }
}

crate::control_node!(Switch);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MOTION_TIME;

    #[test]
    fn toggling_flips_and_queues_one_signal() {
        let mut s = Switch::new(false);
        s.toggle();
        assert!(s.is_on());
        assert_eq!(s.base().queued_signals(), 1);
        s.set_on(false);
        assert!(!s.is_on());
        assert_eq!(s.base().queued_signals(), 1, "set_on is silent");
        s.set_disabled(true);
        s.on_activate();
        assert!(!s.is_on(), "a disabled switch stays");
        assert!(!s.focusable());
    }

    #[test]
    fn a_flip_slides_the_knob_over_the_motion_time() {
        let mut s = Switch::new(false);
        s.set_rect(Rect::new(0.0, 0.0, 34.0, 20.0));
        s.toggle();
        assert_eq!(s.travel(), 0.0, "it starts where it was");
        s.animate(MOTION_TIME / 2.0);
        assert!((s.travel() - 0.5).abs() < 1e-4);
        let mid = s.knob_rect().x;
        assert!(mid > 2.0 && mid < 16.0, "part way: {mid}");
        s.animate(MOTION_TIME);
        assert_eq!(s.travel(), 1.0);
        assert_eq!(s.knob_rect().x, 16.0);
        // Back again, turned mid-way: it goes back from where it is.
        s.toggle();
        s.animate(MOTION_TIME / 4.0);
        assert!((s.travel() - 0.75).abs() < 1e-4);
    }

    #[test]
    fn with_reduce_motion_the_knob_jumps() {
        let mut s = Switch::new(false);
        let mut t = crate::Theme::dark();
        t.reduce_motion = true;
        s.base_mut().theme = std::sync::Arc::new(t);
        s.toggle();
        s.animate(0.001);
        assert_eq!(s.travel(), 1.0);
    }

    #[test]
    fn set_from_outside_it_does_not_slide() {
        let mut s = Switch::new(false);
        s.set_on(true);
        assert_eq!(s.travel(), 1.0);
        s.set_on(false);
        assert_eq!(s.travel(), 0.0);
    }

    #[test]
    fn a_press_stretches_the_knob() {
        let mut s = Switch::new(false);
        s.set_rect(Rect::new(0.0, 0.0, 34.0, 20.0));
        let w = s.knob_rect().w;
        s.base_mut().pressed = true;
        assert_eq!(s.knob_rect().w, w + KNOB_STRETCH);
        assert_eq!(s.knob_rect().x, 2.0, "from the off end");
    }

    #[test]
    fn the_knob_moves_to_the_side_it_is_on() {
        let mut s = Switch::new(false);
        s.set_rect(Rect::new(10.0, 0.0, 34.0, 20.0));
        assert_eq!(s.knob_rect(), Rect::new(12.0, 2.0, 16.0, 16.0));
        s.set_on(true);
        assert_eq!(s.knob_rect(), Rect::new(26.0, 2.0, 16.0, 16.0));
        // In a wider rect the track sits at its right end.
        s.set_rect(Rect::new(0.0, 0.0, 100.0, 30.0));
        assert_eq!(s.track_rect(), Rect::new(66.0, 5.0, 34.0, 20.0));
    }
}
