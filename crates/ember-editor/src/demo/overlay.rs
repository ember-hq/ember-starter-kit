//! What a demo draws over the editor: the pointer gliding to each
//! target, a ripple where it clicks, a key chip for each key pressed
//! (`⌘ S`), the caption of `demo.say`, a badge (paused, speed) and the
//! dialog that asks before the demo types in the Shell.
//!
//! Drawn in the editor's palette (dark or light), over everything, by
//! [`super::tap::Tap`] at the end of each frame. Plain data: the player
//! fills an [`Overlay`] each frame; [`draw`] paints it and notes where
//! the dialog's buttons are.

use crate::app::style::{self, space};
use ember_core::Color;
use ember_core::math::Rect;
use ember_servers::{Camera2d, RenderingServer};
use glam::Vec2;

/// Above the editor's popups and tooltips.
const OVERLAY_Z: f32 = 1.0e6;
const CAPTION_SIZE: f32 = 15.0;
const CAPTION_MAX_W: f32 = 620.0;
const CHIP_SIZE: f32 = 16.0;
const BADGE_SIZE: f32 = 12.0;
/// Between the caption and the window's bottom (above the status bar),
/// or its top (under the top bar).
const CAPTION_BOTTOM: f32 = 104.0;
const CAPTION_TOP: f32 = 64.0;

/// How a caption reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Plain,
    /// The demo stopped on an error.
    Error,
    /// The demo ended, or a step was skipped.
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Caption {
    pub text: String,
    /// 0 hidden … 1 shown.
    pub alpha: f32,
    /// At the top of the window instead of the bottom (the pointer is
    /// working near the bottom).
    pub top: bool,
    pub tone: Tone,
}

/// The dialog shown before a demo that types in the Shell.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dialog {
    pub title: String,
    pub body: String,
    /// Shown as typed, one a line.
    pub commands: Vec<String>,
    /// The buttons, left to right: (label, main action).
    pub buttons: Vec<(String, bool)>,
    /// The button the real pointer is over.
    pub hovered: Option<usize>,
}

/// One frame of the overlay.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlay {
    /// The drawn pointer's tip.
    pub pointer: Option<Vec2>,
    /// A button is held: the pointer draws a little smaller.
    pub pressed: bool,
    /// Click ripples: where, and how far along (0 … 1).
    pub ripples: Vec<(Vec2, f32)>,
    /// The key chip and its alpha.
    pub chip: Option<(String, f32)>,
    pub caption: Option<Caption>,
    /// A small chip at the top right: "Paused", "Speed 2×".
    pub badge: Option<(String, f32)>,
    pub dialog: Option<Dialog>,
    /// Where [`draw`] put the dialog's buttons, for the real pointer.
    pub dialog_buttons: Vec<Rect>,
}

impl Overlay {
    /// Anything to draw.
    pub fn shows(&self) -> bool {
        self.pointer.is_some()
            || !self.ripples.is_empty()
            || self.chip.is_some()
            || self.caption.is_some()
            || self.badge.is_some()
            || self.dialog.is_some()
    }

    /// Where the caption would sit, for a frame `viewport` wide: the
    /// player keeps the pointer's work out from under it.
    pub fn caption_band(viewport: Rect, top: bool) -> Rect {
        let h = 64.0;
        let w = CAPTION_MAX_W + 2.0 * space::LG;
        let x = viewport.x + (viewport.w - w) * 0.5;
        if top {
            Rect::new(x, viewport.y + CAPTION_TOP, w, h)
        } else {
            Rect::new(x, viewport.y + viewport.h - CAPTION_BOTTOM - h, w, h)
        }
    }
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a.clamp(0.0, 1.0))
}

/// Paint `o` over the frame on `r`, with no camera, clip or transform
/// left from the editor.
pub fn draw<R: RenderingServer + ?Sized>(r: &mut R, o: &mut Overlay) {
    for _ in 0..64 {
        if r.clip_rect().is_none() {
            break;
        }
        r.pop_clip_rect();
    }
    for _ in 0..64 {
        if r.transform() == glam::Affine2::IDENTITY {
            break;
        }
        r.pop_transform();
    }
    r.set_camera(Camera2d::IDENTITY);
    r.set_z(OVERLAY_Z);
    let vp = r.viewport();
    let (strong, mono) = crate::font::ui_fonts();
    let p = style::palette();
    o.dialog_buttons.clear();

    if let Some((text, alpha)) = &o.badge {
        badge(r, vp, text, *alpha, strong);
    }
    if let Some(c) = &o.caption
        && c.alpha > 0.01
    {
        let band = caption(r, vp, c);
        if let Some((text, alpha)) = &o.chip {
            let above = band.map_or(
                if c.top {
                    vp.y + CAPTION_TOP
                } else {
                    vp.y + vp.h - CAPTION_BOTTOM
                },
                |b| {
                    if c.top {
                        b.y + b.h + space::SM
                    } else {
                        b.y - space::SM
                    }
                },
            );
            chip(r, vp, text, *alpha, strong, above, c.top);
        }
    } else if let Some((text, alpha)) = &o.chip {
        chip(
            r,
            vp,
            text,
            *alpha,
            strong,
            vp.y + vp.h - CAPTION_BOTTOM,
            false,
        );
    }
    for &(at, t) in &o.ripples {
        let t = t.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t) * (1.0 - t);
        r.draw_circle(
            at,
            4.0 + 10.0 * ease,
            with_alpha(p.accent, 0.25 * (1.0 - t)),
        );
        r.draw_circle_outline(
            at,
            6.0 + 20.0 * ease,
            2.5 * (1.0 - t) + 0.5,
            with_alpha(p.accent, 0.9 * (1.0 - t)),
        );
    }
    if let Some(dialog) = &o.dialog {
        o.dialog_buttons = draw_dialog(r, vp, dialog, strong, mono);
    }
    if let Some(at) = o.pointer {
        pointer(r, at, o.pressed);
    }
}

/// The arrow, tip at `(0, 0)`, pointing up and left.
const ARROW: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.0, 17.0),
    (4.3, 13.0),
    (7.3, 19.8),
    (9.9, 18.7),
    (6.9, 12.0),
    (12.4, 12.0),
];
/// [`ARROW`] in triangles (indices).
const ARROW_FILL: [[usize; 3]; 5] = [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]];

fn pointer<R: RenderingServer + ?Sized>(r: &mut R, tip: Vec2, pressed: bool) {
    let p = style::palette();
    let scale = if pressed { 0.88 } else { 1.0 };
    let at = |i: usize, by: Vec2| tip + by + Vec2::new(ARROW[i].0, ARROW[i].1) * scale;
    // A soft glow of the accent, so the pointer reads on any panel and
    // in a small recording.
    r.draw_circle(tip, 15.0, with_alpha(p.accent, 0.16));
    let shadow = Color::new(0.0, 0.0, 0.0, 0.28);
    for t in ARROW_FILL {
        let off = Vec2::new(1.0, 2.0);
        r.draw_triangle(at(t[0], off), at(t[1], off), at(t[2], off), shadow);
    }
    let edge = Color::new(0.07, 0.07, 0.08, 1.0);
    let fill = Color::new(1.0, 1.0, 1.0, 1.0);
    // The edge: the arrow's outline as thick lines with round joins.
    for i in 0..ARROW.len() {
        let (a, b) = (at(i, Vec2::ZERO), at((i + 1) % ARROW.len(), Vec2::ZERO));
        r.draw_line(a, b, 3.0, edge);
        r.draw_circle(a, 1.5, edge);
    }
    for t in ARROW_FILL {
        r.draw_triangle(
            at(t[0], Vec2::ZERO),
            at(t[1], Vec2::ZERO),
            at(t[2], Vec2::ZERO),
            fill,
        );
    }
}

/// `text` cut into lines no wider than `max` at `size`.
fn wrap<R: RenderingServer + ?Sized>(
    r: &R,
    text: &str,
    size: f32,
    max: f32,
    font: Option<ember_servers::FontId>,
) -> Vec<String> {
    let width = |s: &str| r.measure_line(font, s, size).width;
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let next = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&next) > max && !line.is_empty() {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = next;
            }
        }
        lines.push(line);
    }
    lines
}

fn text_at<R: RenderingServer + ?Sized>(
    r: &mut R,
    font: Option<ember_servers::FontId>,
    text: &str,
    pos: Vec2,
    size: f32,
    color: Color,
) {
    match font {
        Some(f) => r.draw_text_with_font(f, text, pos, size, color),
        None => r.draw_text(text, pos, size, color),
    }
}

/// A raised card: soft shadow, fill, edge.
fn card<R: RenderingServer + ?Sized>(r: &mut R, rect: Rect, radius: f32, alpha: f32) {
    let p = style::palette();
    r.draw_rect_soft(
        Rect::new(rect.x, rect.y + 3.0, rect.w, rect.h),
        radius,
        14.0,
        with_alpha(p.shadow, alpha),
    );
    r.draw_rect_rounded(rect, radius, with_alpha(p.raised, alpha));
    r.draw_rect_rounded_outline(rect, radius, 1.0, with_alpha(p.raised_border, alpha));
}

/// The caption bar; its rect.
fn caption<R: RenderingServer + ?Sized>(r: &mut R, vp: Rect, c: &Caption) -> Option<Rect> {
    let p = style::palette();
    let max = CAPTION_MAX_W.min(vp.w - 4.0 * space::XL).max(120.0);
    let lines = wrap(r, &c.text, CAPTION_SIZE, max, None);
    let line_h = CAPTION_SIZE * 1.45;
    let widest = lines
        .iter()
        .map(|l| r.measure_line(None, l, CAPTION_SIZE).width)
        .fold(0.0_f32, f32::max);
    let (pad_x, pad_y) = (space::LG + space::XS, space::MD);
    let w = widest + 2.0 * pad_x;
    let h = lines.len() as f32 * line_h + 2.0 * pad_y - (line_h - CAPTION_SIZE);
    let x = vp.x + (vp.w - w) * 0.5;
    let y = if c.top {
        vp.y + CAPTION_TOP
    } else {
        vp.y + vp.h - CAPTION_BOTTOM - h
    };
    let rect = Rect::new(x, y, w, h);
    let a = c.alpha;
    card(r, rect, p.radius_popup, a);
    let mark = match c.tone {
        Tone::Plain => p.accent,
        Tone::Error => p.error,
        Tone::Quiet => p.text_muted,
    };
    r.draw_rect_rounded(
        Rect::new(x + space::SM, y + pad_y - 1.0, 3.0, h - 2.0 * pad_y + 2.0),
        1.5,
        with_alpha(mark, a),
    );
    let color = match c.tone {
        Tone::Error => p.error,
        _ => p.text_strong,
    };
    let metrics = r.measure_line(None, "Mg", CAPTION_SIZE);
    for (i, line) in lines.iter().enumerate() {
        let base = y + pad_y + metrics.offset_y.max(CAPTION_SIZE * 0.8) + i as f32 * line_h;
        r.draw_text(
            line,
            Vec2::new(x + pad_x, base),
            CAPTION_SIZE,
            with_alpha(color, a),
        );
    }
    Some(rect)
}

/// The key chip, centred, its bottom (or top, `below`) at `edge`.
fn chip<R: RenderingServer + ?Sized>(
    r: &mut R,
    vp: Rect,
    text: &str,
    alpha: f32,
    font: Option<ember_servers::FontId>,
    edge: f32,
    below: bool,
) {
    if alpha <= 0.01 {
        return;
    }
    let p = style::palette();
    let m = r.measure_line(font, text, CHIP_SIZE);
    let (pad_x, h) = (space::MD, CHIP_SIZE + 2.0 * space::SM + 2.0);
    let w = m.width + 2.0 * pad_x;
    let x = vp.x + (vp.w - w) * 0.5;
    let y = if below { edge } else { edge - h };
    let rect = Rect::new(x, y, w, h);
    r.draw_rect_soft(
        Rect::new(x, y + 2.0, w, h),
        p.radius_field,
        10.0,
        with_alpha(p.shadow, alpha),
    );
    // A key cap: a darker lip under the face.
    r.draw_rect_rounded(rect, p.radius_field, with_alpha(p.raised_border, alpha));
    r.draw_rect_rounded(
        Rect::new(x, y, w, h - 2.5),
        p.radius_field,
        with_alpha(p.button, alpha),
    );
    r.draw_rect_rounded_outline(
        Rect::new(x, y, w, h - 2.5),
        p.radius_field,
        1.0,
        with_alpha(p.raised_border, alpha),
    );
    let base = y + (h - 2.5 - m.height) * 0.5 + m.offset_y;
    text_at(
        r,
        font,
        text,
        Vec2::new(x + pad_x, base),
        CHIP_SIZE,
        with_alpha(p.text_strong, alpha),
    );
}

fn badge<R: RenderingServer + ?Sized>(
    r: &mut R,
    vp: Rect,
    text: &str,
    alpha: f32,
    font: Option<ember_servers::FontId>,
) {
    if alpha <= 0.01 {
        return;
    }
    let p = style::palette();
    let m = r.measure_line(font, text, BADGE_SIZE);
    let (pad_x, h) = (space::SM + space::XS, BADGE_SIZE + 2.0 * space::SM);
    let w = m.width + 2.0 * pad_x + space::MD;
    let rect = Rect::new(vp.x + vp.w - w - space::LG, vp.y + CAPTION_TOP, w, h);
    card(r, rect, h * 0.5, alpha);
    r.draw_circle(
        Vec2::new(rect.x + pad_x + 3.0, rect.y + h * 0.5),
        3.5,
        with_alpha(p.accent, alpha),
    );
    let base = rect.y + (h - m.height) * 0.5 + m.offset_y;
    text_at(
        r,
        font,
        text,
        Vec2::new(rect.x + pad_x + space::MD, base),
        BADGE_SIZE,
        with_alpha(p.text, alpha),
    );
}

/// The Shell dialog over a scrim; its buttons' rects.
fn draw_dialog<R: RenderingServer + ?Sized>(
    r: &mut R,
    vp: Rect,
    d: &Dialog,
    strong: Option<ember_servers::FontId>,
    mono: Option<ember_servers::FontId>,
) -> Vec<Rect> {
    let p = style::palette();
    r.draw_rect(vp, p.overlay);
    let pad = space::XL;
    let w = 540.0_f32.min(vp.w - 2.0 * space::XL);
    let inner = w - 2.0 * pad;
    let (title_size, body_size, cmd_size) = (17.0, 14.0, 13.0);
    let body = wrap(r, &d.body, body_size, inner, None);
    let body_h = body.len() as f32 * body_size * 1.5;
    let cmd_line = cmd_size * 1.6;
    let shown = d.commands.len().min(10);
    let cmds_h = shown as f32 * cmd_line + 2.0 * space::MD;
    let button_h = 30.0;
    let h = pad
        + title_size * 1.4
        + space::SM
        + body_h
        + space::MD
        + cmds_h
        + space::XL
        + button_h
        + pad;
    let rect = Rect::new(vp.x + (vp.w - w) * 0.5, vp.y + (vp.h - h) * 0.5, w, h);
    card(r, rect, p.radius_popup, 1.0);
    let mut y = rect.y + pad + title_size;
    text_at(
        r,
        strong,
        &d.title,
        Vec2::new(rect.x + pad, y),
        title_size,
        p.text_strong,
    );
    y += title_size * 0.4 + space::SM;
    for line in &body {
        y += body_size * 1.5;
        r.draw_text(
            line,
            Vec2::new(rect.x + pad, y - body_size * 0.35),
            body_size,
            p.text_secondary,
        );
    }
    y += space::MD;
    let box_rect = Rect::new(rect.x + pad, y, inner, cmds_h);
    r.draw_rect_rounded(box_rect, p.radius_field, p.field);
    r.draw_rect_rounded_outline(box_rect, p.radius_field, 1.0, p.field_border);
    let mut cy = y + space::MD;
    for (i, cmd) in d.commands.iter().take(shown).enumerate() {
        cy += cmd_line;
        let text = if i == 9 && d.commands.len() > 10 {
            format!("… and {} more", d.commands.len() - 9)
        } else {
            format!("$ {cmd}")
        };
        text_at(
            r,
            mono,
            &text,
            Vec2::new(box_rect.x + space::MD, cy - cmd_size * 0.45),
            cmd_size,
            p.text,
        );
    }
    // Buttons, right-aligned, the main one last.
    let mut rects = Vec::new();
    let mut x = rect.x + rect.w - pad;
    let by = rect.y + rect.h - pad - button_h;
    let mut laid: Vec<(usize, Rect)> = Vec::new();
    for (i, (label, _)) in d.buttons.iter().enumerate().rev() {
        let bw = r.measure_line(strong, label, 14.0).width + 2.0 * space::LG;
        x -= bw;
        laid.push((i, Rect::new(x, by, bw, button_h)));
        x -= space::SM;
    }
    laid.sort_by_key(|(i, _)| *i);
    for (i, b) in laid {
        let (label, main) = &d.buttons[i];
        let hovered = d.hovered == Some(i);
        let (fill, text) = if *main {
            (
                if hovered { p.accent_hover } else { p.accent },
                p.accent_text,
            )
        } else {
            (if hovered { p.button_hover } else { p.button }, p.text)
        };
        r.draw_rect_rounded(b, p.radius_field, fill);
        if !*main {
            r.draw_rect_rounded_outline(b, p.radius_field, 1.0, p.raised_border);
        }
        let m = r.measure_line(strong, label, 14.0);
        let base = b.y + (b.h - m.height) * 0.5 + m.offset_y;
        text_at(
            r,
            strong,
            label,
            Vec2::new(b.x + (b.w - m.width) * 0.5, base),
            14.0,
            text,
        );
        rects.push(b);
    }
    rects
}
