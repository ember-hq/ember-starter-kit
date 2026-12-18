//! Node methods added since v0.4 (round Q2): what every node has, and
//! what only some classes have (`timer:start()`, `camera:shake(3, 0.2)`).
//!
//! They are looked up **last**, after the script's own fields and
//! functions, so a v0.3 script with a field or a function of the same
//! name keeps working (ADR-089). The class ones are there only on a node
//! of that class: `h.start` is `nil` on a `Sprite`.

use crate::host::Shared;
use crate::node::{NodeHandle, located};
use ember_scene::{
    AnimatedSprite, AudioPlayer, Camera2D, MusicPlayer, Node, Particles2D, Timer, Tween,
};
use mlua::{AnyUserData, IntoLua, Lua, Table, Value, Vector};
use std::rc::Rc;

/// The methods every node has.
const ANY: &[&str] = &[
    "node_name",
    "parent",
    "children",
    "global_position",
    "groups",
    "is_in_group",
    "add_to_group",
    "remove_from_group",
];

/// The methods of a node that draws through a material (v0.4 L2):
/// `Sprite`, `AnimatedSprite`, `Shape2D`, `Label2D`, `Particles2D`,
/// `TileMap`, `ScreenEffect`.
const DRAWN: &[&str] = &["material_param", "set_material_param"];

/// The methods of one class.
const BY_CLASS: &[(&str, &[&str])] = &[
    ("Timer", &["start", "stop", "time_left"]),
    ("Tween", &["play", "stop", "is_playing"]),
    (
        "AnimatedSprite",
        &["play", "restart", "stop", "is_playing", "is_finished"],
    ),
    ("Particles2D", &["restart"]),
    ("AudioPlayer", &["play", "stop"]),
    ("MusicPlayer", &["play", "stop", "is_playing"]),
    ("Camera2D", &["shake"]),
];

/// `node`'s class among [`BY_CLASS`].
fn class_of(node: &dyn Node) -> Option<&'static str> {
    let n = node.as_any();
    Some(match () {
        _ if n.is::<Timer>() => "Timer",
        _ if n.is::<Tween>() => "Tween",
        _ if n.is::<AnimatedSprite>() => "AnimatedSprite",
        _ if n.is::<Particles2D>() => "Particles2D",
        _ if n.is::<AudioPlayer>() => "AudioPlayer",
        _ if n.is::<MusicPlayer>() => "MusicPlayer",
        _ if n.is::<Camera2D>() => "Camera2D",
        _ => return None,
    })
}

/// Whether `node` has the late method `name`.
pub(crate) fn has(node: &dyn Node, name: &str) -> bool {
    ANY.contains(&name)
        || (DRAWN.contains(&name) && node.material().is_some())
        || class_of(node).is_some_and(|class| {
            BY_CLASS
                .iter()
                .any(|(c, names)| *c == class && names.contains(&name))
        })
}

/// Every late method and the class it is on (`None`: every node), for
/// the API reference's check.
pub(crate) fn all() -> impl Iterator<Item = (Option<&'static str>, &'static str)> {
    let any = ANY.iter().chain(DRAWN).map(|n| (None, *n));
    let classes = BY_CLASS
        .iter()
        .flat_map(|(c, names)| names.iter().map(move |n| (Some(*c), *n)));
    any.chain(classes)
}

/// Run `f` on the node of `ud`, or say what `method` is for.
fn on<R>(
    lua: &Lua,
    ud: &AnyUserData,
    method: &str,
    f: impl FnOnce(&mut dyn Node) -> Option<R>,
) -> mlua::Result<R> {
    let h = ud
        .borrow::<NodeHandle>()
        .map_err(|_| located(lua, format!("`{method}` takes a node (call it with `:`)")))?;
    h.with_node(f)?
        .ok_or_else(|| located(lua, format!("that node has no `{method}`")))
}

/// `node` as a `T`, to change it.
fn cast<T: 'static>(node: &mut dyn Node) -> Option<&mut T> {
    node.as_any_mut().downcast_mut::<T>()
}

/// One shared table, name → function.
pub(crate) fn table(shared: &Rc<Shared>) -> mlua::Result<Table> {
    let lua = &shared.lua;
    let t = lua.create_table()?;

    t.raw_set(
        "start",
        lua.create_function(|lua, (ud, seconds): (AnyUserData, Option<f32>)| {
            on(lua, &ud, "start", |n| {
                let timer = cast::<Timer>(n)?;
                if let Some(seconds) = seconds {
                    timer.wait_time = seconds;
                }
                timer.start();
                Some(())
            })
        })?,
    )?;
    t.raw_set(
        "time_left",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "time_left", |n| {
                cast::<Timer>(n).map(|t| t.time_left())
            })
        })?,
    )?;
    t.raw_set(
        "play",
        lua.create_function(|lua, (ud, clip): (AnyUserData, Option<String>)| {
            let known = on(lua, &ud, "play", |n| {
                if let Some(s) = cast::<AnimatedSprite>(n) {
                    let clip = clip.clone().unwrap_or_else(|| s.clip().to_string());
                    if clip.is_empty() {
                        s.restart();
                        return Some(true);
                    }
                    return Some(s.play(&clip));
                }
                if let Some(x) = cast::<Tween>(n) {
                    x.play();
                } else if let Some(x) = cast::<AudioPlayer>(n) {
                    x.play();
                } else {
                    cast::<MusicPlayer>(n)?.play();
                }
                Some(true)
            })?;
            if known {
                Ok(())
            } else {
                Err(located(
                    lua,
                    format!("`play`: no clip {:?}", clip.unwrap_or_default()),
                ))
            }
        })?,
    )?;
    t.raw_set(
        "stop",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "stop", |n| {
                if let Some(x) = cast::<Timer>(n) {
                    x.stop();
                } else if let Some(x) = cast::<Tween>(n) {
                    x.stop();
                } else if let Some(x) = cast::<AnimatedSprite>(n) {
                    x.stop();
                } else if let Some(x) = cast::<AudioPlayer>(n) {
                    x.stop();
                } else {
                    cast::<MusicPlayer>(n)?.stop();
                }
                Some(())
            })
        })?,
    )?;
    t.raw_set(
        "restart",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "restart", |n| {
                if let Some(x) = cast::<AnimatedSprite>(n) {
                    x.restart();
                } else {
                    cast::<Particles2D>(n)?.restart();
                }
                Some(())
            })
        })?,
    )?;
    t.raw_set(
        "is_playing",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "is_playing", |n| {
                if let Some(x) = cast::<Tween>(n) {
                    return Some(x.is_running());
                }
                if let Some(x) = cast::<AnimatedSprite>(n) {
                    return Some(x.is_playing());
                }
                cast::<MusicPlayer>(n).map(|x| x.is_playing())
            })
        })?,
    )?;
    t.raw_set(
        "is_finished",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "is_finished", |n| {
                cast::<AnimatedSprite>(n).map(|x| x.is_finished())
            })
        })?,
    )?;
    t.raw_set(
        "shake",
        lua.create_function(|lua, (ud, intensity, duration): (AnyUserData, f32, f32)| {
            on(lua, &ud, "shake", |n| {
                cast::<Camera2D>(n)?.shake(intensity, duration);
                Some(())
            })
        })?,
    )?;

    // --- Every drawable node: its material (v0.4 L2) ---

    t.raw_set(
        "material_param",
        lua.create_function(|lua, (ud, name): (AnyUserData, String)| {
            let got = on(lua, &ud, "material_param", |n| {
                n.material()?;
                Some(ember_scene::material::material_param(n, &name))
            })?;
            match got {
                Ok(v) => crate::bridge::to_lua(lua, &v),
                Err(e) => Err(located(lua, format!("`material_param`: {e}"))),
            }
        })?,
    )?;
    t.raw_set(
        "set_material_param",
        lua.create_function(|lua, (ud, name, value): (AnyUserData, String, Value)| {
            let value = crate::bridge::from_lua(&value)
                .map_err(|e| located(lua, format!("`set_material_param`: {e}")))?;
            let done = on(lua, &ud, "set_material_param", |n| {
                n.material()?;
                Some(ember_scene::material::set_material_param(n, &name, &value))
            })?;
            done.map_err(|e| located(lua, format!("`set_material_param`: {e}")))
        })?,
    )?;

    // --- Every node ---

    t.raw_set(
        "node_name",
        lua.create_function(|lua, ud: AnyUserData| {
            on(lua, &ud, "node_name", |n| Some(n.name().to_string()))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "parent",
        lua.create_function(move |lua, ud: AnyUserData| {
            let id = id_of(lua, &ud, "parent")?;
            match s.with_ctx(|ctx, _| ctx.tree().parent(id))? {
                Some(p) => NodeHandle::new(&s, p).into_lua(lua),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "children",
        lua.create_function(move |lua, ud: AnyUserData| {
            let id = id_of(lua, &ud, "children")?;
            let ids = s.with_ctx(|ctx, _| ctx.tree().children(id).to_vec())?;
            let list = lua.create_table_with_capacity(ids.len(), 0)?;
            for id in ids {
                list.raw_push(NodeHandle::new(&s, id))?;
            }
            Ok(list)
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "global_position",
        lua.create_function(move |lua, ud: AnyUserData| {
            let id = id_of(lua, &ud, "global_position")?;
            let p = s.with_ctx(|ctx, frame| {
                // SAFETY: the running frame's node, lent by `LuaHost::run`
                // for as long as the frame is set; only read, here.
                let place = unsafe { &*frame.node }.transform().copied();
                ctx.tree().note_place(frame.id, place);
                ctx.tree().global_position(id)
            })?;
            Ok(Vector::new(p.x, p.y, 0.0))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "groups",
        lua.create_function(move |lua, ud: AnyUserData| {
            let id = id_of(lua, &ud, "groups")?;
            s.with_ctx(|ctx, _| ctx.tree().groups_of(id).to_vec())
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "is_in_group",
        lua.create_function(move |lua, (ud, group): (AnyUserData, String)| {
            let id = id_of(lua, &ud, "is_in_group")?;
            s.with_ctx(|ctx, _| ctx.tree().groups_of(id).contains(&group))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "add_to_group",
        lua.create_function(move |lua, (ud, group): (AnyUserData, String)| {
            let id = id_of(lua, &ud, "add_to_group")?;
            s.with_ctx(|ctx, _| ctx.tree().add_to_group(id, &group))
        })?,
    )?;
    let s = shared.clone();
    t.raw_set(
        "remove_from_group",
        lua.create_function(move |lua, (ud, group): (AnyUserData, String)| {
            let id = id_of(lua, &ud, "remove_from_group")?;
            s.with_ctx(|ctx, _| ctx.tree().remove_from_group(id, &group))
        })?,
    )?;
    Ok(t)
}

fn id_of(lua: &Lua, ud: &AnyUserData, method: &str) -> mlua::Result<ember_scene::NodeId> {
    ud.borrow::<NodeHandle>()
        .map(|h| h.id)
        .map_err(|_| located(lua, format!("`{method}` takes a node (call it with `:`)")))
}
