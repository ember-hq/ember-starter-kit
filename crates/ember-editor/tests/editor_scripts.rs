//! D0 (ADR-091): editor scripts edit a project's scenes through the
//! `editor` table, one undo step per call; `check` finds what is wrong
//! in a project's files; the commands parse.

use ember_core::{ClassDB, Variant};
use ember_editor::check::check;
use ember_editor::cli::{Command, classes_json, classes_text, json};
use ember_editor::scripting::{Workspace, coerce, nearest};
use ember_editor::{Document, EditorError};
use ember_scene::ClassDbNodes;
use ember_script::editor::{ENTRIES, RESERVED, SceneEditor, run};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-scripts-{what}-{}-{}",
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

const PROJECT: &str = r#"(
    format: 1,
    name: "Test",
    slug: "test",
    main_scene: "scenes/main.escene",
)"#;

const LAMP: &str = r#"(
    format: 1,
    uid: "uid://lamp",
    nodes: [
        (
            name: "Lamp",
            class: "Sprite",
            properties: {
                "texture": String("art/lamp.png"),
            },
        ),
    ],
)"#;

const DOOR: &str = "export = { speed = 120, label = \"door\" }\n\nfunction on_click(self) end\n";

/// A small game: a main scene, a lamp scene, a picture and a script.
fn game() -> PathBuf {
    let dir = temp("game");
    write(&dir, "game.eproject", PROJECT);
    write(
        &dir,
        "scenes/main.escene",
        "(\n    format: 1,\n    uid: \"uid://main\",\n    nodes: [\n        (\n            name: \"Main\",\n            class: \"Node2D\",\n        ),\n    ],\n)\n",
    );
    write(&dir, "scenes/lamp.escene", LAMP);
    write(&dir, "art/lamp.png", "");
    write(&dir, "scripts/door.luau", DOOR);
    dir
}

fn workspace(dir: &Path) -> Workspace {
    Workspace::new(dir, ClassDB::new()).unwrap()
}

/// Run `source` as `edit.luau`; the printed lines, or the error.
fn script(ws: &mut Workspace, source: &str) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    let mut out = |l: &str| lines.push(l.to_string());
    run("edit.luau", source, ws, &mut out).map_err(|e| e.message)?;
    Ok(lines)
}

fn open(dir: &Path, rel: &str) -> Document {
    let assets = ember_assets::AssetServer::new(dir).unwrap();
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    Document::open_with(dir.join(rel), classes, assets).unwrap()
}

#[test]
fn a_script_builds_a_scene_and_saves_it() {
    let dir = game();
    let mut ws = workspace(&dir);
    let out = script(
        &mut ws,
        r#"
        editor.new("scenes/room.escene")
        local shelves = editor.add("Node2D", { name = "Shelves", position = vec2(10, 20) })
        for i = 1, 2 do
          editor.add("Sprite", { parent = shelves, name = "Bone" .. i,
            texture = "art/lamp.png", position = vec2(40 * i, 200), centered = false })
        end
        local door = editor.add("Area2D", { name = "Door", script = "scripts/door.luau",
          groups = { "doors", "solid" }, speed = 3, label = "front" })
        editor.add("Button", { name = "Knock" })
        editor.connect("Knock", "clicked", door, "on_click")
        local lamp = editor.instance("scenes/lamp.escene", { name = "Light", position = vec2(5, 6) })
        editor.move("Shelves/Bone2", ".", 1)
        print(shelves, door, lamp, editor.get(door, "speed"), editor.get(door, "label"))
        print(editor.scene(), #editor.scenes())
        editor.save()
        "#,
    )
    .unwrap();
    assert_eq!(
        out,
        ["Shelves\tDoor\tLight\t3\tfront", "scenes/room.escene\t3"]
    );
    assert_eq!(ws.unsaved(), None);

    let doc = open(&dir, "scenes/room.escene");
    let names: Vec<(String, usize)> = doc
        .outline()
        .into_iter()
        .map(|r| (r.name, r.depth))
        .collect();
    assert_eq!(
        names,
        [
            ("Room".to_string(), 0),
            ("Bone2".into(), 1),
            ("Shelves".into(), 1),
            ("Bone1".into(), 2),
            ("Door".into(), 1),
            ("Knock".into(), 1),
            ("Light".into(), 1),
        ]
    );
    let bone = doc.find("Shelves/Bone1").unwrap();
    let props: std::collections::HashMap<_, _> =
        doc.properties(bone).unwrap().into_iter().collect();
    assert_eq!(
        props["position"],
        Variant::Vec2(glam::Vec2::new(40.0, 200.0))
    );
    assert_eq!(props["centered"], Variant::Bool(false));
    let door = doc.find("Door").unwrap();
    let s = doc.script_of(door).unwrap();
    assert_eq!(s.path, "scripts/door.luau");
    assert_eq!(s.overrides["speed"], Variant::Int(3));
    assert_eq!(s.overrides["label"], Variant::String("front".into()));
    assert_eq!(doc.tree().groups_of(door), ["doors", "solid"]);
    assert_eq!(doc.connections().len(), 1);
    let light = doc.find("Light").unwrap();
    assert_eq!(doc.instance_of(light), Some("scenes/lamp.escene"));
    // And the project checks clean.
    let report = check(&dir, ClassDB::new()).unwrap();
    assert_eq!(report.problems, []);
    assert_eq!((report.scenes, report.scripts), (3, 1));
}

#[test]
fn one_call_is_one_undo_step_and_a_failed_one_leaves_nothing() {
    let dir = game();
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        r#"
        editor.open("scenes/main.escene")
        editor.add("Sprite", { name = "A", position = vec2(1, 2), z = 4, groups = { "g" } })
        local ok = pcall(editor.add, "Sprite", { name = "B", position = vec2(1, 2), centered = "no" })
        assert(not ok)
        assert(#editor.nodes() == 2, "B was not left behind")
        editor.set("A", { position = vec2(9, 9), flip_h = true })
        assert(editor.undo())          -- the two values at once
        assert(editor.get("A", "flip_h") == false)
        assert(editor.get("A", "position") == vec2(1, 2))
        assert(editor.undo())          -- the whole add
        assert(#editor.nodes() == 1)
        assert(not editor.undo())
        assert(editor.redo())
        assert(editor.get("A", "z") == 4)
        "#,
    )
    .unwrap();
    let doc = ws.document().unwrap();
    assert_eq!(doc.undo_stack().len(), 1);
}

#[test]
fn errors_name_the_scripts_line_and_a_near_name() {
    let dir = game();
    let mut ws = workspace(&dir);
    let e = script(
        &mut ws,
        "editor.open(\"scenes/main.escene\")\n\neditor.add(\"Shape2D\", { colour = 1 })\n",
    )
    .unwrap_err();
    assert!(e.starts_with("edit.luau:3:"), "{e}");
    assert!(e.contains("(did you mean `color`?)"), "{e}");

    let e = script(&mut ws, "editor.add(\"Sprit\")").unwrap_err();
    assert!(
        e.contains("no node class `Sprit` (did you mean `Sprite`?)"),
        "{e}"
    );
    let e = script(&mut ws, "editor.set(\".\", \"position\", \"left\")").unwrap_err();
    assert!(e.contains("expects a vector"), "{e}");
    let e = script(&mut ws, "editor.add(\"Sprite\", { filter = \"Blurry\" })").unwrap_err();
    assert!(e.contains("one of Linear, Nearest"), "{e}");
    let e = script(&mut ws, "editor.remove(\"Nope\")").unwrap_err();
    assert!(e.contains("has no node `Nope`"), "{e}");
}

#[test]
fn unsaved_changes_are_kept_from_being_lost() {
    let dir = game();
    let mut ws = workspace(&dir);
    let e = script(
        &mut ws,
        "editor.open(\"scenes/main.escene\")\neditor.add(\"Node2D\")\neditor.open(\"scenes/lamp.escene\")",
    )
    .unwrap_err();
    assert!(e.contains("unsaved changes"), "{e}");
    assert_eq!(ws.unsaved(), Some("scenes/main.escene"));
    // Nothing reached the file.
    assert!(
        !std::fs::read_to_string(dir.join("scenes/main.escene"))
            .unwrap()
            .contains("Node2D2")
    );
    let e = script(&mut ws, "editor.new(\"scenes/lamp.escene\")").unwrap_err();
    assert!(e.contains("unsaved"), "{e}");
}

#[test]
fn scripts_keep_the_sandbox_and_stay_in_the_project() {
    let dir = game();
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        "assert(os == nil and io == nil and require == nil and loadstring == nil)",
    )
    .unwrap();
    for bad in [
        "editor.open(\"../outside.escene\")",
        "editor.open(\"/etc/hosts\")",
        "editor.new(\"../made.escene\")",
    ] {
        let e = script(&mut ws, bad).unwrap_err();
        assert!(e.contains("edit.luau:1:"), "{bad}: {e}");
    }
    // A script's own globals go to its environment: `editor` stays.
    script(&mut ws, "editor = nil").unwrap();
    let e = script(&mut ws, "editor.new(\"scenes/x.escene\", \"NoSuchClass\")").unwrap_err();
    assert!(e.contains("no node class"), "{e}");
    assert!(!dir.join("scenes/x.escene").exists());
}

#[test]
fn the_editor_table_holds_exactly_the_documented_functions() {
    let dir = game();
    let mut ws = workspace(&dir);
    let mut names = script(&mut ws, "for k in editor do print(k) end").unwrap();
    names.sort();
    let mut documented: Vec<String> = ENTRIES.iter().map(|e| e.0.to_string()).collect();
    documented.sort();
    assert_eq!(names, documented);
}

#[test]
fn reserved_field_names_are_no_built_in_property() {
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    for class in classes.names() {
        let Some(node) = classes.instantiate_node(class) else {
            continue;
        };
        for r in RESERVED {
            assert!(
                !node.property_list().contains(r),
                "{class} exports `{r}`, which editor.add reads as a field"
            );
        }
    }
}

#[test]
fn a_file_set_by_the_editor_table_must_be_there() {
    let dir = game();
    write(&dir, "tiles/court.etileset", "(tiles: [])\n");
    write(
        &dir,
        "shaders/glow.eshader",
        "vec4 fragment() { return pick(UV); }\n",
    );
    write(&dir, "art/props/bone.png", "");
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        r#"
        editor.open("scenes/main.escene")
        editor.add("Sprite", { name = "Pic" })
        editor.add("TileMap", { name = "Map" })
        editor.add("Area2D", { name = "Door", script = "scripts/door.luau" })
        "#,
    )
    .unwrap();
    // A refused value changes nothing.
    let fails = |ws: &mut Workspace, line: &str| -> String {
        let e = script(ws, line).unwrap_err();
        let doc = ws.document().unwrap();
        let pic = doc.find("Pic").unwrap();
        assert_eq!(
            doc.tree().get(pic).unwrap().get_property("texture"),
            Some(Variant::String(String::new()))
        );
        e
    };
    // A slip: the nearest file is named.
    let e = fails(&mut ws, r#"editor.set("Pic", "texture", "art/lmap.png")"#);
    assert!(
        e.contains(
            "`texture`: no file `art/lmap.png` in the project (did you mean `art/lamp.png`?)"
        ),
        "{e}"
    );
    // In another folder: the file of the same name.
    let e = fails(
        &mut ws,
        r#"editor.set("Pic", { texture = "art/bone.png" })"#,
    );
    assert!(e.contains("(did you mean `art/props/bone.png`?)"), "{e}");
    // A tile set, a shader, a scene named in a script's export.
    let e = fails(
        &mut ws,
        r#"editor.set("Map", "tile_set", "tiles/cuort.etileset")"#,
    );
    assert!(e.contains("did you mean `tiles/court.etileset`?"), "{e}");
    let e = fails(
        &mut ws,
        r#"editor.set("Pic", "material", "shaders/glwo.eshader")"#,
    );
    assert!(e.contains("did you mean `shaders/glow.eshader`?"), "{e}");
    let e = fails(
        &mut ws,
        r#"editor.set("Door", "label", "scenes/lmap.escene")"#,
    );
    assert!(e.contains("did you mean `scenes/lamp.escene`?"), "{e}");
    // Nothing near: said plainly. Outside the project: refused.
    let e = fails(
        &mut ws,
        r#"editor.set("Pic", "texture", "art/zzzzzzzz.png")"#,
    );
    assert!(
        e.contains("no file `art/zzzzzzzz.png` in the project; \"\" clears it"),
        "{e}"
    );
    let e = fails(
        &mut ws,
        r#"editor.add("Sprite", { texture = "../secret.png" })"#,
    );
    assert!(e.contains("no empty, `.` or `..` parts"), "{e}");
    // Files that are there, a built-in material, plain text and clearing all pass.
    script(
        &mut ws,
        r#"
        editor.set("Pic", { texture = "art/props/bone.png", material = "dissolve" })
        editor.set("Pic", "material", "shaders/glow.eshader")
        editor.set("Map", "tile_set", "tiles/court.etileset")
        editor.set("Door", "label", "front door")
        editor.set("Pic", "texture", "")
        editor.set("Pic", "material", "")
        "#,
    )
    .unwrap();
    let doc = ws.document().unwrap();
    let pic = doc.find("Pic").unwrap();
    assert_eq!(
        doc.tree().get(pic).unwrap().get_property("texture"),
        Some(Variant::String(String::new()))
    );
}

#[test]
fn check_names_the_nearest_file_and_reads_tile_sets() {
    let dir = game();
    write(
        &dir,
        "scenes/bad.escene",
        r#"(
    format: 1,
    uid: "uid://bad",
    nodes: [
        (
            name: "Pic",
            class: "Sprite",
            properties: {
                "texture": String("art/lmap.png"),
            },
        ),
        (
            name: "Map",
            class: "TileMap",
            parent: ".",
            properties: {
                "tile_set": String("tiles/none.etileset"),
            },
        ),
    ],
)"#,
    );
    let report = check(&dir, ClassDB::new()).unwrap();
    let lines: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            "scenes/bad.escene:9: `Pic`: `texture` names `art/lmap.png`, which is not there \
             (did you mean `art/lamp.png`?)",
            "scenes/bad.escene:17: `Map`: `tile_set` names `tiles/none.etileset`, which is not there",
        ]
    );
}

#[test]
fn values_take_the_kind_the_property_holds() {
    assert_eq!(
        coerce(&Variant::Int(3), &Variant::Float(0.0)),
        Ok(Variant::Float(3.0))
    );
    assert_eq!(
        coerce(&Variant::Float(3.0), &Variant::Int(0)),
        Ok(Variant::Int(3))
    );
    assert!(coerce(&Variant::Float(3.5), &Variant::Int(0)).is_err());
    assert!(coerce(&Variant::Bool(true), &Variant::String(String::new())).is_err());
    assert_eq!(nearest("colour", ["color", "z"]), Some("color"));
    assert_eq!(nearest("speed", ["position", "z"]), None);
}

#[test]
fn check_finds_each_kind_of_problem() {
    let dir = game();
    write(
        &dir,
        "game.eproject",
        &PROJECT.replace("scenes/main.escene", "scenes/start.escene"),
    );
    write(&dir, "scripts/broken.luau", "local x = (\n");
    write(
        &dir,
        "scenes/bad.escene",
        r#"(
    format: 1,
    uid: "uid://bad",
    nodes: [
        (
            name: "Bad",
            class: "Node2D",
        ),
        (
            name: "Pic",
            class: "Sprite",
            parent: ".",
            properties: {
                "texture": String("art/missing.png"),
                "centered": String("no"),
                "colour": Int(1),
            },
        ),
        (
            name: "Ghost",
            class: "Sprit",
            parent: ".",
        ),
        (
            name: "Lost",
            class: "Node2D",
            parent: "Nowhere",
        ),
        (
            name: "Door",
            class: "Area2D",
            parent: ".",
            script: "scripts/door.luau",
            properties: {
                "sped": Int(3),
            },
        ),
        (
            name: "Lamp",
            parent: ".",
            instance: "scenes/gone.escene",
        ),
    ],
    connections: [
        (
            signal: "body_entered",
            from: "Door",
            to: "Door",
            method: "on_enter",
        ),
        (
            signal: "clicked",
            from: "Knock",
            to: "Door",
            method: "on_click",
        ),
    ],
)"#,
    );
    write(
        &dir,
        "scenes/torn.escene",
        "(\n    format: 1,\n    nodes: [\n        (\n            nme: \"X\",\n",
    );
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    let expect = [
        "game.eproject:5: no main scene `scenes/start.escene`",
        "scenes/bad.escene:14: `Pic`: `texture` names `art/missing.png`, which is not there",
        "scenes/bad.escene:15: `Pic` (Sprite) refuses `centered` = \"no\": it takes bool",
        "scenes/bad.escene:16: `Pic`: Sprite has no property `colour`",
        "scenes/bad.escene:20: `Ghost`: no node class `Sprit` (did you mean `Sprite`?)",
        "scenes/bad.escene:25: `Lost`: no node `Nowhere` above it to be its parent",
        "scenes/bad.escene:35: `Door`: Area2D has no property `sped`, and scripts/door.luau exports none (did you mean `speed`?)",
        "scenes/bad.escene:39: `Lamp` instances `scenes/gone.escene`, which is not there (did you mean `scenes/torn.escene`?)",
        "scenes/bad.escene:46: connection `body_entered`: scripts/door.luau has no function `on_enter`",
        "scenes/bad.escene:52: connection `clicked`: no node `Knock`",
        "scripts/broken.luau:2: Expected identifier when parsing expression, got <eof>",
    ];
    for e in expect {
        assert!(
            found.iter().any(|f| f == e),
            "missing: {e}\nfound:\n{}",
            found.join("\n")
        );
    }
    assert!(
        found
            .iter()
            .any(|f| f.starts_with("scenes/torn.escene:") && f.contains("does not parse")),
        "{found:?}"
    );
    assert_eq!(found.len(), expect.len() + 1, "{}", found.join("\n"));
}

#[test]
fn a_script_places_an_occluder_and_check_reads_it() {
    // v0.4 L3b (ADR-105): the editor table knows Occluder2D through the
    // ClassDB, its points as a list of vectors.
    let dir = game();
    let mut ws = workspace(&dir);
    let out = script(
        &mut ws,
        r#"
        editor.new("scenes/cave.escene")
        local rock = editor.add("Occluder2D", { name = "Rock", position = vec2(50, 60),
          points = { vec2(0, 0), vec2(20, 0), vec2(10, 15) } })
        editor.add("Light2D", { name = "Torch", shadows = true })
        local p = editor.get(rock, "points")
        print(#p, p[3].x, p[3].y)
        editor.save()
        "#,
    )
    .unwrap();
    assert_eq!(out, ["3\t10\t15"]);
    let text = std::fs::read_to_string(dir.join("scenes/cave.escene")).unwrap();
    assert!(text.contains("class: \"Occluder2D\""), "{text}");
    let flat: String = text.split_whitespace().collect();
    assert!(
        flat.contains("\"points\":Array([Vec2(0.0,0.0),Vec2(20.0,0.0),Vec2(10.0,15.0),])"),
        "{text}"
    );
    // A typo in its property is found, with the right name.
    write(
        &dir,
        "scenes/cave.escene",
        &text.replace("\"points\":", "\"point\":"),
    );
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("Occluder2D has no property `point` (did you mean `points`?)"),
        "{found:?}"
    );
}

#[test]
fn check_knows_the_fields_of_a_tile_set() {
    let dir = game();
    // A tile that lets light through, written right (v0.4 L3b, ADR-105).
    write(
        &dir,
        "tiles/good.etileset",
        "(tile_size: (8.0, 8.0), tiles: [\n    (symbol: '-', name: \"glass\", casts_shadow: false),\n])\n",
    );
    // Mistyped, and a set whose symbols clash.
    write(
        &dir,
        "tiles/typo.etileset",
        "(\n    tile_size: (8.0, 8.0),\n    tile: 3,\n    tiles: [\n        (symbol: '-', name: \"glass\", cast_shadow: false),\n    ],\n)\n",
    );
    write(
        &dir,
        "tiles/twice.etileset",
        "(tiles: [(symbol: '#', name: \"a\"), (symbol: '#', name: \"b\")])",
    );
    write(&dir, "tiles/torn.etileset", "(\n    tiles: [\n");
    // A scene naming a tile set that is not there.
    write(
        &dir,
        "scenes/map.escene",
        r#"(
    format: 1,
    uid: "uid://map",
    nodes: [
        (
            name: "Map",
            class: "TileMap",
            properties: {
                "tile_set": String("tiles/gone.etileset"),
            },
        ),
    ],
)"#,
    );
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    let expect = [
        "scenes/map.escene:9: `Map`: `tile_set` names `tiles/gone.etileset`, which is not there (did you mean `tiles/good.etileset`?)",
        "tiles/twice.etileset: tile symbol `#` is used twice",
        "tiles/typo.etileset:3: a tile set has no field `tile` (did you mean `tiles`?)",
        "tiles/typo.etileset:5: a tile has no field `cast_shadow` (did you mean `casts_shadow`?)",
    ];
    for e in expect {
        assert!(
            found.iter().any(|f| f == e),
            "missing: {e}\nfound:\n{}",
            found.join("\n")
        );
    }
    assert!(
        found
            .iter()
            .any(|f| f.starts_with("tiles/torn.etileset:") && f.contains("does not parse")),
        "{found:?}"
    );
    assert_eq!(found.len(), expect.len() + 1, "{}", found.join("\n"));
}

#[test]
fn check_finds_a_scene_copied_with_its_uid() {
    let dir = game();
    // `cp scenes/lamp.escene scenes/lamp_red.escene`: the copy kept the uid.
    let lamp = r#"(format: 1, uid: "uid://lamp", nodes: [(name: "Lamp", class: "Node2D")])"#;
    write(&dir, "scenes/lamp.escene", lamp);
    write(&dir, "scenes/lamp_red.escene", lamp);
    let report = check(&dir, ClassDB::new()).unwrap();
    let shared: Vec<_> = report
        .problems
        .iter()
        .filter(|p| p.message.contains("uid://lamp"))
        .collect();
    assert_eq!(shared.len(), 1, "{:?}", report.problems);
    assert_eq!(shared[0].file, "scenes/lamp_red.escene");
    assert_eq!(shared[0].line, 1);
    assert!(
        shared[0].message.contains("`scenes/lamp.escene`")
            && shared[0].message.contains("uid://lamp_red_"),
        "{}",
        shared[0].message
    );
}

#[test]
fn check_opens_the_scene_as_the_editor_does() {
    let dir = game();
    // Each instances the other: only opening finds it.
    let a = r#"(format: 1, uid: "uid://a", nodes: [(name: "A", class: "Node2D"), (name: "B", parent: ".", instance: "scenes/b.escene")])"#;
    let b = r#"(format: 1, uid: "uid://b", nodes: [(name: "B", class: "Node2D"), (name: "A", parent: ".", instance: "scenes/a.escene")])"#;
    write(&dir, "scenes/a.escene", a);
    write(&dir, "scenes/b.escene", b);
    let report = check(&dir, ClassDB::new()).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.file == "scenes/a.escene" && p.message.starts_with("does not open")),
        "{:?}",
        report.problems
    );
}

#[test]
fn check_wants_a_game_folder() {
    let dir = temp("empty");
    assert!(check(&dir, ClassDB::new()).is_err());
    assert!(matches!(
        Workspace::new(&dir, ClassDB::new()),
        Err(EditorError::Io(_))
    ));
}

#[test]
fn commands_parse() {
    let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(Command::parse(&args("games/mila")), None);
    assert_eq!(Command::parse(&args("./run")), None);
    assert_eq!(
        Command::parse(&args("run games/mila edit.luau")),
        Some(Ok(Command::Run {
            project: "games/mila".into(),
            script: "edit.luau".into()
        }))
    );
    assert_eq!(
        Command::parse(&args("classes --json")),
        Some(Ok(Command::Classes { json: true }))
    );
    assert_eq!(
        Command::parse(&args("check")),
        Some(Ok(Command::Check {
            project: ".".into()
        }))
    );
    assert!(matches!(
        Command::parse(&args("run games/mila")),
        Some(Err(_))
    ));
    assert!(matches!(
        Command::parse(&args("classes --yaml")),
        Some(Err(_))
    ));
    assert!(matches!(Command::parse(&args("check a b")), Some(Err(_))));
}

#[test]
fn classes_list_properties_signals_and_methods() {
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    let text = classes_text(&classes);
    assert!(
        text.contains("Timer (Node)\n  wait_time: number = 1\n"),
        "{text}"
    );
    assert!(text.contains("  filter: string = \"Linear\"  [Linear, Nearest]\n"));
    assert!(text.contains("  signal timeout → —\n"));
    assert!(text.contains("  method timer:start(seconds?)\n"));
    let json_text = classes_json(&classes);
    assert!(json_text.starts_with("{\n  \"classes\": ["));
    assert!(json_text.contains("{ \"name\": \"filter\", \"kind\": \"string\", \"default\": \"\\\"Linear\\\"\", \"description\": "));
    assert!(json_text.contains(", \"options\": [\"Linear\", \"Nearest\"] }"));
    assert_eq!(json("a\"b\\c\n\u{1}"), "\"a\\\"b\\\\c\\n\\u0001\"");
}

#[test]
fn classes_carry_each_propertys_description() {
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    let z = ember_scene::common_property_doc("z");
    let text = classes_text(&classes);
    assert!(
        text.contains(&format!("  z: number = 0\n      {z}\n")),
        "{text}"
    );
    let json_text = classes_json(&classes);
    assert!(
        json_text.contains(&format!(
            "{{ \"name\": \"z\", \"kind\": \"number\", \"default\": \"0\", \"description\": {} }}",
            json(z)
        )),
        "{json_text}"
    );
    // Every property and shader parameter has the key, described or not.
    let props = json_text.matches("\"kind\": ").count();
    assert_eq!(json_text.matches("\"description\": ").count(), props);
}

#[test]
fn classes_list_the_built_in_shaders_with_their_parameters() {
    let classes = ClassDB::new();
    let text = classes_text(&classes);
    assert!(
        text.contains(
            "shader dissolve: Dissolve (built in): eaten away by noise, with a glowing edge.\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  progress: float = 0.5\n      How much has gone: 0 whole, 1 gone. Tween it to dissolve. From 0 to 1. Default 0.5.\n"),
        "{text}"
    );
    let json_text = classes_json(&classes);
    assert!(json_text.contains("\"shaders\": [\n    {\n      \"name\": \"outline\","));
    assert!(
        json_text.contains("{ \"name\": \"progress\", \"kind\": \"float\", \"default\": \"0.5\", \"description\": \"How much has gone: 0 whole, 1 gone. Tween it to dissolve\", \"range\": [0, 1] }"),
        "{json_text}"
    );
    assert!(json_text.contains("{ \"name\": \"grain\", \"kind\": \"float\", \"default\": \"6\", \"description\": \"How many holes across the picture. More makes them smaller\" }"));
    for name in ["outline", "flash", "dissolve", "water", "crt"] {
        assert!(
            json_text.contains(&format!("\"name\": \"{name}\",\n      \"about\": ")),
            "{name}"
        );
    }
}

/// Built-in properties still without a description.
const UNDESCRIBED: &[&str] = &[];

#[test]
fn every_built_in_property_is_described() {
    let mut classes = ClassDB::new();
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    let mut missing = Vec::new();
    for class in classes.names() {
        let Some(node) = classes.instantiate_node(class) else {
            continue;
        };
        for p in node.property_list() {
            if node.property_doc(p).is_empty() {
                missing.push(format!("{class}.{p}"));
            }
        }
    }
    missing.sort();
    let mut expected: Vec<String> = UNDESCRIBED.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(missing, expected);
}

#[test]
fn a_scene_editor_can_be_driven_from_rust_too() {
    // The trait the console and the bridge will use.
    let dir = game();
    let mut ws = workspace(&dir);
    ws.open("scenes/main.escene").unwrap();
    ws.begin_step();
    let p = ws.add("Sprite", ".", Some("Pic")).unwrap();
    ws.set(&p, "z", &Variant::Int(2)).unwrap();
    ws.end_step(true);
    assert_eq!(ws.get("Pic", "z"), Ok(Variant::Float(2.0)));
    assert_eq!(ws.nodes(".").unwrap().len(), 2);
    assert_eq!(ws.nodes("Pic").unwrap()[0].path, "Pic");
    assert!(ws.undo().unwrap());
    assert_eq!(ws.nodes(".").unwrap().len(), 1);
}

#[test]
fn check_compiles_editor_scripts_in_tools_without_running_them() {
    let dir = game();
    // It calls `editor`, which only `run` gives: compiled, not run.
    write(
        &dir,
        "tools/build.luau",
        "editor.open(\"scenes/main.escene\")\neditor.save()\n",
    );
    write(&dir, "tools/broken.luau", "editor.open(\n");
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("tools/broken.luau:2:"), "{found:?}");
}

#[test]
fn print_shows_scripts_their_values_groups_and_connections() {
    let dir = game();
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        r#"
        editor.open("scenes/main.escene")
        local door = editor.add("Area2D", { name = "Door", script = "scripts/door.luau", groups = { "doors" }, speed = 3 })
        editor.add("Button", { name = "Knock" })
        editor.connect("Knock", "clicked", door, "on_click")
        editor.save()
        "#,
    )
    .unwrap();
    let text = ember_editor::run::outline_text(&open(&dir, "scenes/main.escene"));
    assert!(text.contains("  Door (Area2D)\n"), "{text}");
    assert!(
        text.contains(
            "    · script scripts/door.luau\n    · script.speed = 3\n    · groups doors\n"
        ),
        "{text}"
    );
    assert!(
        text.ends_with("connection clicked: Knock → Door.on_click\n"),
        "{text}"
    );
}

#[test]
fn an_added_node_writes_only_what_differs_from_its_class() {
    // ADR-092: a node added since the scene was opened is written as a
    // node from the file is, so a later change to a default reaches it.
    let dir = game();
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        r#"
        editor.open("scenes/main.escene")
        editor.add("Sprite", { name = "Bone", texture = "art/lamp.png",
          position = vec2(4, 5), centered = true })
        editor.add("Button", { name = "Knock" })
        editor.save()
        "#,
    )
    .unwrap();
    let text = std::fs::read_to_string(dir.join("scenes/main.escene")).unwrap();
    let entry = |name: &str| {
        let start = text.find(&format!("name: \"{name}\"")).unwrap();
        let end = text[start..].find("\n        ),").unwrap();
        text[start..start + end].to_string()
    };
    let bone = entry("Bone");
    let keys: Vec<&str> = bone
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"')?.split('"').next())
        .collect();
    // `centered` was set to its default, so it is not written either.
    assert_eq!(keys, ["position", "texture"], "{bone}");
    // A button keeps its class's z without writing one.
    assert!(!entry("Knock").contains("z:"), "{}", entry("Knock"));
    let doc = open(&dir, "scenes/main.escene");
    let bone = doc.find("Bone").unwrap();
    let props: std::collections::HashMap<_, _> =
        doc.properties(bone).unwrap().into_iter().collect();
    assert_eq!(props["position"], Variant::Vec2(glam::Vec2::new(4.0, 5.0)));
    assert_eq!(props["centered"], Variant::Bool(true));
    let knock = doc.find("Knock").unwrap();
    assert_eq!(doc.tree().get(knock).unwrap().z(), 100.0);
}

#[test]
fn a_script_gives_nodes_materials_and_check_reads_them() {
    // v0.4 L2: `material` and `material_params` are plain properties,
    // set from an editor script and saved as text; the check knows the
    // shaders.
    let dir = game();
    write(
        &dir,
        "shaders/glow.eshader",
        "uniform float strength = 0.5;\nvec4 fragment() { return pick(UV) * strength; }\n",
    );
    write(&dir, "shaders/broken.eshader", "uniform float = 1.0;\n");
    let mut ws = workspace(&dir);
    script(
        &mut ws,
        r#"
        editor.open("scenes/main.escene")
        local pond = editor.add("Shape2D", { name = "Pond", material = "water",
          material_params = { speed = 3 } })
        editor.add("Sprite", { name = "Glow", texture = "art/lamp.png",
          material = "shaders/glow.eshader" })
        editor.set("Glow", "material_params", { strength = 0.75 })
        editor.add("ScreenEffect", { name = "Crt" })
        assert(editor.get(pond, "material_params").speed == 3)
        editor.save()
        "#,
    )
    .unwrap();
    let text = std::fs::read_to_string(dir.join("scenes/main.escene")).unwrap();
    assert!(text.contains(r#""material": String("water")"#), "{text}");
    assert!(text.contains(r#""speed": Int(3)"#), "{text}");
    assert!(text.contains(r#""strength": Float(0.75)"#), "{text}");
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        found,
        [
            "shaders/broken.eshader:1: write a parameter as `uniform float name = 1.0;`, one to a line"
        ],
        "{}",
        found.join("\n")
    );
    // Then the mistakes a hand edit makes.
    let text = text
        .replace(r#"String("water")"#, r#"String("watr")"#)
        .replace(r#""strength": Float(0.75)"#, r#""strenght": Float(0.75)"#);
    write(&dir, "scenes/main.escene", &text);
    let report = check(&dir, ClassDB::new()).unwrap();
    let found: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
    assert_eq!(found.len(), 3, "{}", found.join("\n"));
    assert!(
        found[1].contains(
            "`Glow`: shaders/glow.eshader has no parameter `strenght` (it has: strength)"
        ),
        "{}",
        found[1]
    );
    assert!(
        found[0].contains("`Pond`: no material called `watr`")
            && found[0].contains("(did you mean `water`?)"),
        "{}",
        found[0]
    );
}
