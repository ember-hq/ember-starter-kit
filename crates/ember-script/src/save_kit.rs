//! `saves`: the save kit from Luau (ADR-094, round Q5), on
//! [`ember_assets::save_kit`] and the same store as `storage`.
//!
//! | Call | |
//! |---|---|
//! | `saves.setup({ version, backups, every, migrate })` | the data's version, how many backups, how often they roll, the steps from old versions |
//! | `saves.write(slot, data)` | seal and write; the one before rolls back as a backup |
//! | `saves.read(slot)` | the newest whole save, brought up to `version`, and whether a newer one was damaged |
//! | `saves.backup(slot, n)` / `saves.restore(slot, n)` | look at a backup, or put it back |
//! | `saves.erase(slot)` | the slot and all behind it |
//! | `saves.code(slot)` / `saves.import(slot, code)` | one line to copy or keep as a file, and back |
//!
//! Data is what `storage` carries. A migration step is a function from
//! the data of the version before to the data of its own; it may change
//! the table it is given and return nothing.

use crate::bridge::{from_lua, to_lua};
use crate::node::located;
use crate::storage::{Saves, decode, encode};
use ember_assets::save_kit::{KeyStore, MAX_BACKUPS, SaveError, SaveKit, slot_ok};
use mlua::{Function, Lua, Table, Value};
use std::cell::RefCell;
use std::rc::Rc;

const STEPS: &str = "ember_saves_steps";

impl KeyStore for Saves {
    fn get(&self, key: &str) -> Option<String> {
        Saves::get(self, key)
    }
    fn set(&self, key: &str, text: &str) -> bool {
        Saves::set(self, key, text)
    }
    fn remove(&self, key: &str) -> bool {
        Saves::remove(self, key)
    }
}

struct Kit {
    saves: Rc<RefCell<Saves>>,
    kit: RefCell<Option<SaveKit>>,
}

impl Kit {
    /// The kit, made at version 1 if the game never called `setup`.
    fn with<R>(&self, f: impl FnOnce(&mut SaveKit, &Saves) -> R) -> R {
        let saves = self.saves.borrow();
        let mut kit = self.kit.borrow_mut();
        let kit = kit.get_or_insert_with(|| SaveKit::new(&saves.game(), 1));
        f(kit, &saves)
    }
}

fn slot(lua: &Lua, call: &str, slot: &str) -> mlua::Result<()> {
    if slot_ok(slot) {
        Ok(())
    } else {
        Err(located(
            lua,
            format!("`saves.{call}`: {slot:?} is not a slot (1 to 56 letters, digits, `-` or `_`)"),
        ))
    }
}

/// `body`, written at `version`, as data brought up to `to` through the
/// game's steps.
fn bring_up(lua: &Lua, call: &str, version: u32, to: u32, body: &str) -> mlua::Result<Value> {
    let Some(v) = decode(body) else {
        return Ok(Value::Nil);
    };
    let mut data = to_lua(lua, &v)?;
    let steps: Option<Table> = lua.named_registry_value(STEPS)?;
    for next in version + 1..=to {
        let step = match &steps {
            Some(t) => t.raw_get::<Option<Function>>(next)?,
            None => None,
        };
        if let Some(step) = step {
            let got: Value = step.call(data.clone()).map_err(|e| {
                located(
                    lua,
                    format!("`saves.{call}`: the step to version {next}: {e}"),
                )
            })?;
            if !got.is_nil() {
                data = got;
            }
        }
    }
    Ok(data)
}

/// The `saves` table over `saves`.
pub(crate) fn table(lua: &Lua, saves: &Rc<RefCell<Saves>>) -> mlua::Result<Table> {
    let kit = Rc::new(Kit {
        saves: saves.clone(),
        kit: RefCell::new(None),
    });
    let t = lua.create_table()?;

    let k = kit.clone();
    t.raw_set(
        "setup",
        lua.create_function(move |lua, options: Table| {
            let version: u32 = options.get::<Option<u32>>("version")?.unwrap_or(1).max(1);
            let backups: usize = options.get::<Option<usize>>("backups")?.unwrap_or(3);
            if backups > MAX_BACKUPS {
                return Err(located(
                    lua,
                    format!("`saves.setup`: at most {MAX_BACKUPS} backups, not {backups}"),
                ));
            }
            let every: u32 = options.get::<Option<u32>>("every")?.unwrap_or(1);
            let steps: Option<Table> = options.get("migrate")?;
            let kept = lua.create_table()?;
            if let Some(steps) = steps {
                for pair in steps.pairs::<Value, Value>() {
                    let (to, step) = pair?;
                    let (Some(to), Value::Function(_)) = (to.as_u32(), &step) else {
                        return Err(located(
                            lua,
                            "`saves.setup`: `migrate` maps a version to the function that makes it"
                                .into(),
                        ));
                    };
                    kept.raw_set(to, step)?;
                }
            }
            lua.set_named_registry_value(STEPS, kept)?;
            let game = k.saves.borrow().game();
            *k.kit.borrow_mut() = Some(SaveKit::new(&game, version).backups(backups).every(every));
            Ok(())
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "write",
        lua.create_function(move |lua, (name, data): (String, Value)| {
            slot(lua, "write", &name)?;
            let v =
                from_lua(&data).map_err(|e| located(lua, format!("`saves.write`: {name}: {e}")))?;
            let body = encode(&v).ok_or_else(|| {
                located(
                    lua,
                    format!("`saves.write`: {name}: the data cannot be written"),
                )
            })?;
            Ok(k.with(|kit, store| kit.write(store, &name, &body)))
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "read",
        lua.create_function(move |lua, name: String| {
            slot(lua, "read", &name)?;
            let (loaded, to) = k.with(|kit, store| (kit.read_raw(store, &name), kit.version()));
            match loaded {
                Some(l) => Ok((bring_up(lua, "read", l.written, to, &l.body)?, l.damaged)),
                None => Ok((Value::Nil, false)),
            }
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "backup",
        lua.create_function(move |lua, (name, n): (String, usize)| {
            slot(lua, "backup", &name)?;
            let (got, to) = k.with(|kit, store| (kit.backup_raw(store, &name, n), kit.version()));
            match got {
                Ok((version, body)) => bring_up(lua, "backup", version, to, &body),
                Err(_) => Ok(Value::Nil),
            }
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "restore",
        lua.create_function(move |lua, (name, n): (String, usize)| {
            slot(lua, "restore", &name)?;
            Ok(k.with(|kit, store| kit.restore(store, &name, n).is_ok()))
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "erase",
        lua.create_function(move |lua, name: String| {
            slot(lua, "erase", &name)?;
            Ok(k.with(|kit, store| kit.erase(store, &name)))
        })?,
    )?;

    let k = kit.clone();
    t.raw_set(
        "code",
        lua.create_function(move |lua, name: String| {
            slot(lua, "code", &name)?;
            Ok(k.with(|kit, store| kit.code(store, &name)))
        })?,
    )?;

    let k = kit;
    t.raw_set(
        "import",
        lua.create_function(move |lua, (name, code): (String, String)| {
            slot(lua, "import", &name)?;
            let done = k.with(|kit, store| {
                let (_, body) = kit.open_code(&code)?;
                if decode(&body).is_none() {
                    return Err(SaveError::Damaged);
                }
                kit.import(store, &name, &code)
            });
            Ok(match done {
                Ok(_) => (true, None),
                Err(e) => (false, Some(e.to_string())),
            })
        })?,
    )?;
    Ok(t)
}
