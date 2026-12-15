# Changelog

Notable changes to Ember, newest first. Versions follow
[Semantic Versioning](https://semver.org); before 1.0, each minor version
may change the API. The numbers in brackets are the
[design decisions](docs/decisions.md) behind each change.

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
