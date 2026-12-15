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
