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
//! | `input.to_world(p)` | a screen point (a touch's position) in world units, through the camera |
//! | `input.touches()` | every finger: `{ id, position, phase }` |
//! | `input.pasted()` | text the player pasted this frame, or `nil` |
//! | `tree.find(path)` | a node by path from the scene's root, or `nil` |
//! | `tree.group(name)` | the nodes in a group, in join order |
//! | `tree.spawn(scene, parent?)` | instance an `.escene` under `parent` (default: the running node) |
//! | `tree.change_scene(scene)` / `tree.quit()` | at the end of the frame |
//! | `tree.set_paused(b)` / `tree.is_paused()` | only `"always"` nodes process while paused (`self:set_process_mode`) |
//! | `tree.set_time_scale(s)` / `tree.time_scale()` | every `dt` times `s` (slow motion, 0 freezes) |
//! | `tree.set_shadows(on)` / `tree.shadows()` | every light's shadows off or on (v0.4 L3) |
//! | `tree.view_size()` | the screen's size in screen units, grown by the canvas fit |
//! | `audio.play(clip, volume?, pitch?)` | play a sound once |
//! | `audio.set_master_volume(v)` / `audio.master_volume()` | every sound, 0..1 |
//! | `physics.ray(from, to, mask?)` | the first body on a line, where and on which side |
//! | `time.now()` / `time.delta()` / `time.frame()` | the tree's clock |
//! | `perf.frame()` / `perf.scripts(n?)` / `perf.slowest()` / `perf.stop()` / `perf.clock()` | the profiler (v0.4 D3) |
//! | `window.set_fullscreen(on)` / `window.is_fullscreen()` | after the frame (ADR-093) |
//! | `clipboard.copy(text)` | after the frame; on the web, after a click if need be |
//! | `files.export(name, text)` / `files.exported()` | a text file to Downloads, or a download |
//! | `files.pick(accept?)` / `files.opened()` | the web's picker; files dropped or picked |
//! | `storage.get(key, default?)` / `set(key, value)` / `remove(key)` / `has(key)` | the game's saves (`storage.rs`) |
//! | `saves.setup` / `write` / `read` / `backup` / `restore` / `erase` / `code` / `import` | the save kit: backups, versions, save codes (`save_kit.rs`) |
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
    "vec2",
    "float",
    "int",
    "input",
    "tree",
    "audio",
    "physics",
    "time",
    "perf",
    "window",
    "clipboard",
    "files",
    "storage",
    "saves",
    "require",
    "print",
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
    vm.set_global("physics", physics(lua, shared)?)?;
    vm.set_global("time", time(lua, shared)?)?;
    vm.set_global("perf", perf(lua, shared)?)?;
    vm.set_global("window", window(lua, shared)?)?;
    vm.set_global("clipboard", clipboard(lua, shared)?)?;
    vm.set_global("files", files(lua, shared)?)?;
    vm.set_global("storage", crate::storage::table(lua, &shared.saves)?)?;
    vm.set_global("saves", crate::save_kit::table(lua, &shared.saves)?)?;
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
            if let Some(lines) = s.capture.borrow_mut().as_mut() {
                lines.push(line);
                return Ok(());
            }
            match &*s.print.borrow() {
                Some(sink) => sink(&line),
                None => ember_core::log::info(&line),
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
    let s = shared.clone();
    t.raw_set(
        "to_world",
        lua.create_function(move |_, p: mlua::Vector| {
            s.with_ctx(|ctx, _| vector(ctx.to_world(Vec2::new(p.x(), p.y()))))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "touches",
        lua.create_function(move |lua, ()| {
            let points = s.with_ctx(|ctx, _| ctx.input().touch_points.clone())?;
            let list = lua.create_table_with_capacity(points.len(), 0)?;
            for p in points {
                let one = lua.create_table()?;
                one.raw_set("id", p.id)?;
                one.raw_set("position", vector(p.position))?;
                one.raw_set(
                    "phase",
                    match p.phase {
                        ember_input::TouchPhase::Started => "started",
                        ember_input::TouchPhase::Moved => "moved",
                        ember_input::TouchPhase::Stationary => "held",
                        ember_input::TouchPhase::Ended => "ended",
                        _ => "cancelled",
                    },
                )?;
                list.raw_push(one)?;
            }
            Ok(list)
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "pasted",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.input().pasted.clone()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "strength",
        lua.create_function(move |_, a: String| {
            s.with_ctx(|ctx, _| ctx.input().action_strength(&a))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "stick",
        lua.create_function(move |lua, side: String| {
            let right = side_of(lua, "stick", &side)?;
            s.with_ctx(|ctx, _| {
                let i = ctx.input();
                vector(if right {
                    i.gamepad_right_stick
                } else {
                    i.gamepad_left_stick
                })
            })
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "trigger",
        lua.create_function(move |lua, side: String| {
            let right = side_of(lua, "trigger", &side)?;
            s.with_ctx(|ctx, _| {
                let i = ctx.input();
                if right {
                    i.gamepad_right_trigger
                } else {
                    i.gamepad_left_trigger
                }
            })
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "gamepads",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.input().gamepads.clone()))?,
    )?;
    Ok(t)
}

/// `"right"` is `true`, `"left"` is `false`; anything else is an error.
fn side_of(lua: &Lua, call: &str, side: &str) -> mlua::Result<bool> {
    match side {
        "left" => Ok(false),
        "right" => Ok(true),
        _ => Err(crate::node::located(
            lua,
            format!("`input.{call}`: {side:?} is not a side (\"left\" or \"right\")"),
        )),
    }
}

/// The game's window (ADR-093).
fn window(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "set_fullscreen",
        lua.create_function(move |_, on: bool| s.with_ctx(|ctx, _| ctx.set_fullscreen(on)))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "is_fullscreen",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.is_fullscreen()))?,
    )?;
    Ok(t)
}

/// Text files in and out (ADR-093): saved to Downloads or as a download,
/// taken in by drag and drop or, on the web, the picker.
fn files(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "export",
        lua.create_function(move |_, (name, text): (String, String)| {
            s.with_ctx(|ctx, _| ctx.save_file(name, text))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "exported",
        lua.create_function(move |_, ()| {
            s.with_ctx(|ctx, _| match ctx.input().exported.clone() {
                Some(Ok(path)) => (Some(path), None),
                Some(Err(e)) => (None, Some(e)),
                None => (None, None),
            })
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "pick",
        lua.create_function(move |_, accept: Option<String>| {
            s.with_ctx(|ctx, _| ctx.pick_file(accept))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "opened",
        lua.create_function(move |lua, ()| {
            let opened = s.with_ctx(|ctx, _| ctx.input().files.clone())?;
            let list = lua.create_table()?;
            for file in opened {
                let one = lua.create_table()?;
                one.raw_set("name", file.name)?;
                one.raw_set("text", file.text)?;
                list.raw_push(one)?;
            }
            Ok(list)
        })?,
    )?;
    Ok(t)
}

/// The system clipboard (ADR-093). Pasting is `input.pasted()`.
fn clipboard(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "copy",
        lua.create_function(move |_, text: String| s.with_ctx(|ctx, _| ctx.copy_text(text)))?,
    )?;
    Ok(t)
}

fn physics(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "ray",
        lua.create_function(
            move |lua, (from, to, mask): (Vector, Vector, Option<u32>)| {
                let at = |v: Vector| Vec2::new(v.x(), v.y());
                let hit =
                    s.with_ctx(|ctx, _| ctx.ray(at(from), at(to), mask.unwrap_or(u32::MAX)))?;
                let Some((hit, body)) = hit else {
                    return Ok(Value::Nil);
                };
                let out = lua.create_table()?;
                out.raw_set("point", vector(hit.point))?;
                out.raw_set("normal", vector(hit.normal))?;
                out.raw_set("distance", hit.distance)?;
                if let Some(id) = body {
                    out.raw_set("node", node(lua, &s, id)?)?;
                }
                Ok(Value::Table(out))
            },
        )?,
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
        "set_shadows",
        lua.create_function(move |_, on: bool| s.with_ctx(|ctx, _| ctx.tree().set_shadows(on)))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "shadows",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.tree().shadows()))?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "view_size",
        lua.create_function(move |_, ()| {
            let r = s.with_ctx(|ctx, _| ctx.viewport())?;
            Ok(mlua::Vector::new(r.w, r.h, 0.0))
        })?,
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
    let s = shared.clone();
    t.raw_set(
        "set_master_volume",
        lua.create_function(move |_, volume: f32| {
            s.with_ctx(|ctx, _| ctx.audio().set_master_volume(volume.clamp(0.0, 1.0)))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "master_volume",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.audio().master_volume()))?,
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

/// `perf`: the profiler's last frame (v0.4 D3, ADR-099). Reading it turns
/// the profiler on; the first frame reads as zeros until one closes.
fn perf(lua: &Lua, shared: &Rc<Shared>) -> mlua::Result<Table> {
    use ember_scene::{FrameProfile, ScriptTime};
    fn last(ctx: &mut ember_scene::NodeContext) -> FrameProfile {
        let tree = ctx.tree();
        tree.set_profiling(true);
        tree.profile().clone()
    }
    fn script(lua: &Lua, s: &ScriptTime) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.raw_set("path", s.path.as_str())?;
        t.raw_set("ms", s.ms)?;
        t.raw_set("calls", s.calls)?;
        Ok(t)
    }
    let t = lua.create_table()?;
    let s = shared.clone();
    t.raw_set(
        "frame",
        lua.create_function(move |lua, ()| {
            let f = s.with_ctx(|ctx, _| last(ctx))?;
            let t = lua.create_table()?;
            t.raw_set("frame", f.frame)?;
            t.raw_set("total", f.total_ms)?;
            t.raw_set("scripts", f.scripts_ms)?;
            t.raw_set("physics", f.physics_ms)?;
            t.raw_set("process", f.process_ms)?;
            t.raw_set("ui", f.ui_ms)?;
            t.raw_set("draw", f.draw_ms)?;
            t.raw_set("fps", f.fps)?;
            t.raw_set("draw_calls", f.draw_calls)?;
            t.raw_set("nodes", f.nodes)?;
            Ok(t)
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "scripts",
        lua.create_function(move |lua, n: Option<usize>| {
            let f = s.with_ctx(|ctx, _| last(ctx))?;
            let list = lua.create_table()?;
            for (i, st) in f.scripts.iter().take(n.unwrap_or(usize::MAX)).enumerate() {
                list.raw_set(i + 1, script(lua, st)?)?;
            }
            Ok(list)
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "slowest",
        lua.create_function(move |lua, ()| {
            let f = s.with_ctx(|ctx, _| last(ctx))?;
            f.slowest().map(|st| script(lua, st)).transpose()
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "stop",
        lua.create_function(move |_, ()| s.with_ctx(|ctx, _| ctx.tree().set_profiling(false)))?,
    )?;
    t.raw_set(
        "clock",
        lua.create_function(|_, ()| Ok(ember_core::perf::now()))?,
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
