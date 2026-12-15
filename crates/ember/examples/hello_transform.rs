//! The transform hierarchy (ADR-064): a sun turns, a planet circles it,
//! a moon circles the planet. Each body draws at its own origin; the
//! tree places it. Escape quits.

use ember::prelude::*;

/// A filled square centred on its origin, with a label, spinning.
#[derive(Node)]
#[class_name = "Body"]
struct Body {
    name: String,
    #[transform]
    transform: Transform2D,
    size: f32,
    color: Color,
    spin: f32,
}

impl Body {
    fn new(name: &str, at: Vec2, size: f32, color: Color, spin: f32) -> Self {
        Self {
            name: name.into(),
            transform: Transform2D::at(at),
            size,
            color,
            spin,
        }
    }
}

impl Node for Body {
    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        self.transform.rotation += self.spin * dt;
        if ctx.input().keys_pressed.contains(&Key::Escape) {
            ctx.quit();
        }
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let h = self.size / 2.0;
        let r = ctx.render();
        r.draw_rect(Rect::new(-h, -h, self.size, self.size), self.color);
        r.draw_line(Vec2::ZERO, Vec2::new(h * 1.6, 0.0), 2.0, Color::WHITE);
        r.draw_text(&self.name, Vec2::new(-h, -h - 4.0), 16.0, Color::WHITE);
    }
}

/// Sun at the centre; planet 180 px out; moon 60 px from the planet.
/// The planet's scale of 0.75 shrinks the moon too.
fn build_scene<R: RenderingServer, A: AudioServer>(rendering: R, audio: A) -> SceneLoop<R, A> {
    let mut tree = NodeTree::with_root(Node2D::new().named("System").at(Vec2::new(400.0, 300.0)));
    let root = tree.root().expect("root");
    let sun = tree.insert(Body::new(
        "sun",
        Vec2::ZERO,
        80.0,
        Color::rgb(1.0, 0.7, 0.1),
        0.4,
    ));
    let planet = tree.insert(Body::new(
        "planet",
        Vec2::new(180.0, 0.0),
        40.0,
        Color::rgb(0.2, 0.5, 1.0),
        2.0,
    ));
    let moon = tree.insert(Body::new(
        "moon",
        Vec2::new(60.0, 0.0),
        16.0,
        Color::rgb(0.8, 0.8, 0.8),
        0.0,
    ));
    tree.attach(sun, root).expect("attach");
    tree.attach(planet, sun).expect("attach");
    tree.attach(moon, planet).expect("attach");
    tree.get_mut(planet)
        .and_then(|n| n.transform_mut())
        .expect("planet")
        .scale = Vec2::splat(0.75);
    SceneLoop::new(tree, rendering, audio, Rect::new(0.0, 0.0, 800.0, 600.0))
}

fn main() {
    let scene = build_scene(MacroquadRenderer::new(), MacroquadAudio::new());
    run_window("hello_transform", 800, 600, scene);
}

// Headless: the moon's world position follows the sun's and the
// planet's turns (`cargo test -p ember --example hello_transform`).
#[cfg(test)]
mod tests {
    use super::*;
    use ember_servers::{MockAudio, MockRenderer};

    #[test]
    fn test_the_moon_follows_the_planet_around_the_sun() {
        let scene = build_scene(MockRenderer::new(), MockAudio::new());
        let tree = &scene.tree;
        let moon = tree
            .find(tree.root().expect("root"), "sun/planet/moon")
            .expect("moon");
        // Nothing turned yet: centre + 180 + 60 × 0.75.
        assert_eq!(tree.global_position(moon), Vec2::new(625.0, 300.0));
    }
}
