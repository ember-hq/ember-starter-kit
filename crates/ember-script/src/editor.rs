//! The editor's Luau API (ADR-091): an `editor` table that edits the
//! open scene, for `ember-editor run`, the console (D2) and the bridge
//! (D6).
//!
//! Only this crate may use `mlua`, and it cannot see the editor's
//! `Document`, so the editor comes in through [`SceneEditor`]: Variants
//! and node paths in, paths and errors out. [`run`] opens a VM with the
//! same sandbox as a game's scripts (no `os`, `io`, `require`), adds
//! `editor`, `vec2`, `float`, `int` and `print`, and runs one file.
//!
//! Each call that changes the scene is one undo step: the binding
//! brackets it with [`SceneEditor::begin_step`] and
//! [`SceneEditor::end_step`], which also undoes a call that failed half
//! way (an `add` whose third property was refused leaves nothing).

use crate::bridge::{Typed, from_lua, to_lua};
use crate::node::located;
use crate::{ScriptError, ScriptVm};
use ember_core::Variant;
use ember_scene::ConsoleReply;
use mlua::{Lua, Table, Value, Vector};
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// One node of the open scene, as `editor.nodes()` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInfo {
    /// From the root: `.` for the root, `Room/Shelves` below it.
    pub path: String,
    pub name: String,
    pub class: String,
    pub script: Option<String>,
    /// For an instance root: the scene it instances.
    pub instance: Option<String>,
    /// Inside an instance: its nested scene owns it.
    pub locked: bool,
}

/// What `editor.*` calls reach: the editor's open scene. Scenes and
/// scripts are named from the project folder, nodes by their path from
/// the root (`.` is the root). Errors are plain sentences; the binding
/// adds the script's file and line.
pub trait SceneEditor {
    /// Open `scene`; refused while the open one has unsaved changes.
    fn open(&mut self, scene: &str) -> Result<(), String>;
    /// Write a new scene with one `class` root named after the file,
    /// and open it.
    fn create(&mut self, scene: &str, class: &str) -> Result<(), String>;
    fn save(&mut self) -> Result<(), String>;
    /// The open scene, if any.
    fn scene(&self) -> Option<String>;
    /// Every scene of the project, sorted.
    fn scenes(&self) -> Vec<String>;
    /// `under` and the nodes below it, in outline order.
    fn nodes(&self, under: &str) -> Result<Vec<NodeInfo>, String>;
    /// A new `class` node, last child of `parent`; returns its path.
    fn add(&mut self, class: &str, parent: &str, name: Option<&str>) -> Result<String, String>;
    /// An instance of `scene` (from the project folder), last child of
    /// `parent`; returns its path.
    fn instance(&mut self, scene: &str, parent: &str, name: Option<&str>)
    -> Result<String, String>;
    fn remove(&mut self, node: &str) -> Result<(), String>;
    /// Returns the new path.
    fn rename(&mut self, node: &str, name: &str) -> Result<String, String>;
    /// Under `parent`, at `index` (0-based; `None`: last). Returns the
    /// new path.
    fn reparent(
        &mut self,
        node: &str,
        parent: &str,
        index: Option<usize>,
    ) -> Result<String, String>;
    /// A property, or the value of the node's script export `key`.
    fn get(&self, node: &str, key: &str) -> Result<Variant, String>;
    /// A property, or the node's script export `key`. A number takes the
    /// kind the property holds.
    fn set(&mut self, node: &str, key: &str, value: &Variant) -> Result<(), String>;
    fn set_script(&mut self, node: &str, script: Option<&str>) -> Result<(), String>;
    fn set_group(&mut self, node: &str, group: &str, on: bool) -> Result<(), String>;
    fn connect(&mut self, from: &str, signal: &str, to: &str, method: &str) -> Result<(), String>;
    fn undo(&mut self) -> Result<bool, String>;
    fn redo(&mut self) -> Result<bool, String>;
    /// The calls until [`Self::end_step`] are one undo step.
    fn begin_step(&mut self);
    /// Close the step: kept when `ok`, undone and dropped otherwise.
    fn end_step(&mut self, ok: bool);
}

/// Keys of `editor.add` / `editor.instance`'s table that are not
/// properties. No built-in class exports one of them (tested).
pub const RESERVED: &[&str] = &["parent", "name", "script", "groups"];

/// The `editor` table's functions, documented (`API.md`); checked
/// against what [`run`] registers.
pub const ENTRIES: &[(&str, &str, &str)] = &[
    (
        "open",
        "editor.open(scene)",
        "Opens a scene (`\"scenes/level1.escene\"`, from the project folder). Refused while the open one has unsaved changes.",
    ),
    (
        "new",
        "editor.new(scene, class?)",
        "Writes a new scene whose root is a `class` (default `Node2D`) named after the file, and opens it. Refused if the file exists.",
    ),
    (
        "save",
        "editor.save()",
        "Saves the open scene. Nothing is saved without it.",
    ),
    (
        "scene",
        "editor.scene() -> string?",
        "The open scene's path.",
    ),
    (
        "scenes",
        "editor.scenes() -> { string }",
        "Every scene of the project, sorted.",
    ),
    (
        "nodes",
        "editor.nodes(under?) -> { node }",
        "The nodes from `under` (default the root) down, in outline order: `{ path, name, class, script?, instance?, locked }`.",
    ),
    (
        "add",
        "editor.add(class, fields?) -> path",
        "Adds a node. `fields` may hold `parent` (default `\".\"`), `name`, `script`, `groups`, then properties and script exports: `editor.add(\"Sprite\", { parent = \"Room\", texture = \"art/bone.png\", position = vec2(40, 200) })`.",
    ),
    (
        "instance",
        "editor.instance(scene, fields?) -> path",
        "Places an instance of another scene, with the same `fields` as `add` (no `script`).",
    ),
    (
        "set",
        "editor.set(node, key, value) / editor.set(node, { key = value, … })",
        "Sets properties or script exports. A number takes the kind the property holds. A file it names (a texture, a tile set, a shader, a scene…) must be in the project: an error names the nearest one; `\"\"` clears it.",
    ),
    (
        "get",
        "editor.get(node, key) -> value",
        "A property or a script export's value.",
    ),
    (
        "remove",
        "editor.remove(node)",
        "Removes a node and its children.",
    ),
    (
        "rename",
        "editor.rename(node, name) -> path",
        "Renames a node; returns its new path.",
    ),
    (
        "move",
        "editor.move(node, parent, index?) -> path",
        "Moves a node under `parent`, at `index` (1 is first; default last); returns its new path.",
    ),
    (
        "script",
        "editor.script(node, path?)",
        "Attaches a script (`\"scripts/door.luau\"`), or detaches it with no path.",
    ),
    (
        "group",
        "editor.group(node, group, on?)",
        "Puts the node in a group, or takes it out with `on = false`.",
    ),
    (
        "connect",
        "editor.connect(from, signal, to, method)",
        "Connects a signal of `from` to a function of `to`, saved with the scene.",
    ),
    (
        "undo",
        "editor.undo() -> boolean",
        "Undoes the last change (one `editor` call is one change); false if there was none.",
    ),
    (
        "redo",
        "editor.redo() -> boolean",
        "Does again what `undo` undid; false if there was nothing.",
    ),
];

/// What the scripts and paths section of `API.md` says about `editor`.
pub const ABOUT: &str = "Only in an **editor script**, run by `ember-editor run <project> <script.luau>`, the editor's Console tab while no game plays, and the editor bridge's `run_luau`; never in a game. It edits scenes as the editor's own panels do: each call is one undo step, checked like an inspector edit. Nodes are named by their path from the root (`\".\"` is the root, `\"Room/Shelves\"` below it). `vec2`, `float`, `int`, `print` and Luau's `math`, `string`, `table` and `vector` work as in a game; `os`, `io`, `require` and the game's tables (`input`, `tree`…) do not.";

/// How long a script may run before it is stopped.
pub const TIME_LIMIT: Duration = Duration::from_secs(60);

/// Run the editor script `source` (named `path` in errors) on `editor`,
/// lines of `print` going to `out`.
pub fn run(
    path: &str,
    source: &str,
    editor: &mut dyn SceneEditor,
    out: &mut dyn FnMut(&str),
) -> crate::Result<()> {
    let vm = ScriptVm::new()?;
    let lua = vm.lua();
    let deadline = Instant::now() + TIME_LIMIT;
    lua.set_interrupt(move |lua| {
        if Instant::now() >= deadline {
            return Err(located(
                lua,
                format!(
                    "ran for more than {} s without stopping (a loop that never ends?)",
                    TIME_LIMIT.as_secs()
                ),
            ));
        }
        Ok(mlua::VmState::Continue)
    });
    let editor = RefCell::new(editor);
    let out = RefCell::new(out);
    lua.scope(|scope| {
        let g = lua.globals();
        numbers(lua, &g)?;
        let (t, print) = api(lua, scope, &editor, &out)?;
        g.set("print", print)?;
        g.set("editor", t)?;
        // As `ScriptVm::seal`: the libraries and these globals become
        // read-only; the script's own globals go to its environment.
        lua.sandbox(true)?;
        lua.load(source).set_name(format!("@{path}")).exec()
    })
    .map_err(ScriptError::from)
}

/// `vec2`, `float` and `int`, as in a game.
fn numbers(lua: &Lua, g: &Table) -> mlua::Result<()> {
    g.set(
        "vec2",
        lua.create_function(|_, (x, y): (f32, f32)| Ok(Vector::new(x, y, 0.0)))?,
    )?;
    g.set(
        "float",
        lua.create_function(|_, x: f64| Ok(Typed(Variant::Float(x))))?,
    )?;
    g.set(
        "int",
        lua.create_function(|lua, x: f64| {
            if x.fract() != 0.0 || !x.is_finite() {
                return Err(located(lua, format!("`int({x})`: not a whole number")));
            }
            Ok(Typed(Variant::Int(x as i64)))
        })?,
    )?;
    Ok(())
}

type Out<'a> = RefCell<&'a mut dyn FnMut(&str)>;
type Ed<'a> = RefCell<&'a mut dyn SceneEditor>;

/// The `editor` table and `print`, reaching `editor` and `out` for the
/// life of `scope`.
fn api<'scope, 'env, 'a: 'env, 'b: 'env>(
    lua: &Lua,
    scope: &'scope mlua::Scope<'scope, 'env>,
    editor: &'env Ed<'a>,
    out: &'env Out<'b>,
) -> mlua::Result<(Table, mlua::Function)> {
    let print = scope.create_function(|lua, args: mlua::Variadic<Value>| {
        let tostring: mlua::Function = lua.globals().get("tostring")?;
        let mut parts = Vec::with_capacity(args.len());
        for v in args {
            parts.push(tostring.call::<String>(v)?);
        }
        (out.borrow_mut())(&parts.join("\t"));
        Ok(())
    })?;
    let t = lua.create_table()?;
    let ed = editor;

    t.set(
        "open",
        scope.create_function(move |lua, scene: String| step(lua, ed, |e| e.open(&scene)))?,
    )?;
    t.set(
        "new",
        scope.create_function(move |lua, (scene, class): (String, Option<String>)| {
            step(lua, ed, |e| {
                e.create(&scene, class.as_deref().unwrap_or("Node2D"))
            })
        })?,
    )?;
    t.set(
        "save",
        scope.create_function(move |lua, ()| {
            let r = ed.borrow_mut().save();
            r.map_err(|m| located(lua, m))
        })?,
    )?;
    t.set(
        "scene",
        scope.create_function(move |_, ()| Ok(ed.borrow().scene()))?,
    )?;
    t.set(
        "scenes",
        scope.create_function(move |_, ()| Ok(ed.borrow().scenes()))?,
    )?;
    t.set(
        "nodes",
        scope.create_function(move |lua, under: Option<String>| {
            let list = ed
                .borrow()
                .nodes(under.as_deref().unwrap_or("."))
                .map_err(|m| located(lua, m))?;
            let rows = lua.create_table_with_capacity(list.len(), 0)?;
            for n in list {
                let row = lua.create_table()?;
                row.set("path", n.path)?;
                row.set("name", n.name)?;
                row.set("class", n.class)?;
                row.set("script", n.script)?;
                row.set("instance", n.instance)?;
                row.set("locked", n.locked)?;
                rows.raw_push(row)?;
            }
            Ok(rows)
        })?,
    )?;
    t.set(
        "add",
        scope.create_function(move |lua, (class, fields): (String, Option<Table>)| {
            let fields = Fields::read(lua, fields, true)?;
            step(lua, ed, |e| {
                let path = e.add(&class, &fields.parent, fields.name.as_deref())?;
                fields.apply(e, &path)
            })
        })?,
    )?;
    t.set(
        "instance",
        scope.create_function(move |lua, (scene, fields): (String, Option<Table>)| {
            let fields = Fields::read(lua, fields, false)?;
            step(lua, ed, |e| {
                let path = e.instance(&scene, &fields.parent, fields.name.as_deref())?;
                fields.apply(e, &path)
            })
        })?,
    )?;
    t.set(
        "set",
        scope.create_function(
            move |lua, (node, key, value): (String, Value, Option<Value>)| {
                let pairs = match (key, value) {
                    (Value::String(k), Some(v)) => {
                        vec![(k.to_string_lossy(), value_of(lua, &v)?)]
                    }
                    (Value::Table(t), None) => properties(lua, &t, &[])?,
                    _ => {
                        return Err(located(
                            lua,
                            "editor.set(node, key, value) or editor.set(node, { key = value })"
                                .into(),
                        ));
                    }
                };
                step(lua, ed, |e| {
                    for (k, v) in &pairs {
                        e.set(&node, k, v).map_err(|m| format!("`{k}`: {m}"))?;
                    }
                    Ok(())
                })
            },
        )?,
    )?;
    t.set(
        "get",
        scope.create_function(move |lua, (node, key): (String, String)| {
            let v = ed.borrow().get(&node, &key).map_err(|m| located(lua, m))?;
            to_lua(lua, &v)
        })?,
    )?;
    t.set(
        "remove",
        scope.create_function(move |lua, node: String| step(lua, ed, |e| e.remove(&node)))?,
    )?;
    t.set(
        "rename",
        scope.create_function(move |lua, (node, name): (String, String)| {
            step(lua, ed, |e| e.rename(&node, &name))
        })?,
    )?;
    t.set(
        "move",
        scope.create_function(
            move |lua, (node, parent, index): (String, String, Option<i64>)| {
                let index = match index {
                    None => None,
                    Some(i) if i >= 1 => Some(i as usize - 1),
                    Some(i) => {
                        return Err(located(lua, format!("index {i}: the first is 1")));
                    }
                };
                step(lua, ed, |e| e.reparent(&node, &parent, index))
            },
        )?,
    )?;
    t.set(
        "script",
        scope.create_function(move |lua, (node, script): (String, Option<String>)| {
            step(lua, ed, |e| e.set_script(&node, script.as_deref()))
        })?,
    )?;
    t.set(
        "group",
        scope.create_function(
            move |lua, (node, group, on): (String, String, Option<bool>)| {
                step(lua, ed, |e| e.set_group(&node, &group, on.unwrap_or(true)))
            },
        )?,
    )?;
    t.set(
        "connect",
        scope.create_function(
            move |lua, (from, signal, to, method): (String, String, String, String)| {
                step(lua, ed, |e| e.connect(&from, &signal, &to, &method))
            },
        )?,
    )?;
    t.set(
        "undo",
        scope.create_function(move |lua, ()| {
            let r = ed.borrow_mut().undo();
            r.map_err(|m| located(lua, m))
        })?,
    )?;
    t.set(
        "redo",
        scope.create_function(move |lua, ()| {
            let r = ed.borrow_mut().redo();
            r.map_err(|m| located(lua, m))
        })?,
    )?;
    Ok((t, print))
}

/// How long one console line may run before it is stopped.
pub const LINE_LIMIT: Duration = Duration::from_secs(10);

/// The editor's console with no game playing (D2, ADR-098): one VM kept
/// between lines, so a variable set by one is there for the next, with
/// the `editor` table on whichever [`SceneEditor`] each line is given
/// (the window's open scene). The console helpers
/// ([`crate::console::HELPERS`]) work on the scene: `scene` opens one,
/// `spawn` adds a node or an instance; the ones for a running game
/// say so.
pub struct EditorConsole {
    vm: ScriptVm,
    env: Table,
}

impl EditorConsole {
    pub fn new() -> crate::Result<Self> {
        let mut vm = ScriptVm::new()?;
        numbers(vm.lua(), &vm.lua().globals())?;
        vm.seal()?;
        let env = crate::console::environment(vm.lua())?;
        Ok(Self { vm, env })
    }

    /// Run one line on `editor`: what it printed, its value or its error.
    pub fn run(&mut self, source: &str, editor: &mut dyn SceneEditor) -> ConsoleReply {
        let lua = self.vm.lua();
        let deadline = Instant::now() + LINE_LIMIT;
        lua.set_interrupt(move |lua| {
            if Instant::now() >= deadline {
                return Err(located(
                    lua,
                    format!(
                        "ran for more than {} s without stopping (a loop that never ends?)",
                        LINE_LIMIT.as_secs()
                    ),
                ));
            }
            Ok(mlua::VmState::Continue)
        });
        let printed = RefCell::new(Vec::<String>::new());
        let mut sink = |line: &str| printed.borrow_mut().push(line.to_string());
        let editor = RefCell::new(editor);
        let out = RefCell::new(&mut sink as &mut dyn FnMut(&str));
        let env = &self.env;
        let result = lua.scope(|scope| {
            let (t, print) = api(lua, scope, &editor, &out)?;
            env.raw_set("editor", t)?;
            env.raw_set("help", crate::console::help(lua, print.clone())?)?;
            env.raw_set("print", print)?;
            let ed = &editor;
            env.raw_set(
                "scene",
                scope.create_function(move |lua, path: Option<String>| match path {
                    Some(p) => step(lua, ed, |e| e.open(&p)).map(|()| None),
                    None => Ok(ed.borrow().scene()),
                })?,
            )?;
            env.raw_set(
                "spawn",
                scope.create_function(move |lua, (what, at): (String, Option<mlua::Vector>)| {
                    step(lua, ed, |e| {
                        let path = if what.ends_with(".escene") {
                            e.instance(&what, ".", None)?
                        } else {
                            e.add(&what, ".", None)?
                        };
                        if let Some(at) = at {
                            let p = Variant::Vec2(glam::Vec2::new(at.x(), at.y()));
                            e.set(&path, "position", &p)
                                .map_err(|m| format!("`position`: {m}"))?;
                        }
                        Ok(path)
                    })
                })?,
            )?;
            for name in ["pause", "resume", "speed"] {
                env.raw_set(
                    name,
                    lua.create_function(
                        move |lua, _: mlua::Variadic<Value>| -> mlua::Result<()> {
                            Err(located(
                                lua,
                                format!("`{name}()` works while the game plays (F5)"),
                            ))
                        },
                    )?,
                )?;
            }
            let f = crate::console::compile(lua, source, env)?;
            let values = f.call::<mlua::MultiValue>(())?;
            Ok(crate::console::show_all(&values, &|_| None))
        });
        lua.remove_interrupt();
        let printed = printed.take();
        match result {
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
}

impl EditorConsole {
    /// What Tab completes for `before`, the line up to the cursor
    /// (ADR-106): the helpers, `editor` and its functions, the kept
    /// variables and the globals. Nothing runs.
    pub fn complete(&self, before: &str) -> ember_scene::Completion {
        let mut top: Vec<&str> = crate::console::HELPERS.iter().map(|h| h.0).collect();
        top.push("editor");
        let fixed = |path: &[String]| {
            (path.len() == 1 && path[0] == "editor")
                .then(|| ENTRIES.iter().map(|e| e.0.to_string()).collect())
        };
        crate::complete::complete(&self.env, before, &top, &fixed, &crate::complete::NoReach)
    }
}

/// Compile an editor script without running it (`ember-editor check`):
/// its syntax errors, as `path:line: message`.
pub fn compile(path: &str, source: &str) -> crate::Result<()> {
    let vm = ScriptVm::new()?;
    vm.lua()
        .load(source)
        .set_name(format!("@{path}"))
        .into_function()?;
    Ok(())
}

/// Run `f` as one undo step, raising its error at the script's line.
fn step<R>(
    lua: &Lua,
    ed: &RefCell<&mut dyn SceneEditor>,
    f: impl FnOnce(&mut dyn SceneEditor) -> Result<R, String>,
) -> mlua::Result<R> {
    let mut e = ed
        .try_borrow_mut()
        .map_err(|_| located(lua, "an editor call inside another".into()))?;
    e.begin_step();
    let r = f(&mut **e);
    e.end_step(r.is_ok());
    r.map_err(|m| located(lua, m))
}

/// `value` as a Variant, the error at the script's line.
fn value_of(lua: &Lua, value: &Value) -> mlua::Result<Variant> {
    from_lua(value).map_err(|m| located(lua, m))
}

/// The string-keyed entries of `t` but `skip`, sorted by key (so the
/// order a script wrote them in does not matter, and runs repeat).
fn properties(lua: &Lua, t: &Table, skip: &[&str]) -> mlua::Result<Vec<(String, Variant)>> {
    let mut out = Vec::new();
    for pair in t.pairs::<Value, Value>() {
        let (k, v) = pair?;
        let Value::String(k) = k else {
            return Err(located(lua, "property names are strings".into()));
        };
        let k = k.to_string_lossy();
        if skip.contains(&k.as_str()) {
            continue;
        }
        let v = value_of(lua, &v).map_err(|e| located(lua, format!("`{k}`: {e}")))?;
        out.push((k, v));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The table `editor.add` / `editor.instance` take.
struct Fields {
    parent: String,
    name: Option<String>,
    script: Option<String>,
    groups: Vec<String>,
    values: Vec<(String, Variant)>,
}

impl Fields {
    fn read(lua: &Lua, t: Option<Table>, script: bool) -> mlua::Result<Self> {
        let Some(t) = t else {
            return Ok(Self {
                parent: ".".into(),
                name: None,
                script: None,
                groups: Vec::new(),
                values: Vec::new(),
            });
        };
        let text = |k: &str| -> mlua::Result<Option<String>> {
            match t.raw_get::<Value>(k)? {
                Value::Nil => Ok(None),
                Value::String(s) => Ok(Some(s.to_string_lossy())),
                other => Err(located(
                    lua,
                    format!("`{k}` is a string, not a {}", other.type_name()),
                )),
            }
        };
        let script_path = text("script")?;
        if script_path.is_some() && !script {
            return Err(located(
                lua,
                "an instance keeps its scene's script; set it with editor.script".into(),
            ));
        }
        let groups = match t.raw_get::<Value>("groups")? {
            Value::Nil => Vec::new(),
            Value::Table(g) => g
                .sequence_values::<String>()
                .collect::<mlua::Result<Vec<_>>>()?,
            other => {
                return Err(located(
                    lua,
                    format!("`groups` is a list of names, not a {}", other.type_name()),
                ));
            }
        };
        Ok(Self {
            parent: text("parent")?.unwrap_or_else(|| ".".into()),
            name: text("name")?,
            script: script_path,
            groups,
            values: properties(lua, &t, RESERVED)?,
        })
    }

    /// Script, groups, then values on the node at `path`; returns `path`.
    fn apply(&self, e: &mut dyn SceneEditor, path: &str) -> Result<String, String> {
        if let Some(s) = &self.script {
            e.set_script(path, Some(s))?;
        }
        for g in &self.groups {
            e.set_group(path, g, true)?;
        }
        for (k, v) in &self.values {
            e.set(path, k, v).map_err(|m| format!("`{k}`: {m}"))?;
        }
        Ok(path.to_string())
    }
}
