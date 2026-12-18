//! `ember-editor mcp` (D6, ADR-103): the MCP server an MCP client
//! launches (`claude mcp add ember -- ember-editor mcp`). It speaks MCP's
//! JSON-RPC on stdin and stdout, one message a line, and forwards each
//! tool call to the editor window whose bridge the user turned on
//! ([`crate::bridge`]).
//!
//! - **Both eras of MCP.** The current revision, `2026-07-28`, carries
//!   its version in each request's `_meta` and has `server/discover`;
//!   the revisions before it (`2025-11-25` back to `2024-11-05`) open
//!   with `initialize`. Both are answered.
//! - **It starts with no editor.** The tools are listed at once; a call
//!   connects then (and again after the editor restarts), and says what
//!   to do while the bridge is off.
//! - **Finding the editor.** The session files of running bridges, in
//!   the editor's config folder, readable by the user only: the one
//!   whose game holds the current folder, else the newest. Or
//!   `EMBER_BRIDGE_PORT` and `EMBER_BRIDGE_TOKEN`, the token as the
//!   editor shows it.
//! - It reads no other file, starts no program, and writes nothing but
//!   MCP messages on stdout.

use crate::bridge::{self, Lines, PROTOCOL, SessionFile};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// The current MCP revision, answered statelessly.
pub const MODERN: &str = "2026-07-28";
/// The revisions that open with `initialize`, newest first.
pub const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// MCP's error for a version the server does not speak.
pub const UNSUPPORTED_VERSION: i64 = -32022;

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";

/// What the server tells the model about itself.
pub const INSTRUCTIONS: &str = "\
These tools work in the Ember game editor window the user has open, live: what you change \
appears in their window at once and is one undo step there (they undo it with Cmd+Z). \
Start with editor_status, then scene_tree. Edit with run_luau (the editor's `editor` Luau \
table); look with viewport_picture; read errors with read_output. Nothing is saved until \
`editor.save()`: leave saving to the user unless they ask. While the game plays \
(play_game), editing is off: use game_console, then stop_game. If a tool says the bridge \
is off, ask the user to choose Run > Editor Bridge (MCP) in the editor.";

/// How the server finds the editor.
#[derive(Debug, Clone, PartialEq)]
pub enum Connect {
    /// Session files in this folder.
    Sessions(PathBuf),
    /// A port and a token given by hand.
    Given { port: u16, token: String },
}

impl Connect {
    /// From `EMBER_BRIDGE_PORT` and `EMBER_BRIDGE_TOKEN` if both are set,
    /// else the session files in [`bridge::sessions_dir`].
    pub fn from_env() -> Result<Self, String> {
        let port = std::env::var("EMBER_BRIDGE_PORT").ok();
        let token = std::env::var("EMBER_BRIDGE_TOKEN").ok();
        match (port, token) {
            (Some(port), Some(token)) => Ok(Self::Given {
                port: port
                    .trim()
                    .parse()
                    .map_err(|_| format!("EMBER_BRIDGE_PORT is not a port: {port}"))?,
                token,
            }),
            (None, None) => Ok(Self::Sessions(bridge::sessions_dir())),
            _ => Err("set both EMBER_BRIDGE_PORT and EMBER_BRIDGE_TOKEN, or neither".into()),
        }
    }
}

/// One tool: its name, the bridge op it calls, and what the model reads.
struct Tool {
    name: &'static str,
    title: &'static str,
    op: &'static str,
    read_only: bool,
    description: String,
    schema: Value,
}

fn no_args() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn tools() -> Vec<Tool> {
    let mut editor_api = String::new();
    for (_, signature, doc) in ember_script::editor::ENTRIES {
        editor_api += &format!("\n- {signature}: {doc}");
    }
    let path_note = "Node paths are from the scene's root: `.` is the root, `Player` its child, `Room/Shelves` below that.";
    vec![
        Tool {
            name: "editor_status",
            title: "Editor status",
            op: "status",
            read_only: true,
            description: "What the Ember editor window has open, right now: the game, the open \
                scene (path from the game folder), whether it has unsaved changes, whether the game \
                is playing (and which scene), the selected nodes' paths, the node count, whether \
                undo/redo are possible, the game's screen size, and the editor's status-bar text. \
                Call it first; it is cheap. If the bridge is off or no editor is open, it says so."
                .into(),
            schema: no_args(),
        },
        Tool {
            name: "scene_tree",
            title: "Scene tree",
            op: "tree",
            read_only: true,
            description: format!(
                "The open scene's nodes in outline order (the scene as edited, also while the game \
                 plays). Each node: path, name, class, depth below `under`, and when they apply \
                 script (file), instance (the scene it instances), locked (inside an instance: \
                 not editable), selected, groups. With properties=true each node also has every \
                 property as a Luau literal (`vec2(40, 200)`, `\"art/bat.png\"`, `true`) and its \
                 script's values: much longer, so prefer inspect_node for one node. {path_note}"
            ),
            schema: json!({
                "type": "object",
                "properties": {
                    "under": { "type": "string", "description": "Only this node and the nodes below it. Default `.` (the whole scene)." },
                    "properties": { "type": "boolean", "description": "Add every node's properties. Default false." }
                },
                "additionalProperties": false
            }),
        },
        Tool {
            name: "inspect_node",
            title: "Inspect a node",
            op: "inspect",
            read_only: true,
            description: format!(
                "Everything about one node of the open scene: class, every property as a Luau \
                 literal (what the inspector shows), its script and the values the scene gives \
                 the script's exports, groups, the properties an instance overrides, the \
                 connections from and to it, and its children's paths. {path_note}"
            ),
            schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "The node's path, e.g. `Player` or `Room/Shelves`; `.` for the root." } },
                "required": ["path"],
                "additionalProperties": false
            }),
        },
        Tool {
            name: "get_selection",
            title: "Get the selection",
            op: "selection",
            read_only: true,
            description: "The paths of the nodes selected in the editor, the primary one first \
                (the one the inspector shows). Empty when nothing is selected. The user may \
                select nodes to show you what they mean."
                .into(),
            schema: no_args(),
        },
        Tool {
            name: "select_nodes",
            title: "Select nodes",
            op: "select",
            read_only: false,
            description: format!(
                "Select nodes in the editor, as clicking in the outline does: the first path \
                 becomes the primary selection (the inspector shows it), the rest are added. An \
                 empty list clears the selection. Selecting changes nothing in the scene and is \
                 not an undo step; it is noted in Output. Fails on an unknown path, selecting \
                 nothing. {path_note}"
            ),
            schema: json!({
                "type": "object",
                "properties": { "paths": { "type": "array", "items": { "type": "string" }, "description": "Node paths; [] clears." } },
                "required": ["paths"],
                "additionalProperties": false
            }),
        },
        Tool {
            name: "run_luau",
            title: "Run Luau on the scene",
            op: "run_luau",
            read_only: false,
            description: format!(
                "Run Luau code on the open scene, in the editor's console VM, with the `editor` \
                 table. Changes appear in the user's window at once. Everything one call changes \
                 is ONE undo step in the editor (Cmd+Z, or the undo tool, takes it all back) and \
                 one line in Output. A call that fails half way keeps what it did before the \
                 failing line (the failing `editor` call itself is undone): check the result's \
                 error and undo if needed. Nothing is written to disk unless the code calls \
                 `editor.save()`. Returns: printed (what print wrote), value (the last \
                 expression, as Luau writes it), error, undo_step (true if the scene changed), \
                 scene, unsaved. Limits: 10 s per call; the sandbox has no `os`, `io`, `require`, \
                 files or network; paths in `editor` calls are inside the game folder; refused \
                 while the game plays (use game_console). Variables persist between calls (the \
                 same VM as the editor's Console tab, which shows your calls). {path_note} \
                 Values are written as inspect_node shows them: vec2(x, y), numbers, strings, \
                 booleans, colours as {{ r = 1, g = 0.5, b = 0, a = 1 }}. Helpers: spawn(class_or_scene, at?) adds a node \
                 under the root; scene(path?) opens or names the scene.\n\nThe `editor` table:{editor_api}\n\n\
                 Every class and property: `ember-editor classes --json` in a shell, or \
                 inspect_node on a node of that class."
            ),
            schema: json!({
                "type": "object",
                "properties": { "code": { "type": "string", "description": "Luau source; several lines are fine. An expression's value is returned." } },
                "required": ["code"],
                "additionalProperties": false
            }),
        },
        Tool {
            name: "viewport_picture",
            title: "Picture of the viewport",
            op: "picture",
            read_only: true,
            description: "A PNG of the editor's viewport as the user sees it this frame: the edit \
                view of the open scene (with the selection's outline and handles, and the game's \
                screen framed), or the running game while it plays. Panels over the viewport \
                (Output, menus) are not in it. It is the window's own pixels, so a Retina \
                screen gives twice the size; it is shrunk by a whole factor to at most max_side \
                pixels on its longer side (default 1024). Returns the image and a line saying \
                what it shows."
                .into(),
            schema: json!({
                "type": "object",
                "properties": { "max_side": { "type": "integer", "minimum": 64, "maximum": 4096, "description": "Longest side in pixels. Default 1024." } },
                "additionalProperties": false
            }),
        },
        Tool {
            name: "read_output",
            title: "Read Output",
            op: "output",
            read_only: true,
            description: "The last lines of the editor's Output panel, oldest first, each with \
                its kind: print (a game script's print), error (a script error, often \
                `scripts/x.luau:12: message`), warning, info (the editor's own notes, the \
                bridge's log). Output is cleared each time the game starts playing. Returns \
                lines, total (lines held) and playing."
                .into(),
            schema: json!({
                "type": "object",
                "properties": { "last": { "type": "integer", "minimum": 1, "maximum": 500, "description": "How many lines. Default 50." } },
                "additionalProperties": false
            }),
        },
        Tool {
            name: "play_game",
            title: "Play",
            op: "play",
            read_only: false,
            description: "Start the game in the editor's viewport, as the Play button does. \
                scene `main` (default) plays the game's main scene from its file, as F5; \
                `current` plays the open scene as edited, unsaved changes included, as F6. \
                The game runs its own scripts, sandboxed as in the player. While it plays, \
                editing tools are refused; use game_console, viewport_picture and read_output, \
                then stop_game. Output is cleared when it starts. Returns the status; fails with \
                the reason if the game cannot start."
                .into(),
            schema: json!({
                "type": "object",
                "properties": { "scene": { "type": "string", "enum": ["main", "current"], "description": "Default main." } },
                "additionalProperties": false
            }),
        },
        Tool {
            name: "stop_game",
            title: "Stop",
            op: "stop",
            read_only: false,
            description: "Stop the running game; the editor goes back to the scene as edited \
                (what the game changed while running is dropped). Returns the status."
                .into(),
            schema: no_args(),
        },
        Tool {
            name: "game_console",
            title: "Console in the running game",
            op: "console",
            read_only: false,
            description: "Run Luau in the running game, as the editor's Console tab does while \
                playing (call play_game first). The code sees the game's globals (`tree`, \
                `input`, `perf`…) and `root`, the scene's root node; `tree.find(\"Player\")` \
                reaches a node. Helpers: scene(path) changes scene, spawn(what, at?), pause(), \
                resume(), speed(scale). Changes last until the game stops; they are not undo \
                steps and never reach the scene file. Returns printed, value (as Luau writes \
                it), error, and script_errors the line caused in the game. 10 s limit, same \
                sandbox as the game's scripts."
                .into(),
            schema: json!({
                "type": "object",
                "properties": { "code": { "type": "string", "description": "Luau source." } },
                "required": ["code"],
                "additionalProperties": false
            }),
        },
        Tool {
            name: "undo",
            title: "Undo",
            op: "undo",
            read_only: false,
            description: "Undo the editor's last change, as Cmd+Z: a run_luau call is one step, \
                but the user's own edits are steps too, so check editor_status or scene_tree \
                first. Returns done (false if there was nothing), can_undo, can_redo, unsaved. \
                Refused while the game plays."
                .into(),
            schema: no_args(),
        },
        Tool {
            name: "redo",
            title: "Redo",
            op: "redo",
            read_only: false,
            description: "Redo the step undo took back last, as Shift+Cmd+Z; any new change \
                after an undo clears what could be redone. Returns done (false if there was \
                nothing), can_undo, can_redo, unsaved. Refused while the game plays."
                .into(),
            schema: no_args(),
        },
    ]
}

/// The tools as `tools/list` gives them.
pub fn tool_list() -> Vec<Value> {
    tools()
        .into_iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": t.schema,
                "annotations": {
                    "title": t.title,
                    "readOnlyHint": t.read_only,
                    "destructiveHint": false,
                    "openWorldHint": false,
                },
            })
        })
        .collect()
}

/// A connection to an editor's bridge.
struct Link {
    out: TcpStream,
    lines: Lines,
    next: u64,
}

/// What a call to the editor gave: its result, or why not.
enum Sent {
    Done(Result<Value, String>),
    /// The request could not be written: nothing ran.
    Unsent,
}

impl Link {
    fn open(port: u16, token: &str, client: &str) -> Result<Self, String> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
            .map_err(|e| format!("no editor answers on port {port}: {e}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
        let mut out = stream.try_clone().map_err(|e| e.to_string())?;
        let mut lines = Lines::new(stream);
        writeln!(
            out,
            "{}",
            json!({ "bridge": PROTOCOL, "token": token, "client": client })
        )
        .map_err(|e| e.to_string())?;
        let never = AtomicBool::new(false);
        let reply = lines
            .next(&never, Some(Instant::now() + bridge::HELLO_TIME))?
            .ok_or("the editor closed the connection")?;
        let reply: Value = serde_json::from_str(&reply).map_err(|_| "not a bridge's answer")?;
        if reply["ok"] != true {
            return Err(reply["error"]
                .as_str()
                .unwrap_or("the editor refused the connection")
                .to_string());
        }
        Ok(Self {
            out,
            lines,
            next: 1,
        })
    }

    fn call(&mut self, op: &str, args: &Value) -> Sent {
        let id = self.next;
        self.next += 1;
        if writeln!(self.out, "{}", json!({ "id": id, "op": op, "args": args })).is_err() {
            return Sent::Unsent;
        }
        let never = AtomicBool::new(false);
        let deadline = Instant::now() + bridge::REPLY_TIME + Duration::from_secs(5);
        loop {
            let line = match self.lines.next(&never, Some(deadline)) {
                Ok(Some(line)) => line,
                Ok(None) => return Sent::Done(Err(LOST.into())),
                Err(e) => return Sent::Done(Err(format!("{LOST} ({e})"))),
            };
            let Ok(reply) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if reply["id"] != id {
                continue;
            }
            return Sent::Done(if reply["ok"] == true {
                Ok(reply["result"].clone())
            } else {
                Err(reply["error"]
                    .as_str()
                    .unwrap_or("the editor failed")
                    .to_string())
            });
        }
    }
}

const LOST: &str = "the connection to the editor was lost during the call; it may or may not \
    have run: check with editor_status";

/// What a call says while no editor can be reached.
pub const BRIDGE_OFF: &str = "The Ember editor cannot be reached: no editor window has its \
    bridge on. Ask the user to open their game in the Ember editor and choose Run > Editor \
    Bridge (MCP) (the menu bar then shows a chip with the session's token), then call the tool \
    again.";

/// The MCP server: one message in, at most one out.
pub struct Server {
    connect: Connect,
    link: Option<Link>,
    /// The client's name, from `initialize` or `_meta`, sent to the
    /// editor to show.
    client: String,
    /// The folder the client started us in: its game's editor is
    /// preferred.
    here: Option<PathBuf>,
}

impl Server {
    pub fn new(connect: Connect) -> Self {
        Self {
            connect,
            link: None,
            client: String::new(),
            here: std::env::current_dir().ok(),
        }
    }

    /// The answer to one line from the client, if it needs one.
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let message: Value = match serde_json::from_str(line) {
            Ok(m) => m,
            Err(_) => return Some(error(Value::Null, -32700, "Parse error", None)),
        };
        let method = message["method"].as_str()?;
        // A notification (no id) is not answered.
        let id = message.get("id")?.clone();
        let params = &message["params"];
        let meta = &params["_meta"];
        if let Some(name) = meta[META_CLIENT]["name"].as_str() {
            self.client = name.into();
        }
        let modern = match meta[META_VERSION].as_str() {
            Some(MODERN) => true,
            Some(other) => {
                return Some(error(
                    id,
                    UNSUPPORTED_VERSION,
                    "Unsupported protocol version",
                    Some(json!({ "supported": supported(), "requested": other })),
                ));
            }
            None => false,
        };
        let result = match method {
            "initialize" => {
                if let Some(name) = params["clientInfo"]["name"].as_str() {
                    self.client = name.into();
                }
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = if LEGACY.contains(&asked) {
                    asked
                } else {
                    LEGACY[0]
                };
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS,
                })
            }
            "server/discover" => json!({
                "supportedVersions": supported(),
                "capabilities": { "tools": {} },
                "_meta": { "io.modelcontextprotocol/serverInfo": server_info() },
                "instructions": INSTRUCTIONS,
            }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tool_list() }),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let Some(tool) = tools().into_iter().find(|t| t.name == name) else {
                    return Some(error(id, -32602, &format!("Unknown tool: {name}"), None));
                };
                let args = match &params["arguments"] {
                    Value::Null => json!({}),
                    Value::Object(_) => params["arguments"].clone(),
                    _ => {
                        return Some(error(id, -32602, "`arguments` must be an object", None));
                    }
                };
                self.call_tool(&tool, &args)
            }
            _ => {
                return Some(error(
                    id,
                    -32601,
                    &format!("Method not found: {method}"),
                    None,
                ));
            }
        };
        let mut result = result;
        if modern && let Value::Object(map) = &mut result {
            map.insert("resultType".into(), json!("complete"));
        }
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
    }

    /// Run a tool through the editor: an MCP tool result.
    fn call_tool(&mut self, tool: &Tool, args: &Value) -> Value {
        match self.send(tool.op, args) {
            Ok(result) => tool_result(tool.name, result),
            Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
        }
    }

    /// `op` on the editor, connecting first if needed; once more on a
    /// fresh connection if the request could not be written.
    fn send(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        for _ in 0..2 {
            if self.link.is_none() {
                self.link = Some(self.open()?);
            }
            let Some(link) = self.link.as_mut() else {
                continue;
            };
            match link.call(op, args) {
                Sent::Done(Ok(v)) => return Ok(v),
                Sent::Done(Err(e)) => {
                    if e.starts_with(LOST) {
                        self.link = None;
                    }
                    return Err(e);
                }
                Sent::Unsent => self.link = None,
            }
        }
        Err(BRIDGE_OFF.into())
    }

    /// Connect to an editor: the one given, or the session files' best.
    fn open(&self) -> Result<Link, String> {
        let client = if self.client.is_empty() {
            "an MCP client"
        } else {
            &self.client
        };
        let candidates: Vec<(u16, String)> = match &self.connect {
            Connect::Given { port, token } => vec![(*port, token.clone())],
            Connect::Sessions(dir) => self
                .ranked(bridge::read_sessions(dir))
                .into_iter()
                .map(|s| (s.port, s.token))
                .collect(),
        };
        let mut refused = None;
        for (port, token) in candidates {
            match Link::open(port, &token, client) {
                Ok(link) => return Ok(link),
                // A stale file (the editor crashed) answers nothing.
                Err(e) if e.starts_with("no editor answers") => {}
                Err(e) => refused = Some(e),
            }
        }
        Err(match refused {
            Some(e) => format!("The editor refused the connection: {e}"),
            None => BRIDGE_OFF.into(),
        })
    }

    /// The editors whose game holds the current folder first, then the
    /// newest.
    fn ranked(&self, sessions: Vec<(PathBuf, SessionFile)>) -> Vec<SessionFile> {
        let (mut mine, others): (Vec<SessionFile>, Vec<SessionFile>) = sessions
            .into_iter()
            .map(|(_, s)| s)
            .partition(|s| match (&self.here, &s.project) {
                (Some(here), Some(game)) => here.starts_with(game),
                _ => false,
            });
        mine.extend(others);
        mine
    }
}

/// The versions this server speaks, newest first.
fn supported() -> Vec<&'static str> {
    std::iter::once(MODERN)
        .chain(LEGACY.iter().copied())
        .collect()
}

fn server_info() -> Value {
    json!({ "name": "ember-editor", "title": "Ember editor bridge", "version": env!("CARGO_PKG_VERSION") })
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> String {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string()
}

/// The editor's answer as an MCP tool result: a picture as image
/// content, the rest as JSON text. A Luau error is a tool error.
fn tool_result(tool: &str, result: Value) -> Value {
    if let Some(png) = result["png"].as_str() {
        let text = format!(
            "{}×{} PNG of {}.",
            result["width"],
            result["height"],
            result["shows"].as_str().unwrap_or("the viewport")
        );
        return json!({
            "content": [
                { "type": "image", "data": png, "mimeType": "image/png" },
                { "type": "text", "text": text },
            ]
        });
    }
    let failed = matches!(tool, "run_luau" | "game_console") && !result["error"].is_null();
    let text = serde_json::to_string_pretty(&result).unwrap_or_default();
    json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
}

/// `ember-editor mcp`: serve on stdin and stdout until stdin closes.
pub fn run() -> i32 {
    let connect = match Connect::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ember-editor mcp: {e}");
            return 2;
        }
    };
    let mut server = Server::new(connect);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = server.handle(&line)
            && (writeln!(stdout, "{answer}").is_err() || stdout.flush().is_err())
        {
            break;
        }
    }
    0
}
