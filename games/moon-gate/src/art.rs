//! Moon Gate's look: procedural ink-wash, drawn in code with
//! no image files (decided 2026-12-05, plan open question 2).
//!
//! Two kinds of art:
//! - **Textures painted pixel by pixel** into an [`Image`] and uploaded
//!   once ([`Kit::new`]): the board atlas (floor paper, ink walls, paper
//!   bridge, hole), the spirit's idle frames and the lantern flame's
//!   flicker frames. The frames are [`SpriteFrames`] played by
//!   [`AnimatedSprite`]s (ADR-057); the atlas is the board `TileMap`'s
//!   tile set (ADR-053). Noise is periodic, so walls and floor tile
//!   without seams.
//! - **Vector strokes** on the `RenderingServer`: the night backdrop
//!   (sky, moon, mist, far hills), the board's shadow, and the pieces'
//!   bodies (lantern paper and ribs, gate ring, stones, pools).
//!
//! Without a texture (a renderer that cannot make one) the board falls
//! back to the tile set's colours and the sprites to vector shapes.

use crate::sound::SoundBank;
use ember::core::Image;
use ember::prelude::*;
use ember::scene::{AnimatedSprite, SpriteClip, SpriteFrames, Tile, TileSet};
use ember::servers::RenderingServer;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

// --- Palette ---------------------------------------------------------------

pub const INK: Color = Color::new(0.07, 0.07, 0.1, 1.0);
pub const INK_SOFT: Color = Color::new(0.16, 0.16, 0.21, 1.0);
pub const PAPER: Color = Color::new(0.93, 0.9, 0.82, 1.0);
pub const PAPER_DIM: Color = Color::new(0.8, 0.76, 0.66, 1.0);
pub const GLOW: Color = Color::new(1.0, 0.74, 0.34, 1.0);
pub const LACQUER: Color = Color::new(0.86, 0.3, 0.16, 1.0);
pub const EMBER: Color = Color::new(0.36, 0.14, 0.12, 1.0);
pub const MOON: Color = Color::new(0.96, 0.93, 0.8, 1.0);
pub const SKY_TOP: Color = Color::new(0.06, 0.07, 0.12, 1.0);
pub const SKY_LOW: Color = Color::new(0.15, 0.15, 0.21, 1.0);
pub const STONE: Color = Color::new(0.33, 0.33, 0.36, 1.0);
pub const MOSS: Color = Color::new(0.36, 0.46, 0.3, 1.0);

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a.clamp(0.0, 1.0))
}

/// Stable pseudo-random value in `[0, 1)` (Pagoda's hash).
pub fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x & 0xFFFF) as f32 / 65_536.0
}

fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    hash01((x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ seed)
}

/// Value noise on a lattice of `period × period` cells over the unit
/// square, wrapping: `noise(0, y) == noise(1, y)`, so a tile repeats
/// without a seam.
fn periodic_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |dx: i32, dy: i32| {
        hash2(
            (x0 + dx).rem_euclid(period),
            (y0 + dy).rem_euclid(period),
            seed,
        )
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * s(fx);
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * s(fx);
    top + (bottom - top) * s(fy)
}

/// Three octaves of [`periodic_noise`], in `[0, 1]`.
fn fbm(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    (periodic_noise(u, v, period, seed) * 0.57
        + periodic_noise(u, v, period * 2, seed ^ 0xA5A5) * 0.29
        + periodic_noise(u, v, period * 4, seed ^ 0x5A5A) * 0.14)
        .clamp(0.0, 1.0)
}

// --- Textures --------------------------------------------------------------

/// Board atlas tile size in pixels (= the board's cell size).
pub const TILE_PX: u32 = 48;
/// Spirit frame size and frame count.
pub const SPIRIT_PX: u32 = 48;
pub const SPIRIT_FRAMES: u32 = 6;
/// Flame frame size and frame count.
pub const FLAME_W: u32 = 16;
pub const FLAME_H: u32 = 24;
pub const FLAME_FRAMES: u32 = 4;

/// The atlas column of each board symbol: floor, wall, bridge, hole.
pub const ATLAS: [(char, u32); 4] = [('.', 0), ('#', 1), ('=', 2), ('x', 3)];

/// Paints `w × h` pixels with `f(u, v)`, `u` and `v` in `[0, 1)`.
fn paint(image: &mut Image, x0: u32, w: u32, h: u32, f: impl Fn(f32, f32) -> Color) {
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            image.set_pixel(x0 + x, y, f(u, v));
        }
    }
}

/// The board atlas: one row of [`ATLAS`] tiles.
pub fn board_atlas() -> Image {
    let mut image = Image::new(TILE_PX * ATLAS.len() as u32, TILE_PX);
    paint(&mut image, 0, TILE_PX, TILE_PX, floor_pixel);
    paint(&mut image, TILE_PX, TILE_PX, TILE_PX, wall_pixel);
    paint(&mut image, TILE_PX * 2, TILE_PX, TILE_PX, bridge_pixel);
    paint(&mut image, TILE_PX * 3, TILE_PX, TILE_PX, hole_pixel);
    image
}

/// Rice paper: warm grain, faint fibres, a pale ink line where cells
/// meet (the courtyard's flagstones).
fn floor_pixel(u: f32, v: f32) -> Color {
    let grain = fbm(u, v, 4, 11);
    let fibre = periodic_noise(u, v * 0.25, 16, 29);
    let mut c = mix(PAPER_DIM, PAPER, 0.35 + 0.6 * grain);
    if fibre > 0.78 {
        c = mix(c, PAPER_DIM, (fibre - 0.78) * 2.0);
    }
    let edge = u.min(v).min(1.0 - u).min(1.0 - v);
    if edge < 0.03 {
        c = mix(c, INK_SOFT, 0.18);
    }
    c
}

/// Ink wall: dark ink dragged sideways with a dry brush, lighter where
/// the brush ran thin.
fn wall_pixel(u: f32, v: f32) -> Color {
    let drag = fbm(u, v * 3.0 % 1.0, 2, 41);
    let streak = periodic_noise(u, v, 12, 53);
    let wash = fbm(u, v, 2, 67);
    let mut c = mix(INK, INK_SOFT, 0.2 + 0.7 * wash);
    if streak * drag > 0.42 {
        c = mix(
            c,
            Color::new(0.3, 0.29, 0.34, 1.0),
            (streak * drag - 0.42) * 2.5,
        );
    }
    c
}

/// Paper bridge: four slats with ink seams and a rope across the ends.
fn bridge_pixel(u: f32, v: f32) -> Color {
    let grain = fbm(u, v, 4, 83);
    let slat = (u * 4.0).fract();
    let mut c = mix(Color::new(0.82, 0.72, 0.52, 1.0), PAPER, 0.3 + 0.5 * grain);
    if !(0.06..=0.94).contains(&slat) {
        c = mix(c, INK, 0.65);
    }
    if (0.12..0.17).contains(&v) || (0.83..0.88).contains(&v) {
        c = mix(c, Color::new(0.42, 0.3, 0.2, 1.0), 0.8);
    }
    c
}

/// A hole torn in the paper: deep ink with a ragged pale rim.
fn hole_pixel(u: f32, v: f32) -> Color {
    let (dx, dy) = (u - 0.5, v - 0.5);
    let r = (dx * dx + dy * dy).sqrt();
    let rag = 0.36 + 0.08 * periodic_noise(dy.atan2(dx) / TAU + 0.5, 0.5, 9, 97);
    if r < rag {
        mix(Color::new(0.02, 0.02, 0.04, 1.0), INK, r / rag)
    } else if r < rag + 0.05 {
        PAPER_DIM
    } else {
        floor_pixel(u, v)
    }
}

/// The spirit's idle frames, one row: a glowing paper body with a flame
/// core and two ink eyes, bobbing and flickering over [`SPIRIT_FRAMES`].
pub fn spirit_sheet() -> Image {
    let s = SPIRIT_PX;
    let mut image = Image::new(s * SPIRIT_FRAMES, s);
    for f in 0..SPIRIT_FRAMES {
        let phase = f as f32 / SPIRIT_FRAMES as f32 * TAU;
        let bob = phase.sin() * 0.025;
        let flick = 0.5 + 0.5 * (phase * 2.0 + 0.7).sin();
        paint(&mut image, f * s, s, s, |u, v| {
            spirit_pixel(u, v + bob, flick, phase)
        });
    }
    image
}

fn spirit_pixel(u: f32, v: f32, flick: f32, phase: f32) -> Color {
    let (dx, dy) = (u - 0.5, v - 0.54);
    // The body: a paper ball, a touch taller than wide.
    let body = (dx * dx / 0.29_f32.powi(2) + dy * dy / 0.31_f32.powi(2)).sqrt();
    // The wisp on top: a flame tip that sways.
    let sway = 0.03 * phase.cos();
    let (wx, wy) = (u - 0.5 - sway * (0.3 - v).max(0.0) * 6.0, v - 0.2);
    let wisp = (wx * wx / 0.06_f32.powi(2) + wy * wy / 0.14_f32.powi(2)).sqrt();
    let mut c = Color::new(0.0, 0.0, 0.0, 0.0);
    if wisp < 1.0 && v < 0.3 {
        let heat = 1.0 - wisp;
        c = alpha(mix(LACQUER, GLOW, heat), (heat * 2.0).min(1.0));
    }
    if body < 1.0 {
        let core = (1.0 - body).powf(1.4);
        let paper = mix(PAPER_DIM, Color::new(1.0, 0.97, 0.88, 1.0), core);
        c = mix(paper, GLOW, core * (0.55 + 0.3 * flick));
        // A ragged ink rim, as if brushed.
        if body > 0.9 + 0.05 * hash2((u * 40.0) as i32, (v * 40.0) as i32, 7) {
            c = mix(c, INK_SOFT, 0.55);
        }
        // Eyes.
        for ex in [-0.09, 0.09] {
            let (ex, ey) = (dx - ex, dy + 0.02);
            if ex * ex + ey * ey < 0.028_f32.powi(2) {
                c = INK;
            }
        }
    }
    c
}

/// The lantern flame's flicker frames, one row.
pub fn flame_sheet() -> Image {
    let mut image = Image::new(FLAME_W * FLAME_FRAMES, FLAME_H);
    for f in 0..FLAME_FRAMES {
        let t = f as f32 / FLAME_FRAMES as f32 * TAU;
        let height = 0.75 + 0.15 * (t * 1.0).sin();
        let lean = 0.08 * (t + 1.2).sin();
        paint(&mut image, f * FLAME_W, FLAME_W, FLAME_H, |u, v| {
            flame_pixel(u, v, height, lean)
        });
    }
    image
}

fn flame_pixel(u: f32, v: f32, height: f32, lean: f32) -> Color {
    // A teardrop: round at the bottom, pointed at the top.
    let base = 0.7;
    let y = (base - v) / height; // 0 at the base, 1 at the tip
    if !(-0.35..=1.0).contains(&y) {
        return Color::new(0.0, 0.0, 0.0, 0.0);
    }
    let width = if y < 0.0 {
        0.4 * (1.0 - (y / 0.35).powi(2)).max(0.0).sqrt()
    } else {
        0.4 * (1.0 - y).powf(1.3)
    };
    let x = u - 0.5 - lean * y.max(0.0);
    let d = x.abs() / width.max(1e-3);
    if d >= 1.0 {
        return Color::new(0.0, 0.0, 0.0, 0.0);
    }
    let heat = (1.0 - d) * (1.0 - y.max(0.0) * 0.6);
    let c = mix(LACQUER, Color::new(1.0, 0.95, 0.75, 1.0), heat);
    alpha(c, (1.0 - d).powf(0.6))
}

// --- The kit ---------------------------------------------------------------

/// Everything made in code and uploaded once per game: the board's tile
/// set, the sprite frames and the sounds. A level hands it on to the next
/// (scene change), so nothing is made twice.
#[derive(Debug, Clone)]
pub struct Kit {
    /// The board's tile set: [`board_atlas`] when it uploaded, else the
    /// `.etileset` colours.
    pub tiles: Arc<TileSet>,
    /// The spirit: clip `idle` (looping).
    pub spirit: Arc<SpriteFrames>,
    /// A lantern's flame: clip `flicker` (looping).
    pub flame: Arc<SpriteFrames>,
    pub sounds: SoundBank,
}

impl Kit {
    /// Paint and upload the textures; `sounds` are already loaded
    /// ([`SoundBank::load`]). `colours` is the tile set from
    /// `courtyard.etileset`, kept if the atlas cannot be uploaded.
    pub fn new(colours: &TileSet, rendering: &mut dyn RenderingServer, sounds: SoundBank) -> Self {
        let mut upload = |image: Image| rendering.create_texture(&image).ok();

        let mut tiles = TileSet::new();
        tiles.tile_size = Vec2::splat(TILE_PX as f32);
        match upload(board_atlas()) {
            Some(id) => {
                for (symbol, col) in ATLAS {
                    let name = colours.tile(symbol).map_or("", |t| t.name.as_str());
                    tiles = tiles.with_tile(Tile::atlas(symbol, name, col, 0));
                }
                tiles = tiles.with_texture_id(id);
            }
            None => tiles = colours.clone(),
        }

        let mut spirit = SpriteFrames::new()
            .with_frame_size(Vec2::splat(SPIRIT_PX as f32))
            .with_clip(SpriteClip::new(
                "idle",
                (0..SPIRIT_FRAMES).collect::<Vec<_>>(),
                7.0,
            ));
        spirit.columns = SPIRIT_FRAMES;
        if let Some(id) = upload(spirit_sheet()) {
            spirit = spirit.with_texture_id(id);
        }

        let mut flame = SpriteFrames::new()
            .with_frame_size(Vec2::new(FLAME_W as f32, FLAME_H as f32))
            .with_clip(SpriteClip::new(
                "flicker",
                (0..FLAME_FRAMES).collect::<Vec<_>>(),
                9.0,
            ));
        flame.columns = FLAME_FRAMES;
        if let Some(id) = upload(flame_sheet()) {
            flame = flame.with_texture_id(id);
        }

        Self {
            tiles: Arc::new(tiles),
            spirit: Arc::new(spirit),
            flame: Arc::new(flame),
            sounds,
        }
    }

    /// A playing sprite of `frames` on `clip`, started at `frame`.
    pub fn sprite(frames: &Arc<SpriteFrames>, clip: &str, frame: usize) -> AnimatedSprite {
        let mut s = AnimatedSprite::new(frames.clone()).playing(clip);
        s.set_frame(frame);
        s
    }
}

/// Draw `sprite` centred on `center`, `size` world units wide (a copy,
/// so `draw(&self)` can place it). `false` when it has no texture: the
/// caller draws its vector fallback.
pub fn draw_sprite(
    ctx: &mut DrawContext,
    sprite: Option<&AnimatedSprite>,
    center: Vec2,
    size: f32,
) -> bool {
    let Some(sprite) = sprite else { return false };
    let Some(frames) = sprite.frames() else {
        return false;
    };
    if frames.texture_id.is_none() || frames.frame_size.x <= 0.0 {
        return false;
    }
    let mut s = sprite.clone();
    let scale = size / frames.frame_size.x;
    s.transform.scale = Vec2::splat(scale);
    s.transform.position = center - frames.frame_size * scale / 2.0;
    // The tree pushes a node's transform (ADR-064); this copy is in none.
    ctx.render().push_transform(s.transform.to_affine());
    Node::draw(&s, ctx);
    ctx.render().pop_transform();
    true
}

// --- Vector strokes --------------------------------------------------------

/// The night behind the courtyard: an ink sky, stars, the moon with a
/// cloud across it, mist and two ridges of far hills. `board` is the
/// board's rectangle, which gets a soft shadow and an ink mount.
pub fn draw_backdrop(r: &mut dyn RenderingServer, canvas: Vec2, board: Option<Rect>, time: f32) {
    const BANDS: usize = 24;
    let band = canvas.y / BANDS as f32;
    for i in 0..BANDS {
        let t = i as f32 / (BANDS - 1) as f32;
        r.draw_rect(
            Rect::new(0.0, i as f32 * band, canvas.x, band + 1.0),
            mix(SKY_TOP, SKY_LOW, t),
        );
    }
    for i in 0..36u32 {
        let p = Vec2::new(
            hash01(i * 2 + 1) * canvas.x,
            hash01(i * 2 + 2) * canvas.y * 0.8,
        );
        let twinkle = 0.6 + 0.4 * (time * 1.3 + hash01(i + 900) * TAU).sin();
        let a = (0.15 + hash01(i + 300) * 0.4) * twinkle;
        r.draw_circle(p, 0.6 + hash01(i + 500) * 0.9, alpha(MOON, a));
    }
    // The moon, upper right, with a halo and a drifting ink cloud.
    let moon = Vec2::new(canvas.x * 0.86, canvas.y * 0.1);
    for i in 0..10 {
        let k = i as f32 / 9.0;
        r.draw_circle(moon, 26.0 + k * 60.0, alpha(MOON, 0.018 * (1.0 - k)));
    }
    r.draw_circle(moon, 24.0, alpha(MOON, 0.92));
    r.draw_circle(moon + Vec2::new(-7.0, 5.0), 5.0, alpha(PAPER_DIM, 0.5));
    let drift = (time * 3.0).rem_euclid(canvas.x + 200.0) - 100.0;
    for i in 0..6 {
        let k = i as f32 / 5.0;
        let fade = 1.0 - (2.0 * k - 1.0).abs();
        r.draw_rect(
            Rect::new(
                drift - 70.0 * fade,
                moon.y + 4.0 + k * 14.0,
                140.0 * fade,
                3.0,
            ),
            alpha(INK, 0.25 * fade),
        );
    }
    // Far hills and mist.
    ridge(
        r,
        canvas,
        canvas.y * 0.78,
        90.0,
        alpha(INK_SOFT, 0.85),
        0xB10C,
    );
    mist(r, canvas.x, canvas.y * 0.8, 40.0, 0.06);
    ridge(r, canvas, canvas.y * 0.95, 70.0, alpha(INK, 0.95), 0x7EA2);
    mist(r, canvas.x, canvas.y * 0.94, 30.0, 0.05);

    if let Some(b) = board {
        // A soft shadow under the board, then an ink mount around it.
        for i in 0..6 {
            let g = 3.0 + i as f32 * 3.0;
            r.draw_rect(
                Rect::new(b.x - g + 6.0, b.y - g + 8.0, b.w + 2.0 * g, b.h + 2.0 * g),
                alpha(INK, 0.06),
            );
        }
        r.draw_rect(Rect::new(b.x - 6.0, b.y - 6.0, b.w + 12.0, b.h + 12.0), INK);
        r.draw_rect_outline(
            Rect::new(b.x - 4.0, b.y - 4.0, b.w + 8.0, b.h + 8.0),
            1.5,
            alpha(PAPER_DIM, 0.35),
        );
    }
}

fn ridge(r: &mut dyn RenderingServer, canvas: Vec2, base: f32, peak: f32, c: Color, seed: u32) {
    let mut x = -100.0;
    let mut i = 0;
    while x < canvas.x + 100.0 {
        let h = peak * (0.35 + 0.65 * hash01(seed + i));
        let left = 50.0 + 60.0 * hash01(seed + i + 31);
        let right = 50.0 + 60.0 * hash01(seed + i + 67);
        r.draw_triangle(
            Vec2::new(x - left, base),
            Vec2::new(x + right, base),
            Vec2::new(x, base - h),
            c,
        );
        x += 60.0 + 70.0 * hash01(seed + i + 151);
        i += 1;
    }
    r.draw_rect(Rect::new(0.0, base, canvas.x, canvas.y - base), c);
}

fn mist(r: &mut dyn RenderingServer, width: f32, y: f32, height: f32, strength: f32) {
    let steps = 8;
    let h = height / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let fade = 1.0 - (2.0 * t - 1.0).abs();
        r.draw_rect(
            Rect::new(0.0, y - height / 2.0 + i as f32 * h, width, h + 1.0),
            Color::new(0.7, 0.76, 0.82, strength * fade),
        );
    }
}

/// A soft ink shadow under a piece standing in the cell at `center`.
pub fn shadow(r: &mut dyn RenderingServer, center: Vec2, size: f32) {
    r.draw_ellipse(
        center + Vec2::new(0.0, size * 0.32),
        Vec2::new(size * 0.3, size * 0.08),
        0.0,
        alpha(INK, 0.28),
    );
}

/// Warm light rings around `center`, `strength` 0–1.
pub fn halo(r: &mut dyn RenderingServer, center: Vec2, radius: f32, strength: f32) {
    for i in 0..6 {
        let k = i as f32 / 5.0;
        r.draw_circle(
            center,
            radius * (0.4 + 0.6 * k),
            alpha(GLOW, 0.07 * strength * (1.0 - k * 0.6)),
        );
    }
}

/// A paper lantern hanging in its cell: cord, lacquer body with ink ribs,
/// caps and tassel. `glow` 0 (unlit) to 1 (lit).
pub fn lantern(r: &mut dyn RenderingServer, center: Vec2, size: f32, glow: f32) {
    let radii = Vec2::new(size * 0.27, size * 0.3);
    let top = center.y - radii.y;
    r.draw_line(
        Vec2::new(center.x, center.y - size * 0.5),
        Vec2::new(center.x, top),
        1.5,
        INK,
    );
    if glow > 0.0 {
        halo(r, center, size * 0.95, glow);
    }
    let body = mix(EMBER, LACQUER, glow);
    r.draw_ellipse(center, radii, 0.0, body);
    if glow > 0.0 {
        r.draw_ellipse(
            center,
            radii * 0.72,
            0.0,
            alpha(mix(LACQUER, GLOW, 0.6), 0.75 * glow),
        );
    }
    // Ribs: narrower ellipses traced in ink.
    for k in [0.35, 0.72] {
        r.draw_ellipse_outline(
            center,
            Vec2::new(radii.x * k, radii.y),
            0.0,
            1.0,
            alpha(INK, 0.5),
        );
    }
    r.draw_ellipse_outline(center, radii, 0.0, 1.5, INK);
    let cap = Vec2::new(size * 0.28, size * 0.07);
    for y in [top - cap.y * 0.4, center.y + radii.y - cap.y * 0.6] {
        r.draw_rect(Rect::new(center.x - cap.x / 2.0, y, cap.x, cap.y), INK);
    }
    let tassel = center.y + radii.y + cap.y * 0.4;
    r.draw_line(
        Vec2::new(center.x, tassel),
        Vec2::new(center.x, tassel + size * 0.12),
        2.0,
        mix(EMBER, LACQUER, 0.5),
    );
}

/// The moon gate: a round opening in an ink wall, closed by a dark
/// lattice; `open` 0–1 fills it with moonlight.
pub fn gate(r: &mut dyn RenderingServer, cell: Rect, open: f32) {
    let c = Vec2::new(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
    let s = cell.w;
    r.draw_rect(cell, INK);
    if open > 0.0 {
        for i in 0..5 {
            let k = i as f32 / 4.0;
            r.draw_circle(c, s * (0.5 + 0.5 * k), alpha(MOON, 0.06 * open * (1.0 - k)));
        }
    }
    r.draw_circle(c, s * 0.44, Color::new(0.5, 0.48, 0.46, 1.0));
    r.draw_circle(c, s * 0.38, Color::new(0.1, 0.1, 0.15, 1.0));
    // The lattice, faded out as the gate opens.
    let lattice = alpha(Color::new(0.36, 0.3, 0.26, 1.0), 1.0 - open);
    for k in [-0.5_f32, 0.0, 0.5] {
        let off = k * s * 0.38;
        let half = (s * 0.38).powi(2) - off * off;
        let half = half.max(0.0).sqrt();
        r.draw_line(
            Vec2::new(c.x + off, c.y - half),
            Vec2::new(c.x + off, c.y + half),
            1.5,
            lattice,
        );
        r.draw_line(
            Vec2::new(c.x - half, c.y + off),
            Vec2::new(c.x + half, c.y + off),
            1.5,
            lattice,
        );
    }
    if open > 0.0 {
        r.draw_circle(c, s * 0.38 * open, alpha(MOON, 0.95));
    }
    r.draw_circle_outline(c, s * 0.44, 2.0, INK_SOFT);
}

/// A garden rock in washes of grey ink, with a little moss.
pub fn stone(r: &mut dyn RenderingServer, center: Vec2, size: f32, seed: u32) {
    shadow(r, center, size);
    let lean = (hash01(seed) - 0.5) * 0.3;
    let radii = Vec2::new(size * 0.38, size * 0.33);
    r.draw_ellipse(center, radii, lean, STONE);
    r.draw_ellipse(
        center + Vec2::new(-size * 0.06, -size * 0.07),
        radii * 0.7,
        lean,
        mix(STONE, PAPER_DIM, 0.25),
    );
    r.draw_ellipse(
        center + Vec2::new(-size * 0.12, -size * 0.13),
        radii * 0.3,
        lean,
        mix(STONE, PAPER, 0.45),
    );
    r.draw_ellipse_outline(center, radii, lean, 1.5, INK);
    for i in 0..3 {
        let a = PI * (0.15 + 0.25 * hash01(seed + 10 + i));
        let p = center + Vec2::new(a.cos() * radii.x * 0.8, -a.sin() * radii.y * 0.8);
        r.draw_circle(p, size * 0.035, MOSS);
    }
}

/// An ink pool with rings rippling out (`time` in seconds).
pub fn pool(r: &mut dyn RenderingServer, center: Vec2, size: f32, time: f32) {
    let radii = Vec2::new(size * 0.42, size * 0.3);
    r.draw_ellipse(center, radii, 0.0, INK);
    r.draw_ellipse(center, radii * 0.6, 0.0, Color::new(0.12, 0.13, 0.2, 1.0));
    for i in 0..2 {
        let k = (time * 0.5 + i as f32 * 0.5).fract();
        r.draw_ellipse_outline(
            center,
            radii * (0.2 + 0.75 * k),
            0.0,
            1.0,
            alpha(MOON, 0.35 * (1.0 - k)),
        );
    }
}

/// The spirit drawn without its frames (no texture): a paper ball and
/// a glowing core.
pub fn spirit_fallback(r: &mut dyn RenderingServer, center: Vec2, size: f32) {
    r.draw_circle(center, size * 0.28, PAPER);
    r.draw_circle(center, size * 0.12, GLOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_wraps_so_tiles_have_no_seam() {
        for i in 0..20 {
            let v = i as f32 / 20.0;
            let a = periodic_noise(0.0, v, 4, 3);
            let b = periodic_noise(1.0, v, 4, 3);
            assert!((a - b).abs() < 1e-5, "row {v}");
            let a = fbm(v, 0.0, 2, 5);
            let b = fbm(v, 1.0, 2, 5);
            assert!((a - b).abs() < 1e-5, "column {v}");
        }
    }

    #[test]
    fn a_sprite_is_drawn_centred_where_it_is_asked() {
        use ember::servers::{MockRenderer, RecordedCall};
        let tiles = crate::scene::tile_set();
        let kit = Kit::new(&tiles, &mut MockRenderer::new(), SoundBank::default());
        let sprite = Kit::sprite(&kit.spirit, "idle", 0);

        let mut render = MockRenderer::new();
        render.begin_frame(Rect::new(0.0, 0.0, 200.0, 200.0));
        let at = Vec2::new(100.0, 60.0);
        assert!(draw_sprite(
            &mut DrawContext::new(&mut render),
            Some(&sprite),
            at,
            40.0
        ));
        let drawn = render.calls().iter().find_map(|c| match c {
            RecordedCall::DrawSprite { dst, .. } => Some(*dst),
            _ => None,
        });
        assert_eq!(drawn, Some(Rect::new(80.0, 40.0, 40.0, 40.0)));
    }

    #[test]
    fn hash_is_in_range() {
        for n in 0..1000 {
            let h = hash01(n);
            assert!((0.0..1.0).contains(&h));
        }
    }

    #[test]
    fn the_sheets_have_their_frames() {
        let atlas = board_atlas();
        assert_eq!((atlas.width(), atlas.height()), (TILE_PX * 4, TILE_PX));
        let spirit = spirit_sheet();
        assert_eq!(spirit.width(), SPIRIT_PX * SPIRIT_FRAMES);
        let flame = flame_sheet();
        assert_eq!(
            (flame.width(), flame.height()),
            (FLAME_W * FLAME_FRAMES, FLAME_H)
        );
        // The frames differ (they animate) and are not empty.
        let frame = |img: &Image, f: u32, w: u32| -> Vec<u8> {
            let bytes = img.as_bytes();
            (0..img.height())
                .flat_map(|y| {
                    let start = ((y * img.width() + f * w) * 4) as usize;
                    bytes[start..start + (w * 4) as usize].to_vec()
                })
                .collect()
        };
        assert_ne!(frame(&spirit, 0, SPIRIT_PX), frame(&spirit, 2, SPIRIT_PX));
        assert_ne!(frame(&flame, 0, FLAME_W), frame(&flame, 1, FLAME_W));
        assert!(frame(&flame, 0, FLAME_W).chunks(4).any(|p| p[3] > 200));
        // Floor is light, wall is dark.
        let px = |img: &Image, x: u32, y: u32| {
            let i = ((y * img.width() + x) * 4) as usize;
            img.as_bytes()[i]
        };
        assert!(px(&atlas, 24, 24) > 150);
        assert!(px(&atlas, TILE_PX + 24, 24) < 100);
    }
}
