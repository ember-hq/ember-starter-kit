//! `EditorConfig::parse_or`: a game's `edit` example opens its own
//! scene unless the command line names one.

use ember_core::ClassDB;
use ember_editor::EditorConfig;
use std::path::Path;

const DEFAULT: &str = "/game/scenes/main.escene";

fn config(args: &[&str]) -> EditorConfig {
    EditorConfig::parse_or(ClassDB::new(), args.iter().copied(), DEFAULT)
}

#[test]
fn no_scene_given_opens_the_default() {
    let c = config(&[]);
    assert_eq!(c.scene, Path::new(DEFAULT));
    assert!(!c.print);
    // The library is there, as with `new`.
    assert!(c.classes.names().contains(&"Sprite"));
}

#[test]
fn a_scene_given_wins() {
    let c = config(&["scenes/other.escene"]);
    assert_eq!(c.scene, Path::new("scenes/other.escene"));
    assert!(!c.print);
}

#[test]
fn print_works_with_or_without_a_scene() {
    let c = config(&["--print"]);
    assert_eq!(c.scene, Path::new(DEFAULT));
    assert!(c.print);
    let c = config(&["--print", "scenes/other.escene"]);
    assert_eq!(c.scene, Path::new("scenes/other.escene"));
    assert!(c.print);
    let c = config(&["scenes/other.escene", "--print"]);
    assert_eq!(c.scene, Path::new("scenes/other.escene"));
    assert!(c.print);
}

#[test]
fn the_scene_root_follows_the_scene_chosen() {
    assert_eq!(config(&[]).scene_root(), Path::new("/game/scenes"));
    assert_eq!(
        config(&["/elsewhere/scenes/level.escene"]).scene_root(),
        Path::new("/elsewhere/scenes")
    );
}
