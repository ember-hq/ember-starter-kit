# The web build

An Ember game builds for the browser (`wasm32-unknown-unknown`) from the
same code as the native one. There is no `wasm-bindgen` and no JavaScript
to write: macroquad's own small JS loader starts the `.wasm` file.

## Build and serve Moon Gate

```sh
make web          # games/moon-gate/dist/web
make web-serve    # http://localhost:8000
```

`dist/web` holds everything the page needs:

| File | What it is |
|---|---|
| `index.html` | The page: a full-window canvas and the loader. From `games/moon-gate/web/index.html`. |
| `moon-gate.wasm` | The game, a release build (made smaller with `wasm-opt -Oz` when it is installed). |
| `mq_js_bundle.js` | macroquad's JS loader, for the exact macroquad version in `Cargo.lock`. |
| `ember_storage.js` | A small plugin that lets `ember::assets::storage` save to `localStorage`. |

Serve the folder over HTTP: a page opened as a `file://` URL cannot load
the `.wasm` file. After a rebuild, hard-reload the page
(Ctrl+Shift+R, or ⌘⇧R on macOS) so the browser drops its cached copy.

## A project folder on the web

A game made in the editor has no crate of its own: `ember-player` runs it.
Its web build needs the WASI SDK once, because Luau is C++ (macOS and
Linux):

```sh
make setup                              # the wasm32 target
make setup-wasi                         # the WASI SDK, in ~/.local
make player-web PROJECT=path/to/my-game # target/player-web/my-game
make player-serve PROJECT=path/to/my-game
```

Try it with `PROJECT=games/afterglow`.

The folder holds the player, a page, and the game's own files, which the
page downloads before it starts, showing how far it is. A browser needs support for WebAssembly
exceptions to run scripts; current browsers have it.

## Your own Rust game on the web

1. **Keep native-only crates out of the web build.** Anything that cannot
   compile for `wasm32-unknown-unknown` goes in a native-only section:
   ```toml
   [target.'cfg(not(target_arch = "wasm32"))'.dependencies]
   some-native-crate = "1"
   ```
   The engine itself needs nothing special.
2. **Add a page**: copy `games/moon-gate/web/index.html` to
   `games/my-game/web/index.html` and change the title and the
   `load("my-game.wasm")` line. The page must load `mq_js_bundle.js`,
   then `ember_storage.js`, then call `load`; the build script refuses a
   page that does not.
3. **Add the build wrapper**: copy `games/moon-gate/tools/build-web.sh` to
   `games/my-game/tools/` and change the crate name in it. It calls
   `scripts/build-web.sh my-game`.
4. Build and serve:
   ```sh
   make web GAME=my-game && make web-serve GAME=my-game
   ```

`scripts/build-web.sh <crate>` also takes `--assets <dir>` to copy an
asset folder next to the page, `--copy <file>` for extra files, `--out
<dir>` and `--no-opt`. Run it with `--help` for the details.

## What changes on the web

Almost nothing in the game's code:

- **Saves**: `ember::assets::storage::Storage` writes a file per key
  natively and `localStorage` on the web, with the same calls. Moon Gate's
  progress uses it.
- **Time**: use the `dt` your nodes receive, or `ctx.time()`. Do not call
  `std::time::Instant::now()` or `SystemTime::now()`: they panic on
  `wasm32-unknown-unknown`.
- **Sound**: browsers only start audio after the player's first click or
  tap. Sounds load in the background on the web; `AudioServer::is_clip_ready`
  says when a clip can play, which matters for music that must not miss its
  start.
- **Files**: there is no file system. Embed small data with
  `include_str!` / `include_bytes!` (Moon Gate embeds all its scenes), or
  ship an asset folder with `--assets`.
- **Touch**: touches arrive as `Input` touches, and taps as clicks. An
  action map can bind swipes (`swipe: [Left]`), which is how Moon Gate
  moves on a phone.
- **Quit**: a page cannot quit. Hide "Quit" on the web, as Moon Gate's
  title screen does with `cfg(target_arch = "wasm32")`.

## A page for phones

Moon Gate's `index.html` is set up for touch screens:

- the viewport meta tag stops zooming on a double tap
  (`maximum-scale=1.0, user-scalable=no, viewport-fit=cover`);
- `touch-action: none` and `user-select: none` stop scrolling, text
  selection and the long-press menu over the canvas;
- the canvas takes the focus on the first touch or click, so the keyboard
  works on desktop and audio can start;
- the game draws on a fixed canvas (`SceneLoop::with_virtual_resolution`)
  and letterboxes it in any window shape.

## Publishing

The `dist/web` folder is a static site: any static host serves it.

- **GitHub Pages**: publish the folder's contents; the `.wasm` file must be
  served as `application/wasm`, which Pages does.
- **itch.io**: zip the *contents* of `dist/web` (so `index.html` is at the
  root of the zip), upload it as an HTML project, and tick "Click to launch
  in fullscreen": the click also lets the browser start the audio.

## When something goes wrong

Open the browser's console first.

| Symptom | Likely cause |
|---|---|
| `LinkError` or a missing import on load | A crate in the build uses `wasm-bindgen`. Move it to the native-only section. |
| A missing `ember_storage_*` import, or saves that do nothing | `ember_storage.js` is missing, or loaded before `mq_js_bundle.js`. |
| A panic as the game starts | `Instant::now()` or `SystemTime::now()` somewhere in the code. |
| No sound | Nothing was clicked or tapped yet; browsers block audio until then. |
| The page shows an old build | The browser cache: hard-reload. |
| Arrow keys do nothing | The canvas lost the focus: click it. |
| A large `.wasm` file | Install binaryen so the build runs `wasm-opt -Oz`. |

`register_plugin is not defined` in the console is harmless: it comes from
an optional plugin of macroquad's loader that Ember does not use.
