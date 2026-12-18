//! v0.4 L2: materials on drawable nodes and on the screen (ADR-097).

use ember_assets::AssetServer;
use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_input::Input;
use ember_scene::{
    DrawContext, Label2D, MaterialParams, Node, Node2D, NodeName, NodeTree, PackedScene,
    ScreenEffect, Servers, Shape2D, Sprite, builtin_classes,
};
use ember_servers::{
    BlendMode, Builtin, LinearPhysics, MockAudio, MockRenderer, RecordedCall, RenderingServer,
    ShaderRef, TextureId,
};
use glam::Vec2;
use std::path::PathBuf;

const VIEW: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 320.0,
    h: 180.0,
};

fn draw_with(tree: &NodeTree, r: &mut MockRenderer) -> Vec<RecordedCall> {
    r.begin_frame(VIEW);
    tree.draw(&mut DrawContext::new(r));
    assert_eq!(r.blend(), BlendMode::Alpha, "the tree leaves it as it was");
    r.end_frame();
    r.take_calls()
}

fn draw(tree: &NodeTree) -> Vec<RecordedCall> {
    draw_with(tree, &mut MockRenderer::new())
}

fn with(nodes: Vec<Box<dyn Node>>) -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    for node in nodes {
        let id = tree.insert_boxed(node);
        tree.attach(id, root).unwrap();
    }
    tree
}

/// Ready (and step) `tree` with `assets` and `r`.
fn step(tree: &mut NodeTree, r: &mut MockRenderer, assets: Option<&AssetServer>, dt: f32) {
    let mut audio = MockAudio::new();
    let mut physics = LinearPhysics::new();
    let input = Input::default();
    let mut servers = Servers {
        rendering: r,
        audio: &mut audio,
        physics: &mut physics,
        input: &input,
        assets,
        scripts: None,
    };
    tree.flush(&mut servers);
    if dt > 0.0 {
        tree.process(&mut servers, dt);
    }
}

fn project(files: &[(&str, &str)]) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-materials-{}-{}",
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
uniform vec4 tint = vec4(1.0, 0.5, 0.0, 1.0);
vec4 fragment() {
    vec4 c = pick(UV);
    return vec4(mix(c.rgb, tint.rgb, strength), c.a);
}
";

fn sprite(material: &str) -> Sprite {
    let mut s = Sprite::default().with_texture(TextureId::new(1), Vec2::splat(8.0));
    s.material = material.into();
    s
}

#[test]
fn a_sprite_draws_through_its_material_with_the_defaults_and_the_scenes_values() {
    let mut s = sprite("dissolve");
    s.material_params.set("progress", Variant::Float(0.75));
    // A material wins over the older effects.
    s.flash = Color::WHITE;
    let calls = draw(&with(vec![Box::new(s)]));
    let (values, shader) = calls
        .iter()
        .find_map(|c| match c {
            RecordedCall::DrawSpriteMaterial { values, shader, .. } => Some((values, shader)),
            _ => None,
        })
        .expect("drawn through the shader");
    assert_eq!(*shader, ShaderRef::Builtin(Builtin::Dissolve));
    assert_eq!(values[0], [0.75, 0.0, 0.0, 0.0], "progress, from the scene");
    let edge = Builtin::Dissolve.code().param("edge_color").unwrap();
    assert_eq!(
        Some(values[1]),
        edge.kind.floats(&edge.default),
        "a default"
    );
    assert!(!calls.iter().any(|c| matches!(
        c,
        RecordedCall::DrawSpriteFx { .. } | RecordedCall::DrawSprite { .. }
    )));
}

#[test]
fn a_shape_is_drawn_on_a_layer_over_its_box_then_laid_in_its_blend() {
    let mut glow = Shape2D::rect(Vec2::new(20.0, 10.0), Color::WHITE).at(Vec2::new(50.0, 40.0));
    glow.material = "outline".into();
    glow.blend = BlendMode::Add;
    let calls = draw(&with(vec![Box::new(glow)]));
    let order: Vec<String> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::BeginLayer { area } => Some(format!("layer {area:?}")),
            RecordedCall::DrawRect { .. } => Some("rect".into()),
            RecordedCall::SetBlend(b) => Some(format!("{b:?}")),
            RecordedCall::EndLayer { shader, blend, .. } => Some(format!("{shader:?} {blend:?}")),
            _ => None,
        })
        .collect();
    let area = Rect::new(40.0, 35.0, 20.0, 10.0);
    assert_eq!(
        order,
        [
            format!("layer {area:?}"),
            "rect".into(),
            "Add".into(),
            "Builtin(Outline) Add".into(),
            "Alpha".into(),
        ]
    );
}

#[test]
fn a_node_without_a_material_draws_as_it_always_did() {
    let calls = draw(&with(vec![
        Box::new(Shape2D::default()),
        Box::new(sprite("")),
        Box::new(Label2D::new("hi")),
    ]));
    assert!(!calls.iter().any(|c| matches!(
        c,
        RecordedCall::BeginLayer { .. }
            | RecordedCall::DrawSpriteMaterial { .. }
            | RecordedCall::DrawScreenMaterial { .. }
    )));
}

#[test]
fn a_screen_effect_shades_what_is_drawn_before_it() {
    let mut under = Shape2D::default();
    under.z = 1.0;
    let mut over = Shape2D::circle(4.0, Color::WHITE);
    over.z = 200.0;
    let mut crt = ScreenEffect::default();
    crt.material_params.set("curve", Variant::Int(0));
    let calls = draw(&with(vec![Box::new(over), Box::new(crt), Box::new(under)]));
    let order: Vec<&str> = calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawRect { .. } => Some("under"),
            RecordedCall::DrawScreenMaterial {
                area,
                shader,
                values,
                ..
            } => {
                assert_eq!(*area, VIEW, "the whole view");
                assert_eq!(*shader, ShaderRef::Builtin(Builtin::Crt));
                assert_eq!(values[0], [0.0; 4], "a whole number is a number");
                Some("crt")
            }
            RecordedCall::DrawCircle { .. } => Some("over"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["under", "crt", "over"]);
    // Its class's default is the CRT: added, it shows one.
    assert_eq!(ScreenEffect::default().material, "crt");
}

#[test]
fn time_comes_from_the_scenes_clock() {
    let mut tree = with(vec![Box::new(sprite("water"))]);
    let mut r = MockRenderer::new();
    step(&mut tree, &mut r, None, 0.25);
    step(&mut tree, &mut r, None, 0.25);
    let calls = draw_with(&tree, &mut r);
    let time = calls.iter().find_map(|c| match c {
        RecordedCall::DrawSpriteMaterial { time, .. } => Some(*time),
        _ => None,
    });
    assert_eq!(time, Some(0.5));
}

#[test]
fn a_custom_shader_loads_from_the_project_and_shows_its_parameters() {
    let dir = project(&[("shaders/glow.eshader", GLOW)]);
    let assets = AssetServer::new(&dir).unwrap();
    let mut s = sprite("shaders/glow.eshader");
    s.material_params.set("strength", Variant::Float(1.0));
    let mut tree = with(vec![Box::new(s)]);
    let mut r = MockRenderer::new();
    step(&mut tree, &mut r, Some(&assets), 0.0);
    let id = r
        .take_calls()
        .iter()
        .find_map(|c| match c {
            RecordedCall::CreateShader { id, label } => {
                assert_eq!(label, "shaders/glow.eshader");
                Some(*id)
            }
            _ => None,
        })
        .expect("compiled when the node is ready");
    assert!(tree.take_script_errors().is_empty());
    let calls = draw_with(&tree, &mut r);
    let values = calls
        .iter()
        .find_map(|c| match c {
            RecordedCall::DrawSpriteMaterial { shader, values, .. } => {
                assert_eq!(*shader, ShaderRef::Custom(id));
                Some(values.clone())
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(values, [[1.0, 0.0, 0.0, 0.0], [1.0, 0.5, 0.0, 1.0]]);
    let node = tree.children(tree.root().unwrap())[0];
    let code = tree.get(node).unwrap().material().unwrap().code().unwrap();
    assert_eq!(code.param_names(), "strength, tint");
    assert_eq!(code.params[0].doc, "how much");
}

#[test]
fn a_broken_shader_is_an_error_once_and_the_node_draws_plainly() {
    let dir = project(&[(
        "shaders/bad.eshader",
        "uniform float a = 1.0;\nuniform mat3 m;\nvec4 fragment() { return pick(UV); }\n",
    )]);
    let assets = AssetServer::new(&dir).unwrap();
    let mut tree = with(vec![
        Box::new(sprite("shaders/bad.eshader").named("Hero")),
        Box::new(sprite("glw").named("Typo")),
    ]);
    let mut r = MockRenderer::new();
    step(&mut tree, &mut r, Some(&assets), 0.0);
    step(&mut tree, &mut r, Some(&assets), 0.1);
    step(&mut tree, &mut r, Some(&assets), 0.1);
    let errors = tree.take_script_errors();
    assert_eq!(errors.len(), 2, "each once: {errors:?}");
    assert!(
        errors[0].starts_with("shaders/bad.eshader:2: `mat3` cannot be a parameter"),
        "{}",
        errors[0]
    );
    assert!(errors[0].ends_with("(Hero)"), "{}", errors[0]);
    assert!(
        errors[1].contains("no material called `glw` (Typo)"),
        "{}",
        errors[1]
    );
    assert!(errors[1].contains("outline, flash, dissolve, water, crt"));
    let calls = draw_with(&tree, &mut r);
    let plain = calls
        .iter()
        .filter(|c| matches!(c, RecordedCall::DrawSprite { .. }))
        .count();
    assert_eq!(plain, 2, "both drawn plainly");
}

#[test]
fn a_shader_the_compiler_refuses_says_the_files_line() {
    let dir = project(&[("shaders/glow.eshader", GLOW)]);
    let assets = AssetServer::new(&dir).unwrap();
    let mut tree = with(vec![Box::new(sprite("shaders/glow.eshader"))]);
    let mut r = MockRenderer::new();
    let offset = ember_servers::ShaderCode::lines_before(ember_servers::ShaderTarget::Picture);
    r.refuse_shaders = Some(format!(
        "Fragment shader error:\nERROR: 0:{}: 'pick' : no matching overloaded function found",
        offset + 4
    ));
    step(&mut tree, &mut r, Some(&assets), 0.0);
    let errors = tree.take_script_errors();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].starts_with("shaders/glow.eshader:4: 'pick' : no matching"),
        "{}",
        errors[0]
    );
}

#[test]
fn a_fixed_shader_loads_when_its_file_changes_and_a_changed_one_reloads() {
    let dir = project(&[("shaders/glow.eshader", "vec4 nothing() {}\n")]);
    let file = dir.join("shaders/glow.eshader");
    let assets = AssetServer::new(&dir).unwrap();
    let mut tree = with(vec![Box::new(sprite("shaders/glow.eshader"))]);
    let mut r = MockRenderer::new();
    step(&mut tree, &mut r, Some(&assets), 0.0);
    assert_eq!(tree.take_script_errors().len(), 1);
    let later = |secs: u64| std::time::SystemTime::now() + std::time::Duration::from_secs(secs);
    std::fs::write(&file, GLOW).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later(5))
        .unwrap();
    step(&mut tree, &mut r, Some(&assets), 0.1);
    assert!(tree.take_script_errors().is_empty());
    let first = r
        .take_calls()
        .iter()
        .find_map(|c| match c {
            RecordedCall::CreateShader { id, .. } => Some(*id),
            _ => None,
        })
        .expect("tried again once fixed");
    // Hot reload, as the editor's Play does it.
    std::fs::write(&file, GLOW.replace("0.5", "0.25")).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later(10))
        .unwrap();
    let reloaded = assets.reload_changed(Some(&mut r), None);
    assert_eq!(reloaded.len(), 1);
    assert!(reloaded[0].1.is_ok());
    let calls = r.take_calls();
    assert!(calls.contains(&RecordedCall::DestroyShader(first)));
    let calls = draw_with(&tree, &mut r);
    let (shader, values) = calls
        .iter()
        .find_map(|c| match c {
            RecordedCall::DrawSpriteMaterial { shader, values, .. } => {
                Some((*shader, values.clone()))
            }
            _ => None,
        })
        .unwrap();
    assert_ne!(shader, ShaderRef::Custom(first), "the new program");
    assert_eq!(values[0][0], 0.25, "the new default");
    // A reload that breaks keeps the shader before it, and says why.
    std::fs::write(&file, "uniform float = 1.0;\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later(15))
        .unwrap();
    let reloaded = assets.reload_changed(Some(&mut r), None);
    let e = reloaded[0].1.as_ref().unwrap_err().to_string();
    assert!(e.starts_with("shaders/glow.eshader:1:"), "{e}");
    let calls = draw_with(&tree, &mut r);
    assert!(calls.iter().any(|c| matches!(c,
        RecordedCall::DrawSpriteMaterial { shader: s, .. } if *s == shader)));
}

#[test]
fn materials_round_trip_through_a_scene_and_defaults_write_nothing() {
    let db = builtin_classes();
    let mut tree = NodeTree::with_root(Node2D::new().named("Root"));
    let root = tree.root().unwrap();
    let mut water = Shape2D::default().named("Pond");
    water.material = "water".into();
    water.material_params.set("speed", Variant::Float(3.0));
    let pond = tree.insert(water);
    tree.attach(pond, root).unwrap();
    let crt = tree.insert(ScreenEffect::default().named("Crt"));
    tree.attach(crt, root).unwrap();
    let saved = PackedScene::from_tree(&tree, root, &db, "uid://pond").unwrap();
    let text = saved.to_ron();
    assert!(text.contains(r#""material": String("water")"#), "{text}");
    let params = text.find(r#""material_params": Map({"#).expect("saved");
    assert!(
        text[params..]
            .trim_start_matches(r#""material_params": Map({"#)
            .trim_start()
            .starts_with(r#""speed": Float(3.0),"#),
        "{text}"
    );
    let back_scene = PackedScene::from_ron(&text).unwrap();
    let mut back = NodeTree::new();
    let tracked = back_scene.instantiate_tracked(&db, &mut back).unwrap();
    let pond = back.find(tracked.root, "Pond").unwrap();
    let pond = back.get_as::<Shape2D>(pond).unwrap();
    assert_eq!(pond.material, "water");
    assert_eq!(
        pond.material_params.get("speed"),
        Some(&Variant::Float(3.0))
    );
    // Resaved: the same text.
    let again = back_scene
        .resave(&back, tracked.root, &db, &tracked.origins)
        .unwrap();
    assert_eq!(again.to_ron(), text);
    // A node added since writes only what differs from its class
    // (ADR-092): a ScreenEffect left on its CRT, nothing.
    let added = back.insert(ScreenEffect::default().named("Added"));
    back.attach(added, tracked.root).unwrap();
    let text = back_scene
        .resave(&back, tracked.root, &db, &tracked.origins)
        .unwrap()
        .to_ron();
    let start = text.find(r#"name: "Added""#).unwrap();
    let entry = &text[start..start + text[start..].find(")").unwrap()];
    assert!(!entry.contains("material"), "{entry}");
    assert!(!entry.contains("properties"), "{entry}");
}

#[test]
fn params_are_a_map_property_any_tool_can_set() {
    let mut s = Shape2D::default();
    let mut map = std::collections::BTreeMap::new();
    map.insert("progress".to_string(), Variant::Float(0.3));
    assert!(s.set_property("material_params", &Variant::Map(map.clone())));
    assert_eq!(s.material_params, MaterialParams(map.clone()));
    assert_eq!(s.get_property("material_params"), Some(Variant::Map(map)));
    assert!(!s.set_property("material_params", &Variant::Float(1.0)));
    assert!(s.set_property("material", &Variant::String("dissolve".into())));
    assert!(s.material_params_mut().is_some());
}
