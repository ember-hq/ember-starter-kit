//! E2 (ADR-072): the project's files, without a window: the tree the
//! Project tab lists, new scenes / scripts / folders, rename and move
//! (quoted references and `uid_registry.ron` kept in step), delete to
//! the trash, and import.

use ember_assets::UidRegistry;
use ember_editor::Document;
use ember_editor::files::{
    FileKind, ProjectFiles, REGISTRY_FILE, all_folders, check_rel, join, parent_of,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-files-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap()
}

/// A small game: a level using a crate scene, a texture, a script and a
/// sound; the crate's script plays the sound; a registry for all.
fn game() -> (ProjectFiles, PathBuf) {
    let root = temp("game");
    write(
        &root,
        "game.eproject",
        "(format: 1, name: \"G\", slug: \"g\", main_scene: \"scenes/level.escene\")\n",
    );
    write(
        &root,
        "scenes/level.escene",
        r#"(
    format: 1,
    uid: "uid://level",
    nodes: [
        (name: "Level", class: "Node2D", script: "scripts/level.luau"),
        (name: "Box", parent: ".", instance: "scenes/pieces/crate.escene"),
        (name: "Sky", class: "Sprite", parent: ".", properties: {"texture": String("art/sky.png")}),
        (name: "Sky2", class: "Sprite", parent: ".", properties: {"texture": String("art/sky.png.bak")}),
    ],
)"#,
    );
    write(
        &root,
        "scenes/pieces/crate.escene",
        r#"(format: 1, uid: "uid://crate", nodes: [(name: "Crate", class: "Node2D", script: "scripts/crate.luau")])"#,
    );
    write(&root, "scripts/level.luau", "-- level\n");
    write(
        &root,
        "scripts/crate.luau",
        "function ready(self)\n  audio.play('sfx/hit.wav')\n  audio.play(\"sfx/hit.wav\")\nend\n",
    );
    write(&root, "art/sky.png", "png");
    write(&root, "sfx/hit.wav", "wav");
    write(&root, "tools/make.py", "print()");
    write(&root, ".hidden/x.escene", "()");
    write(&root, "notes.txt", "not listed");
    let mut reg = UidRegistry::default();
    for (i, rel) in [
        "art/sky.png",
        "sfx/hit.wav",
        "scenes/level.escene",
        "scenes/pieces/crate.escene",
        "scripts/crate.luau",
    ]
    .into_iter()
    .enumerate()
    {
        reg.assign(rel, i as u64);
    }
    reg.save(&root.join(REGISTRY_FILE)).unwrap();
    (ProjectFiles::new(&root), root)
}

fn registry(root: &Path) -> UidRegistry {
    UidRegistry::load(&root.join(REGISTRY_FILE)).unwrap()
}

#[test]
fn kinds_come_from_extensions() {
    for (name, kind) in [
        ("a.escene", Some(FileKind::Scene)),
        ("a.luau", Some(FileKind::Script)),
        ("a.lua", Some(FileKind::Script)),
        ("a.PNG", Some(FileKind::Image)),
        ("a.ogg", Some(FileKind::Sound)),
        ("a.etileset", Some(FileKind::TileSet)),
        ("a.esprites", Some(FileKind::Sprites)),
        ("game.eproject", Some(FileKind::Project)),
        ("actions.ron", Some(FileKind::Data)),
        ("uid_registry.ron", None),
        ("a.py", None),
        ("noext", None),
    ] {
        assert_eq!(FileKind::of_name(name), kind, "{name}");
    }
    assert!(FileKind::Scene.is_droppable() && FileKind::Image.is_droppable());
    // A sound drops as an AudioPlayer or a MusicPlayer (F3).
    assert!(FileKind::Sound.is_droppable() && !FileKind::Script.is_droppable());
    assert_eq!(join("", "a"), "a");
    assert_eq!(join("x/y", "a"), "x/y/a");
    assert_eq!(parent_of("x/y/a"), "x/y");
    assert_eq!(parent_of("a"), "");
}

#[test]
fn the_tree_lists_folders_first_and_known_files_only() {
    let (files, root) = game();
    let closed = files.list(&BTreeSet::new());
    let rels: Vec<_> = closed.iter().map(|e| e.rel.as_str()).collect();
    assert_eq!(
        rels,
        ["art", "scenes", "scripts", "sfx", "game.eproject"],
        "tools, hidden folders, the registry and .txt are left out"
    );
    let open = all_folders(&root);
    assert_eq!(
        open.iter().map(String::as_str).collect::<Vec<_>>(),
        ["art", "scenes", "scenes/pieces", "scripts", "sfx"]
    );
    let all = files.list(&open);
    let shown: Vec<_> = all
        .iter()
        .map(|e| format!("{}{}", "  ".repeat(e.depth), e.name))
        .collect();
    assert_eq!(
        shown,
        [
            "art",
            "  sky.png",
            "scenes",
            "  pieces",
            "    crate.escene",
            "  level.escene",
            "scripts",
            "  crate.luau",
            "  level.luau",
            "sfx",
            "  hit.wav",
            "game.eproject",
        ]
    );
    assert!(all[0].expanded);
}

#[test]
fn new_files_have_a_body_and_refuse_bad_names() {
    let (files, root) = game();
    let scene = files.new_scene("scenes", "boss_room").unwrap();
    assert_eq!(scene, "scenes/boss_room.escene");
    let text = read(&root, &scene);
    assert!(text.contains("name: \"BossRoom\""), "{text}");
    assert!(text.contains("uid: \"uid://boss_room_"));
    // The editor opens it and saves it back unchanged.
    let mut doc = Document::open(root.join(&scene), ember_scene::builtin_classes()).unwrap();
    doc.save().unwrap();
    assert_eq!(read(&root, &scene), text);

    assert_eq!(files.new_script("", "hero").unwrap(), "hero.luau");
    assert!(read(&root, "hero.luau").contains("function ready(self)"));
    assert_eq!(
        files.new_script("scripts", "old.lua").unwrap(),
        "scripts/old.lua"
    );
    assert_eq!(files.new_folder("art", "tiles").unwrap(), "art/tiles");
    assert!(root.join("art/tiles").is_dir());

    assert!(check_rel(" pad").is_err());
    assert_eq!(files.new_folder("", " pad ").unwrap(), "pad", "trimmed");
    for bad in ["", "a/b", "..", ".secret", "quo\"te"] {
        assert!(files.new_folder("", bad).is_err(), "{bad:?}");
    }
    assert!(files.new_scene("scenes", "boss_room").is_err(), "exists");
    assert!(check_rel("a/../b").is_err());
    assert!(check_rel("/abs").is_err());
    assert!(check_rel("a/b.png").is_ok());
}

#[test]
fn a_duplicated_scene_is_a_scene_of_its_own() {
    let (files, root) = game();
    let from = "scenes/level.escene";
    let copy = files.copy_name(from);
    assert_eq!(copy, "scenes/level_copy.escene");
    assert_eq!(
        files.duplicate(from, "scenes/level2.escene").unwrap(),
        "scenes/level2.escene"
    );
    let (a, b) = (read(&root, from), read(&root, "scenes/level2.escene"));
    let uid = |t: &str| {
        t.lines()
            .find(|l| l.contains("uid:"))
            .unwrap()
            .trim()
            .to_string()
    };
    assert_ne!(uid(&a), uid(&b), "its own UID");
    assert!(uid(&b).contains("uid://level2_"), "{}", uid(&b));
    assert_eq!(
        a.replace(&uid(&a), ""),
        b.replace(&uid(&b), ""),
        "the rest as it was"
    );
    // It parses as a scene.
    ember_scene::PackedScene::from_ron(&b).unwrap();

    // Any other file is copied as it is.
    files
        .duplicate("scripts/level.luau", "scripts/other.luau")
        .unwrap();
    assert_eq!(read(&root, "scripts/other.luau"), "-- level\n");
    assert!(
        files.duplicate(from, "scenes/level2.escene").is_err(),
        "exists"
    );
    assert!(
        files.duplicate(from, "scenes/level3.luau").is_err(),
        "extension"
    );
    assert!(files.duplicate("scenes", "scenes2").is_err(), "a folder");
}

#[test]
fn renaming_a_file_rewrites_quoted_paths_and_keeps_its_uid() {
    let (files, root) = game();
    let uid = registry(&root)
        .uid_for_path("sfx/hit.wav")
        .cloned()
        .unwrap();
    let moved = files
        .rename("sfx/hit.wav", "sfx/impacts/hit_soft.wav")
        .unwrap();
    assert_eq!(moved.rewritten, ["scripts/crate.luau"]);
    assert_eq!(moved.registry, 1);
    assert!(root.join("sfx/impacts/hit_soft.wav").is_file());
    assert!(!root.join("sfx/hit.wav").exists());
    let script = read(&root, "scripts/crate.luau");
    assert!(script.contains("audio.play('sfx/impacts/hit_soft.wav')"));
    assert!(script.contains("audio.play(\"sfx/impacts/hit_soft.wav\")"));
    let reg = registry(&root);
    assert_eq!(reg.uid_for_path("sfx/impacts/hit_soft.wav"), Some(&uid));
    assert_eq!(reg.uid_for_path("sfx/hit.wav"), None);

    // Only the exact path: "art/sky.png.bak" is another file's name.
    let moved = files.rename("art/sky.png", "art/sky_far.png").unwrap();
    assert_eq!(moved.rewritten, ["scenes/level.escene"]);
    let level = read(&root, "scenes/level.escene");
    assert!(level.contains("String(\"art/sky_far.png\")"));
    assert!(level.contains("String(\"art/sky.png.bak\")"));
}

#[test]
fn moving_a_folder_moves_every_path_under_it() {
    let (files, root) = game();
    let moved = files.rename("scenes/pieces", "props").unwrap();
    assert_eq!(moved.to, "props");
    assert_eq!(moved.rewritten, ["scenes/level.escene"]);
    assert_eq!(moved.registry, 1);
    assert!(read(&root, "scenes/level.escene").contains("instance: \"props/crate.escene\""));
    assert!(registry(&root).uid_for_path("props/crate.escene").is_some());
    // The level still opens: its instance path is right.
    let assets = ember_assets::AssetServer::new(&root).unwrap();
    let doc = Document::open_with(
        root.join("scenes/level.escene"),
        ember_scene::builtin_classes(),
        assets,
    )
    .unwrap();
    assert!(doc.find("Box").is_some());
}

#[test]
fn a_rename_refuses_what_would_break() {
    let (files, _) = game();
    let err = |r: Result<_, ember_editor::EditorError>| r.unwrap_err().to_string();
    assert!(err(files.rename("art/sky.png", "art/sky.jpg")).contains("extension"));
    assert!(err(files.rename("art/sky.png", "sfx/hit.wav")).contains("exists"));
    assert!(err(files.rename("art/sky.png", "sfx/sky.wav")).contains("extension"));
    assert!(err(files.rename("scripts/level.luau", "scripts/crate.luau")).contains("exists"));
    assert!(err(files.rename("scenes", "scenes/inner")).contains("inside itself"));
    assert!(err(files.rename("nope.png", "yes.png")).contains("no such"));
    assert!(err(files.rename("art/sky.png", "art/sky.png")).contains("already has"));
    assert!(files.rename("art/sky.png", "../out.png").is_err());
}

#[test]
fn delete_moves_to_the_trash_and_says_who_still_uses_it() {
    let (files, root) = game();
    let trash = temp("trash");
    assert_eq!(
        files.references("scripts/crate.luau"),
        ["scenes/pieces/crate.escene"]
    );
    assert_eq!(
        files.references("scenes/pieces"),
        ["scenes/level.escene"],
        "a folder: paths under it"
    );
    let deleted = files.delete_to("scripts/crate.luau", &trash).unwrap();
    assert_eq!(deleted.used_by, ["scenes/pieces/crate.escene"]);
    assert_eq!(deleted.trashed, trash.join("crate.luau"));
    assert!(trash.join("crate.luau").is_file());
    assert!(!root.join("scripts/crate.luau").exists());
    assert!(registry(&root).uid_for_path("scripts/crate.luau").is_none());

    // A second file of the same name gets a free one; a folder goes whole.
    files.new_script("scripts", "crate").unwrap();
    let again = files.delete_to("scripts/crate.luau", &trash).unwrap();
    assert_eq!(again.trashed, trash.join("crate 2.luau"));
    let folder = files.delete_to("scenes/pieces", &trash).unwrap();
    assert!(folder.trashed.join("crate.escene").is_file());
    assert!(
        registry(&root)
            .uid_for_path("scenes/pieces/crate.escene")
            .is_none()
    );
    assert!(files.delete_to("scenes/pieces", &trash).is_err(), "gone");
}

#[test]
fn import_copies_known_files_and_overwrites_nothing() {
    let (files, root) = game();
    let outside = temp("outside");
    write(&outside, "hero.png", "png");
    write(&outside, "readme.md", "no");
    write(&outside, "pack/walk.png", "png");
    write(&outside, "pack/sub/step.wav", "wav");
    write(&outside, "pack/notes.txt", "no");

    assert_eq!(
        files.import(&outside.join("hero.png"), "art").unwrap(),
        ["art/hero.png"]
    );
    assert_eq!(read(&root, "art/hero.png"), "png");
    assert!(
        files
            .import(&outside.join("hero.png"), "art")
            .unwrap_err()
            .to_string()
            .contains("exists")
    );
    assert!(files.import(&outside.join("readme.md"), "art").is_err());
    assert!(
        files.import(&root.join("art/sky.png"), "").is_err(),
        "already in the project"
    );
    assert!(files.import(&outside.join("missing.png"), "").is_err());

    let done = files.import(&outside.join("pack"), "").unwrap();
    assert_eq!(done, ["pack/sub/step.wav", "pack/walk.png"]);
    assert!(!root.join("pack/notes.txt").exists());
}

/// `require("scripts/name")` leaves the extension off: a rename follows
/// it, and a delete counts it.
#[test]
fn renaming_a_script_follows_requires_without_the_extension() {
    let root = temp("require");
    write(&root, "scripts/num.luau", "return { one = 1 }\n");
    write(
        &root,
        "scripts/main.luau",
        "local a = require(\"scripts/num\")\nlocal b = require('scripts/num.luau')\nlocal c = require(\"scripts/number\")\n",
    );
    let files = ProjectFiles::new(&root);
    assert_eq!(files.references("scripts/num.luau"), ["scripts/main.luau"]);
    let moved = files
        .rename("scripts/num.luau", "scripts/lib/format.luau")
        .unwrap();
    assert_eq!(moved.rewritten, ["scripts/main.luau"]);
    assert_eq!(
        read(&root, "scripts/main.luau"),
        "local a = require(\"scripts/lib/format\")\nlocal b = require('scripts/lib/format.luau')\nlocal c = require(\"scripts/number\")\n"
    );
}

/// The Project tab's rows show an image's size, read from its header.
#[test]
fn a_png_size_is_read_from_its_header() {
    let png = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/test_fixtures/pixel.png");
    assert_eq!(ember_editor::files::png_size(&png), Some((2, 2)));
    let dir = temp("png-size");
    write(&dir, "not.png", "no picture here");
    assert_eq!(ember_editor::files::png_size(&dir.join("not.png")), None);
    assert_eq!(ember_editor::files::png_size(&dir.join("none.png")), None);
}
