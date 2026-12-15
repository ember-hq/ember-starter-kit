# Afterglow

You are the last spark of a cold forge. Run a course, gather its embers,
and buy **afterglows**: copies of you that replay your best run and gather
embers on their own, even while you play elsewhere. Three acts, eleven
courses, about two hours.

Afterglow has no Rust. It is a project folder: scenes made of built-in
nodes, Luau scripts, art and sound. I made it to prove Ember 0.3, and it
is here to be played, opened in the editor and taken apart.

![A course: the spark and replays of its best run](../../docs/media/afterglow-course.png)

```sh
make afterglow         # play it
make edit-afterglow    # open it in the editor; F5 plays it
make player-web PROJECT=games/afterglow     # build it for the browser
make player-serve PROJECT=games/afterglow   # then http://localhost:8000
```

## Controls

| Action | Keys | Gamepad |
|---|---|---|
| Move | Left / Right, A / D | D-pad |
| Jump, hold for higher | Space, Z, K | South |
| Enter a door, use the forge | Up, W, E, Enter | D-pad up, West |
| Dash, once bought | X, Left Shift, L | Right bumper, East |
| Blink, once bought | C, Right Shift, J | North, Left bumper |
| Upgrades | Tab, I | Select |
| Menu | Escape, P | Start |
| Back to the hearth | R | in the menu |
| Help | H | in the menu |

## The dev panel: F1

On a Mac laptop, hold **fn** with F1. It opens in any scene where you move
the spark: arrows pick, Left and Right change page, Space runs a command,
F1 closes it.

- **Progress**: every move, every upgrade, more embers, ten minutes of
  income, every door open, the next act.
- **Warp**: any course, the ending, the bench.
- **Spark**: no falls, fly through walls, position and frame rate.
- **Story & screen**: intro, ending, tutorial and story cards again, hide
  the HUD.

The panel changes your real save. "New game" and "clear routes" erase
progress, so they ask for a second press.

![The dev panel over the hearth](../../docs/media/afterglow-dev-panel.png)

## The bench: B in the hearth

It fills one screen with afterglows, each a node with a script, and shows
the frame times.

| Key | Does |
|---|---|
| Up / Down | 50 afterglows more / fewer |
| G | Add 50 a second until the frame rate drops, then show the count; G again stops it early |
| T | Particle trails on / off |
| M | One script per afterglow, or one script for all |
| Escape | Back to the hearth |

Start the ramp with no afterglows: it compares with the frame time at the
start. Play it with `make afterglow`, which is a release build: a debug build is
many times slower and says nothing about the engine.

## Tell me what you find

[Open an issue](https://github.com/ember-hq/ember-starter-kit/issues) with
your system, the course and what you did. For the bench, add the line that
G prints and your graphics card.

Saves are in the system's data folder, under `Ember/saves/afterglow`
(`ember/saves/afterglow` on Linux), and in the browser's storage on the
web.
