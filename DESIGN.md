# Ember's design

How the engine is built, as of 0.4, and why. The short version: a game is a
tree of nodes; nodes talk through typed signals; everything the outside
world provides (drawing, sound, physics, input) goes through a small set of
server traits, so every game also runs headless in tests; scenes are RON
files the editor reads and writes without losing a byte.

Code comments cite design decisions by number ("ADR-052"); the
[decision digest](docs/decisions.md) has one paragraph for each. A map
of the crates and the editor's parts as built in 0.4 is in
[docs/architecture-v0.4.md](docs/architecture-v0.4.md).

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
- **An editor you can drive without a mouse.** What the editor does to a
  scene, a Luau script can do too, with no window or in the open one,
  and so can an MCP client the user lets in (ADR-091, ADR-103).
- **Optional looks.** Shaders, lights and shadows are extras a renderer
  may lack; without them a game draws plainly (ADR-090).

**Non-goals (for now)**

- 3D, or a second rendering backend (ADR-062).
- Large-scale simulation of thousands of independent entities with an ECS.
  Many small things are one node that owns a `Vec` (section 2.5).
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

The first paragraph of an exported field's `///` comment is the
property's description. It is written once and read by the inspector's
tooltip, `ember-editor classes` and the Luau reference (ADR-108), so
those comments are written for the person editing the scene.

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
  collisions go here (ADR-008). Each step reads the input collected since
  the step before (`StepInput`), so a short press is never lost and never
  seen twice (ADR-088).
- **`process`** runs once with the frame's real `dt`. Input, UI and
  animation go here.
- Both visit the tree **top-down, in child order**. After each pass,
  **`flush`** applies what callbacks asked for (spawns, despawns, groups,
  persistent nodes) and calls **`ready` bottom-up** on each new node, so a
  parent's `ready` sees its children ready (ADR-009).
- **`draw`** visits every visible node by `z`, lowest first, wherever it is
  in the tree; nodes of one `z` keep tree order (ADR-082). A child's `z`
  counts from its parent's. A hidden node hides its subtree. A node that
  opens a clip for its children and closes it in `draw_after_children`
  (ADR-035) says so with `draws_with_children`, and its subtree stays
  together.
- **Places are local** (ADR-064): a node's position, rotation and scale are
  relative to its parent, and the tree applies them before `draw`.
- A paused tree runs only the nodes set to run `Always`. A node set to
  `Disabled` does not process, nor does anything under it, paused or
  not; it is still ready and still draws (ADR-109).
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

Requests to the window go out the same way as `quit`: a node asks for
fullscreen, a copy to the clipboard or a file saved, and the runner
carries it out after the frame (section 5.1).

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

A root that only joins its children does it in one line each:
`ctx.wire(Hud::point_scored)` connects a signal to a method of the root's
first child of that type, and `ctx.relay(…)` also emits what the method
returns. The types are inferred from the method (ADR-107).

## 4. Servers and the backend

Everything the outside world provides goes through a trait in
`ember-servers` (ADR-006):

| Server | Does | Mock for tests |
|---|---|---|
| `RenderingServer` | shapes, textures, text, fonts, z, camera, clip rects, texture filtering; blend modes, pictures, materials, lights and shadows, each with a plain default (ADR-090) | `MockRenderer` records every call |
| `AudioServer` | clips, play, loops, volume, stop | `MockAudio` |
| `PhysicsServer` | local shapes placed at a centre, collision masks, overlap queries, raycasts (one narrow phase, ADR-066) | `LinearPhysics`, the real one, needs no window |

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
mapped back to canvas coordinates for it. In a project, `sharp_pixels`
draws the canvas at its own size and grows it whole, and `fit` and
`backdrop` decide what a window of another shape shows (ADR-090).

### 4.1 Looks: materials, lights and shadows

Every look added in 0.4 is a `RenderingServer` method whose default draws
the plain thing, and `RenderFeature` says what a renderer can do
(ADR-090). A renderer that lacks one still draws the game.

- **Materials** (ADR-097). A drawable node (`Sprite`, `AnimatedSprite`,
  `Shape2D`, `Label2D`, `Particles2D`, `TileMap`) names a shader in
  `material`: one of five built-ins (`outline`, `flash`, `dissolve`,
  `water`, `crt`) or a project `.eshader` file. A `.eshader` is a GLSL ES
  1.00 fragment that defines `vec4 fragment()`; each top-level
  `uniform float speed = 2.0;` is a parameter the inspector shows, and its
  comment is its description. The scene sets values in `material_params`;
  a `Tween` can move one (`property: "material_params/progress"`).
- **`ScreenEffect`** shades a copy of what was drawn before it in the
  frame: an old TV with `crt`, over the HUD too when it sits above it.
- **Errors never stop the game.** A shader that does not parse or compile
  is reported once as `file:line: message` and the node draws plainly. A
  broken hot reload keeps the shader before it. Shaders are fragment-only,
  at most 16 pipelines and 4 nested layers, because macroquad has 32
  pipelines and the web has WebGL 1.
- **Lights.** `Darkness2D` multiplies what is drawn below its `z` on its
  layer by a light map, and each `Light2D` is added into that map.
- **Shadows** (ADR-101, ADR-105). A light with `shadows` on is stopped by
  colliding tiles (unless the tile's `casts_shadow` is off), by a
  `Shape2D` or `CollisionShape2D` with `casts_shadow`, and by an
  `Occluder2D`, a polygon nobody sees. The CPU turns each face that looks
  away from the light into a shadow piece; the GPU cuts those out of the
  light map's alpha before adding that light, and `shadow_blur` softens
  the edges in the same pass. There is no stencil and no second pass, so
  it works in the browser. `tree.set_shadows(false)` turns every shadow
  off, for a game's settings or a slow machine.

## 5. Input and action maps

`Input` is a plain struct, rebuilt each frame: keys down and pressed,
typed characters, mouse position, buttons and wheel, gamepads, touches,
window events (ADR-018, ADR-032), and what the window answered to the
game's requests (section 5.1). Tests set its fields directly.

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

**Gamepads** (ADR-095) are read by gilrs natively (macOS, Windows, Linux,
the Steam Deck) and by the browser's Gamepad API on the web, through the
`ember_platform.js` plugin. Every pad drives the same player. Sticks and
triggers bind as half axes (`axes: [LeftStickLeft]`), and an action has a
strength from 0 to 1 past the map's `dead_zone`: a key is 1, a stick
gives how far it is pushed, so `action_axis` and `action_vector` are
analog.

### 5.1 Requests to the window

A game owns no window: the runner does. So fullscreen, the clipboard and
files are requests a node or script makes of the tree, which the runner
carries out after the frame; a headless run drops them (ADR-093).

- **Fullscreen** is borderless on every desktop OS, so there are two
  modes, windowed and fullscreen. `fullscreen: true` in `game.eproject`
  starts that way.
- **The clipboard.** A game copies text; it reads only what the player
  pastes, which arrives in `Input` that frame. A script cannot read the
  clipboard whenever it likes.
- **Files, as text.** `files.export` saves to the Downloads folder
  (never over a file) or downloads in the browser. A file comes in when
  the player drops it on the window, or picks it in the browser. There is
  no native file dialog, so no GTK on Linux.
- **On the web**, browsers allow fullscreen, copying and the picker only
  just after a click or a key, so `ember_platform.js` keeps a refused
  request for the player's next one.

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
  Each game's tests check this for every scene it ships. A node added in
  the editor is saved the same way, with only what differs from its
  class, so it follows a default that changes later (ADR-092).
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
  tile sets, sprite sheets, shaders (`.eshader`), and any RON type you
  define;
- each file gets a stable `uid://…` in `uid_registry.ron`;
- a loaded asset is a shared `Handle<T>`, cached by path, dropped when no
  handle is left (ADR-012);
- `reload_changed` reloads every live asset whose file changed on disk, so
  textures and scenes hot reload. Code does not (ADR-015).

Moon Gate loads no asset files at all: its art and sounds are made in code
at start-up, and its scenes are embedded with `include_str!`.

**Saves.** `Storage` keeps small values, a file per key natively and
`localStorage` on the web (ADR-058). The **save kit** sits on it
(ADR-094): each save is sealed with the game's name, a data version and a
checksum, so a cut-off file is noticed; rolling backups are kept; reading
gives the newest whole save, brought up through the game's migration
steps, one per version. A save code is the sealed save, compressed, on
one line after `EMBER1.`, the same for the clipboard and a file, so a
save can move to another copy of the game. Rust has
`ember_assets::save_kit::SaveKit`, Luau has `saves`.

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

- It also opens a **project** with no Rust at all, and edits its scenes,
  scripts, sprites, tiles and settings (ADR-071 to ADR-079).
- The **inspector** reads exported properties, so a new `#[export]` field
  appears with no editor code.
- Every edit is a **command** that holds both states, so undo and redo are
  the same operation run either way (ADR-045).
- The **tile brush** paints a `TileMap` with its tile set (ADR-055).
- **Instances**: the Project tab lists the game's scenes, and Place drops
  one on the board; saving writes it back as an `instance:` entry
  (ADR-060).
- **Play / Stop** (F5) runs the game in the preview, on a tree of its
  own with its scripts and input actions; Stop leaves the document exactly as
  it was (ADR-056). Shift+F5 plays it in its own `ember-player` window
  instead.
- The scene is edited **in place**: it is a source file, and `git diff`
  shows what changed.

### 9.1 Driving the editor without a mouse

The editor used to be driven only by the mouse and keys. In 0.4 the same
edits go through Luau, with or without a window (ADR-091):

- **The `editor` table** edits the open scene: `open`, `new`, `add`,
  `instance`, `remove`, `rename`, `move`, `set`, `get`, `script`,
  `connect`, `save`, `undo` and a few more. Nodes are named by their path
  from the root, as in `.escene`. Each call is one of the editor's
  undoable commands, checked as an inspector edit is. The binding lives in
  `ember-script` behind a `SceneEditor` trait, so the editor's console and
  the bridge share it.
- **Commands with no window**: `ember-editor run <script.luau>`, `check`,
  `classes [--json]`, `render`, `play`, `export` and `mcp`, each on a
  project folder. They exit with 0 when all is well, 1 when something is
  wrong and 2 for a bad request, so CI can use them. Editor scripts run in the same sandbox
  as a game's (no `os`, `io` or `require`), live in the game's `tools/`
  folder, which exports leave out, and save nothing unless they call
  `editor.save()`.
- **`check`** reports `path:line: message`, with a near name when there is
  one, for what loading only warns about: unknown properties, missing
  files, scripts that do not compile, unknown shaders or shader
  parameters, connections to a missing node.
- **`render` and `play`** (ADR-100) build a scene as `ember-player` does
  and save PNG frames from an off-screen target. A run is the same every
  time: one fixed step a frame, a seeded `math.random`, the player's hands
  read from an input file. On macOS no window shows and the focus stays
  where it was.

### 9.2 Panels for a running game

The bottom dock holds Output, Console, Shell and Profiler as tabs.

- **Console** (ADR-098, ADR-106). While the game plays, a line of Luau
  runs in the game's VM between frames, with `root` the scene's root and
  variables kept from line to line; otherwise it runs on the open scene
  through the `editor` table, one undo step per call. Tab completes a name
  without running any code, and a chunk left open waits for more lines.
  `ember-player <folder>` has the same console over the game; an exported
  game has none unless `game.eproject` sets `dev_console: true`.
- **Profiler** (ADR-099). `NodeTree` keeps a profiler, off by default,
  that times scripts, physics, process, UI and drawing, and each script
  file. The tab graphs the last 300 frames; Luau reads the same through
  `perf`. Off, it costs a `bool` test per place.
- **Live inspector** (ADR-102, ADR-106). While playing, the Scene tab can
  list the running tree, and a live inspector shows a node's values as
  they change and changes them at once. **Keep** writes a change into the
  open scene as one undo step; what is not kept is gone on Stop. Pick
  mode, or Cmd/Ctrl+click, picks a node in the game view.
- **Shell** (ADR-096). The user's own shell in a PTY, opened in the
  game's folder, on `alacritty_terminal`. Only the user types there:
  nothing in a project, a script or the bridge can start a command. No
  player, export or web build contains it.

### 9.3 The bridge for MCP clients

An AI assistant, or any MCP client, can work in the editor the user has
open (ADR-103). `ember-editor mcp` is an MCP server on stdio that forwards
each tool call to the editor over loopback TCP: read the tree and a node,
set the selection, run Luau with the `editor` table, see a picture of the
viewport, read Output, play, stop and use the console.

- **Off by default**, turned on for one window from the Run menu, and off
  again when the game closes.
- **This machine only**: `127.0.0.1`, a new 100-bit token each session,
  shown on screen and written to a session file only the user can read.
  Five wrong greetings turn it off.
- **A fixed list of operations**: no shell, no file outside the game, no
  script a file names. Each Luau call is one undo step and a line in
  Output.

Setup is in [crates/ember-editor/BRIDGE.md](crates/ember-editor/BRIDGE.md).

### 9.4 Demos and the new look

- **Demos** play the editor by itself: a short Luau script moves a
  pointer over the real UI, types into fields and shows captions. Targets
  are named by what a person sees (a button's text, a tooltip, a tab), so
  a demo breaks loudly when the UI changes. `--check` plays one with no
  window at full speed, for tests. Only the user starts a demo; it works
  on a copy of the game, and any shell command in it is listed and typed
  only if the user agrees. How to write one:
  [docs/guides/demos.md](docs/guides/demos.md).
- **The new look**: neutral greys with one ember orange accent, rounded
  corners, a dark and a light theme, colours as named tokens a
  `theme.json` can change. Docks resize and hide, Add Node is a search
  dialog, and the scene view zooms and pans. Games look exactly as
  before: the editor's look is its own, built from `ember-ui`'s widgets.
- **Descriptions** (ADR-108). Resting the pointer on a property's name
  shows what it does, from the one description the field, the shader
  uniform or the script export carries.

More in [docs/editor.md](docs/editor.md).

## 10. The web

The same game builds for `wasm32-unknown-unknown` with no `wasm-bindgen`:
macroquad's own JavaScript glue loads the `.wasm` file.
`scripts/build-web.sh <crate>` builds it, copies the glue for the exact
macroquad version in `Cargo.lock`, and adds `ember_storage.js`, a small
plugin that lets `ember_assets::storage` save to `localStorage` (ADR-058).
A second plugin, `ember_platform.js`, carries fullscreen, the clipboard,
file downloads and picks, and the browser's Gamepad API (ADR-093,
ADR-095). The differences a game sees are few: `Storage` writes files
natively and `localStorage` on the web; fullscreen, copying and the file
picker wait for the player's next click or key; a pad shows only after
one of its buttons is pressed. What a running game prints or warns about
goes through `ember_core::log`, which writes to the browser's console on
the web, where `println!` writes nowhere (ADR-104). A project folder
builds with `scripts/build-player-web.sh`. See
[docs/web-build.md](docs/web-build.md) and
[docs/guides/export-web.md](docs/guides/export-web.md).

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
without a window. A demo can play with no window at full speed
(`--check`) and fails when a target it names is gone; the built-in demos
are checked this way.

Pictures need a GL context, so the tests that draw real frames
(`render`, `play`) are left out of `make ci` and run with
`make test-pictures`.

## 12. The architecture gates

Two checks keep the design from eroding (`make gates`, part of `make ci`):

- **Layers** (`make layers`): each engine crate may depend only on the
  crates below it in the layer table (`xtask/src/check_layers.rs`).

  | Layer | Crates |
  |---|---|
  | 1 Core | `ember-core`, `ember-macros` |
  | 2 Servers | `ember-servers`, `ember-input`, the two macroquad backends |
  | 3 Scene | `ember-scene`, `ember-ui`, `ember-assets`, `ember-script` |
  | 4 Main | `ember`, `ember-editor`, `ember-player` (through `ember` only) |

  The same check holds every crate under `games/` to the facade: a game
  depends on `ember` only, and on `ember-editor` only as a
  dev-dependency (its `edit` example). And only `ember-script` may
  depend on `mlua`, the Luau VM.

- **Backend isolation** (`make macroquad`): only the two backend crates
  import macroquad or miniquad.

Clippy runs with warnings as errors, and engine code does not panic on bad
input: errors are values.

## 13. Scripts

A node can carry a **Luau script** (ADR-068). It follows the tree's rules:
the script's `ready`, `process` and `physics_process` run right after the
node's own, `self` is the node, and it calls down and signals up like a
Rust node.

- `export = { … }` declares fields the inspector shows and the scene saves.
  In a table written over several lines, a `--` comment after a field or
  just above it is the field's description (ADR-108).
- Scripts are sandboxed: no files, no operating system. Saves go through
  `storage` and the save kit's `saves`; the window, the clipboard and text
  files through `window`, `clipboard` and `files`, which only make
  requests (section 5.1).
- Node methods added in 0.4 (`timer:start()`, `sprite:play()`…) are looked
  up after a property, a 0.3 method and the script's own fields and
  functions, so a 0.3 script keeps its meaning (ADR-089).
- A failing script is reported once as `path:line: message` and stops; the
  game goes on.
- `ember-script` is the only crate that knows the VM. The tree sees a
  `ScriptHost` trait, so a Rust game without scripts does not link Luau.

## 14. Projects and the player

A game can be a folder with a `game.eproject` (ADR-067). `ember-player` is
one prebuilt program that runs any of them with the built-in nodes
(ADR-069, ADR-070) and scripts, so shipping needs no compiler. A Rust game
can be a project too, adding its own classes through
`ember::ProjectRun`; Moon Gate is one.

File > Export (or `ember-editor export`) copies the prebuilt players with
the game's files, for the desktop or the web, and leaves out `tools/`,
earlier exports and what `leave_out` names. See
[docs/guides/export-desktop.md](docs/guides/export-desktop.md) and
[docs/guides/export-web.md](docs/guides/export-web.md).
