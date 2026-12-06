# The editor

The editor opens a game's `.escene` files, edits them, plays them, and
saves them back unchanged except for what you edited. It is a library: a
game plugs its own node classes into it (see "Plugging in a game" below).

```sh
make edit                                                    # Moon Gate, level 1-01
make edit GAME_SCENE=games/moon-gate/scenes/levels/2-01.escene
```

![The editor with a Moon Gate level open](media/editor.png)

## The window

- **Menu bar**: File, Edit, Node, Run, Tools. Each item shows its
  shortcut.
- **Toolbar**: Open, Save (with a dot when there are unsaved changes),
  Undo, Redo, Add Node, Delete, and Play / Stop on the right.
- **Left dock**, three tabs:
  - **Scene**: the node tree, indented by depth, with each node's class.
    Click a row to select it. The Move buttons at the bottom reorder the
    selected node.
  - **Add Node**: the game's node classes. A click adds one under the
    selected node.
  - **Scenes**: every scene in the game's `scenes/` folder. Open one, or
    **Place** it as an instance in the open scene.
- **Preview**: the scene, drawn by the nodes themselves. The Scene / Game
  tabs switch between editing and playing. Click a node to select it.
- **Inspector** (right dock): the selected node's name (Rename), its
  class, and every exported property, typed: numbers, text, checkboxes,
  vectors, colours, and dropdowns for enum exports.
- **Status bar**: the last message on the left; the selection, its class
  and the node count on the right. It turns green while playing.

## Editing

- **Properties**: edit a field in the inspector and press Enter. A value
  that does not fit the property's type is refused, with a message.
- **Add, delete, rename**: Add Node (A), Delete (Del), Rename (F2).
- **Move in the tree**: Node → Move Up, Move Down, Indent (into the node
  above), Outdent (to the parent's level).
- **Undo and redo** cover every edit, including a whole paint stroke as one
  step.

## The tile brush

Select a `TileMap` node and the palette appears over the preview: the
tools, and the tile set's tiles.

- **Paint** (B): pick a tile, then drag on the board. Right-drag erases.
- **Erase** (E): drag to clear cells.
- **Pick** (I): click a cell to select its tile.
- **Select** (Esc): back to selecting nodes.

A drag is one stroke and one undo step.

## Instances

The Scenes tab lists the game's scenes. **Place** a scene (a lantern, a
stone), then click the board to drop it; on a `TileMap` it snaps to the
cells. Escape cancels. A placed scene is saved as an `instance:` entry,
with only the properties you changed, so editing the original scene
changes every copy.

## Play and Stop

**F5** (or Play) runs the open scene in the preview, with the game's input
actions: the arrows move Moon Gate's spirit, and Enter goes on to the next
level after a win. **F5** or **Escape** stops. Play runs on a copy built
from the document, so Stop leaves the scene, the undo history and the
selection exactly as they were.

## Saving

**Ctrl+S** (⌘S on macOS) saves the scene in place: it is a source file,
and `git diff` shows exactly what changed. Quitting with unsaved changes
asks first: Save and quit, Don't save, or Cancel.

## Shortcuts

| Key | Does |
|---|---|
| Ctrl/⌘ + S | Save |
| Ctrl/⌘ + Z | Undo |
| Ctrl/⌘ + Shift + Z, Ctrl/⌘ + Y | Redo |
| Ctrl/⌘ + O | Open a scene (Scenes tab) |
| A | Add Node |
| F2 | Rename |
| Del | Delete |
| B / E / I | Paint / Erase / Pick, with a `TileMap` selected |
| F5 | Play / Stop |
| Esc | Close a menu, cancel placing, leave a brush tool, stop playing, or quit |

## Plugging in a game

The editor knows only the classes a game gives it. A game adds
`ember-editor` as a dev-dependency:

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
outline and pick a node, give it an exported `position` (and a `size` if
it covers more than a point).
