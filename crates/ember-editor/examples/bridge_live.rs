//! A check of the editor bridge (D6, ADR-103) on the real renderer,
//! with no window to see: the editor runs a game folder in a hidden
//! window (as `ember-editor render` does, ADR-100), drawing off-screen,
//! with its bridge on, for `seconds` (default 60) or until the folder's
//! `stop-bridge-live` file appears. An MCP client then talks to it
//! through `ember-editor mcp`.
//!
//! ```text
//! EMBER_EDITOR_HOME=/tmp/ember-home \
//!   cargo run -p ember-editor --example bridge_live -- <game folder> [seconds]
//! EMBER_EDITOR_HOME=/tmp/ember-home target/debug/ember-editor mcp < requests.jsonl
//! ```
//!
//! A developer's check, not part of the editor: the editor itself turns
//! the bridge on only from its menu. `EMBER_EDITOR_HOME` is required, so
//! the session file never lands in the real config folder.

use ember_core::math::Rect;
use ember_core::{FrameStepper, MainLoop};
use ember_editor::app::{WINDOW_H, WINDOW_W, build_app_tree};
use ember_input::{Input, InputSink};
use ember_render_macroquad::MacroquadRenderer;
use ember_scene::SceneLoop;
use ember_servers::MockAudio;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first().map(PathBuf::from) else {
        eprintln!("usage: bridge_live <game folder> [seconds]");
        std::process::exit(2);
    };
    if std::env::var_os("EMBER_EDITOR_HOME").is_none() {
        eprintln!("bridge_live: set EMBER_EDITOR_HOME to a scratch folder");
        std::process::exit(2);
    }
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let stop = dir.join("stop-bridge-live");
    let _ = std::fs::remove_file(&stop);
    let mut classes = ember_scene::builtin_classes();
    ember_ui::register_classes(&mut classes);
    let opened = ember_editor::project::open_project_on(&dir, None, Arc::new(classes))
        .unwrap_or_else(|e| {
            eprintln!("bridge_live: {}: {e}", dir.display());
            std::process::exit(1);
        });
    let mut app = opened.app;
    if let Err(e) = app.bridge_on() {
        eprintln!("bridge_live: {e}");
        std::process::exit(1);
    }
    let mut pending = Some(app);
    let mut editor: Option<SceneLoop<MacroquadRenderer, MockAudio>> = None;
    let mut stepper = FrameStepper::new();
    let until = Instant::now() + Duration::from_secs(seconds);
    ember_render_macroquad::run_hidden("Ember bridge check", move || {
        if let Some(app) = pending.take() {
            let mut e = SceneLoop::new(
                build_app_tree(app),
                MacroquadRenderer::offscreen(WINDOW_W as u32, WINDOW_H as u32),
                MockAudio::new(),
                Rect::new(0.0, 0.0, WINDOW_W, WINDOW_H),
            );
            if !e.init() {
                return false;
            }
            eprintln!("bridge_live: the editor runs, its bridge is on");
            editor = Some(e);
        }
        let Some(e) = editor.as_mut() else {
            return false;
        };
        e.set_input(Input::default());
        let going = stepper.frame(e, 1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(8));
        going && Instant::now() < until && !stop.exists()
    });
}
