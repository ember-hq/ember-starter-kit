//! The editor on the built-in node library (ADR-069, N1 session 2),
//! headless: a project's scene previews and plays with its textures,
//! an edited file path loads again, nodes are picked by what they draw,
//! and the Add Node list holds the library.

use ember_assets::AssetServer;
use ember_core::ClassDB;
use ember_core::Variant;
use ember_core::math::Rect;
use ember_editor::app::{EditorLayout, pick, preview_camera};
use ember_editor::{Document, EditorConfig, PlaySession};
use ember_input::Input;
use ember_scene::{
    BUILTIN_CLASSES, ClassDbNodes, DrawContext, NodeGroup, PackedScene, Servers, Sprite, TileMap,
    builtin_classes,
};
use ember_servers::{LinearPhysics, MockAudio, MockRenderer, RecordedCall, TextureId};
use glam::Vec2;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A copy of the player demo project, so nothing here edits the repo.
fn demo_copy() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-library-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ember-player/demo");
    copy_dir(&demo, &dir);
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// The demo's main scene, opened as `make editor` opens it: the
/// scene folder for instances, the built-in classes.
fn demo_document(project: &Path) -> Document {
    let scenes = project.join("scenes");
    let assets = AssetServer::new(&scenes).unwrap();
    Document::open_with(scenes.join("main.escene"), builtin_classes(), assets).unwrap()
}

/// The muted servers the editor's preview readies the document with.
struct Preview {
    render: MockRenderer,
    audio: MockAudio,
    physics: LinearPhysics,
    input: Input,
}

impl Preview {
    fn new() -> Self {
        Self {
            render: MockRenderer::new(),
            audio: MockAudio::new(),
            physics: LinearPhysics::new(),
            input: Input::default(),
        }
    }

    fn ready(&mut self, doc: &mut Document) {
        let mut servers = Servers {
            rendering: &mut self.render,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: None,
            scripts: None,
        };
        doc.ready(&mut servers);
    }

    /// The textures one draw of `doc` samples.
    fn drawn_textures(&mut self, doc: &Document) -> HashSet<TextureId> {
        self.render.clear_calls();
        doc.tree().draw(&mut DrawContext::new(&mut self.render));
        textures(self.render.calls())
    }
}

fn textures(calls: &[RecordedCall]) -> HashSet<TextureId> {
    calls
        .iter()
        .filter_map(|c| match c {
            RecordedCall::DrawSprite { texture, .. } => Some(*texture),
            _ => None,
        })
        .collect()
}

fn sprite<'a>(doc: &'a Document, path: &str) -> &'a Sprite {
    doc.tree()
        .get_as::<Sprite>(doc.find(path).unwrap())
        .unwrap()
}

#[test]
fn a_project_scene_previews_with_its_textures() {
    let project = demo_copy();
    let mut doc = demo_document(&project);
    // Paths in the demo are from the project folder (`art/…`), not
    // from `scenes/`.
    assert_eq!(doc.resource_assets().unwrap().root(), project);
    let mut p = Preview::new();
    p.ready(&mut doc);
    // Tiles, the spark sheet and the flame: three textures drawn.
    assert_eq!(p.drawn_textures(&doc).len(), 3);
    let word = doc
        .tree()
        .get_as::<TileMap>(doc.find("Word").unwrap())
        .unwrap();
    assert!(word.tile_set().is_some_and(|s| s.texture_id.is_some()));
    assert_eq!(
        sprite(&doc, "LeftFlame").loaded_texture().map(|(_, s)| s),
        Some(Vec2::new(16.0, 16.0))
    );
}

#[test]
fn play_draws_the_project_textures_too() {
    let project = demo_copy();
    let mut doc = demo_document(&project);
    let mut p = Preview::new();
    p.ready(&mut doc);
    let mut render = MockRenderer::new();
    let play = PlaySession::start(&doc, None, &mut render).unwrap();
    render.clear_calls();
    play.draw(&mut DrawContext::new(&mut render));
    assert_eq!(textures(render.calls()).len(), 3);
}

#[test]
fn editing_a_texture_path_loads_the_new_file_and_undo_the_old() {
    let project = demo_copy();
    let mut doc = demo_document(&project);
    let mut p = Preview::new();
    p.ready(&mut doc);
    let flame = doc.find("LeftFlame").unwrap();
    let size = |doc: &Document| sprite(doc, "LeftFlame").loaded_texture().map(|(_, s)| s);

    doc.set_property(flame, "texture", &Variant::String("art/spark.png".into()))
        .unwrap();
    p.ready(&mut doc);
    assert_eq!(size(&doc), Some(Vec2::new(48.0, 12.0)));

    doc.undo().unwrap();
    p.ready(&mut doc);
    assert_eq!(size(&doc), Some(Vec2::new(16.0, 16.0)));

    doc.set_property(flame, "texture", &Variant::String(String::new()))
        .unwrap();
    p.ready(&mut doc);
    assert_eq!(size(&doc), None, "an empty path draws nothing");
}

#[test]
fn an_added_sprite_is_readied_and_loads_its_texture() {
    let project = demo_copy();
    let mut doc = demo_document(&project);
    let mut p = Preview::new();
    p.ready(&mut doc);
    let id = doc.add_node(doc.root(), "Sprite").unwrap();
    doc.set_property(id, "texture", &Variant::String("art/flame.png".into()))
        .unwrap();
    p.ready(&mut doc);
    let added = doc.tree().get_as::<Sprite>(id).unwrap();
    assert!(added.loaded_texture().is_some());
}

/// The node picked at scene point `world` in the preview.
fn picked(doc: &Document, world: Vec2) -> Option<String> {
    let layout = EditorLayout::default();
    let screen = preview_camera(None, &layout).world_to_screen(world);
    let id = pick(doc, None, &layout, screen)?;
    Some(doc.tree().get(id)?.name().to_string())
}

const SHAPES: &str = r#"(
    format: 1,
    uid: "uid://library_pick",
    nodes: [
        (name: "Root", class: "Node2D"),
        (
            name: "Box",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(100.0, 100.0),
                "size": Vec2(40.0, 20.0),
            },
        ),
        (
            name: "Turned",
            class: "Shape2D",
            parent: ".",
            properties: {
                "position": Vec2(300.0, 100.0),
                "rotation": Float(1.5707964),
                "size": Vec2(40.0, 20.0),
            },
        ),
        (
            name: "Empty",
            class: "Sprite",
            parent: ".",
            properties: {
                "position": Vec2(200.0, 200.0),
            },
        ),
    ],
)"#;

#[test]
fn shapes_and_sprites_are_picked_by_what_they_draw() {
    let scene = PackedScene::from_ron(SHAPES).unwrap();
    let doc = Document::from_scene(&scene, builtin_classes()).unwrap();
    // A shape is centred on its position: 80..120 × 90..110.
    assert_eq!(
        picked(&doc, Vec2::new(100.0, 100.0)).as_deref(),
        Some("Box")
    );
    assert_eq!(picked(&doc, Vec2::new(82.0, 92.0)).as_deref(), Some("Box"));
    assert_eq!(picked(&doc, Vec2::new(118.0, 115.0)), None);
    // Turned a quarter: 20 wide, 40 tall.
    assert_eq!(
        picked(&doc, Vec2::new(300.0, 118.0)).as_deref(),
        Some("Turned")
    );
    assert_eq!(picked(&doc, Vec2::new(318.0, 100.0)), None);
    // A sprite with no texture yet: a 16 × 16 square on its position.
    assert_eq!(
        picked(&doc, Vec2::new(206.0, 194.0)).as_deref(),
        Some("Empty")
    );
    assert_eq!(picked(&doc, Vec2::new(212.0, 200.0)), None);
}

#[test]
fn the_editor_opens_with_the_library_and_keeps_a_game_s_own_classes() {
    let bare = EditorConfig::new(ClassDB::new(), "scene.escene");
    let mut names = bare.classes.names();
    names.sort_unstable();
    // The scene library and the UI controls (v0.3 U4).
    let mut expected = BUILTIN_CLASSES.to_vec();
    expected.extend_from_slice(ember_ui::UI_CLASSES);
    expected.sort_unstable();
    assert_eq!(names, expected);

    #[derive(ember_macros::Node, Default)]
    #[class_name = "Sprite"]
    struct GameSprite {
        name: String,
        #[export]
        size: Vec2,
    }
    impl ember_scene::Node for GameSprite {}

    // A game's own `Button` keeps its name over the UI control (U4).
    #[derive(ember_macros::Node, Default)]
    #[class_name = "Button"]
    struct GameButton {
        name: String,
    }
    impl ember_scene::Node for GameButton {}

    let mut game = ClassDB::new();
    game.register_node::<GameSprite>();
    game.register_node::<GameButton>();
    let config = EditorConfig::new(game, "scene.escene");
    let node = config.classes.instantiate_node("Sprite").unwrap();
    assert!(node.as_any().downcast_ref::<GameSprite>().is_some());
    assert_eq!(config.classes.node_group("Sprite"), None);
    let node = config.classes.instantiate_node("Button").unwrap();
    assert!(node.as_any().downcast_ref::<GameButton>().is_some());
    assert_eq!(config.classes.node_group("Button"), None);
    assert_eq!(config.classes.node_group("Label"), Some(NodeGroup::Ui));
    assert_eq!(
        config.classes.node_group("Camera2D"),
        Some(NodeGroup::Node2D)
    );
}

#[test]
fn outside_a_project_files_load_from_the_scene_folder() {
    let dir = demo_copy();
    std::fs::remove_file(dir.join("game.eproject")).unwrap();
    let doc = demo_document(&dir);
    assert_eq!(
        doc.resource_assets().unwrap().root(),
        doc.assets().unwrap().root()
    );
}

#[test]
fn the_preview_outlines_an_empty_sprite() {
    let scene = PackedScene::from_ron(SHAPES).unwrap();
    let doc = Document::from_scene(&scene, builtin_classes()).unwrap();
    let mut render = MockRenderer::new();
    let layout = EditorLayout::default();
    ember_editor::app::preview::draw(
        &mut DrawContext::new(&mut render),
        &doc,
        None,
        None,
        &layout,
    );
    let outlined = render.calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawRectOutline { rect, .. }
            if *rect == Rect::new(192.0, 192.0, 16.0, 16.0))
    });
    assert!(outlined, "{:?}", render.calls());
}

#[test]
fn the_preview_outlines_collision_shapes() {
    let scene = PackedScene::from_ron(
        r#"(format: 1, uid: "uid://col", nodes: [
            (name: "Root", class: "Node2D"),
            (name: "Wall", class: "StaticBody2D", parent: ".", properties: {"position": Vec2(50.0, 50.0)}),
            (name: "Box", class: "CollisionShape2D", parent: "Wall", properties: {"size": Vec2(20.0, 10.0)}),
        ])"#,
    )
    .unwrap();
    let doc = Document::from_scene(&scene, builtin_classes()).unwrap();
    let mut render = MockRenderer::new();
    ember_editor::app::preview::draw(
        &mut DrawContext::new(&mut render),
        &doc,
        None,
        None,
        &EditorLayout::default(),
    );
    let outlined = render.calls().iter().any(|c| {
        matches!(c, RecordedCall::DrawRectOutline { rect, .. }
            if *rect == Rect::new(40.0, 45.0, 20.0, 10.0))
    });
    assert!(outlined, "{:?}", render.calls());
    assert_eq!(picked(&doc, Vec2::new(55.0, 52.0)).as_deref(), Some("Box"));
}
