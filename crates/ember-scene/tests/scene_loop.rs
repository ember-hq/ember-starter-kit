mod common;
use common::*;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_scene::prelude::*;
use ember_servers::{MockAudio, MockRenderer};

fn make() -> (SceneLoop<MockRenderer, MockAudio>, Log) {
    let log = new_log();
    let (tree, _) = sample_tree(&log);
    let l = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    );
    (l, log)
}

#[test]
fn drives_init_physics_process_draw_finalize() {
    let (mut l, log) = make();
    assert!(l.init());
    l.physics_process(1.0 / 60.0);
    assert!(l.process(0.016));
    l.draw();
    l.rendering().assert_frame_closed();
    l.finalize();

    let e = entries(&log);
    let pos = |s: &str| e.iter().position(|x| x == s).unwrap();
    assert!(pos("root:ready") < pos("root:physics"));
    assert!(pos("root:physics") < pos("root:process"));
    assert!(pos("root:process") < pos("root:draw"));
    assert!(pos("root:draw") < pos("root:finalize"));
    assert!(l.tree.is_empty());
}

#[test]
fn request_quit_ends_the_loop() {
    let (mut l, _) = make();
    l.request_quit();
    assert!(!l.process(0.016));
}

#[test]
fn window_requests_reach_the_runner_once_in_order() {
    use ember_core::PlatformRequest as R;
    let (mut l, _) = make();
    assert!(l.init());
    l.tree.request_platform(R::CopyText("a".into()));
    l.tree.request_platform(R::Fullscreen(true));
    assert!(l.process(0.016));
    assert_eq!(
        l.take_requests(),
        [R::CopyText("a".into()), R::Fullscreen(true)]
    );
    assert_eq!(l.take_requests(), []);
}

/// Asks for a pointer shape in its first `process` (D7.5b).
struct Pointing {
    name: String,
    asked: bool,
}

impl Object for Pointing {
    fn class_name() -> &'static str {
        "Pointing"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl NodeName for Pointing {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl Node for Pointing {
    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        if !self.asked {
            self.asked = true;
            ctx.set_cursor(ember_core::CursorIcon::Move);
        }
    }
}

#[test]
fn a_pointer_shape_is_asked_once_and_a_game_asks_none() {
    use ember_core::{CursorIcon, PlatformRequest as R};
    let tree = NodeTree::with_root(Pointing {
        name: "Pointing".into(),
        asked: false,
    });
    let mut l = SceneLoop::new(
        tree,
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    );
    assert!(l.init());
    assert!(l.process(0.016));
    assert_eq!(l.take_requests(), [R::Cursor(CursorIcon::Move)]);
    assert!(l.process(0.016));
    assert_eq!(
        l.take_requests(),
        [],
        "asked when it changes, not each frame"
    );
    assert_eq!(CursorIcon::default(), CursorIcon::Default);
    // A game that never asks keeps the system's arrow: no request.
    let (mut game, _) = make();
    assert!(game.init());
    assert!(game.process(0.016));
    assert!(
        !game
            .take_requests()
            .iter()
            .any(|r| matches!(r, R::Cursor(_)))
    );
}
