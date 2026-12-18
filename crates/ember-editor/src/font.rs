//! The editor's font: Noto Sans (Latin, Greek, arrows, symbols),
//! built into the binary.
//!
//! A proportional UI font, like desktop tools use; the earlier DejaVu
//! Sans Mono made the window read like a terminal. The file is a subset
//! of Noto Sans SC (Google / Adobe, SIL Open Font License 1.1) made with
//! `pyftsubset`: Basic Latin, Latin-1 and Extended-A/B, Greek, general
//! punctuation, arrows, geometric shapes (`▶ ■ ●`), `⌘ ⇧ ✓`
//! (`assets/NotoSans-EditorSubset.ttf`, ≈ 110 KB). The SC font's `…`
//! is a full-width, centred CJK ellipsis; the subset's `ellipsis` glyph
//! is rebuilt as three of its periods on the baseline (v0.4 D7.5), so
//! "Attach…" reads as in a Latin font, and an Option sign (`⌥`, U+2325,
//! for shortcuts such as ⌥↑) is drawn into it from straight strokes.
//! It becomes the
//! renderer's default font in `EditorApp::ready`, before the scene's own
//! `ready`, so a previewed node that installs its own default font still
//! wins.
//!
//! Two more faces cut to the same characters (plus `−` and `▾`) carry
//! the weights the design shows (v0.4 D7.6): Noto Sans SC **SemiBold**
//! (the variable font from Google Fonts at weight 600, same ellipsis and
//! `⌥` as above) for the brand, dock tabs, section headers and main
//! buttons, and **Noto Sans Mono** (weight 400) for numbers that change in
//! place: the Profiler, Output's times, the gizmo's readout. They are
//! made by `fonttools` (`subset` then `varLib.instancer`); both are SIL
//! OFL 1.1 (`assets/OFL.txt`). The default font above also gained `−`
//! (U+2212) and `▾` (U+25BE) then. Panels name them through
//! `ember_ui::FontRole` (`Strong`, `Mono`), resolved by the theme
//! ([`ui_fonts`]).

use ember_servers::{FontId, RenderingServer};
use std::sync::RwLock;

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

/// DejaVu Sans Mono for the shell panel (D1), a subset made with
/// `pyftsubset`: Latin, Greek, Cyrillic, punctuation, arrows, maths,
/// box drawing, blocks and shapes (`assets/DejaVuSansMono-ShellSubset.ttf`,
/// ≈ 190 KB; licence in `assets/DejaVu-LICENSE.txt`).
const MONO_BYTES: &[u8] = include_bytes!("../assets/DejaVuSansMono-ShellSubset.ttf");

/// Load the shell's monospace font; `None` (and a note) if it does not
/// parse.
pub fn create_mono_font(gfx: &mut dyn RenderingServer) -> Option<ember_servers::FontId> {
    gfx.create_font(MONO_BYTES)
        .map_err(|e| eprintln!("ember-editor: DejaVuSansMono-ShellSubset.ttf: {e}"))
        .ok()
}

const STRONG_BYTES: &[u8] = include_bytes!("../assets/NotoSans-SemiBold-EditorSubset.ttf");
const MONO_UI_BYTES: &[u8] = include_bytes!("../assets/NotoSansMono-EditorSubset.ttf");

/// The SemiBold and Mono faces, once made (one renderer per editor run).
static UI_FONTS: RwLock<(Option<FontId>, Option<FontId>)> = RwLock::new((None, None));

/// Make the SemiBold and Mono faces, the first time only; the theme
/// draws `FontRole::Strong` and `FontRole::Mono` text in them from then
/// on ([`ui_fonts`]). A face that does not parse stays the default font.
pub fn install_ui_fonts(gfx: &mut dyn RenderingServer) -> (Option<FontId>, Option<FontId>) {
    let mut fonts = UI_FONTS.write().unwrap_or_else(|e| e.into_inner());
    if fonts.0.is_none() {
        fonts.0 = gfx
            .create_font(STRONG_BYTES)
            .map_err(|e| eprintln!("ember-editor: NotoSans-SemiBold-EditorSubset.ttf: {e}"))
            .ok();
    }
    if fonts.1.is_none() {
        fonts.1 = gfx
            .create_font(MONO_UI_BYTES)
            .map_err(|e| eprintln!("ember-editor: NotoSansMono-EditorSubset.ttf: {e}"))
            .ok();
    }
    *fonts
}

/// The SemiBold and Mono faces, `None` before [`install_ui_fonts`].
pub fn ui_fonts() -> (Option<FontId>, Option<FontId>) {
    *UI_FONTS.read().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod ui_font_tests {
    use super::*;

    #[test]
    fn the_faces_parse_and_hold_the_editors_signs() {
        for (name, bytes) in [
            ("regular", FONT_BYTES),
            ("semibold", STRONG_BYTES),
            ("mono", MONO_UI_BYTES),
        ] {
            let face = ttf_parser::Face::parse(bytes, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
            let signs: &[char] = if name == "mono" {
                &['0', '9', '.', '−', '×', '·', 'm', 's']
            } else {
                &['…', '−', '▾', '●', '⇧', '⌘', '⌥', 'É']
            };
            for &c in signs {
                assert!(face.glyph_index(c).is_some(), "{name} lacks {c:?}");
            }
        }
    }
}
