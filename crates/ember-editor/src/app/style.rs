//! The editor's look: a compact dark theme, the chrome colours, and a
//! few widget helpers shared by the panels.
//!
//! Sizes follow desktop tools: 13 px body text, 11 px captions, 28 px
//! rows, spacing on an 8 px rhythm. Colours are neutral greys (no blue
//! cast) with one ember orange accent for selection, focus and the main
//! action, green for Play and red for Stop. Fields and buttons have 6 px
//! corners, dock tabs 7, tooltips 8, popups and dialogs 10 with a soft
//! shadow (v0.4 D7).
//!
//! ## A palette the user can change
//!
//! Every colour and corner radius is runtime data in [`EditorTheme`],
//! not a constant: [`EditorTheme::ember_dark`] is the approved look, and
//! a user's theme file will override some of its tokens (D7.6). The
//! panels read the current one through [`palette`]; [`set_palette`]
//! changes it (panels built after pick it up). [`theme`] is the ember-ui
//! `Theme` made from it.
//!
//! Each field's name is its token in a theme file, written as a hex
//! string (`"accent": "#F28C38"`, alpha as `#RRGGBBAA`) or, for a radius,
//! a number. [`EditorTheme::with_overrides`] lays a JSON object of tokens
//! over a theme: an unknown token or a bad value is reported, never a
//! crash, and missing tokens keep their value.
//!
//! Every text colour of `ember_dark` stays at 4.5:1 or more on every
//! surface it is drawn on (tested below). A few values moved from the
//! approved proposal for it: `text_muted` is `#999EA7` (was `#8D929B`,
//! 3.9:1 on a hovered row), `error` `#F86256` (was `#F05A4E`, 4.2:1 in a
//! dialog), Stop's label is white (`accent_text_alt`), and text that says
//! "it worked" is `success`, not Play's green.
//!
//! ## Spacing
//!
//! Every gap, padding and margin comes from [`space`]: one scale on a
//! 4 px grid (2 for hairline nudges), and names that say what a gap is
//! for. Panels pick the name, not the number, so the same kind of gap
//! is the same size everywhere and a later tweak happens in one place.
//!
//! ```text
//!  scale    XXS 2 · XS 4 · SM 8 · MD 12 · LG 16 · XL 24 · XXL 32
//!
//!  ┌ PANEL_PAD ─────────────────────────────┐
//!  │ ▾ SECTION                               │  section header, ROW_H
//!  │ Label ··LABEL_GAP·· [ field ]·[ field ] │  rows CONTROL_H high,
//!  │                     ROW_GAP             │  ROW_GAP apart; INLINE_GAP
//!  │ Label               [ field           ] │  between controls in a row
//!  │          SECTION_GAP                    │
//!  │ ▾ NEXT SECTION                          │
//!  └─────────────────────────────────────────┘
//! ```
//!
//! To adopt it in a panel: pad its content with [`space::panel`] (or
//! `Margins::all(space::PANEL_PAD)`), set a list's spacing to
//! [`space::ROW_GAP`], a row's to [`space::INLINE_GAP`], a form's label
//! column gap to [`space::LABEL_GAP`], put [`space::SECTION_GAP`]
//! between groups and [`space::DIALOG_PAD`] inside a dialog; size
//! fields and buttons [`CONTROL_H`] high and list rows [`ROW_H`]. A
//! gap the names do not cover takes a scale step (`space::SM`), never
//! a bare number. The inspector is the reference (v0.4 D7.8).

use super::add;
use ember_core::Color;
use ember_scene::{NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    rgba(r, g, b, 0xFF)
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::new(
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    )
}

/// Row height of lists, menus and toolbar buttons (layout, not theme).
pub const ROW_H: f32 = 28.0;
/// Height of a field, a button or a dropdown in a row.
pub const CONTROL_H: f32 = 28.0;

/// The editor's spacing (v0.4 D7.8): a scale on a 4 px grid and the
/// names panels use. See the [module docs](self#spacing).
pub mod space {
    use ember_ui::prelude::Margins;

    /// Hairline nudges: an icon against its text, a chip's border.
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;

    /// The scale, smallest first.
    pub const SCALE: [f32; 7] = [XXS, XS, SM, MD, LG, XL, XXL];

    /// Inside a dock or panel, between its edge and its content.
    pub const PANEL_PAD: f32 = MD;
    /// Between two sections or groups of rows.
    pub const SECTION_GAP: f32 = SM;
    /// Between two rows of a list or a form.
    pub const ROW_GAP: f32 = XS;
    /// Between a form's label column and its fields.
    pub const LABEL_GAP: f32 = SM;
    /// Between controls side by side in one row (two fields, icon
    /// buttons).
    pub const INLINE_GAP: f32 = XS;
    /// Between a title and the line under it (a name and its class).
    pub const STACK_GAP: f32 = XS;
    /// Inside a dialog, between its edge and its content.
    pub const DIALOG_PAD: f32 = XL;
    /// A small icon in a row or a header.
    pub const ICON: f32 = LG;
    /// Between a tab strip's ends and its first and last chip: the
    /// docks' tabs, the scene view's and the bottom dock's head share
    /// it, so their chips line up.
    pub const STRIP_PAD: f32 = XS;

    /// [`PANEL_PAD`] on every side.
    pub fn panel() -> Margins {
        Margins::all(PANEL_PAD)
    }

    /// [`DIALOG_PAD`] on every side.
    pub fn dialog() -> Margins {
        Margins::all(DIALOG_PAD)
    }

    /// `x` left and right, `y` above and below.
    pub fn xy(x: f32, y: f32) -> Margins {
        Margins::new(x, y, x, y)
    }
}

/// The accents Editor Settings offers (`appearance.accent`): ember
/// first, the presets' own.
pub const ACCENTS: [&str; 6] = [
    "#F28C38", "#E85D75", "#7C9CFF", "#4FB6A0", "#C79BF2", "#E8B04E",
];

/// Every colour and corner radius of the editor. Field names are the
/// tokens of a theme file; missing ones take [`ember_dark`](Self::ember_dark)'s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorTheme {
    // --- Surfaces, darkest to lightest ---
    /// Behind the scene in the preview and the other views.
    #[serde(with = "hex")]
    pub scene_view: Color,
    /// The window, behind everything.
    #[serde(with = "hex")]
    pub window: Color,
    /// Tab strips and the view header.
    #[serde(with = "hex")]
    pub chrome: Color,
    /// The docks (outline, inspector) and other panels.
    #[serde(with = "hex")]
    pub dock: Color,
    /// The menu bar and the toolbar under it.
    #[serde(with = "hex")]
    pub top_bar: Color,
    /// The status bar.
    #[serde(with = "hex")]
    pub status_bar: Color,
    /// A text field.
    #[serde(with = "hex")]
    pub field: Color,
    /// A text field's border.
    #[serde(with = "hex")]
    pub field_border: Color,
    /// Lines between areas.
    #[serde(with = "hex")]
    pub line: Color,
    /// Dropdowns, menus, dialogs and tooltips: raised over the rest.
    #[serde(with = "hex")]
    pub raised: Color,
    /// The border of a raised surface and of a button.
    #[serde(with = "hex")]
    pub raised_border: Color,
    /// A button.
    #[serde(with = "hex")]
    pub button: Color,
    /// A hovered button or row.
    #[serde(with = "hex")]
    pub button_hover: Color,
    /// A pressed or disabled button.
    #[serde(with = "hex")]
    pub button_pressed: Color,
    /// A scroll bar's thumb.
    #[serde(with = "hex")]
    pub scrollbar: Color,
    /// Behind a modal dialog.
    #[serde(with = "hex")]
    pub overlay: Color,
    /// Under popups and tooltips.
    #[serde(with = "hex")]
    pub shadow: Color,

    // --- Text ---
    /// Titles, the strongest text.
    #[serde(with = "hex")]
    pub text_strong: Color,
    /// Body text.
    #[serde(with = "hex")]
    pub text: Color,
    /// Secondary text.
    #[serde(with = "hex")]
    pub text_secondary: Color,
    /// Captions and hints. (The proposal's #8D929B is 3.9:1 on a hovered row.)
    #[serde(with = "hex")]
    pub text_muted: Color,
    /// Disabled text.
    #[serde(with = "hex")]
    pub text_disabled: Color,

    // --- The accent ---
    /// The one accent: the main action, selection, the brand mark.
    #[serde(with = "hex")]
    pub accent: Color,
    /// A hovered accent button.
    #[serde(with = "hex")]
    pub accent_hover: Color,
    /// Text on an accent fill.
    #[serde(with = "hex")]
    pub accent_text: Color,
    /// The other label for a tinted accent button, taken when it reads better (Stop).
    #[serde(with = "hex")]
    pub accent_text_alt: Color,
    /// The accent as text or an icon on a dark surface.
    #[serde(with = "hex")]
    pub accent_fg: Color,
    /// A selected row.
    #[serde(with = "hex")]
    pub selection: Color,
    /// A selected row's text.
    #[serde(with = "hex")]
    pub selection_text: Color,
    /// The current tab of a dock.
    #[serde(with = "hex")]
    pub tab_active: Color,
    /// The current tab's text.
    #[serde(with = "hex")]
    pub tab_active_text: Color,
    /// The focus ring.
    #[serde(with = "hex")]
    pub focus: Color,
    /// Around a value changed while the game plays.
    #[serde(with = "hex")]
    pub changed: Color,
    /// The running node picked in the game view.
    #[serde(with = "hex")]
    pub picked: Color,

    // --- States ---
    /// The Play button's green until v0.4; Play now takes the accent
    /// (one main action, in the colour the user picked). Kept for theme
    /// files that set it.
    #[serde(with = "hex")]
    pub play: Color,
    /// The Stop button.
    #[serde(with = "hex")]
    pub stop: Color,
    /// The status bar and strips while playing (unused since the quiet
    /// Play of D7.6; kept for theme files that set it).
    #[serde(with = "hex")]
    pub playing_bar: Color,
    /// The thin frame around the running game and the "Playing" dot.
    #[serde(with = "hex")]
    pub playing_frame: Color,
    /// The "Playing · 60 fps" words and the inspector's "Live".
    #[serde(with = "hex")]
    pub playing_text: Color,
    /// Warnings, as text.
    #[serde(with = "hex")]
    pub warning: Color,
    /// Errors, as text. (The proposal's #F05A4E is 4.2:1 in a dialog.)
    #[serde(with = "hex")]
    pub error: Color,
    /// "It worked", as text.
    #[serde(with = "hex")]
    pub success: Color,

    // --- Node kinds and axes ---
    /// Nodes that draw (sprites, shapes, text).
    #[serde(with = "hex")]
    pub kind_visual: Color,
    /// Bodies, areas and collision shapes.
    #[serde(with = "hex")]
    pub kind_physics: Color,
    /// Tweens, paths, animation.
    #[serde(with = "hex")]
    pub kind_motion: Color,
    /// Plain nodes.
    #[serde(with = "hex")]
    pub kind_base: Color,
    /// The X axis.
    #[serde(with = "hex")]
    pub axis_x: Color,
    /// The Y axis.
    #[serde(with = "hex")]
    pub axis_y: Color,

    // --- Files, in the Project tab ---
    /// A folder's icon.
    #[serde(with = "hex")]
    pub file_folder: Color,
    /// A scene's icon (`.escene`).
    #[serde(with = "hex")]
    pub file_scene: Color,
    /// A script's icon (`.luau`).
    #[serde(with = "hex")]
    pub file_script: Color,
    /// An image's icon (`.png`).
    #[serde(with = "hex")]
    pub file_image: Color,
    /// A sound's icon (`.wav`, `.ogg`), and the sound player's bar.
    #[serde(with = "hex")]
    pub file_audio: Color,
    /// A sprite sheet's icon (`.esprites`).
    #[serde(with = "hex")]
    pub file_sprites: Color,
    /// A tile set's icon (`.etileset`).
    #[serde(with = "hex")]
    pub file_tiles: Color,
    /// A shader's icon (`.eshader`).
    #[serde(with = "hex")]
    pub file_shader: Color,
    /// `game.eproject`'s icon.
    #[serde(with = "hex")]
    pub file_project: Color,
    /// Other RON files' icon (`actions.ron`).
    #[serde(with = "hex")]
    pub file_data: Color,
    /// Any other file's icon (a font).
    #[serde(with = "hex")]
    pub file_other: Color,

    // --- Over the scene view (D7.5b) ---
    /// The selection's shape handles: a size corner, a radius.
    #[serde(with = "hex")]
    pub gizmo_shape: Color,
    /// The points of a path or an occluder, their line, a camera's limits.
    #[serde(with = "hex")]
    pub gizmo_point: Color,
    /// The outline of the other nodes of a multi-selection.
    #[serde(with = "hex")]
    pub gizmo_multi: Color,
    /// A collision shape's outline (distinct from the selection's orange).
    #[serde(with = "hex")]
    pub collision: Color,
    /// An occluder's polygon.
    #[serde(with = "hex")]
    pub occluder: Color,

    // --- The bottom dock (D7.3) ---
    /// The Profiler's series: scripts, physics, process, UI, drawing,
    /// and the rest of a frame.
    #[serde(with = "hex")]
    pub profile_scripts: Color,
    #[serde(with = "hex")]
    pub profile_physics: Color,
    #[serde(with = "hex")]
    pub profile_process: Color,
    #[serde(with = "hex")]
    pub profile_ui: Color,
    #[serde(with = "hex")]
    pub profile_draw: Color,
    #[serde(with = "hex")]
    pub profile_other: Color,
    /// A value the console printed back.
    #[serde(with = "hex")]
    pub console_value: Color,

    // --- The logo (D7.6) ---
    /// The flame's layers, each its deepest colour (a layer's top is the
    /// next one's): outer, middle and core, and the glow under them.
    #[serde(with = "hex")]
    pub flame_outer: Color,
    #[serde(with = "hex")]
    pub flame_mid: Color,
    #[serde(with = "hex")]
    pub flame_core: Color,
    #[serde(with = "hex")]
    pub flame_glow: Color,
    // --- Dialogs (D7.7) ---
    /// A dialog's page and the alert.
    #[serde(with = "hex")]
    pub dialog: Color,
    /// A settings dialog's page list, at its left.
    #[serde(with = "hex")]
    pub dialog_nav: Color,
    /// A dialog's footer, and the cards of rows on its page.
    #[serde(with = "hex")]
    pub card: Color,
    /// A dialog's edge.
    #[serde(with = "hex")]
    pub dialog_border: Color,
    /// A button that throws work away (Don't save): its fill and its
    /// edge; its text is `error`.
    #[serde(with = "hex")]
    pub danger_bg: Color,
    #[serde(with = "hex")]
    pub danger_border: Color,
    /// A key drawn as a keycap: its face and its edge.
    #[serde(with = "hex")]
    pub keycap: Color,
    #[serde(with = "hex")]
    pub keycap_border: Color,
    /// A switch's knob, and its track while off.
    #[serde(with = "hex")]
    pub knob: Color,
    #[serde(with = "hex")]
    pub switch_off: Color,
    /// The little window pictures of Project Settings: the canvas, and
    /// what a window of another shape shows more of.
    #[serde(with = "hex")]
    pub picture_canvas: Color,
    #[serde(with = "hex")]
    pub picture_more: Color,

    // --- Corners ---
    /// Corners of fields and buttons, in pixels.
    pub radius_field: f32,
    /// Corners of dock tabs.
    pub radius_tab: f32,
    /// Corners of tooltips.
    pub radius_tooltip: f32,
    /// Corners of floating panels: popups, menus, dialogs.
    pub radius_popup: f32,
}

impl EditorTheme {
    /// The approved look: neutral dark greys and an ember orange accent.
    pub fn ember_dark() -> Self {
        Self {
            // Surfaces, darkest to lightest
            scene_view: rgb(0x0F, 0x10, 0x12),
            window: rgb(0x12, 0x13, 0x15),
            chrome: rgb(0x14, 0x15, 0x18),
            dock: rgb(0x17, 0x18, 0x1B),
            top_bar: rgb(0x17, 0x18, 0x1B),
            status_bar: rgb(0x17, 0x18, 0x1B),
            field: rgb(0x1A, 0x1B, 0x1F),
            field_border: rgb(0x2B, 0x2D, 0x33),
            line: rgb(0x26, 0x28, 0x2D),
            raised: rgb(0x2A, 0x2C, 0x31),
            raised_border: rgb(0x3A, 0x3D, 0x44),
            button: rgb(0x2A, 0x2C, 0x32),
            button_hover: rgb(0x33, 0x35, 0x3B),
            button_pressed: rgb(0x23, 0x24, 0x28),
            scrollbar: rgb(0x4A, 0x4D, 0x55),
            overlay: rgba(0x06, 0x07, 0x09, 0x9E),
            shadow: rgba(0x00, 0x00, 0x00, 0x66),

            // Text
            text_strong: rgb(0xF1, 0xF2, 0xF4),
            text: rgb(0xD5, 0xD8, 0xDE),
            text_secondary: rgb(0xA9, 0xAD, 0xB6),
            text_muted: rgb(0x99, 0x9E, 0xA7),
            text_disabled: rgb(0x55, 0x58, 0x5F),

            // The accent
            accent: rgb(0xF2, 0x8C, 0x38),
            accent_hover: rgb(0xF5, 0xA1, 0x5A),
            accent_text: rgb(0x1A, 0x12, 0x08),
            accent_text_alt: rgb(0xFF, 0xFF, 0xFF),
            accent_fg: rgb(0xF5, 0xA1, 0x5A),
            selection: rgb(0x3A, 0x2A, 0x1C),
            selection_text: rgb(0xFF, 0xE2, 0xC4),
            tab_active: rgb(0x2A, 0x25, 0x20),
            tab_active_text: rgb(0xFF, 0xD3, 0xA8),
            focus: rgb(0xF2, 0x8C, 0x38),
            changed: rgb(0x6B, 0x4A, 0x2A),
            picked: rgb(0xF2, 0xC1, 0x4E),

            // States
            // White reads at 4.9:1 on it (the proposal's #2E9E5B: 3.4:1).
            play: rgb(0x23, 0x80, 0x49),
            stop: rgb(0xC2, 0x44, 0x3C),
            playing_bar: rgb(0x1D, 0x5A, 0x38),
            playing_frame: rgb(0x2E, 0x9E, 0x5B),
            playing_text: rgb(0x8F, 0xE0, 0xAE),
            warning: rgb(0xE8, 0xB0, 0x4E),
            error: rgb(0xF8, 0x62, 0x56),
            success: rgb(0x5B, 0xC0, 0x7A),

            // Node kinds and axes
            kind_visual: rgb(0xE9, 0xA6, 0x6B),
            kind_physics: rgb(0x6C, 0xC4, 0xA8),
            kind_motion: rgb(0xB9, 0xA3, 0xE8),
            kind_base: rgb(0xA8, 0xAD, 0xB8),
            axis_x: rgb(0xF0, 0x5A, 0x4E),
            axis_y: rgb(0x5B, 0xC0, 0x7A),

            // Files, in the Project tab
            file_folder: rgb(0xC9, 0xA2, 0x6B),
            file_scene: rgb(0xF2, 0xA6, 0x5A),
            file_script: rgb(0x7F, 0xB3, 0xF5),
            file_image: rgb(0x6C, 0xC4, 0xA8),
            file_audio: rgb(0xC7, 0x9B, 0xF2),
            file_sprites: rgb(0x5F, 0xC7, 0xC9),
            file_tiles: rgb(0xE8, 0xC2, 0x5A),
            file_shader: rgb(0xE8, 0x8B, 0xB8),
            file_project: rgb(0xF2, 0x8C, 0x38),
            file_data: rgb(0x9A, 0xA0, 0xAA),
            file_other: rgb(0xA8, 0xAD, 0xB8),

            // Over the scene view: a warm white and a light amber for
            // handles, the physics teal for collision shapes, the motion
            // lilac for occluders.
            gizmo_shape: rgb(0xF1, 0xE6, 0xD8),
            gizmo_point: rgb(0xFF, 0xC4, 0x8A),
            gizmo_multi: rgba(0xF2, 0x8C, 0x38, 0x8C),
            collision: rgba(0x6C, 0xC4, 0xA8, 0xCC),
            occluder: rgba(0xB9, 0xA3, 0xE8, 0x8C),

            // The bottom dock
            profile_scripts: rgb(0xF2, 0x8C, 0x38),
            profile_physics: rgb(0x6C, 0xC4, 0xA8),
            profile_process: rgb(0x7D, 0xA9, 0xE8),
            profile_ui: rgb(0xE8, 0xC2, 0x5A),
            profile_draw: rgb(0xB9, 0xA3, 0xE8),
            profile_other: rgba(0x8C, 0x91, 0x9A, 0xB3),
            console_value: rgb(0x9E, 0xD1, 0xFA),

            // The logo
            flame_outer: rgb(0xD9, 0x48, 0x1F),
            flame_mid: rgb(0xF2, 0x8C, 0x38),
            flame_core: rgb(0xFF, 0xC7, 0x5A),
            flame_glow: rgba(0xF2, 0x8C, 0x38, 0x8C),
            // Dialogs
            dialog: rgb(0x1F, 0x20, 0x24),
            dialog_nav: rgb(0x18, 0x19, 0x1C),
            card: rgb(0x1B, 0x1C, 0x20),
            dialog_border: rgb(0x34, 0x36, 0x3C),
            danger_bg: rgb(0x2A, 0x1E, 0x1D),
            danger_border: rgb(0x4A, 0x2B, 0x29),
            keycap: rgb(0x26, 0x28, 0x2D),
            keycap_border: rgb(0x34, 0x36, 0x3C),
            knob: rgb(0xFF, 0xFF, 0xFF),
            switch_off: rgb(0x3A, 0x3D, 0x44),
            picture_canvas: rgb(0x5B, 0x4F, 0x7A),
            picture_more: rgb(0x3F, 0x36, 0x56),

            // Corners
            radius_field: 6.0,
            radius_tab: 7.0,
            radius_tooltip: 8.0,
            radius_popup: 10.0,
        }
    }

    /// The light look: warm off-white surfaces, dark text and the same
    /// ember accent, its text darkened to read on light grey.
    pub fn ember_light() -> Self {
        Self {
            scene_view: rgb(0xDD, 0xD9, 0xD3),
            window: rgb(0xF4, 0xF2, 0xEF),
            chrome: rgb(0xEC, 0xE9, 0xE4),
            dock: rgb(0xE8, 0xE5, 0xE0),
            top_bar: rgb(0xE8, 0xE5, 0xE0),
            status_bar: rgb(0xE8, 0xE5, 0xE0),
            field: rgb(0xFB, 0xFA, 0xF8),
            field_border: rgb(0xC4, 0xBE, 0xB6),
            line: rgb(0xD6, 0xD1, 0xCA),
            raised: rgb(0xFF, 0xFF, 0xFF),
            raised_border: rgb(0xC4, 0xBE, 0xB6),
            button: rgb(0xF7, 0xF5, 0xF2),
            button_hover: rgb(0xE2, 0xDE, 0xD8),
            button_pressed: rgb(0xD6, 0xD1, 0xCA),
            scrollbar: rgb(0xB5, 0xAF, 0xA6),
            overlay: rgba(0x1A, 0x1B, 0x1F, 0x66),
            shadow: rgba(0x00, 0x00, 0x00, 0x1F),

            text_strong: rgb(0x17, 0x18, 0x1B),
            text: rgb(0x2A, 0x2C, 0x31),
            text_secondary: rgb(0x45, 0x48, 0x50),
            text_muted: rgb(0x51, 0x55, 0x5D),
            text_disabled: rgb(0xA0, 0x9A, 0x92),

            accent: rgb(0xF2, 0x8C, 0x38),
            accent_hover: rgb(0xF5, 0xA1, 0x5A),
            accent_text: rgb(0x1A, 0x12, 0x08),
            accent_text_alt: rgb(0xFF, 0xFF, 0xFF),
            accent_fg: rgb(0x87, 0x3E, 0x08),
            selection: rgb(0xF6, 0xD9, 0xBD),
            selection_text: rgb(0x4A, 0x25, 0x08),
            tab_active: rgb(0xF3, 0xDC, 0xC5),
            tab_active_text: rgb(0x6B, 0x35, 0x10),
            focus: rgb(0xF2, 0x8C, 0x38),
            changed: rgb(0xE3, 0xB9, 0x8F),
            picked: rgb(0x7A, 0x4F, 0x00),

            // White reads at 4.9:1 on it (D7.6).
            play: rgb(0x23, 0x80, 0x49),
            stop: rgb(0xC2, 0x44, 0x3C),
            playing_bar: rgb(0xBF, 0xE3, 0xCC),
            playing_frame: rgb(0x2E, 0x9E, 0x5B),
            playing_text: rgb(0x1A, 0x6B, 0x3A),
            warning: rgb(0x7A, 0x4F, 0x00),
            error: rgb(0xA1, 0x20, 0x1A),
            success: rgb(0x0F, 0x5E, 0x2B),

            kind_visual: rgb(0xB0, 0x60, 0x1E),
            kind_physics: rgb(0x23, 0x87, 0x6B),
            kind_motion: rgb(0x6B, 0x54, 0xB8),
            kind_base: rgb(0x6B, 0x70, 0x80),
            axis_x: rgb(0xD2, 0x38, 0x2C),
            axis_y: rgb(0x2E, 0x9E, 0x4F),

            file_folder: rgb(0x9A, 0x73, 0x38),
            file_scene: rgb(0xB0, 0x60, 0x1E),
            file_script: rgb(0x2F, 0x6F, 0xC0),
            file_image: rgb(0x23, 0x87, 0x6B),
            file_audio: rgb(0x7A, 0x4F, 0xB8),
            file_sprites: rgb(0x1E, 0x8A, 0x8C),
            file_tiles: rgb(0x9A, 0x72, 0x12),
            file_shader: rgb(0xB0, 0x45, 0x7A),
            file_project: rgb(0xC0, 0x60, 0x1A),
            file_data: rgb(0x6B, 0x70, 0x80),
            file_other: rgb(0x7A, 0x7F, 0x8C),

            gizmo_shape: rgb(0x5A, 0x3A, 0x1A),
            gizmo_point: rgb(0xC0, 0x60, 0x1A),
            gizmo_multi: rgba(0xF2, 0x8C, 0x38, 0x8C),
            collision: rgba(0x23, 0x87, 0x6B, 0xCC),
            occluder: rgba(0x6B, 0x54, 0xB8, 0x8C),

            profile_scripts: rgb(0xE0, 0x7A, 0x28),
            profile_physics: rgb(0x23, 0x87, 0x6B),
            profile_process: rgb(0x3D, 0x6F, 0xC0),
            profile_ui: rgb(0xB8, 0x8A, 0x1E),
            profile_draw: rgb(0x6B, 0x54, 0xB8),
            profile_other: rgba(0x6B, 0x70, 0x80, 0xB3),
            console_value: rgb(0x1F, 0x5F, 0x9E),

            flame_outer: rgb(0xD9, 0x48, 0x1F),
            flame_mid: rgb(0xF2, 0x8C, 0x38),
            flame_core: rgb(0xFF, 0xC7, 0x5A),
            flame_glow: rgba(0xF2, 0x8C, 0x38, 0x59),

            dialog: rgb(0xFB, 0xFA, 0xF8),
            dialog_nav: rgb(0xEF, 0xEC, 0xE8),
            card: rgb(0xFF, 0xFF, 0xFF),
            dialog_border: rgb(0xC4, 0xBE, 0xB6),
            danger_bg: rgb(0xFB, 0xE9, 0xE7),
            danger_border: rgb(0xE8, 0xB4, 0xAE),
            keycap: rgb(0xF4, 0xF2, 0xEF),
            keycap_border: rgb(0xC4, 0xBE, 0xB6),
            knob: rgb(0xFF, 0xFF, 0xFF),
            switch_off: rgb(0xB5, 0xAF, 0xA6),
            picture_canvas: rgb(0x8F, 0x7F, 0xBF),
            picture_more: rgb(0xCF, 0xC6, 0xE6),

            radius_field: 6.0,
            radius_tab: 7.0,
            radius_tooltip: 8.0,
            radius_popup: 10.0,
        }
    }

    /// A preset by its name in a theme file's `"extends"`.
    /// The accent `choice`'s preset draws with (Ember Dark's for a
    /// theme file).
    pub fn preset_accent(choice: crate::prefs::ThemeChoice) -> Color {
        match choice {
            crate::prefs::ThemeChoice::EmberLight => Self::ember_light().accent,
            _ => Self::ember_dark().accent,
        }
    }

    pub fn preset(name: &str) -> Option<Self> {
        match name {
            "ember-dark" => Some(Self::ember_dark()),
            "ember-light" => Some(Self::ember_light()),
            _ => None,
        }
    }

    /// This theme with `accent` as its accent: the main buttons, the
    /// focus, selected rows and tabs follow, each kept readable (the
    /// text on the accent black or white, the accent as text and the
    /// selection's text moved toward the strongest text).
    pub fn with_accent(&self, accent: Color) -> Self {
        let mut t = self.clone();
        if accent == self.accent {
            return t;
        }
        let white = rgb(0xFF, 0xFF, 0xFF);
        let black = rgb(0x00, 0x00, 0x00);
        t.accent = accent;
        t.focus = accent;
        t.accent_hover = mix(accent, white, 0.18);
        t.accent_text = if ember_ui::contrast(black, accent) >= ember_ui::contrast(white, accent) {
            mix(accent, black, 0.88)
        } else {
            white
        };
        // Selected rows and tabs: the accent over the dock; their text
        // the accent toward the strongest text, until it reads.
        t.selection = mix(self.dock, accent, 0.24);
        t.tab_active = mix(self.dock, accent, 0.14);
        let readable = |on: Color, start: f32| {
            let mut k = start;
            let mut c = mix(accent, self.text_strong, k);
            while ember_ui::contrast(c, on) < 4.5 && k < 1.0 {
                k = (k + 0.1).min(1.0);
                c = mix(accent, self.text_strong, k);
            }
            c
        };
        t.selection_text = readable(t.selection, 0.6);
        t.tab_active_text = readable(t.tab_active, 0.5);
        // As text it must read on the lightest and darkest surfaces.
        let mut k = 0.0;
        loop {
            let c = mix(accent, self.text_strong, k);
            let worst = [
                self.dock,
                self.button_hover,
                self.button_pressed,
                self.raised,
            ]
            .into_iter()
            .map(|s| ember_ui::contrast(c, s))
            .fold(f32::MAX, f32::min);
            if worst >= 4.5 || k >= 1.0 {
                t.accent_fg = c;
                break;
            }
            k = (k + 0.1).min(1.0);
        }
        t.gizmo_multi = Color::new(accent.r, accent.g, accent.b, self.gizmo_multi.a);
        // In 8 bits a channel, as a theme file writes them.
        for c in [
            &mut t.accent,
            &mut t.focus,
            &mut t.accent_hover,
            &mut t.accent_text,
            &mut t.selection,
            &mut t.tab_active,
            &mut t.selection_text,
            &mut t.tab_active_text,
            &mut t.accent_fg,
            &mut t.gizmo_multi,
        ] {
            *c = hex::parse(&hex::format(*c)).unwrap_or(*c);
        }
        t
    }

    /// Every token, in the order a theme file lists them.
    pub const TOKENS: &[&str] = &[
        "scene_view",
        "window",
        "chrome",
        "dock",
        "top_bar",
        "status_bar",
        "field",
        "field_border",
        "line",
        "raised",
        "raised_border",
        "button",
        "button_hover",
        "button_pressed",
        "scrollbar",
        "overlay",
        "shadow",
        "text_strong",
        "text",
        "text_secondary",
        "text_muted",
        "text_disabled",
        "accent",
        "accent_hover",
        "accent_text",
        "accent_text_alt",
        "accent_fg",
        "selection",
        "selection_text",
        "tab_active",
        "tab_active_text",
        "focus",
        "changed",
        "picked",
        "play",
        "stop",
        "playing_bar",
        "playing_frame",
        "playing_text",
        "warning",
        "error",
        "success",
        "kind_visual",
        "kind_physics",
        "kind_motion",
        "kind_base",
        "axis_x",
        "axis_y",
        "file_folder",
        "file_scene",
        "file_script",
        "file_image",
        "file_audio",
        "file_sprites",
        "file_tiles",
        "file_shader",
        "file_project",
        "file_data",
        "file_other",
        "gizmo_shape",
        "gizmo_point",
        "gizmo_multi",
        "collision",
        "occluder",
        "profile_scripts",
        "profile_physics",
        "profile_process",
        "profile_ui",
        "profile_draw",
        "profile_other",
        "console_value",
        "flame_outer",
        "flame_mid",
        "flame_core",
        "flame_glow",
        "dialog",
        "dialog_nav",
        "card",
        "dialog_border",
        "danger_bg",
        "danger_border",
        "keycap",
        "keycap_border",
        "knob",
        "switch_off",
        "picture_canvas",
        "picture_more",
        "radius_field",
        "radius_tab",
        "radius_tooltip",
        "radius_popup",
    ];

    /// This theme with the tokens of `json` (an object) laid over it.
    /// Each problem (not an object, an unknown token, a value that is not
    /// a colour or a number) is described in the list and changes
    /// nothing; the rest still apply.
    pub fn with_overrides(&self, json: &str) -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        let overrides = match serde_json::from_str::<serde_json::Value>(json) {
            Ok(serde_json::Value::Object(map)) => map,
            Ok(_) => return (self.clone(), vec!["a theme file is one JSON object".into()]),
            Err(e) => return (self.clone(), vec![format!("not JSON: {e}")]),
        };
        let mut current = match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(map)) => map,
            _ => return (self.clone(), vec!["the theme could not be written".into()]),
        };
        for (key, value) in overrides {
            if !current.contains_key(&key) {
                problems.push(format!("{key}: no such token"));
                continue;
            }
            let mut tried = current.clone();
            tried.insert(key.clone(), value.clone());
            match serde_json::from_value::<Self>(serde_json::Value::Object(tried)) {
                Ok(_) => {
                    current.insert(key, value);
                }
                Err(e) => problems.push(format!("{key}: {e}")),
            }
        }
        let theme = serde_json::from_value(serde_json::Value::Object(current))
            .unwrap_or_else(|_| self.clone());
        (theme, problems)
    }

    /// The accent at `alpha`: a highlight over a picture or a terminal.
    pub fn accent_alpha(&self, alpha: f32) -> Color {
        Color::new(self.accent.r, self.accent.g, self.accent.b, alpha)
    }

    /// The ember-ui theme for these colours: `Theme::dark` made compact,
    /// neutral and rounded, keeping still when the editor asks for less
    /// motion ([`set_reduce_motion`]).
    pub fn ui_theme(&self) -> Theme {
        self.ui_theme_with(reduce_motion())
    }

    /// [`ui_theme`](Self::ui_theme) with `reduce_motion` given.
    pub fn ui_theme_with(&self, reduce_motion: bool) -> Theme {
        let mut t = Theme::dark();
        t.font_size = 13.0;
        t.font_size_large = 15.0;
        t.font_size_small = 11.0;
        t.button_padding = Vec2::new(10.0, 5.0);
        t.text = self.text;
        t.text_dim = self.text_muted;
        t.panel_bg = self.dock;
        t.panel_border = self.raised_border;
        t.button_bg_normal = self.button;
        t.button_bg_hover = self.button_hover;
        t.button_bg_pressed = self.button_pressed;
        t.button_bg_disabled = self.button_pressed;
        t.button_text_normal = self.text;
        t.button_text_disabled = self.text_disabled;
        t.focus_border = self.focus;
        t.scrollbar = self.scrollbar;
        t.accent = self.accent;
        t.accent_hover = self.accent_hover;
        t.accent_text = self.accent_text;
        t.accent_text_alt = self.accent_text_alt;
        t.selection_bg = self.selection;
        t.selection_text = self.selection_text;
        t.tab_selected_bg = self.tab_active;
        t.tab_selected_text = self.tab_active_text;
        t.field_bg = self.field;
        t.field_border = self.field_border;
        t.shadow = self.shadow;
        t.corner_radius = self.radius_field;
        t.tab_radius = self.radius_tab;
        t.tooltip_radius = self.radius_tooltip;
        t.popup_radius = self.radius_popup;
        t.popup_bg = self.raised;
        t.popup_border = self.raised_border;
        t.separator = self.line;
        t.row_height = ROW_H;
        t.button_focus_ring = false;
        (t.font_strong, t.font_mono) = crate::font::ui_fonts();
        t.knob = self.knob;
        t.switch_off = self.switch_off;
        t.keycap_bg = self.keycap;
        t.keycap_border = self.keycap_border;
        // Controls (v0.4 controls round): a soft accent ring outside a
        // focused control, a border that lightens under the pointer, a
        // placeholder in the caption grey, an accent caret over an
        // accent-tinted selection.
        t.focus_ring = Color::new(self.focus.r, self.focus.g, self.focus.b, 0.5);
        t.field_border_hover = mix(self.field_border, self.text_muted, 0.4);
        t.text_placeholder = self.text_muted;
        t.text_selection = Color::new(self.accent.r, self.accent.g, self.accent.b, 0.32);
        t.caret = self.accent_fg;
        t.accent_fg = self.accent_fg;
        // The type scale's colours (`TextRole`).
        t.text_strong = self.text_strong;
        t.text_secondary = self.text_secondary;
        t.reduce_motion = reduce_motion;
        t
    }
}

impl Default for EditorTheme {
    fn default() -> Self {
        Self::ember_dark()
    }
}

/// Colours as hex strings in a theme file: `#RRGGBB`, or `#RRGGBBAA`
/// when not opaque (`#RGB` is read too).
mod hex {
    use ember_core::Color;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    fn byte(v: f32) -> u8 {
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    }

    pub fn format(c: Color) -> String {
        let (r, g, b, a) = (byte(c.r), byte(c.g), byte(c.b), byte(c.a));
        if a == 0xFF {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }

    pub fn parse(s: &str) -> Result<Color, String> {
        let digits = s
            .strip_prefix('#')
            .ok_or_else(|| format!("{s:?} is not a colour: write it as \"#RRGGBB\""))?;
        let wide: String = match digits.len() {
            3 => digits.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => digits.to_string(),
            _ => return Err(format!("{s:?} is not a colour: write it as \"#RRGGBB\"")),
        };
        let mut v = [255u8; 4];
        for (i, slot) in v.iter_mut().enumerate().take(wide.len() / 2) {
            *slot = wide
                .get(i * 2..i * 2 + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("{s:?} is not a colour: write it as \"#RRGGBB\""))?;
        }
        Ok(super::rgba(v[0], v[1], v[2], v[3]))
    }

    pub fn serialize<S: Serializer>(c: &Color, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format(*c))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
        let s = String::deserialize(d)?;
        parse(&s).map_err(D::Error::custom)
    }
}

/// `c` as `#RRGGBB`, or `#RRGGBBAA` when not opaque (the inspector's
/// colour field, v0.4 D7.5).
pub fn hex_text(c: Color) -> String {
    hex::format(c)
}

/// A colour typed as `#RGB`, `#RRGGBB` or `#RRGGBBAA` (the `#` may be
/// left out).
pub fn parse_hex(text: &str) -> Result<Color, String> {
    let t = text.trim();
    if t.starts_with('#') {
        hex::parse(t)
    } else {
        hex::parse(&format!("#{t}"))
    }
}

/// The palette the editor draws with now.
static PALETTE: RwLock<Option<Arc<EditorTheme>>> = RwLock::new(None);

/// The current palette ([`EditorTheme::ember_dark`] until
/// [`set_palette`]). Cheap: a shared pointer.
pub fn palette() -> Arc<EditorTheme> {
    let read = PALETTE.read().unwrap_or_else(|e| e.into_inner());
    match read.as_ref() {
        Some(p) => p.clone(),
        None => {
            drop(read);
            let mut write = PALETTE.write().unwrap_or_else(|e| e.into_inner());
            write
                .get_or_insert_with(|| Arc::new(EditorTheme::ember_dark()))
                .clone()
        }
    }
}

/// Draw with `theme` from now on. Panels built before keep the colours
/// they were given until they are built again.
pub fn set_palette(theme: EditorTheme) {
    *PALETTE.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(theme));
}

/// `appearance.reduce_motion`, as the controls see it.
static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

/// Whether the controls keep still ([`set_reduce_motion`]).
pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

/// Fewer moving things from now on (Editor Settings › Reduce motion):
/// every ember-ui theme made after this has `reduce_motion` set, so a
/// switch's knob and a caret keep still.
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.store(on, Ordering::Relaxed);
}

/// The editor's ember-ui theme, from the current palette.
pub fn theme() -> Theme {
    palette().ui_theme()
}

/// The current accent at `alpha`.
pub fn accent_alpha(alpha: f32) -> Color {
    palette().accent_alpha(alpha)
}

/// `a` moved toward `b` by `t` (0 keeps `a`, 1 is `b`), alpha too: a
/// hovered handle is its colour toward the strongest text.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Color::new(
        lerp(a.r, b.r),
        lerp(a.g, b.g),
        lerp(a.b, b.b),
        lerp(a.a, b.a),
    )
}

/// A floating panel on the raised surface: a dropdown, a menu, a dialog,
/// a sheet. Rounded, over a soft shadow.
pub fn popup() -> Panel {
    let p = palette();
    Panel::new()
        .with_background(p.raised)
        .with_border(1.0, Some(p.raised_border))
        .floating()
}

/// A 1 px line in a box (vertical in an `HBox`, horizontal in a `VBox`).
pub fn separator(tree: &mut NodeTree, parent: NodeId, vertical: bool) -> NodeId {
    let size = if vertical {
        Vec2::new(1.0, 0.0)
    } else {
        Vec2::new(0.0, 1.0)
    };
    add(
        tree,
        parent,
        Panel::new()
            .with_background(palette().line)
            .with_min_size(size),
    )
}

/// An empty, growing gap in a box: what follows it goes to the far end.
pub fn spacer(tree: &mut NodeTree, parent: NodeId) -> NodeId {
    add(tree, parent, Panel::transparent().expanding())
}

/// A small, dim caption ("PROPERTIES"), in SemiBold (D7.6).
pub fn caption(text: &str) -> Label {
    let t = theme();
    Label::new(text.to_uppercase())
        .with_font(FontRole::Strong)
        .with_size(t.font_size_small)
        .with_color(t.text_dim)
}

/// The shortcut text for `key` with the platform's command key
/// ("⌘S" on macOS, "Ctrl+S" elsewhere).
pub fn command_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// [`command_key`] with Shift.
pub fn shift_command_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⇧⌘{key}")
    } else {
        format!("Ctrl+Shift+{key}")
    }
}

/// The shortcut text for `key` with Option / Alt ("⌥↑" on macOS,
/// "Alt+↑" elsewhere).
pub fn alt_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌥{key}")
    } else {
        format!("Alt+{key}")
    }
}

/// [`command_key`] with Option (Alt off macOS): "⌥⌘B". The editor's
/// font has a ⌥ since v0.4 D7.5.
pub fn alt_command_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌥⌘{key}")
    } else {
        format!("Ctrl+Alt+{key}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spacing_scale_grows_on_a_four_pixel_grid() {
        let scale = space::SCALE;
        assert!(scale.windows(2).all(|w| w[0] < w[1]), "{scale:?}");
        assert!(scale[1..].iter().all(|v| v % 4.0 == 0.0), "{scale:?}");
        for named in [
            space::PANEL_PAD,
            space::SECTION_GAP,
            space::ROW_GAP,
            space::LABEL_GAP,
            space::INLINE_GAP,
            space::STACK_GAP,
            space::DIALOG_PAD,
            space::ICON,
            space::STRIP_PAD,
        ] {
            assert!(scale.contains(&named), "{named} is a step of the scale");
        }
        assert_eq!(CONTROL_H % 4.0, 0.0);
        assert_eq!(ROW_H % 4.0, 0.0);
    }

    fn check(texts: &[(&str, Color)], surfaces: &[(&str, Color)]) {
        let mut low = Vec::new();
        for (tn, t) in texts {
            for (sn, s) in surfaces {
                let c = ember_ui::contrast(*t, *s);
                if c < 4.5 {
                    low.push(format!("{tn} on {sn}: {c:.2}"));
                }
            }
        }
        assert!(low.is_empty(), "under 4.5:1: {low:?}");
    }

    /// Where the editor draws text: every surface a label, a field or a
    /// row can sit on.
    fn surfaces(p: &EditorTheme) -> Vec<(&'static str, Color)> {
        vec![
            ("scene view", p.scene_view),
            ("window", p.window),
            ("chrome", p.chrome),
            ("dock", p.dock),
            ("top bar", p.top_bar),
            ("status bar", p.status_bar),
            ("field", p.field),
            ("raised", p.raised),
            ("button", p.button),
            ("hovered row", p.button_hover),
            ("pressed", p.button_pressed),
            ("selected row", p.selection),
            ("current tab", p.tab_active),
            ("dialog", p.dialog),
            ("dialog nav", p.dialog_nav),
            ("card", p.card),
            ("keycap", p.keycap),
        ]
    }

    /// Both presets.
    fn presets() -> [EditorTheme; 2] {
        [EditorTheme::ember_dark(), EditorTheme::ember_light()]
    }

    fn text_colours(p: &EditorTheme) -> Vec<(&'static str, Color)> {
        vec![
            ("text_strong", p.text_strong),
            ("text", p.text),
            ("text_secondary", p.text_secondary),
            ("text_muted", p.text_muted),
            ("accent_fg", p.accent_fg),
            ("selection_text", p.selection_text),
            ("tab_active_text", p.tab_active_text),
            ("warning", p.warning),
            ("picked", p.picked),
        ]
    }

    #[test]
    fn every_text_colour_reads_on_every_surface() {
        for p in presets() {
            check(&text_colours(&p), &surfaces(&p));
        }
    }

    #[test]
    fn errors_and_successes_read_where_they_are_shown() {
        // Labels in docks, strips and dialogs, not on hovered rows.
        for p in presets() {
            let all = surfaces(&p);
            let shown: Vec<_> = all
                .into_iter()
                .filter(|(n, _)| !matches!(*n, "hovered row" | "selected row" | "current tab"))
                .collect();
            check(&[("error", p.error), ("success", p.success)], &shown);
            // Don't save: the error colour on its own fill.
            check(&[("error", p.error)], &[("danger", p.danger_bg)]);
        }
    }

    #[test]
    fn every_offered_accent_reads_on_both_presets() {
        for base in presets() {
            for hex in ACCENTS {
                let accent = parse_hex(hex).unwrap();
                let p = base.with_accent(accent);
                assert_eq!(p.accent, accent);
                assert_eq!(p.focus, accent);
                check(
                    &[("accent_fg", p.accent_fg)],
                    &[
                        ("dock", p.dock),
                        ("hovered row", p.button_hover),
                        ("raised", p.raised),
                    ],
                );
                check(
                    &[("selection_text", p.selection_text)],
                    &[("selected row", p.selection)],
                );
                check(
                    &[("tab_active_text", p.tab_active_text)],
                    &[("current tab", p.tab_active)],
                );
                assert!(
                    ember_ui::contrast(p.accent_text, accent) >= 4.0,
                    "{hex}: label on the accent"
                );
            }
            // The preset's own accent changes nothing.
            assert_eq!(base.with_accent(base.accent), base);
        }
    }

    #[test]
    fn the_playing_bar_and_the_buttons_read() {
        let p = EditorTheme::ember_dark();
        check(
            &[("text_strong", p.text_strong), ("text", p.text)],
            &[("playing bar", p.playing_bar)],
        );
        check(
            &[("accent_text", p.accent_text)],
            &[("accent", p.accent), ("accent_hover", p.accent_hover)],
        );
        // Play and Stop are tinted accent buttons: each gets the label
        // that reads best, white on both (D7.6).
        let t = p.ui_theme();
        for tint in [p.play, p.stop] {
            check(&[("label", t.accent_text_on(tint))], &[("tint", tint)]);
            assert_eq!(t.accent_text_on(tint), Color::WHITE);
            assert!(ember_ui::contrast(Color::WHITE, tint) >= 4.5);
        }
        // The playing words read on the top bar and the docks.
        check(
            &[("playing_text", p.playing_text)],
            &[
                ("top bar", p.top_bar),
                ("dock", p.dock),
                ("button", p.button),
            ],
        );
    }

    #[test]
    fn the_theme_is_rounded_and_orange() {
        let t = EditorTheme::ember_dark().ui_theme();
        assert_eq!(t.corner_radius, 6.0);
        assert_eq!(t.tab_radius, 7.0);
        assert_eq!(t.tooltip_radius, 8.0);
        assert_eq!(t.popup_radius, 10.0);
        assert_eq!(t.accent, rgb(0xF2, 0x8C, 0x38));
        assert_eq!(t.focus_border, t.accent);
        assert_eq!(popup().radius(&theme()), 10.0);
    }

    #[test]
    fn the_controls_take_a_soft_accent_ring_and_reduce_motion() {
        let p = EditorTheme::ember_dark().with_accent(parse_hex("#4FB6A0").unwrap());
        let t = p.ui_theme_with(false);
        assert_eq!(
            (t.focus_ring.r, t.focus_ring.g, t.focus_ring.b),
            (p.focus.r, p.focus.g, p.focus.b)
        );
        assert!(t.focus_ring.a < 1.0, "see-through");
        assert_eq!(t.caret, p.accent_fg);
        assert_eq!(t.text_strong, p.text_strong);
        assert_eq!(t.text_secondary, p.text_secondary);
        assert_eq!(t.text_placeholder, p.text_muted);
        assert!(
            ember_ui::contrast(t.field_border_hover, p.field)
                > ember_ui::contrast(t.field_border, p.field)
        );
        assert!(!t.reduce_motion);
        assert!(p.ui_theme_with(true).reduce_motion);
    }

    #[test]
    fn a_theme_round_trips_through_json_with_hex_colours() {
        let p = EditorTheme::ember_dark();
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["accent"], "#F28C38");
        assert_eq!(json["overlay"], "#0607099E");
        assert_eq!(json["radius_popup"], 10.0);
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut tokens = EditorTheme::TOKENS.to_vec();
        tokens.sort_unstable();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, tokens, "TOKENS lists every field");
        let back: EditorTheme = serde_json::from_value(json).unwrap();
        // Hex keeps 8 bits a channel: the presets are written in it.
        assert_eq!(back, p);
    }

    #[test]
    fn missing_tokens_keep_the_preset_and_bad_ones_are_reported() {
        let p = EditorTheme::ember_dark();
        let (t, problems) = p.with_overrides(
            r##"{"accent": "#3B82F6", "dock": "#123", "text": "blue",
                "radius_field": 4, "nope": "#000000", "line": 7}"##,
        );
        assert_eq!(t.accent, rgb(0x3B, 0x82, 0xF6));
        assert_eq!(t.dock, rgb(0x11, 0x22, 0x33));
        assert_eq!(t.radius_field, 4.0);
        assert_eq!(t.text, p.text, "a bad value changes nothing");
        assert_eq!(t.line, p.line);
        assert_eq!(t.window, p.window, "missing tokens keep the preset");
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems.iter().any(|m| m.starts_with("text:")));
        assert!(problems.iter().any(|m| m.starts_with("nope:")));
        assert!(problems.iter().any(|m| m.starts_with("line:")));
        let (same, problems) = p.with_overrides("[1, 2]");
        assert_eq!(same, p);
        assert_eq!(problems.len(), 1);
        let (_, problems) = p.with_overrides("{not json");
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn hex_reads_short_long_and_alpha_forms() {
        assert_eq!(hex::parse("#fff").unwrap(), rgb(255, 255, 255));
        assert_eq!(hex::parse("#F28C38").unwrap(), rgb(0xF2, 0x8C, 0x38));
        assert_eq!(hex::parse("#00000080").unwrap().a, 128.0 / 255.0);
        for bad in ["F28C38", "#F28C3", "#GG0000", "", "#"] {
            assert!(hex::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(hex::format(rgba(0, 0, 0, 0x8C)), "#0000008C");
    }
}
