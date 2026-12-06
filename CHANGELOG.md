# Changelog

Notable changes to Ember, newest first. Versions follow
[Semantic Versioning](https://semver.org); before 1.0, each minor version
may change the API. The numbers in brackets are the
[design decisions](docs/decisions.md) behind each change.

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
