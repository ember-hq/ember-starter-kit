//! Found by the v0.3 release review.

use ember_assets::storage::Storage;
use ember_script::LuaHost;
use std::rc::Rc;
use std::time::Duration;

const PATH: &str = "scripts/a.luau";

/// What reading `text`'s top level gives.
fn describe(text: &str) -> Result<ember_script::ScriptInfo, String> {
    LuaHost::from_sources([(PATH, text)])
        .unwrap()
        .describe(PATH)
}

/// The VM and what its closures hold go with the host: the editor makes
/// one for each Play and each check of a script.
#[test]
fn a_dropped_host_frees_its_vm() {
    let alive = Rc::new(());
    let held = alive.clone();
    let host = LuaHost::new(move |_| {
        let _ = &held;
        Some("local i = input\nexport = { a = 1 }\nfunction ready(self) i.down('x') end".into())
    })
    .unwrap();
    host.describe(PATH).unwrap();
    assert_eq!(Rc::strong_count(&alive), 2);
    drop(host);
    assert_eq!(Rc::strong_count(&alive), 1, "the host leaked");
}

/// A table holding itself is an error, not a stack overflow.
#[test]
fn a_table_that_holds_itself_cannot_be_saved() {
    let e = describe("local t = {}\nt.me = t\nstorage.set('save', t)").unwrap_err();
    assert!(e.contains("nested too deep"), "{e}");
    let e = describe("local t = {}\nt[1] = t\nexport = { list = t }").unwrap_err();
    assert!(e.contains("nested too deep"), "{e}");
}

/// A table with both a list and names would lose the names.
#[test]
fn a_list_with_names_is_an_error_not_a_loss() {
    let e = describe("storage.set('save', { 1, 2, best = 3 })").unwrap_err();
    assert!(e.contains("a list and names"), "{e}");
    describe("storage.set('save', { 1, 2 })\nstorage.set('b', { best = 3 })").unwrap();
}

/// With a limit, a loop that never ends is a script error.
#[test]
fn an_endless_loop_stops_at_the_time_limit() {
    let host = LuaHost::from_sources([(PATH, "while true do end")])
        .unwrap()
        .with_time_limit(Duration::from_millis(50));
    let e = host.describe(PATH).unwrap_err();
    assert!(e.starts_with("scripts/a.luau:1: ran for more than"), "{e}");
}

/// `pcall` cannot swallow the limit and go on.
#[test]
fn pcall_does_not_outlive_the_time_limit() {
    let text = "while true do pcall(function() while true do end end) end";
    let host = LuaHost::from_sources([(PATH, text)])
        .unwrap()
        .with_time_limit(Duration::from_millis(50));
    host.describe(PATH).unwrap_err();
}

/// A save is written beside the old one, then takes its place.
#[test]
fn a_save_leaves_no_temporary_file() {
    let dir = std::env::temp_dir().join(format!("ember-review-{}", std::process::id()));
    let store = Storage::in_dir("review", &dir);
    assert!(store.set("save", "1") && store.set("save", "2"));
    assert_eq!(store.get("save").as_deref(), Some("2"));
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
