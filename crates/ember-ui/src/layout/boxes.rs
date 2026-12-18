//! `VBox` / `HBox`: stack children along one axis.

use crate::{ChildLayout, Control, ControlBase, Margins, UiDrawContext};
use ember_core::math::Rect;
use glam::Vec2;

#[derive(Clone, Copy)]
enum Axis {
    Vertical,
    Horizontal,
}

/// Rects for `children` stacked along `axis` inside `content`: each child
/// gets its desired size on the main axis and the full content size on
/// the cross axis; `spacing` between consecutive children. The room left
/// on the main axis is shared by the children marked `expand`.
fn stack(axis: Axis, content: Rect, children: &[ChildLayout], spacing: f32) -> Vec<Rect> {
    let main = |v: Vec2| match axis {
        Axis::Vertical => v.y,
        Axis::Horizontal => v.x,
    };
    let gaps = spacing * children.len().saturating_sub(1) as f32;
    let used: f32 = children.iter().map(|c| main(c.desired)).sum::<f32>() + gaps;
    let expanding = children.iter().filter(|c| c.expand).count();
    let share = if expanding > 0 {
        ((main(content.size()) - used) / expanding as f32).max(0.0)
    } else {
        0.0
    };
    let mut cursor = 0.0;
    children
        .iter()
        .map(|c| {
            let extra = if c.expand { share } else { 0.0 };
            let r = match axis {
                Axis::Vertical => Rect::new(
                    content.x,
                    content.y + cursor,
                    content.w,
                    c.desired.y + extra,
                ),
                Axis::Horizontal => Rect::new(
                    content.x + cursor,
                    content.y,
                    c.desired.x + extra,
                    content.h,
                ),
            };
            cursor += match axis {
                Axis::Vertical => r.h,
                Axis::Horizontal => r.w,
            } + spacing;
            r
        })
        .collect()
}

/// Size of a stack: the sum on the main axis (plus spacing), the largest
/// child on the cross axis.
fn stack_size(axis: Axis, children: &[Vec2], spacing: f32) -> Vec2 {
    let gaps = spacing * children.len().saturating_sub(1) as f32;
    let sum_x: f32 = children.iter().map(|s| s.x).sum();
    let sum_y: f32 = children.iter().map(|s| s.y).sum();
    let max_x = children.iter().fold(0.0_f32, |a, s| a.max(s.x));
    let max_y = children.iter().fold(0.0_f32, |a, s| a.max(s.y));
    match axis {
        Axis::Vertical => Vec2::new(max_x, sum_y + gaps),
        Axis::Horizontal => Vec2::new(sum_x + gaps, max_y),
    }
}

macro_rules! stack_container {
    ($(#[$doc:meta])* $name:ident, $class:literal, $axis:expr) => {
        $(#[$doc])*
        pub struct $name {
            name: String,
            base: ControlBase,
            /// Pixels between consecutive children.
            pub spacing: f32,
            /// Space kept free inside the box.
            pub padding: Margins,
            /// Hidden children take no room (and no spacing). Off: a
            /// hidden child keeps its place, as before v0.4.
            pub collapse_hidden: bool,
        }

        impl $name {
            pub fn new() -> Self {
                Self {
                    name: $class.into(),
                    base: ControlBase::new(),
                    spacing: 0.0,
                    padding: Margins::ZERO,
                    collapse_hidden: false,
                }
            }

            /// Hidden children take no room ([`collapse_hidden`](Self::collapse_hidden)):
            /// a list filtered by a search, pages of which one shows.
            pub fn collapsing_hidden(mut self) -> Self {
                self.collapse_hidden = true;
                self
            }

            pub fn with_spacing(mut self, spacing: f32) -> Self {
                self.spacing = spacing;
                self
            }

            pub fn with_padding(mut self, padding: Margins) -> Self {
                self.padding = padding;
                self
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        crate::widgets::ui_object!($name, $class, ["spacing", "padding"]);

        impl $name {
            fn own_property(&self, key: &str) -> Option<ember_core::Variant> {
                Some(match key {
                    "spacing" => ember_core::Variant::Float(f64::from(self.spacing)),
                    "padding" => crate::props::margins_value(self.padding),
                    _ => return None,
                })
            }
            fn set_own_property(&mut self, key: &str, v: &ember_core::Variant) -> bool {
                match key {
                    "spacing" => crate::props::put_float(&mut self.spacing, v),
                    "padding" => crate::props::margins_from(v)
                        .map(|m| self.padding = m)
                        .is_some(),
                    _ => false,
                }
            }
            fn own_hint(&self, _key: &str) -> ember_scene::PropertyHint {
                ember_scene::PropertyHint::None
            }
        }

        impl Control for $name {
            fn base(&self) -> &ControlBase {
                &self.base
            }
            fn base_mut(&mut self) -> &mut ControlBase {
                &mut self.base
            }
            fn draw_control(&self, _ui: &mut UiDrawContext) {}

            fn content_rect(&self) -> Rect {
                self.padding.shrink(self.rect())
            }

            fn measure_children(&self, own: Vec2, children: &[Vec2]) -> Vec2 {
                own.max(self.padding.grow(stack_size($axis, children, self.spacing)))
            }

            fn arrange_children(&self, content: Rect, children: &[ChildLayout]) -> Option<Vec<Rect>> {
                Some(stack($axis, content, children, self.spacing))
            }

            fn collapses_hidden(&self) -> bool {
                self.collapse_hidden
            }
        }

        crate::control_node!($name);
    };
}

stack_container!(
    /// Stacks its children top to bottom. Each child gets its desired
    /// height and the full content width.
    VBox,
    "VBox",
    Axis::Vertical
);

stack_container!(
    /// Stacks its children left to right. Each child gets its desired
    /// width and the full content height.
    HBox,
    "HBox",
    Axis::Horizontal
);
