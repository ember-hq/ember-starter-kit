//! The engine as scripts see it (ADR-068): globals registered once,
//! before the VM is sealed.
//!
//! | Global | |
//! |---|---|
//! | `vec2(x, y)` | a 2D point (a Luau `vector`) |
//! | `float(x)` / `int(x)` | a number of that kind, for `export` defaults (`phase = float(0)`) |
//! | `input.pressed(a)` / `down(a)` / `released(a)` | an action this frame |
//! | `input.axis(neg, pos)` / `input.vector(l, r, u, d)` | -1..1 / a unit vector |
//! | `input.pointer()` / `input.pointer_world()` | the mouse or first touch |
//! | `tree.find(path)` | a node by path from the scene's root, or `nil` |
//! | `tree.group(name)` | the nodes in a group, in join order |
//! | `tree.spawn(scene, parent?)` | instance an `.escene` under `parent` (default: the running node) |
//! | `tree.change_scene(scene)` / `tree.quit()` | at the end of the frame |
//! | `tree.set_paused(b)` / `tree.is_paused()` | only `"always"` nodes process while paused (`self:set_process_mode`) |
//! | `tree.set_time_scale(s)` / `tree.time_scale()` | every `dt` times `s` (slow motion, 0 freezes) |
//! | `audio.play(clip, volume?, pitch?)` | play a sound once |
//! | `time.now()` / `time.delta()` / `time.frame()` | the tree's clock |
//! | `storage.get(key, default?)` / `set(key, value)` / `remove(key)` / `has(key)` | the game's saves (`storage.rs`) |
//! | `require("scripts/util")` | another file's result, loaded once; only under `scripts/` |
//!
//! Everything but `vec2`, `float`, `int`, `storage` and `require` works only inside a node's
//! callbacks.

use crate::ScriptVm;
use crate::host::Shared;
use crate::node::{NodeHandle, located};
use ember_core::Variant;
use glam::Vec2;
use mlua::{AnyUserData, Lua, Table, Value, Vector};
use std::rc::Rc;

fn vector(v: Vec2) -> Vector {
    Vector::new(v.x, v.y, 0.0)
}

fn node(lua: &Lua, shared: &Rc<Shared>, id: ember_scene::NodeId) -> mlua::Result<Value> {
    Ok(Value::UserData(
        lua.create_userdata(NodeHandle::new(shared, id))?,
    ))
}

/// What [`register`] adds (`LuaHost`'s drop takes them out again).
pub(crate) const GLOBALS: &[&str] = &[
    "vec2", "float", "int", "input", "tree", "audio", "time", "storage", "require", "print",
];

/// Register every global in `vm`.
pub(crate) fn register(vm: &ScriptVm, shared: &Rc<Shared>) -> crate::Result<()> {
    let lua = vm.lua();
    vm.set_global(
        "vec2",
        lua.create_function(|_, (x, y): (f32, f32)| Ok(Vector::new(x, y, 0.0)))?,
    )?;
    vm.set_global(
        "float",
        lua.create_function(|_, x: f64| Ok(crate::bridge::Typed(Variant::Float(x))))?,
    )?;
    vm.set_global(
        "int",
        lua.create_function(|lua, x: f64| {
            if x.fract() != 0.0 || !x.is_finite() {
                return Err(located(lua, format!("`int({x})`: not a whole number")));
            }
            Ok(crate::bridge::Typed(Variant::Int(x as i64)))
        })?,
    )?;
    vm.set_global("input", input(lua, shared)?)?;
    vm.set_global("tree", tree(lua, shared)?)?;
    vm.set_global("audio", audio(lua, shared)?)?;
    vm.set_global("time", time(lua, shared)?)?;
    vm.set_global("storage", crate::storage::table(lua, &shared.saves)?)?;
    vm.set_global("require", require(lua, shared)?)?;
    let s = shared.clone();
    vm.set_global(
        "print",
        lua.create_function(move |lua, args: mlua::Variadic<mlua::Value>| {
            let tostring: mlua::Function = lua.globals().get("tostring")?;
            let mut parts = Vec::with_capacity(args.len());
            for v in args {
                parts.push(tostring.call::<String>(v)?);
            }
            let line = parts.join("\t");
            match &*s.print.borrow() {
                Some(sink) => sink(&line),
                None => println!("{line}"),
            }
            Ok(())
        })?,
    )?;
    Ok(())
}

fn input(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "pressed",
        lua.create_function(move |_, a: String| {
            s.with_ctx(|ctx, _| ctx.input().action_pressed(&a))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "down",
        lua.create_function(move |_, a: String| s.with_ctx(|ctx, _| ctx.input().action(&a)))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "released",
        lua.create_function(move |_, a: String| {
            s.with_ctx(|ctx, _| ctx.input().action_released(&a))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "axis",
        lua.create_function(move |_, (neg, pos): (String, String)| {
            s.with_ctx(|ctx, _| ctx.input().action_axis(&neg, &pos))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "vector",
        lua.create_function(move |_, (l, r, u, d): (String, String, String, String)| {
            s.with_ctx(|ctx, _| vector(ctx.input().action_vector(&l, &r, &u, &d)))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "pointer",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| vector(ctx.pointer())))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "pointer_world",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| vector(ctx.pointer_world())))?,
    )?;
    Ok(t)
}

fn tree(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "find",
        lua.create_function(move |lua, path: String| {
            let found = s.with_ctx(|ctx, _| {
                let tree = ctx.tree();
                tree.root().and_then(|root| tree.find(root, &path))
            })?;
            found.map_or(Ok(Value::Nil), |id| node(lua, &s, id))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "group",
        lua.create_function(move |lua, name: String| {
            let ids = s.with_ctx(|ctx, _| ctx.nodes_in_group(&name))?;
            let list = lua.create_table_with_capacity(ids.len(), 0)?;
            for id in ids {
                list.raw_push(node(lua, &s, id)?)?;
            }
            Ok(list)
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "spawn",
        lua.create_function(move |lua, (path, parent): (String, Option<AnyUserData>)| {
            let parent = match parent {
                Some(ud) => Some(
                    ud.borrow::<NodeHandle>()
                        .map_err(|_| {
                            located(lua, "`tree.spawn`: the parent must be a node".into())
                        })?
                        .id,
                ),
                None => None,
            };
            let classes = s.classes.borrow().clone().ok_or_else(|| {
                located(
                    lua,
                    "`tree.spawn`: this game's script host has no classes to build with".into(),
                )
            })?;
            let spawned = s.with_ctx(|ctx, frame| {
                ctx.spawn_scene(&classes, &path, parent.unwrap_or(frame.id))
            })?;
            match spawned {
                Ok(id) => node(lua, &s, id),
                Err(e) => Err(located(lua, format!("`tree.spawn`: {e}"))),
            }
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "change_scene",
        lua.create_function(move |_, path: String| s.with_ctx(|ctx, _| ctx.change_scene(path)))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "set_paused",
        lua.create_function(move |_, on: bool| s.with_ctx(|ctx, _| ctx.tree().set_paused(on)))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "is_paused",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.tree().paused()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "set_time_scale",
        lua.create_function(move |_, scale: f32| {
            s.with_ctx(|ctx, _| ctx.tree().set_time_scale(scale))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "time_scale",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.tree().time_scale()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "quit",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.quit()))?,
    )?;
    Ok(t)
}

fn audio(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "play",
        lua.create_function(
            move |lua, (path, volume, pitch): (String, Option<f32>, Option<f32>)| {
                let cached = s.clips.borrow().get(&path).map(|h| h.get().id);
                let played = s.with_ctx(|ctx, _| {
                    let clip = match cached {
                        Some(id) => id,
                        None => {
                            let assets = ctx
                                .assets()
                                .ok_or_else(|| "no AssetServer to load it with".to_string())?;
                            let handle = assets
                                .audio_clip(&path, ctx.audio())
                                .map_err(|e| e.to_string())?;
                            let id = handle.get().id;
                            s.clips.borrow_mut().insert(path.clone(), handle);
                            id
                        }
                    };
                    ctx.audio()
                        .play(clip, volume.unwrap_or(1.0), pitch.unwrap_or(1.0));
                    Ok::<(), String>(())
                })?;
                played.map_err(|e| located(lua, format!("`audio.play`: {path}: {e}")))
            },
        )?,
    )?;
    Ok(t)
}

fn time(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "now",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.time()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "delta",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.delta()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "frame",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.frame()))?,
    )?;
    Ok(t)
}

/// `require(name)`: a file under `scripts/` (`.luau` or `.lua` may be
/// left off), run once in its own environment; its result is cached.
fn require(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<mlua::Function> {
    let s = shared.clone();
    lua.create_function(move |lua, name: String| {
        if !name.starts_with("scripts/") || name.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(located(
                lua,
                format!("`require`: `{name}` is not a file under `scripts/`"),
            ));
        }
        let candidates: Vec<String> = if name.ends_with(".luau") || name.ends_with(".lua") {
            vec![name.clone()]
        } else {
            vec![format!("{name}.luau"), format!("{name}.lua")]
        };
        if let Some(path) = candidates
            .iter()
            .find(|p| s.modules.borrow().contains_key(*p))
        {
            return Ok(s.modules.borrow()[path].clone());
        }
        let Some((path, text)) = candidates
            .iter()
            .find_map(|p| (s.source)(p).map(|t| (p.clone(), t)))
        else {
            return Err(located(lua, format!("`require`: `{name}` not found")));
        };
        if s.requiring.borrow().contains(&path) {
            let chain = s.requiring.borrow().join(" → ");
            return Err(located(
                lua,
                format!("`require`: a cycle: {chain} → {path}"),
            ));
        }
        let env = lua.create_table()?;
        let meta = lua.create_table()?;
        meta.raw_set("__index", lua.globals())?;
        env.set_metatable(Some(meta))?;
        s.requiring.borrow_mut().push(path.clone());
        s.module_texts
            .borrow_mut()
            .insert(path.clone(), text.clone());
        let result = lua
            .load(text)
            .set_name(format!("@{path}"))
            .set_environment(env)
            .eval::<Value>();
        s.requiring.borrow_mut().pop();
        let value = match result? {
            Value::Nil => Value::Boolean(true),
            v => v,
        };
        s.modules.borrow_mut().insert(path, value.clone());
        Ok(value)
    })
}
