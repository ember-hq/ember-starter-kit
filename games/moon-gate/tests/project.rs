//! Moon Gate's project (ADR-067): `game.eproject` boots the same game as
//! `boot_tree`, on mocks, from the built-in files and from the folder.

use ember::ProjectRun;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};
use moon_gate::menu::Title;
use moon_gate::progress::{PROGRESS, Progress};
use moon_gate::scene::{self, Courtyard};

type Game = SceneLoop<MockRenderer, MockAudio>;

fn load() -> ember::project::LoadedProject {
    ProjectRun::embedded(scene::project_files())
        .classes(scene::register)
        .tree(|tree| scene::add_progress(tree, None))
        .load()
        .expect("game.eproject loads")
        .0
}

fn root_as<T: Node>(g: &Game) -> Option<&T> {
    g.tree.get_as::<T>(g.tree.root()?)
}

#[test]
fn the_project_describes_the_embedded_game() {
    let p = load();
    assert_eq!(p.project.slug, "moon-gate");
    assert_eq!(p.project.version, env!("CARGO_PKG_VERSION"));
    let config = p.window_config();
    assert_eq!(config.title, "Moon Gate - Powered by Ember");
    assert_eq!(
        (config.width, config.height),
        (scene::CANVAS.x as i32, scene::CANVAS.y as i32)
    );
    // The project's action map is the one the web build embeds.
    assert_eq!(
        p.actions.as_ref().map(ActionMap::to_ron),
        Some(scene::action_map().to_ron())
    );
}

#[test]
fn the_project_boots_on_the_title_and_plays() {
    let p = load();
    let mut g: Game = p.scene_loop(MockRenderer::new(), MockAudio::new());
    assert_eq!(g.virtual_resolution().map(|v| v.size), Some(scene::CANVAS));
    assert!(g.init());
    assert!(root_as::<Title>(&g).is_some());
    assert!(g.tree.persistent::<Progress>(PROGRESS).is_some());

    g.set_input(Input {
        keys_pressed: vec![Key::Enter],
        keys_down: vec![Key::Enter],
        ..Default::default()
    });
    g.process(1.0 / 60.0);
    g.set_input(Input::default());
    g.process(1.0 / 60.0);
    assert!(root_as::<Courtyard>(&g).is_some(), "Enter plays level 1");
}

#[test]
fn the_folder_holds_the_same_project() {
    let (from_folder, assets) = ProjectRun::new(env!("CARGO_MANIFEST_DIR"))
        .classes(scene::register)
        .load()
        .expect("the folder loads");
    assert!(
        assets.root().ends_with("moon-gate"),
        "an AssetServer over the folder"
    );
    assert_eq!(from_folder.project, load().project);
    assert!(
        from_folder
            .tree
            .get_as::<Title>(from_folder.tree.root().unwrap())
            .is_some()
    );
}
