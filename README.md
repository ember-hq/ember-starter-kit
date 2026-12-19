# Ember

[![CI](https://github.com/ember-hq/ember-starter-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/ember-hq/ember-starter-kit/actions/workflows/ci.yml)

A 2D game engine in Rust, with a node tree, typed signals and an editor
that can make a whole game. Write the behaviour in Luau scripts or in
Rust. Games run natively (macOS, Linux, Windows) and in the browser, with
lights, shadows, shaders and gamepads.

This starter kit holds the engine and two games I made with it:

- **Afterglow**, a platformer where copies of your best run earn for you.
  It has no Rust: scenes, Luau scripts, art and sound.
- **Moon Gate**, a sliding puzzle in Rust: 25 levels built in the editor,
  with art and sound made in code.

![Afterglow: the spark runs a course among replays of its best run](docs/media/afterglow.gif)

**[▶ Play Afterglow](https://ember-hq.github.io/ember-starter-kit/afterglow/)** ·
**[▶ Play Moon Gate](https://ember-hq.github.io/ember-starter-kit/)** in your browser

## Quick start

You need Rust (stable, edition 2024: `rustup update`). On Linux, also
`libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev libudev-dev`.

```sh
git clone https://github.com/ember-hq/ember-starter-kit
cd ember-starter-kit
make start                      # the editor: New Game…, then F5 plays it
make demo                       # watch the editor make a game by itself (8 min)
make afterglow                  # play Afterglow
make edit-afterglow             # open it in the editor, F5 plays it
cargo run -p moon-gate          # play Moon Gate: arrows or WASD, Z undo, R restart
make edit                       # open level 1-01 in the editor, F5 plays it
make web && make web-serve      # the browser build, on http://localhost:8000
make ci                         # format, clippy, architecture gates, tests
```

The editor's start screen also offers two demos under **Watch a demo**:
the editor plays itself, with a pointer and captions, from a first scene
(1 minute) to a whole game made from nothing (8 minutes).

`make` alone lists every target. [docs/getting-started.md](docs/getting-started.md)
walks through making a game in the editor, editing a Moon Gate level and
starting a game in Rust.

![The editor with Afterglow's title screen open](docs/media/editor.png)

## Try to break it

Afterglow ships with my own tools open, and I would like to know what you
find:

- **F1** (fn+F1 on a Mac laptop) opens the **dev panel**: warp to any
  course, unlock every move, fly, skip time.
- **B**, in the hearth, opens the **bench**: add afterglows, each a node
  with a script, until the frame rate drops.

![The bench: 1,000 afterglows on one screen](docs/media/afterglow-bench.png)

[games/afterglow/README.md](games/afterglow/README.md) has the keys and how
to report a result.

## What a game looks like

A game is a tree of nodes. There are two ways to give a node behaviour.

**A Luau script.** The game is a project folder: scenes, scripts, art and a
`game.eproject`. The editor makes all of it, and no compiler is needed.

```lua
-- scripts/player.luau, on a KinematicBody2D
export = { speed = 120, jump = 300, gravity = 900 }

function physics_process(self, dt)
  local y = self.velocity.y + self.gravity * dt
  if self:is_on_floor() and input.pressed("jump") then
    y = -self.jump
  end
  self.velocity = vec2(input.axis("left", "right") * self.speed, y)
  self:move_and_slide()
end
```

[The Luau API](crates/ember-script/API.md) lists everything a script can
call.

**Rust.** A node is a struct; the derive writes its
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
| 1 Core | `ember-core` | Math, colour, time, `Object`, `ClassDB`, variants, grids, `.env` config |
| 1 Core | `ember-macros` | `#[derive(Node)]` with `#[export]` fields |
| 2 Servers | `ember-servers` | `RenderingServer`, `AudioServer`, `PhysicsServer`, cameras, mocks; looks, lights and the `.eshader` language |
| 2 Servers | `ember-input` | The `Input` frame snapshot and action maps (keys, gamepad sticks and triggers, mouse, touch, swipes) |
| 2 Backend | `ember-render-macroquad`, `ember-audio-macroquad` | The window, drawing, shaders, gamepads and sound, through macroquad |
| 3 Scene | `ember-scene` | `NodeTree`, signals, groups, `.escene` scenes, the built-in nodes (sprites, cameras, physics bodies, particles, lights…), `SceneLoop`, the profiler |
| 3 Scene | `ember-ui` | UI nodes: buttons, labels, text fields, containers, scrolling |
| 3 Scene | `ember-assets` | `AssetServer`: textures, fonts, sounds, scenes, shaders, hot reload; the save kit |
| 3 Scene | `ember-script` | Luau scripts on nodes: sandboxed, natively and on the web; the console and the editor's Luau API |
| 4 Main | `ember` | The facade a game depends on: `use ember::prelude::*` |
| 4 Main | `ember-editor` | The editor: projects, scenes, scripts, sprites, tiles, Play, export; console, profiler, live inspector, shell, demos; commands with no window |
| 4 Main | `ember-player` | Plays any project folder (`game.eproject`), natively and on the web |

[DESIGN.md](DESIGN.md) explains how it fits together and why.
[games/moon-gate/DESIGN.md](games/moon-gate/DESIGN.md) is Moon Gate's own
design.

## Status

Ember is at **0.4**, before 1.0: the API changes with each minor version,
and nothing is on crates.io yet (depend on it by path or `git`). 0.4 only
adds: a game made with 0.3 runs unchanged. The [changelog](CHANGELOG.md)
lists what is new.

Known limits: one rendering backend (macroquad), 2D only, desktop and the
web (phones come later), an export builds for the system the editor runs
on, and web builds of scripted games need the WASI SDK (`make setup-wasi`,
macOS and Linux).

## Docs

- [Getting started](docs/getting-started.md): make a game in the editor, or in Rust
- [The Luau API](crates/ember-script/API.md): everything a script can call
- [DESIGN.md](DESIGN.md): the engine's design
- [Scene format](docs/scene-format.md): `game.eproject`, `.escene`, `.etileset`, `.esprites`
- [The editor](docs/editor.md): every tab, Play, export, shortcuts
- [Demos](docs/guides/demos.md): the editor's scripted tours, and how to write one
- Exporting a game: [for desktop](docs/guides/export-desktop.md) and [for the web](docs/guides/export-web.md), itch.io included
- [Web build](docs/web-build.md): building and shipping a Rust game for the browser
- [Design decisions](docs/decisions.md): the ADRs the code comments cite
- [Architecture of 0.4](docs/architecture-v0.4.md): what this version added, crate by crate
- [CHANGELOG.md](CHANGELOG.md) · [CONTRIBUTING.md](CONTRIBUTING.md)

## Licence

The code is licensed under either of [Apache License 2.0](LICENSE-APACHE)
or [MIT](LICENSE-MIT), at your option. The editor's font, Noto Sans, is
under the [SIL Open Font License](crates/ember-editor/assets/OFL.txt).
