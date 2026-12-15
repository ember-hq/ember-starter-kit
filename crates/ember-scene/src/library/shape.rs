//! `Shape2D`: the procedural look (ADR-069).

use super::canvas::canvas_item;
use crate::{DrawContext, Node};
use ember_core::math::{Rect, Transform2D};
use ember_core::{Color, Variant, VariantValue};
use ember_macros::Node;
use glam::Vec2;

/// Which shape a [`Shape2D`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeKind {
    #[default]
    Rect,
    Circle,
    Polygon,
}

impl ShapeKind {
    pub const NAMES: [&'static str; 3] = ["Rect", "Circle", "Polygon"];
}

impl VariantValue for ShapeKind {
    fn to_variant(&self) -> Variant {
        Variant::String(Self::NAMES[*self as usize].into())
    }

    fn from_variant(v: &Variant) -> Option<Self> {
        match v.as_str()? {
            "Rect" => Some(Self::Rect),
            "Circle" => Some(Self::Circle),
            "Polygon" => Some(Self::Polygon),
            _ => None,
        }
    }
}

/// A rectangle (`size`), a circle (`radius`) or a regular polygon
/// (`sides` corners on a circle of `radius`, one pointing up), centred on
/// the node's origin and drawn through its `transform`: filled in
/// `color`, or outlined `thickness` wide when `filled` is off. The look
/// most of the engine's games are drawn in.
#[derive(Node, Debug, Clone)]
#[class_name = "Shape2D"]
pub struct Shape2D {
    name: String,
    #[transform]
    pub transform: Transform2D,
    #[export(enum = "Rect,Circle,Polygon")]
    pub shape: ShapeKind,
    #[export]
    pub size: Vec2,
    #[export]
    pub radius: f32,
    #[export]
    pub sides: u32,
    #[export]
    pub filled: bool,
    #[export]
    pub thickness: f32,
    #[export]
    pub color: Color,
    #[export]
    pub visible: bool,
    #[export]
    pub z: f32,
}

impl Default for Shape2D {
    fn default() -> Self {
        Self {
            name: "Shape2D".into(),
            transform: Transform2D::IDENTITY,
            shape: ShapeKind::Rect,
            size: Vec2::splat(32.0),
            radius: 16.0,
            sides: 6,
            filled: true,
            thickness: 2.0,
            color: Color::WHITE,
            visible: true,
            z: 0.0,
        }
    }
}

impl Shape2D {
    /// A filled `size` rectangle.
    pub fn rect(size: Vec2, color: Color) -> Self {
        Self {
            size,
            color,
            ..Self::default()
        }
    }

    /// A filled circle.
    pub fn circle(radius: f32, color: Color) -> Self {
        Self {
            shape: ShapeKind::Circle,
            radius,
            color,
            ..Self::default()
        }
    }

    /// A filled regular polygon.
    pub fn polygon(sides: u32, radius: f32, color: Color) -> Self {
        Self {
            shape: ShapeKind::Polygon,
            sides,
            radius,
            color,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    /// Builder: outlined, `thickness` wide.
    pub fn outlined(mut self, thickness: f32) -> Self {
        self.filled = false;
        self.thickness = thickness;
        self
    }

    /// The shape's bounds in its own space.
    pub fn local_rect(&self) -> Rect {
        let half = match self.shape {
            ShapeKind::Rect => self.size / 2.0,
            ShapeKind::Circle | ShapeKind::Polygon => Vec2::splat(self.radius),
        };
        Rect::new(-half.x, -half.y, half.x * 2.0, half.y * 2.0)
    }

    /// True if the local point `p` is inside the shape (a polygon counts
    /// its circle).
    pub fn contains_local(&self, p: Vec2) -> bool {
        match self.shape {
            ShapeKind::Rect => {
                let half = self.size / 2.0;
                p.x.abs() <= half.x && p.y.abs() <= half.y
            }
            ShapeKind::Circle | ShapeKind::Polygon => p.length() <= self.radius,
        }
    }
}

impl Node for Shape2D {
    fn local_bounds(&self) -> Option<Rect> {
        Some(self.local_rect())
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn draw(&self, ctx: &mut DrawContext) {
        let (c, t) = (self.color, self.thickness);
        let r = ctx.render();
        match (self.shape, self.filled) {
            (ShapeKind::Rect, true) => r.draw_rect(self.local_rect(), c),
            (ShapeKind::Rect, false) => r.draw_rect_outline(self.local_rect(), t, c),
            (ShapeKind::Circle, true) => r.draw_circle(Vec2::ZERO, self.radius, c),
            (ShapeKind::Circle, false) => r.draw_circle_outline(Vec2::ZERO, self.radius, t, c),
            (ShapeKind::Polygon, filled) => {
                let sides = self.sides.clamp(3, u32::from(u8::MAX)) as u8;
                let up = -std::f32::consts::FRAC_PI_2;
                if filled {
                    r.draw_regular_polygon(Vec2::ZERO, sides, self.radius, up, c);
                } else {
                    r.draw_regular_polygon_outline(Vec2::ZERO, sides, self.radius, up, t, c);
                }
            }
        }
    }
}

canvas_item!(Shape2D, color);
