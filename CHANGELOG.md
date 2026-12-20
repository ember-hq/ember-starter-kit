# Changelog

Notable changes to Ember, newest first. Versions follow
[Semantic Versioning](https://semver.org); before 1.0, each minor version
may change the API. The numbers in brackets are the
[design decisions](docs/decisions.md) behind each change.

## [0.4.3] — 2026-12-20

A faster editor for big games, and a clean web console. Nothing a 0.4
game uses has changed.

- **The editor stays fast with big games.** It skips nodes that do
  nothing each frame, keeps text measures, and makes Scene and Project
  rows only near the view: on a large game a frame went from about 3 s to
  under 10 ms. A node type can say it has no `process` with
  `wants_process`. Debug builds optimise the crates Ember depends on.
- **No WebGL error when text needs new letters.** Web games showed
  "glBindTexture called with an already deleted texture" in the console
  when text used letters or a size not drawn before. Nothing changed on
  screen; the console is now clean.

## [0.4.2] — 2026-12-20

Small additions for touch and portrait games, softer light, text on
several lines and shortcuts for every keyboard. Nothing a 0.4 game uses
has changed.

- **Fingers in `ember-editor play`.** Input files take `touch` lines
  (`touch tap 30 40`, `touch drag 140 50 8`, two fingers for a pinch), so
  touch games can be tested with no window.
- **A limit to how far the canvas grows.** `max_canvas` in the project's
  window (Grow up to, on the Canvas card) stops a growing canvas at that
  size; past it the window shows bars or the backdrop.
- **`input.to_world(point)`** turns any screen point, such as a finger's
  position, into world units through the camera.
- **The Screen blend.** `blend: "Screen"` only lightens, so mist and
  lantern haze stay soft where Add burns to white.
- **`Label2D` lines.** A line break in `text` starts a new line,
  `wrap_width` wraps long lines at spaces and `line_spacing` sets the gap.
- **Editor shortcuts follow the letter typed.** On an AZERTY or QWERTZ
  keyboard, Cmd/Ctrl+Z is the key that types `z`. Games still read keys
  where they sit.
- **Fixed:** a texture a script sets shows in that frame, and a font set
  from a script loads.

## [0.4.1] — 2026-12-19

Sharper text. Nothing else has changed.

- **Centred and right-aligned text is sharp.** A line an odd number of
  pixels wide started on a half pixel, so a font's strokes spread over two
  pixels at half strength. Every line of text now starts on a whole pixel:
  a game pixel with sharp pixels on, a screen pixel otherwise. Labels,
  buttons and the editor all gain; rotated text is drawn as before.

## [0.4.0] — 2026-12-19

Games can now glow, be lit and use shaders, play with a gamepad, go
fullscreen and keep safer saves. The editor has a new look, a console
into the running game, a profiler, a shell, and a Luau API that drives it
with no window. Nothing a 0.3 game uses has changed.

**Start here:** `make start` opens the editor, and its start screen offers
two demos under "Watch a demo": the editor plays itself, with a pointer
and captions. "Make a Game from Nothing" (about eight minutes) goes from
an empty folder to a lit firefly over a rippling pond. `make demo` plays
it too. See [docs/guides/demos.md](docs/guides/demos.md).

### Looks

- **Lights and shadows**: `Darkness2D` darkens a room and `Light2D` lights
  it, with soft-edged shadows from bodies, tiles and `Occluder2D`
  (ADR-090, ADR-101, ADR-105).
- **Shaders**: `material` on sprites, shapes, labels, particles and tile
  maps, and a `ScreenEffect` for the whole screen. Five built in
  (outline, flash, dissolve, water, crt), or your own `.eshader` file,
  whose parameters show in the inspector and can be tweened (ADR-097).
- **Blend modes, sharp pixels** and windows of another shape, with a
  backdrop around the game (ADR-090).

### Playing

- **A press is never lost** between two physics steps, nor seen twice
  (ADR-088).
- **Gamepads**, natively and in the browser, with sticks and triggers as
  analog actions (ADR-095).
- **Fullscreen, the clipboard, and text files** in and out, natively and
  on the web (ADR-093).
- **The save kit**: sealed saves with a checksum, rolling backups,
  versions with migration steps, and a save code to copy (ADR-094).
- **Pause one node** with the `disabled` process mode (ADR-109), and more
  for scripts: names, parents, children, timers and animations (ADR-089).

### Editor

- **A new look**: one top bar, docks you can resize and hide, icons, a
  scene zoom you set, a search dialog for Add Node, rebuilt Project and
  Editor Settings with "Put back the defaults", and Play in the editor or
  in its own window.
- **A console** into the running game, in Luau (ADR-098, ADR-106).
- **A profiler** that names the slowest script in a frame (ADR-099).
- **A live inspector** and a pick mode for the running game (ADR-102).
- **A shell**: your own terminal in the editor (ADR-096).
- **Tooltips** that say what each property does (ADR-108).
- **Demos**: a short Luau script plays the editor on its real UI.

### The editor without a mouse

- **An `editor` table in Luau** edits scenes, one undo step per call, and
  `ember-editor run`, `check`, `classes`, `render`, `play` and `export`
  work with no window, for scripts and CI (ADR-091, ADR-100).
- **An editor bridge for MCP clients**, off by default, on this machine
  only, with a token shown on screen (ADR-103).
- **Saved scenes are smaller**: a node the editor adds keeps only what
  differs from its class (ADR-092).

### Exports

- **Guides** for desktop and web exports, itch.io included:
  [export-desktop.md](docs/guides/export-desktop.md) and
  [export-web.md](docs/guides/export-web.md). `make export-players`
  builds the players an export needs.
- **What a game prints** reaches the browser's console, and a web game
  loads with a clean console (ADR-104).

## [0.3.0] — 2026-12-15

A whole game can now be made in the editor, with no Rust: a project
folder, built-in nodes, Luau scripts, and an export button.

**Afterglow**, a platformer with no Rust, is in the kit: `make afterglow`.
Its dev panel (F1) and its bench (B in the hearth) are on, so you can test
the engine with it.

### Making games

- **Projects**: a game is a folder with a `game.eproject`.
  `ember-player <folder>` plays it, natively and in the browser (ADR-067).
- **Luau scripts on nodes**, with exported fields, signals, timers, input,
  scene changes and saves. The whole API is in
  [API.md](crates/ember-script/API.md) (ADR-068, ADR-080).
- **Built-in nodes**: sprites, shapes, labels, cameras, timers, sounds,
  music, tweens, paths and particles (ADR-069).
- **Physics nodes**: areas, static and kinematic bodies with
  `move_and_slide`, and solid tile maps (ADR-070).
- **UI in scenes**: every control can be placed in an `.escene` file, and
  `CanvasLayer` keeps a HUD still while the camera moves (ADR-084).

### Editor

- A start screen with New Game, templates and recent games (ADR-071).
- A Project tab for the game's files: rename, move, delete, import, drag
  onto the scene (ADR-072).
- Move, rotate and scale handles, snapping, multi-selection, copy and
  paste (ADR-073).
- Scripts, groups and signals in the inspector, and a Script tab
  (ADR-074, ADR-075).
- Project Settings with an input map, a sprite sheet editor, and a tile
  set editor with autotile and a terrain brush (ADR-076, ADR-078,
  ADR-079).
- Play runs scripts, shows their output, and reloads them while the game
  runs. Export makes a desktop or a web build (ADR-077, ADR-083).
- Sound and image settings, and WAV to OGG conversion (ADR-085).

### Engine

- **Transform hierarchy**: positions, rotations and scales are relative to
  the parent (ADR-064).
- **Draw order follows `z`** through the whole tree, and a child's `z`
  counts from its parent's (ADR-082).
- Pause, time scale, and nodes that keep running while paused (ADR-082).
- Particles draw in one batch (ADR-081).
- One collision path behind every query (ADR-066).

### Changes that can break your game

- **`ember-stdlib` is gone.** `ember::stdlib::storage` is now
  `ember::assets::storage`; tweens and effects are in `ember::scene`, text
  in `ember::ui`, grids and config in `ember::core` (ADR-065).
- **Positions are local.** A child of a moved node moves with it.
- **A node's `draw` no longer applies its own position**: the tree does.
  If you call another node's `draw` yourself, push its transform first.
- `AnimatedSprite` and `TileMap` keep their place in `transform`, not in
  `position` and `scale` fields. Scene files load unchanged.
- **`z` sorts across the tree.** A node that opens a clip in `draw` and
  closes it in `draw_after_children` must return `true` from
  `draws_with_children`.

## [0.2.1] — 2026-12-06

The first public release, as this starter kit: the engine and one example
game, Moon Gate.

- **The `ember` facade re-exports every engine crate** (`ember::core`,
  `scene`, `servers`, `input`, `assets`, `ui`, `stdlib`), so a game needs
  only `ember` in its `Cargo.toml`, and `#[derive(Node)]` works from any
  crate.
- No panics on poisoned locks or broken invariants in the asset server
  and the signal table.
- Licensed under MIT or Apache-2.0; the editor's font ships with its SIL
  Open Font License.
- Error messages and comments are all in English.

## [0.2.0] — 2026-12-06

The engine release Moon Gate was made for.

### Engine

- **Frame snapshot** on `NodeContext`: `time()`, `frame()`, `viewport()`,
  `camera()`, `pointer()`, `pointer_world()` (ADR-050).
- **Typed tree queries and groups**: `get_as::<T>`, `find_by_class::<T>`,
  `children_of::<T>`, `add_to_group`, `nodes_in_group`; groups in
  `.escene` files (ADR-051).
- **Input action maps**: actions bound to keys, gamepad and mouse buttons
  and swipes in a RON file; nodes ask `input.action_pressed("left")`
  (ADR-052).
- **`TileSet` and `TileMap`**: boards stored as rows of characters, tile
  sets in `.etileset` files (ADR-053).
- **Runtime scene change**: `ctx.change_scene(…)` from a scene, a path or a
  builder (ADR-054).
- **Persistent nodes** that live across scene changes (ADR-059).
- **`SpriteFrames` and `AnimatedSprite`**: sprite sheets and named clips in
  `.esprites` files (ADR-057).
### Editor

- **Tile brush**: paint, erase and pick tiles on a `TileMap`, one undo step
  per stroke (ADR-055).
- **Play / Stop**: F5 runs the open scene in the preview with the game's
  input actions; Stop leaves the document untouched (ADR-056).
- **A new layout**: menu bar, toolbar, scene and inspector docks, status
  bar, and the widgets they needed in `ember-ui` (ADR-061).
- **Scene picker and instances**: open any scene of the game, place nested
  scenes on a board, save them back as `instance:` entries (ADR-060).

### Standard library

- `text`: aligned, shadowed and bold text.
- `tween`: `Tween<T>` with easing curves and repeat modes (ADR-057).
- `storage`: small RON saves, in files natively and `localStorage` on the
  web (ADR-058).

### Web

- `scripts/build-web.sh <crate>` builds any game for the browser with the
  exact macroquad JS glue from `Cargo.lock` and the storage plugin
  (ADR-058).

### Moon Gate

- A sliding lantern puzzle in three chapters (25 levels), each level an
  `.escene` file made in the editor and won in par there.
- Ink-wash art, animation and sounds made in code; a title screen, a level
  select, stars and saved progress.
- A web build with touch controls: swipes to move, a bar for undo,
  restart, levels and sound.
