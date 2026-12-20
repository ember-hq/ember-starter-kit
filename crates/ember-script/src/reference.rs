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
    /// A method of one built-in class (`timer:start`, v0.4 Q2).
    Class(&'static str),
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

const fn class(
    of: &'static str,
    name: &'static str,
    signature: &'static str,
    doc: &'static str,
) -> Entry {
    Entry {
        scope: Scope::Class(of),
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
    (
        "physics",
        "Asking what is there. World points; bodies are where the last physics step left them.",
    ),
    ("time", "The tree's clock."),
    (
        "perf",
        "The profiler (v0.4 D3): where the last frame's time went, in milliseconds. Reading it turns it on; the editor's Profiler tab shows the same.",
    ),
    (
        "window",
        "The game's window: windowed or fullscreen (ADR-093).",
    ),
    (
        "clipboard",
        "The system clipboard. What the player pastes is `input.pasted()`.",
    ),
    (
        "files",
        "Text files: a save written to the player's Downloads folder (a download on the web), and files the player drops on the window or picks on the web.",
    ),
    (
        "storage",
        "The game's saves: `localStorage` on the web, a file per key natively (ADR-080). Works outside callbacks too.",
    ),
    (
        "saves",
        "The save kit on the same store (ADR-094): each save checked, with rolling backups, a version and steps from older ones, and a save code to copy or keep as a file. Works outside callbacks too.",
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
        "-1 to 1 from two actions: anything in between from a stick.",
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
        "input",
        "touches",
        "input.touches() → {{ id, position, phase }}",
        "Every finger on the screen, oldest first. `phase` is `started`, `moved`, `held`, `ended` or `cancelled`. Empty for a mouse.",
    ),
    table(
        "input",
        "to_world",
        "input.to_world(point) → vector",
        "A point in screen units, like a finger's `position`, in world units through the camera: `pointer_world()` for any point.",
    ),
    table(
        "input",
        "pasted",
        "input.pasted() → string?",
        "The text the player pasted this frame (Cmd or Ctrl+V, or the browser's paste), or `nil`. A focused text field takes it on its own.",
    ),
    table(
        "input",
        "strength",
        "input.strength(action) → number",
        "How strongly an action is held, 0 to 1: 1 from a key or a button, how far a bound stick is pushed past the map's dead zone.",
    ),
    table(
        "input",
        "stick",
        "input.stick(side) → vector",
        "The `\"left\"` or `\"right\"` stick, each part -1 to 1, `y` down like the screen, with no dead zone. With several pads, the one pushed furthest.",
    ),
    table(
        "input",
        "trigger",
        "input.trigger(side) → number",
        "How far the `\"left\"` or `\"right\"` trigger is pulled, 0 to 1.",
    ),
    table(
        "input",
        "gamepads",
        "input.gamepads() → {string}",
        "The names of the pads plugged in, oldest first; empty without one. Every pad drives the same actions. In a browser a pad shows once one of its buttons is pressed.",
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
        "tree",
        "view_size",
        "tree.view_size() → vector",
        "The size of the screen in screen units, the ones of `input.pointer()` and of a `CanvasLayer`: what a HUD needs to stay at the bottom of a taller window.",
    ),
    table(
        "tree",
        "set_shadows",
        "tree.set_shadows(on)",
        "Turns every light's shadows off (`false`) or back on, through scene changes: for a game's settings or a slow machine. A `Light2D` casts them only if its own `shadows` are on.",
    ),
    table(
        "tree",
        "shadows",
        "tree.shadows() → bool",
        "Whether lights may cast shadows (`true` unless turned off).",
    ),
    table(
        "audio",
        "play",
        "audio.play(clip, volume?, pitch?)",
        "Plays a sound file once. Clips load on first use and stay loaded.",
    ),
    table(
        "audio",
        "set_master_volume",
        "audio.set_master_volume(volume)",
        "The volume of every sound and music, 0 to 1.",
    ),
    table(
        "audio",
        "master_volume",
        "audio.master_volume() → number",
        "The volume of every sound and music (1 by default).",
    ),
    table(
        "physics",
        "ray",
        "physics.ray(from, to, mask?) → hit?",
        "The first body on the line, or `nil`: `hit.node`, `hit.point`, `hit.normal` (the side it hit, pointing back) and `hit.distance`. `mask` is the collision layers to meet (all by default).",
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
        "perf",
        "frame",
        "perf.frame() → table",
        "The last frame: `total`, `scripts`, `physics`, `process`, `ui` and `draw` in milliseconds (the CPU's), `fps`, `draw_calls` (requests to the renderer) and `nodes`. Zeros until a frame has been timed.",
    ),
    table(
        "perf",
        "scripts",
        "perf.scripts(n?) → { {path, ms, calls} }",
        "The scripts that ran in the last frame, slowest first (the first `n`). A handler a script ran counts for its own script.",
    ),
    table(
        "perf",
        "slowest",
        "perf.slowest() → {path, ms, calls}?",
        "The last frame's slowest script, or `nil`.",
    ),
    table(
        "perf",
        "stop",
        "perf.stop()",
        "Turn the profiler off again (reading turns it on).",
    ),
    table(
        "perf",
        "clock",
        "perf.clock() → number?",
        "Seconds from a fixed start, to time a piece of code: `local t = perf.clock()`… `perf.clock() - t`. `nil` on the web before the window opened.",
    ),
    table(
        "window",
        "set_fullscreen",
        "window.set_fullscreen(on)",
        "Fullscreen (`true`) or a window, after this frame. On the web, after the player's next click or key if the page may not yet. The editor's Play stays in its window.",
    ),
    table(
        "window",
        "is_fullscreen",
        "window.is_fullscreen() → boolean",
        "Whether the game fills the screen. On the web, Escape leaves fullscreen and this sees it.",
    ),
    table(
        "clipboard",
        "copy",
        "clipboard.copy(text)",
        "Puts `text` on the system clipboard after this frame: a save code to paste elsewhere. On the web, after the player's next click or key if the page may not yet.",
    ),
    table(
        "files",
        "export",
        "files.export(name, text)",
        "Saves `text` as a file after this frame: in the player's Downloads folder (never over a file: `save (2).txt`), or as a download on the web. Only a file name, no folder.",
    ),
    table(
        "files",
        "exported",
        "files.exported() → path?, error?",
        "On the frame after `files.export`: where the file went (its path, or its name on the web), or why it failed. `nil, nil` on other frames.",
    ),
    table(
        "files",
        "pick",
        "files.pick(accept?) → boolean",
        "Opens the browser's file picker (`accept`, e.g. `\".txt\"`) and answers `true`; the file comes in through `files.opened()`. Answers `false` on the desktop, where there is no picker: ask the player to drop the file on the window.",
    ),
    table(
        "files",
        "opened",
        "files.opened() → {{ name, text }}",
        "The text files the player dropped on the window or picked this frame, oldest first. Files over 4 MB or not text are left out.",
    ),
    table(
        "saves",
        "setup",
        "saves.setup({ version, backups, every, migrate })",
        "Once, before the first save: the data's `version` (1), how many `backups` each slot keeps (3, at most 9), how many writes from one backup to the next (`every`, 1; the first write of a session always makes one), and `migrate`, the function that makes each version from the one before: `{ [2] = function(d) d.wings = {} end }`.",
    ),
    table(
        "saves",
        "write",
        "saves.write(slot, data) → bool",
        "Writes `data` (what `storage` carries) to `slot` (1 to 56 letters, digits, `-` or `_`), sealed with a checksum and the version. The save before it rolls back as backup 1 when one is due. `false` when the write failed.",
    ),
    table(
        "saves",
        "read",
        "saves.read(slot) → data?, damaged",
        "The newest save of `slot` that is whole, brought up to the version through `migrate`; else its first whole backup, and `damaged` is `true` (the damaged one is kept as `<slot>.bad`). `nil, false` when there is none. A save made by a newer build is not read, and stays as a backup.",
    ),
    table(
        "saves",
        "backup",
        "saves.backup(slot, n) → data?",
        "Backup `n` of `slot` (1 is the newest), brought up to the version: to show its play time or level before restoring it.",
    ),
    table(
        "saves",
        "restore",
        "saves.restore(slot, n) → bool",
        "Puts backup `n` back in `slot`. What was in the slot becomes backup 1, so nothing is lost.",
    ),
    table(
        "saves",
        "erase",
        "saves.erase(slot) → bool",
        "Removes the slot, its backups and its damaged copy: a \"delete this save\" button.",
    ),
    table(
        "saves",
        "code",
        "saves.code(slot) → string?",
        "The save of `slot` as one line (`EMBER1.…`), to copy (`clipboard.copy`) or keep as a file (`files.export`).",
    ),
    table(
        "saves",
        "import",
        "saves.import(slot, code) → bool, error?",
        "Writes a save code (pasted, or a file's text) into `slot`; spaces and line breaks in it do not matter. The save it replaces becomes backup 1. `false` and why when it is damaged, another game's, or from a newer build.",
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
        "`\"inherit\"` (the default), `\"pausable\"` or `\"always\"`: whether the node runs while the tree is paused. `\"disabled\"` stops it and everything under it, paused tree or not (the editor's pause toggle). Children inherit it.",
    ),
    node(
        "process_mode",
        "h:process_mode() → string",
        "The node's own mode: `\"inherit\"`, `\"pausable\"`, `\"always\"` or `\"disabled\"`. Saved in the scene.",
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
    node(
        "node_name",
        "h:node_name() → string",
        "The node's name in the scene.",
    ),
    node(
        "parent",
        "h:parent() → node?",
        "The node above, or `nil` for the root.",
    ),
    node(
        "children",
        "h:children() → {node}",
        "The nodes right under it, in order.",
    ),
    node(
        "global_position",
        "h:global_position() → vector",
        "Where the node is in the world, its parents' places counted.",
    ),
    node(
        "groups",
        "h:groups() → {string}",
        "The groups the node is in.",
    ),
    node(
        "is_in_group",
        "h:is_in_group(name) → bool",
        "Whether the node is in the group.",
    ),
    node(
        "add_to_group",
        "h:add_to_group(name) → bool",
        "Puts the node in a group. `false` if it was in it already.",
    ),
    node(
        "remove_from_group",
        "h:remove_from_group(name) → bool",
        "Takes the node out of a group. `false` if it was not in it.",
    ),
    node(
        "material_param",
        "h:material_param(name) → value",
        "A node that draws (`Sprite`, `Shape2D`, `ScreenEffect`, …): its material's parameter, as set or the shader's default.",
    ),
    node(
        "set_material_param",
        "h:set_material_param(name, value)",
        "Sets its material's parameter (`sprite:set_material_param(\"progress\", 0.5)`); `nil` puts back the shader's default. An error for a name or a kind the shader does not have.",
    ),
    class(
        "Timer",
        "start",
        "timer:start(seconds?)",
        "Counts down from the start: `seconds` (kept as its `wait_time`), or its `wait_time`.",
    ),
    class("Timer", "stop", "timer:stop()", "Stops it; no `timeout`."),
    class(
        "Timer",
        "time_left",
        "timer:time_left() → number",
        "Seconds to the next `timeout`; 0 when stopped.",
    ),
    class(
        "Tween",
        "play",
        "tween:play()",
        "Plays it from the start. A `from` left empty starts where the property is now. Its `property` may name a material's parameter: `tween.property = \"material_params/progress\"`.",
    ),
    class(
        "Tween",
        "stop",
        "tween:stop()",
        "Stops it where it is; no `tween_finished`.",
    ),
    class(
        "Tween",
        "is_playing",
        "tween:is_playing() → bool",
        "Whether it is moving (or about to).",
    ),
    class(
        "AnimatedSprite",
        "play",
        "sprite:play(clip?)",
        "Plays a clip: another one from its start, the one playing goes on undisturbed. An error for a clip it does not have.",
    ),
    class(
        "AnimatedSprite",
        "restart",
        "sprite:restart()",
        "Plays the clip again from its first frame.",
    ),
    class(
        "AnimatedSprite",
        "stop",
        "sprite:stop()",
        "Stops on the clip's first frame.",
    ),
    class(
        "AnimatedSprite",
        "is_playing",
        "sprite:is_playing() → bool",
        "Whether the clip is moving.",
    ),
    class(
        "AnimatedSprite",
        "is_finished",
        "sprite:is_finished() → bool",
        "Whether a clip that does not loop has reached its end.",
    ),
    class(
        "Particles2D",
        "restart",
        "particles:restart()",
        "Clears the particles and emits again: how a `one_shot` fires once more.",
    ),
    class(
        "AudioPlayer",
        "play",
        "sound:play()",
        "Plays its clip from the start, over any playing.",
    ),
    class(
        "AudioPlayer",
        "stop",
        "sound:stop()",
        "Stops the last one played.",
    ),
    class(
        "MusicPlayer",
        "play",
        "music:play()",
        "Starts it, over `fade_in`. Its `volume` may change while it plays.",
    ),
    class(
        "MusicPlayer",
        "stop",
        "music:stop()",
        "Stops it, over `fade_out`.",
    ),
    class(
        "MusicPlayer",
        "is_playing",
        "music:is_playing() → bool",
        "Whether it plays, or is waiting for its clip.",
    ),
    class(
        "Camera2D",
        "shake",
        "camera:shake(intensity, seconds)",
        "Shakes the view by up to `intensity` world units, fading out. A stronger shake goes on.",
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
    (
        "option_picked",
        "OptionButton",
        "the choice's index (from 0) and its name",
    ),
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

In an `export` table written over several lines, a `--` comment after a
field, or on the lines just above it, says what the field does: the
inspector shows it when the pointer rests on the field.

```lua
export = {
    -- How fast it runs, in pixels a second.
    speed = 120,
    lives = 3,  -- lost on a hit; at 0 the game ends
}
```

An error stops that node's script (the node goes on without it) and is
reported once as `path:line: message`. While playing in the editor, saving
the fixed script reloads it: nodes keep their fields, a stopped script
starts again from `ready`.

Engine tables and node methods work only inside a callback; `vec2`, `float`,
`int`, `print`, `require`, `storage` and `saves` work anywhere.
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
    out.push_str("\n## Methods of one class\n\nOn a node of that class only. A script's own field or function of the same name comes first.\n\n| Class | Method | |\n|---|---|---|\n");
    for e in ENTRIES {
        if let Scope::Class(of) = e.scope {
            let _ = writeln!(out, "| {of} | `{}` | {} |", e.signature, e.doc);
        }
    }
    out.push_str("\n## Engine signals\n\nConnect a script function to them by name: `self:connect(\"Start\", \"clicked\", \"on_start\")`.\n\n| Signal | Emitted by | The handler gets (after `self`) |\n|---|---|---|\n");
    for (name, class, args) in SIGNALS {
        let _ = writeln!(out, "| `{name}` | {class} | {args} |");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = write!(
            out,
            "\n## `editor` (editor scripts only)\n\n{}\n\n| Call | |\n|---|---|\n",
            crate::editor::ABOUT
        );
        for (_, signature, doc) in crate::editor::ENTRIES {
            let _ = writeln!(out, "| `{signature}` | {doc} |");
        }
    }
    let _ = write!(
        out,
        "\n## The console\n\n{}\n\n| Call | |\n|---|---|\n",
        crate::console::ABOUT
    );
    for (_, signature, doc) in crate::console::HELPERS {
        let _ = writeln!(out, "| `{signature}` | {doc} |");
    }
    out.push_str("\n## Built-in node properties\n\nWhat `h.name` reads and writes on each built-in class, with its kind, its default and what it does. UI controls (`Label`, `Button`, `Panel`, …) lay out and take input only under a `UiRoot`, placed by `anchors` and `offset`; put the `UiRoot` under a `CanvasLayer` for a HUD the camera does not move. `nil` leaves a colour or size to the theme.\n");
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
            "\n### {class}\n\n| Property | Kind | Default | What it does |\n|---|---|---|---|\n"
        );
        for p in props {
            let (kind, default) = match node.get_property(p) {
                Some(v) => (kind(&v), literal(&v)),
                None => ("—", String::new()),
            };
            let default = default.replace('|', "\\|");
            let doc = node.property_doc(p).replace('|', "\\|");
            let _ = writeln!(out, "| `{p}` | {kind} | `{default}` | {doc} |");
        }
    }
    out
}

/// A property's kind as a script sees it.
pub fn kind(v: &Variant) -> &'static str {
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
pub fn literal(v: &Variant) -> String {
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
