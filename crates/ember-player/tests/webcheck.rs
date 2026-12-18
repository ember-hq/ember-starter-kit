//! The web check's game (`crates/ember-player/webcheck`, played in three
//! browsers by `scripts/web-check.mjs`) runs headless too: every script
//! line the check reads comes out, with no script error. Its own test
//! binary: it sets `EMBER_SAVE_HOME` and the log's sink.

use ember::MainLoop;
use ember::ProjectRun;
use ember::core::log::{self, Level};
use ember::servers::{MockAudio, MockRenderer};
use std::sync::Mutex;

const GAME: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/webcheck");

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn keep(level: Level, line: &str) {
    if level == Level::Info {
        LINES.lock().unwrap().push(line.to_string());
    } else {
        panic!("{level:?}: {line}");
    }
}

#[test]
fn the_web_check_game_says_every_line_the_check_reads() {
    let saves = std::env::temp_dir().join(format!("ember-webcheck-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    // SAFETY: the only test in this binary, so no other thread reads the
    // environment.
    unsafe { std::env::set_var("EMBER_SAVE_HOME", &saves) };
    log::set_sink(keep);

    let (p, assets) = ProjectRun::new(GAME)
        .load()
        .expect("the web check game loads");
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    assert!(game.init());
    for _ in 0..40 {
        game.process(1.0 / 60.0);
        game.draw();
    }
    assert_eq!(game.tree.take_script_errors(), Vec::<String>::new());

    let lines = LINES.lock().unwrap().clone();
    for want in [
        "webcheck:\tsave-read\t0\tfalse",
        "webcheck:\tsave-write\ttrue",
        "webcheck:\tsave-code\tEMBER1.",
        "webcheck:\tsave-import\ttrue\tnil",
        "webcheck:\tstorage\ttrue\t1",
        "webcheck:\tgamepads\t0\t0\t0",
        "webcheck:\tshadows\ttrue",
        "webcheck:\tclock\ttrue",
    ] {
        assert!(
            lines.iter().any(|l| l == want),
            "{want:?} not in {lines:#?}"
        );
    }
    let frames = lines
        .iter()
        .find(|l| l.starts_with("webcheck:\tframes\t30\t"));
    assert!(
        frames.is_some_and(|l| l.contains("\ttrue\ttrue\t")),
        "{lines:#?}"
    );
    let _ = std::fs::remove_dir_all(&saves);
}
