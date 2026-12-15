//! `cargo run -p ember-editor -- [game folder | scene.escene [--print]]`
//!
//! The editor with the built-in node library (ADR-069). With no
//! argument it opens on the start screen (ADR-071).
//! A game opens its own scenes through `ember_editor::run` (ADR-039).

fn main() {
    ember_editor::launch(ember_scene::builtin_classes());
}
