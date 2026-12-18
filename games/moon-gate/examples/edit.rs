//! `make edit GAME=moon-gate`: opens a Moon Gate level in the editor
//! (ADR-039). Another level: `GAME_SCENE=games/moon-gate/scenes/levels/1-02.escene`.
//! F5 plays it with the game's actions (ADR-056).

fn main() {
    let config = config(moon_gate::scene::classes());
    let canvas = moon_gate::scene::CANVAS;
    ember_editor::run(
        config
            .with_viewport(canvas.x, canvas.y)
            .with_action_map(moon_gate::scene::action_map()),
    );
}

/// The scene to open: one given on the command line, else the first level.
const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/levels/1-01.escene");

/// The editor's settings from the command line, with [`SCENE`] when no
/// scene is given there.
fn config(classes: ember::core::ClassDB) -> ember_editor::EditorConfig {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().all(|a| a.starts_with("--")) {
        args.push(SCENE.into());
    }
    ember_editor::EditorConfig::parse(classes, args).unwrap_or_else(|usage| {
        eprintln!("{usage}");
        std::process::exit(2);
    })
}
