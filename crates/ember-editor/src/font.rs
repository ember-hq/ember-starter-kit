//! The editor's font: Noto Sans (Latin, Greek, arrows, symbols),
//! built into the binary.
//!
//! A proportional UI font, like desktop tools use; the earlier DejaVu
//! Sans Mono made the window read like a terminal. The file is a subset
//! of Noto Sans SC (Google / Adobe, SIL Open Font License 1.1) made with
//! `pyftsubset`: Basic Latin, Latin-1 and Extended-A/B, Greek, general
//! punctuation, arrows, geometric shapes (`▶ ■ ●`), `⌘ ⇧ ✓`
//! (`assets/NotoSans-EditorSubset.ttf`, ≈ 110 KB). It becomes the
//! renderer's default font in `EditorApp::ready`, before the scene's own
//! `ready`, so a previewed node that installs its own default font still
//! wins.

use ember_servers::RenderingServer;

const FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSans-EditorSubset.ttf");

/// Install the editor font as the default font. Returns `false` if it
/// does not parse (the built-in font stays).
pub fn install_default_font(gfx: &mut dyn RenderingServer) -> bool {
    match gfx.create_font(FONT_BYTES) {
        Ok(font) => {
            gfx.set_default_font(Some(font));
            true
        }
        Err(e) => {
            eprintln!("ember-editor: NotoSans-EditorSubset.ttf: {e}; using the built-in font");
            false
        }
    }
}
