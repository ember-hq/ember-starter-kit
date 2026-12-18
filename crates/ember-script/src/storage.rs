//! `storage`: a game's saves from Luau (v0.3 U1), on
//! [`ember_assets::storage`] (ADR-058): `localStorage` on the web, one
//! RON file per key natively.
//!
//! | Call | |
//! |---|---|
//! | `storage.get(key, default?)` | the saved value, or `default` (`nil`) when missing or unreadable |
//! | `storage.set(key, value)` | save `value`; `true` on success, `false` if the write failed; `nil` removes |
//! | `storage.remove(key)` | `true` if the key is gone afterwards |
//! | `storage.has(key)` | whether the key holds a value |
//!
//! A value is anything the bridge carries (`nil`, booleans, numbers,
//! strings, vectors, colours, sequences and string-keyed tables, nested),
//! written as a `Variant` in RON. A key is 1–64 letters, digits, `-`,
//! `_` or `.`, not starting with `.`. A bad key or a value that cannot be
//! saved (a function, a node) is a script error naming the call; a failed
//! write is not: it returns `false`, so a full disk never stops the game.
//!
//! The calls work anywhere, top-level code included: they need no node.
//! A host made without [`LuaHost::with_storage`](crate::LuaHost::with_storage)
//! keeps its saves in memory (tests, tools, the editor's checks).

use crate::bridge::{from_lua, to_lua};
use crate::node::located;
use ember_assets::storage::{Storage, is_valid_key};
use ember_core::Variant;
use mlua::{Lua, Table, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Where a host's saves go.
pub(crate) enum Saves {
    /// Lost with the host.
    Memory(RefCell<HashMap<String, String>>),
    /// The platform's store.
    Store(Storage),
}

impl Default for Saves {
    fn default() -> Self {
        Self::Memory(RefCell::new(HashMap::new()))
    }
}

impl Saves {
    /// The game's name, which its save codes carry: the store's
    /// namespace, or `game` in memory.
    pub(crate) fn game(&self) -> String {
        match self {
            Self::Memory(_) => "game".into(),
            Self::Store(s) => s.namespace().to_string(),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<String> {
        match self {
            Self::Memory(m) => m.borrow().get(key).cloned(),
            Self::Store(s) => s.get(key),
        }
    }

    pub(crate) fn set(&self, key: &str, text: &str) -> bool {
        match self {
            Self::Memory(m) => {
                m.borrow_mut().insert(key.into(), text.into());
                true
            }
            Self::Store(s) => s.set(key, text),
        }
    }

    pub(crate) fn remove(&self, key: &str) -> bool {
        match self {
            Self::Memory(m) => {
                m.borrow_mut().remove(key);
                true
            }
            Self::Store(s) => s.remove(key),
        }
    }
}

/// `value` as saved text: a `Variant` in RON, one line per field.
pub(crate) fn encode(value: &Variant) -> Option<String> {
    ron::ser::to_string_pretty(
        value,
        ron::ser::PrettyConfig::default().new_line("\n".into()),
    )
    .ok()
}

/// Saved text back as a `Variant`; `None` if it is not one.
pub(crate) fn decode(text: &str) -> Option<Variant> {
    ron::from_str(text).ok()
}

fn checked(lua: &Lua, call: &str, key: &str) -> mlua::Result<()> {
    if is_valid_key(key) {
        Ok(())
    } else {
        Err(located(
            lua,
            format!(
                "`storage.{call}`: {key:?} is not a key (1 to 64 letters, digits, `-`, `_` or `.`, not starting with `.`)"
            ),
        ))
    }
}

/// The `storage` table over `saves`.
pub(crate) fn table(lua: &Lua, saves: &Rc<RefCell<Saves>>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = saves.clone();
    t.raw_set(
        "get",
        lua.create_function(move |lua, (key, default): (String, Value)| {
            checked(lua, "get", &key)?;
            let saved = s.borrow().get(&key).and_then(|text| decode(&text));
            match saved {
                Some(v) => to_lua(lua, &v),
                None => Ok(default),
            }
        })?,
    )?;
    let s = saves.clone();
    t.raw_set(
        "set",
        lua.create_function(move |lua, (key, value): (String, Value)| {
            checked(lua, "set", &key)?;
            if value.is_nil() {
                return Ok(s.borrow().remove(&key));
            }
            let v =
                from_lua(&value).map_err(|e| located(lua, format!("`storage.set`: {key}: {e}")))?;
            let text = encode(&v).ok_or_else(|| {
                located(
                    lua,
                    format!("`storage.set`: {key}: the value cannot be written"),
                )
            })?;
            Ok(s.borrow().set(&key, &text))
        })?,
    )?;
    let s = saves.clone();
    t.raw_set(
        "remove",
        lua.create_function(move |lua, key: String| {
            checked(lua, "remove", &key)?;
            Ok(s.borrow().remove(&key))
        })?,
    )?;
    let s = saves.clone();
    t.raw_set(
        "has",
        lua.create_function(move |lua, key: String| {
            checked(lua, "has", &key)?;
            Ok(s.borrow().get(&key).is_some())
        })?,
    )?;
    Ok(t)
}
