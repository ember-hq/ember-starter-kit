# The editor bridge: Claude in the editor you have open

The bridge lets Claude Code, or any other MCP client, work in the Ember
editor window you have open. What it changes appears in your window at
once; each change is one step of the editor's undo (Cmd+Z takes it back)
and a line in Output. It is off until you turn it on, and only for that
window.

## Set up once

Tell your MCP client how to start Ember's MCP server, `ember-editor mcp`.
For Claude Code:

```bash
claude mcp add ember -- ember-editor mcp
```

`ember-editor` must be the editor's program: on your `PATH`, or give its
full path (`claude mcp add ember -- /path/to/ember-editor mcp`). When the
bridge is on, Output shows that command with the editor's own path. In
this repository, `cargo build -p ember-editor` makes it in
`target/debug/ember-editor`.

Other clients take the same command in their settings, for example:

```json
{ "mcpServers": { "ember": { "command": "ember-editor", "args": ["mcp"] } } }
```

## Each time

1. Open your game in the editor.
2. Choose **Run > Editor Bridge (MCP)**. A chip appears in the menu bar:
   `● Bridge on · K7QF2-M2XAB-9TZDH-3PW0Q`, the token of this session.
   When a client connects, the chip turns violet and names it.
3. Ask Claude to work on the scene. It finds the editor by itself.

To stop, click the chip or choose the menu item again. Closing the game
or the editor stops it too. A new session gets a new token.

## What a client can do

| Tool | What it does |
|---|---|
| `editor_status` | The game, the open scene, unsaved changes, playing or not, the selection |
| `scene_tree` | The scene's nodes (paths, classes, scripts), with their properties if asked |
| `inspect_node` | One node: properties, script values, groups, connections, children |
| `get_selection`, `select_nodes` | What you have selected; select nodes to show them |
| `run_luau` | Luau with the `editor` table on the open scene: **one undo step per call** |
| `viewport_picture` | A PNG of the viewport: the edit view, or the game while it plays |
| `read_output` | The last lines of Output |
| `play_game`, `stop_game` | Play (the main scene, or the open one) and Stop |
| `game_console` | A line of Luau in the running game, as the Console tab |
| `undo`, `redo` | As Cmd+Z and Shift+Cmd+Z |

Nothing is saved unless the client calls `editor.save()` in Luau, or you
save. Selecting is noted in Output but is not an undo step. While the game
plays, editing tools are refused, as the editor's panels are.

## Safety

- **Off by default**, and on for one editor window and one game.
- **This machine only.** It listens on `127.0.0.1`, on a port the system
  picks. A connection from elsewhere is dropped.
- **A token per session.** 100 random bits, shown on the chip and in
  Output. `ember-editor mcp` reads it from a session file in the editor's
  config folder (`bridge/<pid>.json`, readable by you only), so you do not
  paste it. Five connections with a wrong token turn the bridge off.
- **No shell, no files.** The bridge reaches no shell (the Shell tab is not
  reachable), no file outside the game folder, and runs no script that a
  scene or project file names: only the Luau the client sends, in the same
  sandbox as the editor's console (no `os`, `io`, `require`, network).
  Play runs the game's own scripts, as the Play button does.
- **Seen and undone.** While a client is connected the chip says so. Every
  change is an undo step and a line in Output.
- The editor never asks for, stores or logs a password.

Any program running as you can read the session file. Such a program can
already change your game's files, so the bridge gives it nothing more; the
token keeps out other users of the machine and web pages.

## By hand

If the client cannot read the session file (another user, a container),
give it the port and token from the chip and Output:

```bash
EMBER_BRIDGE_PORT=52817 EMBER_BRIDGE_TOKEN=K7QF2-M2XAB-9TZDH-3PW0Q ember-editor mcp
```

With several editors open with the bridge on, `ember-editor mcp` takes the
one whose game folder holds its current folder, else the newest.
`EMBER_EDITOR_HOME` moves the editor's config folder, and the session
files with it.

## Protocol

`ember-editor mcp` speaks MCP over stdio, one JSON-RPC message a line:
the current revision `2026-07-28` (`server/discover`, the version in each
request's `_meta`) and the `initialize` revisions `2025-11-25`,
`2025-06-18`, `2025-03-26` and `2024-11-05`. It connects to the editor on
the first tool call, and again after the editor restarts. The design is
ADR-103.
