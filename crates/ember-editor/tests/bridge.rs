//! D6 (ADR-103), headless: the editor bridge. The window is a
//! `SceneLoop` on mock servers stepped by this thread; MCP requests go
//! through `ember_editor::mcp::Server` on another thread, over a real
//! loopback connection, as `ember-editor mcp` sends them.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{MainLoop, Variant};
use ember_editor::Document;
use ember_editor::app::{EditorApp, EditorCommand, MenuBar, build_app_tree, panel};
use ember_editor::bridge::{self, MAX_FAILURES, PROTOCOL, SessionAt};
use ember_editor::mcp::{self, Connect, Server};
use ember_editor::play::OutputLine;
use ember_input::{Input, InputSink};
use ember_scene::SceneLoop;
use ember_servers::{MockAudio, MockRenderer};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(
    format: 1,
    name: "Bridge",
    slug: "bridge",
    window: (width: 320, height: 180),
    main_scene: "main.escene",
)"#;

const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
    (name: "Player", class: "Sprite", parent: ".", properties: { "position": Vec2(40.0, 200.0) }),
    (name: "Room", class: "Node2D", parent: "."),
    (name: "Shelves", class: "Node2D", parent: "Room"),
])"#;

const SCRIPT: &str =
    "export = { lives = 3 }\nfunction ready(self)\n  print(\"hello from the game\")\nend\n";

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-bridge-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project() -> PathBuf {
    let dir = temp("game");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), SCRIPT).unwrap();
    dir
}

/// An editor on the test game; its bridge writes session files in
/// `sessions` (not the user's config folder).
fn editor(sessions: &Path) -> Editor {
    let dir = project();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc).with_project(dir, "Bridge".into());
    app.bridge.at = Some(SessionAt::In(sessions.to_path_buf()));
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 1100.0, 700.0),
    );
    assert!(e.init());
    e.draw();
    settle(&mut e);
    e
}

fn step(e: &mut Editor) {
    e.set_input(Input::default());
    e.process(1.0 / 60.0);
    e.draw();
}

fn settle(e: &mut Editor) {
    for _ in 0..3 {
        step(e);
    }
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn app_mut(e: &mut Editor) -> &mut EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get_as_mut::<EditorApp>(root).unwrap()
}

fn bridge_on(e: &mut Editor) {
    app_mut(e).request(EditorCommand::ToggleBridge);
    settle(e);
    assert!(app(e).bridge.is_on(), "{}", app(e).status);
}

/// Run `server` on `lines` on another thread while the editor runs
/// frames here, as the window does; the answers, one per line.
fn talk(e: &mut Editor, server: Server, lines: Vec<Value>) -> (Server, Vec<Option<Value>>) {
    let worker = std::thread::spawn(move || {
        let mut server = server;
        let answers: Vec<Option<Value>> = lines
            .iter()
            .map(|l| {
                server
                    .handle(&l.to_string())
                    .map(|a| serde_json::from_str(&a).expect("an answer is JSON"))
            })
            .collect();
        (server, answers)
    });
    while !worker.is_finished() {
        step(e);
        std::thread::sleep(Duration::from_millis(1));
    }
    settle(e);
    worker.join().unwrap()
}

fn call(name: &str, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": args } })
}

/// One tool call on a server that has said `initialize` as `client`.
fn tool(e: &mut Editor, sessions: &Path, name: &str, args: Value) -> Value {
    let server = Server::new(Connect::Sessions(sessions.to_path_buf()));
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test-client", "version": "1" } } });
    let (_, answers) = talk(e, server, vec![hello, call(name, args)]);
    answers[1].clone().unwrap()["result"].clone()
}

/// The JSON text of a tool result.
fn text(result: &Value) -> Value {
    let t = result["content"][0]["text"].as_str().expect("text content");
    serde_json::from_str(t).unwrap_or_else(|_| json!(t))
}

fn output(e: &Editor) -> Vec<String> {
    app(e).output.iter().map(|l| l.text().to_string()).collect()
}

#[test]
fn the_bridge_is_off_by_default_and_a_call_says_how_to_turn_it_on() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    assert!(!app(&e).bridge.is_on());
    assert!(
        bridge::read_sessions(&sessions).is_empty(),
        "no session file"
    );
    let menu = panel::<MenuBar>(&e.tree).unwrap().clone();
    assert!(!e.tree.get(menu.bridge).unwrap().visible(), "no chip");

    // The MCP server starts and lists its tools with no editor reachable.
    let server = Server::new(Connect::Sessions(sessions.clone()));
    let lines = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "c", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        call("editor_status", json!({})),
    ];
    let (_, answers) = talk(&mut e, server, lines);
    assert!(answers[1].is_none(), "a notification is not answered");
    assert!(answers[2].as_ref().unwrap()["result"]["tools"].is_array());
    let result = &answers[3].as_ref().unwrap()["result"];
    assert_eq!(result["isError"], true);
    let says = result["content"][0]["text"].as_str().unwrap();
    assert!(says.contains("Run > Editor Bridge (MCP)"), "{says}");
}

#[test]
fn mcp_answers_both_eras_of_the_protocol() {
    let mut s = Server::new(Connect::Sessions(temp("none")));
    let ask = |s: &mut Server, v: Value| -> Value {
        serde_json::from_str(&s.handle(&v.to_string()).expect("an answer")).unwrap()
    };
    // Legacy: initialize echoes a version it speaks, else its newest.
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "ember-editor");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(r["result"].get("resultType").is_none());
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }),
    );
    assert_eq!(r["result"]["protocolVersion"], mcp::LEGACY[0]);
    // Modern: per-request _meta, server/discover, resultType.
    let meta = json!({ "io.modelcontextprotocol/protocolVersion": mcp::MODERN,
        "io.modelcontextprotocol/clientInfo": { "name": "modern", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {} });
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": { "_meta": meta } }),
    );
    assert_eq!(r["id"], "d");
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["supportedVersions"][0], mcp::MODERN);
    assert!(
        r["result"]["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!("2025-11-25"))
    );
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": { "_meta": meta } }),
    );
    assert_eq!(r["result"]["resultType"], "complete");
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": { "_meta": { "io.modelcontextprotocol/protocolVersion": "2030-01-01" } } }),
    );
    assert_eq!(r["error"]["code"], mcp::UNSUPPORTED_VERSION);
    assert_eq!(r["error"]["data"]["requested"], "2030-01-01");
    // Errors.
    let r: Value = serde_json::from_str(&s.handle("{not json").unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32700);
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }),
    );
    assert_eq!(r["error"]["code"], -32601);
    let r = ask(&mut s, call("no_such_tool", json!({})));
    assert_eq!(r["error"]["code"], -32602);
    let r = ask(
        &mut s,
        json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }),
    );
    assert_eq!(r["result"], json!({}));
}

#[test]
fn the_tools_are_described_and_none_reaches_a_shell_or_a_file() {
    let tools = mcp::tool_list();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "editor_status",
            "scene_tree",
            "inspect_node",
            "get_selection",
            "select_nodes",
            "run_luau",
            "viewport_picture",
            "read_output",
            "play_game",
            "stop_game",
            "game_console",
            "undo",
            "redo"
        ]
    );
    for t in &tools {
        let d = t["description"].as_str().unwrap();
        assert!(d.len() > 120, "{} is described: {d}", t["name"]);
        assert_eq!(t["inputSchema"]["type"], "object");
        let n = t["name"].as_str().unwrap();
        assert!(!n.contains("shell") && !n.contains("file") && !n.contains("exec"));
    }
    // run_luau lists the whole `editor` table.
    let luau = tools.iter().find(|t| t["name"] == "run_luau").unwrap();
    for (name, _, _) in ember_script::editor::ENTRIES {
        assert!(
            luau["description"]
                .as_str()
                .unwrap()
                .contains(&format!("editor.{name}")),
            "{name}"
        );
    }
    // The ops the editor takes: no shell, no file, no script by name.
    for op in bridge::OPS {
        assert!(!["shell", "file", "exec", "run_file"].contains(op));
    }
}

/// A raw connection: the greeting with `token`, and the first answer.
fn greet(port: u16, line: &str) -> (TcpStream, Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    writeln!(s, "{line}").unwrap();
    let mut answer = String::new();
    BufReader::new(s.try_clone().unwrap())
        .read_line(&mut answer)
        .unwrap();
    (s, serde_json::from_str(&answer).unwrap_or(Value::Null))
}

#[test]
fn turned_on_it_listens_on_loopback_with_a_token_in_a_private_file() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let (port, token, addr) = {
        let b = app(&e).bridge.bridge.as_ref().unwrap();
        (b.port, b.token.clone(), b.addr)
    };
    assert!(addr.ip().is_loopback(), "{addr}");
    let found = bridge::read_sessions(&sessions);
    assert_eq!(found.len(), 1);
    let (file, session) = &found[0];
    assert_eq!(
        (session.port, session.token.as_str()),
        (port, token.as_str())
    );
    assert_eq!(session.game.as_deref(), Some("Bridge"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only the user reads it");
        let dir = std::fs::metadata(&sessions).unwrap().permissions().mode();
        assert_eq!(dir & 0o777, 0o700);
    }
    // The token is on screen: the chip and Output.
    let menu = panel::<MenuBar>(&e.tree).unwrap().clone();
    assert!(e.tree.get(menu.bridge).unwrap().visible());
    let chip = e
        .tree
        .get(menu.bridge)
        .unwrap()
        .get_property("text")
        .unwrap();
    assert!(
        matches!(&chip, Variant::String(t) if t.contains(&token)),
        "{chip:?}"
    );
    assert!(output(&e).iter().any(|l| l.contains(&token)));

    // Wrong, missing, and not-a-bridge greetings are refused.
    let wrong = json!({ "bridge": PROTOCOL, "token": "AAAAA-AAAAA-AAAAA-AAAAA", "client": "x" });
    let (_, answer) = greet(port, &wrong.to_string());
    assert_eq!(answer["ok"], false);
    let (_, answer) = greet(
        port,
        &json!({ "bridge": PROTOCOL, "client": "x" }).to_string(),
    );
    assert_eq!(answer["ok"], false);
    let (_, answer) = greet(port, "GET / HTTP/1.1");
    assert_eq!(answer["ok"], false);
    settle(&mut e);
    assert!(app(&e).bridge.is_on(), "three failures are not enough");
    assert!(
        output(&e)
            .iter()
            .any(|l| l.contains("refused a client with a wrong token"))
    );

    // The right one, written as the user might paste it.
    let right = json!({ "bridge": PROTOCOL, "token": token.to_lowercase(), "client": "raw" });
    let (mut s, answer) = greet(port, &right.to_string());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["game"], "Bridge");
    // An op the bridge does not have (a shell) is refused by name.
    writeln!(
        s,
        "{}",
        json!({ "id": 1, "op": "shell", "args": { "cmd": "ls" } })
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(s.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["ok"], false);
    assert!(answer["error"].as_str().unwrap().contains("unknown op"));
    drop(s);

    // A wrong token given by hand: the tool says the editor refused.
    let server = Server::new(Connect::Given {
        port,
        token: "WRONG".into(),
    });
    let (_, answers) = talk(&mut e, server, vec![call("editor_status", json!({}))]);
    let result = &answers[0].as_ref().unwrap()["result"];
    assert_eq!(result["isError"], true);
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("refused")
    );

    // Turned off: the file goes and nothing listens.
    app_mut(&mut e).request(EditorCommand::ToggleBridge);
    settle(&mut e);
    assert!(!app(&e).bridge.is_on());
    assert!(!file.exists());
    assert!(!e.tree.get(menu.bridge).unwrap().visible());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn five_wrong_tokens_turn_the_bridge_off() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let port = app(&e).bridge.bridge.as_ref().unwrap().port;
    for _ in 0..MAX_FAILURES {
        let wrong = json!({ "bridge": PROTOCOL, "token": "nope", "client": "x" });
        let _ = greet(port, &wrong.to_string());
    }
    settle(&mut e);
    assert!(!app(&e).bridge.is_on());
    assert!(output(&e).iter().any(|l| l.contains("wrong token")));
    assert!(bridge::read_sessions(&sessions).is_empty());
}

#[test]
fn a_luau_call_is_one_undo_step_and_a_line_in_output() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let steps = app(&e).doc.undo_stack().len();
    let code = "local a = editor.add(\"Sprite\", { name = \"Bone\", position = vec2(10, 20) })\n\
                editor.add(\"Node2D\", { name = \"Den\", parent = \"Room\" })\n\
                editor.set(\"Player\", \"position\", vec2(1, 2))\n\
                print(a)\n\
                return #editor.nodes()";
    let result = tool(&mut e, &sessions, "run_luau", json!({ "code": code }));
    assert_eq!(result["isError"], false, "{result}");
    let r = text(&result);
    assert_eq!(r["undo_step"], true);
    assert_eq!(r["printed"], json!(["Bone"]));
    assert_eq!(r["value"], "6");
    assert_eq!(r["unsaved"], true);
    let doc = &app(&e).doc;
    assert!(doc.find("Bone").is_some() && doc.find("Room/Den").is_some());
    assert_eq!(doc.undo_stack().len(), steps + 1, "one step for the call");
    assert!(
        output(&e)
            .iter()
            .any(|l| l.contains("Bridge · test-client: Luau") && l.contains("one undo step")),
        "{:?}",
        output(&e)
    );
    // Cmd+Z, as the user presses it, takes the whole call back.
    app_mut(&mut e).request(EditorCommand::Undo);
    settle(&mut e);
    let doc = &app(&e).doc;
    assert!(doc.find("Bone").is_none() && doc.find("Room/Den").is_none());
    assert_eq!(
        doc.tree()
            .get(doc.find("Player").unwrap())
            .unwrap()
            .get_property("position"),
        Some(Variant::Vec2(glam::Vec2::new(40.0, 200.0)))
    );
    // And the redo tool brings it back.
    let r = text(&tool(&mut e, &sessions, "redo", json!({})));
    assert_eq!(r["done"], true);
    assert!(app(&e).doc.find("Bone").is_some());

    // A failing call is a tool error; what it did before stays, as one step.
    let steps = app(&e).doc.undo_stack().len();
    let result = tool(
        &mut e,
        &sessions,
        "run_luau",
        json!({ "code": "editor.add(\"Node2D\", { name = \"Kept\" })\neditor.set(\"Nobody\", \"position\", vec2(0, 0))" }),
    );
    assert_eq!(result["isError"], true);
    let r = text(&result);
    assert!(r["error"].as_str().unwrap().contains("Nobody"), "{r}");
    assert_eq!(r["undo_step"], true);
    assert!(app(&e).doc.find("Kept").is_some());
    assert_eq!(app(&e).doc.undo_stack().len(), steps + 1);
    let r = text(&tool(&mut e, &sessions, "undo", json!({})));
    assert_eq!(r["done"], true);
    assert!(app(&e).doc.find("Kept").is_none());

    // Reading changes nothing.
    let steps = app(&e).doc.undo_stack().len();
    let r = text(&tool(
        &mut e,
        &sessions,
        "run_luau",
        json!({ "code": "editor.get(\"Player\", \"position\")" }),
    ));
    assert_eq!(r["value"], "vec2(1, 2)");
    assert_eq!(r["undo_step"], false);
    assert_eq!(app(&e).doc.undo_stack().len(), steps);
    // Nothing was saved.
    let on_disk = std::fs::read_to_string(app(&e).doc.path().unwrap()).unwrap();
    assert!(!on_disk.contains("Bone"));
}

#[test]
fn the_tree_the_selection_and_a_node_are_read_and_set() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let status = text(&tool(&mut e, &sessions, "editor_status", json!({})));
    assert_eq!(status["game"], "Bridge");
    assert_eq!(status["scene"], "main.escene");
    assert_eq!(status["playing"], false);
    assert_eq!(status["nodes"], 4);

    let tree = text(&tool(&mut e, &sessions, "scene_tree", json!({})));
    let paths: Vec<&str> = tree["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, [".", "Player", "Room", "Room/Shelves"]);
    assert_eq!(tree["nodes"][0]["script"], "scripts/main.luau");
    assert!(tree["nodes"][1].get("properties").is_none());
    let room = text(&tool(
        &mut e,
        &sessions,
        "scene_tree",
        json!({ "under": "Room", "properties": true }),
    ));
    assert_eq!(room["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(room["nodes"][1]["depth"], 1);
    assert!(room["nodes"][0]["properties"]["position"].is_string());

    let player = text(&tool(
        &mut e,
        &sessions,
        "inspect_node",
        json!({ "path": "Player" }),
    ));
    assert_eq!(player["class"], "Sprite");
    assert_eq!(player["properties"]["position"], "vec2(40, 200)");
    let bad = tool(
        &mut e,
        &sessions,
        "inspect_node",
        json!({ "path": "Nobody" }),
    );
    assert_eq!(bad["isError"], true);

    let r = text(&tool(
        &mut e,
        &sessions,
        "select_nodes",
        json!({ "paths": ["Room/Shelves", "Player"] }),
    ));
    assert_eq!(r["selection"], json!(["Room/Shelves", "Player"]));
    let shelves = app(&e).doc.find("Room/Shelves");
    assert_eq!(app(&e).selected, shelves);
    let r = text(&tool(&mut e, &sessions, "get_selection", json!({})));
    assert_eq!(r["selection"], json!(["Room/Shelves", "Player"]));
    assert!(
        output(&e)
            .iter()
            .any(|l| l.contains("selected Room/Shelves, Player"))
    );
    let r = text(&tool(
        &mut e,
        &sessions,
        "select_nodes",
        json!({ "paths": [] }),
    ));
    assert_eq!(r["selection"], json!([]));
    assert_eq!(app(&e).selected, None);
}

#[test]
fn the_viewport_comes_back_as_a_png() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let result = tool(
        &mut e,
        &sessions,
        "viewport_picture",
        json!({ "max_side": 256 }),
    );
    let image = &result["content"][0];
    assert_eq!(image["type"], "image", "{result}");
    assert_eq!(image["mimeType"], "image/png");
    // A PNG's signature, in base64.
    assert!(image["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    let says = result["content"][1]["text"].as_str().unwrap();
    assert!(says.contains("edit view of main.escene"), "{says}");
    let preview = app(&e).layout.preview();
    let factor = (preview.w.max(preview.h) / 256.0).ceil() as u32;
    assert!(
        says.starts_with(&format!("{}×", preview.w as u32 / factor)),
        "{says}"
    );
}

#[test]
fn play_the_console_and_stop_through_the_bridge() {
    let sessions = temp("sessions");
    let mut e = editor(&sessions);
    bridge_on(&mut e);
    let no = tool(
        &mut e,
        &sessions,
        "game_console",
        json!({ "code": "1 + 1" }),
    );
    assert_eq!(no["isError"], true);

    let status = text(&tool(
        &mut e,
        &sessions,
        "play_game",
        json!({ "scene": "current" }),
    ));
    assert_eq!(status["playing"], true, "{status}");
    assert!(app(&e).is_playing());
    let lines = text(&tool(
        &mut e,
        &sessions,
        "read_output",
        json!({ "last": 10 }),
    ));
    assert!(
        lines["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["kind"] == "print" && l["text"] == "hello from the game"),
        "{lines}"
    );

    // Editing is off while playing.
    let refused = tool(
        &mut e,
        &sessions,
        "run_luau",
        json!({ "code": "editor.remove(\"Player\")" }),
    );
    assert_eq!(refused["isError"], true);
    assert!(app(&e).doc.find("Player").is_some());

    let r = text(&tool(
        &mut e,
        &sessions,
        "game_console",
        json!({ "code": "root.lives + 1" }),
    ));
    assert_eq!(r["value"], "4", "{r}");
    assert!(
        app(&e)
            .console
            .lines
            .iter()
            .any(|l| l.text() == "root.lives + 1")
    );

    let picture = tool(&mut e, &sessions, "viewport_picture", json!({}));
    assert!(
        picture["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains("running game")
    );

    let status = text(&tool(&mut e, &sessions, "stop_game", json!({})));
    assert_eq!(status["playing"], false);
    assert!(!app(&e).is_playing());
    assert!(matches!(app(&e).output.last(), Some(OutputLine::Info(t)) if t.contains("Stop")));
}

#[test]
fn the_front_end_prefers_the_editor_of_its_own_folder() {
    // Two sessions in one folder: neither listens, so the error says the
    // bridge is off, and the stale files are left alone.
    let sessions = temp("sessions");
    for (pid, started) in [(1, 10), (2, 20)] {
        let s = bridge::SessionFile {
            protocol: PROTOCOL.into(),
            port: 1,
            token: "T".into(),
            pid,
            project: None,
            game: None,
            started,
        };
        std::fs::write(
            sessions.join(format!("{pid}.json")),
            serde_json::to_string(&s).unwrap(),
        )
        .unwrap();
    }
    let found = bridge::read_sessions(&sessions);
    assert_eq!(found.iter().map(|(_, s)| s.pid).collect::<Vec<_>>(), [2, 1]);
    let mut s = Server::new(Connect::Sessions(sessions.clone()));
    let r: Value = serde_json::from_str(
        &s.handle(&call("editor_status", json!({})).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(bridge::read_sessions(&sessions).len(), 2);
}

#[test]
fn mcp_is_a_command_that_takes_no_token_on_the_command_line() {
    use ember_editor::cli::Command;
    let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(Command::parse(&args("mcp")), Some(Ok(Command::Mcp)));
    assert!(matches!(
        Command::parse(&args("mcp --token ABC")),
        Some(Err(e)) if e.contains("EMBER_BRIDGE_TOKEN")
    ));
}
