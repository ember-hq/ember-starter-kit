# Export a game for the web

This guide turns a game made in the Ember editor (a folder with a
`game.eproject` file) into a web page that plays it, then puts it on
itch.io. Players need nothing but a browser.

It was written by doing every step on macOS, and by playing the result
in headless Chromium and WebKit (Safari's engine). The itch.io part was
tried with a local page that frames the game the way itch.io does, not
with a real upload.

**What you will have at the end:** a folder of about 4.8 MB (a 1.4 MB
zip) that any web server can serve.

## What you need

- **The Ember engine's source and Rust**, as in the
  [desktop guide](export-desktop.md#what-you-need): clone the engine, install
  Rust, and on macOS the Xcode command line tools (on Linux, the
  packages listed there). Every command below runs in the `ember-engine`
  folder.
- **The web tools**, once, on macOS or Linux:
  ```sh
  make setup         # adds the wasm32 target, clippy, rustfmt and git hooks
  make setup-wasi    # downloads the WASI SDK (about 600 MB) into ~/.local
  ```
  The WASI SDK compiles the script language (Luau, which is C++) for the
  browser.
- **Python 3** (or any other web server) to try the page on your machine.
  macOS and Linux have it.

**On Windows**, the web player cannot be built yet (the build scripts
need macOS or Linux). It is the same file for everyone, though: build it
on a Mac or Linux machine (step 1) and copy `target/release/web-player/`
next to your Windows editor, in its `target\release\` folder.

No game yet? Copy the engine's demo and use it for this guide:

```sh
cp -R crates/ember-player/demo ~/my-game
```

## 1. Build the editor and the players

Export does not compile anything. It copies the **web player**, built
beforehand, and puts your game's files next to it. The editor looks for
it in its own folder, so build them together:

```sh
make export-players
```

This builds, in `target/release/`:

- `ember-editor`, the editor;
- `ember-player`, the desktop player;
- `web-player/`, the web player: a page, the player's `.wasm` file and
  four small JavaScript files.

The first time takes about three minutes on an Apple Silicon Mac. Later
runs take seconds.

Use the editor from `target/release/` from now on. The one `make start`
runs lives in `target/debug/`, and has no players next to it.

## 2. Open your game and export

```sh
target/release/ember-editor ~/my-game
```

Or start `target/release/ember-editor` and choose **File > Open
Game…**.

### The game's name and window on the web

The web export reads the same `game.eproject` as the desktop one
(**File > Project Settings…** edits most of it; see
[the desktop guide](export-desktop.md#the-games-name-version-icon-and-window)
for every field). In a browser:

- **`name`** is the page's title, in the browser's tab.
- **`width` and `height`** of `window` do not size anything: the game
  fills the page, or the frame itch.io gives it. Use them for itch.io's
  viewport (step 4).
- **The canvas settings** (`virtual_resolution`, `sharp_pixels`, `fit`,
  `max_canvas`, `backdrop`) work as on the desktop, and follow the page
  when it resizes or a phone turns.
- **`fullscreen: true`** does not apply: the game starts in the page, and
  a script can ask for fullscreen (see
  [What players get](#what-players-get-in-the-browser)).
- **`icon`** is not used: the page has no icon of its own. On itch.io
  the project's cover picture stands for the game.
- **`version`** is not shown, as on the desktop.

### Export

Choose **File > Export for Web**.

The editor saves the open scene and scripts first, then writes the
export in a few milliseconds. The status bar says:

```text
Exported for Web: ~/my-game/export/web (11 files)
```

### From the command line

The same export, with no window:

```sh
target/release/ember-editor export ~/my-game --web
```

It writes the same `export/web` folder and says what is in it. See
[From the command line (CI)](#from-the-command-line-ci) for its options
and a CI job.

`make player-web PROJECT=$HOME/my-game` also makes one, without the
editor: it writes the same files to `target/player-web/my-game/`,
building the web player first.

## What comes out

```text
my-game/
  export/
    web/                  the folder to put online
      index.html          the page
      ember-player.wasm   the player
      mq_js_bundle.js     the loader for the player
      ember_storage.js    saves, in the browser's storage
      ember_platform.js   fullscreen, the clipboard, files, gamepads
      wasi_shim.js        what the script language needs in a browser
      project.files       the list of your game's files
      game.eproject       your game's files, as they are
      actions.ron
      scenes/…
      scripts/…
      art/…
```

Measured with the demo:

| | Size |
|---|---|
| `ember-player.wasm` | 4.7 MB |
| the page and its JavaScript | 62 KB |
| the demo's own files | 10 KB |
| the whole folder | 4.8 MB |
| zipped | 1.4 MB |

- The page reads `project.files` first, then downloads each file it
  lists, showing "Loading… 40%" as it goes.
- **Left out of the export:** hidden files (like `.git`), the `export/`,
  `dist/`, `target/`, `tools/` and `node_modules/` folders, and whatever
  your `game.eproject` names in `export: (leave_out: [...])`.
- **Each export starts clean**: the editor deletes `export/web` and
  writes it again. Do not keep anything of your own there.
- **Smaller:** install [binaryen](https://github.com/WebAssembly/binaryen)
  (`brew install binaryen` on macOS) and run `make export-players` again:
  the build then shrinks the `.wasm` file with `wasm-opt`.

## 3. Test it on your machine

A browser will not run the game from a file: double-clicking
`index.html` shows "This game needs a web server." Serve the folder
instead:

```sh
cd ~/my-game/export/web
python3 -m http.server 8000
```

Open <http://localhost:8000> in your browser. Click the game once (for
the keys and the sound), and play. Press Ctrl+C in the terminal to stop
the server.

- **After a new export, hard-reload the page** (Ctrl+Shift+R, or
  Cmd+Shift+R on macOS), or the browser may keep the old files.
- **What your scripts `print`, and every error, go to the browser's
  console**: open it with F12 (Chrome, Edge, Firefox) or Cmd+Option+I
  (in Safari, first tick **Settings > Advanced > Show features for web
  developers**).

### Optional: test it in headless browsers

The engine's web check plays a build in Chromium and WebKit with no
window, and checks that the page loads with a clean console, that frames
run and draw, and that keys reach the game. It needs
[Node.js](https://nodejs.org):

```sh
npm install --prefix target/web-check --no-save --no-package-lock playwright-core@1.60.0
node target/web-check/node_modules/playwright-core/cli.js install chromium webkit
node scripts/web-check.mjs --browsers chromium,webkit ~/my-game/export/web
```

The first two lines run once (the browsers are a few hundred MB). The
check ends with `0 failed checks` and saves a screenshot of the game per
browser in `target/web-check/`. On a macOS newer than Playwright knows,
WebKit may need
`PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=mac14-arm64` in front of the last
line.

## 4. Put it on itch.io

### Zip the folder's contents

`index.html` must be at the top of the zip, not inside a `web` folder:

```sh
cd ~/my-game/export/web
zip -r -X ../my-game-web.zip . -x '.*' '*/.*'
```

This makes `~/my-game/export/my-game-web.zip` (1.4 MB for the demo).
`-x` leaves out hidden files such as the `.DS_Store` Finder makes,
and `-X` the macOS extras. Check that `index.html` is at the top:

```sh
unzip -l ../my-game-web.zip | grep index.html
```

It must show `index.html`, not `web/index.html`.

### Upload it

1. On itch.io, choose **Upload new project** (in the menu under your
   name, or from your dashboard).
2. Fill in the title. Under **Kind of project**, choose **HTML**.
3. Under **Uploads**, upload `my-game-web.zip`, and tick **This file will
   be played in the browser**.
4. Under **Embed options**, choose how the game shows on its page:
   **Embed in page**, with the **Viewport dimensions** set to your
   game's window size (`window:` in `game.eproject`; 960 × 540 for the
   demo), or **Click to launch in fullscreen**, which needs no size. The
   game scales itself to any size, so the viewport only sets the frame
   on the page. Either way, the player's first click also lets the
   browser start the sound.
5. Under **Frame options**, tick **Fullscreen button**, so players can
   make the game fill the screen.
6. Leave **SharedArrayBuffer support** off: Ember does not use it.
7. Tick **Mobile friendly** only if you tried your game on a phone.
   Phones are not a target of this version.
8. Keep the project a **Draft** (under **Visibility & access**), save,
   and open its page to play it yourself before you make it public.

itch.io's labels may differ a little from these as its site changes.

### Other web hosts

The folder is a plain static site: any web server or static host can
serve it, for example GitHub Pages or Netlify. Upload the folder's
contents. The server must send `.wasm` files as `application/wasm`
(most do; Python's server does).

## From the command line (CI)

`ember-editor export --web` does what **File > Export for Web** does,
with no window and no screen:

```sh
target/release/ember-editor export ~/my-game --web -o ~/my-game-web
```

```text
exported for Web: /Users/you/my-game-web
  player: 6 files, 4.8 MB
  game: 11 files and project.files, 10 KB
  total: 18 files, 4.8 MB
next: serve /Users/you/my-game-web over HTTP and open index.html
```

- **The web player is the same for every system**, so one machine
  builds it for all. It comes from `web-player/` beside the editor, or
  in the folder `EMBER_PLAYER_DIR` names.
- **`-o folder`** names the folder to make, instead of `export/web` in
  the game. An earlier web export there is replaced. The command refuses
  a folder that holds other files, the game's own folder, and a folder
  inside the game that the next export would ship (use its `export/` or
  `dist/`).
- **It copies the same files** as File > Export, `leave_out` applied,
  and writes `project.files`.
- **Exit code**: 0 when the export is made, 1 when it failed (no web
  player, a file not written), 2 for a bad command (not a game folder,
  an unknown option, an `-o` folder it will not replace).
  `ember-editor export --help` shows it all.

### A CI job

An example for GitHub Actions on `ubuntu-latest`, in the game's own
repository, with `game.eproject` at its top. The web player needs the
WASI SDK, which builds on Linux and macOS only. It is an example to
adapt: the engine does not ship it, and it has not been run as written.
The [desktop guide](export-desktop.md#a-ci-job) has the Windows and
Linux desktop jobs.

```yaml
# .github/workflows/export-web.yml
name: Export for the web
on: workflow_dispatch

jobs:
  web:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          path: game
      - uses: actions/checkout@v4
        with:
          repository: ember-hq/ember-engine
          path: ember-engine
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: wasm32-unknown-unknown
      - name: Linux libraries (for the editor)
        run: |
          sudo apt-get update
          sudo apt-get install -y build-essential pkg-config libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev libudev-dev
      - name: Build the editor and both players
        working-directory: ember-engine
        run: |
          make setup-wasi
          make export-players
      - name: Export
        run: ember-engine/target/release/ember-editor export game --web -o out/web
      - name: Zip for itch.io
        run: cd out/web && zip -r -X ../../my-game-web.zip . -x '.*' '*/.*'
      - uses: actions/upload-artifact@v4
        with:
          name: my-game-web
          path: my-game-web.zip
```

The zip has `index.html` at its top, as itch.io wants (step 4). The job
does not upload it to itch.io; itch.io's `butler` tool can, with an API
key kept in the repository's secrets.

## What players get in the browser

**Browsers.** The game was played in headless Chromium 148 (the engine
of Chrome, Edge, Brave and Opera) and WebKit 26.4 (the engine of Safari).
Firefox has not been checked yet: try your game in it before you
publish. The page needs WebGL and WebAssembly, which every current
desktop browser has; a browser that cannot load the player shows
"Sorry, this browser cannot run this game."

**Sound** starts only after the player clicks, taps or presses a key on
the page: browsers block sound until then. A title screen that waits for
a key or a click is a good fit.

**Keys** go to the game once it has the focus. The page gives it the
focus at the start and on each click; if the keys stop working, a click
on the game brings them back.

**Saves** go to the browser's storage for the site (`localStorage`),
under keys that start with your game's slug (`<slug>:<name>`):

- they survive a reload, closing the browser and restarting the
  computer;
- they belong to one browser on one computer, and to one site: saves
  made on `localhost` stay there, and do not follow the game to itch.io;
- they are gone when the player clears the site's data, and when a
  private window closes; Safari may also delete them after seven days
  without a visit;
- all the games on one site share about 5 MB. On itch.io many games are
  served from the same site, which is why the keys carry the slug: give
  your game a slug of its own, and **keep it in every update**, or
  players lose their saves.

Save codes help players keep a save safe or carry it to another browser:
`saves.code` gives the save as one line of text to copy, and
`saves.import` takes it back.

**Fullscreen.** A script can ask for fullscreen
(`window.set_fullscreen(true)`); `fullscreen: true` in `game.eproject`
only applies on the desktop. Browsers only allow fullscreen right after
a click or a key, so the game goes fullscreen on the player's next click
or key if it asked at another time. Escape
leaves it, and the game sees that. Inside a frame, as on itch.io, the
host page must allow it: in a local test made like itch.io's frame
(`allowfullscreen`), fullscreen worked in Chromium and WebKit; in a
frame without it, browsers refuse and the game stays in its frame.

**The clipboard.** A copy (`clipboard.copy`) may land on the player's
next click or key rather than at once: Safari, and browsers inside a
frame, refuse a copy that does not follow a click or key straight away,
and the page tries again on the next one. Pasting (Ctrl+V or Cmd+V)
reaches the game as `input.pasted`.

**Gamepads** show up after the player presses a button on one: browsers
hide them until then.

**The dev console** (the key under Escape) is off on the web unless
`game.eproject` says `dev_console: true`.

## When something goes wrong

Open the browser's console first: errors are there.

| What you see | What to do |
|---|---|
| "Cannot export for Web: no web player next to the editor (details in Output)" | Run `make export-players`, then export from `target/release/ember-editor`, not from `make start`'s editor. |
| `make export-players` stops at the WASI SDK | Run `make setup-wasi` once. |
| "This game needs a web server." | The page was opened as a file. Serve the folder (step 3). |
| "Cannot run this game: … not found" on the page | A file the game needs is not in the export: check `leave_out` in `game.eproject`. Also check the case of file names: macOS finds `Art/Tile.png` when a scene says `art/tile.png`, but most web servers do not. |
| The page shows an older version of the game | The browser's cache: hard-reload (Ctrl+Shift+R, or Cmd+Shift+R). |
| No sound | Nothing was clicked or pressed on the page yet. |
| The keys do nothing | Click the game to give it the focus. |
| Fullscreen does nothing on itch.io or in a frame | The frame does not allow it; on itch.io, tick **Fullscreen button** and use it. |
| "Copy" seems to copy nothing in Safari | It copies on the player's next click or key. |
| itch.io complains about `index.html`, or shows a list of files instead of the game | The zip has a folder at its top. Zip the folder's contents (step 4). |
| Saves are gone | Another browser, a private window, cleared site data, or a new slug. Save codes carry a save across. |
| The `.wasm` file is large | Install binaryen and build again. |
