//! `ember-player --index`, which `scripts/build-player-web.sh` writes to
//! `project.files`, lists what a build ships: a web build made after a
//! desktop export once listed (and so fetched) the exported binary.

use std::process::Command;

#[test]
fn the_index_leaves_out_exports_tools_and_left_out_files() {
    let dir = std::env::temp_dir().join(format!("ember-player-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["scenes", "export/desktop/g/game", "tools", "notes"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("game.eproject"),
        r#"(name: "G", slug: "g", main_scene: "scenes/main.escene",
            export: (leave_out: ["notes"]))"#,
    )
    .unwrap();
    for f in [
        "scenes/main.escene",
        "export/desktop/g/g",
        "export/desktop/g/game/game.eproject",
        "tools/make.luau",
        "notes/plan.md",
    ] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_ember-player"))
        .arg("--index")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "game.eproject\nscenes/main.escene\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
