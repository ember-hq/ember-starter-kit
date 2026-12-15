# Moon Gate: design

A small paper-lantern spirit crosses ink-wash courtyards at night. **Every
move slides** the spirit until something stops it. Light every lantern in
the courtyard to open the moon gate, then slide through it. Short
handmade levels, solved in a few moves, with undo and restart always one
key away.

I designed Moon Gate for Ember, as its showcase: it uses tile maps, nested
scenes, an input action map, tweens, scene changes, a persistent node and
saves, and every level was made in the editor.

## The loop

1. Pick a level on the level select (chapters, stars so far).
2. Swipe or press a direction: the spirit slides to the next obstacle.
3. Lanterns next to the spirit light up; the gate opens once all are lit.
4. Solve in **par** moves for a star. Undo and restart freely.
5. Next level. Each chapter adds one new piece.

## Rules

The rules are pure functions over a `Level` (the static board) and a
`State` (the spirit, lit lanterns, stones, torn bridges, won), in
`src/rules.rs`.

1. **Slide.** A move slides the spirit cell by cell until the next cell
   blocks: a wall, a lantern, a hole, the board's edge, or a closed gate.
2. **Lanterns** light when the spirit is orthogonally next to them: at the
   start, and on every cell it passes during a slide, not only where it
   stops. They stay lit.
3. **Gate.** Opens once every lantern is lit. Sliding into the open gate
   wins, even in the same slide that lit the last lantern.
4. **Stone.** Sliding into a stone pushes it one cell if that cell is
   plain, empty floor; the spirit stops where it is. Otherwise the spirit
   just stops.
5. **Ink pool.** Entering a pool sends the spirit out of its twin, and the
   slide goes on in the same direction. A slide that would loop forever is
   refused.
6. **Paper bridge.** Floor that tears into a hole once the spirit has
   crossed it.
7. A move that changes nothing is refused and not counted.

| Piece | Char | Rule |
|---|---|---|
| floor | `.` | the spirit slides over it |
| wall | `#` | blocks; so does the board's edge |
| spirit | `@` | starts here |
| lantern | `L` | blocks; lights when the spirit is next to it |
| moon gate | `G` | blocks until every lantern is lit; sliding in wins |
| stone | `o` | pushed one cell by a slide into it |
| ink pool | `1`–`9` | entering one sends you out of its twin |
| paper bridge | `=` | crossed once, then a hole |
| hole | `x` | blocks |

Every move returns its events in order (step, teleport, push, lit, tore,
gate opened, won), and the view animates them. `Game` keeps the undo
stack, the move count and whether the level is still within par.

**Choices I made:**

| Question | Choice | Why |
|---|---|---|
| When does a lantern light? | Whenever the spirit is next to it, mid-slide too | One rule covers the start, the slide and the stop. |
| Does a push move the spirit? | No: the stone moves one cell, the spirit stays | A push is a short, readable beat; pushing again moves the stone again. |
| Loops through pools | A repeated (cell, lit, torn) during a slide refuses the move | Lit lanterns and torn bridges only grow, so a repeat is a true loop. |
| Restart | Clears the undo history | The simplest rule to explain. |
| Star | Won in par moves or fewer | Par is the solver's optimum, so a star is a perfect solve. |
| Unlocking | A level opens when one of the two before it is solved | One stuck level never blocks the game; the order still guides. |

## Chapters and levels

Three chapters, 25 levels. Each chapter adds one piece:

| Chapter | New piece | Levels (par) |
|---|---|---|
| 1, Courtyard | walls, lanterns, the gate | First Light (3), Two Lanterns (5), Four Wicks (6), Night Walk (7), Narrow Hall (8), Lantern Maze (9), Paper Corridor (10), Moonlit Court (11) |
| 2, Garden | stones | Heavy Stone (8), Rock Garden (8), Side Door (8), Scholar's Rock (9), Raked Gravel (9), Mossy Step (10), Bamboo Screen (10), Two Boulders (11), Garden of Stones (13) |
| 3, Pond | ink pools | Ink Pond (4), Twin Pools (8), Still Water (7), Stepping Ink (8), Reed Bank (8), Lotus Wells (9), Two Moons (9), Deep Pond (12) |

**How the levels were made.** A breadth-first solver finds the shortest
solution of any board. Candidate boards came from a random search (at
most 10 × 7 cells, the canvas's limit), kept by par and by how many dead
ends they hold. In chapter 2, only boards where every stone is needed for
par; in chapter 3, only boards where the pools are needed, every pair is
used and the solution warps at least twice. `examples/import_level.rs`
turns a board into its `.escene` through the editor's own commands (tile
brush, Place, inspector, Save). From then on, the `.escene` file is the
level, and the editor is where it changes.

Paper bridges and holes are in the rules and the tile set but no chapter
uses them yet: they are the start of a fourth chapter.

## Levels as scenes

Each level is `scenes/levels/<chapter>-<nn>.escene`:

- the root is a `Courtyard` node, with `title` and `par` as exported
  properties;
- the board is a `TileMap` whose rows are the terrain characters (`#`,
  `.`, `=`, `x`), coloured by `scenes/courtyard.etileset`;
- each piece is an `instance:` of `scenes/pieces/<piece>.escene`, at its
  cell's `position`.

`scene::read_level` rebuilds the ASCII board from a scene, so the rules,
the solver and the tests all work on the same text form. In the game, the
scenes are embedded with `include_str!`; in the editor, they are read from
`scenes/`. `actions.ron` holds the input.

`game.eproject` is the project file: the name, the window, the virtual
resolution, the first scene (`scenes/main.escene`, which holds the
`Title`) and the action map. `scene::run()` hands it to
`ember::ProjectRun` with the game's classes, and adds the persistent
`Progress`, which a scene file cannot hold. The project's files are
embedded too, so the released binaries and the web build read no
folder.

## Look, motion and sound

Everything is made in code; the game loads no image or sound file.

- **Art** (`src/art.rs`): procedural ink wash. Textures are painted pixel
  by pixel with seamless noise: the board's paper flagstones and
  dry-brush ink walls, the spirit's six idle frames, the lantern flame's
  four flicker frames. Shapes are drawn as strokes: the night sky, stars,
  the moon and clouds, far hills and mist, the lacquer lanterns with their
  ribs and halo, the moon gate's ring and lattice, mossy stones, rippling
  pools.
- **Motion** (`src/anim.rs`): the rules move at once, and the pieces follow
  a timeline of delayed tweens built from the move's events. A slide eases
  out, longer for longer slides; a lantern lights as the spirit passes; a
  pushed stone moves where the slide stops; the gate opens; the spirit
  shrinks into pools and into the gate. A new move, undo or restart
  finishes the running motion first: **input never waits for animation**.
- **Sound** (`src/sound.rs`): synthesized as WAV clips at start-up. A brush
  swish for a slide, a thud for a push, a bell for each lantern (on a
  pentatonic scale, one note per lantern), a glide through a pool, a gong
  for the gate, an arpeggio for a win. A skipped motion keeps only its gate
  and win sounds.

The pieces own their `AnimatedSprite` values rather than having sprite
child nodes: a child would not follow a piece moved in the editor until
Ember has a transform hierarchy.

## Menus and progress

- **Title** (`src/menu.rs`): the open moon gate with the idle spirit; Play
  (Continue once a level is solved), Levels, Sound, and Quit on native
  builds; the star and solved counts.
- **Level select**: a row of tiles per chapter, locked, open, solved or
  starred; the selected level's name, par and best count. Arrows, swipes,
  clicks or taps.
- **Escape** goes from a level to the level select, then to the title,
  then quits. After the last level, the level select, to see the stars.
- **Progress** (`src/progress.rs`): a persistent node that survives scene
  changes and saves the best count per level and the sound switch through
  `ember::assets::storage`, on every change (`progress.ron` natively,
  `localStorage` on the web). It also owns the textures and sounds, made
  once.
- The menus are built in code, not in `.escene` files: they hold no layout
  an editor would change. The levels are the editor's work.

## On a phone

On a touch screen, swipes move the spirit (they are bindings in
`actions.ron`), a bar along the bottom edge does undo, restart, levels and
sound, and a tap goes on after a win. The page is the mobile shell
described in [the web build guide](../../docs/web-build.md).

## Tests

`cargo test -p moon-gate` runs about a hundred tests, all headless:

- `src/*`: the level parser, the solver, move timelines, the painted
  textures and the synthesized clips.
- `tests/rules.rs`: one scenario per rule, plus undo, restart and par.
- `tests/levels.rs` and `tests/level_scenes.rs`: every level is solvable in
  exactly its `par`, the solution replays through the game, and each
  chapter's new piece is needed.
- `tests/scene.rs`: the game on mock servers; every level played to a win
  and on to the next; animation never blocks input; each move plays its
  sounds.
- `tests/menu.rs`: progress rules and saving, the title, level and level
  select loop, locked levels, mouse and touch, mute.
- `tests/editor.rs`: every scene opens and saves unchanged in the editor,
  and every level is won in par with F5 there.

## Open questions

- Should stones be pushable onto paper bridges, tearing them, or into
  holes, filling them? A possible idea for a fourth chapter.
- Par is the solver's optimum today. Should early levels have a looser,
  hand-set par?
- Music: none yet; the sounds carry the mood.
