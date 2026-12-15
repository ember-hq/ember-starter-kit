# Scene and data formats

Ember's data files are [RON](https://github.com/ron-rs/ron) (Rusty Object
Notation): readable, diff-friendly, and close to Rust's own syntax. The
editor writes all of them. The engine's formats:

| Extension | Holds | Loaded as |
|---|---|---|
| `game.eproject` | a game: its name, window, first scene and input | `Project` |
| `.escene` | a tree of nodes | `PackedScene` |
| `.etileset` | the tiles of a `TileMap` | `TileSet` |
| `.esprites` | a sprite sheet and its animation clips | `SpriteFrames` |

Input action maps are RON too (`actions.ron`, see [DESIGN.md](../DESIGN.md)
section 5).

## `game.eproject`

The file that makes a folder a game. Paths are relative to that folder.

```ron
(
    format: 1,
    name: "My Game",
    slug: "my-game",
    version: "0.1.0",
    window: (
        width: 960,
        height: 540,
        virtual_resolution: Some((320, 180)),
    ),
    main_scene: "scenes/main.escene",
    actions: Some("actions.ron"),
)
```

`slug` names the folder the game's saves go to. `virtual_resolution` is
optional: the game draws on a canvas of that size, scaled to the window.

## `.escene`

A scene file is a header and a list of nodes, parents first:

```ron
(
    format: 1,
    uid: "uid://scene_player_0a1b2",
    ext_resources: [
        (type: "Texture", uid: "uid://sprite_player_a3b1c", path: "sprites/player.png"),
    ],
    nodes: [
        (
            name: "Player",
            class: "Player",
            properties: {
                "max_hp": Float(100.0),
                "speed": Int(5),
            },
            groups: ["players"],
        ),
        (
            name: "Sprite",
            class: "Sprite",
            parent: ".",
            properties: { "size": Vec2(32.0, 32.0) },
            z: 1.0,
        ),
        (name: "Gun", class: "Sprite", parent: "Sprite"),
        (name: "Hitbox", class: "Sprite", parent: ".", visible: false),
    ],
    connections: [
        (signal: "hit", from: "Hitbox", to: ".", method: "on_hit"),
    ],
)
```

### The header

| Field | Meaning |
|---|---|
| `format` | The format version, `1`. |
| `uid` | The scene's stable id, `uid://…`. It never changes, even if the file moves. |
| `ext_resources` | Optional. Files the scene refers to: `type`, `uid`, `path` (relative to the asset folder). |
| `nodes` | The nodes, parents before children. The first one is the root. |
| `connections` | Optional. Signals wired when the scene is built. |

### A node entry

| Field | Meaning |
|---|---|
| `name` | The node's name, unique among its siblings. |
| `class` | The node class, as registered in the game's `ClassDB`. |
| `instance` | Instead of `class`: another scene to build here (`"pieces/lantern.escene"`). |
| `parent` | Empty for the root. `"."` is the root; deeper nodes use a path of names from the root (`"Sprite"`, `"Board/Row"`). |
| `properties` | Exported properties, by name. A property the file leaves out keeps the node's default. |
| `visible` | Optional, `true` by default. `false` hides the node and its subtree. |
| `z` | Optional, `0.0` by default. The draw layer, counted from the parent's. Lower draws first. |
| `script` | Optional. The node's Luau script (`"scripts/player.luau"`). Its `export` values are set in `properties`. |
| `groups` | Optional. Group names the node joins. |

An entry has exactly one of `class` and `instance`.

**Instances.** An `instance:` entry builds the other scene in its place.
The entry's `name`, `properties`, `visible`, `z` and `groups` override the
nested scene's root. A scene that instances itself, directly or through
others, is refused. Moon Gate's levels place every lantern, stone and pool
this way:

```ron
(
    name: "Lantern1",
    parent: ".",
    instance: "pieces/lantern.escene",
    properties: { "position": Vec2(144.0, 256.0) },
),
```

Keys in `properties` that the nested root does not have go to the script
the nested scene gives it, so each copy can have its own `export` values.

**Places.** A node that has a place takes `position`, `rotation` (radians)
and `scale`, all relative to its parent.

### Values

A property value is a `Variant`:

| Variant | Example | Rust field types |
|---|---|---|
| `Nil` | `Nil` | `Option<T>` set to `None` |
| `Bool` | `Bool(true)` | `bool` |
| `Int` | `Int(5)` | integer types (range-checked); floats accept it too |
| `Float` | `Float(1.5)` | `f32`, `f64` |
| `String` | `String("Four Wicks")` | `String`, enum exports |
| `Vec2` | `Vec2(48.0, 112.0)` | `Vec2` |
| `Color` | `Color(1.0, 0.8, 0.4, 1.0)` | `Color` (RGBA, 0 to 1) |
| `Array` | `Array([Int(1), Int(2)])` | `Vec<T>` |
| `Map` | `Map({"a": Int(1)})` | |
| `ObjectRef` | `ObjectRef("uid://…")` | a reference to a resource |

### Connections

A connection wires a signal when the scene is built: `signal` (the name
it was registered under), `from` and `to` (node paths, `"."` for the
root), and `method`. The game declares which methods can receive which
signal:

```rust
db.register_receiver::<Counter, Ping>("Ping", "on_ping", Counter::on_ping);
```

A connection to an unknown method is skipped with a warning.

### What loading guarantees

- Every class is checked before anything is built: a scene that names an
  unregistered class fails and leaves the tree untouched.
- A property the node does not know, or of the wrong type, is skipped
  with a warning, and **kept**: saving the scene writes it back.
- Opening a scene in the editor and saving it without an edit gives the
  same bytes. Each game's tests check this for every scene it ships.

## `.etileset`

A tile set names the characters of a `TileMap`. Moon Gate's
`scenes/courtyard.etileset`:

```ron
(
    tiles: [
        (symbol: '#', name: "wall", color: (0.16, 0.15, 0.2, 1.0)),
        (symbol: '.', name: "floor", color: (0.82, 0.79, 0.7, 1.0)),
        (symbol: '=', name: "bridge", color: (0.93, 0.88, 0.74, 1.0)),
        (symbol: 'x', name: "hole", color: (0.05, 0.05, 0.08, 1.0)),
    ],
)
```

| Field | Meaning |
|---|---|
| `texture` | Optional. An atlas image (asset path). Without one, tiles are filled rectangles. |
| `tile_size`, `spacing`, `margin` | The atlas grid, in pixels. |
| `tiles` | One entry per tile: `symbol` (one printable, non-space character, unique), `name`, optional `atlas: (col, row)`, `color` (the fill, or a tint over the atlas cell), `collides: false` for a tile that bodies pass through. |
| `filter` | Optional: `Nearest` for pixel art, `Linear` by default. |
| `autotile` | Optional. `Some((edges: "…", variants: […]))`: the 16 tiles for each case of the four neighbours, which the terrain brush uses. |

A `TileMap` node has the properties `position`, `cell_size`, `tile_set`
(the `.etileset` path) and `rows`, one string per row, a space for an
empty cell:

```ron
"rows": Array([
    String("########"),
    String("##.....#"),
    String("#...##.#"),
    String("########"),
]),
```

So a level reads like ASCII art in the file, and a change to one cell is a
one-line diff.

## `.esprites`

A sprite sheet and its named clips, for `AnimatedSprite`:

```ron
(
    texture: "spirit.png",
    frame_size: (16.0, 24.0),
    columns: 4,
    spacing: 2.0,
    margin: 1.0,
    clips: [
        (name: "idle", frames: [0, 1, 2, 1], fps: 4.0),
        (name: "land", frames: [4, 5, 6], fps: 10.0, loop: false),
        (name: "glow", frames: [7], fps: 1.0, color: (1.0, 0.8, 0.2, 1.0)),
    ],
)
```

Frames are numbered row by row from 0, so a clip is a list of numbers. A
clip loops unless it says `loop: false`. `color` fills a rectangle when
the set has no texture, which keeps tests and prototypes free of images.
