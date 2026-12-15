//! The Luau API reference is current (v0.3 U2, U4): `API.md` lists
//! every class a project can use (the scene library and the UI) and
//! every engine signal. `EMBER_BLESS=1` (or `make script-api`) writes
//! it again.
#![cfg(feature = "script")]

use ember::core::ClassDB;
use ember::script::reference::{SIGNALS, markdown};

fn classes() -> ClassDB {
    let mut c = ClassDB::new();
    ember::scene::register_builtin(&mut c);
    ember::ui::register_classes(&mut c);
    c
}

#[test]
fn every_engine_signal_is_documented() {
    ember::ui::register_script_signals();
    let mut documented: Vec<String> = SIGNALS.iter().map(|(n, ..)| n.to_string()).collect();
    documented.sort();
    assert_eq!(ember::scene::engine_signals(), documented);
}

#[test]
fn api_md_is_current() {
    let page = markdown(&classes());
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ember-script/API.md");
    if std::env::var_os("EMBER_BLESS").is_some() {
        std::fs::write(&file, &page).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(
        committed == page,
        "crates/ember-script/API.md is stale: run `make script-api`"
    );
}
