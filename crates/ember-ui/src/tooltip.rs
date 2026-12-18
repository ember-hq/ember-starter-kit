//! Tooltips: a short text shown near the pointer once it rests on a
//! control.
//!
//! A control gets one with [`ControlExt::with_tooltip`](crate::ControlExt::with_tooltip)
//! (or by setting [`ControlBase::tooltip`](crate::ControlBase::tooltip)).
//! Its [`UiRoot`](crate::UiRoot) shows the text after the pointer has
//! stayed on the control for [`TOOLTIP_DELAY`] seconds, and hides it when
//! the pointer leaves, a mouse button goes down, the wheel turns or a
//! key is pressed. It shows again only after the pointer leaves and
//! comes back.
//!
//! The box is drawn by the root after every control, so it is on top
//! of the UI. It is no control itself: it never takes the pointer, a
//! click or a key. It sits below and to the right of the pointer, moved
//! to stay inside the window, and wraps its text at
//! [`TOOLTIP_MAX_WIDTH`].

use crate::Theme;
use ember_core::Color;
use ember_core::math::Rect;
use ember_scene::NodeId;
use ember_servers::RenderingServer;
use glam::Vec2;

/// Seconds the pointer rests on a control before its tooltip shows.
pub const TOOLTIP_DELAY: f32 = 0.5;

/// The widest a tooltip's text runs before it wraps, in pixels.
pub const TOOLTIP_MAX_WIDTH: f32 = 300.0;

/// Space between the box's edge and its text.
const PADDING: Vec2 = Vec2::new(8.0, 5.0);
/// Where the box starts from the pointer.
const FROM_POINTER: Vec2 = Vec2::new(12.0, 18.0);
/// The least room kept between the box and the window's edge.
const EDGE: f32 = 4.0;
/// Extra space between two lines of text.
const LINE_GAP: f32 = 3.0;

/// A tooltip on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Tooltip {
    /// The control it describes.
    pub owner: NodeId,
    /// Its text, as the control gives it.
    pub text: String,
    /// The text, wrapped.
    pub lines: Vec<String>,
    /// The box, in screen pixels.
    pub rect: Rect,
    /// The text's size.
    pub size: f32,
    line_height: f32,
    offset_y: f32,
}

/// What a [`UiRoot`](crate::UiRoot) knows about its tooltip between
/// frames.
#[derive(Debug, Default)]
pub(crate) struct TooltipState {
    /// The control under the pointer that has a tooltip.
    over: Option<NodeId>,
    /// How long the pointer has rested on it.
    held: f32,
    /// A press hid it; it stays hidden until the pointer leaves.
    dismissed: bool,
    /// Where the pointer was when it showed.
    at: Vec2,
    shown: Option<Tooltip>,
}

/// What happened this frame that matters to a tooltip.
pub(crate) struct TooltipFrame<'a> {
    /// The deepest hovered control with a tooltip, and its text.
    pub target: Option<(NodeId, &'a str)>,
    pub pointer: Vec2,
    /// A mouse button went down, the wheel turned or a key was pressed.
    pub pressed: bool,
    pub dt: f32,
    pub viewport: Rect,
}

impl TooltipState {
    pub fn shown(&self) -> Option<&Tooltip> {
        self.shown.as_ref()
    }

    pub fn update(&mut self, frame: TooltipFrame, render: &dyn RenderingServer, theme: &Theme) {
        let owner = frame.target.map(|(id, _)| id);
        if owner != self.over {
            self.over = owner;
            self.held = 0.0;
            self.dismissed = false;
            self.shown = None;
        }
        let Some((owner, text)) = frame.target else {
            return;
        };
        if frame.pressed {
            self.dismissed = true;
            self.shown = None;
        }
        if self.dismissed {
            return;
        }
        self.held += frame.dt;
        if self.held < TOOLTIP_DELAY {
            return;
        }
        // Placed once, where the pointer was when it showed; laid out
        // again only if the control changes its text.
        match &self.shown {
            Some(t) if t.text == text => return,
            Some(_) => {}
            None => self.at = frame.pointer,
        }
        self.shown = Some(layout(owner, text, self.at, frame.viewport, render, theme));
    }

    pub fn draw(&self, render: &mut dyn RenderingServer, theme: &Theme) {
        let Some(t) = &self.shown else { return };
        let r = t.rect;
        let radius = theme.tooltip_radius;
        if radius > 0.0 {
            crate::draw_shadow(render, r, radius, theme.shadow);
            render.draw_rect_rounded(r, radius, theme.button_bg_normal);
            render.draw_rect_rounded_outline(r, radius, 1.0, theme.panel_border);
        } else {
            render.draw_rect(
                Rect::new(r.x + 2.0, r.y + 2.0, r.w, r.h),
                Color::new(0.0, 0.0, 0.0, 0.35),
            );
            render.draw_rect(r, theme.button_bg_normal);
            render.draw_rect_outline(r, 1.0, theme.panel_border);
        }
        for (i, line) in t.lines.iter().enumerate() {
            let y = r.y + PADDING.y + i as f32 * t.line_height + t.offset_y;
            render.draw_text(line, Vec2::new(r.x + PADDING.x, y), t.size, theme.text);
        }
    }
}

/// The text size a tooltip uses under `theme`: a step under the body
/// text, never under the captions'.
pub fn tooltip_text_size(theme: &Theme) -> f32 {
    (theme.font_size - 1.0).max(theme.font_size_small)
}

fn layout(
    owner: NodeId,
    text: &str,
    pointer: Vec2,
    viewport: Rect,
    render: &dyn RenderingServer,
    theme: &Theme,
) -> Tooltip {
    let size = tooltip_text_size(theme);
    let max_w = TOOLTIP_MAX_WIDTH.min(viewport.w - 2.0 * (EDGE + PADDING.x));
    let width = |s: &str| render.measure_line(None, s, size).width;
    let lines = wrap(text, max_w, width);
    let sample = render.measure_line(None, "Ag", size);
    let line_height = sample.height + LINE_GAP;
    let text_w = lines.iter().map(|l| width(l)).fold(0.0, f32::max);
    let w = text_w + 2.0 * PADDING.x;
    let h = lines.len() as f32 * line_height - LINE_GAP + 2.0 * PADDING.y;
    let right = viewport.x + viewport.w - EDGE;
    let bottom = viewport.y + viewport.h - EDGE;
    let mut x = pointer.x + FROM_POINTER.x;
    let mut y = pointer.y + FROM_POINTER.y;
    if x + w > right {
        x = right - w;
    }
    if y + h > bottom {
        // Above the pointer instead, so it does not cover what it names.
        y = pointer.y - h - EDGE;
    }
    x = x.max(viewport.x + EDGE);
    y = y.max(viewport.y + EDGE);
    Tooltip {
        owner,
        text: text.to_string(),
        lines,
        rect: Rect::new(x, y, w, h),
        size,
        line_height,
        offset_y: sample.offset_y,
    }
}

/// `text` cut into lines no wider than `max` (a word wider than that
/// keeps a line of its own). A line break in the text starts a new line.
fn wrap(text: &str, max: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
                continue;
            }
            let longer = format!("{line} {word}");
            if width(&longer) > max {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_servers::{MockRenderer, RecordedCall};

    fn drawn(theme: &Theme) -> Vec<RecordedCall> {
        let rect = Rect::new(10.0, 10.0, 80.0, 24.0);
        let state = TooltipState {
            shown: Some(Tooltip {
                owner: NodeId::default(),
                text: "Hi".into(),
                lines: vec!["Hi".into()],
                rect,
                size: 12.0,
                line_height: 14.0,
                offset_y: 10.0,
            }),
            ..TooltipState::default()
        };
        let mut r = MockRenderer::new();
        r.begin_frame(Rect::new(0.0, 0.0, 200.0, 200.0));
        state.draw(&mut r, theme);
        r.take_calls()
    }

    #[test]
    fn a_square_theme_draws_the_tooltip_as_before_and_a_rounded_one_softly() {
        let square = drawn(&Theme::dark());
        assert!(matches!(square[0], RecordedCall::DrawRect { .. }));
        assert!(matches!(square[1], RecordedCall::DrawRect { .. }));
        assert!(matches!(square[2], RecordedCall::DrawRectOutline { .. }));
        let mut t = Theme::dark();
        t.tooltip_radius = 8.0;
        let round = drawn(&t);
        assert!(matches!(round[0], RecordedCall::DrawRectSoft { .. }));
        assert!(matches!(round[1], RecordedCall::DrawRectSoft { .. }));
        assert!(matches!(
            round[2],
            RecordedCall::DrawRectRounded {
                radius: 8.0,
                thickness: None,
                ..
            }
        ));
        assert!(matches!(
            round[3],
            RecordedCall::DrawRectRounded {
                radius: 8.0,
                thickness: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn text_wraps_at_the_width_and_at_line_breaks() {
        let width = |s: &str| s.chars().count() as f32 * 10.0;
        let lines = wrap("one two three four\nfive", 100.0, width);
        assert_eq!(lines, ["one two", "three four", "five"]);
        let lines = wrap("unbreakablewordhere ok", 100.0, width);
        assert_eq!(lines, ["unbreakablewordhere", "ok"]);
        assert_eq!(wrap("", 100.0, width), [""]);
    }
}
