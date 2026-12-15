//! Moon Gate on the engine's nodes. One level is one scene,
//! `scenes/levels/<chapter>-<nn>.escene`:
//!
//! ```text
//! Courtyard   root: title, par (exports); runs the rules on input
//! ├─ Board    TileMap (ADR-053): walls `#`, floor `.`, bridges `=`, holes `x`
//! ├─ Spirit   pieces, each at the `position` of its cell (top-left,
//! ├─ Lantern    world units): Spirit, Lantern, Gate, Stone, Pool (`pair`)
//! └─ Gate
//! ```
//!
//! The pieces are `instance:` entries of `scenes/pieces/*.escene`
//! (ADR-060), resolved from the copies built into the binary
//! ([`pieces`]), so the game needs no file system. A level file is read
//! back into the ASCII [`Level`]
//! ([`read_level`]), so the rules, the solver and the par check
//! are the same code for both.
//!
//! In `ready` the `Courtyard` gives the board its tile set, reads the
//! level and places the pieces; each move updates the piece nodes. When
//! the gate is passed, `next` changes the scene to the next level
//! (ADR-054).

use crate::anim::{Cue, Motion};
use crate::art::{self, Kit};
use crate::level::{Cell, Level, ParseError};
use crate::menu;
use crate::progress::{self, PROGRESS, Progress};
use crate::rules::{Dir, Game};
use crate::sound::SoundBank;
use ember::assets::storage::Storage;
use ember::core::ClassDB;
use ember::input::ActionMap;
use ember::prelude::*;
use ember::scene::{ClassDbNodes, PackedScene, SceneError, SceneSet, TileMap, TileSet};
use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, OnceLock};

/// The canvas every level is laid out on (virtual resolution, ADR-041).
pub const CANVAS: Vec2 = Vec2::new(480.0, 480.0);
/// The board's tile set (procedural colours, no atlas yet).
pub const TILES: &str = include_str!("../scenes/courtyard.etileset");
/// Keys and swipes (ADR-052).
pub const ACTIONS: &str = include_str!("../actions.ron");
/// The scene `game.eproject` starts on: the title screen (ADR-067).
pub const MAIN_SCENE: (&str, &str) = ("scenes/main.escene", include_str!("../scenes/main.escene"));

/// A level scene built into the binary.
#[derive(Debug, Clone, Copy)]
pub struct LevelFile {
    /// `<chapter>-<nn>`, the file name.
    pub id: &'static str,
    /// Path from the crate root.
    pub path: &'static str,
    pub text: &'static str,
}

macro_rules! level_file {
    ($id:literal) => {
        LevelFile {
            id: $id,
            path: concat!("scenes/levels/", $id, ".escene"),
            text: include_str!(concat!("../scenes/levels/", $id, ".escene")),
        }
    };
}

/// Every level, in play order.
pub const LEVEL_FILES: &[LevelFile] = &[
    level_file!("1-01"),
    level_file!("1-02"),
    level_file!("1-03"),
    level_file!("1-04"),
    level_file!("1-05"),
    level_file!("1-06"),
    level_file!("1-07"),
    level_file!("1-08"),
    level_file!("2-01"),
    level_file!("2-02"),
    level_file!("2-03"),
    level_file!("2-04"),
    level_file!("2-05"),
    level_file!("2-06"),
    level_file!("2-07"),
    level_file!("2-08"),
    level_file!("2-09"),
    level_file!("3-01"),
    level_file!("3-02"),
    level_file!("3-03"),
    level_file!("3-04"),
    level_file!("3-05"),
    level_file!("3-06"),
    level_file!("3-07"),
    level_file!("3-08"),
];

/// The piece templates: class name, path from the crate root, text.
pub const PIECE_FILES: &[(&str, &str, &str)] = &[
    (
        "Spirit",
        "scenes/pieces/spirit.escene",
        include_str!("../scenes/pieces/spirit.escene"),
    ),
    (
        "Lantern",
        "scenes/pieces/lantern.escene",
        include_str!("../scenes/pieces/lantern.escene"),
    ),
    (
        "Gate",
        "scenes/pieces/gate.escene",
        include_str!("../scenes/pieces/gate.escene"),
    ),
    (
        "Stone",
        "scenes/pieces/stone.escene",
        include_str!("../scenes/pieces/stone.escene"),
    ),
    (
        "Pool",
        "scenes/pieces/pool.escene",
        include_str!("../scenes/pieces/pool.escene"),
    ),
];

// --- Pieces -----------------------------------------------------------
//
// Each piece exports only `position` (its cell's top-left; `pair` for a
// pool). The rest is view state the `Courtyard` sets: the rules' state
// at once (`lit`, `open`), and while a move animates, where the piece
// is drawn (`offset` from its cell, `scale`, `dark`, `flare`,
// `opening`). At rest every offset is zero, so a piece edited in the
// editor draws where its `position` says.

macro_rules! piece {
    ($(#[$doc:meta])* $ty:ident, $class:literal { $($(#[$fdoc:meta])* $field:ident : $fty:ty = $default:expr),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Node)]
        #[class_name = $class]
        pub struct $ty {
            pub name: String,
            /// Top-left corner of the piece's cell, in world units.
            #[export]
            pub position: Vec2,
            /// Cell size, copied from the board in `ready` (not saved).
            pub size: f32,
            $($(#[$fdoc])* pub $field: $fty,)*
        }

        impl Default for $ty {
            fn default() -> Self {
                Self {
                    name: $class.into(),
                    position: Vec2::ZERO,
                    size: 48.0,
                    $($field: $default,)*
                }
            }
        }

        impl $ty {
            /// The centre of the piece's cell.
            pub fn center(&self) -> Vec2 {
                self.position + Vec2::splat(self.size / 2.0)
            }
        }
    };
}

piece!(
    /// The paper-lantern spirit the player slides.
    Spirit, "Spirit" {
        /// Drawn this far from its cell while a move animates.
        offset: Vec2 = Vec2::ZERO,
        /// Drawn size factor (pools, the gate).
        scale: f32 = 1.0,
        /// The idle animation (frames painted in code, `art::Kit`).
        sprite: Option<AnimatedSprite> = None,
    }
);
piece!(
    /// Lights when the spirit is next to it.
    Lantern, "Lantern" {
        /// Lit in the rules' state.
        lit: bool = false,
        /// Lit by the move animating, but the spirit has not reached it.
        dark: bool = false,
        /// The light-up flash, 1 fading to 0.
        flare: f32 = 0.0,
        /// The flame's flicker.
        sprite: Option<AnimatedSprite> = None,
    }
);
piece!(
    /// The moon gate: open once every lantern is lit.
    Gate, "Gate" {
        /// Open in the rules' state.
        open: bool = false,
        /// How open it is drawn, 0–1 (tweened as it opens).
        opening: f32 = 0.0,
    }
);
piece!(
    /// Pushed one cell by a slide into it.
    Stone, "Stone" {
        /// Drawn this far from its cell while it is pushed.
        offset: Vec2 = Vec2::ZERO,
    }
);

/// An ink pool; the two pools with the same `pair` are twins.
#[derive(Node)]
#[class_name = "Pool"]
pub struct Pool {
    pub name: String,
    /// Top-left corner of the pool's cell, in world units.
    #[export]
    pub position: Vec2,
    /// 1–9, shared with its twin.
    #[export]
    pub pair: i32,
    pub size: f32,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            name: "Pool".into(),
            position: Vec2::ZERO,
            pair: 1,
            size: 48.0,
        }
    }
}

impl Node for Spirit {
    fn process(&mut self, dt: f32, _ctx: &mut NodeContext) {
        if let Some(s) = &mut self.sprite {
            s.advance(dt);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let c = self.center() + self.offset;
        let size = self.size * self.scale;
        if self.scale <= 0.0 {
            return;
        }
        art::shadow(ctx.render(), c, size);
        art::halo(ctx.render(), c, size * 0.8, self.scale);
        if !art::draw_sprite(ctx, self.sprite.as_ref(), c, size) {
            art::spirit_fallback(ctx.render(), c, size);
        }
    }
}

impl Node for Lantern {
    fn process(&mut self, dt: f32, _ctx: &mut NodeContext) {
        if let Some(s) = &mut self.sprite {
            s.advance(dt);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let c = self.center();
        let shown = self.lit && !self.dark;
        let glow = if shown { 1.0 } else { 0.0 };
        art::lantern(ctx.render(), c, self.size, glow);
        if shown {
            let flame = c + Vec2::new(0.0, self.size * 0.04);
            if !art::draw_sprite(ctx, self.sprite.as_ref(), flame, self.size * 0.3) {
                ctx.render().draw_circle(c, self.size * 0.1, art::GLOW);
            }
        }
        if self.flare > 0.0 {
            let k = 1.0 - self.flare;
            ctx.render().draw_circle_outline(
                c,
                self.size * (0.3 + 0.5 * k),
                2.0,
                art::alpha(art::GLOW, self.flare),
            );
        }
    }
}

impl Node for Gate {
    fn draw(&self, ctx: &mut DrawContext) {
        let rect = Rect::new(self.position.x, self.position.y, self.size, self.size);
        art::gate(ctx.render(), rect, self.opening);
    }
}

impl Node for Stone {
    fn draw(&self, ctx: &mut DrawContext) {
        let seed = (self.position.x as u32).wrapping_mul(31) ^ self.position.y as u32;
        art::stone(ctx.render(), self.center() + self.offset, self.size, seed);
    }
}

impl Node for Pool {
    fn draw(&self, ctx: &mut DrawContext) {
        let c = self.position + Vec2::splat(self.size / 2.0);
        let time = ctx.time() as f32 + self.pair as f32;
        art::pool(ctx.render(), c, self.size, time);
        let label = self.pair.to_string();
        ember::ui::text::centered(
            ctx.render(),
            &label,
            c.x + self.size * 0.3,
            c.y + self.size * 0.42,
            13.0,
            art::alpha(art::PAPER, 0.8),
        );
    }
}

// --- Reading a level scene ---------------------------------------------

/// Why a level scene does not describe a playable board.
#[derive(Debug, Clone, PartialEq)]
pub enum BoardError {
    /// The root has no `TileMap` child.
    NoBoard,
    /// A piece's cell is outside the board.
    OffBoard(String),
    /// A piece sits on an empty cell, a hole or a bridge.
    BadGround(String),
    /// Two pieces share a cell.
    Overlap(String),
    /// A pool's `pair` is not 1–9.
    BadPair(String),
    /// The board the scene describes breaks a rule of the parser.
    Parse(ParseError),
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBoard => write!(f, "the level has no TileMap board"),
            Self::OffBoard(n) => write!(f, "`{n}` is outside the board"),
            Self::BadGround(n) => write!(f, "`{n}` must sit on floor or wall"),
            Self::Overlap(n) => write!(f, "`{n}` shares its cell with another piece"),
            Self::BadPair(n) => write!(f, "`{n}` needs a pair from 1 to 9"),
            Self::Parse(e) => write!(f, "{e:?}"),
        }
    }
}

impl std::error::Error for BoardError {}

/// Where each piece node of a level is, for syncing them after a move.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub board: Option<NodeId>,
    pub spirit: Option<NodeId>,
    /// Lantern nodes, by cell.
    pub lanterns: Vec<(Cell, NodeId)>,
    /// Stone nodes, in the order of the level's start stones.
    pub stones: Vec<NodeId>,
    pub gates: Vec<NodeId>,
    pub pools: Vec<NodeId>,
}

/// The ASCII board a level scene describes (its text form) and where
/// its piece nodes are. Pieces sit on floor (`.`) or wall (`#`, a gate
/// in the courtyard wall); an empty board cell reads as wall.
pub fn level_text(tree: &NodeTree, root: NodeId) -> Result<(String, Layout), BoardError> {
    let mut layout = Layout::default();
    let board_id = tree
        .children(root)
        .iter()
        .copied()
        .find(|&id| tree.get_as::<TileMap>(id).is_some())
        .ok_or(BoardError::NoBoard)?;
    layout.board = Some(board_id);
    let board = tree
        .get_as::<TileMap>(board_id)
        .ok_or(BoardError::NoBoard)?;
    let mut grid: Vec<Vec<char>> = board
        .rows()
        .iter()
        .map(|row| {
            row.chars()
                .map(|c| if c == ' ' { '#' } else { c })
                .collect()
        })
        .collect();
    let mut taken = HashSet::new();
    let mut stones = Vec::new();
    for &id in tree.children(root) {
        let Some(node) = tree.get(id) else { continue };
        let any = node.as_any();
        let (symbol, position) = if let Some(p) = any.downcast_ref::<Spirit>() {
            layout.spirit = Some(id);
            ('@', p.position)
        } else if let Some(p) = any.downcast_ref::<Lantern>() {
            ('L', p.position)
        } else if let Some(p) = any.downcast_ref::<Gate>() {
            layout.gates.push(id);
            ('G', p.position)
        } else if let Some(p) = any.downcast_ref::<Stone>() {
            ('o', p.position)
        } else if let Some(p) = any.downcast_ref::<Pool>() {
            let digit = u32::try_from(p.pair)
                .ok()
                .filter(|d| (1..=9).contains(d))
                .and_then(|d| char::from_digit(d, 10))
                .ok_or_else(|| BoardError::BadPair(node.name().into()))?;
            layout.pools.push(id);
            (digit, p.position)
        } else {
            continue;
        };
        let name = node.name().to_string();
        let cell = board
            .world_to_cell(position + board.cell_size / 2.0)
            .ok_or_else(|| BoardError::OffBoard(name.clone()))?;
        let ground = grid
            .get_mut(cell.1)
            .and_then(|row| row.get_mut(cell.0))
            .ok_or_else(|| BoardError::OffBoard(name.clone()))?;
        if !taken.insert(cell) {
            return Err(BoardError::Overlap(name));
        }
        if !matches!(*ground, '.' | '#') {
            return Err(BoardError::BadGround(name));
        }
        *ground = symbol;
        match symbol {
            'L' => layout.lanterns.push((cell, id)),
            'o' => stones.push((cell, id)),
            _ => {}
        }
    }
    // The rules keep stones sorted by cell.
    stones.sort_by_key(|&(cell, _)| cell);
    layout.stones = stones.into_iter().map(|(_, id)| id).collect();
    let text = grid
        .iter()
        .map(|row| row.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    Ok((text, layout))
}

/// The [`Level`] a level scene describes.
pub fn read_level(tree: &NodeTree, root: NodeId) -> Result<(Level, Layout), BoardError> {
    let (text, layout) = level_text(tree, root)?;
    let level = Level::parse(&text).map_err(BoardError::Parse)?;
    Ok((level, layout))
}

// --- Courtyard (root) ----------------------------------------------------

/// A level's root: its title and par, and the game being played on it.
///
/// Each frame it reads the actions. A move plays at once in the rules
/// and starts a [`Motion`] the pieces follow; a new move, undo or restart
/// first finishes the running motion, so input never waits.
#[derive(Node)]
#[class_name = "Courtyard"]
pub struct Courtyard {
    pub name: String,
    #[export]
    pub title: String,
    /// The fewest moves that win; checked against the solver by the tests.
    #[export]
    pub par: i32,
    /// Index in [`LEVEL_FILES`]: set when the game builds the level, else
    /// found by title in `ready` (a level opened in the editor).
    pub index: Option<usize>,
    pub game: Option<Game>,
    pub layout: Layout,
    /// Why the scene is not playable, shown instead of the board.
    pub error: Option<String>,
    /// Textures, frames and sounds; made in the first level's `ready` and
    /// handed on to the next.
    pub kit: Option<Arc<Kit>>,
    /// The move being animated, if any.
    pub motion: Option<Motion>,
    /// The board's rectangle, for the backdrop's mount.
    pub board_rect: Option<Rect>,
    /// The best move count saved for this level (from [`Progress`]).
    pub best: Option<u32>,
}

impl Default for Courtyard {
    fn default() -> Self {
        Self {
            name: "Courtyard".into(),
            title: String::new(),
            par: 0,
            index: None,
            game: None,
            layout: Layout::default(),
            error: None,
            kit: None,
            motion: None,
            board_rect: None,
            best: None,
        }
    }
}

impl Courtyard {
    /// This level's id (`"1-02"`).
    pub fn id(&self) -> &'static str {
        self.index
            .and_then(|i| LEVEL_FILES.get(i))
            .map_or("?", |l| l.id)
    }

    fn par(&self) -> usize {
        usize::try_from(self.par).unwrap_or(0)
    }

    /// Is a move still animating?
    pub fn is_animating(&self) -> bool {
        self.motion.is_some()
    }

    /// Put every piece node at the rules' state, at rest.
    fn sync(&self, tree: &mut NodeTree) {
        let Some(game) = &self.game else { return };
        let (level, state) = (game.level(), game.state());
        let Some(board_id) = self.layout.board else {
            return;
        };
        let Some(board) = tree.get_as_mut::<TileMap>(board_id) else {
            return;
        };
        for (i, &cell) in level.bridges().iter().enumerate() {
            let symbol = if state.is_torn(i) { 'x' } else { '=' };
            board.set_cell(cell.0, cell.1, Some(symbol));
        }
        let size = board.cell_size.x;
        let at = |cell: Cell| board.cell_to_world(cell.0, cell.1);
        let spirit_at = at(state.spirit);
        let stones: Vec<Vec2> = state.stones.iter().map(|&c| at(c)).collect();
        let open = state.gate_open(level);
        let kit = self.kit.as_deref();
        if let Some(s) = self
            .layout
            .spirit
            .and_then(|id| tree.get_as_mut::<Spirit>(id))
        {
            s.position = spirit_at;
            s.size = size;
            s.offset = Vec2::ZERO;
            s.scale = if state.won { 0.0 } else { 1.0 };
            if let (None, Some(kit)) = (&s.sprite, kit) {
                s.sprite = Some(Kit::sprite(&kit.spirit, "idle", 0));
            }
        }
        for &(cell, id) in &self.layout.lanterns {
            let lit = level.lantern_index(cell).is_some_and(|i| state.is_lit(i));
            if let Some(l) = tree.get_as_mut::<Lantern>(id) {
                l.lit = lit;
                l.dark = false;
                l.flare = 0.0;
                l.size = size;
                if let (None, Some(kit)) = (&l.sprite, kit) {
                    // Each flame starts on its own frame, so they do not
                    // flicker in step.
                    let frame = (cell.0 * 3 + cell.1 * 5) % art::FLAME_FRAMES as usize;
                    l.sprite = Some(Kit::sprite(&kit.flame, "flicker", frame));
                }
            }
        }
        for (&id, &pos) in self.layout.stones.iter().zip(&stones) {
            if let Some(s) = tree.get_as_mut::<Stone>(id) {
                s.position = pos;
                s.size = size;
                s.offset = Vec2::ZERO;
            }
        }
        for &id in &self.layout.gates {
            if let Some(g) = tree.get_as_mut::<Gate>(id) {
                g.open = open;
                g.opening = if open { 1.0 } else { 0.0 };
                g.size = size;
            }
        }
        for &id in &self.layout.pools {
            if let Some(p) = tree.get_as_mut::<Pool>(id) {
                p.size = size;
            }
        }
    }

    /// Draw the pieces where the running motion has them.
    fn animate(&self, tree: &mut NodeTree) {
        let (Some(m), Some(game)) = (&self.motion, &self.game) else {
            return;
        };
        let level = game.level();
        if let Some(s) = self
            .layout
            .spirit
            .and_then(|id| tree.get_as_mut::<Spirit>(id))
        {
            s.offset = m.spirit() - s.position;
            s.scale = m.spirit_scale();
        }
        for &(cell, id) in &self.layout.lanterns {
            let Some(i) = level.lantern_index(cell) else {
                continue;
            };
            if let Some(l) = tree.get_as_mut::<Lantern>(id) {
                l.dark = m.is_dark(i);
                l.flare = m.flare(i);
            }
        }
        for &id in &self.layout.stones {
            if let Some(s) = tree.get_as_mut::<Stone>(id) {
                let cell = self.cell_of(s.position);
                s.offset = cell
                    .and_then(|c| m.stone(c))
                    .map_or(Vec2::ZERO, |at| at - s.position);
            }
        }
        if let Some(opening) = m.gate() {
            for &id in &self.layout.gates {
                if let Some(g) = tree.get_as_mut::<Gate>(id) {
                    g.opening = opening;
                }
            }
        }
        if let Some(board) = self
            .layout
            .board
            .and_then(|id| tree.get_as_mut::<TileMap>(id))
        {
            for (i, &cell) in level.bridges().iter().enumerate() {
                if m.is_whole(i) {
                    board.set_cell(cell.0, cell.1, Some('='));
                } else if game.state().is_torn(i) {
                    board.set_cell(cell.0, cell.1, Some('x'));
                }
            }
        }
    }

    /// The board cell whose top-left is `position`.
    fn cell_of(&self, position: Vec2) -> Option<Cell> {
        let rect = self.board_rect?;
        let game = self.game.as_ref()?;
        let size = rect.w / game.level().width() as f32;
        let at = (position - Vec2::new(rect.x, rect.y)) / size;
        Some((at.x.round() as usize, at.y.round() as usize))
    }

    /// The top-left of `cell` (needs the board rectangle).
    fn world(&self, cell: Cell) -> Vec2 {
        match (self.board_rect, &self.game) {
            (Some(rect), Some(game)) => {
                let size = rect.w / game.level().width() as f32;
                Vec2::new(rect.x, rect.y) + Vec2::new(cell.0 as f32, cell.1 as f32) * size
            }
            _ => Vec2::ZERO,
        }
    }

    /// Finish the running motion now, playing the milestones it skipped.
    fn settle(&mut self, ctx: &mut NodeContext) {
        if let Some(mut m) = self.motion.take() {
            let cues = m.finish();
            self.play(ctx, &cues);
        }
        self.sync(ctx.tree());
    }

    fn play(&self, ctx: &mut NodeContext, cues: &[Cue]) {
        if progress::muted(ctx) {
            return;
        }
        if let Some(kit) = &self.kit {
            for &cue in cues {
                kit.sounds.play(ctx.audio(), cue);
            }
        }
    }

    fn status(&self) -> String {
        match &self.game {
            None => String::new(),
            Some(g) if g.is_won() && g.within_par(self.par()) => {
                format!("In par ({}): a star! Tap or Enter", g.moves())
            }
            Some(g) if g.is_won() => {
                format!("Solved in {} (par {}). Tap or Enter", g.moves(), self.par)
            }
            Some(g) => match self.best {
                Some(best) => format!("moves {} / par {} · best {best}", g.moves(), self.par),
                None => format!("moves {} / par {}", g.moves(), self.par),
            },
        }
    }
}

impl Node for Courtyard {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        if self.kit.is_none() {
            self.kit = progress::kit(ctx);
        }
        if self.kit.is_none() {
            // Textures on the renderer, then sounds on the audio server.
            let sounds = SoundBank::load(ctx.audio());
            self.kit = Some(Arc::new(Kit::new(&tile_set(), ctx.render(), sounds)));
        }
        if self.index.is_none() {
            self.index = level_index(&self.title);
        }
        self.best = ctx
            .persistent::<Progress>(PROGRESS)
            .and_then(|p| p.best(self.id()));
        let tree = ctx.tree();
        if let Some(board) = tree
            .children(me)
            .to_vec()
            .into_iter()
            .find(|&id| tree.get_as::<TileMap>(id).is_some())
            && let Some(map) = tree.get_as_mut::<TileMap>(board)
        {
            let set = self.kit.as_ref().map_or_else(tile_set, |k| k.tiles.clone());
            map.set_tile_set(set);
            self.board_rect = Some(map.bounds());
        }
        match read_level(tree, me) {
            Ok((level, layout)) => {
                self.game = Some(Game::new(level));
                self.layout = layout;
                self.error = None;
                self.sync(tree);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let input = ctx.input();
        let bar = &menu::LEVEL_BAR;
        if menu::pressed(input, bar, "back") {
            menu::to_level_select(ctx, self.index.unwrap_or(0));
            return;
        }
        if menu::pressed(input, bar, "mute")
            && let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS)
        {
            p.toggle_mute();
        }
        let input = ctx.input();
        // A tap above the bar: "next" once the level is won.
        let tapped_board = menu::tap(input).is_some_and(|at| menu::bar_hit(bar, at).is_none());
        let dir = [
            ("left", Dir::Left),
            ("right", Dir::Right),
            ("up", Dir::Up),
            ("down", Dir::Down),
        ]
        .into_iter()
        .find(|(a, _)| input.action_pressed(a))
        .map(|(_, d)| d);
        let (undo, restart, next) = (
            menu::pressed(input, bar, "undo"),
            menu::pressed(input, bar, "restart"),
            input.action_pressed("next") || tapped_board,
        );
        let Some(game) = self.game.as_ref() else {
            return;
        };
        if game.is_won() && next {
            let index = self.index.unwrap_or(0) + 1;
            if index >= LEVEL_FILES.len() {
                // The last level: back to the level select.
                menu::to_level_select(ctx, index - 1);
                return;
            }
            if let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS) {
                p.cursor = index;
            }
            let kit = self.kit.clone();
            ctx.change_scene_with(move |tree, lib| {
                build_level_with(index, tree, lib.classes()?, kit)
            });
            return;
        }

        // Input first: a new move finishes the one still animating.
        if dir.is_some() || undo || restart {
            self.settle(ctx);
        }
        let id = self.id();
        let Some(game) = self.game.as_mut() else {
            return;
        };
        if let Some(dir) = dir {
            let start = game.state().spirit;
            if let Ok(events) = game.play(dir) {
                if game.is_won() {
                    let moves = game.moves();
                    if let Some(p) = ctx.persistent_mut::<Progress>(PROGRESS) {
                        p.record(id, moves);
                        self.best = p.best(id);
                    }
                }
                self.sync(ctx.tree());
                let motion = Motion::new(start, &events, |c| self.world(c));
                self.motion = Some(motion);
            }
        } else if undo {
            if game.undo() {
                self.sync(ctx.tree());
            }
        } else if restart {
            game.restart();
            self.sync(ctx.tree());
        }

        // Then the animation: this frame's cues, the pieces, the end.
        let Some(mut m) = self.motion.take() else {
            return;
        };
        let cues = m.tick(dt);
        self.play(ctx, &cues);
        if m.is_done() {
            self.sync(ctx.tree());
        } else {
            self.motion = Some(m);
            self.animate(ctx.tree());
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let time = ctx.time() as f32;
        art::draw_backdrop(ctx.render(), CANVAS, self.board_rect, time);
    }

    fn draw_after_children(&self, ctx: &mut DrawContext) {
        let cx = CANVAS.x / 2.0;
        let r = ctx.render();
        let title = format!("{} · {}", self.id(), self.title);
        ember::ui::text::centered_shadowed(r, &title, cx, 40.0, 28.0, art::PAPER, 2.0);
        let line = self.error.clone().unwrap_or_else(|| self.status());
        ember::ui::text::centered(r, &line, cx, 72.0, 20.0, art::GLOW);
        menu::draw_bar(r, &menu::LEVEL_BAR);
    }
}

// --- Classes, levels, running ---------------------------------------------

/// The node classes of Moon Gate's scenes, for loading and the editor.
pub fn classes() -> ClassDB {
    let mut db = ClassDB::new();
    register(&mut db);
    db
}

/// Add Moon Gate's classes to `db` (what `game.eproject`'s run hooks in).
pub fn register(db: &mut ClassDB) {
    db.register_node::<Courtyard>();
    db.register_node::<TileMap>();
    db.register_node::<Spirit>();
    db.register_node::<Lantern>();
    db.register_node::<Gate>();
    db.register_node::<Stone>();
    db.register_node::<Pool>();
    db.register_node::<menu::Title>();
    db.register_node::<menu::LevelSelect>();
    db.register_node::<Progress>();
}

/// The board's tile set, parsed once.
pub fn tile_set() -> Arc<TileSet> {
    static SET: OnceLock<Arc<TileSet>> = OnceLock::new();
    SET.get_or_init(|| Arc::new(TileSet::from_ron(TILES).expect("courtyard.etileset is valid")))
        .clone()
}

/// The input actions.
pub fn action_map() -> ActionMap {
    ActionMap::from_ron(ACTIONS).expect("actions.ron is valid")
}

/// The piece scenes by the path a level's `instance:` names them
/// (`pieces/lantern.escene`, relative to `scenes/`), parsed once.
pub fn pieces() -> &'static SceneSet {
    static SET: OnceLock<SceneSet> = OnceLock::new();
    SET.get_or_init(|| {
        PIECE_FILES
            .iter()
            .try_fold(SceneSet::new(), |set, &(_, path, text)| {
                set.with(path.trim_start_matches("scenes/"), text)
            })
            .expect("the piece scenes are valid")
    })
}

/// Level `index` of [`LEVEL_FILES`], parsed.
pub fn level_scene(index: usize) -> Result<PackedScene, SceneError> {
    let file = LEVEL_FILES
        .get(index)
        .ok_or_else(|| SceneError::SceneChange(format!("no level {index}")))?;
    PackedScene::from_ron(file.text)
}

/// Builds level `index` in `tree` and returns its root, floating.
pub fn build_level(
    index: usize,
    tree: &mut NodeTree,
    classes: &ClassDB,
) -> Result<NodeId, SceneError> {
    build_level_with(index, tree, classes, None)
}

/// [`build_level`] with the art and sounds of the level before, so they
/// are made once per game.
pub fn build_level_with(
    index: usize,
    tree: &mut NodeTree,
    classes: &ClassDB,
    kit: Option<Arc<Kit>>,
) -> Result<NodeId, SceneError> {
    let root = level_scene(index)?.instantiate_with(classes, pieces(), tree)?;
    if let Some(c) = tree.get_as_mut::<Courtyard>(root) {
        c.index = Some(index);
        c.kit = kit;
    }
    Ok(root)
}

/// What the menus show of a level, read from its scene once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelInfo {
    pub id: &'static str,
    /// The chapter, from the id (`"2-04"` is in chapter 2).
    pub chapter: u32,
    pub title: String,
    pub par: u32,
}

/// Every level's [`LevelInfo`], in [`LEVEL_FILES`] order.
pub fn level_info() -> &'static [LevelInfo] {
    static INFO: OnceLock<Vec<LevelInfo>> = OnceLock::new();
    INFO.get_or_init(|| {
        let classes = classes();
        LEVEL_FILES
            .iter()
            .enumerate()
            .map(|(i, file)| {
                let mut tree = NodeTree::new();
                let court = build_level(i, &mut tree, &classes)
                    .ok()
                    .and_then(|root| tree.get_as::<Courtyard>(root));
                LevelInfo {
                    id: file.id,
                    chapter: file
                        .id
                        .split('-')
                        .next()
                        .and_then(|c| c.parse().ok())
                        .unwrap_or(0),
                    title: court.map(|c| c.title.clone()).unwrap_or_default(),
                    par: court.map_or(0, |c| u32::try_from(c.par).unwrap_or(0)),
                }
            })
            .collect()
    })
}

/// The index in [`LEVEL_FILES`] of the level titled `title` (a level
/// opened in the editor does not know its index).
pub fn level_index(title: &str) -> Option<usize> {
    level_info()
        .iter()
        .position(|l| !title.is_empty() && l.title == title)
}

/// The tree of level `index`, ready for a [`SceneLoop`].
pub fn level_tree(index: usize) -> Result<NodeTree, SceneError> {
    let mut tree = NodeTree::new();
    let root = build_level(index, &mut tree, &classes())?;
    tree.set_root(root);
    Ok(tree)
}

/// The game's first tree: the title screen, and the persistent
/// [`Progress`] read from `storage` (ADR-059).
pub fn boot_tree(storage: Option<Storage>) -> NodeTree {
    let mut tree = NodeTree::new();
    let title = tree.insert(menu::Title::default());
    tree.set_root(title);
    add_progress(&mut tree, storage);
    tree
}

/// The persistent [`Progress`] the screens read, loaded from `storage`.
/// A scene file cannot hold a persistent node, so the project run adds
/// it to the tree `scenes/main.escene` builds.
pub fn add_progress(tree: &mut NodeTree, storage: Option<Storage>) {
    let progress = tree.insert(Progress::load(storage));
    tree.make_persistent(progress)
        .expect("the only persistent node");
}

/// The project folder's files, built in (ADR-067): a released binary
/// and the web build read no folder.
pub const PROJECT: &str = include_str!("../game.eproject");

/// Moon Gate's project as [`ember::project::MemorySource`]: the project
/// file and the files it names.
pub fn project_files() -> ember::project::MemorySource {
    ember::project::MemorySource::new()
        .with(ember::project::PROJECT_FILE, PROJECT)
        .with(MAIN_SCENE.0, MAIN_SCENE.1)
        .with("actions.ron", ACTIONS)
}

/// Opens the window on the title screen, from the project.
pub fn run() {
    ember::ProjectRun::embedded(project_files())
        .classes(register)
        .tree(|tree| add_progress(tree, Some(Storage::new("moon-gate"))))
        .run();
}
