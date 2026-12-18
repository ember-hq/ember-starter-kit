//! `ember_core::log`: lines go to the sink the runner installs (the web
//! page's console), else to stdout and stderr. Its own test binary: the
//! sink is set once per process.

use ember_core::log::{self, Level};
use std::sync::Mutex;

static SEEN: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

fn keep(level: Level, line: &str) {
    SEEN.lock().unwrap().push((level, line.to_string()));
}

#[test]
fn lines_reach_the_installed_sink_at_their_level() {
    // Before a sink: stdout and stderr, and no panic.
    log::info("before the sink");
    log::set_sink(keep);
    // The first sink stays.
    log::set_sink(|_, _| panic!("a second sink replaced the first"));
    ember_core::log_info!("print {}", 1);
    ember_core::log_warn!("⚠️  {}: missing", "art/a.png");
    ember_core::log_error!("script error: {}", "boom");
    assert_eq!(
        *SEEN.lock().unwrap(),
        vec![
            (Level::Info, "print 1".to_string()),
            (Level::Warn, "⚠️  art/a.png: missing".to_string()),
            (Level::Error, "script error: boom".to_string()),
        ]
    );
}
