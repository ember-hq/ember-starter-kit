//! Scripts attached to nodes through `LuaHost` (ADR-068, S1 session 1):
//! callbacks in order, `self` reading and writing the node, exported
//! fields with scene-file overrides, errors that stop one script only,
//! and the sandbox.

use ember_core::{Color, Variant};
use ember_input::Input;
use ember_scene::{
    Node2D, NodeId, NodeTree, PackedScene, Path2D, ScriptHost, ScriptRef, Servers, Shape2D,
    builtin_classes,
};
use ember_script::LuaHost;
use ember_servers::{LinearPhysics, MockAudio, MockRenderer};
use glam::Vec2;

const DT: f32 = 0.5;

struct Game {
    tree: NodeTree,
    host: LuaHost,
    render: MockRenderer,
    audio: MockAudio,
    physics: LinearPhysics,
    input: Input,
}

impl Game {
    fn new(tree: NodeTree, scripts: &[(&str, &str)]) -> Self {
        Self {
            tree,
            host: LuaHost::from_sources(scripts.iter().copied()).unwrap(),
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
            assets: None,
            scripts: Some(&self.host),
        }
    }

    fn frames(&mut self, n: usize) {
        let mut tree = std::mem::take(&mut self.tree);
        tree.flush(&mut self.servers());
        for _ in 0..n {
            tree.process(&mut self.servers(), DT);
            tree.physics_process(&mut self.servers(), DT);
        }
        self.tree = tree;
    }

    fn shape(&self, id: NodeId) -> &Shape2D {
        self.tree.get_as::<Shape2D>(id).unwrap()
    }

    fn export(&self, id: NodeId, key: &str) -> Option<Variant> {
        let instance = self.tree.script(id)?.instance()?;
        self.host.export(instance, key)
    }
}

/// A tree of one scripted `Shape2D` under the root.
fn one(script: ScriptRef) -> (NodeTree, NodeId) {
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let id = tree.insert(Shape2D::default());
    tree.attach(id, root).unwrap();
    tree.set_script(id, script);
    (tree, id)
}

const ORDER: &str = r#"
export = { log = "" }
function ready(self) self.log ..= "R" end
function process(self, dt) self.log ..= "P" end
function physics_process(self, dt) self.log ..= "F" end
"#;

#[test]
fn ready_runs_once_then_process_and_physics_process_each_frame() {
    let (tree, id) = one(ScriptRef::new("scripts/order.luau"));
    let mut g = Game::new(tree, &[("scripts/order.luau", ORDER)]);
    g.frames(2);
    assert_eq!(g.export(id, "log"), Some(Variant::String("RPFPF".into())));
}

const MOVER: &str = r#"
export = { speed = 10 }
function ready(self)
  self.start = self.position
end
function process(self, dt)
  self.position += vec2(self.speed * dt, 0)
  self.radius = 4
  self.color = { r = 1, g = 0, b = 0 }
end
"#;

#[test]
fn self_reads_and_writes_the_node_it_extends() {
    let (tree, id) = one(ScriptRef::new("scripts/mover.luau"));
    let mut g = Game::new(tree, &[("scripts/mover.luau", MOVER)]);
    g.frames(4);
    let s = g.shape(id);
    assert_eq!(s.transform.position, Vec2::new(20.0, 0.0));
    assert_eq!(s.radius, 4.0, "an integer goes into a float property");
    assert_eq!(s.color, Color::RED);
    // `start` is the instance's own field, not a property.
    assert_eq!(g.export(id, "start"), None, "own fields are not exports");
}

#[test]
fn exports_start_at_the_script_default_or_the_scene_value() {
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let slow = tree.insert(Shape2D::default());
    let fast = tree.insert(Shape2D::default());
    tree.attach(slow, root).unwrap();
    tree.attach(fast, root).unwrap();
    tree.set_script(slow, ScriptRef::new("scripts/mover.luau"));
    tree.set_script(
        fast,
        ScriptRef::new("scripts/mover.luau").with("speed", Variant::Int(30)),
    );
    let mut g = Game::new(tree, &[("scripts/mover.luau", MOVER)]);
    g.frames(2);
    assert_eq!(g.shape(slow).transform.position.x, 10.0);
    assert_eq!(g.shape(fast).transform.position.x, 30.0);
    assert_eq!(g.export(fast, "speed"), Some(Variant::Int(30)));
    assert_eq!(g.host.instances(), 2, "one file, two instances");
}

#[test]
fn a_failing_script_stops_once_and_the_game_goes_on() {
    let broken = r#"
function process(self, dt)
  self.position = "far away"
end
"#;
    let crashing = "function ready(self)\n  error(\"boom\")\nend\n";
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let a = tree.insert(Shape2D::default());
    let b = tree.insert(Shape2D::default());
    let c = tree.insert(Shape2D::default());
    let d = tree.insert(Shape2D::default());
    for id in [a, b, c, d] {
        tree.attach(id, root).unwrap();
    }
    tree.set_script(a, ScriptRef::new("scripts/broken.luau"));
    tree.set_script(b, ScriptRef::new("scripts/crashing.luau"));
    tree.set_script(c, ScriptRef::new("scripts/missing.luau"));
    tree.set_script(d, ScriptRef::new("scripts/mover.luau"));
    let mut g = Game::new(
        tree,
        &[
            ("scripts/broken.luau", broken),
            ("scripts/crashing.luau", crashing),
            ("scripts/mover.luau", MOVER),
        ],
    );
    g.frames(3);
    let errors = g.tree.take_script_errors();
    assert_eq!(errors.len(), 3, "{errors:#?}");
    assert!(errors.contains(&"scripts/missing.luau: script not found".to_string()));
    assert!(
        errors
            .iter()
            .any(|e| e.starts_with("scripts/crashing.luau:2:") && e.ends_with("boom")),
        "{errors:#?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.starts_with("scripts/broken.luau:3:") && e.contains("expected a vector")),
        "{errors:#?}"
    );
    for id in [a, b, c] {
        assert!(g.tree.script(id).unwrap().failed());
    }
    // The healthy script kept going; the broken node is untouched.
    assert_eq!(g.shape(d).transform.position.x, 15.0);
    assert_eq!(g.shape(a).transform.position, Vec2::ZERO);
    g.frames(3);
    assert!(g.tree.take_script_errors().is_empty(), "reported once");
}

#[test]
fn a_kept_self_reaches_its_node_through_the_tree() {
    // Top-level globals are shared by every node running the file: the
    // last node readied leaves its `self` in `kept`. `self` is a node
    // handle, so the first node reaches the last one (idle, in the tree)
    // through it too.
    let leaky = r#"
export = { reached = false }
kept = nil
function ready(self) kept = self end
function process(self, dt)
  self.reached = pcall(function() return kept.position end)
end
"#;
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let first = tree.insert(Shape2D::default());
    let last = tree.insert(Shape2D::default());
    tree.attach(first, root).unwrap();
    tree.attach(last, root).unwrap();
    tree.set_script(first, ScriptRef::new("scripts/leaky.luau"));
    tree.set_script(last, ScriptRef::new("scripts/leaky.luau"));
    let mut g = Game::new(tree, &[("scripts/leaky.luau", leaky)]);
    g.frames(1);
    assert!(g.tree.take_script_errors().is_empty());
    assert_eq!(g.export(first, "reached"), Some(Variant::Bool(true)));
    assert_eq!(g.export(last, "reached"), Some(Variant::Bool(true)));
}

#[test]
fn the_sandbox_holds_for_attached_scripts() {
    let sneaky = r#"
export = { found = "" }
function ready(self)
  for _, name in { "os", "io", "debug", "loadstring", "getfenv", "setfenv" } do
    if _G[name] ~= nil then self.found ..= name .. " " end
  end
  for _, path in { "init", "../secret", "scripts/../x", "/etc/passwd" } do
    if pcall(require, path) then self.found ..= "require:" .. path .. " " end
  end
  local ok = pcall(function() math.floor = nil end)
  if ok then self.found ..= "math-writable" end
  ok = pcall(function() vec2 = nil end)
  if ok and vec2 == nil then self.found ..= "vec2-gone" end
end
"#;
    let (tree, id) = one(ScriptRef::new("scripts/sneaky.luau"));
    let mut g = Game::new(tree, &[("scripts/sneaky.luau", sneaky)]);
    g.frames(1);
    assert!(g.tree.take_script_errors().is_empty());
    assert_eq!(g.export(id, "found"), Some(Variant::String(String::new())));
}

#[test]
fn removed_nodes_free_their_instances() {
    let (tree, id) = one(ScriptRef::new("scripts/mover.luau"));
    let mut g = Game::new(tree, &[("scripts/mover.luau", MOVER)]);
    g.frames(1);
    assert_eq!(g.host.instances(), 1);
    g.tree.remove(id);
    g.frames(1);
    assert_eq!(g.host.instances(), 0);
}

#[test]
fn a_script_set_after_ready_still_gets_ready_first() {
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    let id = tree.insert(Shape2D::default());
    tree.attach(id, root).unwrap();
    let mut g = Game::new(tree, &[("scripts/order.luau", ORDER)]);
    g.frames(1);
    g.tree.set_script(id, ScriptRef::new("scripts/order.luau"));
    g.frames(1);
    assert_eq!(g.export(id, "log"), Some(Variant::String("RPF".into())));
}

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://scripted",
    nodes: [
        (name: "Root", class: "Node2D"),
        (
            name: "Bob",
            class: "Shape2D",
            parent: ".",
            script: "scripts/mover.luau",
            properties: {
                "position": Vec2(5.0, 0.0),
                "speed": Int(2),
            },
        ),
    ],
)"#;

#[test]
fn a_scene_file_attaches_scripts_and_keeps_their_exports() {
    let classes = builtin_classes();
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(SCENE)
        .unwrap()
        .instantiate(&classes, &mut tree)
        .unwrap();
    tree.set_root(root);
    let bob = tree.find(root, "Bob").unwrap();
    assert_eq!(tree.script(bob).unwrap().path, "scripts/mover.luau");
    assert_eq!(
        tree.script(bob).unwrap().overrides.get("speed"),
        Some(&Variant::Int(2))
    );
    let saved = PackedScene::from_tree(&tree, root, &classes, "uid://scripted")
        .unwrap()
        .to_ron();
    assert!(saved.contains(r#"script: "scripts/mover.luau""#), "{saved}");
    assert!(saved.contains(r#""speed": Int(2)"#), "{saved}");

    let mut g = Game::new(tree, &[("scripts/mover.luau", MOVER)]);
    g.frames(2);
    assert_eq!(g.shape(bob).transform.position.x, 7.0);
}

/// ADR-068's gate, through the whole path: 1,000 scripted nodes, each
/// `process` reading and writing `self.position`, in under 4 ms a frame.
/// Timed only in release (`cargo test --release`).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing needs --release")]
fn a_thousand_scripted_nodes_fit_the_frame_budget() {
    let walker = "function process(self, dt)\n  self.position += vec2(60 * dt, 0)\nend\n";
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    for _ in 0..1000 {
        let id = tree.insert(Node2D::default());
        tree.attach(id, root).unwrap();
        tree.set_script(id, ScriptRef::new("scripts/walker.luau"));
    }
    let mut g = Game::new(tree, &[("scripts/walker.luau", walker)]);
    let mut tree = std::mem::take(&mut g.tree);
    tree.flush(&mut g.servers());
    for _ in 0..10 {
        tree.process(&mut g.servers(), 1.0 / 60.0);
    }
    let frames = 100;
    let t = std::time::Instant::now();
    for _ in 0..frames {
        tree.process(&mut g.servers(), 1.0 / 60.0);
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    eprintln!("{ms:.3} ms per frame of 1,000 scripted nodes");
    assert!(tree.take_script_errors().is_empty());
    assert!(ms < 4.0, "{ms:.3} ms per frame of 1,000 scripted nodes");
}

/// A tree of `n` `Path2D`s under the root, all with `path` as script.
fn paths(n: usize, path: &str) -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::default());
    let root = tree.root().unwrap();
    for _ in 0..n {
        let id = tree.insert(Path2D::default());
        tree.attach(id, root).unwrap();
        tree.set_script(id, ScriptRef::new(path));
    }
    tree
}

#[test]
fn an_export_hidden_by_a_property_warns_once() {
    const DECK: &str = r#"
export = { width = 36, speed = 40 }
function process(self) self.seen = self.width; assert(self.seen == 2) end
"#;
    let mut g = Game::new(
        paths(3, "scripts/deck.luau"),
        &[("scripts/deck.luau", DECK)],
    );
    g.host = LuaHost::from_sources([("scripts/deck.luau", DECK)])
        .unwrap()
        .with_classes(std::sync::Arc::new(builtin_classes()));
    g.frames(3);
    assert_eq!(
        g.tree.take_script_warnings(),
        [
            "scripts/deck.luau: export `width` is hidden by Path2D's own property `width`: \
          `self.width` is the property; rename the export"
        ],
        "once for three nodes and three frames"
    );
    assert!(
        g.tree.take_script_errors().is_empty(),
        "the script runs on, and the property still wins"
    );
    g.frames(1);
    assert!(g.tree.take_script_warnings().is_empty());
}

#[test]
fn each_hidden_export_of_each_script_warns() {
    let mut tree = paths(1, "scripts/a.luau");
    let root = tree.root().unwrap();
    let id = tree.insert(Path2D::default());
    tree.attach(id, root).unwrap();
    tree.set_script(id, ScriptRef::new("scripts/b.luau"));
    // No callbacks, and no classes given to the host.
    let mut g = Game::new(
        tree,
        &[
            ("scripts/a.luau", "export = { width = 1, closed = true }"),
            ("scripts/b.luau", "export = { width = 1 }"),
        ],
    );
    g.frames(1);
    let warnings = g.tree.take_script_warnings();
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert!(warnings[0].contains("a property of its node"));
}

#[test]
fn an_export_hidden_by_a_node_method_warns_once() {
    const SCRIPT: &str = r#"
export = { free = 3, emit = 1, speed = 2 }
function process(self) assert(type(self.free) == "function") end
"#;
    let mut g = Game::new(paths(2, "scripts/a.luau"), &[]);
    g.host = LuaHost::from_sources([("scripts/a.luau", SCRIPT)])
        .unwrap()
        .with_classes(std::sync::Arc::new(builtin_classes()));
    g.frames(2);
    let warnings = g.tree.take_script_warnings();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(
        warnings[1],
        "scripts/a.luau: export `free` is hidden by every node's method `free`: \
         `self.free` is the method; rename the export"
    );
    assert!(
        g.tree.take_script_errors().is_empty(),
        "the method still wins"
    );
}

#[test]
fn an_export_with_a_name_of_its_own_does_not_warn() {
    // `width` is no property of a `Shape2D`.
    let (tree, _) = one(ScriptRef::new("scripts/a.luau"));
    let source = "export = { width = 36, deck_width = 3 }\nfunction ready(self) end";
    let mut g = Game::new(tree, &[("scripts/a.luau", source)]);
    g.frames(2);
    assert!(g.tree.take_script_warnings().is_empty());
    assert!(g.tree.take_script_errors().is_empty());
}

#[test]
fn a_hot_reload_that_hides_an_export_warns() {
    let text = std::rc::Rc::new(std::cell::RefCell::new(
        "export = { deck_width = 36 }".to_string(),
    ));
    let mut g = Game::new(paths(1, "scripts/deck.luau"), &[]);
    let source = text.clone();
    g.host = LuaHost::new(move |_| Some(source.borrow().clone())).unwrap();
    g.frames(1);
    assert!(g.tree.take_script_warnings().is_empty());
    *text.borrow_mut() = "export = { width = 36 }".to_string();
    g.tree.reload_scripts(&g.host);
    g.frames(2);
    assert_eq!(g.tree.take_script_warnings().len(), 1);
}
