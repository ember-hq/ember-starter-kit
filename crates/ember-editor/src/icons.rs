//! The editor's icons (v0.4 D7.2): one sheet of thin white line icons,
//! built into the binary, and which icon is where.
//!
//! The SVG sources are `assets/icons/` (original, under the engine's
//! license); `make icons` (`cargo run -p xtask -- icons`) draws them into
//! `assets/icons@1x.png` (20 px cells) and `icons@2x.png` (40 px cells)
//! and writes `icons_table.rs` ([`Icon`]: each icon's cell, name and,
//! for a node class's icon, its [`NodeKind`]). So the editor needs no SVG
//! library. `cargo test -p xtask` fails while the sheets are stale.
//!
//! [`IconSheet::load`] picks the sheet for the window's pixel density
//! (`RenderingServer::pixel_density`): the 2× sheet on a high-DPI
//! window, the 1× one elsewhere (the editor's window is not high-DPI
//! today, so it draws the 1× sheet pixel for pixel). Either is sampled
//! with a linear filter, so an icon drawn smaller or larger than its
//! grid stays smooth. The art is white with its coverage in alpha, so a
//! tint is the colour it shows.

#[path = "icons_table.rs"]
mod table;

pub use table::{CELL, COLUMNS, Icon, ROWS};

use ember_core::math::Rect;
use ember_core::{Color, Image};
use ember_servers::{RenderingServer, TextureFilter, TextureId};
use ember_ui::IconImage;

const SHEET_1X: &[u8] = include_bytes!("../assets/icons@1x.png");
const SHEET_2X: &[u8] = include_bytes!("../assets/icons@2x.png");

/// What a node class is for, as the outline tints its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// Groups, places, sounds, layers and layout: no picture of its own.
    Base,
    /// Draws something: sprites, maps, text, lights, UI controls.
    Visual,
    /// Collides: bodies, areas, shapes.
    Physics,
    /// Moves something over time: tweens and paths.
    Motion,
}

impl NodeKind {
    /// Its icon colour in the outline and Add Node: the theme's
    /// `kind_*` token.
    pub fn color(self) -> Color {
        let p = crate::app::style::palette();
        match self {
            Self::Visual => p.kind_visual,
            Self::Physics => p.kind_physics,
            Self::Motion => p.kind_motion,
            Self::Base => p.kind_base,
        }
    }
}

/// The icon of a node class: its own for a built-in class, else
/// `Node2D` for a placed node and `Node` for others (a game's own
/// classes, scripts).
pub fn class_icon(class: &str, placed: bool) -> Icon {
    Icon::for_class(class).unwrap_or(if placed { Icon::Node2D } else { Icon::Node })
}

/// The icon sheet, loaded as a texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconSheet {
    pub texture: TextureId,
    /// Texture pixels per window unit: 1 or 2.
    pub scale: u32,
}

impl IconSheet {
    /// The sheet for a screen of `density` pixels per unit.
    pub fn scale_for(density: f32) -> u32 {
        if density > 1.0 { 2 } else { 1 }
    }

    /// Load the sheet that suits `gfx`'s screen. `None` (and a note) if
    /// it cannot be made: the buttons then show their text.
    pub fn load(gfx: &mut dyn RenderingServer) -> Option<Self> {
        let scale = Self::scale_for(gfx.pixel_density());
        let bytes = if scale == 2 { SHEET_2X } else { SHEET_1X };
        let made = decode(bytes)
            .and_then(|image| gfx.create_texture(&image).map_err(|e| format!("{e:?}")));
        match made {
            Ok(texture) => {
                gfx.set_texture_filter(texture, TextureFilter::Linear);
                Some(Self { texture, scale })
            }
            Err(e) => {
                eprintln!("ember-editor: icons@{scale}x.png: {e}; showing words instead");
                None
            }
        }
    }

    /// Where `icon` is in this sheet.
    pub fn image(&self, icon: Icon) -> IconImage {
        IconImage::new(self.texture, cell_rect(icon, self.scale))
    }
}

/// `icon`'s cell in the sheet at `scale`, in its pixels.
pub fn cell_rect(icon: Icon, scale: u32) -> Rect {
    let (col, row) = icon.cell();
    let side = (CELL * scale) as f32;
    Rect::new(col as f32 * side, row as f32 * side, side, side)
}

/// A sheet PNG (grey + alpha, as xtask writes it) as white RGBA.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    let decoder = png::Decoder::new(bytes);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::GrayscaleAlpha || info.bit_depth != png::BitDepth::Eight {
        return Err("not an 8-bit grey + alpha PNG".into());
    }
    let rgba = buf[..info.buffer_size()]
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|&[g, a]| [g, g, g, a])
        .collect();
    Image::from_rgba8(info.width, info.height, rgba).ok_or_else(|| "bad size".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sheets_hold_every_icon_in_their_cells() {
        for (bytes, scale) in [(SHEET_1X, 1), (SHEET_2X, 2)] {
            let image = decode(bytes).unwrap();
            assert_eq!(image.width(), COLUMNS * CELL * scale);
            assert_eq!(image.height(), ROWS * CELL * scale);
            for icon in Icon::ALL {
                let r = cell_rect(icon, scale);
                assert!(r.x + r.w <= image.width() as f32 && r.y + r.h <= image.height() as f32);
                // Something is drawn in it, and it is white.
                let (x0, y0, side) = (r.x as u32, r.y as u32, r.w as u32);
                let px = image.as_bytes();
                let mut ink = 0;
                for y in y0..y0 + side {
                    for x in x0..x0 + side {
                        let i = ((y * image.width() + x) * 4) as usize;
                        assert_eq!(&px[i..i + 3], &[255, 255, 255], "{icon:?}");
                        ink += px[i + 3] as u32;
                    }
                }
                assert!(ink > 0, "{icon:?} is empty");
            }
        }
    }

    #[test]
    fn the_density_picks_the_sheet() {
        assert_eq!(IconSheet::scale_for(1.0), 1);
        assert_eq!(IconSheet::scale_for(2.0), 2);
        assert_eq!(IconSheet::scale_for(1.5), 2);
        assert_eq!(IconSheet::scale_for(0.0), 1);
    }

    #[test]
    fn a_retina_screen_gets_the_2x_sheet_with_a_linear_filter() {
        let mut gfx = ember_servers::MockRenderer::new();
        gfx.pixel_density = 2.0;
        let sheet = IconSheet::load(&mut gfx).unwrap();
        assert_eq!(sheet.scale, 2);
        assert_eq!(sheet.image(Icon::Undo).cell.w, 40.0);
        assert!(gfx.calls().iter().any(|c| matches!(
            c,
            ember_servers::RecordedCall::SetTextureFilter(_, TextureFilter::Linear)
        )));
        let mut plain = ember_servers::MockRenderer::new();
        assert_eq!(IconSheet::load(&mut plain).unwrap().scale, 1);
    }

    #[test]
    fn every_class_the_editor_lists_has_its_own_icon_and_kind() {
        use ember_scene::ClassDbNodes;
        let mut classes = ember_core::ClassDB::new();
        ember_scene::register_builtin(&mut classes);
        ember_ui::register_classes(&mut classes);
        let nodes: Vec<_> = classes
            .names()
            .into_iter()
            .filter(|n| classes.instantiate_node(n).is_some())
            .collect();
        assert!(nodes.len() >= 36, "{nodes:?}");
        for class in nodes {
            let icon = Icon::for_class(class)
                .unwrap_or_else(|| panic!("{class} has no icon in assets/icons/nodes"));
            assert!(icon.kind().is_some(), "{class}");
        }
        assert_eq!(
            Icon::for_class("Sprite").and_then(Icon::kind),
            Some(NodeKind::Visual)
        );
        assert_eq!(
            Icon::for_class("Area2D").and_then(Icon::kind),
            Some(NodeKind::Physics)
        );
        assert_eq!(
            Icon::for_class("Tween").and_then(Icon::kind),
            Some(NodeKind::Motion)
        );
        assert_eq!(
            Icon::for_class("Node").and_then(Icon::kind),
            Some(NodeKind::Base)
        );
        assert_eq!(Icon::Undo.kind(), None);
        assert_eq!(class_icon("Walker", true), Icon::Node2D);
        assert_eq!(class_icon("Walker", false), Icon::Node);
    }
}
