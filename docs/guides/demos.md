# Demos: scripted tours of the editor

A demo is a short Luau script that plays the Ember editor by itself, on
its real UI: a pointer glides to each button and clicks it, fields fill
one character at a time, shortcuts show as key chips (`⌘ S`), and
captions say what is going on. It is the same editor a person uses: the
demo's clicks and keys go through the editor's input path, so what you
see is what a person would get.

Use it to show what Ember does (a trailer, a release video, a talk), to
teach a feature, or to check that a whole flow still works: the same
script plays in tests, with no window and at full speed.

The engine ships two. The editor's start screen offers both under
**Watch a demo**, with their length, and Help lists them too; either
plays the demo in a new window.

- [`demos/first-scene.luau`](../../demos/first-scene.luau), about 80
  seconds, on the sample game. It opens a scene, adds a Sprite from the
  Add Node dialog, names it, moves it by typing and by dragging, picks a
  value in a dropdown, runs Luau in the Console and saves.
- [`demos/tour.luau`](../../demos/tour.luau), **the Grand Tour**, about
  eight and a half minutes. It starts on the start screen and makes a small game
  from nothing (see [below](#the-grand-tour)).

## The Grand Tour

The tour makes *Firefly Night*: a firefly that lights its way over a
rippling pond at night, flown with the arrow keys. Its twelve chapters,
each started with a `print("chapter …")` line in the terminal (minutes
at speed 1):

| # | Chapter | From | What it shows |
| --- | --- | --- | --- |
| 1 | A new game | 0:00 | The start screen, New Game: name, Empty template, 640×360, Pixel |
| 2 | The window | 0:29 | The docks; ⌘B hides and shows one; a dock's edge dragged; the zoom bar |
| 3 | Nodes | 1:02 | Add Node and its search, a KinematicBody2D renamed, moved by its gizmo and by typing; a Shape2D under it |
| 4 | The inspector | 1:43 | Dropdowns (Shape, Blend), the colour picker; Add Node from a row's menu; a pond and a meadow sized by typing; a Scene tree row dragged to change the drawing order |
| 5 | Light and water | 3:03 | The water shader from the material list and its parameters, a Tween whose property comes from its target list, Process mode, a Darkness2D, a Light2D, a Particles2D, a Label2D above the dark |
| 6 | A script | 5:01 | A new script attached, typed in the script view (the editor indents it) and saved |
| 7 | The input map | 5:38 | Project Settings: the General page, four actions bound to the arrow keys |
| 8 | Play | 6:07 | Play in the editor, the arrow keys, the Console in the game (`tree.find`, `speed()`), the live inspector and Keep, the Profiler |
| 9 | The Shell | 7:20 | `ls` and `cat actions.ron` in the game's folder (only if you agree) |
| 10 | Export | 7:33 | File › Export for Desktop and for Web, shown and explained |
| 11 | Editor settings | 7:44 | Ember Light, an accent, Put back the defaults, the default layout |
| 12 | Save | 8:08 | ⌘S and a last caption; it ends at 8:24 |

Steps the viewer has seen once (the pond's and the meadow's values, the
title's, three of the four actions) go twice as fast, through a
`quickly` helper; the captions above them keep their reading time.

Play it from the start screen, as it is meant to start:

```sh
make demo DEMO=demos/tour.luau DEMO_GAME=          # a window
make demo-record DEMO=demos/tour.luau DEMO_GAME=   # target/demo/tour.mp4
ember-editor demo demos/tour.luau --check          # no window, about 10 s
```

In the starter kit, plain `make demo` plays the tour from the start
screen. Given a game (in the engine's repository, `make demo
DEMO=demos/tour.luau` opens the sample game),
it opens New Game from the File menu instead. Help › "Demo: Make a Game
from Nothing" plays it in a new window, on the start screen. The game it
makes stays in the demo's work folder: it is a normal game you can keep
working on.

A few things to know:

- **The Shell chapter** asks first: the dialog lists `ls` and
  `cat actions.ron`. Your shell's own prompt shows on screen (your user
  and computer names, if your prompt has them): mind that before you
  record a video to share. Skipped, the tour goes on.
- **Export** is shown, not run: an export needs the prebuilt players
  (`make export-players`), and the tour should play on any checkout.
- **Play** runs in the editor's own view, so the recording has it; Play
  in a Window would open another window the recording does not see.
- **Pictures**: a new game has none, so the tour draws with Shape2D,
  lights and particles, and skips picking a texture from the Project tab
  (the first demo does that with the Console).

To change it, edit `demos/tour.luau` and play it with `--check` until it
gets to its end, then once in a window. `crates/ember-editor/tests/demo.rs`
plays it too (`the_tour_makes_firefly_night_from_the_start_screen`) and
checks the game it saved: the nodes and their values, the script, the
input map and the value kept from Play. A step that changes what the
game holds needs the test changed with it. The helpers at the top of
the script (`add_node`, `pick`, `rename`, `set`, `choose`, `reveal`)
keep each chapter short; `reveal` scrolls the inspector until a row
shows, so a step does not depend on how tall the window is.

## Play one

From the `ember-engine` folder:

```sh
make demo                                     # the sample demo in a window (the kit: the tour)
make demo DEMO=demos/my-tour.luau DEMO_GAME=~/my-game
make demo DEMO=demos/my-tour.luau DEMO_GAME=       # no game: starts on the start screen
make demo ARGS="--speed 1.5 --theme light"
```

Or with the editor itself:

```sh
ember-editor demo <script.luau> [<game folder>] [--speed X] [--theme dark|light]
                  [--window max|editor|WxH] [--work <folder>] [--record <folder>]
                  [--check]
```

A demo's window opens as large as the screen allows: below the menu bar
and beside the Dock, not fullscreen. That works on macOS; on Windows and
Linux the window keeps the editor's own size (1100×700), as the window
library cannot read the screen's size there. `--window editor` keeps that
size on macOS too, so a recording is the same size on every screen, and
`--window 1280x800` asks for a size.

In the editor, **Help** lists the built-in demos: each opens in a new
window, on a fresh copy of the sample game (or on the start screen, for
the tour), and leaves your window as it is.

While a demo plays:

| Key | Does |
| --- | --- |
| Space | Pauses and resumes |
| Escape | Stops the demo |
| `+` and `-` | Faster and slower |

At speed 1 a demo goes at a pace a first-time viewer can follow: each
caption stays until it has been read, the pointer glides calmly and rests
on what it clicks, text is typed about ten characters a second, and the
result of each step shows for a moment before the next. `--speed 2` (or
`+` while it plays) halves every wait.

The pointer and keyboard are the demo's while it plays. When it ends, a
caption says so and the editor is yours: the game it made is a normal
game you can keep working on. If a step fails, the caption shows the
error until you click or press a key.

### The game it plays on

The demo never changes a game you have. It works in a **work folder**: a
new folder in the system's temp folder, or the one `--work` names (empty
or new). The game given on the command line is copied there first, and
New Game creates its games there. The editor's settings and recent list
for the run live there too, so a demo starts the same on every machine
and leaves your own settings alone.

### Record a video

```sh
make demo-record                              # target/demo/first-scene.mp4 (the kit: tour.mp4)
make demo-record DEMO=demos/my-tour.luau DEMO_GAME=~/my-game
```

Every frame is saved at 30 frames a second, however fast the machine
draws. With `ffmpeg` on the `PATH` the frames go straight into an H.264
mp4 in `target/demo/`; without it, the demo says so and keeps numbered
PNG files in `target/demo/<name>-frames/` (with the ffmpeg command that
makes the video later). PNG frames of a Retina window take about 0.6 GB
a minute at the editor's own size, three times that maximised: add
`ARGS="--window editor"` for smaller frames, the same size on every
screen. The recording starts once the window has taken its size, so
every frame is the same size. The window closes when the demo ends. On
macOS, `brew install ffmpeg` installs it.

### In tests

```sh
ember-editor demo demos/my-tour.luau ~/my-game --check
```

`--check` plays with no window, at full speed, and skips Shell steps. It
exits 0 when the demo reaches its end, and 1 with the line that failed.
Rust tests can do the same with `ember_editor::demo::headless` and
`run_headless` (see `crates/ember-editor/tests/demo.rs`, which plays the
sample demo and checks the scene it saved).

## Write one

A demo is a list of steps. Each step waits for its target to show (up to
3 seconds, `demo.timeout` changes it), moves there like a person would,
and acts:

```lua
demo.say("Let's add a node.")
demo.click({ tooltip = "Add a node" })
demo.type("Sprite")
demo.key("enter")
demo.say("Now a name.")
demo.click({ tooltip = "The node's name" })
demo.key("cmd+a")
demo.type("Hero")
demo.key("enter")
demo.key("cmd+s")
```

Start with `demo.dump()`: it prints every target on screen, with the text
or tooltip that names it, its kind (`text` or `tooltip`), the region it
is in and where. Run the script with `--check` while you write it:

```sh
ember-editor demo draft.luau ~/my-game --check
```

```text
"Add a node under the selected one (⌘A)." (tooltip, top bar) at 598,8 (28×28)
"Inspector" (text, right dock) at 817,52 (70×13)
"Position" (text, right dock) at 812,195 (58×12)
```

When a step fails, the demo stops with the script's line and what it saw
instead:

```text
draft.luau:2: no control shows "Add Nod" (text or tooltip) on screen now.
Closest: "Add a node under the selected one (⌘A)." (tooltip, top bar) …
```

```text
draft.luau:3: "Scene" matches 2 places, in reading order: 1 "Scene" (text, left dock)
at 26,52, 2 "Scene" (text, scene view) at 276,52. Add `index = …` (its number here)
or `within = "…"` (a region: top bar, status bar, left dock, …) to pick one
```

### Targets

A target names one control by what a person sees: its text or its
tooltip. Only what is visible counts (nothing behind a dialog, nothing
scrolled away), and an exact match wins over a close one.

| Target | Points at |
| --- | --- |
| `"Play"` | A visible text or a tooltip reading `Play` |
| `{ text = "main.escene" }` | A visible text only (a label, a button's title, a row) |
| `{ tooltip = "Add a node" }` | A control by its tooltip: the toolbar's icon buttons have no text |
| `{ tab = "Console" }` | A tab of a dock, a dialog or the bottom strip |
| `{ row = "Position" }` | An inspector row's label (drag it to scrub the value) |
| `{ row = "Position", field = 2 }` | The row's second field (Y); a dropdown row's `field = 1` is its button |
| `{ node = "Firefly" }` | A node of the open scene, in the scene view: its move gizmo's square while it is selected (drag it to move the node), else its origin. `"Firefly/Glow"` names a child; `fx`/`fy` point into the box it covers |
| `{ within = "dialog" }` | The middle of a region |

Names match loosely, so a demo survives small changes to the UI: case is
ignored, and so are a trailing `…`, `:` and a tooltip's shortcut
(`"Save the scene"` finds "Save the scene (⌘S)."). A name may also be
the start of a longer text, a whole word of it (three letters or more),
or its words in order (`"Add node"` finds "Add a node under the selected
one"). `exact = true` turns that off.

When several controls match equally well, the demo stops and lists them,
with one exception each way a person would not hesitate: the words in
the field being typed in never count (after `demo.type("Sprite")`,
`"Sprite"` is the result, not the search box), and inside one region a
text in a much smaller control wins (a row of the Add Node list over the
title of the description beside it). Otherwise, add `within` or `index`.

Keys that narrow or move the point:

| Key | Means |
| --- | --- |
| `within = "…"` | Only inside a region, or inside the panel holding a text (`within = "Inspector"`). `in = "…"` is the same (`["in"]`: `in` is a Luau word) |
| `index = n` | The n-th match in reading order (top to bottom, left to right) |
| `exact = true` | Only the exact text |
| `fx = 0.1, fy = 0.5` | Where in the control, as a fraction of its size (default: the middle) |
| `dx = 4, dy = -2` | Points from there |

Regions: `top bar`, `status bar`, `left dock`, `right dock`, `scene view`,
`bottom dock`, `bottom strip`, `zoom bar`, `tool strip`, `dialog`, and
`list` while a dropdown's list is open. `demo.dump()` prints the regions
on screen first.

### Every call

Every call waits for what it needs and raises an error naming its line
when it cannot go on; the demo stops there.

| Call | Does |
| --- | --- |
| `demo.say(text, seconds?)` | Shows a caption, and the next steps play under it. It stays until the next `say`, which waits until this one has been read (0.4 s a word and 1.5 s, at least 2.5 s); `demo.say()` hides it. With `seconds`, also waits that long first |
| `demo.wait(seconds)` | Waits, the editor running as usual |
| `demo.speed(factor)` | Plays faster (2) or slower (0.5) from here on. The viewer's `+` and `-` multiply it |
| `demo.timeout(seconds)` | How long a step waits for its target before the demo stops (default 3) |
| `demo.click(target, mods?)` | Glides the pointer to `target` and clicks it. `mods` holds keys down meanwhile: `"cmd"`, `"shift"`, `"alt"`, joined with `+` |
| `demo.double_click(target, mods?)` | As `click`, twice quickly |
| `demo.right_click(target, mods?)` | As `click`, with the right button |
| `demo.hover(target, seconds?)` | Glides to `target` and rests there (default 1.2 s: a tooltip shows) |
| `demo.drag(from, to, mods?)` | Presses on `from`, moves to `to` and lets go. `to` is a target, or `{ dx = 80, dy = 0 }` from where the drag started. `"cmd"` scrubs a value in big steps, `"shift"` in fine ones |
| `demo.scroll(target, notches)` | Turns the wheel over `target`: positive scrolls down, negative up |
| `demo.type(text)` | Types into the focused field, one character at a time. `\n` presses Enter, `\t` Tab and `\b` Backspace, as a person would: the script view indents a new line itself, and `\b` takes a level back before an `end`. Never into the Shell |
| `demo.key(chord, seconds?)` | Presses a key or shortcut: `"enter"`, `"escape"`, `"tab"`, `"cmd+s"`, `"shift+f5"`. `cmd` is Cmd on macOS and Ctrl elsewhere. Shown as a key chip. With `seconds`, holds it down that long: a player walks in the game (held in game time, even with `--check`) |
| `demo.shell(command)` | Types `command` and Enter in the Shell (see below) |
| `demo.find(target)` | Where `target` is now, or `nil`: `{ text, kind, x, y, w, h, within, count }`. Does not wait |
| `demo.wait_for(target, seconds?)` | Waits until `target` shows (default 5 s) |
| `demo.wait_gone(target, seconds?)` | Waits until `target` no longer shows (default 5 s): a dialog closed |
| `demo.dump(within?)` | Prints every target on screen, or inside `within` |

`print` writes to the terminal that started the demo. The script is
ordinary sandboxed Luau (`math`, `string`, `table`, `vector`), so a demo
can use variables, loops and functions; `demo.find` lets it branch on
what shows.

### Tips for a good demo

- **Caption, then act.** `demo.say("…")` before a group of steps
  explains them while they play. One idea a caption, 15 words at most:
  split a longer one in two. The player keeps each caption up until it
  has been read, so a short step under a long caption waits for it.
- **Let the change show.** After a dialog opens, a node is added or a
  value changes, the player waits about a second before it moves on; a
  big moment (the game starting, a light turning on) is worth a
  `demo.wait(2)` more.
- **Prefer what a person reads.** A tooltip or a label is steadier than
  a position, and reads well in the script.
- **Wait for things, not for time.** `demo.wait_for` and `demo.wait_gone`
  after a dialog opens or closes keep a demo right on a slow machine.
- **Keep it short.** A minute or two holds attention; the Grand Tour is
  the long one.
- **Check both themes.** `--theme light` plays the same demo in Ember
  Light.

## Safety

A demo drives a real editor on your computer, so it is held to a few
rules (ADR-style note: [why](#why-these-rules)).

- **Only your own clicks start a demo**: the `ember-editor demo` command
  and the Help menu. The editor bridge (MCP) has no way to start one, and
  the editor's Luau (scripts, the Console) has no `demo` table.
- **The Shell is yours.** It runs commands as you, so a demo never types
  there with `demo.type`; only `demo.shell("…")` does, with a plain
  string written in the script. Before the demo starts, the editor reads
  the script and shows every command it will type, in a dialog. **Type
  Them** lets them run; **Skip Shell Steps** (or Escape) plays the rest
  of the demo and shows a caption where each would have been. A command
  built at run time (a variable, `..`, a function's result) is refused
  before the demo starts, so the list you agree to is the whole list.
  `--check` and tests always skip them.
- **Your games stay as they are.** The demo writes only in its work
  folder: a copy of the game you gave, and games New Game creates there.
- **Sandboxed Luau.** A demo script cannot read or write files, start
  programs or reach the network: it has the `demo` table and the safe
  standard libraries. A step that runs longer than 10 seconds without
  yielding stops the demo.

### Why these rules

The demo tool injects input into a live editor, and that editor holds a
terminal. A script that could type into it would be a script that runs
commands on the viewer's machine, so the Shell is handled as a
permission, not as a text field: commands are declared as literals,
listed before anything happens, and need a yes. Reading them from the
script's text (not from a run) makes the list complete, which a dry run
could not promise for a script with branches. Keeping the bridge out
means a connected AI client can read and edit a scene, but cannot take
over the pointer and keyboard; a person starts every demo. The work
folder keeps a demo from saving over a game: it is a show, not an edit.
