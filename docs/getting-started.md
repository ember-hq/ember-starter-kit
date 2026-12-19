# Getting started

From a fresh clone to a game of your own.

## 1. Install

- **Rust**, stable, recent enough for edition 2024: install from
  [rustup.rs](https://rustup.rs), or `rustup update`.
- **Linux only**: the libraries macroquad links against, and udev for gamepads.
  ```sh
  sudo apt install libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev libudev-dev
  ```
- **For the web build**: `make setup` adds the `wasm32-unknown-unknown`
  target (and clippy and rustfmt). `wasm-opt` from
  [binaryen](https://github.com/WebAssembly/binaryen) is optional; it makes
  the `.wasm` file smaller.

## 2. Make a game in the editor

```sh
git clone https://github.com/ember-hq/ember-starter-kit
cd ember-starter-kit
make start
```

1. Choose **New Game…**, give it a name and a place on your disk, and pick
   the **Platformer** template. The editor makes the folder and opens it.
2. Press **F5** to play: arrows run, Space jumps. **F5** again stops.
3. Select the `Player` node. The inspector shows its script and the
   script's `export` values; change `jump` and play again.
4. Open `scripts/player.luau` from the **Project** tab. Save while the game
   is playing and the running game takes the new code.
5. **File > Project Settings…** holds the name, the window and the keys.

The game is a plain folder. Play it without the editor:

```sh
make player PROJECT=/path/to/my-game
```

[The Luau API](../crates/ember-script/API.md) lists what scripts can call,
and [editor.md](editor.md) goes through the rest of the editor, with export.

## 3. Play the two games

```sh
make afterglow
```

Afterglow is a project folder like the one you just made, only bigger.
`make edit-afterglow` opens it in the editor. F1 opens its dev panel and B,
in the hearth, its bench; see
[its README](../games/afterglow/README.md).

Moon Gate is written in Rust:

```sh
cargo run -p moon-gate
```

Arrows or WASD slide the spirit, Z undoes, R restarts, Enter goes on after
a win, M mutes, Escape goes back. Light every lantern, then slide into the
moon gate. Progress is saved in `progress.ron` next to where you ran it.

The smallest Ember programs are in `crates/ember/examples/`:

```sh
make example    # hello_scene: a square you move with the arrows
make ui-demo    # buttons, labels, containers
```

## 4. Edit a Moon Gate level

```sh
make edit
```

opens level 1-01 in the editor. Select the `Board` node and paint walls
with the brush (B, then drag), or select a lantern and change its
`position` in the inspector. Press **F5** to play the level in the preview,
F5 again to stop, and **Ctrl+S** (⌘S) to save. Then:

```sh
git diff games/moon-gate/scenes/levels/1-01.escene
cargo run -p moon-gate
```

The diff shows exactly the rows or the property you changed, and the game
plays the saved level. Another level:
`make edit GAME_SCENE=games/moon-gate/scenes/levels/2-01.escene`.

Moon Gate's tests check that every level can be won in exactly its `par`
moves, so after a change to a board, `cargo test -p moon-gate` tells you
whether the par still holds. The editor is described in
[editor.md](editor.md).

## 5. Run the checks

```sh
make ci         # rustfmt check, clippy with warnings as errors, the gates, every test
make test-game  # Moon Gate's tests only
```

Everything runs headless: the games and the editor are tested on mock
servers, with no window.

## 6. Start a game in Rust

Write nodes in Rust when you want the compiler's checks, or a game whose
logic is not a script. It uses the same tree, scenes and editor.

Every folder in `games/` is part of the workspace. Make one:

```sh
mkdir -p games/my-game/src
```

`games/my-game/Cargo.toml`:

```toml
[package]
name = "my-game"
version = "0.1.0"
edition.workspace = true
publish = false

[dependencies]
ember.workspace = true
```

`games/my-game/src/main.rs`:

```rust
use ember::prelude::*;

#[derive(Node)]
#[class_name = "Player"]
struct Player {
    name: String,
    #[export]
    position: Vec2,
}

impl Node for Player {
    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        let input = ctx.input();
        let mut dir = Vec2::ZERO;
        if input.is_key_down(Key::Left) {
            dir.x -= 1.0;
        }
        if input.is_key_down(Key::Right) {
            dir.x += 1.0;
        }
        if input.is_key_down(Key::Up) {
            dir.y -= 1.0;
        }
        if input.is_key_down(Key::Down) {
            dir.y += 1.0;
        }
        self.position += dir.normalize_or_zero() * 200.0 * dt;
    }

    fn draw(&self, ctx: &mut DrawContext) {
        ctx.render().draw_circle(self.position, 16.0, Color::rgb(1.0, 0.6, 0.2));
    }
}

fn main() {
    let tree = NodeTree::with_root(Player {
        name: "Player".into(),
        position: Vec2::new(320.0, 240.0),
    });
    let game = SceneLoop::new(
        tree,
        MacroquadRenderer::new(),
        MacroquadAudio::new(),
        Rect::new(0.0, 0.0, 640.0, 480.0),
    );
    run_window("My Game", 640, 480, game);
}
```

```sh
cargo run -p my-game      # or: make run GAME=my-game
```

From there, Moon Gate shows the next steps, file by file:

| You want | Look at |
|---|---|
| The window, the first scene and the input, in one file | `games/moon-gate/game.eproject`, run by `scene::run()` |
| Keys, swipes and gamepad through named actions | `games/moon-gate/actions.ron`, `scene::action_map()` |
| Levels as `.escene` files | `games/moon-gate/scenes/`, `scene::classes()` |
| A fixed canvas that scales to any window | `virtual_resolution` in `game.eproject` |
| Menus and scene changes | `src/menu.rs`, `ctx.change_scene_with` |
| Saved progress | `src/progress.rs`: a persistent node and `ember::assets::storage` |
| Tweens and animation | `src/anim.rs` |
| Sounds made in code | `src/sound.rs` |
| Tests on mock servers | `games/moon-gate/tests/scene.rs` |
| Editing your scenes | `examples/edit.rs`, and [editor.md](editor.md) |
| A browser build | `web/index.html`, `tools/build-web.sh`, and [web-build.md](web-build.md) |

[DESIGN.md](../DESIGN.md) explains the model behind all of it: the tree,
signals, servers, scenes.

## Using Ember outside this repository

Ember is not on crates.io yet. To use it from another project, depend on
this repository with `git`, pinned to a release:

```toml
[dependencies]
ember = { git = "https://github.com/ember-hq/ember-starter-kit", tag = "v0.4.0" }
```

Expect API changes between minor versions before 1.0; the
[changelog](../CHANGELOG.md) lists them.
