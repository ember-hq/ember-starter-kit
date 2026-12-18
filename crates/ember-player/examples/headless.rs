//! Plays a project with no window and no sound, as fast as it can: for a
//! test robot, or to see that every script runs.
//!
//! ```text
//! cargo run --release -p ember-player --example headless -- <folder> [seconds]
//! ```
//!
//! What the scripts `print` is shown, saves go to a temporary folder, and
//! it ends with 1 after a script error.

use ember::ProjectRun;
use ember::assets::storage::Storage;
use ember::core::MainLoop as _;
use ember::servers::{MockAudio, MockRenderer};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next() else {
        eprintln!("usage: headless <folder> [seconds]");
        std::process::exit(2);
    };
    let seconds: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let saves = std::env::temp_dir().join(format!("ember-headless-{}", std::process::id()));
    let (p, assets) = match ProjectRun::new(&folder).load() {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("headless: {e}");
            std::process::exit(1);
        }
    };
    let p = p.with_storage(Storage::in_dir("headless", &saves));
    let mut game = p.playing(MockRenderer::new(), MockAudio::new(), assets);
    let mut errors = 0;
    if game.init() {
        for _ in 0..(seconds * 60.0) as usize {
            let on = game.process(1.0 / 60.0);
            errors += game.tree.take_script_errors().len();
            if let Some(e) = game.take_scene_error() {
                eprintln!("headless: {e}");
                errors += 1;
            }
            game.draw();
            game.rendering_mut().clear_calls();
            if !on || errors > 20 {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&saves);
    std::process::exit(i32::from(errors > 0));
}
