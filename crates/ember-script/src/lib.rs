//! Ember's script VM (ADR-068): sandboxed [Luau](https://luau.org) through
//! `mlua`, chosen by spike S0.
//!
//! S0 kept the VM, its sandbox, per-script environments and errors that
//! name the file and line. S1 adds [`LuaHost`], the tree's script host:
//! scripts attached to nodes, `self`, exported fields; then node handles,
//! signals by name, the `input` / `tree` / `audio` / `time` tables and
//! `require` (S1 session 2); a game's saves through `storage` (v0.3 U1).
//! Hot reload comes in S2.
//!
//! - [`ScriptVm::new`] opens Luau with only `math`, `string`, `table` and
//!   `vector` (plus Luau's base functions), then sandboxes it: the libraries and the globals
//!   the engine registered become read-only.
//! - [`ScriptVm::load`] compiles one script file into its own environment, so
//!   two scripts never see each other's globals. Loading the same path again
//!   is a reload: the new [`Script`] replaces the old one.
//! - Errors are [`ScriptError`]s carrying `path:line: message`; a failing
//!   script never panics the game.
//!
//! On the web (`wasm32-unknown-unknown`) Luau's C++ is compiled with the WASI
//! SDK and needs `web/wasi_shim.js` in the page; see `web/wasi-env.sh`.

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod wasi_alloc;

mod api;
pub mod bridge;
mod complete;
pub mod console;
/// The `demo` table: a script that plays the editor's UI (v0.4).
#[cfg(not(target_arch = "wasm32"))]
pub mod demo;
/// The editor's Luau API (ADR-091): native only, as the editor is.
#[cfg(not(target_arch = "wasm32"))]
pub mod editor;
mod export_docs;
mod host;
mod late;
mod node;
pub mod reference;
mod save_kit;
mod storage;

pub use export_docs::export_docs;
pub use host::{LuaHost, LuauSource, ScriptInfo};

use mlua::{Function, IntoLuaMulti, Lua, LuaOptions, StdLib, Table};

pub use mlua;

/// A script error: compile or runtime, with the file and line in `message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub message: String,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ScriptError {}

impl From<mlua::Error> for ScriptError {
    fn from(e: mlua::Error) -> Self {
        // The first line is `path:line: message` (the rest is a traceback);
        // mlua's "runtime error: " / "syntax error: " prefix is dropped.
        let text = e.to_string();
        let first = text.lines().next().unwrap_or("");
        let message = ["runtime error: ", "syntax error: "]
            .iter()
            .find_map(|p| first.strip_prefix(p))
            .unwrap_or(first);
        Self {
            message: message.to_string(),
        }
    }
}

pub type Result<T> = std::result::Result<T, ScriptError>;

/// One Luau VM shared by every script of a game.
pub struct ScriptVm {
    lua: Lua,
    sandboxed: bool,
}

impl ScriptVm {
    /// A VM with the safe libraries only: no `os`, `io`, `debug`, `require`,
    /// `loadstring`, `getfenv` / `setfenv`.
    /// Register the engine API with [`ScriptVm::set_global`], then call
    /// [`ScriptVm::seal`] before loading scripts.
    pub fn new() -> Result<Self> {
        let libs = StdLib::MATH | StdLib::STRING | StdLib::TABLE | StdLib::VECTOR;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        // mlua installs a filesystem `require`; scripts get none here (the
        // `LuaHost` adds one limited to `scripts/`). Code loading and
        // environment access go too.
        for name in ["require", "loadstring", "getfenv", "setfenv"] {
            lua.globals().raw_set(name, mlua::Nil)?;
        }
        Ok(Self {
            lua,
            sandboxed: false,
        })
    }

    /// The raw VM, for binding engine types (`UserData`) in S1.
    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// Adds an engine global (a function or a table) before [`ScriptVm::seal`].
    pub fn set_global(&self, name: &str, value: impl mlua::IntoLua) -> Result<()> {
        if self.sandboxed {
            return Err(ScriptError {
                message: format!("`{name}`: the engine API is sealed"),
            });
        }
        self.lua.globals().set(name, value)?;
        Ok(())
    }

    /// Makes the libraries and engine globals read-only (Luau's sandbox).
    pub fn seal(&mut self) -> Result<()> {
        self.lua.sandbox(true)?;
        self.sandboxed = true;
        Ok(())
    }

    /// Compiles and runs `source` as `path` (e.g. `scripts/player.luau`) in a
    /// fresh environment that reads the globals but writes to itself.
    pub fn load(&mut self, path: &str, source: &str) -> Result<Script> {
        if !self.sandboxed {
            self.seal()?;
        }
        let env = self.lua.create_table()?;
        let meta = self.lua.create_table()?;
        meta.raw_set("__index", self.lua.globals())?;
        env.set_metatable(Some(meta))?;
        self.lua
            .load(source)
            .set_name(format!("@{path}"))
            .set_environment(env.clone())
            .exec()?;
        Ok(Script {
            path: path.to_string(),
            env,
        })
    }

    /// Evaluates an expression in the sandbox (tests and the editor console).
    pub fn eval<R: mlua::FromLua>(&self, source: &str) -> Result<R> {
        Ok(self.lua.load(source).set_name("=console").eval()?)
    }
}

/// One loaded script file: its environment and the functions it defined.
#[derive(Debug)]
pub struct Script {
    path: String,
    env: Table,
}

impl Script {
    pub fn path(&self) -> &str {
        &self.path
    }

    /// A global the script set at its top level (`export`, `signals`).
    pub fn global<T: mlua::FromLua>(&self, name: &str) -> Option<T> {
        self.env.raw_get::<T>(name).ok()
    }

    /// The functions the script defines at its top level, sorted: what a
    /// scene connection may call (`ready`, `on_body_entered`…).
    pub fn functions(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .env
            .pairs::<mlua::Value, mlua::Value>()
            .filter_map(|pair| {
                let (k, v) = pair.ok()?;
                match (k, v) {
                    (mlua::Value::String(k), mlua::Value::Function(_)) => {
                        Some(k.to_str().ok()?.to_string())
                    }
                    _ => None,
                }
            })
            .collect();
        names.sort();
        names
    }

    /// The function the script defined as `name` (`ready`, `process`, …).
    pub fn function(&self, name: &str) -> Option<Function> {
        self.env.raw_get::<Option<Function>>(name).ok().flatten()
    }

    /// Calls `name` if the script defines it; `Ok(false)` if it doesn't.
    pub fn call(&self, name: &str, args: impl IntoLuaMulti) -> Result<bool> {
        match self.function(name) {
            Some(f) => {
                f.call::<()>(args)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}
