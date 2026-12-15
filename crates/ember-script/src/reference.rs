//! The Luau API reference (v0.3 U2, ADR-068): every global, engine
//! table function and node method a script can call, with its
//! signature and what it does, and the built-in nodes' properties read
//! from the `ClassDB`.
//!
//! [`ENTRIES`] is checked against the running VM (`tests/reference.rs`):
//! a function the engine registers without an entry here, or an entry
//! for one it does not register, fails the tests. [`markdown`] writes
//! the page, committed as `crates/ember-script/API.md`, with every
//! class the game can use (scene and UI); the `ember` facade's tests
//! (`tests/script_api.rs`, which see both) fail when that file or
//! [`SIGNALS`] is stale (`make script-api` writes it again).

use ember_core::{ClassDB, Variant};
use ember_scene::class_db::ClassDbNodes;
use std::fmt::Write;

/// Where a function lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// A global function (`vec2(x, y)`).
    Global,
    /// A function of an engine table (`input.pressed`).
    Table(&'static str),
    /// A method of a node handle (`h:get_node`).
    Node,
}

/// One documented function.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub scope: Scope,
    pub name: &'static str,
    /// Its arguments and result, as a script writes the call.
    pub signature: &'static str,
    pub doc: &'static str,
}

const fn global(name: &'static str, signature: &'static str, doc: &'static str) -> Entry {
    Entry {
        scope: Scope::Global,
        name,
        signature,
        doc,
    }
}

const fn table(
    t: &'static str,
    name: &'static str,
    signature: &'static str,
    doc: &'static str,
) -> Entry {
    Entry {
        scope: Scope::Table(t),
        name,
        signature,
        doc,
    }
}

const fn node(name: &'static str, signature: &'static str, doc: &'static str) -> Entry {
    Entry {
        scope: Scope::Node,
        name,
        signature,
        doc,
    }
}

/// The engine tables, in the order the page lists them.
pub const TABLES: &[(&str, &str)] = &[
    (
        "input",
        "The game's actions (`actions.ron`) and the pointer.",
    ),
    ("tree", "The scene tree: finding, spawning, scenes, pause."),
    ("audio", "Sounds."),
    ("time", "The tree's clock."),
    (
        "storage",
        "The game's saves: `localStorage` on the web, a file per key natively (ADR-080). Works outside callbacks too.",
    ),
];

/// Every function a script can call.
pub const ENTRIES: &[Entry] = &[
    global(
        "vec2",
        "vec2(x, y) → vector",
        "A 2D point or direction (a Luau `vector`: `v.x`, `v.y`, `+`, `*`).",
    ),
    global(
        "float",
        "float(x) → typed value",
        "In `export`: makes a field a float, so `float(0)` can later hold `0.5`.",
    ),
    global(
        "int",
        "int(x) → typed value",
        "In `export`: makes a field an integer. An error for a number that is not whole.",
    ),
    global(
        "print",
        "print(…)",
        "Writes its arguments, tab-separated, to the Output panel (stdout in the player).",
    ),
    global(
        "require",
        "require(\"scripts/name\") → value",
        "Another file's result, run once and shared. Only files under `scripts/`; `.luau` may be left off. A cycle is an error.",
    ),
    table(
        "input",
        "pressed",
        "input.pressed(action) → bool",
        "The action went down this frame.",
    ),
    table(
        "input",
        "down",
        "input.down(action) → bool",
        "The action is held.",
    ),
    table(
        "input",
        "released",
        "input.released(action) → bool",
        "The action went up this frame.",
    ),
    table(
        "input",
        "axis",
        "input.axis(negative, positive) → number",
        "-1 to 1 from two actions.",
    ),
    table(
        "input",
        "vector",
        "input.vector(left, right, up, down) → vector",
        "A direction of length at most 1 from four actions.",
    ),
    table(
        "input",
        "pointer",
        "input.pointer() → vector",
        "The mouse or first touch, in screen units.",
    ),
    table(
        "input",
        "pointer_world",
        "input.pointer_world() → vector",
        "The pointer in world units, through the camera.",
    ),
    table(
        "tree",
        "find",
        "tree.find(path) → node?",
        "A node by path from the scene's root, or `nil`.",
    ),
    table(
        "tree",
        "group",
        "tree.group(name) → {node}",
        "The nodes in a group, in the order they joined it.",
    ),
    table(
        "tree",
        "spawn",
        "tree.spawn(scene, parent?) → node",
        "Instances an `.escene` under `parent` (default: the running node). It is readied at the end of the pass.",
    ),
    table(
        "tree",
        "change_scene",
        "tree.change_scene(scene)",
        "Replaces the running scene at the end of the frame.",
    ),
    table(
        "tree",
        "quit",
        "tree.quit()",
        "Ends the game at the end of the frame.",
    ),
    table(
        "tree",
        "set_paused",
        "tree.set_paused(paused)",
        "Pauses the tree: only nodes whose process mode comes out `always` run; bodies and areas stand still.",
    ),
    table(
        "tree",
        "is_paused",
        "tree.is_paused() → bool",
        "Whether the tree is paused.",
    ),
    table(
        "tree",
        "set_time_scale",
        "tree.set_time_scale(scale)",
        "Multiplies every `dt` and the clock: 0.5 is slow motion. Negative is 0.",
    ),
    table(
        "tree",
        "time_scale",
        "tree.time_scale() → number",
        "The time scale (1 by default).",
    ),
    table(
        "audio",
        "play",
        "audio.play(clip, volume?, pitch?)",
        "Plays a sound file once. Clips load on first use and stay loaded.",
    ),
    table(
        "time",
        "now",
        "time.now() → number",
        "Seconds since the tree started, scaled.",
    ),
    table(
        "time",
        "delta",
        "time.delta() → number",
        "This step's `dt`.",
    ),
    table(
        "time",
        "frame",
        "time.frame() → integer",
        "Frames since the tree started.",
    ),
    table(
        "storage",
        "get",
        "storage.get(key, default?) → value",
        "A saved value, or `default` (`nil`) when there is none.",
    ),
    table(
        "storage",
        "set",
        "storage.set(key, value) → bool",
        "Saves a number, string, bool, vector or table of them; `nil` removes. `false` when the write failed.",
    ),
    table(
        "storage",
        "remove",
        "storage.remove(key) → bool",
        "Removes a saved value. `false` when the write failed.",
    ),
    table(
        "storage",
        "has",
        "storage.has(key) → bool",
        "Whether a value is saved under `key`.",
    ),
    node(
        "get_node",
        "h:get_node(path) → node?",
        "A node by path from `h` (`\"Gun\"`, `\"../Hud/Score\"`), or `nil`.",
    ),
    node(
        "call",
        "h:call(method, …) → value",
        "Runs another scripted node's function with the arguments; its first result.",
    ),
    node(
        "emit",
        "h:emit(signal, …)",
        "Emits a signal the script declares in `signals = { … }`.",
    ),
    node(
        "connect",
        "h:connect(source, signal, method)",
        "Calls `h`'s function `method` when `source` (a node or a path from `h`) emits `signal`.",
    ),
    node(
        "free",
        "h:free()",
        "Removes the node and its children at the end of the pass.",
    ),
    node(
        "is_valid",
        "h:is_valid() → bool",
        "Whether the node is still in the tree.",
    ),
    node(
        "set_process_mode",
        "h:set_process_mode(mode)",
        "`\"inherit\"` (the default), `\"pausable\"` or `\"always\"`: whether the node runs while the tree is paused. Children inherit it.",
    ),
    node(
        "move_and_slide",
        "h:move_and_slide() → bool",
        "A `KinematicBody2D` moves by its `velocity` for this step, sliding along what it hits. Whether it hit anything.",
    ),
    node(
        "is_on_floor",
        "h:is_on_floor() → bool",
        "A `KinematicBody2D` touched a floor in its last `move_and_slide`.",
    ),
    node(
        "is_on_wall",
        "h:is_on_wall() → bool",
        "A `KinematicBody2D` touched a wall in its last `move_and_slide`.",
    ),
    node(
        "is_on_ceiling",
        "h:is_on_ceiling() → bool",
        "A `KinematicBody2D` touched a ceiling in its last `move_and_slide`.",
    ),
];

/// The engine signals a script connects to by name (`h:connect(source,
/// "clicked", "on_click")`): name, the class that emits it, and what
/// the handler gets after `self`. Checked against
/// `ember_scene::engine_signals` (the `ember` facade's tests).
pub const SIGNALS: &[(&str, &str, &str)] = &[
    ("timeout", "Timer", "—"),
    ("animation_finished", "AnimatedSprite", "the clip's name"),
    ("tween_finished", "Tween", "—"),
    ("path_ended", "PathFollow2D", "—"),
    ("particles_finished", "Particles2D", "—"),
    ("body_entered", "Area2D", "the body"),
    ("body_exited", "Area2D", "the body"),
    ("clicked", "Button", "—"),
    ("text_changed", "TextInput", "the text"),
    ("text_submitted", "TextInput", "the text (Enter)"),
    ("value_changed", "ProgressBar", "the value"),
];

/// The functions of `scope`, in [`ENTRIES`] order.
pub fn entries(scope: Scope) -> impl Iterator<Item = &'static Entry> {
    ENTRIES.iter().filter(move |e| e.scope == scope)
}

const INTRO: &str = "\
<!-- Generated by ember-script (src/reference.rs). Do not edit: run `make script-api`. -->

# The Ember Luau API

A script is a `.luau` file attached to a node (`script:` in the scene, or the
inspector). It **extends** that node: `self` is the node, with its built-in
properties (`self.position`) and the script's own fields. Luau's `math`,
`string`, `table` and `vector` libraries are there; `os`, `io` and file
access are not.

```lua
export = { speed = 120, phase = float(0) }  -- fields the inspector shows and the scene saves
signals = { \"died\" }                       -- signals this script may emit

function ready(self) end                    -- once, when the node enters the tree
function process(self, dt) end              -- every frame
function physics_process(self, dt) end      -- every fixed step (1/60 s)
function jump(self, height) end             -- your own: self:jump(3), other:call(\"jump\", 3)
```

An error stops that node's script (the node goes on without it) and is
reported once as `path:line: message`. While playing in the editor, saving
the fixed script reloads it: nodes keep their fields, a stopped script
starts again from `ready`.

Engine tables and node methods work only inside a callback; `vec2`, `float`,
`int`, `print`, `require` and `storage` work anywhere.
";

const HANDLES: &str = "\
A node handle (`self`, `h:get_node(…)`, `tree.find(…)`, a signal's
arguments) reads and writes the node's **properties** by name
(`h.position = vec2(0, 0)`), then its methods (below), then, for a scripted
node, its script's fields. On `self` only, `self:name(…)` also calls the
script's own function `name`.

Properties and methods win over a field, so an export named like one is
hidden: with `export = { width = 36 }` on a `Path2D`, `self.width` is the
path's own `width`, and an export `free` is hidden by `h:free()` on any
node. The engine warns about it once; rename the export (`deck_width`).
";

/// The whole reference page: the functions, then `classes`' nodes and
/// their properties (name, kind, default).
pub fn markdown(classes: &ClassDB) -> String {
    let mut out = String::from(INTRO);
    let row = |out: &mut String, e: &Entry| {
        let _ = writeln!(out, "| `{}` | {} |", e.signature, e.doc);
    };
    out.push_str("\n## Globals\n\n| Call | |\n|---|---|\n");
    for e in entries(Scope::Global) {
        row(&mut out, e);
    }
    for (name, about) in TABLES {
        let _ = write!(out, "\n## `{name}`\n\n{about}\n\n| Call | |\n|---|---|\n");
        for e in entries(Scope::Table(name)) {
            row(&mut out, e);
        }
    }
    out.push_str("\n## Nodes\n\n");
    out.push_str(HANDLES);
    out.push_str("\n| Method | |\n|---|---|\n");
    for e in entries(Scope::Node) {
        row(&mut out, e);
    }
    out.push_str("\n## Engine signals\n\nConnect a script function to them by name: `self:connect(\"Start\", \"clicked\", \"on_start\")`.\n\n| Signal | Emitted by | The handler gets (after `self`) |\n|---|---|---|\n");
    for (name, class, args) in SIGNALS {
        let _ = writeln!(out, "| `{name}` | {class} | {args} |");
    }
    out.push_str("\n## Built-in node properties\n\nWhat `h.name` reads and writes on each built-in class, with its kind and default. UI controls (`Label`, `Button`, `Panel`, …) lay out and take input only under a `UiRoot`, placed by `anchors` and `offset`; put the `UiRoot` under a `CanvasLayer` for a HUD the camera does not move. `nil` leaves a colour or size to the theme.\n");
    let mut names = classes.names();
    names.sort_unstable();
    for class in names {
        let Some(node) = classes.instantiate_node(class) else {
            continue;
        };
        let props = node.property_list();
        if props.is_empty() {
            continue;
        }
        let _ = write!(
            out,
            "\n### {class}\n\n| Property | Kind | Default |\n|---|---|---|\n"
        );
        for p in props {
            let (kind, default) = match node.get_property(p) {
                Some(v) => (kind(&v), literal(&v)),
                None => ("—", String::new()),
            };
            let default = default.replace('|', "\\|");
            let _ = writeln!(out, "| `{p}` | {kind} | `{default}` |");
        }
    }
    out
}

/// A property's kind as a script sees it.
fn kind(v: &Variant) -> &'static str {
    match v {
        Variant::Nil => "nil",
        Variant::Bool(_) => "bool",
        Variant::Int(_) => "integer",
        Variant::Float(_) => "number",
        Variant::String(_) => "string",
        Variant::Vec2(_) => "vector",
        Variant::Color(_) => "color",
        Variant::Array(_) => "array",
        Variant::Map(_) => "table",
        Variant::ObjectRef(_) => "node",
        other => other.type_name(),
    }
}

fn number(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.0}")
    } else {
        format!("{x}")
    }
}

/// A value as a script writes it.
fn literal(v: &Variant) -> String {
    match v {
        Variant::Nil => "nil".into(),
        Variant::Bool(b) => b.to_string(),
        Variant::Int(i) => i.to_string(),
        Variant::Float(f) => number(*f),
        Variant::String(s) => format!("{s:?}"),
        Variant::Vec2(v) => format!(
            "vec2({}, {})",
            number(f64::from(v.x)),
            number(f64::from(v.y))
        ),
        Variant::Color(c) => format!(
            "{{ r = {}, g = {}, b = {}, a = {} }}",
            number(f64::from(c.r)),
            number(f64::from(c.g)),
            number(f64::from(c.b)),
            number(f64::from(c.a))
        ),
        Variant::Array(a) if a.is_empty() => "{}".into(),
        Variant::Map(m) if m.is_empty() => "{}".into(),
        other => other.to_ron(),
    }
}
