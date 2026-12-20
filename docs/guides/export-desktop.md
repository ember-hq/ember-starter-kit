# Export a game for the desktop

This guide turns a game made in the Ember editor (a folder with a
`game.eproject` file) into something a player can download and run: a
folder with one program and the game's files, ready to zip.

**An export is built for the system the editor runs on.** A Mac makes a
Mac program, Windows a Windows one, Linux a Linux one; no system makes
another's. To ship for all three, export on each (a CI machine can do
it: see [Windows and Linux](#windows-and-linux)).

It was written by doing every step on macOS (Apple Silicon). The Windows
and Linux parts follow the same code, but were not tried for this guide.

**What you will have at the end:** a zip of about 3 MB that runs your
game on any Mac like yours, with no Rust and no editor needed.

## What you need

- **The Ember engine's source.** The editor is not shipped as an app yet,
  so you build it once from the source:
  ```sh
  git clone https://github.com/ember-hq/ember-engine.git
  cd ember-engine
  ```
  Every command below runs in this `ember-engine` folder.
- **Rust**, from [rustup.rs](https://rustup.rs). Any recent stable version
  works (the engine uses the 2024 edition, so Rust 1.85 or newer).
- **On macOS**: the Xcode command line tools, for the C and C++ compiler
  (the script language, Luau, is C++):
  ```sh
  xcode-select --install
  ```
- **On Linux**: a C++ compiler and the libraries for the window, sound and
  gamepads:
  ```sh
  sudo apt install build-essential pkg-config libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev libudev-dev
  ```
- **On Windows**: the "Desktop development with C++" tools from Visual
  Studio (rustup offers to install them), and Git Bash or WSL to run
  `make`.
- **For `make export-players`** (step 1): the web player is built too, so
  you also need the web tools once. On macOS and Linux:
  ```sh
  make setup         # adds the wasm32 target, clippy, rustfmt and git hooks
  make setup-wasi    # downloads the WASI SDK (about 600 MB) into ~/.local
  ```
  On Windows, skip these and use the command in the note under step 1.

No game yet? Copy the engine's demo and use it for this guide:

```sh
cp -R crates/ember-player/demo ~/my-game
```

## 1. Build the editor and the players

Export does not compile anything. It copies a **player**, a program
built beforehand that can run any Ember game, and puts your game's files
next to it. The editor looks for the players in its own folder, so build
them together:

```sh
make export-players
```

This builds, in `target/release/`:

- `ember-editor`, the editor;
- `ember-player`, the desktop player;
- `web-player/`, the web player (for [the web guide](export-web.md)).

The first time takes about three minutes (1 min 30 s for the desktop
part on an Apple Silicon Mac, plus the first download of the crates).
Later runs take seconds.

> **Windows, or no web tools:** build only the desktop part, which is
> all this guide needs:
> ```sh
> cargo build --release -p ember-editor -p ember-player
> ```

Use the editor from `target/release/` from now on. The one `make start`
runs lives in `target/debug/`, and has no players next to it.

## 2. Open your game

```sh
target/release/ember-editor ~/my-game
```

Or start `target/release/ember-editor` with no folder and choose
**File > Open Game…**.

Before you export, you can ask the editor to look for mistakes in the
game's files (missing files, scripts that do not compile):

```sh
target/release/ember-editor check ~/my-game
```

When all is well it says so:

```text
ok: 1 scenes and 2 scripts, nothing wrong
```

### The game's name, version, icon and window

What players see comes from `game.eproject`. Export copies the file as it
is on disk, so set these before you export. **File > Project Settings…**
(its **General** page) edits the name, the version and the window; the
rest you write in the file with any text editor.

| In `game.eproject` | In Project Settings | What it does in the export |
|---|---|---|
| `name: "My Game"` | Game > Name | The title bar, unless `window` has a `title`. |
| `version: "1.0.0"` | Game > Version | For you and your download page: the program does not show it. Put it in the zip's name (`my-game-1.0.0-macos.zip`), and in `Info.plist` if you [make a Mac app](#optional-make-it-a-mac-app). |
| `slug: "my-game"` | (file only) | The program's name and the folder of the saves. Lowercase letters, digits and `-`. Keep it in every update. |
| `icon: Some("art/icon.png")` | (file only) | The window's icon: in the title bar and the taskbar on Windows, in the Dock while the game runs on macOS. A square PNG, 64 × 64 or bigger (it is scaled to 16, 32 and 64 pixels). Linux shows its default icon. It is not the icon of the file in Finder or Explorer. |
| `window: (title: Some("My Game - Demo"))` | (file only) | A title bar other than `name`. |
| `width`, `height` in `window` | Window > Size | The window's size when the game opens. |
| `resizable` in `window` | Window > Resizable | Whether players can resize the window. |
| `fullscreen` in `window` | Window > Open fullscreen | The game opens fullscreen. |
| `virtual_resolution`, `sharp_pixels`, `fit`, `max_canvas`, `backdrop` in `window` | the Canvas card | How the game's picture fits a window of any size. `fit: Wider`, `Taller` or `Both` show more of the game in a window of another shape; `max_canvas: Some((830, 1280))` (Grow up to) stops that growth, and past it the window shows the `backdrop`. |
| `dev_console: true` | (file only) | The dev console in the export (off by default). |
| `export: (leave_out: [...])` | (file only) | Files that stay home: see [What comes out](#what-comes-out). |

The demo with all of these set:

```ron
(
    format: 1,
    name: "My Game",
    slug: "my-game",
    version: "1.0.0",
    window: (
        title: Some("My Game - Demo"),
        width: 960,
        height: 540,
        virtual_resolution: Some((320, 180)),
    ),
    main_scene: "scenes/main.escene",
    actions: Some("actions.ron"),
    icon: Some("art/flame.png"),
)
```

With this file the export is `export/desktop/my-game/my-game`, and the
window's title is "My Game - Demo". (The demo has no icon of its own, so
this borrows its 16 × 16 flame.) The rest of this guide keeps the
demo's own file, whose slug is `ember-player-demo`.

Run `ember-editor check` again after editing the file by hand: it says
what is wrong, and where (`game.eproject: 5:14: Expected string`).

## 3. Export

Choose **File > Export for Desktop**.

The editor saves the open scene and scripts first, then writes the
export. It takes a few milliseconds. The status bar says:

```text
Exported for Desktop: ~/my-game/export/desktop/<slug> (11 files)
```

and the Output panel shows the program to run. `<slug>` is the `slug`
in your `game.eproject` (the demo's is `ember-player-demo`).

## What comes out

```text
my-game/
  export/
    desktop/
      ember-player-demo/        the folder to ship
        ember-player-demo       the player, renamed after your game
        game/                   your game's files
          game.eproject
          actions.ron
          scenes/…
          scripts/…
          art/…
```

- **The program** is the player, about 7.4 MB. On macOS it runs on Macs
  with the same kind of chip as yours (Apple Silicon here), macOS 11 or
  newer.
- **`game/`** holds your files as they are: scenes, scripts and art. The
  demo's are 10 KB.
- **Left out:** hidden files (like `.git`), the `export/`, `dist/`,
  `target/`, `tools/` and `node_modules/` folders, and whatever your
  `game.eproject` names in `export: (leave_out: [...])`, for notes or a
  debug menu:
  ```ron
  export: (leave_out: ["notes", "scripts/dev"]),
  ```
- **Each export starts clean**: the editor deletes `export/desktop/<slug>`
  and writes it again. Do not keep anything of your own in `export/`.
- If your game is in git, add `export/` to its `.gitignore`.

The program, started with no argument, plays the `game/` folder next to
it. The two must stay together.

## 4. Test it

Run it from a terminal, from any folder:

```sh
~/my-game/export/desktop/ember-player-demo/ember-player-demo
```

The game's window opens. Close it, or press Ctrl+C in the terminal.
Anything your scripts `print` shows in this terminal, which helps when
something is wrong.

In an exported game:

- the dev console (the key under Escape) is off, unless your
  `game.eproject` says `dev_console: true`;
- the window starts as `window:` in `game.eproject` says, fullscreen
  included (`fullscreen: true`);
- saves go to the player's own folder, not next to the game:

  | System | Saves |
  |---|---|
  | macOS | `~/Library/Application Support/Ember/saves/<slug>/` |
  | Windows | `%APPDATA%\Ember\saves\<slug>\` |
  | Linux | `~/.local/share/ember/saves/<slug>/` (or `$XDG_DATA_HOME/ember/saves/<slug>/`) |

  Each save is one `.ron` text file. Saves are found by the slug, so
  **keep the same slug in every update** of your game, or players lose
  their saves. To test with a clean slate, set `EMBER_SAVE_HOME` to
  another folder when you start the game.

## 5. Ship it (macOS)

### Zip the folder

```sh
cd ~/my-game/export/desktop
zip -ry my-game-macos.zip ember-player-demo
```

The demo's zip is 2.7 MB. `zip` keeps the program's "can run" permission;
Finder's **Compress** and `ditto -c -k --keepParent ember-player-demo
my-game-macos.zip` keep it too.

Before you share it, unzip it in another folder and run the program
from there once: that is what players will do.

### Upload it to itch.io

1. On itch.io, choose **Upload new project** (in the menu under your
   name, or from your dashboard).
2. Fill in the title. Under **Kind of project**, keep **Downloadable**.
3. Under **Uploads**, upload `my-game-macos.zip`. Beside the file, keep
   its kind as **Executable** and tick the **macOS** platform. A Windows
   zip or a Linux `.tar.gz` (see [Windows and Linux](#windows-and-linux))
   goes in the same list, each with its own platform.
4. In the description, say which Macs it runs on (Apple Silicon or
   Intel) and how to open it the first time (the next section).
5. Keep the project a **Draft** (under **Visibility & access**), save,
   download your own zip from its page and try it before you make the
   page public.

itch.io's labels may differ a little from these as its site changes. A
web build can go on the same page: choose **HTML** as the kind of
project, and tick **This file will be played in the browser** on the web
zip only (see [the web guide](export-web.md#4-put-it-on-itchio)).

### What players see: Gatekeeper

The program is not signed with an Apple Developer ID, so the first time
a player opens it after downloading it, macOS refuses:

> "ember-player-demo" can't be opened because Apple cannot check it for
> malicious software.

(The wording changes between macOS versions.) To open it anyway, the
player:

1. Tries to open it once, and closes the message.
2. Opens **System Settings > Privacy & Security**.
3. Scrolls down to the message about the game and clicks **Open Anyway**.
4. Confirms with their password or Touch ID.

On macOS 14 and older, right-click (or Control-click) the program, choose
**Open**, then **Open** again, also works. Players at ease with Terminal
can instead remove the download mark from the folder:

```sh
xattr -dr com.apple.quarantine ember-player-demo
```

Say this on your download page.

Two more things players notice:

- **A Terminal window opens with the game.** macOS starts a bare program
  through Terminal. The next section avoids it.
- **Macs with the other kind of chip cannot run it.** A program built on
  an Apple Silicon Mac runs only on Apple Silicon, and one built on an
  Intel Mac runs on Intel (and on Apple Silicon through Rosetta, if the
  player installs it).

### Optional: make it a Mac app

The player also finds its game inside a macOS app, in
`Contents/Resources/game/`. An app opens without a Terminal window, has
a name in the Dock, and is what signing (below) expects. Build one by
hand from the export:

```sh
cd ~/my-game/export/desktop
mkdir -p "My Game.app/Contents/MacOS" "My Game.app/Contents/Resources"
cp ember-player-demo/ember-player-demo "My Game.app/Contents/MacOS/"
cp -R ember-player-demo/game "My Game.app/Contents/Resources/game"
```

Then save this as `My Game.app/Contents/Info.plist`, with your game's
`name`, an identifier of your own, its `version` (both from
`game.eproject`), and the program's name (the slug) after
`CFBundleExecutable`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>My Game</string>
    <key>CFBundleIdentifier</key>
    <string>com.example.my-game</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>0.1.0</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleExecutable</key>
    <string>ember-player-demo</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
```

Check it and open the app:

```sh
plutil -lint "My Game.app/Contents/Info.plist"
open "My Game.app"
```

Zip it with `ditto -c -k --keepParent "My Game.app" my-game-macos.zip`.
An unsigned app meets Gatekeeper the same way as above. In Finder the
app has the default icon (your `icon` shows in the Dock only once the
game runs); an icon of your own is an `.icns` file in
`Contents/Resources/` named by `CFBundleIconFile` (Apple's `iconutil`
makes one from PNG files). Export does not make the app for you yet.

### Signing and notarisation (not needed to share a game)

To open without any warning, a Mac program must be signed with a
Developer ID and notarised by Apple. What it takes:

1. **The Apple Developer Program**, a paid yearly membership, and a
   **Developer ID Application** certificate made in your account and
   installed in your Keychain.
2. **Sign** the app, with the hardened runtime:
   ```sh
   codesign --force --options runtime --timestamp \
       --sign "Developer ID Application: Your Name (TEAMID)" "My Game.app"
   ```
3. **Notarise**: send a zip of the app to Apple and wait for the answer
   (usually minutes):
   ```sh
   ditto -c -k --keepParent "My Game.app" my-game.zip
   xcrun notarytool submit my-game.zip --keychain-profile "my-profile" --wait
   ```
   (`xcrun notarytool store-credentials` saves `my-profile` once, with
   your Apple ID and an app-specific password.)
4. **Staple** the ticket to the app, then zip it again to ship:
   ```sh
   xcrun stapler staple "My Game.app"
   ```

The player's game files are not code, which is why the app keeps them in
`Contents/Resources/`, where signing expects such files. This guide did
not sign or notarise anything: these are Apple's steps, untested here
with an Ember game.

## Windows and Linux

**Export for Desktop builds for the system the editor runs on.** On a
Mac you get a Mac program; there is no Windows or Linux export from a
Mac (nor the other way round). The game's files are the same everywhere:
only the player changes.

To ship for Windows or Linux, do steps 1 to 3 on that system: install
what [What you need](#what-you-need) lists for it, clone the engine,
build the editor and player, and export:

```sh
cargo build --release -p ember-editor -p ember-player
target/release/ember-editor path/to/my-game
```

then **File > Export for Desktop**.

- **Windows** gives `export\desktop\<slug>\<slug>.exe` and `game\`. Zip
  the `<slug>` folder (right-click > **Send to > Compressed folder**).
  The game opens in its own window, with no console window beside it.
  To see what it prints (a missing file, an error), start it from a
  terminal (Command Prompt or PowerShell): `.\<slug>.exe`. Its lines
  show in that terminal, though the prompt may come back first. To keep
  them in a file, for a player to send you: `.\<slug>.exe 2> log.txt`.
  A debug build of the player (`cargo build -p ember-player`) opens its
  own console instead, but Export ships the release one. Windows
  SmartScreen warns about an unsigned program ("Windows protected your
  PC"): players click **More info**, then **Run anyway**. Signing needs a
  code signing certificate, which this guide does not cover.
- **Linux** gives `export/desktop/<slug>/<slug>` and `game/`. Ship it as
  a `.tar.gz` to keep the "can run" permission:
  ```sh
  tar -czf my-game-linux.tar.gz -C export/desktop <slug>
  ```
  It links to the system's X11, OpenGL, ALSA and udev libraries, which
  desktop Linux has. Build on an older distribution to run on more of
  them. On X11, a game that goes fullscreen cannot leave it.

No Windows or Linux machine? A CI runner can make the export for you,
with no window: see [From the command line (CI)](#from-the-command-line-ci).

## From the command line (CI)

`ember-editor export` does what **File > Export for Desktop** does, with
no window and no screen:

```sh
target/release/ember-editor export ~/my-game --desktop
```

```text
exported for Desktop: /Users/you/my-game/export/desktop/ember-player-demo
  player: ember-player-demo, 7.4 MB
  game: 11 files in game/, 10 KB
  total: 12 files, 7.4 MB
next: run /Users/you/my-game/export/desktop/ember-player-demo/ember-player-demo
```

- **It builds for the system it runs on**, as the editor does: run it on
  Windows for Windows, on Linux for Linux. On Windows, write
  `target\release\ember-editor.exe` in PowerShell or `cmd`.
- **`-o folder`** names the folder to make, instead of
  `export/desktop/<slug>` in the game: `-o dist/my-game-windows`. An
  earlier export there is replaced. The command refuses a folder that
  holds other files, the game's own folder, and a folder inside the game
  that the next export would ship (use its `export/` or `dist/`).
- **The player comes from beside the editor**, as for File > Export, or
  from the folder `EMBER_PLAYER_DIR` names. The desktop player alone
  is enough:
  `cargo build --release -p ember-editor -p ember-player`.
- **It copies the same files** as File > Export: `leave_out` applies.
- **Exit code**: 0 when the export is made, 1 when it failed (no player,
  a file not written), 2 for a bad command (not a game folder, an unknown
  option, an `-o` folder it will not replace). Errors go to stderr and
  say what to do. `ember-editor export --help` shows it all.

### A CI job

An example for GitHub Actions, in the game's own repository, with
`game.eproject` at its top. It builds the editor and the desktop player
on Windows and on Linux, exports, and keeps a zip (Windows) and a
`.tar.gz` (Linux) as the run's artifacts. It is an example to adapt:
the engine does not ship it, and it has not been run as written.

```yaml
# .github/workflows/export.yml
name: Export
on: workflow_dispatch

jobs:
  desktop:
    strategy:
      matrix:
        os: [windows-latest, ubuntu-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
        with:
          path: game
      - uses: actions/checkout@v4
        with:
          repository: ember-hq/ember-engine
          path: ember-engine
      - uses: dtolnay/rust-toolchain@stable
      - name: Linux libraries
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y build-essential pkg-config libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev libudev-dev
      - name: Build the editor and the desktop player
        working-directory: ember-engine
        run: cargo build --release -p ember-editor -p ember-player
      - name: Export
        shell: bash
        run: ember-engine/target/release/ember-editor export game --desktop -o out/my-game
      - name: Pack
        shell: bash
        run: |
          cd out
          if [ "$RUNNER_OS" = Windows ]; then
            7z a ../my-game-windows.zip my-game
          else
            tar -czf ../my-game-linux.tar.gz my-game
          fi
      - uses: actions/upload-artifact@v4
        with:
          name: my-game-${{ runner.os }}
          path: my-game-*.*
```

- The Linux program is packed as a `.tar.gz` because an artifact's zip
  loses the "can run" permission.
- The build takes a few minutes on each runner. A cache action for Rust
  (such as `Swatinem/rust-cache`, with `workspaces: ember-engine`) makes
  later runs faster.
- A macOS job is the same on `macos-latest`, without the Linux step; the
  [macOS notes](#5-ship-it-macos) still apply to what it makes.
- For the web build, see
  [the web guide](export-web.md#from-the-command-line-ci).

## When something goes wrong

| What you see | What to do |
|---|---|
| "Cannot export for Desktop: no ember-player next to the editor" | Run `make export-players` (or the `cargo build` line in step 1), then export from `target/release/ember-editor`, not from `make start`'s editor. |
| "Export needs a game (File > Open Game…)" | The editor has a scene open but no game folder. Open the folder that holds `game.eproject`. |
| The program prints `usage: ember-player <folder>` and stops | Its `game/` folder is missing or not next to it. Keep the program and `game/` together. |
| No window, and the terminal says ``ember: cannot run the project in …: asset `scenes/main.escene` not found`` | A file the game starts with is missing from `game/`, removed after the export: export again. |
| The game runs with something missing, and the terminal says ``<node>: <file>: asset `<file>` not found`` | That file is not in the export: check `leave_out`, then run `ember-editor check` on the game. |
| macOS says the program "can't be opened" | Gatekeeper: see [What players see](#what-players-see-gatekeeper). |
| A Terminal window opens with the game | Normal for a bare program on macOS; make an app ([Optional: make it a Mac app](#optional-make-it-a-mac-app)). |
| A Windows game shows nothing when something is wrong | It has no console window. Start it from a terminal to see its lines, or `.\<slug>.exe 2> log.txt` to keep them ([Windows and Linux](#windows-and-linux)). |
| "bad CPU type in executable" | The Mac has the other kind of chip; build on that kind of Mac. |
| The export fails with `…game.eproject: asset parse error: …` | The project file has a mistake, at the line and column it names. `ember-editor check` says the same. |
| The window has the wrong title or no icon | Set `name`, `window: (title: …)` and `icon` in `game.eproject` ([The game's name, version, icon and window](#the-games-name-version-icon-and-window)), then export again. Linux shows its default icon, and Finder shows the program's own: make a Mac app with an `.icns` for that. |
| An old save is gone after an update | The `slug` changed. Saves are kept by slug. |
| The program will not run after unzipping (Linux, macOS) | The zip lost the "can run" permission: `chmod +x <program>`, and zip with `zip -ry`, `ditto` or `tar` next time. |
