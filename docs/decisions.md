# Design decisions

Every change to the engine's design gets an ADR (architecture decision
record): the context, the decision, the alternatives I turned down, and the
consequences. Comments in the code cite them by number ("ADR-052"). This
page is the digest: one paragraph per decision, as built in Ember 0.4.

Status words: **accepted** (built as described), **amended** (built, then
changed by a later ADR), **superseded** (replaced), **not built** (agreed,
not implemented yet).
Number 044 is not listed: it was never needed.

## Foundations

### ADR-001
**Scene tree over pure ECS** · amended by ADR-063.
A game is a tree of nodes, like Godot's, rather than an ECS. Turn-based and
UI-heavy games gain nothing from queries over components, and a tree is
easier to read. An optional ECS crate was planned as an escape hatch for
hot loops; ADR-063 dropped it.

### ADR-002
**RON for the scene format** · accepted.
Scenes are `.escene` files in RON (Rusty Object Notation), shaped like
Godot's TSCN: a header, external resources, nodes, connections. RON is
readable, diffs well and maps directly onto serde. See
[scene-format.md](scene-format.md).

### ADR-003
**macroquad as the backend** · amended by ADR-062.
macroquad and miniquad provide the window, rendering, audio and the web
build, behind the server traits. A wgpu renderer was once on the roadmap;
ADR-062 removed it.

### ADR-004
**Typed signals** · accepted.
A signal is a plain Rust type; its type is its identity. Handlers receive
`&T`, so a mistyped signal is a compile error, not a silent no-op.

### ADR-005
**Rust only, no scripting language** · superseded by ADR-068 (Luau scripts) in 0.3.
Games are written in Rust. Scripting was left out until the node model was
settled.

### ADR-006
**Trait crates and implementation crates** · accepted.
`ember-servers` holds only traits (`RenderingServer`, `AudioServer`,
`PhysicsServer`); `ember-render-macroquad` and `ember-audio-macroquad`
implement them. Games depend on the `ember` facade, never on a backend.

### ADR-007
**`slotmap` for `NodeId`** · accepted.
Node ids are generational slotmap keys in a newtype, so an id of a removed
node never points at a new one.

### ADR-008
**Fixed-step physics, variable-step process** · amended by ADR-088.
`physics_process` runs at a fixed 1/60 s (several times in a slow frame,
capped); `process` runs once per frame with the real `dt`. Movement and
collisions go in the first, UI and interpolation in the second.

### ADR-009
**Deferred structural changes** · accepted.
`spawn` and `despawn` requested during a pass return at once (`spawn`
gives the new `NodeId`) but are applied at the end of the pass, like
scene changes, so no callback ever
sees the tree change under it.

### ADR-013
**No global mutable state** · accepted.
Engine crates keep no globals. The `ClassDB`, servers and tree are values
passed where they are needed, which is what makes every game testable
headless.

### ADR-016
**Server trait extensions** · accepted.
The first extension of `RenderingServer` and `AudioServer` beyond
rectangles: triangles, outlines, rotated rects, fonts, text metrics,
fallible texture and clip creation.

### ADR-021
**Nested folders for backend families** · accepted.
Backends live in `crates/<feature>/<backend>/` (`crates/ember-render/macroquad`),
with package names `<feature>-<backend>`.

### ADR-033
**macroquad only in the backend crates** · accepted.
No engine crate or game imports macroquad or miniquad, except the two
backend crates. `make macroquad` checks it; `xtask/macroquad-allowlist.txt`
lists temporary exceptions and only ever shrinks. It is empty today.

### ADR-062
**macroquad is the only backend** · accepted, amends ADR-003.
There is no second renderer or audio backend on the roadmap. The server
traits stay for another reason: they keep every game and the editor
testable on `MockRenderer` and `MockAudio`, and keep macroquad out of
everything above the backend layer.

### ADR-063
**The node tree is the only runtime model** · accepted, amends ADR-001.
No ECS and no event bus. Nodes own state and behaviour; a parent calls its
children, a child emits signals; groups and typed queries find nodes;
structural changes are deferred; many small things (bullets, tiles) are one
node owning a `Vec` of plain data.

### ADR-064
**Transform hierarchy** · accepted.
A node's `position`, `rotation` and `scale` are relative to its parent;
moving a parent moves its children. `Node2D` is the plain moved node, and
`#[transform]` on a `Transform2D` field gives any derived node one. The
renderer keeps a transform stack: a move plus a uniform scale folds into
the camera (pixel-identical to before), anything else uses a model
matrix. World positions are computed on demand
(`NodeTree::global_transform`). UI stays in screen space.

### ADR-065
**`ember-stdlib` removed** · accepted, supersedes ADR-046.
Its bricks moved to the layers that own them: `clock`, `grid`, `config` to
`ember-core`; `text` and `centered_rect` to `ember-ui`; `storage` and
`persistence` to `ember-assets`; `tween`, `fx` and `music` to
`ember-scene`; `collider` to `ember-servers`. There is no shim.

### ADR-066
**One collision path** · accepted, amends ADR-028.
`ember_servers::physics` has one local `Shape` (a box from its half size,
a circle from its radius, placed by a centre) and one narrow phase
(`contact`, `overlaps`). `LinearPhysics` answers its queries with the same
tests, so a query and a direct `collides` always agree. Boxes must
overlap strictly; a circle touching anything counts.

### ADR-067
**A game is a project folder, run by `ember-player`** · accepted.
`game.eproject` (RON) names the game, its window, its first scene, its
action map and its icon; paths are relative to the folder. `ember-player
<folder>` plays any project with the built-in node classes, so a game made
in the editor ships without a compiler. On the web the player fetches
`project.files`, the list of the project's files, and then the files
themselves. A Rust game can own a project too, through
`ember::run_project` or `ember::ProjectRun`, adding its own classes; a
binary it ships embeds the project's files, since it cannot read the
folder it was built from.

### ADR-068
**Luau scripts attached to nodes** · accepted.
Behaviour that is not built in becomes a Luau script on a node, with the
same lifecycle and the same "call down, signal up" rules as Rust nodes.
A spike measured the candidates natively and in the browser: C Lua
through `mlua` (Lua 5.4 and Luau), a pure-Rust Luau, Rune and Rhai. All
that ran on the web did 1,000 callbacks in under 1.5 ms of a frame. I
chose `mlua` with Luau for its optional types and built-in sandbox; on the
web it builds with the WASI SDK and a small JS shim. The VM lives in
`ember-script`, the only crate allowed to depend on `mlua`.

## Nodes, signals and the tree

### ADR-019
**`#[derive(Node)]` scope** · amended by ADR-030 and ADR-037.
The derive needs a `name: String` field and a `#[class_name = "…"]`
attribute. It writes the identity half of a node, never its behaviour or a
constructor.

### ADR-022
**Tree passes take the servers; a running node is checked out** · accepted.
`process`, `physics_process` and `flush` take the servers, and each
callback gets a `NodeContext`. A node is taken out of its slot while its
callback runs, so a node can never alias itself. A hidden node hides its
whole subtree.

### ADR-023
**One signal table per tree** · accepted.
Handlers are stored once on the `NodeTree`, as `Arc`s with their target
node. `emit` runs them at once, in connection order; `emit_deferred` queues
them for the end of the pass. Removing a node drops its handlers;
`connect_scoped` returns a handle that disconnects on drop.

### ADR-024
**`ClassDB` is generic; node construction is an extension** · accepted.
`ClassDB` (in `ember-core`) maps class names to constructors for any
`Object`. `ember-scene` adds `register_node` and `instantiate_node` on top.
There is no global registry: a game builds its `ClassDB` and passes it on.

### ADR-030
**The derive writes `NodeName`; you write `impl Node`** · accepted.
A node is two traits: `NodeName` (name, properties; generated) and `Node`
(lifecycle, drawing; written by hand, every method defaulted). A node with
no behaviour writes `impl Node for T {}`.

### ADR-037
**Exported properties; scenes written from live trees** · amended by ADR-092.
`#[export]` fields become properties the editor and `.escene` files can
read and write (`bool`, integers, floats, `String`, `Vec2`, `Color`,
`Option`, `Vec`). A `SceneWriter` writes a tree back to a scene file;
`ClassDB` maps Rust types back to class names.

### ADR-049
**Enum exports** · accepted.
`#[export(enum = "Easy,Normal,Hard")]` exports a field with a fixed list
of values. The value is stored as a string, and the editor shows a
dropdown.

### ADR-050
**A frame snapshot on `NodeContext`** · accepted.
The tree keeps a clock. A callback reads `time()`, `frame()`, `viewport()`,
`camera()`, `pointer()` and `pointer_world()` from its context, and draw
code reads `time()` from its `DrawContext`, so animation needs no fields of
its own.

### ADR-051
**Typed tree queries and groups** · accepted.
The class is the Rust type: `get_as::<T>`, `find_by_class::<T>`,
`find_all_by_class::<T>`, `children_of::<T>` return typed nodes with no
string to mistype. Groups tag nodes for "all of these" (`add_to_group`,
`nodes_in_group`), and `.escene` files can set them.

### ADR-054
**Runtime scene change** · accepted.
`ctx.change_scene(…)` swaps the scene at the end of the frame: from a
packed scene, a path, or a builder closure that can set the new scene up.
The last request in a frame wins. The loop owns the `ClassDB` and
`AssetServer` the new scene is built with.

### ADR-059
**Persistent nodes** · accepted.
`ctx.make_persistent(id)` keeps a node (and its children) alive across
scene changes, outside the scene's root: saved progress, music, settings.
Names are unique among persistent nodes; they are set from code, not from
`.escene` files.

## Scenes and assets

### ADR-012
**`Handle<T>` for assets** · accepted.
An asset is shared through a reference-counted `Handle<T>`; the server
drops it once no handle is left.

### ADR-015
**Hot reload for assets only** · accepted.
Textures, fonts, sounds and scenes can reload while the game runs. Code
cannot: a code change means a restart.

### ADR-025
**Loading a scene** · amended by ADR-037.
`PackedScene::instantiate` builds a scene into a tree through a `ClassDB`.
Every class is checked before anything is built, so a bad scene leaves the
tree untouched. Unknown properties warn and are kept, so a scene saves back
unchanged.

### ADR-026
**A type-driven, synchronous `AssetServer`** · amended by ADR-038.
An asset type implements `Asset` (its extensions, how to load it). The
server caches by path, gives each file a stable `uid://` in
`uid_registry.ron`, and needs a renderer only for GPU assets.

### ADR-027
**Nested scenes** · accepted.
A node entry can be `instance: "pieces/lantern.escene"` instead of a
class: the nested scene is built in its place, with the entry's name and
properties as overrides. Cycles are detected and refused.

### ADR-038
**Font and audio loaders; hot reload by polling** · accepted.
Fonts (`.ttf`, `.otf`) and clips (`.wav`, `.ogg`) load through the
`AssetServer`. `reload_changed` reloads every live asset whose file
changed; a failed reload keeps the old value.

### ADR-053
**`TileSet` and the `TileMap` node** · accepted.
A tile is one character. A `TileMap` stores its board as rows of
characters (`"#..L.#"`), so a level reads like ASCII art in the scene file
and diffs line by line. A `.etileset` file names each symbol and gives it a
colour or an atlas cell.

### ADR-057
**`AnimatedSprite`, `SpriteFrames` and `Tween`** · accepted.
A `.esprites` file describes a sprite sheet and its named clips;
`AnimatedSprite` plays them. `Tween<T>` (in `ember-scene`) animates any
interpolable value with easing curves and repeat modes.

### ADR-060
**Scene picker and instances in the editor** · accepted.
The editor remembers which nodes came from a nested scene, so saving
writes them back as `instance:` entries plus only the properties that
differ. The Scenes tab lists a game's scenes; Place drops an instance on
the board.

## Servers, rendering and input

### ADR-010
**`primary_action()`** · accepted.
One call for "the player confirmed": Space, Enter, a left click, a touch or
the gamepad's south button. `secondary_action()` covers Escape, Backspace,
a right click and the east button.

### ADR-011
**`Cooldown::running` and `Cooldown::ready`** · accepted.
The two constructors say whether a cooldown starts running or ready.

### ADR-017
**`PhysicsServer` uses opaque handles** · accepted.
Physics shapes are registered for a `u64` handle, not a `NodeId`, so the
physics server knows nothing about the tree.

### ADR-018
**`Input` is not `#[non_exhaustive]`** · accepted.
`Input` is a plain struct that tests build directly. Its enums (`Key`,
`MouseButton`, …) are non-exhaustive.

### ADR-020
**Fonts and audio on the web** · amended.
The web backend loads fonts and sounds from bytes like native does; a
sound decodes in the background (see ADR-043).

### ADR-028
**`LinearPhysics`** · accepted, amended by ADR-066.
A simple physics server (rectangles and circles, overlap queries,
raycasts, collision masks) lives in `ember-servers` and is part of every
`SceneLoop`.

### ADR-031
**A clip-rect stack** · accepted.
`push_clip_rect` and `pop_clip_rect` on `RenderingServer`, in screen
pixels, nested by intersection. Scroll areas and the editor's panels use
it.

### ADR-032
**Typed text, mouse wheel and editing keys** · accepted.
`Input` carries the characters typed this frame, the wheel movement and
the keys a text field needs.

### ADR-040
**A camera with offset and zoom** · accepted.
`Camera2d { offset, zoom }`. The backend maps every draw call through it;
clip rects stay in screen pixels.

### ADR-041
**Virtual resolution with letterbox** · accepted.
`SceneLoop::with_virtual_resolution(w, h)` lets a game draw on a fixed
canvas that scales to any window, with bars on the sides. Mouse and touch
positions are mapped back to canvas coordinates. A second mode makes the
canvas follow the window instead.

### ADR-042
**Polygons, arcs and ellipses** · accepted.
Regular polygons, arcs and ellipses, filled or outlined, angles in
radians.

### ADR-043
**Looped clips, clip readiness and MP3** · accepted.
`play_looped` for music; `is_clip_ready` because the web decodes sounds in
the background; native MP3 decoding with symphonia.

### ADR-047
**Window options** · accepted.
`run_window_with(WindowConfig, game)`: title, size, resizable, high DPI,
window icon.

### ADR-048
**Texture filtering** · accepted.
`set_texture_filter(id, Nearest)` for crisp pixel art; `Linear` stays the
default.

### ADR-052
**Input action map** · amended by ADR-095.
An `actions.ron` file binds names to keys, gamepad buttons, mouse buttons
and swipes. Nodes ask `input.action_pressed("left")`, never for a key, so
keyboard, touch and gamepad share one code path.

## UI

### ADR-034
**UI controls are nodes** · accepted.
Every control embeds a `ControlBase` (rect, anchors, theme, focus). A
`UiRoot` node lays out and themes its subtree each frame.

### ADR-035
**Draw after children, clip children** · accepted.
`Node::draw_after_children` draws on top of a node's subtree; a control
can clip its children (scroll containers).

### ADR-036
**`UiRoot` routes input and emits control signals** · accepted.
Hover, clicks, the wheel, focus and keys are routed by `UiRoot`. Controls
emit signals such as `ButtonClicked { button }`, which name the sender.

### ADR-061
**Editor chrome and editor-grade widgets** · accepted.
The editor's layout (menu bar, toolbar, docks, inspector, status bar) and
the widgets it needed, built in `ember-ui` so games can use them too.

## The editor

### ADR-039
**How a game plugs into the editor** · accepted.
The editor is a library. A game adds `ember-editor` as a dev-dependency and
an `examples/edit.rs` of a few lines that passes its `ClassDB`; the game's
own binary never links the editor. Scenes are edited in place: they are
source files.

### ADR-045
**Editor commands and undo** · accepted.
Every edit is a `Command` that holds both states (set a property, add,
remove, rename, reparent), so undo and redo are the same operation run
either way. Nodes keep their id for the whole session.

### ADR-055
**Tile brush** · accepted.
Paint, erase and pick tiles on a `TileMap`; a whole stroke is one undo
step.

### ADR-056
**Play and Stop** · accepted.
F5 runs the open scene in the editor's preview, on a tree of its own built
from the file, with the game's actions. Stop drops it; the document is
untouched.

## Standard library and the web

### ADR-014
**Explicit plugin registration** · not built.
Agreed: plugins register their classes explicitly, never through a global
registry. There is no `Plugin` trait yet.

### ADR-029
**Shared game effects** · superseded by ADR-046.
The first shared effects module (particles, floating text, flashes).

### ADR-046
**`ember-stdlib` may use the servers; `fx`** · superseded by ADR-065.
`ember-stdlib` may depend on `ember-servers`, so its effects (`fx`:
particles, floating text, shockwaves, flashes, screen shake) draw through
the `RenderingServer`.

### ADR-058
**Cross-platform storage and a shared web build** · accepted.
`ember_assets::storage::Storage` saves small RON values: a file per key
natively, `localStorage` on the web, through a small miniquad plugin
(`ember_storage.js`). `scripts/build-web.sh` builds any game for the
browser. See [web-build.md](web-build.md).

## 0.3: making a whole game in the editor

### ADR-069
**A built-in 2D node library** · accepted.
Sprites, shapes, labels, cameras, timers, audio players, tweens, paths and
particles as ready-made nodes, usable from the editor, Rust and Luau.

### ADR-070
**Physics nodes** · accepted.
`Area2D`, `StaticBody2D` and `KinematicBody2D` with `CollisionShape2D`
children. The tree registers their shapes with the `PhysicsServer`;
`move_and_slide` moves a body in small steps so it does not tunnel.

### ADR-071
**The editor opens games, not scenes** · accepted.
With no argument it shows a start screen; with a folder, that game.

### ADR-072
**The Project tab edits files by path** · accepted.
A rename updates every path that names the file; a delete goes to the
trash.

### ADR-073
**Gizmos and selection edits are gestures** · accepted.
A drag changes properties live and becomes one undo step when it ends.

### ADR-074
**The inspector edits scripts, groups and signals** · accepted.
A script's exports are read without running the game.

### ADR-075
**Scripts are edited in a Script tab** · accepted.
Built on a `TextEdit` widget that games can use too.

### ADR-076
**Project Settings keeps your comments** · accepted.
`game.eproject` and `actions.ron` are edited in place, field by field.

### ADR-077
**Play runs scripts; export copies prebuilt players** · accepted.
Exporting a game needs no compiler.

### ADR-078
**The sprite sheet editor writes `.esprites` in place** · accepted.

### ADR-079
**Autotile is a rule on the tile set** · accepted.
One tile for each case of the four neighbours; the terrain brush applies
it.

### ADR-080
**Scripts save through `storage`** · accepted.
Values are kept as RON: files natively, `localStorage` on the web.

### ADR-081
**Particles draw as one batch of circles** · accepted.

### ADR-082
**The tree draws by `z`; pause and time scale** · accepted.
A child's `z` counts from its parent's, so a background layer's pictures
stay in the background.

### ADR-083
**Hot reload while playing** · accepted.
A changed script is swapped into the running game, which keeps its state.
The Luau reference is generated, and a test fails when it is stale.

### ADR-084
**UI in scenes, and `CanvasLayer`** · accepted.
Controls load from scene files. A canvas layer draws in screen space.

### ADR-085
**Import settings live in `import.ron`** · accepted.
Only what differs from the default is written.

### ADR-086
**An instance sets its nested script's exports** · accepted.

### ADR-087
**Image regions; a saved `z` is relative to the class** · accepted.

## 0.4: looks, devices, and an editor you can drive

### ADR-088
**A fixed step reads the input collected since the last one** · accepted, amends ADR-008.
`StepInput` collects presses and releases frame by frame and hands them
to the next physics step only. A press shorter than a frame is no longer
lost, and a frame with two steps no longer sees it twice. `process` still
reads the frame.

### ADR-089
**Script methods added in 0.4 are looked up last** · accepted.
New node methods such as `timer:start()` or `sprite:play()` come after a
property, a 0.3 method and the script's own fields and functions, so no
0.3 script changes meaning. A method exists only on the class that has it.

### ADR-090
**Looks are optional renderer features with a plain fallback** · accepted.
Blend modes, flash, outline, off-screen pictures and lights are
`RenderingServer` methods whose default draws the plain thing;
`RenderFeature` says what a renderer can do. `Darkness2D` multiplies what
is under its `z` by a map of the `Light2D`s. Sharp pixels, canvas fit and
the backdrop are project settings, so a scene does not know the window's
shape.

### ADR-091
**The editor has a Luau API, and commands that run with no window** · accepted.
An `editor` table (`open`, `add`, `set`, `connect`, `save`…) edits the
open scene; each call is one undoable command, checked as an inspector
edit is. `ember-editor run`, `check`, `classes` and `export` work on a
project folder with no window, in the same sandbox as a game's scripts,
and nothing is saved unless the script calls `editor.save()`. `check`
reports `path:line: message` for everything loading only warns about.

### ADR-092
**A node added in the editor saves only what differs from its class** · accepted, amends ADR-037.
Such a node used to write every property, defaults included. It is now
written like a node opened from the file, so scenes stay small and follow
a default that changes later. `from_tree`, which has no file to keep,
still writes everything.

### ADR-093
**Window mode, the clipboard and files are requests the runner carries out** · accepted.
A node or script asks the tree for fullscreen, a copy or a file export;
the runner does it after the frame, and the answers (the window's mode,
pasted text, dropped or picked files) come back in `Input`. Fullscreen is
borderless on every desktop OS, so there is no third mode. On the web a
small plugin, `ember_platform.js`, keeps a request the browser refuses for
the player's next click or key. There is no native file dialog: files
come in by drag and drop.

### ADR-094
**The save kit seals every save and keeps the ones before it** · accepted.
`SaveKit` (in Luau, `saves`) writes each save with the game's name, a
data version and a checksum, keeps rolling backups and reads the newest
whole one. Migrations are one step per version. A save code is the sealed
save, compressed, on one line after `EMBER1.`, so a save can move to
another copy of the game. It sits on `Storage`, which does not change.

### ADR-095
**Gamepads: gilrs natively, the browser's Gamepad API on the web** · accepted, amends ADR-052.
Every pad drives the same player. Sticks and triggers bind to actions as
half axes (`LeftStickLeft`, `RightTrigger`…) past a dead zone, and give
an action a strength from 0 to 1, so `action_axis` and `action_vector`
are analog. A key or button is strength 1.

### ADR-096
**The editor's shell is the user's own, in a PTY** · accepted.
A Shell tab runs the user's shell in the game's folder, on
`alacritty_terminal`. Only the user types there: no project file, script
or bridge can start a command, and the editor never reads what is typed.
No player, export or web build contains it.

### ADR-097
**Shaders: a material on any drawable, and on the screen** · accepted.
A drawable's `material` is one of five built-ins (`outline`, `flash`,
`dissolve`, `water`, `crt`) or a `.eshader` file: a GLSL ES 1.00 fragment
whose `uniform`s, with their defaults, become the parameters in
`material_params`. `ScreenEffect` shades everything drawn before it. A
shader that does not compile is reported once as `file:line: message` and
the node draws plainly. Shaders are fragment-only, with at most 16
pipelines and 4 nested layers, so they also run on WebGL 1.

### ADR-098
**The console runs a line of Luau in the game, or on the scene** · amended by ADR-106.
While playing, a line runs in the game's sealed VM between frames, with
its variables kept from line to line; while editing, it runs on the open
scene through the `editor` table. The player has the same console in a
dev run; an exported game has it only if `game.eproject` sets
`dev_console: true`. The sandbox gains nothing that reaches files, the
network or a shell.

### ADR-099
**The tree times each frame, by part and by script, when asked** · amended by ADR-106.
A profiler in `NodeTree`, off by default, times scripts, physics,
process, UI and drawing, and each script file on its own. The editor's
Profiler tab and Luau's `perf` read it. On the web its clock is the
page's, so nothing calls `Instant` there.

### ADR-100
**Pictures are drawn off-screen in a window nobody sees** · accepted.
`ember-editor render` and `play` build a scene as the player does and save
PNG frames from an off-screen target. A run is the same every time: one
fixed step a frame, a seeded `math.random`, the player's hands read from
an input file. On macOS no window shows and the focus stays where it was;
elsewhere a small window shows for the run.

### ADR-101
**Shadows are cut out of the light map's alpha** · amended by ADR-105.
A `Light2D` with `shadows` on is stopped by colliding tiles and by shapes
with `casts_shadow`. The CPU turns each face that looks away from the
light into a shadow piece, and the GPU cuts those out of the light map's
alpha before adding that light: no stencil, so it works on WebGL 1.
`tree.set_shadows(false)` turns them all off.

### ADR-102
**While playing, the editor shows the running game, and Keep writes a change into the scene** · amended by ADR-106.
The Scene tab can list the running tree, and a live inspector shows a
running node's values as they change and changes them at once. Keep and
Keep all write those changes into the open scene, one undo step each, for
nodes that came from that scene. What is not kept is gone on Stop.

### ADR-103
**An MCP client reaches the open editor through a bridge the user turns on** · accepted.
`ember-editor mcp` is an MCP server on stdio that forwards each tool call
to the open editor over loopback TCP. The bridge is off by default and on
for one window, with a new token each session, shown on screen and read
from a file only the user can read. It knows a fixed list of operations:
no shell, no file outside the game, no script a file names, and each Luau
call is one undo step.

### ADR-104
**What a running game says goes through one log sink** · accepted.
`ember_core::log` writes to stdout and stderr natively and to the
browser's console on the web, where `println!` writes nowhere. Prints,
warnings, shader errors and missing files all use it.

### ADR-105
**Tiles that let light through, polygons that cast, soft shadow edges** · accepted, amends ADR-101.
A tile's `casts_shadow` can let light through a tile that collides.
`Occluder2D` is a polygon that casts a shadow and is not drawn.
`shadow_blur` on a light softens each shadow's edge in the same alpha
pass, with no extra render target.

### ADR-106
**Pick a running node in the game view; a console that completes** · accepted, amends ADR-098, ADR-099 and ADR-102.
While playing, Pick mode or Cmd/Ctrl+click picks the node under the
pointer, and the game view outlines it. Tab completes a name in the
console without running any code, and a chunk left open waits for more
lines. The Profiler tab graphs the last 300 frames.

### ADR-107
**A root wires its children with `ctx.wire` and `ctx.relay`** · accepted.
`ctx.wire(Hud::point_scored)` connects a signal to a method of the root's
first child of that type; `ctx.relay` also emits what the method returns.
The signal and node types are inferred from the method. Two games had
each written these helpers by hand.

### ADR-108
**One description per property** · accepted.
A Rust field's `///` comment, a shader uniform's comment and a script
export's `--` comment are written once and read everywhere: the
inspector's tooltip, `classes`, `classes --json` and the Luau reference.
A shader comment that starts with `[min, max]` gives a range the
inspector shows but never enforces.

### ADR-109
**One node can be paused with a `Disabled` process mode** · accepted.
A node set to `disabled` does not process, nor does anything under it,
whatever the tree's pause; `ready` and drawing go on. Scenes save it only
when it is not `inherit`. I turned down a `paused` export on `Tween`,
`Timer` and the players: it would miss scripted nodes and whole branches.
