//! A `Tween` moves one parameter of a material (ADR-097):
//! `property: "material_params/progress"`.

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_input::Input;
use ember_scene::tween::Repeat;
use ember_scene::{
    DrawContext, Node, Node2D, NodeId, NodeTree, PackedScene, Servers, Shape2D, Sprite, Tween,
    builtin_classes,
};
use ember_servers::{
    LinearPhysics, MockAudio, MockRenderer, RecordedCall, RenderingServer, TextureId,
};
use glam::Vec2;
use std::path::PathBuf;

const DT: f32 = 0.25;

const VIEW: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 320.0,
    h: 180.0,
};

struct World {
    tree: NodeTree,
    r: MockRenderer,
    assets: Option<AssetServer>,
}

impl World {
    fn new() -> Self {
        Self::with(NodeTree::with_root(Node2D::new()), None)
    }

    fn with(tree: NodeTree, assets: Option<AssetServer>) -> Self {
        Self {
            tree,
            r: MockRenderer::new(),
            assets,
        }
    }

    fn add(&mut self, parent: NodeId, node: impl Node) -> NodeId {
        let id = self.tree.insert(node);
        self.tree.attach(id, parent).unwrap();
        id
    }

    fn root(&self) -> NodeId {
        self.tree.root().unwrap()
    }

    /// Ready what is new, then `n` frames of [`DT`].
    fn frames(&mut self, n: usize) {
        let mut audio = MockAudio::new();
        let mut physics = LinearPhysics::new();
        let input = Input::default();
        let mut servers = Servers {
            rendering: &mut self.r,
            audio: &mut audio,
            physics: &mut physics,
            input: &input,
            assets: self.assets.as_ref(),
            scripts: None,
        };
        self.tree.flush(&mut servers);
        for _ in 0..n {
            self.tree.process(&mut servers, DT);
        }
    }

    fn param(&self, node: NodeId, name: &str) -> Option<Variant> {
        let n = self.tree.get(node).unwrap();
        n.material().unwrap().params.get(name).cloned()
    }

    fn running(&self, tween: NodeId) -> bool {
        self.tree.get_as::<Tween>(tween).unwrap().is_running()
    }
}

fn float(v: Option<Variant>) -> f64 {
    match v {
        Some(Variant::Float(f)) => f,
        other => panic!("not a float: {other:?}"),
    }
}

fn dissolving() -> Shape2D {
    let mut s = Shape2D::default().named("Toy");
    s.material = "dissolve".into();
    s
}

#[test]
fn a_tween_moves_a_built_in_parameter_from_the_shaders_default() {
    let mut w = World::new();
    let root = w.root();
    let toy = w.add(root, dissolving());
    let fade = w.add(toy, Tween::to("material_params/progress", 1.0_f32, 1.0));
    w.frames(2);
    // `progress` starts at the dissolve's default, 0.5: halfway to 1.
    assert!((float(w.param(toy, "progress")) - 0.75).abs() < 1e-6);
    assert!(w.running(fade));
    w.frames(2);
    assert_eq!(w.param(toy, "progress"), Some(Variant::Float(1.0)));
    assert!(!w.running(fade));
    // Nothing else of the node moved.
    assert_eq!(w.param(toy, "edge_width"), None);
}

#[test]
fn colours_and_the_builder_tween_too_and_a_set_value_is_the_start() {
    let mut w = World::new();
    let root = w.root();
    let mut toy = dissolving();
    toy.material_params.set("edge_width", Variant::Float(0.0));
    let toy = w.add(root, toy);
    w.add(
        toy,
        Tween::to("", Color::rgba(0.0, 0.0, 1.0, 1.0), 1.0)
            .material_param("edge_color")
            .from(Color::rgba(1.0, 0.0, 0.0, 1.0)),
    );
    w.add(toy, Tween::to("material_params/edge_width", 0.4_f32, 1.0));
    w.frames(2);
    assert_eq!(
        w.param(toy, "edge_color"),
        Some(Variant::Color(Color::rgba(0.5, 0.0, 0.5, 1.0)))
    );
    // From the scene's own value, 0, not the default 0.08.
    assert!((float(w.param(toy, "edge_width")) - 0.2).abs() < 1e-6);
}

#[test]
fn a_tween_that_cannot_move_a_parameter_stops_and_changes_nothing() {
    let mut w = World::new();
    let root = w.root();
    let toy = w.add(root, dissolving());
    let bare = w.add(root, Shape2D::default().named("Bare"));
    let typo = w.add(toy, Tween::to("material_params/progres", 1.0_f32, 1.0));
    let kind = w.add(toy, Tween::to("material_params/progress", Vec2::ONE, 1.0));
    let none = w.add(bare, Tween::to("material_params/progress", 1.0_f32, 1.0));
    w.frames(1);
    for t in [typo, kind, none] {
        assert!(!w.running(t));
    }
    assert_eq!(w.param(toy, "progres"), None);
    assert_eq!(w.param(toy, "progress"), None);
    assert_eq!(w.param(bare, "progress"), None);
}

#[test]
fn a_tween_on_a_parameter_comes_from_a_scene_file() {
    let text = r#"(
    format: 1,
    uid: "uid://fade",
    nodes: [
        (name: "Root", class: "Node2D"),
        (
            name: "Toy",
            class: "Shape2D",
            parent: ".",
            properties: {
                "material": String("dissolve"),
            },
        ),
        (
            name: "Fade",
            class: "Tween",
            parent: "Toy",
            properties: {
                "property": String("material_params/progress"),
                "from": Float(0.0),
                "to": Float(1.0),
                "duration": Float(2.0),
                "repeat": String("PingPong"),
            },
        ),
    ],
)"#;
    let scene = PackedScene::from_ron(text).unwrap();
    let mut tree = NodeTree::new();
    let root = scene.instantiate(&builtin_classes(), &mut tree).unwrap();
    tree.set_root(root);
    let mut w = World::with(tree, None);
    let toy = w.tree.find(root, "Toy").unwrap();
    let fade = w.tree.find(root, "Toy/Fade").unwrap();
    assert_eq!(
        w.tree.get_as::<Tween>(fade).unwrap().repeat,
        Repeat::PingPong
    );
    w.frames(2);
    assert!((float(w.param(toy, "progress")) - 0.25).abs() < 1e-6);
    w.frames(8);
    // 2.5 s: on the way back, a quarter down.
    assert!((float(w.param(toy, "progress")) - 0.75).abs() < 1e-6);
    assert!(w.running(fade));
}

fn project(files: &[(&str, &str)]) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-material-tweens-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    dir
}

const GLOW: &str = "uniform float strength = 0.5; // how much
uniform int steps = 3;
vec4 fragment() {
    vec4 c = pick(UV);
    return vec4(c.rgb * strength, c.a);
}
";

/// The values the sprite was last drawn with.
fn drawn(w: &mut World) -> Vec<[f32; 4]> {
    w.r.begin_frame(VIEW);
    w.tree.draw(&mut DrawContext::new(&mut w.r));
    w.r.end_frame();
    w.r.take_calls()
        .into_iter()
        .find_map(|c| match c {
            RecordedCall::DrawSpriteMaterial { values, .. } => Some(values),
            _ => None,
        })
        .expect("drawn through its material")
}

#[test]
fn a_shader_reloaded_while_a_tween_runs_keeps_it_running() {
    let dir = project(&[("shaders/glow.eshader", GLOW)]);
    let file = dir.join("shaders/glow.eshader");
    let assets = AssetServer::new(&dir).unwrap();
    let mut sprite = Sprite::default().with_texture(TextureId::new(1), Vec2::splat(8.0));
    sprite.material = "shaders/glow.eshader".into();
    let mut w = World::with(NodeTree::with_root(Node2D::new()), Some(assets));
    let root = w.root();
    let glow = w.add(root, sprite);
    let tween = w.add(glow, Tween::to("material_params/strength", 1.5_f32, 1.0));
    let steps = w.add(glow, Tween::to("material_params/steps", 5, 1.0));
    w.frames(1);
    assert!((float(w.param(glow, "strength")) - 0.75).abs() < 1e-6);
    assert!(!w.running(steps), "an int does not tween");
    assert_eq!(w.param(glow, "steps"), None);

    // The file changes while the tween runs, as a save in the editor.
    std::fs::write(&file, GLOW.replace("c.rgb * strength", "c.rgb + strength")).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let reloaded = w
        .assets
        .as_ref()
        .unwrap()
        .reload_changed(Some(&mut w.r), None);
    assert_eq!(reloaded.len(), 1);
    assert!(reloaded[0].1.is_ok(), "{:?}", reloaded[0].1);
    w.frames(1);
    assert!(w.running(tween));
    assert!((float(w.param(glow, "strength")) - 1.0).abs() < 1e-6);
    assert_eq!(drawn(&mut w)[0][0], 1.0, "the new program gets the value");
    w.frames(2);
    assert_eq!(w.param(glow, "strength"), Some(Variant::Float(1.5)));
    assert_eq!(drawn(&mut w)[0][0], 1.5);
    assert!(!w.running(tween));
    assert!(w.tree.take_script_errors().is_empty());
}
