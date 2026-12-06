use ember_core::Color;
/// A render component: the colour and visibility of an entity. A tint
/// only, not an image (for images, see `ember_scene::AnimatedSprite`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub color: Color,
    pub visible: bool,
}

impl Sprite {
    /// A new sprite of the given colour.
    pub fn new(color: Color) -> Self {
        Self {
            color,
            visible: true,
        }
    }

    /// A white sprite.
    pub fn white() -> Self {
        Self::new(Color::new(1.0, 1.0, 1.0, 1.0))
    }

    /// Hides the sprite.
    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Shows the sprite.
    pub fn show(&mut self) {
        self.visible = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sprite_new() {
        let color = Color::new(0.5, 0.8, 0.2, 1.0);
        let sprite = Sprite::new(color);
        assert_eq!(sprite.color, color);
        assert!(sprite.visible);
    }

    #[test]
    fn test_sprite_white() {
        let sprite = Sprite::white();
        assert_eq!(sprite.color, Color::new(1.0, 1.0, 1.0, 1.0));
        assert!(sprite.visible);
    }

    #[test]
    fn test_sprite_hide_show() {
        let mut sprite = Sprite::white();
        sprite.hide();
        assert!(!sprite.visible);
        sprite.show();
        assert!(sprite.visible);
    }
}
