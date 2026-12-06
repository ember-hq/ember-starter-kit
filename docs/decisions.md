# Design decisions

Every change to the engine's design gets an ADR (architecture decision
record): the context, the decision, the alternatives I turned down, and the
consequences. Comments in the code cite them by number ("ADR-052"). This
page is the digest: one paragraph per decision, as built in Ember 0.2.

Status words: **accepted** (built as described), **amended** (built, then
changed by a later ADR), **superseded** (replaced), **not built** (agreed,
not implemented yet), **proposed** (planned for v0.3, not settled).
Numbers 044 and 064–066 are not listed: one was never needed, the others
belong to v0.3 work that has not started.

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
**Rust only, no scripting language** · accepted for 0.2; ADR-068 proposes Lua.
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
**Fixed-step physics, variable-step process** · accepted.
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
**Exported properties; scenes written from live trees** · accepted.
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
`AnimatedSprite` plays them. `Tween<T>` (in `ember-stdlib`) animates any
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
**`LinearPhysics`** · accepted.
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
**Input action map** · accepted.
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
**`ember-stdlib` may use the servers; `fx`** · accepted.
`ember-stdlib` may depend on `ember-servers`, so its effects (`fx`:
particles, floating text, shockwaves, flashes, screen shake) draw through
the `RenderingServer`.

### ADR-058
**Cross-platform storage and a shared web build** · accepted.
`ember_stdlib::storage::Storage` saves small RON values: a file per key
natively, `localStorage` on the web, through a small miniquad plugin
(`ember_storage.js`). `scripts/build-web.sh` builds any game for the
browser. See [web-build.md](web-build.md).

## Proposed for v0.3

### ADR-067
**A game is a project folder, run by `ember-player`** · proposed.
A game becomes a folder (`game.eproject`, scenes, scripts, assets) that one
prebuilt player runs, natively and on the web, with no compiler needed to
ship it.

### ADR-068
**Lua scripts attached to nodes** · proposed.
Behaviour that is not built in becomes a Lua script on a node, with the
same lifecycle and the same "call down, signal up" rules as Rust nodes.

### ADR-069
**A built-in 2D node library** · proposed.
Sprites, shapes, labels, cameras, timers, audio players, physics bodies
and areas as ready-made nodes, usable from the editor, Rust and Lua.
