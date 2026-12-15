//! F3: import settings (`import.ron`) and WAV → OGG, without a window.
//! A conversion repoints every quoted reference, the UID and the
//! settings to the new file and trashes the WAV; nothing is changed
//! when it can't finish.

use ember_assets::UidRegistry;
use ember_editor::files::{FileKind, ProjectFiles, REGISTRY_FILE};
use ember_editor::imports::{Filter, IMPORT_FILE, ImportSetting};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-assets-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap()
}

fn wav(frames: usize) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 22_050,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
    for i in 0..frames {
        w.write_sample(((i as f32 * 0.05).sin() * 8000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
    out.into_inner()
}

/// A game with two WAVs (one in a subfolder), named by a script and a
/// scene, a registry and settings for one of them.
fn game() -> (ProjectFiles, PathBuf, PathBuf) {
    let root = temp("game");
    write(
        &root,
        "game.eproject",
        b"(format: 1, name: \"G\", slug: \"g\", main_scene: \"scenes/a.escene\")\n",
    );
    write(&root, "sfx/jump.wav", &wav(4000));
    write(&root, "sfx/music/loop.wav", &wav(8000));
    write(
        &root,
        "scripts/spark.luau",
        b"sound.play(\"sfx/jump.wav\", 0.6)\n-- sfx/jump.wav unquoted stays\n",
    );
    write(
        &root,
        "scenes/a.escene",
        br#"(format: 1, uid: "uid://a", nodes: [
    (name: "A", class: "Node2D"),
    (name: "Music", class: "MusicPlayer", parent: ".", properties: {"stream": String("sfx/music/loop.wav")}),
])"#,
    );
    let mut reg = UidRegistry::default();
    reg.assign("sfx/jump.wav", 1);
    reg.assign("sfx/music/loop.wav", 2);
    reg.save(&root.join(REGISTRY_FILE)).unwrap();
    let files = ProjectFiles::new(&root);
    files
        .set_import(
            "sfx/music/loop.wav",
            ImportSetting::Sound {
                volume: 0.5,
                looping: true,
            },
        )
        .unwrap();
    let trash = temp("trash");
    (files, root, trash)
}

#[test]
fn a_folder_of_wavs_becomes_oggs_with_their_references() {
    let (files, root, trash) = game();
    let uid = |p: &str| {
        UidRegistry::load(&root.join(REGISTRY_FILE))
            .unwrap()
            .uid_for_path(p)
            .cloned()
    };
    let (jump, music) = (
        uid("sfx/jump.wav").unwrap(),
        uid("sfx/music/loop.wav").unwrap(),
    );
    let done = files.convert_to_ogg_in("sfx", &trash).unwrap();
    assert_eq!(
        done.files,
        [
            ("sfx/jump.wav".to_string(), "sfx/jump.ogg".to_string()),
            (
                "sfx/music/loop.wav".to_string(),
                "sfx/music/loop.ogg".to_string()
            ),
        ]
    );
    assert_eq!(done.rewritten, ["scenes/a.escene", "scripts/spark.luau"]);
    assert!(done.bytes_after < done.bytes_before);
    assert!(read(&root, "scripts/spark.luau").contains("sound.play(\"sfx/jump.ogg\", 0.6)"));
    assert!(read(&root, "scripts/spark.luau").contains("-- sfx/jump.wav unquoted"));
    assert!(read(&root, "scenes/a.escene").contains("String(\"sfx/music/loop.ogg\")"));
    assert!(!root.join("sfx/jump.wav").exists() && root.join("sfx/jump.ogg").is_file());
    assert!(trash.join("jump.wav").is_file(), "the WAV is in the trash");
    assert_eq!(uid("sfx/jump.ogg"), Some(jump), "the UID moved");
    assert_eq!(uid("sfx/music/loop.ogg"), Some(music));
    assert_eq!(
        files.imports().get("sfx/music/loop.ogg"),
        Some(ImportSetting::Sound {
            volume: 0.5,
            looping: true
        }),
        "the settings moved"
    );
    assert!(!files.imports().files.contains_key("sfx/music/loop.wav"));
}

#[test]
fn a_conversion_that_cannot_finish_changes_nothing() {
    let (files, root, trash) = game();
    write(&root, "sfx/music/loop.ogg", b"OggS");
    let err = files
        .convert_to_ogg_in("sfx", &trash)
        .unwrap_err()
        .to_string();
    assert!(err.contains("sfx/music/loop.ogg already exists"), "{err}");
    write(&root, "sfx/bad.wav", b"not a wav");
    std::fs::remove_file(root.join("sfx/music/loop.ogg")).unwrap();
    let err = files
        .convert_to_ogg_in("sfx", &trash)
        .unwrap_err()
        .to_string();
    assert!(err.contains("sfx/bad.wav: not a WAV file"), "{err}");
    assert!(root.join("sfx/jump.wav").is_file());
    assert!(!root.join("sfx/jump.ogg").exists());
    assert!(read(&root, "scripts/spark.luau").contains("\"sfx/jump.wav\""));
    let err = files
        .convert_to_ogg_in("scripts/spark.luau", &trash)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a .wav"), "{err}");
    let err = files
        .convert_to_ogg_in("scripts", &trash)
        .unwrap_err()
        .to_string();
    assert!(err.contains("no .wav"), "{err}");
}

#[test]
fn settings_default_by_kind_and_follow_their_file() {
    let (files, root, trash) = game();
    let s = files.imports();
    assert_eq!(
        s.get("art/x.png"),
        Some(ImportSetting::Image {
            filter: Filter::Nearest
        })
    );
    assert_eq!(
        s.get("sfx/jump.wav"),
        Some(ImportSetting::Sound {
            volume: 1.0,
            looping: false
        })
    );
    assert_eq!(s.get("scripts/spark.luau"), None);
    // Setting the default removes the entry: the file holds only changes.
    files
        .set_import(
            "sfx/music/loop.wav",
            ImportSetting::Sound {
                volume: 1.0,
                looping: false,
            },
        )
        .unwrap();
    assert!(
        !root.join(IMPORT_FILE).exists(),
        "an empty import.ron is removed"
    );
    files
        .set_import(
            "art/x.png",
            ImportSetting::Image {
                filter: Filter::Linear,
            },
        )
        .unwrap();
    let text = read(&root, IMPORT_FILE);
    assert!(
        text.contains("\"art/x.png\": Image(") && text.contains("filter: Linear"),
        "{text}"
    );
    write(&root, "art/x.png", b"png");
    files.rename("art", "gfx").unwrap();
    assert_eq!(
        files.imports().get("gfx/x.png"),
        Some(ImportSetting::Image {
            filter: Filter::Linear
        })
    );
    files.delete_to("gfx/x.png", &trash).unwrap();
    assert!(files.imports().files.is_empty());
    assert_eq!(
        FileKind::of_name(IMPORT_FILE),
        None,
        "import.ron is not listed"
    );
}
