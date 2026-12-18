//! A press is seen by exactly one physics step, at any display rate
//! (v0.4 Q1, ADR-088).

use ember_core::main_loop::FrameStepper;
use ember_core::math::Rect;
use ember_core::{MainLoop, Object};
use ember_input::{ActionMap, Input, InputSink, Key};
use ember_scene::prelude::*;
use ember_servers::{MockAudio, MockRenderer};
use std::any::Any;

/// Counts the presses each pass sees.
#[derive(Default)]
struct Counter {
    name: String,
    steps: u32,
    frames: u32,
}

impl Object for Counter {
    fn class_name() -> &'static str {
        "Counter"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl NodeName for Counter {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl Node for Counter {
    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        self.frames += u32::from(ctx.input().action_pressed("jump"));
    }
    fn physics_process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        self.steps += u32::from(ctx.input().action_pressed("jump"));
    }
}

#[test]
fn every_press_reaches_one_step_at_30_to_240_hz() {
    for hz in [30.0, 48.0, 60.0, 90.0, 120.0, 144.0, 240.0] {
        let tree = NodeTree::with_root(Counter::default());
        let canvas = Rect::new(0.0, 0.0, 100.0, 100.0);
        let mut game = SceneLoop::new(tree, MockRenderer::new(), MockAudio::new(), canvas)
            .with_action_map(ActionMap::new().with_key("jump", Key::Space));
        game.init();
        let mut stepper = FrameStepper::new();
        // Space on every fourth frame, for two seconds.
        let frames = (hz * 2.0) as u32;
        let mut presses = 0;
        for frame in 0..frames {
            let mut input = Input::default();
            if frame % 4 == 1 {
                presses += 1;
                input.keys_pressed = vec![Key::Space];
                input.keys_down = vec![Key::Space];
            }
            game.set_input(input);
            stepper.frame(&mut game, 1.0 / hz);
        }
        // Let the last one land.
        for _ in 0..8 {
            game.set_input(Input::default());
            stepper.frame(&mut game, 1.0 / hz);
        }
        let root = game.tree.root().unwrap();
        let counter = game.tree.get_as::<Counter>(root).unwrap();
        assert_eq!(counter.frames, presses, "process at {hz} Hz");
        assert_eq!(counter.steps, presses, "physics at {hz} Hz");
    }
}
