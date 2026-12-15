# The editor

The editor makes a game from start to finish: scenes, scripts, sprites,
tiles, input, and an export to ship. It also edits the scenes of a game
written in Rust.

```sh
make start      # New Game…, Open Game…, your recent games
make editor     # a copy of the player demo
make edit-afterglow   # Afterglow, a game with no Rust
make edit       # Moon Gate, a Rust game, on level 1-01
```

![The editor with Afterglow's title screen open](media/editor.png)

## The window

- **Menu bar**: File, Edit, Node, Run, Tools. Each item shows its
  shortcut.
- **Toolbar**: open, save, undo, redo, add, delete, and Play / Stop.
- **Left dock**, three tabs:
  - **Scene**: the node tree.
  - **Add Node**: the built-in nodes by group, then the game's own.
  - **Project**: the game's files.
- **Preview**, in the middle. **Scene** edits and **Game** plays; scripts,
  sprite sheets and tile sets open in tabs beside them.
- **Inspector** (right dock): the selected node.
- **Status bar**: the last message, and what is selected.

## Games and files

**File > New Game…** makes a project folder from a template, **Empty** or
**Platformer**. **File > Project Settings…** sets its name, window, first
scene and input map: "+ Key" and "+ Pad" bind the next thing you press.

The **Project** tab lists the folder's files. A double click opens one.

- **+ Scene**, **+ Script**, **+ Folder** and **Import** add files.
- **Rename** also moves a file, and updates the paths in scenes and scripts
  that name it.
- **Delete** moves a file to the system's trash (on Windows, to a `.trash`
  folder in the project), and says how many files still use it.
- **Drag** an image, a sound or a scene onto the preview to add it there.
- An image has a **Filter** (sharp or smooth); a sound has a volume and a
  loop switch. **→ OGG** converts WAV files to much smaller OGG ones.

## Editing a scene

- **Select** with a click in the preview or the tree; Shift-click adds to
  the selection.
- **Move** (W), **Rotate** (E) and **Scale** (R) with the handles. Shift
  snaps. Arrows nudge by one pixel. G shows the grid, F frames the whole
  scene.
- **Properties**: edit a field in the inspector and press Enter. A value
  that does not fit its type is refused, with a message.
- **Scripts**: attach one in the inspector; its `export` values appear as
  fields.
- **Groups and signals** have their own sections: connect a node's signal
  to a script's function without writing the connection by hand.
- **Undo and redo** cover every edit. A drag is one step.

**Instances.** Drag a scene from the Project tab, or use **Place**, to put
a copy of it in the open scene. The copy saves only what you change on it,
so editing the original changes every copy. Changed values are marked `•`.

## Tiles

Select a `TileMap` and its tiles appear under the preview.

- **Paint** (B): pick a tile and drag. Right-drag erases.
- **Erase** (E) and **Pick** (I). With a map selected, E erases instead of
  rotating.
- **Terrain**: when the tile set has an autotile rule, paint shapes and the
  edges choose themselves.

An `.etileset` opens in its own tab: cut the atlas into tiles, name them,
say which are solid, and set the autotile rule. An `.esprites` file does
too: cut a sheet into frames and make clips from them.

![The sprite sheet editor: frames on the left, the clip playing on the right](media/editor-sprites.png)

## Scripts

A `.luau` file opens in the **Script** tab, with colouring, find and undo.
An error that stops a script from compiling is shown under the code. You
can keep using your own editor: a file changed outside is read again.

![A script open beside the node that runs it](media/editor-script.png)

[The Luau API](../crates/ember-script/API.md) lists what a script can call.

## Play

**F5** plays the game from its first scene, **F6** the open scene. F5 or
Escape stops. Play runs on a copy, so the scene and the undo history stay
as they were.

- The **Output** panel shows what scripts print and their errors. **Open**
  goes to the line.
- Save a script while playing and the running game takes the new code; its
  nodes keep their values. Textures and sounds reload too.
- A played project uses the game's real save folder.
- A script that runs for 5 seconds without stopping is stopped, with an
  error.
- Text with no font of its own is drawn in the editor's font, so it looks
  a little different from the game.

![Afterglow playing inside the editor](media/editor-play.png)

## Export

**File > Export for Desktop** and **Export for Web** write to the game's
`export/` folder. They copy players built beforehand, found next to the
editor, so build both once and start that editor:

```sh
cargo build --release -p ember-editor -p ember-player
target/release/ember-editor
```

A desktop export is for the system it was made on. For the web player, see
[web-build.md](web-build.md): build any project with `make player-web`,
then copy the `.html`, `.wasm` and `.js` files at the top of that build to
`target/release/web-player/`.

## Saving

**Ctrl+S** (⌘S on macOS) saves in place, and `git diff` shows exactly what
changed. Closing with unsaved changes asks first.

## Shortcuts

| Key | Does |
|---|---|
| Ctrl/⌘ + Shift + N, Ctrl/⌘ + Shift + O | New Game, Open Game |
| Ctrl/⌘ + O | Open a scene |
| Ctrl/⌘ + S | Save |
| Ctrl/⌘ + Z, Ctrl/⌘ + Shift + Z | Undo, Redo |
| Ctrl/⌘ + C, V, D | Copy, Paste, Duplicate |
| A / F2 / Del | Add Node / Rename / Delete |
| W / E / R | Move / Rotate / Scale |
| G / F | Show the grid / Frame the whole scene |
| B / E / I | Paint / Erase / Pick, with a `TileMap` selected |
| F5 / F6 | Play the game / Play this scene |
| Esc | Close a menu, cancel, leave a tool, stop playing, or quit |

## Plugging in a Rust game

The editor knows the built-in nodes and the classes a game gives it. A Rust
game adds `ember-editor` as a dev-dependency:

```toml
[dev-dependencies]
ember-editor.workspace = true
```

and an `examples/edit.rs` that passes its `ClassDB`, its canvas size and
its input actions:

```rust
fn main() {
    let config = ember_editor::EditorConfig::from_args(my_game::scene::classes());
    ember_editor::run(
        config
            .with_viewport(640.0, 480.0)
            .with_action_map(my_game::scene::action_map()),
    );
}
```

Then `cargo run -p my-game --example edit -- games/my-game/scenes/main.escene`
(or `make edit GAME=my-game`) opens it. The game's own binary never links
the editor.

The editor draws a node through the node's own `draw`. For the preview to
outline and pick a node, give it a place (`#[transform]`, or an exported
`position`) and a `size` if it covers more than a point.
