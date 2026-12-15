//! UI in a played project (v0.3 U4): a HUD scene with a `CanvasLayer`,
//! a `UiRoot` and controls, driven from Luau: a script connects a
//! button's `clicked`, writes a label's `text` and `color`, and turns
//! the button off.

use ember::ProjectRun;
use ember::input::InputSink;
use ember::prelude::*;
use ember::servers::{MockAudio, MockRenderer};
use std::path::Path;

const PROJECT: &str = r#"(
    format: 1,
    name: "UI Test",
    slug: "ui-test",
    main_scene: "scenes/main.escene",
)
"#;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://ui_test_main",
    nodes: [
        (name: "Main", class: "Node2D", script: "scripts/main.luau"),
        (name: "Hud", class: "CanvasLayer", parent: "."),
        (name: "Ui", class: "UiRoot", parent: "Hud"),
        (name: "Column", class: "VBox", parent: "Hud/Ui", properties: {
            "offset": Vec2(20.0, 20.0),
            "spacing": Float(6.0),
        }),
        (name: "Count", class: "Label", parent: "Hud/Ui/Column", properties: { "text": String("Clicks 0") }),
        (name: "Add", class: "Button", parent: "Hud/Ui/Column", properties: { "text": String("Add") }),
    ],
)
"#;

const SCRIPT: &str = r#"
export = { clicks = 0 }

function ready(self)
  self:connect("Hud/Ui/Column/Add", "clicked", "on_add")
end

function on_add(self)
  self.clicks += 1
  local label = self:get_node("Hud/Ui/Column/Count")
  label.text = "Clicks " .. self.clicks
  label.color = { r = 1, g = 0.5, b = 0 }
  if self.clicks == 2 then
    self:get_node("Hud/Ui/Column/Add").disabled = true
  end
end
"#;

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

#[test]
fn a_script_drives_controls_loaded_from_a_scene() {
    let project = std::env::temp_dir().join(format!("ember-player-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    write(&project, "game.eproject", PROJECT);
    write(&project, "scenes/main.escene", SCENE);
    write(&project, "scripts/main.luau", SCRIPT);

    let (p, assets) = ProjectRun::new(&project).load().expect("the project loads");
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    game.draw();
    game.process(1.0 / 60.0);
    let root = game.tree.root().unwrap();
    let add = game.tree.find(root, "Hud/Ui/Column/Add").unwrap();
    let count = game.tree.find(root, "Hud/Ui/Column/Count").unwrap();
    let at = ember::ui::Control::rect(game.tree.get_as::<ember::ui::Button>(add).unwrap()).center();
    let click = |game: &mut ember::scene::SceneLoop<MockRenderer, MockAudio>| {
        for (pressed, released) in [(true, false), (false, true), (false, false)] {
            game.set_input(Input {
                mouse_pos: at,
                mouse_left_pressed: pressed,
                mouse_left_down: pressed,
                mouse_left_released: released,
                ..Input::default()
            });
            game.process(1.0 / 60.0);
        }
    };
    for _ in 0..3 {
        click(&mut game);
    }
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());
    let label = game.tree.get_as::<ember::ui::Label>(count).unwrap();
    // The third click hit a disabled button.
    assert_eq!(label.text, "Clicks 2");
    assert_eq!(label.color, Some(Color::new(1.0, 0.5, 0.0, 1.0)));
    assert!(
        game.tree
            .get_as::<ember::ui::Button>(add)
            .unwrap()
            .is_disabled()
    );
    let _ = std::fs::remove_dir_all(&project);
}
