//! `Icon`: one cell of a texture (an icon sheet), tinted, at a size.
//!
//! The sheet's art is white with its coverage in alpha, so the tint is
//! the colour it shows. `ember-ui` knows nothing of a game's or the
//! editor's icon names: it takes a texture and the cell's rect
//! ([`IconImage`]); the owner of the sheet maps its names to cells.
//!
//! Not a scene class: a sheet's `TextureId` is made by code. A scene
//! shows a cell of a picture with [`Image`](crate::Image)'s region.

use crate::{Control, ControlBase, Measure, UiDrawContext};
use ember_core::Color;
use ember_core::math::Rect;
use ember_servers::TextureId;
use glam::Vec2;

/// The side of an icon next to text, in window units, unless set.
pub const ICON_SIZE: f32 = 16.0;
/// Room between an icon and the text after it.
pub const ICON_GAP: f32 = 6.0;

/// Where an icon's picture is: a texture and the cell in it, in the
/// texture's pixels. A 2× sheet's cell is twice the size it is drawn at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconImage {
    pub texture: TextureId,
    pub cell: Rect,
}

impl IconImage {
    pub fn new(texture: TextureId, cell: Rect) -> Self {
        Self { texture, cell }
    }

    /// The screen rect of a `size`-unit square centred on `centre`,
    /// snapped to whole units so its lines stay sharp.
    pub fn place(centre: Vec2, size: f32) -> Rect {
        let at = (centre - Vec2::splat(size / 2.0)).round();
        Rect::new(at.x, at.y, size, size)
    }

    /// Draw it as a `size`-unit square centred on `centre`, in `tint`.
    pub fn draw(&self, ui: &mut UiDrawContext, centre: Vec2, size: f32, tint: Color) {
        let dst = Self::place(centre, size);
        ui.render()
            .draw_sprite(self.texture, dst, Some(self.cell), tint);
    }
}

/// An icon on its own: a row's node kind, a state mark. Its desired size
/// is `size` square; it draws centred in its rect.
pub struct Icon {
    name: String,
    base: ControlBase,
    pub image: IconImage,
    /// The side it is drawn at, in window units.
    pub size: f32,
    /// Its colour (the art is white).
    pub tint: Color,
}

impl Icon {
    pub fn new(image: IconImage) -> Self {
        Self {
            name: "Icon".into(),
            base: ControlBase::new(),
            image,
            size: ICON_SIZE,
            tint: Color::WHITE,
        }
    }

    pub fn with_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn with_tint(mut self, tint: Color) -> Self {
        self.tint = tint;
        self
    }
}

impl Default for Icon {
    fn default() -> Self {
        Self::new(IconImage::new(
            TextureId::new(0),
            Rect::new(0.0, 0.0, 0.0, 0.0),
        ))
    }
}

crate::widgets::ui_object!(Icon, "Icon");

impl Control for Icon {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, _m: &Measure) -> Vec2 {
        Vec2::splat(self.size).max(self.min_size())
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let centre = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.image.draw(ui, centre, self.size, self.tint);
    }
}

crate::control_node!(Icon);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_placed_on_whole_units_around_the_centre() {
        assert_eq!(
            IconImage::place(Vec2::new(15.0, 15.0), 16.0),
            Rect::new(7.0, 7.0, 16.0, 16.0)
        );
        assert_eq!(
            IconImage::place(Vec2::new(10.3, 20.6), 20.0),
            Rect::new(0.0, 11.0, 20.0, 20.0)
        );
    }
}
