//! The title screen and the level select, built in code.
//!
//! Both read the persistent [`Progress`] (ADR-059) and change the scene
//! (ADR-054): title → level select → level → level select. Keys
//! (arrows, Enter, Escape, M) and the pointer (a tap or click) both work;
//! swipes move the selection like the arrows.
//!
//! ```text
//! Title        Play (the next level to play) · Levels · Sound · Quit
//! LevelSelect  one row per chapter, a tile per level:
//!              locked (ink), open (paper), solved (moon), star (gold)
//! ```

use crate::anim::Cue;
use crate::art::{self, Kit};
use crate::progress::{self, PROGRESS, Progress};
use crate::scene::{self, CANVAS, LEVEL_FILES};
use ember::input::TouchPhase;
use ember::prelude::*;
use ember::stdlib::text;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

/// The chapters: number, name, the piece it adds.
pub const CHAPTERS: [(u32, &str, &str); 3] = [
    (1, "Courtyard", "lanterns and the gate"),
    (2, "Garden", "stones"),
    (3, "Pond", "ink pools"),
];

/// Where the pointer was pressed this frame (mouse or a new touch).
pub(crate) fn tap(input: &Input) -> Option<Vec2> {
    if input.mouse_left_pressed {
        return Some(input.mouse_pos);
    }
    input
        .touch_points
        .iter()
        .find(|t| t.phase == TouchPhase::Started)
        .map(|t| t.position)
}

/// The height of the tap bar along the bottom edge ([`draw_bar`]).
pub const BAR_H: f32 = 30.0;

/// A tap target along the bottom edge: the action it fires and its label.
pub type BarItem = (&'static str, &'static str);

/// The bottom bar of a level: one tap target per key, so a touch screen
/// can do everything a keyboard can (moves are swipes).
pub const LEVEL_BAR: [BarItem; 4] = [
    ("undo", "undo · Z"),
    ("restart", "restart · R"),
    ("back", "levels · Esc"),
    ("mute", "sound · M"),
];

/// The bottom bar of the level select.
pub const SELECT_BAR: [BarItem; 2] = [("back", "title · Esc"), ("mute", "sound · M")];

/// Item `i` of a bar of `n`, in canvas units: equal widths, full width.
pub fn bar_rect(i: usize, n: usize) -> Rect {
    let w = CANVAS.x / n.max(1) as f32;
    Rect::new(i as f32 * w, CANVAS.y - BAR_H, w, BAR_H)
}

/// The action of the bar item under `at`, if any.
pub fn bar_hit(bar: &[BarItem], at: Vec2) -> Option<&'static str> {
    bar.iter()
        .enumerate()
        .find(|(i, _)| bar_rect(*i, bar.len()).contains(at))
        .map(|(_, (action, _))| *action)
}

/// The action fired this frame by a key or a tap on the bar.
pub fn pressed(input: &Input, bar: &[BarItem], action: &str) -> bool {
    input.action_pressed(action) || tap(input).and_then(|at| bar_hit(bar, at)) == Some(action)
}

/// Draws a bar: labels centred in their cells, thin ink dividers.
pub fn draw_bar(r: &mut dyn RenderingServer, bar: &[BarItem]) {
    let n = bar.len();
    for (i, (_, label)) in bar.iter().enumerate() {
        let cell = bar_rect(i, n);
        if i > 0 {
            r.draw_rect(
                Rect::new(cell.x, cell.y + 7.0, 1.0, cell.h - 14.0),
                art::alpha(art::MOON, 0.25),
            );
        }
        let c = cell.x + cell.w / 2.0;
        text::centered(
            r,
            label,
            c,
            cell.y + cell.h - 10.0,
            15.0,
            art::alpha(art::MOON, 0.8),
        );
    }
}

/// The arrow (or swipe) pressed this frame, as `(dx, dy)`.
fn arrow(input: &Input) -> Option<(i32, i32)> {
    [
        ("left", (-1, 0)),
        ("right", (1, 0)),
        ("up", (0, -1)),
        ("down", (0, 1)),
    ]
    .into_iter()
    .find(|(a, _)| input.action_pressed(a))
    .map(|(_, d)| d)
}

/// A five-pointed star.
pub fn star(r: &mut dyn RenderingServer, c: Vec2, radius: f32, color: Color) {
    let point = |i: usize| {
        let a = -FRAC_PI_2 + i as f32 * TAU / 10.0;
        let rr = if i.is_multiple_of(2) {
            radius
        } else {
            radius * 0.45
        };
        c + Vec2::new(a.cos(), a.sin()) * rr
    };
    for i in 0..10 {
        r.draw_triangle(c, point(i), point(i + 1), color);
    }
}

/// `text` centred on `cx` with a gold star before it.
fn starred(r: &mut dyn RenderingServer, text: &str, cx: f32, y: f32, size: f32, color: Color) {
    let w = r.measure_text(text, size).width;
    let gap = size * 1.2;
    let left = cx - (w + gap) / 2.0;
    star(
        r,
        Vec2::new(left + size * 0.45, y - size * 0.35),
        size * 0.45,
        GOLD,
    );
    text::centered(r, text, left + gap + w / 2.0, y, size, color);
}

pub const GOLD: Color = Color::new(1.0, 0.82, 0.36, 1.0);

/// Go to the level select, pointing at level `cursor`.
pub fn to_level_select(ctx: &mut NodeContext, cursor: usize) {
    if let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS) {
        p.cursor = cursor;
    }
    ctx.change_scene_with(move |tree, _| Ok(tree.insert(LevelSelect::at(cursor))));
}

/// Go to the title screen.
pub fn to_title(ctx: &mut NodeContext) {
    ctx.change_scene_with(|tree, _| Ok(tree.insert(Title::default())));
}

/// Play level `index`.
pub fn to_level(ctx: &mut NodeContext, index: usize) {
    if let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS) {
        p.cursor = index;
    }
    ctx.change_scene_with(move |tree, lib| scene::build_level(index, tree, lib.classes()?));
}

fn play_cue(ctx: &mut NodeContext, kit: Option<&Arc<Kit>>, cue: Cue) {
    if let Some(kit) = kit
        && !progress::muted(ctx)
    {
        kit.sounds.play(ctx.audio(), cue);
    }
}

// --- Title -------------------------------------------------------------------

/// The title screen's entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Play,
    Levels,
    Sound,
    Quit,
}

impl Entry {
    /// The entries shown. A web page cannot close itself, so there is
    /// no Quit on the web.
    #[cfg(not(target_arch = "wasm32"))]
    pub const ALL: &'static [Entry] = &[Entry::Play, Entry::Levels, Entry::Sound, Entry::Quit];
    /// The entries shown. A web page cannot close itself, so there is
    /// no Quit on the web.
    #[cfg(target_arch = "wasm32")]
    pub const ALL: &'static [Entry] = &[Entry::Play, Entry::Levels, Entry::Sound];
}

const MENU_Y: f32 = 300.0;
const MENU_STEP: f32 = 34.0;

/// The title screen: the moon gate, the spirit, the menu.
#[derive(Node)]
#[class_name = "Title"]
pub struct Title {
    pub name: String,
    pub selected: usize,
    /// Copied from [`Progress`] each frame, for drawing.
    pub stars: usize,
    pub solved: usize,
    pub muted: bool,
    pub kit: Option<Arc<Kit>>,
    pub spirit: Option<AnimatedSprite>,
}

impl Default for Title {
    fn default() -> Self {
        Self {
            name: "Title".into(),
            selected: 0,
            stars: 0,
            solved: 0,
            muted: false,
            kit: None,
            spirit: None,
        }
    }
}

impl Title {
    /// The row of entry `i`, for pointer hits.
    pub fn entry_rect(i: usize) -> Rect {
        Rect::new(
            CANVAS.x / 2.0 - 90.0,
            MENU_Y + i as f32 * MENU_STEP - 24.0,
            180.0,
            MENU_STEP,
        )
    }

    fn label(&self, entry: Entry) -> String {
        match entry {
            Entry::Play if self.solved == 0 => "Play".into(),
            Entry::Play => "Continue".into(),
            Entry::Levels => "Levels".into(),
            Entry::Sound if self.muted => "Sound: off".into(),
            Entry::Sound => "Sound: on".into(),
            Entry::Quit => "Quit".into(),
        }
    }

    fn choose(&mut self, entry: Entry, ctx: &mut NodeContext) {
        let next = ctx
            .persistent::<Progress>(PROGRESS)
            .map_or(0, Progress::next_to_play);
        match entry {
            Entry::Play => to_level(ctx, next),
            Entry::Levels => {
                let cursor = ctx
                    .persistent::<Progress>(PROGRESS)
                    .map_or(next, |p| p.cursor);
                to_level_select(ctx, cursor);
            }
            Entry::Sound => {
                if let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS) {
                    p.toggle_mute();
                }
            }
            Entry::Quit => ctx.quit(),
        }
    }
}

impl Node for Title {
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.kit = progress::kit(ctx);
        if let Some(kit) = &self.kit {
            self.spirit = Some(Kit::sprite(&kit.spirit, "idle", 0));
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        if let Some(s) = &mut self.spirit {
            s.advance(dt);
        }
        if let Some(p) = ctx.persistent::<Progress>(PROGRESS) {
            (self.stars, self.solved, self.muted) = (p.stars(), p.solved(), p.is_muted());
        }
        let input = ctx.input().clone();
        if input.action_pressed("back") {
            if Entry::ALL.contains(&Entry::Quit) {
                ctx.quit();
            }
            return;
        }
        if input.action_pressed("mute") {
            self.choose(Entry::Sound, ctx);
            return;
        }
        let n = Entry::ALL.len();
        if let Some((_, dy)) = arrow(&input).filter(|d| d.1 != 0) {
            self.selected = (self.selected as i32 + dy).rem_euclid(n as i32) as usize;
            play_cue(ctx, self.kit.as_ref(), Cue::Step);
        }
        let mut chosen = input.action_pressed("next").then_some(self.selected);
        if let Some(at) = tap(&input) {
            chosen = (0..n).find(|&i| Title::entry_rect(i).contains(at));
        }
        if let Some(i) = chosen {
            self.selected = i;
            self.choose(Entry::ALL[i], ctx);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let time = ctx.time() as f32;
        art::draw_backdrop(ctx.render(), CANVAS, None, time);
        let gate = Rect::new(CANVAS.x / 2.0 - 70.0, 92.0, 140.0, 140.0);
        art::gate(ctx.render(), gate, 1.0);
        let c = Vec2::new(gate.x + gate.w / 2.0, gate.y + gate.h - 6.0);
        art::halo(ctx.render(), c, 50.0, 1.0);
        if !art::draw_sprite(ctx, self.spirit.as_ref(), c, 56.0) {
            art::spirit_fallback(ctx.render(), c, 56.0);
        }
        let r = ctx.render();
        text::centered_shadowed(r, "Moon Gate", CANVAS.x / 2.0, 60.0, 44.0, art::PAPER, 2.0);
        for (i, &entry) in Entry::ALL.iter().enumerate() {
            let y = MENU_Y + i as f32 * MENU_STEP;
            let on = i == self.selected;
            if on {
                let row = Title::entry_rect(i);
                r.draw_rect(row, art::alpha(art::INK, 0.6));
                r.draw_rect_outline(row, 1.5, art::alpha(art::GLOW, 0.8));
            }
            let color = if on { art::GLOW } else { art::PAPER };
            text::centered(r, &self.label(entry), CANVAS.x / 2.0, y, 24.0, color);
        }
        let total = LEVEL_FILES.len();
        let line = format!(
            "{} / {total}   ·   solved {} / {total}",
            self.stars, self.solved
        );
        starred(r, &line, CANVAS.x / 2.0, 453.0, 18.0, art::MOON);
    }
}

// --- Level select ------------------------------------------------------------

const TILE: f32 = 40.0;
const GAP: f32 = 8.0;
const FIRST_ROW: f32 = 128.0;
const ROW_STEP: f32 = 96.0;

/// What a tile shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileState {
    Locked,
    Open,
    Solved,
    Star,
}

/// The level select: a row of tiles per chapter.
#[derive(Node)]
#[class_name = "LevelSelect"]
pub struct LevelSelect {
    pub name: String,
    /// The level under the cursor (index in [`LEVEL_FILES`]).
    pub selected: usize,
    /// Each level's state and best, copied from [`Progress`] each frame.
    pub tiles: Vec<TileState>,
    pub best: Vec<Option<u32>>,
    pub stars: usize,
    pub kit: Option<Arc<Kit>>,
    /// A locked tile was chosen: its shake, 1 fading to 0.
    pub shake: f32,
}

impl Default for LevelSelect {
    fn default() -> Self {
        Self::at(0)
    }
}

impl LevelSelect {
    pub fn at(selected: usize) -> Self {
        Self {
            name: "LevelSelect".into(),
            selected: selected.min(LEVEL_FILES.len().saturating_sub(1)),
            tiles: vec![TileState::Open; LEVEL_FILES.len()],
            best: vec![None; LEVEL_FILES.len()],
            stars: 0,
            kit: None,
            shake: 0.0,
        }
    }

    /// `(chapter row, column)` of level `index`.
    pub fn slot(index: usize) -> (usize, usize) {
        let info = &scene::level_info()[index];
        let row = CHAPTERS
            .iter()
            .position(|c| c.0 == info.chapter)
            .unwrap_or(0);
        let first = scene::level_info()
            .iter()
            .position(|l| l.chapter == info.chapter)
            .unwrap_or(0);
        (row, index - first)
    }

    /// The level at `(row, col)`, if any (columns clamp to the row).
    fn at_slot(row: usize, col: usize) -> Option<usize> {
        let chapter = CHAPTERS.get(row)?.0;
        let levels: Vec<usize> = (0..LEVEL_FILES.len())
            .filter(|&i| scene::level_info()[i].chapter == chapter)
            .collect();
        levels.get(col.min(levels.len().checked_sub(1)?)).copied()
    }

    fn row_len(row: usize) -> usize {
        CHAPTERS.get(row).map_or(0, |c| {
            scene::level_info()
                .iter()
                .filter(|l| l.chapter == c.0)
                .count()
        })
    }

    /// Level `index`'s tile on the canvas.
    pub fn tile_rect(index: usize) -> Rect {
        let (row, col) = Self::slot(index);
        let n = Self::row_len(row) as f32;
        let x0 = (CANVAS.x - (n * TILE + (n - 1.0) * GAP)) / 2.0;
        Rect::new(
            x0 + col as f32 * (TILE + GAP),
            FIRST_ROW + row as f32 * ROW_STEP,
            TILE,
            TILE,
        )
    }

    fn open(&mut self, ctx: &mut NodeContext, index: usize) {
        self.selected = index;
        if self.tiles.get(index) == Some(&TileState::Locked) {
            self.shake = 1.0;
            return;
        }
        to_level(ctx, index);
    }
}

impl Node for LevelSelect {
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.kit = progress::kit(ctx);
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.shake = (self.shake - dt * 3.0).max(0.0);
        if let Some(p) = ctx.persistent::<Progress>(PROGRESS) {
            for (i, file) in LEVEL_FILES.iter().enumerate() {
                self.tiles[i] = if p.has_star(i) {
                    TileState::Star
                } else if p.is_solved(i) {
                    TileState::Solved
                } else if p.is_open(i) {
                    TileState::Open
                } else {
                    TileState::Locked
                };
                self.best[i] = p.best(file.id);
            }
            self.stars = p.stars();
        }
        let input = ctx.input().clone();
        if pressed(&input, &SELECT_BAR, "back") {
            to_title(ctx);
            return;
        }
        if pressed(&input, &SELECT_BAR, "mute")
            && let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS)
        {
            p.toggle_mute();
        }
        if let Some((dx, dy)) = arrow(&input) {
            let (row, col) = Self::slot(self.selected);
            let moved = if dx != 0 {
                let i = self.selected as i32 + dx;
                usize::try_from(i).ok().filter(|&i| i < LEVEL_FILES.len())
            } else {
                usize::try_from(row as i32 + dy)
                    .ok()
                    .and_then(|r| Self::at_slot(r, col))
            };
            if let Some(i) = moved {
                self.selected = i;
                play_cue(ctx, self.kit.as_ref(), Cue::Step);
            }
        }
        if input.action_pressed("next") {
            self.open(ctx, self.selected);
        } else if let Some(at) = tap(&input)
            && let Some(i) = (0..LEVEL_FILES.len()).find(|&i| Self::tile_rect(i).contains(at))
        {
            self.open(ctx, i);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let time = ctx.time() as f32;
        art::draw_backdrop(ctx.render(), CANVAS, None, time);
        let r = ctx.render();
        let cx = CANVAS.x / 2.0;
        text::centered_shadowed(r, "Choose a courtyard", cx, 44.0, 30.0, art::PAPER, 2.0);
        let total = LEVEL_FILES.len();
        starred(
            r,
            &format!("{} / {total}", self.stars),
            cx,
            76.0,
            18.0,
            art::MOON,
        );
        for (row, (n, name, piece)) in CHAPTERS.iter().enumerate() {
            let y = FIRST_ROW + row as f32 * ROW_STEP;
            // The font has no em dash.
            let label = format!("{n} · {name} · {piece}");
            text::centered(r, &label, cx, y - 10.0, 17.0, art::alpha(art::MOON, 0.85));
        }
        for i in 0..total {
            let mut rect = Self::tile_rect(i);
            let state = self.tiles.get(i).copied().unwrap_or(TileState::Open);
            let on = i == self.selected;
            if on && self.shake > 0.0 {
                rect.x += (time * 60.0).sin() * 4.0 * self.shake;
            }
            let c = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            if on {
                art::halo(r, c, TILE, 1.0);
            }
            let (fill, ink) = match state {
                TileState::Locked => (art::INK_SOFT, art::alpha(art::PAPER_DIM, 0.4)),
                _ => (art::PAPER, art::INK),
            };
            r.draw_rect(rect, fill);
            r.draw_rect_outline(
                rect,
                if on { 2.5 } else { 1.5 },
                if on { art::GLOW } else { art::INK },
            );
            let number = scene::level_info()[i].id.split('-').nth(1).unwrap_or("?");
            let number = number.trim_start_matches('0');
            text::centered(r, number, c.x, c.y + 7.0, 20.0, ink);
            match state {
                TileState::Solved => r.draw_circle(
                    Vec2::new(rect.x + rect.w - 6.0, rect.y + 6.0),
                    4.0,
                    art::alpha(art::MOON, 1.0),
                ),
                TileState::Star => {
                    star(r, Vec2::new(rect.x + rect.w - 6.0, rect.y + 6.0), 7.0, GOLD)
                }
                TileState::Locked | TileState::Open => {}
            }
        }
        // The selected level's name, par and best.
        let info = &scene::level_info()[self.selected];
        let mut line = format!("{} · {}   par {}", info.id, info.title, info.par);
        match (
            self.tiles.get(self.selected),
            self.best.get(self.selected).copied().flatten(),
        ) {
            (Some(TileState::Locked), _) => line.push_str("   (locked)"),
            (_, Some(best)) => line.push_str(&format!("   best {best}")),
            _ => {}
        }
        text::centered(r, &line, cx, 428.0, 18.0, art::GLOW);
        draw_bar(r, &SELECT_BAR);
    }
}
