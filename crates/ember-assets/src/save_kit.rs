//! The save kit (ADR-094, round Q5): what every game rewrote around
//! [`Storage`](crate::storage::Storage), once.
//!
//! - **A sealed save.** Every save is one text: a first line
//!   `// ember save <game> <version> <checksum>` and the game's body
//!   under it. The checksum (FNV-1a, 64 bits, of the body) notices a
//!   file cut off by a crash or changed by hand; the version is the
//!   game's own number for the shape of its data.
//! - **Rolling backups.** Before a write, the save in a slot goes back
//!   to `<slot>.1`, that one to `<slot>.2`, and so on ([`SaveKit::backups`]),
//!   at most once every [`SaveKit::every`] writes. A damaged save is
//!   never rolled over a good backup.
//! - **The newest good one.** [`SaveKit::read`] gives the slot, or the
//!   first backup that is whole, and says whether it fell back; a damaged
//!   slot is copied aside to `<slot>.bad` first.
//! - **Migrations.** A save of an older version goes through the steps
//!   the game gives ([`SaveKit::migrate`]) up to the current one. A save
//!   of a newer version (a newer build wrote it) is not read, and is
//!   kept: it still rolls back as a backup.
//! - **A save code.** [`SaveKit::code`] is the sealed save deflated and
//!   in base64url (`EMBER1.…`): one line to copy, paste or keep as a
//!   file. [`SaveKit::import`] checks it belongs to this game and writes
//!   it like any save, so the one it replaces becomes a backup.
//!
//! It works over anything with `get`, `set` and `remove` ([`KeyStore`]):
//! a [`Storage`](crate::storage::Storage), or the script host's own.
//!
//! ```ignore
//! use ember_assets::save_kit::SaveKit;
//! use ember_assets::storage::Storage;
//!
//! let store = Storage::for_game("wick");
//! let mut kit = SaveKit::new("wick", 3).backups(5).every(20);
//! kit.write(&store, "slot0", &ron::to_string(&game)?);
//! if let Some(save) = kit.read(&store, "slot0") { /* save.body */ }
//! ```

use std::collections::HashMap;

use crate::storage::{Storage, is_valid_key};

/// Where saves are kept: a key holds a text.
pub trait KeyStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, text: &str) -> bool;
    fn remove(&self, key: &str) -> bool;
}

impl KeyStore for Storage {
    fn get(&self, key: &str) -> Option<String> {
        Storage::get(self, key)
    }
    fn set(&self, key: &str, text: &str) -> bool {
        Storage::set(self, key, text)
    }
    fn remove(&self, key: &str) -> bool {
        Storage::remove(self, key)
    }
}

/// Why a save or a code could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// No save there.
    Missing,
    /// Cut off, changed, or not a save at all.
    Damaged,
    /// A save of another game.
    OtherGame(String),
    /// Written by a newer build: its version is above this one's.
    Newer(u32),
    /// A migration step refused it.
    Migration { to: u32, error: String },
    /// The slot's name leaves no room for its backups' keys.
    BadSlot,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "there is no save there"),
            Self::Damaged => write!(f, "the save is damaged"),
            Self::OtherGame(g) => write!(f, "this is a save of another game ({g})"),
            Self::Newer(v) => write!(
                f,
                "a newer version of the game made this save (version {v})"
            ),
            Self::Migration { to, error } => {
                write!(f, "the save could not be brought to version {to}: {error}")
            }
            Self::BadSlot => write!(
                f,
                "a slot is 1 to 56 letters, digits, `-` or `_`, so its backups have keys too"
            ),
        }
    }
}

impl std::error::Error for SaveError {}

/// A save that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The body, brought to the kit's version.
    pub body: String,
    /// The version it was written in.
    pub written: u32,
    /// 0 for the slot, `n` for backup `n`.
    pub from: usize,
    /// Something newer than what was read could not be read.
    pub damaged: bool,
}

type Step = Box<dyn Fn(&str) -> Result<String, String>>;

/// The save kit of one game. Keep it for the game's life: it counts the
/// writes between backups.
pub struct SaveKit {
    game: String,
    version: u32,
    backups: usize,
    every: u32,
    steps: Vec<(u32, Step)>,
    /// Writes since each slot's last backup; a slot not seen yet rolls on
    /// its first write.
    since: HashMap<String, u32>,
}

impl std::fmt::Debug for SaveKit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveKit")
            .field("game", &self.game)
            .field("version", &self.version)
            .field("backups", &self.backups)
            .field("every", &self.every)
            .field(
                "steps",
                &self.steps.iter().map(|(v, _)| *v).collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// The prefix of every save code: the code's own format, 1.
pub const CODE_PREFIX: &str = "EMBER1.";
/// The most a save may be, inflated from a code: 8 MiB.
pub const MAX_SAVE_BYTES: usize = 8 << 20;
/// The most backups a slot keeps.
pub const MAX_BACKUPS: usize = 9;
const MARK: &str = "// ember save ";

impl SaveKit {
    /// The kit of `game` (its slug, which a save code carries), whose data
    /// is now at `version` (1 or more). Three backups, rolled at every write.
    pub fn new(game: &str, version: u32) -> Self {
        Self {
            game: clean_game(game),
            version: version.max(1),
            backups: 3,
            every: 1,
            steps: Vec::new(),
            since: HashMap::new(),
        }
    }

    /// Builder: keep `n` backups of each slot (0 to [`MAX_BACKUPS`]).
    pub fn backups(mut self, n: usize) -> Self {
        self.backups = n.min(MAX_BACKUPS);
        self
    }

    /// Builder: roll the backups once every `writes` writes of a slot
    /// (an autosave every 30 s and `every(20)`: one backup each 10 min).
    /// The first write of a slot in a session always rolls.
    pub fn every(mut self, writes: u32) -> Self {
        self.every = writes.max(1);
        self
    }

    /// Builder: how a save of version `to - 1` becomes one of version `to`.
    /// Steps run in order from the save's version up to the kit's.
    pub fn migrate(
        mut self,
        to: u32,
        step: impl Fn(&str) -> Result<String, String> + 'static,
    ) -> Self {
        self.steps.retain(|(v, _)| *v != to);
        self.steps.push((to, Box::new(step)));
        self.steps.sort_by_key(|(v, _)| *v);
        self
    }

    pub fn game(&self) -> &str {
        &self.game
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn backup_count(&self) -> usize {
        self.backups
    }

    /// `body` sealed at the kit's version: the text a slot holds.
    pub fn seal(&self, body: &str) -> String {
        seal(&self.game, self.version, body)
    }

    /// A sealed text's version and body, checked; not migrated.
    pub fn open(&self, text: &str) -> Result<(u32, String), SaveError> {
        let (game, version, body) = open(text)?;
        if game != self.game {
            return Err(SaveError::OtherGame(game));
        }
        if version > self.version {
            return Err(SaveError::Newer(version));
        }
        Ok((version, body.to_string()))
    }

    /// `body`, from a save of `version`, brought to the kit's version.
    pub fn bring_up(&self, version: u32, body: String) -> Result<String, SaveError> {
        let mut body = body;
        for (to, step) in &self.steps {
            if *to > version && *to <= self.version {
                body = step(&body).map_err(|error| SaveError::Migration { to: *to, error })?;
            }
        }
        Ok(body)
    }

    /// Writes `body` to `slot`, rolling the backups first when due.
    /// `false` when it could not be written (or the slot is not one).
    pub fn write(&mut self, store: &impl KeyStore, slot: &str, body: &str) -> bool {
        self.put(store, slot, &self.seal(body))
    }

    fn put(&mut self, store: &impl KeyStore, slot: &str, sealed: &str) -> bool {
        if !slot_ok(slot) {
            return false;
        }
        let since = self.since.get(slot).copied();
        if since.is_none_or(|n| n + 1 >= self.every) {
            self.roll(store, slot);
            self.since.insert(slot.to_string(), 0);
        } else if let Some(n) = since {
            self.since.insert(slot.to_string(), n + 1);
        }
        store.set(slot, sealed)
    }

    /// The slot goes back to backup 1, and each backup one further; the
    /// last one falls off. A slot that is not whole stays where it is.
    fn roll(&self, store: &impl KeyStore, slot: &str) {
        if self.backups == 0 {
            return;
        }
        let Some(now) = store.get(slot).filter(|t| open(t).is_ok()) else {
            return;
        };
        for n in (1..self.backups).rev() {
            if let Some(older) = store.get(&backup_key(slot, n)) {
                store.set(&backup_key(slot, n + 1), &older);
            }
        }
        store.set(&backup_key(slot, 1), &now);
    }

    /// The newest save of `slot` that can be read: the slot itself, else
    /// its first whole backup. `None` when there is none.
    pub fn read(&self, store: &impl KeyStore, slot: &str) -> Option<Loaded> {
        self.read_raw(store, slot).and_then(|loaded| {
            let body = self.bring_up(loaded.written, loaded.body).ok()?;
            Some(Loaded { body, ..loaded })
        })
    }

    /// As [`read`](Self::read), without the migrations: the body as it was
    /// written, at `written`.
    pub fn read_raw(&self, store: &impl KeyStore, slot: &str) -> Option<Loaded> {
        if !slot_ok(slot) {
            return None;
        }
        let mut damaged = false;
        for from in 0..=self.backups {
            let key = if from == 0 {
                slot.to_string()
            } else {
                backup_key(slot, from)
            };
            let Some(text) = store.get(&key) else {
                continue;
            };
            match self.open(&text) {
                Ok((written, body)) => {
                    return Some(Loaded {
                        body,
                        written,
                        from,
                        damaged,
                    });
                }
                Err(e) => {
                    if from == 0 && e == SaveError::Damaged {
                        store.set(&format!("{slot}.bad"), &text);
                    }
                    damaged = true;
                }
            }
        }
        None
    }

    /// Backup `n` (1 is the newest) of `slot`, as written.
    pub fn backup_raw(
        &self,
        store: &impl KeyStore,
        slot: &str,
        n: usize,
    ) -> Result<(u32, String), SaveError> {
        if !slot_ok(slot) || n == 0 || n > self.backups {
            return Err(SaveError::Missing);
        }
        let text = store.get(&backup_key(slot, n)).ok_or(SaveError::Missing)?;
        self.open(&text)
    }

    /// Backup `n` of `slot`, brought to the kit's version.
    pub fn backup(&self, store: &impl KeyStore, slot: &str, n: usize) -> Result<String, SaveError> {
        let (version, body) = self.backup_raw(store, slot, n)?;
        self.bring_up(version, body)
    }

    /// Puts backup `n` back in the slot. What was in the slot becomes
    /// backup 1, so nothing is lost (the backups move one place).
    pub fn restore(
        &mut self,
        store: &impl KeyStore,
        slot: &str,
        n: usize,
    ) -> Result<(), SaveError> {
        self.backup_raw(store, slot, n)?;
        let text = store.get(&backup_key(slot, n)).ok_or(SaveError::Missing)?;
        self.since.remove(slot);
        if self.put(store, slot, &text) {
            Ok(())
        } else {
            Err(SaveError::Missing)
        }
    }

    /// Removes the slot, its backups and its damaged copy.
    pub fn erase(&mut self, store: &impl KeyStore, slot: &str) -> bool {
        if !slot_ok(slot) {
            return false;
        }
        self.since.remove(slot);
        let mut ok = store.remove(slot) && store.remove(&format!("{slot}.bad"));
        for n in 1..=MAX_BACKUPS {
            ok &= store.remove(&backup_key(slot, n));
        }
        ok
    }

    /// The save code of what [`read_raw`](Self::read_raw) gives for `slot`.
    pub fn code(&self, store: &impl KeyStore, slot: &str) -> Option<String> {
        let loaded = self.read_raw(store, slot)?;
        Some(to_code(&seal(&self.game, loaded.written, &loaded.body)))
    }

    /// A save code's version and body, checked: this game's, not newer,
    /// and whole. Spaces and line breaks in it are ignored.
    pub fn open_code(&self, code: &str) -> Result<(u32, String), SaveError> {
        self.open(&from_code(code)?)
    }

    /// Writes a save code into `slot`, as it was sealed. The save it
    /// replaces rolls back to backup 1. Gives the code's version.
    pub fn import(
        &mut self,
        store: &impl KeyStore,
        slot: &str,
        code: &str,
    ) -> Result<u32, SaveError> {
        if !slot_ok(slot) {
            return Err(SaveError::BadSlot);
        }
        let text = from_code(code)?;
        let (version, body) = self.open(&text)?;
        self.bring_up(version, body)?;
        self.since.remove(slot);
        if self.put(store, slot, &text) {
            Ok(version)
        } else {
            Err(SaveError::Missing)
        }
    }
}

/// Whether `slot` and its backups' and damaged copy's keys are all keys.
pub fn slot_ok(slot: &str) -> bool {
    is_valid_key(slot) && !slot.contains('.') && is_valid_key(&format!("{slot}.bad"))
}

fn backup_key(slot: &str, n: usize) -> String {
    format!("{slot}.{n}")
}

/// A game's name as a save carries it: no spaces, never empty.
fn clean_game(game: &str) -> String {
    let g: String = game.chars().filter(|c| !c.is_whitespace()).collect();
    if g.is_empty() { "game".into() } else { g }
}

/// FNV-1a, 64 bits (the one Wick's saves already use).
pub fn checksum(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

fn seal(game: &str, version: u32, body: &str) -> String {
    format!("{MARK}{game} {version} {:016x}\n{body}", checksum(body))
}

fn open(text: &str) -> Result<(String, u32, &str), SaveError> {
    let rest = text.strip_prefix(MARK).ok_or(SaveError::Damaged)?;
    let (head, body) = rest.split_once('\n').ok_or(SaveError::Damaged)?;
    let mut words = head.split(' ');
    let (Some(game), Some(version), Some(sum), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(SaveError::Damaged);
    };
    let version: u32 = version.parse().map_err(|_| SaveError::Damaged)?;
    if format!("{:016x}", checksum(body)) != sum {
        return Err(SaveError::Damaged);
    }
    Ok((game.to_string(), version, body))
}

/// A sealed save as one line: deflated, base64url, after [`CODE_PREFIX`].
pub fn to_code(sealed: &str) -> String {
    let packed = miniz_oxide::deflate::compress_to_vec(sealed.as_bytes(), 9);
    format!("{CODE_PREFIX}{}", base64url(&packed))
}

/// A save code back as the sealed text (not yet checked).
pub fn from_code(code: &str) -> Result<String, SaveError> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let data = code.strip_prefix(CODE_PREFIX).ok_or(SaveError::Damaged)?;
    let packed = unbase64url(data).ok_or(SaveError::Damaged)?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_SAVE_BYTES)
        .map_err(|_| SaveError::Damaged)?;
    String::from_utf8(bytes).map_err(|_| SaveError::Damaged)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn unbase64url(text: &str) -> Option<Vec<u8>> {
    if text.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            let v = ALPHABET.iter().position(|a| a == c)? as u32;
            n |= v << (18 - 6 * i);
        }
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, String>>);

    impl KeyStore for Memory {
        fn get(&self, key: &str) -> Option<String> {
            self.0.borrow().get(key).cloned()
        }
        fn set(&self, key: &str, text: &str) -> bool {
            self.0.borrow_mut().insert(key.into(), text.into());
            true
        }
        fn remove(&self, key: &str) -> bool {
            self.0.borrow_mut().remove(key);
            true
        }
    }

    impl Memory {
        fn body(&self, key: &str) -> Option<String> {
            self.get(key).map(|t| open(&t).unwrap().2.to_string())
        }
    }

    #[test]
    fn a_save_reads_back_sealed_with_its_game_and_version() {
        let store = Memory::default();
        let mut kit = SaveKit::new("butterpaws", 2);
        assert!(kit.write(&store, "slot", "(money: 5)"));
        let text = store.get("slot").unwrap();
        assert!(text.starts_with("// ember save butterpaws 2 "), "{text}");
        let got = kit.read(&store, "slot").unwrap();
        assert_eq!(
            got,
            Loaded {
                body: "(money: 5)".into(),
                written: 2,
                from: 0,
                damaged: false
            }
        );
    }

    #[test]
    fn backups_roll_and_the_last_falls_off() {
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1).backups(2);
        for body in ["a", "b", "c", "d"] {
            kit.write(&store, "s", body);
        }
        assert_eq!(store.body("s").as_deref(), Some("d"));
        assert_eq!(store.body("s.1").as_deref(), Some("c"));
        assert_eq!(store.body("s.2").as_deref(), Some("b"));
        assert_eq!(store.get("s.3"), None);
    }

    #[test]
    fn backups_roll_once_every_n_writes_and_first_in_a_session() {
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1).every(3);
        for body in ["a", "b", "c", "d", "e"] {
            kit.write(&store, "s", body);
        }
        // a (roll: nothing), b, c, d (roll: c back), e
        assert_eq!(store.body("s.1").as_deref(), Some("c"));
        assert_eq!(store.get("s.2"), None);
        // A new session rolls on its first write.
        let mut kit = SaveKit::new("g", 1).every(3);
        kit.write(&store, "s", "f");
        assert_eq!(store.body("s.1").as_deref(), Some("e"));
        assert_eq!(store.body("s.2").as_deref(), Some("c"));
    }

    #[test]
    fn a_damaged_slot_falls_back_is_kept_aside_and_never_rolled() {
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1);
        kit.write(&store, "s", "good");
        kit.write(&store, "s", "newer");
        let cut = store.get("s").unwrap().replace("newer", "newe");
        store.set("s", &cut);
        let got = kit.read(&store, "s").unwrap();
        assert_eq!(
            (got.body.as_str(), got.from, got.damaged),
            ("good", 1, true)
        );
        assert_eq!(store.get("s.bad"), Some(cut));
        // The next write does not push the damaged one over the good backup.
        let mut kit = SaveKit::new("g", 1);
        kit.write(&store, "s", "next");
        assert_eq!(store.body("s.1").as_deref(), Some("good"));
    }

    #[test]
    fn old_saves_go_through_each_step_and_newer_ones_are_kept() {
        let store = Memory::default();
        let mut v1 = SaveKit::new("g", 1);
        v1.write(&store, "s", "x");
        let kit = SaveKit::new("g", 3)
            .migrate(3, |b| Ok(format!("{b}+3")))
            .migrate(2, |b| Ok(format!("{b}+2")));
        let got = kit.read(&store, "s").unwrap();
        assert_eq!((got.body.as_str(), got.written), ("x+2+3", 1));
        // A version 3 build's save in a version 1 build: not read, and kept.
        let mut v3 = SaveKit::new("g", 3);
        v3.write(&store, "s", "from the future");
        assert_eq!(v1.read(&store, "s").map(|l| l.body), Some("x".into()));
        v1.write(&store, "s", "older build");
        assert_eq!(v3.read(&store, "s").unwrap().body, "older build");
        assert_eq!(store.body("s.1").as_deref(), Some("from the future"));
    }

    #[test]
    fn a_refused_step_is_an_error_not_a_save() {
        let store = Memory::default();
        SaveKit::new("g", 1).write(&store, "s", "x");
        let kit = SaveKit::new("g", 2).migrate(2, |_| Err("no wings".into()));
        assert_eq!(kit.read(&store, "s"), None);
        let (v, _) = kit
            .read_raw(&store, "s")
            .map(|l| (l.written, l.body))
            .unwrap();
        assert_eq!(v, 1);
    }

    #[test]
    fn restore_puts_a_backup_back_and_keeps_what_was_there() {
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1);
        for body in ["a", "b", "c"] {
            kit.write(&store, "s", body);
        }
        kit.restore(&store, "s", 2).unwrap();
        assert_eq!(store.body("s").as_deref(), Some("a"));
        assert_eq!(store.body("s.1").as_deref(), Some("c"));
        assert_eq!(store.body("s.2").as_deref(), Some("b"));
        assert_eq!(kit.restore(&store, "s", 7), Err(SaveError::Missing));
    }

    #[test]
    fn a_code_carries_a_save_to_another_store_and_keeps_the_old_one() {
        let demo = Memory::default();
        let mut kit = SaveKit::new("wick", 1);
        let body = "(depth: 1, dug: [1, 2, 3])".repeat(50);
        kit.write(&demo, "slot0", &body);
        let code = kit.code(&demo, "slot0").unwrap();
        assert!(
            code.starts_with(CODE_PREFIX) && code.len() < body.len(),
            "{}",
            code.len()
        );
        assert!(
            code.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        );

        let full = Memory::default();
        let mut full_kit = SaveKit::new("wick", 2).migrate(2, |b| Ok(format!("{b}!")));
        full_kit.write(&full, "slot0", "a game in play");
        // Pasted from a chat: wrapped and with spaces.
        let pasted = format!("  {}\n{}  ", &code[..20], &code[20..]);
        assert_eq!(full_kit.import(&full, "slot0", &pasted), Ok(1));
        assert_eq!(
            full_kit.read(&full, "slot0").unwrap().body,
            format!("{body}!")
        );
        assert_eq!(full.body("slot0.1").as_deref(), Some("a game in play"));
    }

    #[test]
    fn a_wrong_code_is_refused_for_what_it_is() {
        let store = Memory::default();
        let mut wick = SaveKit::new("wick", 1);
        let mut other = SaveKit::new("afterglow", 1);
        other.write(&store, "s", "x");
        let code = other.code(&store, "s").unwrap();
        assert_eq!(
            wick.import(&store, "t", &code),
            Err(SaveError::OtherGame("afterglow".into()))
        );
        let mut bad = code.clone();
        bad.replace_range(10..11, if &code[10..11] == "A" { "B" } else { "A" });
        assert_eq!(
            wick.import(&store, "t", &bad).unwrap_err(),
            SaveError::Damaged
        );
        assert_eq!(wick.import(&store, "t", "hello"), Err(SaveError::Damaged));
        let newer = SaveKit::new("wick", 5).seal("x");
        assert_eq!(
            wick.import(&store, "t", &to_code(&newer)),
            Err(SaveError::Newer(5))
        );
        assert_eq!(store.get("t"), None);
    }

    #[test]
    fn base64url_round_trips_every_length() {
        for len in 0..40 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(unbase64url(&base64url(&bytes)).unwrap(), bytes, "{len}");
        }
        assert_eq!(base64url(b"Man"), "TWFu");
        assert_eq!(base64url(b"Ma"), "TWE");
        assert_eq!(unbase64url("T"), None);
        assert_eq!(unbase64url("TW=u"), None);
    }

    #[test]
    fn slots_leave_room_for_their_backups() {
        assert!(slot_ok("slot0") && slot_ok("night-2"));
        assert!(!slot_ok("a.b") && !slot_ok("") && !slot_ok(&"x".repeat(61)));
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1);
        assert!(!kit.write(&store, "a.b", "x"));
    }

    #[test]
    fn erase_takes_the_slot_and_everything_behind_it() {
        let store = Memory::default();
        let mut kit = SaveKit::new("g", 1);
        for body in ["a", "b", "c"] {
            kit.write(&store, "s", body);
        }
        store.set("keep", "other");
        assert!(kit.erase(&store, "s"));
        assert_eq!(store.0.borrow().keys().collect::<Vec<_>>(), ["keep"]);
    }
}
