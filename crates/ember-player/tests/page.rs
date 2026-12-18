//! The web player's page (`web/index.html`), opened from a file, says to
//! serve it: fetch() refuses `file:` URLs, so the game would otherwise
//! wait on "Loading…" for ever. (Tried in headless Chromium.)

#[test]
fn the_page_opened_from_a_file_says_to_serve_it() {
    let page = include_str!("../web/index.html");
    let guard = page
        .find("location.protocol === 'file:'")
        .expect("the page checks for file:");
    let load = page.find("load(\"ember-player.wasm\")").unwrap();
    assert!(guard < load, "the check comes before the game loads");
    assert!(page.contains("This game needs a web server."));
    assert!(page.contains("python3 -m http.server"));
}
