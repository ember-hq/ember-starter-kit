# The editor

The editor makes a game from start to finish: scenes, scripts, sprites,
tiles, input, and an export to ship. It also edits the scenes of a game
written in Rust.

```sh
make start      # New Game…, Open Game…, your recent games, the demos
make demo       # watch the editor make a game by itself
make editor     # a copy of the player demo
make edit-afterglow   # Afterglow, a game with no Rust
make edit       # Moon Gate, a Rust game, on level 1-01
```

![The editor with Afterglow's title screen open](media/editor.png)

## The start screen

**New Game…** and **Open Game…**, your recent games, and **Watch a demo**:
the editor plays itself in a new window, with a pointer and captions.
"Your First Scene" takes a minute; "Make a Game from Nothing" takes eight
and builds a lit scene, a script, an input map and a playable game. Space
pauses a demo, Esc stops it. Help lists them too, and
[guides/demos.md](guides/demos.md) shows how to write your own.

## The window

- **Top bar**: the menus (File, Edit, View, Node, Run, Tools, Help), then
  open, save, undo, redo, add and delete, and the **Play** button with
  its ▾ menu. Each menu item shows its shortcut.
- **Left dock**: **Scene**, the node tree with a filter field, and
  **Project**, the game's files.
- **Middle**: **Scene** edits, **Game** plays, and scripts, sprite sheets
  and tile sets open in tabs beside them. A zoom bar sits in the scene
  view's corner (Ctrl/⌘ + `=`, `-`, `0`).
- **Right dock**: the **Inspector** for the selected node, and **Signals**.
  Rest the pointer on a property to read what it does.
- **Bottom dock**: **Output**, **Console**, **Shell** and **Profiler**.
- **Status bar**: the last message, and what is selected.

Drag a dock's edge to resize it. Ctrl/⌘ + B hides the left dock, Ctrl/⌘ +
Alt + B the right one, Ctrl/⌘ + J the bottom one, and Ctrl/⌘ + Shift + F
leaves only the scene. **View > Reset Layout** puts them back.

**Add Node** (A, or the ⊕ button) opens a search dialog: type part of a
name, or browse the built-in nodes by group, then the game's own.

**Edit > Settings…** (Ctrl/⌘ + ,) holds the editor's own settings: the
theme (Ember Dark or Ember Light), the accent colour, what Play does by
default, and **Put back the defaults**.

## Games and files

**File > New Game…** makes a project folder from a template, **Empty** or
**Platformer**. **File > Project Settings…** sets its name, window, first
scene and input map: "+ Key" and "+ Pad" bind the next key, button or
stick you press. Every setting says what it does under its name.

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
  snaps. Arrows nudge by one pixel. G shows the grid, F frames the
  selection.
- **Properties**: edit a field in the inspector and press Enter. A value
  that does not fit its type is refused, with a message.
- **Scripts**: attach one in the inspector; its `export` values appear as
  fields.
- **Groups and signals** have their own sections: connect a node's signal
  to a script's function without writing the connection by hand.
- **Looks**: a node that draws has a **material** (a built-in shader, or
  your own `.eshader` file, whose parameters become fields), and
  `Light2D`, `Darkness2D` and `ScreenEffect` are nodes like the others.
- **Process mode**, in the Node section: whether a node pauses with the
  game, always runs, or is off. The eye or pause toggle in the tree does
  the same in one click.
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

**F5** plays the game from its first scene in the **Game** tab, **Shift +
F5** in a window of its own, **F6** the open scene. The Play button's ▾
chooses which one F5 does. F5 again stops; Ctrl/⌘ + R restarts, F7
pauses, F8 steps one frame. Play runs on a copy, so the scene and the
undo history stay as they were, and you can keep editing while it runs.

- **Output** shows what scripts print and their errors. **Open** goes to
  the line.
- **Console**: type Luau and it runs inside the running game
  (`tree.find("Player").position`), or in the scene while nothing plays.
  Tab completes names.
- **Live inspector**: while the game runs, the docks show its tree and
  live values. Change a value to try it; **Keep** writes it to the scene.
  **Pick**, over the game view, selects the node you click.
- **Profiler**: the last five seconds of frames, and which scripts and
  nodes took the time.
- Save a script while playing and the running game takes the new code; its
  nodes keep their values. Textures and sounds reload too.
- A played project uses the game's real save folder.
- A script that runs for 5 seconds without stopping is stopped, with an
  error.

![Afterglow playing inside the editor](media/editor-play.png)

## The Shell

**Run > Shell** opens your own shell in the bottom dock, in the game's
folder: run `git`, `cargo` or `make` without leaving the editor. Several
shells open as tabs. Only you type there; scripts and the bridge cannot.

## The editor from scripts and tools

The editor also works with no window. An `editor` table in Luau opens,
edits and saves scenes, each call one undo step:

```sh
cargo run -p ember-editor -- run games/my-game tools/build.luau
cargo run -p ember-editor -- check games/my-game     # what is wrong in its files
cargo run -p ember-editor -- classes --json          # every node class and property
cargo run -p ember-editor -- render games/my-game -o shot.png
cargo run -p ember-editor -- export games/my-game --web
```

**Run > Editor Bridge (MCP)** lets an MCP client on this machine (an AI
assistant, for example) work in the open window: see the tree, change
nodes, take pictures, play. It is off until you turn it on, takes a token
shown on screen, and offers no shell.

## Export

**File > Export for Desktop** and **Export for Web** write to the game's
`export/` folder. They copy players built beforehand, found next to the
editor, so build them once and start that editor:

```sh
make export-players
target/release/ember-editor
```

A desktop export is for the system it was made on. The guides walk through
both, from the first export to an itch.io page:
[guides/export-desktop.md](guides/export-desktop.md) and
[guides/export-web.md](guides/export-web.md).

## Saving

**Ctrl+S** (⌘S on macOS) saves in place, and `git diff` shows exactly what
changed. Closing with unsaved changes asks first.

## Shortcuts

| Key | Does |
|---|---|
| Ctrl/⌘ + Shift + N, Ctrl/⌘ + Shift + O | New Game, Open Game |
| Ctrl/⌘ + O | Open a scene |
| Ctrl/⌘ + S | Save |
| Ctrl/⌘ + , | Editor Settings |
| Ctrl/⌘ + Z, Ctrl/⌘ + Shift + Z | Undo, Redo |
| Ctrl/⌘ + C, V, D | Copy, Paste, Duplicate |
| A / F2 / Del | Add Node / Rename / Delete |
| Ctrl/⌘ + `=` / `-` / `0` | Zoom in / Zoom out / Fit the screen |
| Ctrl/⌘ + B, Ctrl/⌘ + Alt + B, Ctrl/⌘ + J | Hide or show the left, right, bottom dock |
| W / E / R | Move / Rotate / Scale |
| G / F | Show the grid / Frame the selection |
| B / E / I | Paint / Erase / Pick, with a `TileMap` selected |
| F5 / Shift + F5 / F6 | Play / Play in a window / Play this scene |
| Ctrl/⌘ + R, F7, F8 | Restart, Pause, Step one frame |
| Esc | Close a menu or a dialog, cancel a drag, leave a tool |
| Ctrl/⌘ + Q | Quit |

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
