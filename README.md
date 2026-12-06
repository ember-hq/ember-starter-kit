# Ember

[![CI](https://github.com/ember-hq/ember-starter-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/ember-hq/ember-starter-kit/actions/workflows/ci.yml)

A 2D game engine in Rust, with a node tree, typed signals and a scene
editor. Games run natively (macOS, Linux, Windows) and in the browser.

This starter kit holds the engine and **Moon Gate**, a sliding puzzle I
made with it: 25 levels built in the editor, with art and sound made in
code.

![Moon Gate: the spirit slides across an ink-wash courtyard](docs/media/moon-gate.gif)

**[▶ Play Moon Gate in your browser](https://ember-hq.github.io/ember-starter-kit/)**

## Quick start

You need Rust (stable, edition 2024: `rustup update`). On Linux, also
`libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev`.

```sh
git clone https://github.com/ember-hq/ember-starter-kit
cd ember-starter-kit
cargo run -p moon-gate          # play: arrows or WASD, Z undo, R restart
make edit                       # open level 1-01 in the editor, F5 plays it
make web && make web-serve      # the browser build, on http://localhost:8000
make ci                         # format, clippy, architecture gates, tests
```

`make` alone lists every target. [docs/getting-started.md](docs/getting-started.md)
walks through running, editing a level and starting a game of your own.

![The editor with a Moon Gate level open](docs/media/editor.png)

## What a game looks like

A game is a tree of nodes. A node is a Rust struct; the derive writes its
name and exported properties, and you write only the behaviour it needs.
A child that has news emits a signal, and whoever cares connects to it.

```rust
use ember::prelude::*;

/// A signal is any plain type.
struct Scored;

#[derive(Node)]
#[class_name = "Ball"]
struct Ball {
    name: String,
    #[export]
    speed: f32,
    x: f32,
}

impl Node for Ball {
    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.x += self.speed * dt;
        if self.x > 320.0 {
            self.x = 0.0;
            ctx.emit(Scored);
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        ctx.render().draw_circle(Vec2::new(self.x, 120.0), 8.0, Color::WHITE);
    }
}

#[derive(Node)]
#[class_name = "Court"]
struct Court {
    name: String,
    points: u32,
}

impl Node for Court {}

fn main() {
    let mut tree = NodeTree::with_root(Court { name: "Court".into(), points: 0 });
    let court = tree.root().unwrap();
    let ball = tree.insert(Ball { name: "Ball".into(), speed: 160.0, x: 0.0 });
    tree.attach(ball, court).unwrap();

    // Call down, signal up: the court listens to its child.
    tree.connect(court, |ctx: &mut NodeContext, _: &Scored| {
        let id = ctx.current_id();
        if let Some(court) = ctx.tree().get_as_mut::<Court>(id) {
            court.points += 1;
        }
    });

    let game = SceneLoop::new(
        tree,
        MacroquadRenderer::new(),
        MacroquadAudio::new(),
        Rect::new(0.0, 0.0, 320.0, 240.0),
    );
    run_window("Ball", 320, 240, game);
}
```

Trees are usually not built in code but saved as `.escene` files and
edited in the editor; Moon Gate's levels are. The same game runs on mock
servers in tests, with no window: every Moon Gate level is played to a win
in its test suite.

## What's inside

The engine crates sit in layers; each depends only on the layers below it
(`make layers` checks it), and only the two backend crates know about
macroquad (`make macroquad`).

| Layer | Crate | What it does |
|---|---|---|
| 1 Core | `ember-core` | Math, colour, time, `Object`, `ClassDB`, variants |
| 1 Core | `ember-macros` | `#[derive(Node)]` with `#[export]` fields |
| 1 Core | `ember-stdlib` | Game bricks: tweens, storage, grids, text, effects |
| 2 Servers | `ember-servers` | `RenderingServer`, `AudioServer`, `PhysicsServer`, cameras, mocks |
| 2 Servers | `ember-input` | The `Input` frame snapshot and action maps (keys, gamepad, mouse, touch, swipes) |
| 2 Backend | `ember-render-macroquad`, `ember-audio-macroquad` | The window, drawing and sound, through macroquad |
| 3 Scene | `ember-scene` | `NodeTree`, signals, groups, `.escene` scenes, `TileMap`, `AnimatedSprite`, scene changes, `SceneLoop` |
| 3 Scene | `ember-ui` | UI nodes: buttons, labels, text fields, containers, scrolling |
| 3 Scene | `ember-assets` | `AssetServer`: textures, fonts, sounds, scenes, hot reload |
| 4 Main | `ember` | The facade a game depends on: `use ember::prelude::*` |
| 4 Main | `ember-editor` | The scene editor: tree, inspector, tile brush, Play / Stop, undo, lossless save |

[DESIGN.md](DESIGN.md) explains how it fits together and why.
[games/moon-gate/DESIGN.md](games/moon-gate/DESIGN.md) is the game's own
design.

## Status

Ember is at **0.2**, before 1.0: the API changes with each minor version,
and nothing is on crates.io yet (depend on it by path or `git`). I built
it by porting a set of small games of my own onto it, then designing Moon
Gate for it.

Next, in 0.3: a transform hierarchy, a library of built-in nodes, games as
project folders run by a prebuilt player, Lua scripts on nodes, and an
editor that can make a whole game.

## Docs

- [Getting started](docs/getting-started.md): run, edit a level, start your own game
- [DESIGN.md](DESIGN.md): the engine's design
- [Scene format](docs/scene-format.md): `.escene`, `.etileset`, `.esprites`
- [The editor](docs/editor.md): docks, tile brush, instances, Play / Stop, shortcuts
- [Web build](docs/web-build.md): building and shipping a game for the browser
- [Design decisions](docs/decisions.md): the ADRs the code comments cite
- [CHANGELOG.md](CHANGELOG.md) · [CONTRIBUTING.md](CONTRIBUTING.md)

## Licence

The code is licensed under either of [Apache License 2.0](LICENSE-APACHE)
or [MIT](LICENSE-MIT), at your option. The editor's font, Noto Sans, is
under the [SIL Open Font License](crates/ember-editor/assets/OFL.txt).
