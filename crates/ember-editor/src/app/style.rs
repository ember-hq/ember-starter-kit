//! The editor's look: a compact dark theme, the chrome colours, and a
//! few widget helpers shared by the panels.
//!
//! Sizes follow desktop tools: 13 px body text, 11 px captions, 24 px
//! rows. Colours are neutral greys (no blue cast) with one blue accent
//! for selection and focus, green for Play and red for Stop.

use super::add;
use ember_core::Color;
use ember_scene::{NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

/// The menu bar strip.
pub const MENU_BG: Color = rgb(0x17, 0x18, 0x1B);
/// The toolbar row, dock tab strips, the viewport header.
pub const CHROME_BG: Color = rgb(0x1E, 0x1F, 0x23);
/// Behind the scene in the preview.
pub const VIEWPORT_BG: Color = rgb(0x14, 0x15, 0x17);
/// Lines between areas.
pub const SEPARATOR: Color = rgb(0x33, 0x35, 0x3B);
/// Dropdowns and dialogs.
pub const POPUP_BG: Color = rgb(0x2A, 0x2C, 0x31);
pub const STATUS_BG: Color = rgb(0x1E, 0x1F, 0x23);
/// The status bar while playing.
pub const STATUS_PLAY_BG: Color = rgb(0x1D, 0x5A, 0x38);
pub const PLAY_GREEN: Color = rgb(0x2E, 0x9E, 0x5B);
pub const STOP_RED: Color = rgb(0xC2, 0x44, 0x3C);
/// The brand mark in the menu bar.
pub const BRAND: Color = rgb(0xF2, 0x8C, 0x38);
/// Behind a modal dialog.
/// Errors (a script's compile error).
pub const ERROR: Color = rgb(0xF0, 0x5A, 0x4E);
pub const OVERLAY: Color = Color::new(0.0, 0.0, 0.0, 0.55);

/// Row height of lists, menus and toolbar buttons.
pub const ROW_H: f32 = 24.0;

/// The editor theme: `Theme::dark` made compact and neutral.
pub fn theme() -> Theme {
    let mut t = Theme::dark();
    t.font_size = 13.0;
    t.font_size_large = 15.0;
    t.font_size_small = 11.0;
    t.button_padding = Vec2::new(10.0, 5.0);
    t.text = rgb(0xDF, 0xE1, 0xE5);
    t.text_dim = rgb(0x8D, 0x92, 0x9B);
    t.panel_bg = rgb(0x25, 0x27, 0x2B);
    t.panel_border = rgb(0x3A, 0x3C, 0x42);
    t.button_bg_normal = rgb(0x34, 0x37, 0x3D);
    t.button_bg_hover = rgb(0x3D, 0x40, 0x47);
    t.button_bg_pressed = rgb(0x2B, 0x2D, 0x32);
    t.button_bg_disabled = rgb(0x2B, 0x2D, 0x31);
    t.button_text_normal = rgb(0xDF, 0xE1, 0xE5);
    t.button_text_disabled = rgb(0x5E, 0x62, 0x6A);
    t.focus_border = rgb(0x3B, 0x82, 0xF6);
    t.scrollbar = rgb(0x4A, 0x4D, 0x55);
    t.accent = rgb(0x2F, 0x6F, 0xDB);
    t.accent_hover = rgb(0x3D, 0x7F, 0xEB);
    t.accent_text = rgb(0xFF, 0xFF, 0xFF);
    t.selection_bg = rgb(0x24, 0x4C, 0x82);
    t.field_bg = rgb(0x1B, 0x1C, 0x20);
    t.button_focus_ring = false;
    t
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
        Panel::new().with_background(SEPARATOR).with_min_size(size),
    )
}

/// An empty, growing gap in a box: what follows it goes to the far end.
pub fn spacer(tree: &mut NodeTree, parent: NodeId) -> NodeId {
    add(tree, parent, Panel::transparent().expanding())
}

/// A small, dim caption ("PROPERTIES").
pub fn caption(text: &str) -> Label {
    let t = theme();
    Label::new(text.to_uppercase())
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
