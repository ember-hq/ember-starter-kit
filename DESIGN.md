# Ember's design

How the engine is built, as of 0.2, and why. The short version: a game is a
tree of nodes; nodes talk through typed signals; everything the outside
world provides (drawing, sound, physics, input) goes through a small set of
server traits, so every game also runs headless in tests; scenes are RON
files the editor reads and writes without losing a byte.

Code comments cite design decisions by number ("ADR-052"); the
[decision digest](docs/decisions.md) has one paragraph for each.

## 1. Goals and non-goals

**Goals**

- **One clear model.** A game is a tree of nodes. There is no ECS next to
  it and no global event bus (ADR-063). Where logic goes should never be
  a question.
- **Typed all the way.** Signals, tree queries, exported properties and
  scene loading are checked by the compiler where they can be: a signal is
  a type, a query names a type, a property has a Rust type.
- **Testable headless.** Every game runs on mock servers with no window.
  Moon Gate's test suite plays every level to a win, in the game and in
  the editor.
- **Data you can read.** Scenes, tile sets, sprite sheets and input maps
  are RON files that diff well and save back exactly as they were opened.
- **Native and web from one codebase**, with no `wasm-bindgen` and no
  JavaScript to write.
- **Small and explicit.** No global state, no hidden registration, no
  reflection beyond what the derive writes.

**Non-goals (for now)**

- 3D, or a second rendering backend (ADR-062).
- Large-scale simulation of thousands of independent entities with an ECS.
  Many small things are one node that owns a `Vec` (section 2.5).
- A scripting language. Games are Rust in 0.2; Lua is proposed for 0.3
  (ADR-068).
- Publishing on crates.io before the API settles.

## 2. The node tree

### 2.1 Nodes

A node is a Rust struct that implements two traits:

- **`NodeName`**: its name and its exported properties. `#[derive(Node)]`
  writes it from a `name: String` field, a `#[class_name = "…"]`
  attribute and the fields marked `#[export]` (ADR-030, ADR-037).
- **`Node`**: its behaviour. You write it, and every method has a default,
  so a node with no behaviour is `impl Node for T {}`.

```rust
#[derive(Node)]
#[class_name = "Lantern"]
pub struct Lantern {
    pub name: String,
    #[export]
    pub position: Vec2,
    #[export]
    pub lit: bool,
}

impl Node for Lantern {
    fn draw(&self, ctx: &mut DrawContext) {
        let color = if self.lit { Color::rgb(1.0, 0.8, 0.4) } else { Color::rgb(0.3, 0.3, 0.35) };
        ctx.render().draw_circle(self.position, 12.0, color);
    }
}
```

`Node` has `ready`, `process(dt)`, `physics_process(fixed_dt)`, `draw`,
`draw_after_children` and `finalize`, plus `z()` (draw layer) and
`visible()`. Exported fields can be `bool`, integers, floats, `String`,
`Vec2`, `Color`, `Option<T>` and `Vec<T>` of those, or an enum given as a
list of names (`#[export(enum = "Easy,Normal,Hard")]`, ADR-049).

### 2.2 The tree and its passes

`NodeTree` owns every node in a slotmap; a `NodeId` is a generational key,
so the id of a removed node never points at a new one (ADR-007). Each
frame, the loop drives the tree through these passes:

```mermaid
flowchart LR
    A[physics_process<br/>0..N times at 1/60 s] --> B[process<br/>once, real dt]
    B --> C[scene change<br/>if one was asked]
    C --> D[draw<br/>top-down]
    A -. flush .-> A
    B -. flush .-> B
```

- **`physics_process`** runs at a fixed 1/60 s, as many times as the
  frame's time allows (a frame counts as at most 0.25 s). Movement and
  collisions go here (ADR-008).
- **`process`** runs once with the frame's real `dt`. Input, UI and
  animation go here.
- Both visit the tree **top-down, in child order**. After each pass,
  **`flush`** applies what callbacks asked for (spawns, despawns, groups,
  persistent nodes) and calls **`ready` bottom-up** on each new node, so a
  parent's `ready` sees its children ready (ADR-009).
- **`draw`** is also top-down: each node draws, then its children, then
  its `draw_after_children` (to close a clip or draw on top, ADR-035). A
  hidden node hides its subtree. Lower `z` draws first; within one `z`,
  draws keep their order.
- Removing a node calls `finalize` on its subtree, bottom-up.

A node is taken out of its slot while its own callback runs ("checked
out", ADR-022), so it can never alias itself through the tree; it reaches
itself through `&mut self` and everything else through its context.

### 2.3 The context

Each callback gets a `NodeContext`: the node's id and parent, the frame
(`time()`, `frame()`, `viewport()`, `camera()`, `pointer()`), the servers
(`render()`, `audio()`, `physics()`, `input()`), the tree, and the
structural requests: `spawn`, `spawn_child`, `despawn`, `change_scene`,
`make_persistent`, `quit` (ADR-050). `draw` gets a smaller `DrawContext`:
the renderer, the time, the camera.

### 2.4 Finding nodes

- **Typed queries**: the class is the Rust type. `tree.get_as::<Lantern>(id)`,
  `ctx.find_by_class::<Spirit>()`, `ctx.find_all_by_class::<Lantern>()`,
  `ctx.children_of::<Lantern>()` return typed nodes, with no string to
  mistype (ADR-051).
- **Groups** tag nodes for "all of these": `ctx.add_to_group("enemies")`,
  `ctx.nodes_in_group("enemies")`. Scene files can set them.
- **Paths**: `ctx.find("Board")` by name, for the few cases a name is the
  right key.

### 2.5 The rules of the tree

These are the rules the engine is built to make easy (ADR-063):

1. **Nodes own their state and behaviour.** Structure lives in the tree
   and in `.escene` files.
2. **Call down, signal up.** A parent calls its children directly, typed.
   A child never reaches up: it emits a signal, and whoever cares
   connects.
3. **Groups for "all of these", typed queries for lookup.** No global
   registries (ADR-013).
4. **Structural changes are deferred** to the end of the pass.
5. **Many small things are one node.** Bullets, particles, tiles: a node
   owns a `Vec` of plain data and updates and draws it in one pass, the way
   `TileMap` holds a whole board.

## 3. Signals

A signal is any `Send + Sync + 'static` type. Its type is its identity
(ADR-004):

```rust
struct LanternLit { pub index: usize }

ctx.emit(LanternLit { index: 2 });                 // runs handlers now
ctx.emit_deferred(LanternLit { index: 2 });        // at the end of the pass
tree.connect(hud, |ctx: &mut NodeContext, ev: &LanternLit| { /* … */ });
```

- The tree holds one signal table (ADR-023). A handler is connected **on
  behalf of a target node**: while it runs, `ctx.current_id()` is the
  target, so it can reach its own node with `get_as_mut`.
- `emit` runs every handler of that type at once, in connection order.
  `emit_deferred` queues the signal for the end of the pass.
- Removing a node drops the handlers it was the target of.
  `connect_scoped` returns a handle that disconnects when dropped.
- Scene files can declare connections by name
  (`(signal: "Ping", from: ".", to: "Counter", method: "on_ping")`); the
  game registers which methods may receive which signal with
  `register_receiver`.

UI controls use the same mechanism: a button emits
`ButtonClicked { button }`, naming the sender (ADR-036).

## 4. Servers and the backend

Everything the outside world provides goes through a trait in
`ember-servers` (ADR-006):

| Server | Does | Mock for tests |
|---|---|---|
| `RenderingServer` | shapes, textures, text, fonts, z, camera, clip rects, texture filtering | `MockRenderer` records every call |
| `AudioServer` | clips, play, loops, volume, stop | `MockAudio` |
| `PhysicsServer` | shapes with collision masks, overlap queries, raycasts | `LinearPhysics`, the real one, needs no window |

Input is not a server: the backend fills an `Input` snapshot each frame
(section 5).

```mermaid
flowchart TB
    G[your game] --> E[ember facade]
    E --> S[ember-scene · ember-ui · ember-assets]
    S --> V[ember-servers · ember-input]
    V --> C[ember-core]
    E --> B[ember-render-macroquad · ember-audio-macroquad]
    B --> V
    B --> M[(macroquad)]
```

There is exactly **one backend**, macroquad (ADR-062). The traits are not
there to swap renderers; they are there so that:

- every game and the editor run headless on the mocks, in plain
  `cargo test`;
- nothing above the backend layer depends on macroquad. `make macroquad`
  fails if any other crate imports it (ADR-033).

The camera is a value, `Camera2d { offset, zoom }`, and the backend maps
every draw call through it (ADR-040). A game can draw on a fixed virtual
canvas, scaled to the window with bars on the sides
(`SceneLoop::with_virtual_resolution`, ADR-041); pointer positions are
mapped back to canvas coordinates for it.

## 5. Input and action maps

`Input` is a plain struct, rebuilt each frame: keys down and pressed,
typed characters, mouse position, buttons and wheel, gamepad, touches,
window events (ADR-018, ADR-032). Tests set its fields directly.

Games should not read keys, though. An **action map** binds names to keys,
gamepad buttons, mouse buttons and swipes, in a RON file (ADR-052):

```ron
(
    actions: [
        (name: "left", keys: [Left, A], swipe: [Left]),
        (name: "undo", keys: [Z, U, Backspace]),
    ],
)
```

`SceneLoop::with_action_map(map)` resolves it each frame, and nodes ask
`ctx.input().action_pressed("left")`. One code path serves the keyboard,
a gamepad and a touch screen; Moon Gate's swipes are just another binding.

## 6. Scenes

A scene is a tree saved as an **`.escene`** file: RON, shaped like Godot's
TSCN (ADR-002). The full format is in
[docs/scene-format.md](docs/scene-format.md).

```ron
(
    format: 1,
    uid: "uid://moon_gate_level_1_03",
    nodes: [
        (name: "Courtyard", class: "Courtyard", properties: { "par": Int(6) }),
        (name: "Board", class: "TileMap", parent: ".", properties: { … }),
        (name: "Lantern1", parent: ".", instance: "pieces/lantern.escene",
         properties: { "position": Vec2(144.0, 256.0) }),
    ],
)
```

- **Loading** goes through a `ClassDB`, which the game fills with its node
  classes (`db.register_node::<Lantern>()`). There is no global registry
  (ADR-024). Every class is checked before anything is built, so a bad
  scene leaves the tree untouched (ADR-025).
- **Instances**: an entry can be another scene (`instance:`), built in
  place with the entry's properties as overrides (ADR-027). Moon Gate's
  levels place their lanterns and stones this way.
- **Lossless**: unknown properties are kept, defaults the file left out
  stay out, and the editor saves a scene it did not change byte for byte.
  Each game's tests check this for every scene it ships.
- **Scene changes**: `ctx.change_scene("levels/1-02.escene")`, or a
  builder closure that sets the new scene up, swaps the scene at the end
  of the frame (ADR-054). **Persistent nodes** (saved progress, music)
  survive the swap (ADR-059).
- **Tile maps** store a board as rows of characters, one per tile, so a
  level reads like ASCII art and diffs line by line; a **`.etileset`**
  names each character (ADR-053). **`.esprites`** files describe sprite
  sheets and their clips for `AnimatedSprite` (ADR-057).

## 7. Assets

The `AssetServer` loads by path from an asset folder (ADR-026, ADR-038):

- an asset type implements `Asset` (its file extensions, how to load it):
  textures (PNG), fonts (TTF, OTF), sounds (WAV, OGG; MP3 natively), scenes,
  tile sets, sprite sheets, and any RON type you define;
- each file gets a stable `uid://…` in `uid_registry.ron`;
- a loaded asset is a shared `Handle<T>`, cached by path, dropped when no
  handle is left (ADR-012);
- `reload_changed` reloads every live asset whose file changed on disk, so
  textures and scenes hot reload. Code does not (ADR-015).

Moon Gate loads no asset files at all: its art and sounds are made in code
at start-up, and its scenes are embedded with `include_str!`.

## 8. UI

`ember-ui` controls are nodes (ADR-034): `Button`, `Label`, `TextInput`,
`HBox`, `VBox`, `ScrollContainer` and more, each embedding a
`ControlBase` (rect, anchors, theme, focus). A `UiRoot` node lays out and
themes its subtree, routes the pointer, the wheel, focus and keys, and
lets controls emit signals (ADR-036). The editor is built from the same
widgets (ADR-061).

## 9. The editor

`ember-editor` is a library a game plugs into (ADR-039). The game adds it
as a dev-dependency and a few lines in `examples/edit.rs` that pass its
own `ClassDB`; the game's binary never links the editor:

```rust
fn main() {
    let config = ember_editor::EditorConfig::from_args(moon_gate::scene::classes());
    ember_editor::run(config.with_action_map(moon_gate::scene::action_map()));
}
```

- The **inspector** reads exported properties, so a new `#[export]` field
  appears with no editor code.
- Every edit is a **command** that holds both states, so undo and redo are
  the same operation run either way (ADR-045).
- The **tile brush** paints a `TileMap` with its tile set (ADR-055).
- **Instances**: the Scenes tab lists the game's scenes, and Place drops
  one on the board; saving writes it back as an `instance:` entry
  (ADR-060).
- **Play / Stop** (F5) runs the open scene in the preview, on a tree of its
  own with the game's input actions; Stop leaves the document exactly as
  it was (ADR-056).
- The scene is edited **in place**: it is a source file, and `git diff`
  shows what changed.

More in [docs/editor.md](docs/editor.md).

## 10. The web

The same game builds for `wasm32-unknown-unknown` with no `wasm-bindgen`:
macroquad's own JavaScript glue loads the `.wasm` file.
`scripts/build-web.sh <crate>` builds it, copies the glue for the exact
macroquad version in `Cargo.lock`, and adds `ember_storage.js`, a small
plugin that lets `ember_stdlib::storage` save to `localStorage` (ADR-058).
Saves are the only platform difference a game sees: `Storage` writes files
natively and `localStorage` on the web. See
[docs/web-build.md](docs/web-build.md).

## 11. Testing

Every game is tested headless. A `SceneLoop` runs on `MockRenderer` and
`MockAudio`; a test sets `Input`, steps frames, and checks the tree or the
recorded draw calls:

```rust
let mut game = SceneLoop::new(tree, MockRenderer::new(), MockAudio::new(), viewport)
    .with_action_map(action_map());
game.init();
game.input_mut().keys_pressed = vec![Key::Right];
game.process(1.0 / 60.0);
game.draw();
assert!(game.rendering().calls().iter().any(|c| matches!(c, RecordedCall::DrawCircle { .. })));
```

The editor is tested the same way: Moon Gate's tests open every level in
the editor, check it saves unchanged, and play it to a win with F5, all
without a window.

## 12. The architecture gates

Two checks keep the design from eroding (`make gates`, part of `make ci`):

- **Layers** (`make layers`): each engine crate may depend only on the
  crates below it in the layer table (`xtask/src/check_layers.rs`).

  | Layer | Crates |
  |---|---|
  | 1 Core | `ember-core`, `ember-macros`, `ember-stdlib` |
  | 2 Servers | `ember-servers`, `ember-input`, the two macroquad backends |
  | 3 Scene | `ember-scene`, `ember-ui`, `ember-assets` |
  | 4 Main | `ember`, `ember-editor` |

- **Backend isolation** (`make macroquad`): only the two backend crates
  import macroquad or miniquad.

Clippy runs with warnings as errors, and engine code does not panic on bad
input: errors are values.

## 13. What 0.3 changes

0.3 is about making a whole game without leaving the editor. Proposed,
not settled:

- **A transform hierarchy**: positions become local to the parent.
- **A built-in node library**: sprites, shapes, labels, cameras, timers,
  audio players, physics bodies and areas, usable from the editor
  (ADR-069). `ember-stdlib` folds into it.
- **Projects**: a game becomes a folder with a project file, run by one
  prebuilt `ember-player`, natively and on the web, with no compiler
  needed to ship (ADR-067).
- **Lua scripts on nodes**, following the same tree rules as Rust nodes
  (ADR-068).
- **An editor that makes a whole game**: new projects, scripts, and
  everything above.
