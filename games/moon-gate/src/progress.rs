//! What the player has done: the best move count of every
//! level solved, the stars, which levels are open, and the sound switch.
//!
//! [`Progress`] is a **persistent node** (ADR-059), made at boot and
//! never finalized by a scene change: the title, the level select and
//! every level read it with `ctx.persistent::<Progress>(PROGRESS)`. It
//! also owns the [`Kit`] (textures and sounds made in code), so they are
//! made once per game. Its [`SaveData`] is written through
//! `ember::stdlib::storage` (ADR-058): a RON file natively, `localStorage`
//! on the web.
//!
//! Rules:
//! - a level is **solved** once won; its **star** is won in par or fewer
//!   moves (the best count is kept);
//! - level `i` is **open** when it is the first, or one of the two before
//!   it is solved: one stuck level never blocks the game.

use crate::art::Kit;
use crate::scene::{self, LEVEL_FILES};
use crate::sound::SoundBank;
use ember::prelude::*;
use ember::stdlib::storage::Storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The persistent node's name.
pub const PROGRESS: &str = "Progress";
/// The storage key of the save data.
pub const SAVE_KEY: &str = "progress";

/// What is saved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveData {
    /// Best move count of each solved level, by id (`"2-04"`).
    #[serde(default)]
    pub best: BTreeMap<String, u32>,
    #[serde(default)]
    pub muted: bool,
}

/// The player's progress; see the module docs.
#[derive(Node)]
#[class_name = "Progress"]
pub struct Progress {
    pub name: String,
    pub data: SaveData,
    /// Where [`SaveData`] lives; `None` keeps it in memory only (tests).
    pub storage: Option<Storage>,
    /// Textures and sounds, made in `ready`.
    pub kit: Option<Arc<Kit>>,
    /// The level the level select points at (the last one played).
    pub cursor: usize,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            name: PROGRESS.into(),
            data: SaveData::default(),
            storage: None,
            kit: None,
            cursor: 0,
        }
    }
}

impl Progress {
    /// Progress read from `storage` (fresh if there is nothing saved or
    /// it does not parse), saved there on every change.
    pub fn load(storage: Option<Storage>) -> Self {
        let data = storage
            .as_ref()
            .and_then(|s| s.load::<SaveData>(SAVE_KEY))
            .unwrap_or_default();
        let mut p = Self {
            data,
            storage,
            ..Self::default()
        };
        p.cursor = p.next_to_play();
        p
    }

    fn save(&self) {
        if let Some(s) = &self.storage
            && !s.save(SAVE_KEY, &self.data)
        {
            eprintln!("Moon Gate: progress could not be saved");
        }
    }

    /// Level `id` was won in `moves`. Returns `true` for a new best.
    pub fn record(&mut self, id: &str, moves: usize) -> bool {
        let moves = u32::try_from(moves).unwrap_or(u32::MAX);
        let better = self.data.best.get(id).is_none_or(|&b| moves < b);
        if better {
            self.data.best.insert(id.to_string(), moves);
            self.save();
        }
        better
    }

    pub fn best(&self, id: &str) -> Option<u32> {
        self.data.best.get(id).copied()
    }

    pub fn is_solved(&self, index: usize) -> bool {
        LEVEL_FILES
            .get(index)
            .is_some_and(|f| self.data.best.contains_key(f.id))
    }

    /// Won in par or fewer moves.
    pub fn has_star(&self, index: usize) -> bool {
        let Some(info) = scene::level_info().get(index) else {
            return false;
        };
        self.best(info.id)
            .is_some_and(|b| i64::from(b) <= i64::from(info.par))
    }

    pub fn is_open(&self, index: usize) -> bool {
        index < LEVEL_FILES.len()
            && (index == 0
                || self.is_solved(index - 1)
                || (index >= 2 && self.is_solved(index - 2)))
    }

    pub fn stars(&self) -> usize {
        (0..LEVEL_FILES.len()).filter(|&i| self.has_star(i)).count()
    }

    pub fn solved(&self) -> usize {
        (0..LEVEL_FILES.len())
            .filter(|&i| self.is_solved(i))
            .count()
    }

    /// The first open level not solved yet, else the first without its
    /// star, else the first level.
    pub fn next_to_play(&self) -> usize {
        let n = LEVEL_FILES.len();
        (0..n)
            .find(|&i| self.is_open(i) && !self.is_solved(i))
            .or_else(|| (0..n).find(|&i| !self.has_star(i)))
            .unwrap_or(0)
    }

    pub fn is_muted(&self) -> bool {
        self.data.muted
    }

    /// Sound on or off (saved). Returns `true` when it is now off.
    pub fn toggle_mute(&mut self) -> bool {
        self.data.muted = !self.data.muted;
        self.save();
        self.data.muted
    }
}

impl Node for Progress {
    fn ready(&mut self, ctx: &mut NodeContext) {
        if self.kit.is_none() {
            let sounds = SoundBank::load(ctx.audio());
            self.kit = Some(Arc::new(Kit::new(&scene::tile_set(), ctx.render(), sounds)));
        }
    }
}

/// The kit of the game's [`Progress`], if there is one.
pub fn kit(ctx: &NodeContext) -> Option<Arc<Kit>> {
    ctx.persistent::<Progress>(PROGRESS)
        .and_then(|p| p.kit.clone())
}

/// Is the sound off? (`false` without a [`Progress`]: editor Play, tests.)
pub fn muted(ctx: &NodeContext) -> bool {
    ctx.persistent::<Progress>(PROGRESS)
        .is_some_and(Progress::is_muted)
}
