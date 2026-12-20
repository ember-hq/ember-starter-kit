//! What scripts reach beyond `self` (ADR-068, S1 session 2): node
//! handles, signals by name both ways, script-to-script calls, the
//! `input` / `tree` / `audio` / `time` tables and `require`.

use ember_assets::AssetServer;
use ember_assets::project::MemorySource;
use ember_core::Variant;
use ember_input::Input;
use ember_scene::{
    Node2D, NodeId, NodeTree, PackedScene, ScriptArg, ScriptHost, ScriptRef, ScriptSignal, Servers,
    Shape2D, Timer, builtin_classes,
};
use ember_script::LuaHost;
use ember_servers::{LinearPhysics, MockAudio, MockRenderer, RecordedAudioCall};
use glam::Vec2;
use std::sync::{Arc, Mutex};

const DT: f32 = 0.25;

struct Game {
    tree: NodeTree,
    host: LuaHost,
    assets: Option<Arc<AssetServer>>,
    render: MockRenderer,
    audio: MockAudio,
    physics: LinearPhysics,
    input: Input,
}

impl Game {
    fn new(tree: NodeTree, scripts: &[(&str, &str)]) -> Self {
        Self::with_host(
            tree,
            LuaHost::from_sources(scripts.iter().copied()).unwrap(),
            None,
        )
    }

    /// A game over a project in memory: scripts, scenes and sounds
    /// through one `AssetServer`.
    fn project(tree: NodeTree, files: &[(&str, &[u8])]) -> Self {
        let mut source = MemorySource::new();
        for (path, bytes) in files {
            source.insert(path, bytes.to_vec());
        }
        let assets = Arc::new(AssetServer::from_source(source).unwrap());
        let host = LuaHost::with_assets(assets.clone())
            .unwrap()
            .with_classes(Arc::new(builtin_classes()));
        Self::with_host(tree, host, Some(assets))
    }

    fn with_host(tree: NodeTree, host: LuaHost, assets: Option<Arc<AssetServer>>) -> Self {
        Self {
            tree,
            host,
            assets,
            render: MockRenderer::new(),
            audio: MockAudio::new(),
            physics: LinearPhysics::new(),
            input: Input::default(),
        }
    }

    fn servers(&mut self) -> Servers<'_> {
        Servers {
            rendering: &mut self.render,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: self.assets.as_deref(),
            scripts: Some(&self.host),
        }
    }

    fn frames(&mut self, n: usize) {
        let mut tree = std::mem::take(&mut self.tree);
        tree.flush(&mut self.servers());
        for _ in 0..n {
            tree.process(&mut self.servers(), DT);
        }
        self.tree = tree;
    }

    fn field(&self, id: NodeId, key: &str) -> Option<Variant> {
        let instance = self.tree.script(id)?.instance()?;
        self.host.export(instance, key)
    }

    fn errors(&mut self) -> Vec<String> {
        self.tree.take_script_errors()
    }
}

fn named(name: &str) -> Shape2D {
    Shape2D::default().named(name)
}

/// A root with the children `names`, each scripted with `scripts[i]`
/// (`None`: plain).
fn tree_of(children: &[(&str, Option<&str>)]) -> (NodeTree, Vec<NodeId>) {
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let mut ids = Vec::new();
    for (name, script) in children {
        let id = tree.insert(named(name));
        tree.attach(id, root).unwrap();
        if let Some(path) = script {
            tree.set_script(id, ScriptRef::new(*path));
        }
        ids.push(id);
    }
    (tree, ids)
}

#[test]
fn an_engine_signal_reaches_a_script_method() {
    let ticker = r#"
export = { ticks = 0 }
function ready(self) self:connect("Clock", "timeout", "on_timeout") end
function on_timeout(self) self.ticks += 1 end
"#;
    let (mut tree, ids) = tree_of(&[("Ticker", Some("scripts/ticker.luau"))]);
    let clock = tree.insert(Timer::new(0.5).named("Clock").autostarting());
    tree.attach(clock, ids[0]).unwrap();
    // Another timer's timeouts are not the one connected to.
    let other = tree.insert(Timer::new(0.25).named("Other").autostarting());
    tree.attach(other, ids[0]).unwrap();
    let mut g = Game::new(tree, &[("scripts/ticker.luau", ticker)]);
    g.frames(8); // 2 s
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "ticks"), Some(Variant::Int(4)));
}

#[test]
fn a_script_signal_reaches_another_script_with_its_arguments() {
    let emitter = r#"
signals = { "hit" }
function process(self, dt) self:emit("hit", 3, "pow", self) end
"#;
    let listener = r#"
export = { got = "" }
function ready(self) self:connect(self:get_node("../Emitter"), "hit", "on_hit") end
function on_hit(self, n, word, from)
  self.got = string.format("%d %s %s", n, word, tostring(from))
end
"#;
    let (tree, ids) = tree_of(&[
        ("Emitter", Some("scripts/emitter.luau")),
        ("Listener", Some("scripts/listener.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[
            ("scripts/emitter.luau", emitter),
            ("scripts/listener.luau", listener),
        ],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    // The emitter is busy (emitting), but a handle still names it.
    assert_eq!(
        g.field(ids[1], "got"),
        Some(Variant::String("3 pow Node(unreachable)".into()))
    );
}

#[test]
fn a_rust_node_hears_a_script_signal() {
    let emitter = r#"
signals = { "scored" }
function ready(self) self:emit("scored", 10) end
"#;
    let (mut tree, ids) = tree_of(&[("Emitter", Some("scripts/emitter.luau"))]);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let log = heard.clone();
    let root = tree.root().unwrap();
    tree.connect::<ScriptSignal>(root, move |_, s| {
        log.lock()
            .unwrap()
            .push((s.from, s.name.clone(), s.args.clone()));
    });
    let mut g = Game::new(tree, &[("scripts/emitter.luau", emitter)]);
    g.frames(1);
    assert_eq!(
        *heard.lock().unwrap(),
        vec![(
            ids[0],
            "scored".to_string(),
            vec![ScriptArg::Value(Variant::Int(10))]
        )]
    );
}

#[test]
fn a_handler_on_a_busy_node_runs_at_the_end_of_the_pass() {
    // Ping emits; Pong answers at once; Ping is still emitting (checked
    // out), so its handler waits for the end of the pass, then runs.
    let ping = r#"
export = { log = "" }
signals = { "ping" }
function ready(self) self:connect("../Pong", "pong", "on_pong") end
function process(self, dt)
  if time.frame() == 0 then
    self:emit("ping")
    self.log ..= "emitted "
  end
end
function on_pong(self) self.log ..= "pong " end
"#;
    let pong = r#"
signals = { "pong" }
function ready(self) self:connect("../Ping", "ping", "on_ping") end
function on_ping(self) self:emit("pong") end
"#;
    let (tree, ids) = tree_of(&[
        ("Ping", Some("scripts/ping.luau")),
        ("Pong", Some("scripts/pong.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[("scripts/ping.luau", ping), ("scripts/pong.luau", pong)],
    );
    g.frames(2);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(
        g.field(ids[0], "log"),
        Some(Variant::String("emitted pong ".into()))
    );
}

#[test]
fn scripts_call_each_other_and_get_results() {
    let caller = r#"
export = { sum = 0, own = 0 }
function process(self, dt)
  self.sum = self:get_node("../Adder"):call("add", 2, 3)
  self.own = self:call("double", 4)
end
function double(self, n) return n * 2 end
"#;
    let adder = r#"
function add(self, a, b) return a + b end
"#;
    let (tree, ids) = tree_of(&[
        ("Caller", Some("scripts/caller.luau")),
        ("Adder", Some("scripts/adder.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[
            ("scripts/caller.luau", caller),
            ("scripts/adder.luau", adder),
        ],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "sum"), Some(Variant::Int(5)));
    assert_eq!(g.field(ids[0], "own"), Some(Variant::Int(8)));
}

#[test]
fn handles_read_and_write_other_nodes_but_not_busy_ones() {
    let boss = r#"
export = { reached_back = true }
function process(self, dt)
  local minion = self:get_node("../Minion")
  minion.position = vec2(5, 6)   -- a property
  minion.mood = "happy"          -- the minion script's field
  minion:call("look_back")
end
"#;
    let minion = r#"
export = { mood = "", back = true }
function look_back(self)
  -- the boss called us: it is busy
  self.back = pcall(function() return tree.find("Boss").position end)
end
"#;
    let (tree, ids) = tree_of(&[
        ("Boss", Some("scripts/boss.luau")),
        ("Minion", Some("scripts/minion.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[("scripts/boss.luau", boss), ("scripts/minion.luau", minion)],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    let m = g.tree.get_as::<Shape2D>(ids[1]).unwrap();
    assert_eq!(m.transform.position, Vec2::new(5.0, 6.0));
    assert_eq!(
        g.field(ids[1], "mood"),
        Some(Variant::String("happy".into()))
    );
    assert_eq!(g.field(ids[1], "back"), Some(Variant::Bool(false)));
}

#[test]
fn mistakes_name_the_file_and_line() {
    let cases = [
        (
            "function ready(self)\n  self:emit(\"nope\")\nend",
            "scripts/s.luau:2: `nope` is not in the script's `signals",
        ),
        (
            "function ready(self)\n  self:connect(\"../Plain\", \"boom\", \"ready\")\nend",
            "scripts/s.luau:2: that node has no signal `boom`",
        ),
        (
            "function ready(self)\n  self:connect(\"../Plain\", \"timeout\", \"missing\")\nend",
            "scripts/s.luau:2: no function `missing` to connect",
        ),
        (
            "signals = { \"timeout\" }",
            "scripts/s.luau: `signals`: `timeout` is an engine signal's name",
        ),
        (
            "signals = \"hit\"",
            "scripts/s.luau: `signals` must be a list of names",
        ),
        ("function ready(self)\n  self.nothing_here = 1\nend", ""),
    ];
    for (source, expected) in cases {
        let (tree, _) = tree_of(&[("S", Some("scripts/s.luau")), ("Plain", None)]);
        let mut g = Game::new(tree, &[("scripts/s.luau", source)]);
        g.frames(1);
        let errors = g.errors();
        if expected.is_empty() {
            assert_eq!(errors, Vec::<String>::new(), "{source}");
        } else {
            assert_eq!(errors.len(), 1, "{source}: {errors:?}");
            assert!(errors[0].starts_with(expected), "{source}: {}", errors[0]);
        }
    }
}

#[test]
fn a_plain_node_takes_no_fields() {
    let s = r#"
export = { ok = true }
function ready(self)
  self.ok = not pcall(function() self:get_node("../Plain").mood = 1 end)
end
"#;
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau")), ("Plain", None)]);
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    assert_eq!(g.field(ids[0], "ok"), Some(Variant::Bool(true)));
}

#[test]
fn input_and_time_read_the_frame() {
    let s = r#"
-- Luau has one number type: a default written `0.0` is saved as an
-- integer, so the float fields start at a fraction.
export = { jumped = false, held = false, axis = 0.5, dir = vec2(0, 0), now = 0.5, dt = 0.5 }
function process(self, dt)
  self.jumped = input.pressed("jump")
  self.held = input.down("right")
  self.axis = input.axis("left", "right")
  self.dir = input.vector("left", "right", "up", "down")
  self.now = time.now()
  self.dt = time.delta()
end
"#;
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.input.actions.pressed = vec!["jump".into()];
    g.input.actions.down = vec!["jump".into(), "right".into()];
    g.frames(2);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "jumped"), Some(Variant::Bool(true)));
    assert_eq!(g.field(ids[0], "held"), Some(Variant::Bool(true)));
    assert_eq!(g.field(ids[0], "axis"), Some(Variant::Float(1.0)));
    assert_eq!(g.field(ids[0], "dir"), Some(Variant::Vec2(Vec2::X)));
    assert_eq!(g.field(ids[0], "now"), Some(Variant::Float(0.5)));
    assert_eq!(g.field(ids[0], "dt"), Some(Variant::Float(f64::from(DT))));
}

#[test]
fn the_tree_table_finds_groups_quits_and_changes_scene() {
    let s = r#"
export = { found = "", members = 0 }
function ready(self)
  self.found = tostring(tree.find("Other"))
  self.members = #tree.group("enemies")
  tree.change_scene("scenes/next.escene")
  tree.quit()
end
"#;
    let (mut tree, ids) = tree_of(&[("S", Some("scripts/s.luau")), ("Other", None)]);
    tree.add_to_group(ids[1], "enemies");
    tree.add_to_group(ids[0], "enemies");
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(
        g.field(ids[0], "found"),
        Some(Variant::String("Node(Other)".into()))
    );
    assert_eq!(g.field(ids[0], "members"), Some(Variant::Int(2)));
    assert!(g.tree.scene_change_pending());
    assert!(g.tree.quit_requested());
}

#[test]
fn the_window_and_clipboard_tables_ask_after_the_frame() {
    let s = r#"
export = { full = false, pasted = "" }
function process(self, dt)
  self.full = window.is_fullscreen()
  self.pasted = input.pasted() or "none"
  if not self.full then
    window.set_fullscreen(true)
    clipboard.copy("SAVE-1234")
  end
end
"#;
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(
        g.field(ids[0], "pasted"),
        Some(Variant::String("none".into()))
    );
    assert_eq!(
        g.tree.take_platform_requests(),
        [
            ember_core::PlatformRequest::Fullscreen(true),
            ember_core::PlatformRequest::CopyText("SAVE-1234".into()),
        ]
    );
    // The runner did it, and says so in the next frame's input.
    g.input.fullscreen = true;
    g.input.pasted = Some("CODE".into());
    g.frames(1);
    assert_eq!(g.field(ids[0], "full"), Some(Variant::Bool(true)));
    assert_eq!(
        g.field(ids[0], "pasted"),
        Some(Variant::String("CODE".into()))
    );
    assert_eq!(g.tree.take_platform_requests(), []);
}

#[test]
fn input_reads_the_sticks_triggers_and_pads() {
    let s = r#"
export = { lx = 0.5, ry = 0.5, rt = 0.5, pads = "", bad = "" }
function process(self, dt)
  self.lx = input.stick("left").x
  self.ry = input.stick("right").y
  self.rt = input.trigger("right")
  self.pads = table.concat(input.gamepads(), ",")
  local ok, err = pcall(input.stick, "middle")
  self.bad = tostring(err)
end
"#;
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.input.gamepad_left_stick = glam::Vec2::new(-0.5, 0.0);
    g.input.gamepad_right_stick = glam::Vec2::new(0.0, 0.25);
    g.input.gamepad_right_trigger = 0.75;
    g.input.gamepads = vec!["Xbox Wireless Controller".into(), "DualSense".into()];
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "lx"), Some(Variant::Float(-0.5)));
    assert_eq!(g.field(ids[0], "ry"), Some(Variant::Float(0.25)));
    assert_eq!(g.field(ids[0], "rt"), Some(Variant::Float(0.75)));
    assert_eq!(
        g.field(ids[0], "pads"),
        Some(Variant::String("Xbox Wireless Controller,DualSense".into()))
    );
    let Some(Variant::String(bad)) = g.field(ids[0], "bad") else {
        panic!("no error")
    };
    assert!(bad.contains("is not a side"), "{bad}");
}

#[test]
fn the_files_table_saves_after_the_frame_and_reads_what_came_in() {
    let s = r#"
export = { picker = true, went = "", failed = "", names = "", text = "" }
function ready(self)
  files.export("butterpaws-save.txt", "SAVE-1234")
  self.picker = files.pick(".txt")
end
function process(self, dt)
  local went, failed = files.exported()
  self.went = went or "nil"
  self.failed = failed or "nil"
  local names = {}
  for _, f in files.opened() do
    table.insert(names, f.name)
    self.text = f.text
  end
  self.names = table.concat(names, ",")
end
"#;
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    // Natively there is no picker: the game asks for a drop instead.
    assert_eq!(g.field(ids[0], "picker"), Some(Variant::Bool(false)));
    assert_eq!(
        g.tree.take_platform_requests(),
        [ember_core::PlatformRequest::SaveFile {
            name: "butterpaws-save.txt".into(),
            text: "SAVE-1234".into(),
        }]
    );
    assert_eq!(g.field(ids[0], "went"), Some(Variant::String("nil".into())));
    g.input.exported = Some(Ok("/home/me/Downloads/butterpaws-save.txt".into()));
    g.input.files = vec![
        ember_input::OpenedFile {
            name: "a.txt".into(),
            text: "one".into(),
        },
        ember_input::OpenedFile {
            name: "b.txt".into(),
            text: "two".into(),
        },
    ];
    g.frames(1);
    assert_eq!(
        g.field(ids[0], "went"),
        Some(Variant::String(
            "/home/me/Downloads/butterpaws-save.txt".into()
        ))
    );
    assert_eq!(
        g.field(ids[0], "failed"),
        Some(Variant::String("nil".into()))
    );
    assert_eq!(
        g.field(ids[0], "names"),
        Some(Variant::String("a.txt,b.txt".into()))
    );
    assert_eq!(g.field(ids[0], "text"), Some(Variant::String("two".into())));
    g.input.exported = Some(Err("disk full".into()));
    g.input.files.clear();
    g.frames(1);
    assert_eq!(g.field(ids[0], "went"), Some(Variant::String("nil".into())));
    assert_eq!(
        g.field(ids[0], "failed"),
        Some(Variant::String("disk full".into()))
    );
}

const COIN: &str = r#"(
    format: 1,
    uid: "uid://coin",
    nodes: [
        (name: "Coin", class: "Shape2D", script: "scripts/coin.luau"),
    ],
)"#;

#[test]
fn tree_spawn_builds_a_scene_and_audio_plays() {
    let spawner = r#"
export = { spawned = 0 }
function ready(self)
  for i = 1, 3 do
    local coin = tree.spawn("scenes/coin.escene")
    coin.position = vec2(i * 10, 0)
    self.spawned += 1
  end
  audio.play("sounds/ding.wav", 0.5)
  audio.play("sounds/ding.wav")
end
"#;
    let coin = r#"
export = { readied = false }
function ready(self) self.readied = true end
"#;
    let (tree, ids) = tree_of(&[("Spawner", Some("scripts/spawner.luau"))]);
    let mut g = Game::project(
        tree,
        &[
            ("scripts/spawner.luau", spawner.as_bytes()),
            ("scripts/coin.luau", coin.as_bytes()),
            ("scenes/coin.escene", COIN.as_bytes()),
            ("sounds/ding.wav", b"RIFF fake wav"),
        ],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    let coins = g.tree.children(ids[0]).to_vec();
    assert_eq!(coins.len(), 3);
    for (i, coin) in coins.iter().enumerate() {
        let shape = g.tree.get_as::<Shape2D>(*coin).unwrap();
        assert_eq!(
            shape.transform.position,
            Vec2::new((i as f32 + 1.0) * 10.0, 0.0)
        );
        assert_eq!(g.field(*coin, "readied"), Some(Variant::Bool(true)));
    }
    let plays: Vec<f32> = g
        .audio
        .calls()
        .iter()
        .filter_map(|c| match c {
            RecordedAudioCall::Play { volume, .. } => Some(*volume),
            _ => None,
        })
        .collect();
    assert_eq!(plays, vec![0.5, 1.0]);
}

#[test]
fn require_shares_a_module_and_stays_under_scripts() {
    let util = r#"
local M = { loads = 0 }
M.loads += 1
function M.twice(n) return n * 2 end
return M
"#;
    let a = r#"
local util = require("scripts/lib/util")
export = { r = 0, loads = 0, cycle = "" }
function ready(self)
  self.r = util.twice(21)
  self.loads = require("scripts/lib/util.luau").loads
  local ok, e = pcall(require, "scripts/loop_a")
  self.cycle = tostring(e)
end
"#;
    let loop_a = "return require(\"scripts/loop_b\")";
    let loop_b = "return require(\"scripts/loop_a\")";
    let (tree, ids) = tree_of(&[("A", Some("scripts/a.luau")), ("B", Some("scripts/a.luau"))]);
    let mut g = Game::new(
        tree,
        &[
            ("scripts/a.luau", a),
            ("scripts/lib/util.luau", util),
            ("scripts/loop_a.luau", loop_a),
            ("scripts/loop_b.luau", loop_b),
        ],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "r"), Some(Variant::Int(42)));
    assert_eq!(g.field(ids[1], "loads"), Some(Variant::Int(1)));
    let Some(Variant::String(cycle)) = g.field(ids[0], "cycle") else {
        panic!("no cycle message");
    };
    assert!(
        cycle.contains("a cycle: scripts/loop_a.luau → scripts/loop_b.luau → scripts/loop_a.luau"),
        "{cycle}"
    );
}

#[test]
fn scene_connections_reach_script_methods() {
    let scene = r#"(
    format: 1,
    uid: "uid://wired",
    nodes: [
        (name: "Root", class: "Node2D"),
        (name: "Clock", class: "Timer", parent: ".", properties: { "wait_time": Float(0.5), "autostart": Bool(true) }),
        (name: "Slow", class: "Timer", parent: ".", properties: { "wait_time": Float(100.0), "autostart": Bool(true) }),
        (name: "Bell", class: "Shape2D", parent: ".", script: "scripts/bell.luau"),
    ],
    connections: [
        (signal: "timeout", from: "Clock", to: "Bell", method: "ring"),
    ],
)"#;
    let bell = r#"
export = { rings = 0 }
function ring(self) self.rings += 1 end
"#;
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(scene)
        .unwrap()
        .instantiate(&builtin_classes(), &mut tree)
        .unwrap();
    tree.set_root(root);
    let bell_id = tree.find(root, "Bell").unwrap();
    let mut g = Game::new(tree, &[("scripts/bell.luau", bell)]);
    g.frames(4); // 1 s
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(bell_id, "rings"), Some(Variant::Int(2)));
}

/// A fresh folder for saves under the system temp dir; removed on drop.
struct SaveDir(std::path::PathBuf);

impl SaveDir {
    fn new(name: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ember-script-saves-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }

    fn store(&self) -> ember_assets::storage::Storage {
        ember_assets::storage::Storage::in_dir("test-game", &self.0)
    }
}

impl Drop for SaveDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One scripted node `Saver` running `script` on a host saving to `store`.
fn saver(script: &str, store: ember_assets::storage::Storage) -> (Game, NodeId) {
    let (tree, ids) = tree_of(&[("Saver", Some("scripts/saver.luau"))]);
    let host = LuaHost::from_sources([("scripts/saver.luau", script)])
        .unwrap()
        .with_storage(store);
    (Game::with_host(tree, host, None), ids[0])
}

#[test]
fn a_save_outlives_the_game_that_wrote_it() {
    let dir = SaveDir::new("round-trip");
    let writer = r#"
export = { ok = false }
function ready(self)
  self.ok = storage.set("save", {
    coins = 12, name = "Ash", done = true, best = { 1.5, 2 },
    at = vec2(3, 4), tint = { r = 1, g = 0.5, b = 0 },
  })
end
"#;
    let (mut g, id) = saver(writer, dir.store());
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "ok"), Some(Variant::Bool(true)));
    let text = std::fs::read_to_string(dir.0.join("save.ron")).unwrap();
    assert!(text.contains("\"coins\": Int(12)"), "{text}");

    // Another game, another VM, the same folder: everything comes back.
    let reader = r#"
export = { coins = 0, name = "", done = false, best = 0.5, at = 0.5, g = 0.25, has = false }
function ready(self)
  local s = storage.get("save")
  self.coins = s.coins
  self.name = s.name
  self.done = s.done
  self.best = s.best[1] + s.best[2]
  self.at = s.at.x + s.at.y
  self.g = s.tint.g
  self.has = storage.has("save")
end
"#;
    let (mut g, id) = saver(reader, dir.store());
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "coins"), Some(Variant::Int(12)));
    assert_eq!(g.field(id, "name"), Some(Variant::String("Ash".into())));
    assert_eq!(g.field(id, "done"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "best"), Some(Variant::Float(3.5)));
    assert_eq!(g.field(id, "at"), Some(Variant::Float(7.0)));
    assert_eq!(g.field(id, "g"), Some(Variant::Float(0.5)));
    assert_eq!(g.field(id, "has"), Some(Variant::Bool(true)));
}

#[test]
fn the_save_kit_keeps_backups_migrates_and_travels_as_a_code() {
    let dir = SaveDir::new("kit");
    // Version 1 of the game: two nights, so the first is a backup.
    let v1 = r#"
export = { ok = false, code = "" }
function ready(self)
  saves.setup({ version = 1, backups = 2 })
  saves.write("night", { money = 5 })
  self.ok = saves.write("night", { money = 9 })
  self.code = saves.code("night")
end
"#;
    let (mut g, id) = saver(v1, dir.store());
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "ok"), Some(Variant::Bool(true)));
    let Some(Variant::String(code)) = g.field(id, "code") else {
        panic!("no code")
    };
    assert!(code.starts_with("EMBER1."), "{code}");
    let text = std::fs::read_to_string(dir.0.join("night.ron")).unwrap();
    assert!(text.starts_with("// ember save test-game 1 "), "{text}");
    assert!(dir.0.join("night.1.ron").is_file());

    // Version 2: the wings came; the old save is brought up to it.
    let v2 = r#"
export = { money = 0, wings = 0, damaged = true, old = 0, imported = false, why = "", back = 0, refused = "" }
function ready(self)
  saves.setup({ version = 2, migrate = {
    [2] = function(d) d.wings = { "dinosaurs" } end,
  } })
  local d, damaged = saves.read("night")
  self.money, self.wings, self.damaged = d.money, #d.wings, damaged
  self.old = saves.backup("night", 1).money
end
function process(self, dt)
  if self.imported then return end
  local ok, why = saves.import("other", CODE)
  self.imported, self.why = ok, why or ""
  self.back = saves.read("other").money
  local no, err = saves.import("other", "EMBER1.nonsense")
  self.refused = err
end
"#
    .replace("CODE", &format!("{code:?}"));
    let (mut g, id) = saver(&v2, dir.store());
    g.frames(2);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "money"), Some(Variant::Int(9)));
    assert_eq!(g.field(id, "wings"), Some(Variant::Int(1)));
    assert_eq!(g.field(id, "damaged"), Some(Variant::Bool(false)));
    assert_eq!(g.field(id, "old"), Some(Variant::Int(5)));
    assert_eq!(g.field(id, "imported"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "why"), Some(Variant::String(String::new())));
    assert_eq!(g.field(id, "back"), Some(Variant::Int(9)));
    assert_eq!(
        g.field(id, "refused"),
        Some(Variant::String("the save is damaged".into()))
    );

    // A crash cut the slot: the backup is played, the cut one kept aside.
    let cut = std::fs::read_to_string(dir.0.join("night.ron")).unwrap();
    std::fs::write(dir.0.join("night.ron"), &cut[..cut.len() - 4]).unwrap();
    let reader = r#"
export = { money = 0, damaged = false }
function ready(self)
  local d, damaged = saves.read("night")
  self.money, self.damaged = d.money, damaged
end
"#;
    let (mut g, id) = saver(reader, dir.store());
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "money"), Some(Variant::Int(5)));
    assert_eq!(g.field(id, "damaged"), Some(Variant::Bool(true)));
    assert!(dir.0.join("night.bad.ron").is_file());
}

#[test]
fn a_bad_slot_or_setup_is_a_script_error() {
    let (tree, ids) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let s = r#"
function ready(self)
  saves.write("a.b", 1)
end
"#;
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    let errors = g.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("is not a slot"),
        "{errors:?}"
    );
    let _ = ids;
    let (tree, _) = tree_of(&[("S", Some("scripts/s.luau"))]);
    let s = r#"
function ready(self)
  saves.setup({ migrate = { [2] = "not a function" } })
end
"#;
    let mut g = Game::new(tree, &[("scripts/s.luau", s)]);
    g.frames(1);
    let errors = g.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("`migrate` maps"),
        "{errors:?}"
    );
}

#[test]
fn missing_keys_read_as_the_default_and_nil_or_remove_deletes() {
    let dir = SaveDir::new("defaults");
    let script = r#"
export = { missing = 0, bare = false, had = true, cleared = false, removed = false, again = false, left = 9 }
function ready(self)
  self.missing = storage.get("nothing", 7)
  self.bare = storage.get("nothing") == nil
  self.had = storage.has("nothing")
  storage.set("a", 1)
  storage.set("b", 2)
  self.cleared = storage.set("a", nil)
  self.removed = storage.remove("b")
  self.again = storage.remove("b")
  self.left = (storage.has("a") and 1 or 0) + (storage.has("b") and 1 or 0)
end
"#;
    let (mut g, id) = saver(script, dir.store());
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(dir.0.join("broken.ron"), "not ron at all").unwrap();
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "missing"), Some(Variant::Int(7)));
    assert_eq!(g.field(id, "bare"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "had"), Some(Variant::Bool(false)));
    assert_eq!(g.field(id, "cleared"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "removed"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "again"), Some(Variant::Bool(true)));
    assert_eq!(g.field(id, "left"), Some(Variant::Int(0)));
    assert!(!dir.0.join("a.ron").exists() && !dir.0.join("b.ron").exists());

    // A file that is not a save reads as missing, not as an error.
    let (mut g, id) = saver(
        "export = { v = '' }\nfunction ready(self) self.v = storage.get('broken', 'fresh') end",
        dir.store(),
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "v"), Some(Variant::String("fresh".into())));
}

#[test]
fn a_bad_key_or_value_is_an_error_but_a_failed_write_is_false() {
    let dir = SaveDir::new("mistakes");
    let (mut g, _) = saver(
        "function ready(self)\n  storage.set('../escape', 1)\nend\n",
        dir.store(),
    );
    g.frames(1);
    let errors = g.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("scripts/saver.luau:2: `storage.set`: \"../escape\" is not a key"),
        "{errors:?}"
    );

    let (mut g, _) = saver(
        "function ready(self)\n  storage.set('fn', { f = print })\nend\n",
        dir.store(),
    );
    g.frames(1);
    let errors = g.errors();
    assert!(
        errors[0]
            .starts_with("scripts/saver.luau:2: `storage.set`: fn: a function cannot be saved"),
        "{errors:?}"
    );

    // The save folder is a file: the write fails quietly.
    std::fs::write(&dir.0, "in the way").unwrap();
    let (mut g, id) = saver(
        "export = { ok = true }\nfunction ready(self) self.ok = storage.set('save', 1) end",
        dir.store(),
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(id, "ok"), Some(Variant::Bool(false)));
    let _ = std::fs::remove_file(&dir.0);
}

#[test]
fn without_a_store_saves_live_in_memory_and_work_at_the_top_level() {
    // No `with_storage`: tests and tools keep saves in the host.
    let script = r#"
export = { boot = 0 }
storage.set("boot", 1)
function ready(self) self.boot = storage.get("boot") end
"#;
    let (tree, ids) = tree_of(&[("Saver", Some("scripts/saver.luau"))]);
    let mut g = Game::new(tree, &[("scripts/saver.luau", script)]);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "boot"), Some(Variant::Int(1)));
}

impl Game {
    fn physics_frames(&mut self, n: usize) {
        let mut tree = std::mem::take(&mut self.tree);
        tree.flush(&mut self.servers());
        for _ in 0..n {
            tree.physics_process(&mut self.servers(), DT);
        }
        self.tree = tree;
    }
}

#[test]
fn self_calls_the_scripts_own_functions_with_a_colon() {
    let script = r#"
export = { got = "", jumped = 0 }
function jump(self, height)
  self.jumped += 1
  return height * 2
end
function ready(self)
  local h = self:jump(3)
  -- A field shadows a function of the same name.
  self.label = function() return "field" end
  self.got = string.format("%d %s %s", h, self.label(), tostring(self.nothing))
end
"#;
    let (tree, ids) = tree_of(&[("Spark", Some("scripts/spark.luau"))]);
    let mut g = Game::new(tree, &[("scripts/spark.luau", script)]);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "jumped"), Some(Variant::Int(1)));
    assert_eq!(
        g.field(ids[0], "got"),
        Some(Variant::String("6 field nil".into()))
    );
}

#[test]
fn another_nodes_functions_are_not_reached_with_a_colon() {
    let target = "function hello(self) return 1 end\n";
    let caller = r#"
export = { direct = "", called = 0 }
function ready(self)
  local t = self:get_node("../Target")
  self.direct = tostring(t.hello)
  self.called = t:call("hello")
end
"#;
    let (tree, ids) = tree_of(&[
        ("Target", Some("scripts/target.luau")),
        ("Caller", Some("scripts/caller.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[
            ("scripts/target.luau", target),
            ("scripts/caller.luau", caller),
        ],
    );
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(
        g.field(ids[1], "direct"),
        Some(Variant::String("nil".into()))
    );
    assert_eq!(g.field(ids[1], "called"), Some(Variant::Int(1)));
}

#[test]
fn float_and_int_give_an_export_its_kind() {
    let script = r#"
export = { phase = float(0), count = int(2), plain = 0 }
function ready(self)
  self.phase = 0.5
  self.plain = 0.5
end
"#;
    let (tree, ids) = tree_of(&[("Bob", Some("scripts/bob.luau"))]);
    let host = LuaHost::from_sources([("scripts/bob.luau", script)]).unwrap();
    let info = host.describe("scripts/bob.luau").unwrap();
    assert_eq!(info.exports["phase"], Variant::Float(0.0));
    assert_eq!(info.exports["count"], Variant::Int(2));
    assert_eq!(info.exports["plain"], Variant::Int(0));
    let mut g = Game::with_host(tree, host, None);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "phase"), Some(Variant::Float(0.5)));
    // Without `float`, 0 made it an integer: 0.5 does not read back.
    assert_eq!(g.field(ids[0], "plain"), None);

    let (tree, _) = tree_of(&[("Bad", Some("scripts/bad.luau"))]);
    let mut g = Game::new(tree, &[("scripts/bad.luau", "export = { n = int(1.5) }\n")]);
    g.frames(1);
    let errors = g.errors();
    assert!(
        errors[0].contains("`int(1.5)`: not a whole number"),
        "{errors:?}"
    );
}

#[test]
fn a_body_knows_when_it_is_against_a_wall_or_a_ceiling() {
    use ember_scene::{CollisionShape2D, KinematicBody2D, StaticBody2D};
    let script = r#"
export = { wall = false, ceiling = true, floor = true }
function physics_process(self, dt)
  self.velocity = vec2(80, 0)
  self:move_and_slide()
  self.wall = self:is_on_wall()
  self.ceiling = self:is_on_ceiling()
  self.floor = self:is_on_floor()
end
"#;
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let body = tree.insert(KinematicBody2D::default().named("Body"));
    tree.attach(body, root).unwrap();
    let shape = tree.insert(CollisionShape2D::rect(Vec2::splat(10.0)));
    tree.attach(shape, body).unwrap();
    tree.set_script(body, ScriptRef::new("scripts/body.luau"));
    let wall = tree.insert(StaticBody2D::new().at(Vec2::new(30.0, 0.0)));
    tree.attach(wall, root).unwrap();
    let wall_shape = tree.insert(CollisionShape2D::rect(Vec2::new(10.0, 100.0)));
    tree.attach(wall_shape, wall).unwrap();
    let mut g = Game::new(tree, &[("scripts/body.luau", script)]);
    g.physics_frames(4);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(body, "wall"), Some(Variant::Bool(true)));
    assert_eq!(g.field(body, "ceiling"), Some(Variant::Bool(false)));
    assert_eq!(g.field(body, "floor"), Some(Variant::Bool(false)));
}

#[test]
fn scripts_pause_the_tree_and_keep_their_menu_running() {
    let menu = r#"
export = { ticks = 0, step = 0.25 }
function ready(self)
  self:set_process_mode("always")
  tree.set_paused(true)
  tree.set_time_scale(0.5)
end
function process(self, dt)
  self.ticks += 1
  self.step = tree.time_scale() * dt
  self.paused = tree.is_paused()
end
"#;
    let game = r#"
export = { ticks = 0 }
function process(self, dt) self.ticks += 1 end
"#;
    let (tree, ids) = tree_of(&[
        ("Menu", Some("scripts/menu.luau")),
        ("Game", Some("scripts/game.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[("scripts/menu.luau", menu), ("scripts/game.luau", game)],
    );
    g.frames(3);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.field(ids[0], "ticks"), Some(Variant::Int(3)));
    // The menu comes first and paused the tree in its `ready`, so the
    // game never processed.
    assert_eq!(g.field(ids[1], "ticks"), Some(Variant::Int(0)));
    // dt is scaled: 0.25 × 0.5, then the scale again.
    assert_eq!(g.field(ids[0], "step"), Some(Variant::Float(0.0625)));

    let (tree, _) = tree_of(&[("Bad", Some("scripts/bad.luau"))]);
    let mut g = Game::new(
        tree,
        &[(
            "scripts/bad.luau",
            "function ready(self) self:set_process_mode('sometimes') end\n",
        )],
    );
    g.frames(1);
    assert!(g.errors()[0].contains("\"sometimes\" is not"));
}

#[test]
fn scripts_read_and_write_a_disabled_mode() {
    let boss = r#"
export = { before = "", after = "" }
function ready(self)
  local worker = self:get_node("../Worker")
  self.before = worker:process_mode()
  worker:set_process_mode("disabled")
  self.after = worker:process_mode()
end
"#;
    let worker = r#"
export = { ticks = 0 }
function process(self, dt) self.ticks += 1 end
"#;
    let (tree, ids) = tree_of(&[
        ("Boss", Some("scripts/boss.luau")),
        ("Worker", Some("scripts/worker.luau")),
    ]);
    let mut g = Game::new(
        tree,
        &[("scripts/boss.luau", boss), ("scripts/worker.luau", worker)],
    );
    g.frames(3);
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(
        g.field(ids[0], "before"),
        Some(Variant::String("inherit".into()))
    );
    assert_eq!(
        g.field(ids[0], "after"),
        Some(Variant::String("disabled".into()))
    );
    // Disabled in the boss's `ready`: the worker never processed.
    assert_eq!(g.field(ids[1], "ticks"), Some(Variant::Int(0)));
}

// --- Hot reload (v0.3 U2) ---

/// Script files the test edits while the game runs.
#[derive(Clone, Default)]
struct Disk(std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, String>>>);

impl Disk {
    fn write(&self, path: &str, text: &str) {
        self.0.borrow_mut().insert(path.into(), text.into());
    }
    fn host(&self) -> LuaHost {
        let files = self.0.clone();
        LuaHost::new(move |p| files.borrow().get(p).cloned()).unwrap()
    }
}

impl Game {
    fn reload(&mut self) -> Vec<ember_scene::ScriptReload> {
        self.tree.reload_scripts(&self.host)
    }
}

#[test]
fn a_reloaded_script_keeps_the_nodes_state_and_runs_the_new_code() {
    let disk = Disk::default();
    disk.write(
        "scripts/count.luau",
        "export = { n = 0, step = 1 }\nfunction process(self, dt) self.n += self.step end\n",
    );
    let (tree, ids) = tree_of(&[("A", Some("scripts/count.luau"))]);
    let mut g = Game::with_host(tree, disk.host(), None);
    g.frames(3);
    assert_eq!(g.field(ids[0], "n"), Some(Variant::Int(3)));
    assert!(g.reload().is_empty(), "nothing changed");

    disk.write(
        "scripts/count.luau",
        "export = { n = 0, step = 1, bonus = 100 }\n\
         function process(self, dt) self.n += self.step * 10 + self.bonus end\n",
    );
    let reloaded = g.reload();
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].path, "scripts/count.luau");
    assert_eq!(reloaded[0].error, None);
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    // 3 kept, then 10 + the new export's default.
    assert_eq!(g.field(ids[0], "n"), Some(Variant::Int(113)));
}

#[test]
fn a_broken_edit_is_reported_and_the_old_code_goes_on() {
    let disk = Disk::default();
    disk.write(
        "scripts/count.luau",
        "export = { n = 0 }\nfunction process(self, dt) self.n += 1 end\n",
    );
    let (tree, ids) = tree_of(&[("A", Some("scripts/count.luau"))]);
    let mut g = Game::with_host(tree, disk.host(), None);
    g.frames(1);
    disk.write(
        "scripts/count.luau",
        "export = { n = 0 }\nfunction process(self\n",
    );
    let reloaded = g.reload();
    let error = reloaded[0].error.clone().unwrap();
    assert!(error.starts_with("scripts/count.luau:"), "{error}");
    assert_eq!(g.errors(), [error]);
    g.frames(1);
    assert_eq!(g.field(ids[0], "n"), Some(Variant::Int(2)));
}

#[test]
fn fixing_a_failed_script_runs_it_again_from_ready() {
    let disk = Disk::default();
    disk.write(
        "scripts/boom.luau",
        "export = { readied = 0, n = 0 }\n\
         function ready(self) self.readied += 1 end\n\
         function process(self, dt) self.n += nope.x end\n",
    );
    let (tree, ids) = tree_of(&[("A", Some("scripts/boom.luau"))]);
    let mut g = Game::with_host(tree, disk.host(), None);
    g.frames(2);
    let errors = g.errors();
    assert_eq!(errors.len(), 1, "reported once: {errors:?}");
    assert!(errors[0].starts_with("scripts/boom.luau:3:"), "{errors:?}");
    disk.write(
        "scripts/boom.luau",
        "export = { readied = 0, n = 0 }\n\
         function ready(self) self.readied += 1 end\n\
         function process(self, dt) self.n += 1 end\n",
    );
    g.reload();
    g.frames(2);
    assert_eq!(g.errors(), Vec::<String>::new());
    // A fresh instance: `ready` ran on it, then two frames.
    assert_eq!(g.field(ids[0], "readied"), Some(Variant::Int(1)));
    assert_eq!(g.field(ids[0], "n"), Some(Variant::Int(2)));
}

#[test]
fn a_changed_module_reaches_the_scripts_that_require_it() {
    let disk = Disk::default();
    disk.write("scripts/tune.luau", "return { speed = 2 }\n");
    disk.write(
        "scripts/mover.luau",
        "local tune = require(\"scripts/tune\")\n\
         export = { x = 0 }\n\
         function process(self, dt) self.x += tune.speed end\n",
    );
    let (tree, ids) = tree_of(&[
        ("A", Some("scripts/mover.luau")),
        ("B", Some("scripts/mover.luau")),
    ]);
    let mut g = Game::with_host(tree, disk.host(), None);
    g.frames(1);
    disk.write("scripts/tune.luau", "return { speed = 5 }\n");
    let reloaded = g.reload();
    assert_eq!(reloaded.len(), 1, "the one script file, recompiled");
    g.frames(1);
    assert_eq!(g.errors(), Vec::<String>::new());
    for id in ids {
        assert_eq!(g.field(id, "x"), Some(Variant::Int(7)));
    }
}

// --- v0.4 Q2: the library nodes, groups, rays ---

fn spawn<N: ember_scene::Node>(tree: &mut NodeTree, node: N) -> NodeId {
    let root = tree.root().unwrap();
    let id = tree.insert(node);
    tree.attach(id, root).unwrap();
    id
}

fn rooted(script: &str) -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    tree.set_script(root, ScriptRef::new(script));
    tree
}

#[test]
fn scripts_start_and_stop_library_nodes() {
    let mut tree = rooted("scripts/a.luau");
    let timer = spawn(&mut tree, Timer::new(9.0).named("Wait"));
    let tween = spawn(
        &mut tree,
        ember_scene::Tween::to("position", Vec2::new(8.0, 0.0), 1.0)
            .named("Slide")
            .paused(),
    );
    let camera = spawn(&mut tree, ember_scene::Camera2D::new().named("View"));
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            r#"
export = { left = float(0), moving = false }
function ready(self)
    self:get_node("Wait"):start(2)
    self:get_node("Slide"):play()
    self:get_node("View"):shake(3, 5)
end
function process(self)
    self.left = self:get_node("Wait"):time_left()
    self.moving = self:get_node("Slide"):is_playing()
    if time.frame() == 2 then self:get_node("Wait"):stop() end
end
"#,
        )],
    );
    g.frames(2);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    let t = g.tree.get_as::<Timer>(timer).unwrap();
    assert_eq!(t.wait_time, 2.0);
    assert!(!t.is_stopped() && t.time_left() < 2.0);
    assert!(
        g.tree
            .get_as::<ember_scene::Tween>(tween)
            .unwrap()
            .is_running()
    );
    let root = g.tree.root().unwrap();
    let x = g.tree.global_position(root).x;
    assert!(x > 0.0, "the tween moves the root: {x}");
    let cam = g.tree.get_as::<ember_scene::Camera2D>(camera).unwrap();
    assert!(cam.is_shaking());
    g.frames(2);
    assert!(g.tree.get_as::<Timer>(timer).unwrap().is_stopped());
}

#[test]
fn a_method_of_another_class_is_not_there_and_a_scripts_own_comes_first() {
    let mut tree = rooted("scripts/a.luau");
    spawn(&mut tree, Shape2D::default());
    let timer = spawn(&mut tree, Timer::new(1.0).named("Own"));
    tree.set_script(timer, ScriptRef::new("scripts/own.luau"));
    let mut g = Game::new(
        tree,
        &[
            (
                "scripts/a.luau",
                r#"
function ready(self)
    assert(self:get_node("Shape2D").start == nil)
    assert(self:get_node("Shape2D").shake == nil)
    assert(self:get_node("Own"):node_name() == "Own")
end
"#,
            ),
            (
                "scripts/own.luau",
                r#"
export = { ran = false }
function start(self) self.ran = true end
function ready(self) self:start() end
"#,
            ),
        ],
    );
    g.frames(1);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    assert!(
        g.tree.get_as::<Timer>(timer).unwrap().is_stopped(),
        "the script's own `start` ran, not the timer's"
    );
}

#[test]
fn a_node_knows_its_place_its_family_and_its_groups() {
    let mut tree = rooted("scripts/a.luau");
    let root = tree.root().unwrap();
    tree.get_as_mut::<Node2D>(root).unwrap().transform.position = Vec2::new(10.0, 5.0);
    let a = tree.insert(Node2D::new().named("A").at(Vec2::new(1.0, 2.0)));
    tree.attach(a, root).unwrap();
    tree.add_to_group(a, "loot");
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            r#"
function ready(self)
    local a = self:children()[1]
    assert(a:parent() == self and self:parent() == nil)
    assert(a:global_position() == vec2(11, 7))
    assert(self:global_position() == vec2(10, 5))
    assert(a:is_in_group("loot") and a:groups()[1] == "loot")
    assert(a:remove_from_group("loot") and not a:is_in_group("loot"))
    assert(a:add_to_group("gold") and #tree.group("gold") == 1)
end
"#,
        )],
    );
    g.frames(1);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
}

#[test]
fn a_ray_says_what_it_hit_where_and_on_which_side() {
    let mut tree = rooted("scripts/a.luau");
    let wall = spawn(
        &mut tree,
        ember_scene::StaticBody2D::default().at(Vec2::new(50.0, 0.0)),
    );
    let shape = tree.insert(ember_scene::CollisionShape2D::rect(Vec2::new(20.0, 20.0)));
    tree.attach(shape, wall).unwrap();
    let mut g = Game::new(tree, &[]);
    let said = Arc::new(Mutex::new(Vec::new()));
    let sink = said.clone();
    g.host = LuaHost::from_sources([(
        "scripts/a.luau",
        "function physics_process(self) local h = physics.ray(vec2(0,0), vec2(100,0)); print(h.node:node_name(), h.normal.x, h.distance); assert(physics.ray(vec2(0,0), vec2(0,100)) == nil and physics.ray(vec2(0,0), vec2(100,0), 2) == nil) end",
    )])
    .unwrap()
    .with_print(move |l| sink.lock().unwrap().push(l.to_string()));
    let mut tree = std::mem::take(&mut g.tree);
    tree.flush(&mut g.servers());
    tree.physics_process(&mut g.servers(), 1.0 / 60.0);
    assert_eq!(tree.take_script_errors(), Vec::<String>::new());
    assert_eq!(*said.lock().unwrap(), vec!["StaticBody2D\t-1\t40"]);
}

#[test]
fn a_seed_makes_math_random_draw_the_same_numbers() {
    let draws = |seed: u32| {
        let mut g = Game::new(rooted("scripts/a.luau"), &[]);
        let said = Arc::new(Mutex::new(Vec::new()));
        let sink = said.clone();
        g.host = LuaHost::from_sources([(
            "scripts/a.luau",
            "function ready(self) print(math.random(1, 1000000), math.random()) end",
        )])
        .unwrap()
        .with_random_seed(seed)
        .with_print(move |l| sink.lock().unwrap().push(l.to_string()));
        let mut tree = std::mem::take(&mut g.tree);
        tree.flush(&mut g.servers());
        assert_eq!(tree.take_script_errors(), Vec::<String>::new());
        said.lock().unwrap().clone()
    };
    assert_eq!(draws(7), draws(7));
    assert_ne!(draws(7), draws(8));
}

#[test]
fn every_finger_reaches_a_script() {
    use ember_input::{TouchPhase, TouchPoint};
    let mut g = Game::new(
        rooted("scripts/a.luau"),
        &[(
            "scripts/a.luau",
            r#"
function process(self)
    local t = input.touches()
    assert(#t == 2 and t[1].id == 4 and t[1].phase == "held")
    assert(t[2].phase == "started" and t[2].position == vec2(3, 9))
end
"#,
        )],
    );
    g.input.touch_points = vec![
        TouchPoint::new(4, Vec2::ZERO, TouchPhase::Stationary),
        TouchPoint::new(7, Vec2::new(3.0, 9.0), TouchPhase::Started),
    ];
    g.frames(1);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
}

/// H2: a HUD asks how tall the screen is.
#[test]
fn a_script_reads_the_size_of_the_screen() {
    use ember_servers::RenderingServer as _;
    let mut tree = NodeTree::new();
    let t = tree.insert(Timer::new(1.0).named("Hud"));
    tree.set_root(t);
    tree.set_script(t, ScriptRef::new("scripts/a.luau"));
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            "export = { tall = float(0) }\nfunction process(self) self.tall = tree.view_size().y end",
        )],
    );
    g.render
        .begin_frame(ember_core::math::Rect::new(0.0, 0.0, 270.0, 600.0));
    g.render.end_frame();
    g.frames(1);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    assert_eq!(g.field(t, "tall"), Some(Variant::Float(600.0)));
}

/// `is_valid` is for a node that may be gone: it says so, with no error.
#[test]
fn is_valid_is_false_for_a_node_that_was_freed() {
    let mut tree = NodeTree::new();
    let root = tree.insert(Timer::new(1.0).named("Root"));
    tree.set_root(root);
    tree.set_script(root, ScriptRef::new("scripts/a.luau"));
    spawn(&mut tree, Timer::new(1.0).named("Gone"));
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            "export = { was = false, is = true }\n\
             function ready(self) self.other = self:get_node('Gone') self.was = self.other:is_valid() self.other:free() end\n\
             function process(self) self.is = self.other:is_valid() end",
        )],
    );
    g.frames(2);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    assert_eq!(g.field(root, "was"), Some(Variant::Bool(true)));
    assert_eq!(g.field(root, "is"), Some(Variant::Bool(false)));
}

// --- v0.4 L2: materials ---

#[test]
fn a_script_reads_and_sets_a_materials_parameters() {
    let mut tree = rooted("scripts/a.luau");
    let mut fade = Shape2D::default().named("Fade");
    fade.material = "dissolve".into();
    let fade = spawn(&mut tree, fade);
    spawn(&mut tree, Shape2D::default().named("Bare"));
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            r#"
export = { before = float(0), after = float(0) }
function ready(self)
    local fade = self:get_node("Fade")
    self.before = fade:material_param("progress")
    fade:set_material_param("progress", 1)
    fade:set_material_param("edge_color", { r = 0, g = 1, b = 0, a = 1 })
    self.after = fade:material_param("progress")
    fade:set_material_param("grain", 6)
    fade:set_material_param("grain", nil)
    assert(self.material_param == nil)
    local ok, e = pcall(function() fade:set_material_param("progres", 1) end)
    assert(not ok and string.find(tostring(e), "has no parameter `progres`", 1, true), tostring(e))
    ok, e = pcall(function() fade:set_material_param("progress", "half") end)
    assert(not ok and string.find(tostring(e), "is a number", 1, true), tostring(e))
    ok, e = pcall(function() self:get_node("Bare"):material_param("x") end)
    assert(not ok and string.find(tostring(e), "`Bare` has no material", 1, true), tostring(e))
end
"#,
        )],
    );
    g.frames(1);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    let root = g.tree.root().unwrap();
    assert_eq!(g.field(root, "before"), Some(Variant::Float(0.5)));
    assert_eq!(g.field(root, "after"), Some(Variant::Float(1.0)));
    let s = g.tree.get_as::<Shape2D>(fade).unwrap();
    assert_eq!(
        s.material_params.get("progress"),
        Some(&Variant::Float(1.0))
    );
    assert_eq!(
        s.material_params.get("edge_color"),
        Some(&Variant::Color(ember_core::Color::rgba(0.0, 1.0, 0.0, 1.0)))
    );
    assert_eq!(s.material_params.get("grain"), None, "nil resets");
}

#[test]
fn a_script_tweens_a_materials_parameter() {
    let mut tree = rooted("scripts/a.luau");
    let mut toy = Shape2D::default().named("Toy");
    toy.material = "dissolve".into();
    let toy = spawn(&mut tree, toy);
    let fade = tree.insert(ember_scene::Tween::default().named("Fade").paused());
    tree.attach(fade, toy).unwrap();
    let mut g = Game::new(
        tree,
        &[(
            "scripts/a.luau",
            r#"
export = { seen = float(0) }
function ready(self)
    local fade = self:get_node("Toy/Fade")
    fade.property = "material_params/progress"
    fade.from = 0
    fade.to = 1
    fade.duration = 1
    fade:play()
end
function process(self)
    self.seen = self:get_node("Toy"):material_param("progress")
end
"#,
        )],
    );
    g.frames(2);
    assert_eq!(g.tree.take_script_errors(), Vec::<String>::new());
    let s = g.tree.get_as::<Shape2D>(toy).unwrap();
    assert_eq!(
        s.material_params.get("progress"),
        Some(&Variant::Float(0.5))
    );
    let root = g.tree.root().unwrap();
    // The script runs before the tween in a frame: it saw the first step.
    assert_eq!(g.field(root, "seen"), Some(Variant::Float(0.25)));
}

#[test]
fn a_texture_a_script_sets_shows_in_the_frame_it_was_set() {
    const PIXEL: &[u8] = include_bytes!("../../../assets/test_fixtures/pixel.png");
    // The sprite runs first, then the script that changes it: without a
    // catch-up the frame would draw the old picture once.
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let pic = tree.insert(ember_scene::Sprite::new("art/a.png").named("Pic"));
    tree.attach(pic, root).unwrap();
    let brain = tree.insert(named("Brain"));
    tree.attach(brain, root).unwrap();
    tree.set_script(brain, ScriptRef::new("scripts/brain.luau"));
    let script = br#"
function process(self, dt)
    tree.find("Pic").texture = "art/b.png"
end
"#;
    let mut g = Game::project(
        tree,
        &[
            ("art/a.png", PIXEL),
            ("art/b.png", PIXEL),
            ("scripts/brain.luau", script),
        ],
    );
    g.frames(1);
    assert!(g.errors().is_empty());
    let assets = g.assets.clone().unwrap();
    let b = assets.texture("art/b.png", &mut g.render).unwrap().get().id;
    let a = assets.texture("art/a.png", &mut g.render).unwrap().get().id;
    assert_ne!(a, b);
    let sprite = g.tree.get_as::<ember_scene::Sprite>(pic).unwrap();
    assert_eq!(sprite.loaded_texture().map(|(id, _)| id), Some(b));
}
