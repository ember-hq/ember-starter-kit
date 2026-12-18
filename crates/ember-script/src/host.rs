//! `LuaHost`: runs the scripts attached to nodes (ADR-068), as the
//! tree's [`ScriptHost`].
//!
//! A script file is loaded once and shared by every node that uses it;
//! each node gets an *instance*: a `self` handle and a table of its own
//! fields. The file's top-level locals are therefore shared by all its
//! nodes: per-node state goes on `self`.
//!
//! ```lua
//! -- scripts/bob.luau
//! export = { speed = 2, height = 8 }
//! signals = { "bounced" }
//!
//! function ready(self)
//!   self.base = self.position        -- a field of this node's own
//!   self:connect("Timer", "timeout", "on_timeout")
//! end
//!
//! function process(self, dt)
//!   self.t = (self.t or 0) + dt
//!   self.position = self.base + vec2(0, math.sin(self.t * self.speed) * self.height)
//! end
//!
//! function on_timeout(self)
//!   self:emit("bounced", self.position)
//! end
//! ```
//!
//! `self.key` reads the node's property `key` (`position`, `color`, …)
//! if it has one, then a method of `self` (`emit`, `connect`,
//! `get_node`, `call`, `free`), else the instance's field (exports
//! included). Writing works the same way; a property only takes a value
//! of its kind. An export named like a property of its node, or like a
//! method, is therefore hidden by it: the host warns, once per file and
//! name. `self` works only inside the node's own callbacks; other nodes are reached through
//! node handles (`self:get_node`, `tree.find`). The engine tables
//! (`input`, `tree`, `audio`, `time`)
//! and `require` are in `api.rs`; `storage` is in `storage.rs`.

use crate::bridge::{from_lua, from_lua_like, to_lua};
use crate::node::{NodeHandle, Own, arg_to_lua, located};
use crate::{Script, ScriptError, ScriptVm};
use ember_assets::{Asset, AssetError, AssetLoadContext, AssetServer, AudioClip, Handle};
use ember_core::{ClassDB, Variant};
use ember_scene::{Callback, ConsoleReply, Node, NodeContext, NodeId, ScriptArg, ScriptHost};
use mlua::{AnyUserData, Function, Lua, MultiValue, Table, Value, VmState};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A `.luau` file as an asset: its text.
pub struct LuauSource(pub String);

impl Asset for LuauSource {
    fn extensions() -> &'static [&'static str] {
        &["luau", "lua"]
    }

    fn load(bytes: &[u8], _ctx: &mut AssetLoadContext) -> Result<Self, AssetError> {
        String::from_utf8(bytes.to_vec())
            .map(Self)
            .map_err(|e| AssetError::Parse(e.to_string()))
    }
}

/// Where script files come from: a path → its text.
type Source = Box<dyn Fn(&str) -> Option<String>>;

/// The node a callback runs on, while it runs. Raw pointers: the borrows
/// live in `ScriptHost::call`'s arguments, and the Lua side reaches them
/// only between the frame being set and restored around one Lua call
/// (checked on every access, see [`Shared::with_ctx`]).
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub instance: u64,
    pub id: NodeId,
    pub node: *mut dyn Node,
    pub ctx: *mut NodeContext<'static>,
}

/// Where a host's `print` writes (`LuaHost::with_print`).
pub(crate) type PrintSink = Box<dyn Fn(&str)>;

/// One loaded file.
pub(crate) struct Loaded {
    pub script: Script,
    /// The text it was compiled from (hot reload compares it, U2).
    pub text: String,
    /// `export = { … }`: the defaults, by name.
    pub exports: BTreeMap<String, Variant>,
    /// `signals = { … }`: the signals it may emit.
    pub signals: Vec<String>,
}

pub(crate) struct Instance {
    loaded: Rc<Loaded>,
    fields: Table,
    this: AnyUserData,
    /// Its exports were compared with its node's properties
    /// (`LuaHost::warn_hidden_exports`); a hot reload clears it.
    checked: bool,
}

/// What the host and the Lua side share: the running frame, the files,
/// and what the engine tables need.
pub(crate) struct Shared {
    pub lua: Lua,
    pub frame: Cell<Option<Frame>>,
    vm: RefCell<ScriptVm>,
    pub source: Source,
    files: RefCell<HashMap<String, Rc<Loaded>>>,
    /// For `tree.spawn`.
    pub classes: RefCell<Option<Arc<ClassDB>>>,
    /// Clips `audio.play` loaded, kept so they stay loaded.
    pub clips: RefCell<HashMap<String, Handle<AudioClip>>>,
    /// `require`d modules' results, and the ones loading now.
    pub modules: RefCell<HashMap<String, Value>>,
    /// The text each `require`d module was run from (hot reload, U2).
    pub module_texts: RefCell<HashMap<String, String>>,
    pub requiring: RefCell<Vec<String>>,
    /// The node methods, looked up by node handles' `__index`.
    pub methods: RefCell<Option<Table>>,
    /// The methods looked up last (`late.rs`).
    pub late: RefCell<Option<Table>>,
    /// Live instances, by id.
    pub instances: RefCell<HashMap<u64, Instance>>,
    /// The (file, export) pairs already warned about.
    warned: RefCell<HashSet<(String, String)>>,
    /// Where `print` writes; stdout when `None`.
    pub print: RefCell<Option<PrintSink>>,
    /// While a console line runs, what it prints (D2).
    pub capture: RefCell<Option<Vec<String>>>,
    /// The console's own environment, made on its first line.
    console_env: RefCell<Option<Table>>,
    /// Where `storage` saves (memory until `LuaHost::with_storage`).
    pub saves: Rc<RefCell<crate::storage::Saves>>,
    /// How long one entry into Lua may run (`LuaHost::with_time_limit`).
    limit: Cell<Option<Duration>>,
    /// When the running entry has to be done.
    deadline: Rc<Cell<Option<Instant>>>,
}

impl Shared {
    /// Run `f`, one entry into Lua, under the time limit if there is
    /// one. An entry inside another shares its deadline.
    fn timed<R>(&self, f: impl FnOnce() -> R) -> R {
        let Some(limit) = self.limit.get().filter(|_| self.deadline.get().is_none()) else {
            return f();
        };
        self.deadline.set(Some(Instant::now() + limit));
        let result = f();
        self.deadline.set(None);
        result
    }

    /// Lend the running callback's context to `f`. `f` may call back
    /// into Lua only through the context it is given (a script method
    /// call sets a frame of its own from it).
    pub fn with_ctx<R>(&self, f: impl FnOnce(&mut NodeContext, Frame) -> R) -> mlua::Result<R> {
        match self.frame.get() {
            // SAFETY: the frame is set only while `LuaHost::run` holds
            // `&mut NodeContext` and is blocked in the Lua call that got
            // us here; it is restored before `run` returns. A nested
            // call through `f`'s context sets its own frame from that
            // reborrow and restores this one after.
            Some(frame) => Ok(f(unsafe { &mut *frame.ctx }, frame)),
            None => Err(located(
                &self.lua,
                "the engine is only reachable inside a node's callbacks".into(),
            )),
        }
    }

    /// `instance`'s fields and file.
    pub fn own(&self, instance: u64) -> Option<Own> {
        self.instances.borrow().get(&instance).map(|i| Own {
            fields: i.fields.clone(),
            loaded: i.loaded.clone(),
        })
    }

    /// Load `path` once.
    pub fn file(&self, path: &str) -> Result<Rc<Loaded>, String> {
        if let Some(loaded) = self.files.borrow().get(path) {
            return Ok(loaded.clone());
        }
        let text = (self.source)(path).ok_or_else(|| format!("{path}: script not found"))?;
        let loaded = self.compile(path, text)?;
        self.files
            .borrow_mut()
            .insert(path.to_string(), loaded.clone());
        Ok(loaded)
    }

    /// Compile `text` as file `path`, not cached.
    fn compile(&self, path: &str, text: String) -> Result<Rc<Loaded>, String> {
        let script = self
            .timed(|| self.vm.borrow_mut().load(path, &text))
            .map_err(|e| e.message)?;
        let exports = read_exports(&script).map_err(|e| format!("{path}: {e}"))?;
        let signals = read_signals(&script).map_err(|e| format!("{path}: {e}"))?;
        Ok(Rc::new(Loaded {
            script,
            text,
            exports,
            signals,
        }))
    }
}

/// What [`LuaHost::reload_changed`] did with one file.
pub type Reloaded = ember_scene::ScriptReload;

fn read_exports(script: &Script) -> Result<BTreeMap<String, Variant>, String> {
    let Some(table) = script.global::<Option<Table>>("export").flatten() else {
        return Ok(BTreeMap::new());
    };
    let mut exports = BTreeMap::new();
    for pair in table.pairs::<String, Value>() {
        let (key, value) = pair.map_err(|_| "`export` keys must be names".to_string())?;
        let v = from_lua(&value).map_err(|e| format!("`export.{key}`: {e}"))?;
        exports.insert(key, v);
    }
    Ok(exports)
}

fn read_signals(script: &Script) -> Result<Vec<String>, String> {
    let Some(value) = script.global::<Option<Value>>("signals").flatten() else {
        return Ok(Vec::new());
    };
    let shape = || "`signals` must be a list of names: signals = { \"hit\" }".to_string();
    let Value::Table(table) = value else {
        return Err(shape());
    };
    let mut names = Vec::new();
    for i in 1..=table.raw_len() {
        let Ok(Value::String(name)) = table.raw_get::<Value>(i) else {
            return Err(shape());
        };
        let name = name.to_string_lossy();
        if ember_scene::script::is_engine_signal(&name) {
            return Err(format!(
                "`signals`: `{name}` is an engine signal's name; pick another"
            ));
        }
        names.push(name);
    }
    if table.pairs::<Value, Value>().count() != names.len() {
        return Err(shape());
    }
    Ok(names)
}

/// What [`LuaHost::describe`] reads from a script.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptInfo {
    pub exports: BTreeMap<String, Variant>,
    /// What each export does, from the comments in `export = { … }`
    /// ([`export_docs`](crate::export_docs)), by name.
    pub docs: BTreeMap<String, String>,
    pub signals: Vec<String>,
    pub functions: Vec<String>,
}

/// Runs scripts for a tree (ADR-068): give it to the loop with
/// `SceneLoop::with_scripts(Box::new(host))`.
pub struct LuaHost {
    shared: Rc<Shared>,
    next: Cell<u64>,
}

impl LuaHost {
    /// A host that reads script files through `source` (a path from the
    /// project root → its text, `None` when missing).
    pub fn new(source: impl Fn(&str) -> Option<String> + 'static) -> crate::Result<Self> {
        let vm = ScriptVm::new()?;
        let shared = Rc::new(Shared {
            lua: vm.lua().clone(),
            frame: Cell::new(None),
            vm: RefCell::new(vm),
            source: Box::new(source),
            files: RefCell::new(HashMap::new()),
            classes: RefCell::new(None),
            clips: RefCell::new(HashMap::new()),
            modules: RefCell::new(HashMap::new()),
            module_texts: RefCell::new(HashMap::new()),
            requiring: RefCell::new(Vec::new()),
            methods: RefCell::new(None),
            late: RefCell::new(None),
            instances: RefCell::new(HashMap::new()),
            warned: RefCell::default(),
            print: RefCell::new(None),
            capture: RefCell::new(None),
            console_env: RefCell::new(None),
            saves: Rc::default(),
            limit: Cell::new(None),
            deadline: Rc::default(),
        });
        crate::api::register(&shared.vm.borrow(), &shared)?;
        let methods = crate::node::methods(&shared)?;
        *shared.methods.borrow_mut() = Some(methods);
        let late = crate::late::table(&shared)?;
        *shared.late.borrow_mut() = Some(late);
        shared.vm.borrow_mut().seal()?;
        Ok(Self {
            shared,
            next: Cell::new(1),
        })
    }

    /// A host that loads `.luau` files through `assets` (from its root).
    pub fn with_assets(assets: Arc<AssetServer>) -> crate::Result<Self> {
        Self::new(move |path| {
            let handle = assets.load::<LuauSource>(path).ok()?;
            let text = handle.get().0.clone();
            Some(text)
        })
    }

    /// A host over scripts held in memory (tests, tools).
    pub fn from_sources<'a>(
        sources: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> crate::Result<Self> {
        let map: HashMap<String, String> = sources
            .into_iter()
            .map(|(p, s)| (p.to_string(), s.to_string()))
            .collect();
        Self::new(move |path| map.get(path).cloned())
    }

    /// Builder: send what scripts `print` to `sink` (one call per
    /// `print`, its arguments joined by tabs) instead of stdout. The
    /// editor's Output panel reads them (v0.3 E7).
    pub fn with_print(self, sink: impl Fn(&str) + 'static) -> Self {
        *self.shared.print.borrow_mut() = Some(Box::new(sink));
        self
    }

    /// Builder: `storage` saves to `store` (`Storage::for_game(slug)`
    /// for a game) instead of memory (v0.3 U1).
    pub fn with_storage(self, store: ember_assets::storage::Storage) -> Self {
        *self.shared.saves.borrow_mut() = crate::storage::Saves::Store(store);
        self
    }

    /// Builder: stop a script that runs for more than `limit` in one go
    /// (its top level, or one callback) with a script error. Without it
    /// a loop that never ends hangs the program: the editor sets one.
    /// Costs a little on every turn of a loop. Native only: the web has
    /// no clock to ask here.
    pub fn with_time_limit(self, limit: Duration) -> Self {
        self.shared.limit.set(Some(limit));
        let deadline = self.shared.deadline.clone();
        self.shared.lua.set_interrupt(move |lua| {
            if deadline.get().is_some_and(|at| Instant::now() >= at) {
                return Err(located(
                    lua,
                    format!(
                        "ran for more than {} s without stopping (a loop that never ends?)",
                        limit.as_secs_f32()
                    ),
                ));
            }
            Ok(VmState::Continue)
        });
        self
    }

    /// Builder: start `math.random` from `seed`, so two runs draw the
    /// same numbers (`ember-editor play`, D5). Without it Luau seeds
    /// from the clock and the VM's address.
    pub fn with_random_seed(self, seed: u32) -> Self {
        let seeded = self
            .shared
            .lua
            .globals()
            .get::<mlua::Table>("math")
            .and_then(|math| math.get::<mlua::Function>("randomseed"))
            .and_then(|randomseed| randomseed.call::<()>(seed));
        if let Err(e) = seeded {
            ember_core::log_warn!("⚠️  math.randomseed: {e}");
        }
        self
    }

    /// Builder: the classes `tree.spawn` builds scenes with (the loop's
    /// `ClassDB`). Without them, `tree.spawn` is an error.
    pub fn with_classes(self, classes: Arc<ClassDB>) -> Self {
        *self.shared.classes.borrow_mut() = Some(classes);
        self
    }

    /// What the script at `path` declares, without running it on a
    /// node: its exports with their defaults, the signals it may emit,
    /// and its top-level functions (the editor's inspector and Signals
    /// tab, v0.3 E4).
    pub fn describe(&self, path: &str) -> Result<ScriptInfo, String> {
        let loaded = self.shared.file(path)?;
        Ok(ScriptInfo {
            exports: loaded.exports.clone(),
            docs: crate::export_docs(&loaded.text),
            signals: loaded.signals.clone(),
            functions: loaded.script.functions(),
        })
    }

    /// What the engine registered in the VM, for the API reference's
    /// check (`reference.rs`): global functions and tables that plain
    /// Luau does not have (and `print`), each table's functions, and the
    /// node methods.
    #[doc(hidden)]
    pub fn registered(&self) -> Vec<(crate::reference::Scope, String)> {
        use crate::reference::Scope;
        let plain = ScriptVm::new().expect("a plain VM");
        let plain = plain.lua().globals();
        let mut out = Vec::new();
        // The sandbox puts the globals behind a proxy's `__index`.
        let mut layers = vec![self.shared.lua.globals()];
        while let Some(Ok(Value::Table(next))) = layers
            .last()
            .and_then(|t| t.metatable())
            .map(|m| m.raw_get::<Value>("__index"))
        {
            layers.push(next);
        }
        let mut seen = std::collections::HashSet::new();
        let pairs = layers
            .iter()
            .flat_map(|t| t.pairs::<String, Value>().flatten().collect::<Vec<_>>());
        for (name, value) in pairs {
            if !seen.insert(name.clone()) {
                continue;
            }
            let ours =
                name == "print" || matches!(plain.raw_get::<Value>(name.as_str()), Ok(Value::Nil));
            if !ours {
                continue;
            }
            match value {
                Value::Function(_) => out.push((Scope::Global, name)),
                Value::Table(t) => {
                    let scope: &'static str = Box::leak(name.clone().into_boxed_str());
                    for (key, _) in t.pairs::<String, Value>().flatten() {
                        out.push((Scope::Table(scope), key));
                    }
                }
                _ => {}
            }
        }
        if let Some(methods) = self.shared.methods.borrow().as_ref() {
            for (key, _) in methods.pairs::<String, Value>().flatten() {
                out.push((Scope::Node, key));
            }
        }
        let late = self.shared.late.borrow();
        for (class, name) in crate::late::all() {
            let made = late
                .as_ref()
                .is_some_and(|t| matches!(t.raw_get::<Value>(name), Ok(Value::Function(_))));
            if made {
                out.push((class.map_or(Scope::Node, Scope::Class), name.to_string()));
            }
        }
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }

    /// Live instances (one per scripted node that ran).
    pub fn instances(&self) -> usize {
        self.shared.instances.borrow().len()
    }

    /// Hot reload (v0.3 U2): read every loaded script and `require`d
    /// module again through the host's source, and swap in the ones
    /// whose text changed. A changed module is run again on its next
    /// `require`, and every script is recompiled so its top level
    /// requires it afresh.
    ///
    /// A recompiled script's instances keep their fields (the game's
    /// state) and get the new functions; an export the new text adds
    /// starts at its default. A file that no longer compiles keeps its
    /// old code and is reported with its error; a file that is gone is
    /// left as it was.
    pub fn reload_changed(&self) -> Vec<Reloaded> {
        let s = &self.shared;
        let changed_module = s
            .module_texts
            .borrow()
            .iter()
            .any(|(path, old)| (s.source)(path).is_some_and(|new| new != *old));
        if changed_module {
            s.modules.borrow_mut().clear();
            s.module_texts.borrow_mut().clear();
        }
        let mut files: Vec<(String, Rc<Loaded>)> = s
            .files
            .borrow()
            .iter()
            .map(|(p, l)| (p.clone(), l.clone()))
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = Vec::new();
        for (path, old) in files {
            let Some(text) = (s.source)(&path) else {
                continue;
            };
            if text == old.text && !changed_module {
                continue;
            }
            match s.compile(&path, text) {
                Ok(new) => {
                    self.swap(&path, &new);
                    s.files.borrow_mut().insert(path.clone(), new);
                    out.push(Reloaded { path, error: None });
                }
                Err(e) => out.push(Reloaded {
                    path,
                    error: Some(e),
                }),
            }
        }
        out
    }

    /// Point every instance of `path` at `new`, adding the exports it
    /// did not have.
    fn swap(&self, path: &str, new: &Rc<Loaded>) {
        let lua = &self.shared.lua;
        let mut instances = self.shared.instances.borrow_mut();
        for i in instances
            .values_mut()
            .filter(|i| i.loaded.script.path() == path)
        {
            for (key, default) in &new.exports {
                let missing = matches!(i.fields.raw_get::<Value>(key.as_str()), Ok(Value::Nil));
                if missing && let Ok(v) = to_lua(lua, default) {
                    let _ = i.fields.raw_set(key.as_str(), v);
                }
            }
            i.loaded = new.clone();
            i.checked = false;
            if let Ok(mut handle) = i.this.borrow_mut::<NodeHandle>()
                && let Some(own) = handle.own.as_mut()
            {
                own.loaded = new.clone();
            }
        }
    }

    fn fail(path: &str, e: mlua::Error) -> String {
        let message = ScriptError::from(e).message;
        if message.starts_with(path) {
            message
        } else {
            format!("{path}: {message}")
        }
    }

    /// Run `function` with `args` on `node`, with the frame set for
    /// `instance`. Its first result.
    fn run(
        &self,
        instance: u64,
        function: &Function,
        args: MultiValue,
        node: &mut dyn Node,
        ctx: &mut NodeContext,
    ) -> mlua::Result<Value> {
        let result = self.with_frame(instance, node, ctx, || function.call::<MultiValue>(args));
        Ok(result?.into_iter().next().unwrap_or(Value::Nil))
    }

    /// Run `f`, one entry into Lua under the time limit, with the frame
    /// set for `instance` on `node`.
    fn with_frame<R>(
        &self,
        instance: u64,
        node: &mut dyn Node,
        ctx: &mut NodeContext,
        f: impl FnOnce() -> R,
    ) -> R {
        let frame = Frame {
            instance,
            id: ctx.current_id(),
            node: node as *mut dyn Node,
            ctx: (ctx as *mut NodeContext<'_>).cast::<NodeContext<'static>>(),
        };
        let previous = self.shared.frame.replace(Some(frame));
        let result = self.shared.timed(f);
        self.shared.frame.set(previous);
        result
    }

    /// Warn about `instance`'s exports that have the name of a property
    /// of `node` or of a node method: `self.name` reads that first
    /// (`NodeHandle`'s `__index`), so the export is never seen. Looks once per instance
    /// and code, and warns once per file and name.
    fn warn_hidden_exports(&self, instance: u64, node: &dyn Node, ctx: &mut NodeContext) {
        let loaded = match self.shared.instances.borrow_mut().get_mut(&instance) {
            Some(i) if !i.checked => {
                i.checked = true;
                i.loaded.clone()
            }
            _ => return,
        };
        let path = loaded.script.path();
        for key in loaded.exports.keys() {
            // In the order `self.key` looks.
            let kind = if node.get_property(key).is_some() {
                "property"
            } else if self.is_method(key) {
                "method"
            } else {
                continue;
            };
            let warned = (path.to_string(), key.clone());
            if !self.shared.warned.borrow_mut().insert(warned) {
                continue;
            }
            let classes = self.shared.classes.borrow();
            let class = classes.as_ref().and_then(|c| c.class_name_of(node));
            let owner = match class {
                _ if kind == "method" => "every node's method".to_string(),
                Some(class) => format!("{class}'s own property"),
                // A class is only known from the `ClassDB`.
                None => format!("a property of its node `{}`", node.name()),
            };
            ctx.tree().script_warning(format!(
                "{path}: export `{key}` is hidden by {owner} `{key}`: \
                 `self.{key}` is the {kind}; rename the export"
            ));
        }
    }

    /// Every node handle has the method `name` (`emit`, `free`, …).
    fn is_method(&self, name: &str) -> bool {
        let methods = self.shared.methods.borrow();
        methods
            .as_ref()
            .is_some_and(|m| matches!(m.raw_get::<Value>(name), Ok(v) if !v.is_nil()))
    }

    /// `instance`'s function `name`, its `self` and its file's path.
    fn lookup(&self, instance: u64, name: &str) -> Option<(Option<Function>, AnyUserData, String)> {
        let instances = self.shared.instances.borrow();
        let i = instances.get(&instance)?;
        Some((
            i.loaded.script.function(name),
            i.this.clone(),
            i.loaded.script.path().to_string(),
        ))
    }
}

impl Drop for LuaHost {
    /// The engine functions in the VM hold `Shared`, which holds the VM:
    /// empty both so neither keeps the other.
    fn drop(&mut self) {
        let s = &self.shared;
        s.lua.remove_interrupt();
        s.instances.borrow_mut().clear();
        s.files.borrow_mut().clear();
        s.modules.borrow_mut().clear();
        s.methods.borrow_mut().take();
        s.late.borrow_mut().take();
        s.console_env.borrow_mut().take();
        let _ = s.lua.sandbox(false);
        let globals = s.lua.globals();
        for name in crate::api::GLOBALS {
            let _ = globals.raw_set(*name, Value::Nil);
        }
        // Twice: handles are finalized in the first, freed in the second.
        let _ = s.lua.gc_collect();
        let _ = s.lua.gc_collect();
    }
}

impl ScriptHost for LuaHost {
    fn instantiate(
        &self,
        path: &str,
        node: NodeId,
        overrides: &BTreeMap<String, Variant>,
    ) -> Result<u64, String> {
        let lua = &self.shared.lua;
        let loaded = self.shared.file(path)?;
        let fields = lua.create_table().map_err(|e| Self::fail(path, e))?;
        for (key, default) in &loaded.exports {
            let value = match overrides.get(key) {
                Some(v) => {
                    let v = to_lua(lua, v).map_err(|e| Self::fail(path, e))?;
                    from_lua_like(&v, default)
                        .map_err(|e| format!("{path}: export `{key}` from the scene: {e}"))?
                }
                None => default.clone(),
            };
            let value = to_lua(lua, &value).map_err(|e| Self::fail(path, e))?;
            fields
                .raw_set(key.as_str(), value)
                .map_err(|e| Self::fail(path, e))?;
        }
        for key in overrides
            .keys()
            .filter(|k| !loaded.exports.contains_key(*k))
        {
            ember_core::log_warn!(
                "⚠️  {path}: the scene sets `{key}`, which the script does not export"
            );
        }
        let instance = self.next.get();
        self.next.set(instance + 1);
        let this = lua
            .create_userdata(NodeHandle {
                id: node,
                shared: self.shared.clone(),
                own: Some(Own {
                    fields: fields.clone(),
                    loaded: loaded.clone(),
                }),
            })
            .map_err(|e| Self::fail(path, e))?;
        self.shared.instances.borrow_mut().insert(
            instance,
            Instance {
                loaded,
                fields,
                this,
                checked: false,
            },
        );
        Ok(instance)
    }

    fn call(
        &self,
        instance: u64,
        callback: Callback,
        node: &mut dyn Node,
        ctx: &mut NodeContext,
    ) -> Result<(), String> {
        self.warn_hidden_exports(instance, node, ctx);
        let Some((Some(function), this, path)) = self.lookup(instance, callback.name()) else {
            return Ok(());
        };
        let mut args = MultiValue::new();
        args.push_back(Value::UserData(this));
        if let Callback::Process(dt) | Callback::PhysicsProcess(dt) = callback {
            args.push_back(Value::Number(f64::from(dt)));
        }
        self.run(instance, &function, args, node, ctx)
            .map(|_| ())
            .map_err(|e| Self::fail(&path, e))
    }

    fn call_method(
        &self,
        instance: u64,
        method: &str,
        args: &[ScriptArg],
        node: &mut dyn Node,
        ctx: &mut NodeContext,
    ) -> Result<Variant, String> {
        let Some((function, this, path)) = self.lookup(instance, method) else {
            return Ok(Variant::Nil);
        };
        let Some(function) = function else {
            return Err(format!("{path}: no function `{method}` to call"));
        };
        let mut values = MultiValue::new();
        values.push_back(Value::UserData(this));
        for arg in args {
            values.push_back(arg_to_lua(&self.shared, arg).map_err(|e| Self::fail(&path, e))?);
        }
        let result = self
            .run(instance, &function, values, node, ctx)
            .map_err(|e| Self::fail(&path, e))?;
        Ok(from_lua(&result).unwrap_or(Variant::Nil))
    }

    fn export(&self, instance: u64, key: &str) -> Option<Variant> {
        let instances = self.shared.instances.borrow();
        let i = instances.get(&instance)?;
        let default = i.loaded.exports.get(key)?;
        let value: Value = i.fields.raw_get(key).ok()?;
        from_lua_like(&value, default).ok()
    }

    fn exports(&self, instance: u64) -> Vec<String> {
        self.shared
            .instances
            .borrow()
            .get(&instance)
            .map(|i| i.loaded.exports.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn set_export(&self, instance: u64, key: &str, value: &Variant) -> Result<Variant, String> {
        let instances = self.shared.instances.borrow();
        let i = instances
            .get(&instance)
            .ok_or_else(|| "the node's script is not running".to_string())?;
        let default = i
            .loaded
            .exports
            .get(key)
            .ok_or_else(|| format!("the script does not export `{key}`"))?;
        let lua = &self.shared.lua;
        let given = to_lua(lua, value).map_err(|e| e.to_string())?;
        let value = from_lua_like(&given, default).map_err(|e| format!("`{key}`: {e}"))?;
        let stored = to_lua(lua, &value).map_err(|e| e.to_string())?;
        i.fields.raw_set(key, stored).map_err(|e| e.to_string())?;
        Ok(value)
    }

    fn free(&self, instance: u64) {
        self.shared.instances.borrow_mut().remove(&instance);
    }

    fn reload_changed(&self) -> Vec<Reloaded> {
        LuaHost::reload_changed(self)
    }

    fn console(&self, source: &str, node: &mut dyn Node, ctx: &mut NodeContext) -> ConsoleReply {
        let lua = &self.shared.lua;
        let env = match self.console_env() {
            Ok(env) => env,
            Err(e) => return ConsoleReply::failed(ScriptError::from(e).message),
        };
        let chunk = match crate::console::compile(lua, source, &env) {
            Ok(f) => f,
            Err(e) => return ConsoleReply::failed(ScriptError::from(e).message),
        };
        let root = lua.create_userdata(NodeHandle::new(&self.shared, ctx.current_id()));
        if let Ok(root) = root {
            let _ = env.raw_set("root", root);
        }
        *self.shared.capture.borrow_mut() = Some(Vec::new());
        let shared = &self.shared;
        let shown = self.with_frame(0, node, ctx, || {
            let values = chunk.call::<MultiValue>(())?;
            let describe = |ud: &AnyUserData| crate::console::describe_node(shared, ud);
            Ok::<_, mlua::Error>(crate::console::show_all(&values, &describe))
        });
        let printed = self.shared.capture.borrow_mut().take().unwrap_or_default();
        match shown {
            Ok(value) => ConsoleReply {
                printed,
                value,
                error: None,
            },
            Err(e) => ConsoleReply {
                printed,
                value: None,
                error: Some(ScriptError::from(e).message),
            },
        }
    }

    fn console_complete(
        &self,
        before: &str,
        node: &mut dyn Node,
        ctx: &mut NodeContext,
    ) -> ember_scene::Completion {
        let Ok(env) = self.console_env() else {
            return ember_scene::Completion::default();
        };
        let lua = &self.shared.lua;
        if let Ok(root) = lua.create_userdata(NodeHandle::new(&self.shared, ctx.current_id())) {
            let _ = env.raw_set("root", root);
        }
        let reach = crate::console::GameReach {
            shared: &self.shared,
        };
        self.with_frame(0, node, ctx, || {
            crate::complete::complete(&env, before, &[], &|_| None, &reach)
        })
    }
}

impl LuaHost {
    /// The console's environment, made at its first use (D2).
    fn console_env(&self) -> mlua::Result<mlua::Table> {
        if let Some(env) = self.shared.console_env.borrow().clone() {
            return Ok(env);
        }
        let env = crate::console::game_environment(&self.shared.lua, &self.shared)?;
        *self.shared.console_env.borrow_mut() = Some(env.clone());
        Ok(env)
    }
}

#[cfg(test)]
mod print_tests {
    use super::*;

    #[test]
    fn print_goes_to_the_sink() {
        let lines = Rc::new(RefCell::new(Vec::<String>::new()));
        let l = lines.clone();
        let host = LuaHost::from_sources([("scripts/a.luau", "print('hi', 2, nil)\nexport = {}")])
            .unwrap()
            .with_print(move |s| l.borrow_mut().push(s.to_string()));
        host.describe("scripts/a.luau").unwrap();
        assert_eq!(*lines.borrow(), ["hi\t2\tnil"]);
    }
}
