//! Node handles: `self`, and every other node a script reaches
//! (`self:get_node`, `tree.find`, a signal's arguments).
//!
//! A handle names a node by id. `h.key` reads the node's property `key`
//! if it has one, then a node method (below), then, for a scripted
//! node, its script's field; writing works the same way. The node must
//! be in the tree and not busy: the node whose callback is running is
//! reached through the running frame, but a node further up the call
//! stack (it called the one now running) is checked out, and touching
//! it is an error.
//!
//! Methods: `h:get_node(path)`, `h:call(method, …)`, `h:emit(signal,
//! …)` (a scripted node, a signal its script declares in `signals`),
//! `h:connect(source, signal, method)` (`source` a handle or a path
//! from `h`), `h:free()`, `h:is_valid()`, `h:set_process_mode("always")`
//! (`"inherit"`, `"pausable"`; v0.3 U3; `"disabled"` stops the node,
//! v0.4) and `h:process_mode()`; for a `KinematicBody2D`,
//! `h:move_and_slide()` (with the step's `dt`; whether it hit anything)
//! and `h:is_on_floor()`, `h:is_on_wall()`, `h:is_on_ceiling()`.
//!
//! On `self` only, `self:name(…)` also calls the script's own top-level
//! function `name` (v0.3 U3), after properties, the methods above and
//! fields: `self:jump()` is `jump(self)`.
//!
//! Methods added since v0.4 are in `late.rs`, looked up last.

use crate::bridge::{from_lua, from_lua_like, to_lua};
use crate::host::{Loaded, Shared};
use ember_scene::{KinematicBody2D, Node, NodeId, ProcessMode, ScriptArg, ScriptSignal};
use mlua::{
    AnyUserData, Function, Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value,
    Variadic,
};
use std::rc::Rc;

/// A script's own state for one node: its fields and its file.
#[derive(Clone)]
pub(crate) struct Own {
    pub fields: Table,
    pub loaded: Rc<Loaded>,
}

/// A node in Lua.
pub(crate) struct NodeHandle {
    pub id: NodeId,
    pub shared: Rc<Shared>,
    /// Set for `self`: its instance's state, without a lookup.
    pub own: Option<Own>,
}

impl NodeHandle {
    pub fn new(shared: &Rc<Shared>, id: NodeId) -> Self {
        Self {
            id,
            shared: shared.clone(),
            own: None,
        }
    }

    /// Lend the node to `f`. `f` must not call back into Lua.
    pub(crate) fn with_node<R>(&self, f: impl FnOnce(&mut dyn Node) -> R) -> mlua::Result<R> {
        let lua = &self.shared.lua;
        let got = self.shared.with_ctx(|ctx, frame| {
            if frame.id == self.id {
                // SAFETY: the running frame's node, lent by
                // `LuaHost::run` for as long as the frame is set; the
                // borrow ends with `f`, which runs no Lua.
                return Some(f(unsafe { &mut *frame.node }));
            }
            ctx.tree().get_mut(self.id).map(f)
        })?;
        got.ok_or_else(|| {
            located(
                lua,
                "that node is gone, or busy (its callback called this one)".into(),
            )
        })
    }

    /// The node's script state, if it is scripted and running.
    pub(crate) fn script(&self) -> mlua::Result<Option<Own>> {
        if let Some(own) = &self.own {
            return Ok(Some(own.clone()));
        }
        let id = self.id;
        let instance = self.shared.with_ctx(|ctx, _| {
            ctx.tree()
                .script(id)
                .filter(|s| !s.failed())
                .and_then(|s| s.instance())
        })?;
        Ok(instance.and_then(|i| self.shared.own(i)))
    }
}

/// `arg` as a Lua value.
pub(crate) fn arg_to_lua(shared: &Rc<Shared>, arg: &ScriptArg) -> mlua::Result<Value> {
    match arg {
        ScriptArg::Value(v) => to_lua(&shared.lua, v),
        ScriptArg::Node(id) => Ok(Value::UserData(
            shared.lua.create_userdata(NodeHandle::new(shared, *id))?,
        )),
    }
}

/// A Lua value as an argument for a signal or a script call.
pub(crate) fn arg_from_lua(lua: &Lua, value: &Value) -> mlua::Result<ScriptArg> {
    if let Value::UserData(ud) = value
        && let Ok(h) = ud.borrow::<NodeHandle>()
    {
        return Ok(ScriptArg::Node(h.id));
    }
    from_lua(value)
        .map(ScriptArg::Value)
        .map_err(|e| located(lua, e))
}

fn args_from_lua(lua: &Lua, values: &[Value]) -> mlua::Result<Vec<ScriptArg>> {
    values.iter().map(|v| arg_from_lua(lua, v)).collect()
}

/// An error raised from Rust inside a script, located like Lua's own:
/// `path:line: message`, at the nearest script line on the stack.
pub(crate) fn located(lua: &Lua, message: String) -> mlua::Error {
    for level in 0..8 {
        let place = lua.inspect_stack(level, |d| {
            let source = d.source();
            let path = source.source.as_deref()?.strip_prefix('@')?.to_string();
            Some(format!("{path}:{}", d.current_line()?))
        });
        match place {
            Some(Some(place)) => return mlua::Error::runtime(format!("{place}: {message}")),
            Some(None) => continue,
            None => break,
        }
    }
    mlua::Error::runtime(message)
}

impl UserData for NodeHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            // Asked of a node that may be gone: before anything needs it.
            if key == "is_valid" {
                return this
                    .shared
                    .methods
                    .borrow()
                    .as_ref()
                    .map_or(Ok(Value::Nil), |m| m.raw_get(key.as_str()));
            }
            if let Some(v) = this.with_node(|node| node.get_property(&key))? {
                return to_lua(lua, &v);
            }
            let method: Value = this
                .shared
                .methods
                .borrow()
                .as_ref()
                .map_or(Ok(Value::Nil), |m| m.raw_get(key.as_str()))?;
            if !method.is_nil() {
                return Ok(method);
            }
            if let Some(own) = this.script()? {
                let field = own.fields.raw_get::<Value>(key.as_str())?;
                if !field.is_nil() {
                    return Ok(field);
                }
                // `self:jump()`: the script's own top-level function, on
                // `self` only (another node is reached with `h:call`). v0.3 U3.
                if let (Some(_), Some(f)) = (&this.own, own.loaded.script.function(&key)) {
                    return Ok(Value::Function(f));
                }
            }
            // Methods added since v0.4, last (ADR-089).
            if this.with_node(|node| crate::late::has(node, &key))? {
                return this
                    .shared
                    .late
                    .borrow()
                    .as_ref()
                    .map_or(Ok(Value::Nil), |m| m.raw_get(key.as_str()));
            }
            Ok(Value::Nil)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, this, (key, value): (String, Value)| {
                let Some(current) = this.with_node(|node| node.get_property(&key))? else {
                    return match this.script()? {
                        Some(own) => own.fields.raw_set(key, value),
                        None => Err(located(lua, format!("the node has no property `{key}`"))),
                    };
                };
                let v = from_lua_like(&value, &current)
                    .map_err(|e| located(lua, format!("`.{key}`: {e}")))?;
                if this.with_node(|node| node.set_property(&key, &v))? {
                    // Seen in the frame drawn next (`Node::catch_up`).
                    this.shared.with_ctx(|ctx, _| ctx.tree().touch(this.id))?;
                    Ok(())
                } else {
                    Err(located(lua, format!("`.{key}` would not take {v:?}")))
                }
            },
        );
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<NodeHandle>().is_ok_and(|o| o.id == this.id))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(match this.with_node(|node| node.name().to_string()) {
                Ok(name) => format!("Node({name})"),
                Err(_) => "Node(unreachable)".to_string(),
            })
        });
    }
}

/// The handle `ud`, or an error naming `what`.
fn handle(lua: &Lua, ud: &AnyUserData, what: &str) -> mlua::Result<(NodeId, Rc<Shared>)> {
    let h = ud
        .borrow::<NodeHandle>()
        .map_err(|_| located(lua, format!("`{what}` takes a node (call it with `:`)")))?;
    Ok((h.id, h.shared.clone()))
}

/// A node from a handle or a path from `from`.
fn node_arg(shared: &Shared, lua: &Lua, from: NodeId, value: &Value) -> mlua::Result<NodeId> {
    match value {
        Value::UserData(ud) => Ok(handle(lua, ud, "connect")?.0),
        Value::String(path) => {
            let path = path.to_string_lossy();
            shared
                .with_ctx(|ctx, _| ctx.tree().find(from, &path))?
                .ok_or_else(|| located(lua, format!("no node at `{path}`")))
        }
        other => Err(located(
            lua,
            format!("expected a node or a path, got {}", other.type_name()),
        )),
    }
}

/// The node methods, one table shared by every handle.
pub(crate) fn methods(shared: &Rc<Shared>) -> mlua::Result<Table> {
    let lua = &shared.lua;
    let t = lua.create_table()?;

    let s = shared.clone();
    t.raw_set(
        "get_node",
        lua.create_function(move |lua, (ud, path): (AnyUserData, String)| {
            let (id, _) = handle(lua, &ud, "get_node")?;
            match s.with_ctx(|ctx, _| ctx.tree().find(id, &path))? {
                Some(found) => Ok(Value::UserData(
                    lua.create_userdata(NodeHandle::new(&s, found))?,
                )),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "call",
        lua.create_function(
            move |lua, (ud, method, args): (AnyUserData, String, Variadic<Value>)| {
                let (id, _) = handle(lua, &ud, "call")?;
                // The node whose callback is running: call its function
                // here, in the same frame.
                let own = s
                    .frame
                    .get()
                    .filter(|f| f.id == id)
                    .and_then(|f| s.own(f.instance));
                if let Some(own) = own {
                    let f: Function =
                        own.loaded.script.function(&method).ok_or_else(|| {
                            located(lua, format!("no function `{method}` to call"))
                        })?;
                    let mut values = MultiValue::new();
                    values.push_back(Value::UserData(ud));
                    values.extend(args);
                    return f.call::<Value>(values);
                }
                let args = args_from_lua(lua, &args)?;
                let result = s.with_ctx(|ctx, _| ctx.call_script(id, &method, args))?;
                to_lua(lua, &result.unwrap_or(ember_core::Variant::Nil))
            },
        )?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "emit",
        lua.create_function(
            move |lua, (ud, name, args): (AnyUserData, String, Variadic<Value>)| {
                let own = {
                    let h = ud.borrow::<NodeHandle>().map_err(|_| {
                        located(lua, "`emit` takes a node (call it with `:`)".into())
                    })?;
                    (h.id, h.script()?)
                };
                let (id, Some(own)) = own else {
                    return Err(located(lua, "only a scripted node can emit".into()));
                };
                if !own.loaded.signals.contains(&name) {
                    return Err(located(
                        lua,
                        format!("`{name}` is not in the script's `signals = {{ … }}`"),
                    ));
                }
                let args = args_from_lua(lua, &args)?;
                s.with_ctx(|ctx, _| {
                    ctx.emit(ScriptSignal {
                        from: id,
                        name,
                        args,
                    });
                })
            },
        )?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "connect",
        lua.create_function(
            move |lua, (ud, source, signal, method): (AnyUserData, Value, String, String)| {
                let (id, own) = {
                    let h = ud.borrow::<NodeHandle>().map_err(|_| {
                        located(lua, "`connect` takes a node (call it with `:`)".into())
                    })?;
                    (h.id, h.script()?)
                };
                let Some(own) = own else {
                    return Err(located(lua, "only a scripted node can connect".into()));
                };
                if own.loaded.script.function(&method).is_none() {
                    return Err(located(lua, format!("no function `{method}` to connect")));
                }
                let source = node_arg(&s, lua, id, &source)?;
                if !ember_scene::script::is_engine_signal(&signal) {
                    let path =
                        s.with_ctx(|ctx, _| ctx.tree().script(source).map(|r| r.path.clone()))?;
                    let declared = path
                        .and_then(|p| s.file(&p).ok())
                        .is_some_and(|l| l.signals.contains(&signal));
                    if !declared {
                        return Err(located(lua, format!("that node has no signal `{signal}`")));
                    }
                }
                s.with_ctx(|ctx, _| {
                    ember_scene::connect_script(ctx.tree(), Some(source), &signal, id, &method);
                })
            },
        )?,
    )?;

    // A `KinematicBody2D`'s own (ADR-070).
    let s = shared.clone();
    t.raw_set(
        "move_and_slide",
        lua.create_function(move |lua, ud: AnyUserData| {
            let (id, _) = handle(lua, &ud, "move_and_slide")?;
            let hit = s.with_ctx(|ctx, frame| {
                if frame.id != id {
                    return ctx.move_and_slide(id);
                }
                // SAFETY: the running frame's node, lent by
                // `LuaHost::run`; it is out of the tree, so `ctx` does
                // not reach it, and the borrow ends here.
                let node = unsafe { &mut *frame.node };
                let body = node.as_any_mut().downcast_mut::<KinematicBody2D>()?;
                Some(body.move_and_slide(ctx))
            })?;
            hit.ok_or_else(|| {
                located(
                    lua,
                    "`move_and_slide`: not a KinematicBody2D, or busy".into(),
                )
            })
        })?,
    )?;
    // What the body met in its last `move_and_slide` (`is_on_wall` and
    // `is_on_ceiling` since v0.3 U3).
    type Contact = (&'static str, fn(&KinematicBody2D) -> bool);
    let contacts: [Contact; 3] = [
        ("is_on_floor", KinematicBody2D::is_on_floor),
        ("is_on_wall", KinematicBody2D::is_on_wall),
        ("is_on_ceiling", KinematicBody2D::is_on_ceiling),
    ];
    for (name, test) in contacts {
        t.raw_set(
            name,
            lua.create_function(move |lua, ud: AnyUserData| {
                let h = ud.borrow::<NodeHandle>().map_err(|_| {
                    located(lua, format!("`{name}` takes a node (call it with `:`)"))
                })?;
                h.with_node(|n| n.as_any().downcast_ref::<KinematicBody2D>().map(test))?
                    .ok_or_else(|| located(lua, format!("`{name}`: not a KinematicBody2D")))
            })?,
        )?;
    }

    let s = shared.clone();
    t.raw_set(
        "free",
        lua.create_function(move |lua, ud: AnyUserData| {
            let (id, _) = handle(lua, &ud, "free")?;
            s.with_ctx(|ctx, _| ctx.despawn(id))
        })?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "set_process_mode",
        lua.create_function(move |lua, (ud, mode): (AnyUserData, String)| {
            let (id, _) = handle(lua, &ud, "set_process_mode")?;
            let Some(mode) = ProcessMode::from_name(&mode) else {
                return Err(located(
                    lua,
                    format!(
                        "`set_process_mode`: {mode:?} is not \"inherit\", \"pausable\", \"always\" or \"disabled\""
                    ),
                ));
            };
            s.with_ctx(|ctx, _| ctx.tree().set_process_mode(id, mode))
        })?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "process_mode",
        lua.create_function(move |lua, ud: AnyUserData| {
            let (id, _) = handle(lua, &ud, "process_mode")?;
            s.with_ctx(|ctx, _| ctx.tree().process_mode(id).name())
        })?,
    )?;

    let s = shared.clone();
    t.raw_set(
        "is_valid",
        lua.create_function(move |lua, ud: AnyUserData| {
            let (id, _) = handle(lua, &ud, "is_valid")?;
            s.with_ctx(|ctx, _| ctx.tree().contains(id))
        })?,
    )?;

    Ok(t)
}
