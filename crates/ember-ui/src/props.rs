//! Controls as scene data (v0.3 U4): the properties every control has
//! (from its [`ControlBase`]) and the value conversions the widgets'
//! own properties share, so a control can be saved in an `.escene`,
//! edited in the inspector and read and written from Luau (`h.text`).
//!
//! | Kind | As a value |
//! |---|---|
//! | anchors | a preset name (`"top_left"`, `"center"`, `"full_rect"`, …) or four numbers `"l, t, r, b"` |
//! | margins (`padding`) | `"8"` (all sides) or `"l, t, r, b"` |
//! | a theme colour or size left to the theme | `nil` (unset), else a colour / number |
//! | alignments, styles, modes | their name in snake case (`"center"`, `"accent"`) |

use crate::{Alignment, Anchors, ControlBase, Margins};
use ember_core::{Color, Variant};
use glam::Vec2;

/// The properties every built-in control has, after its own.
pub const BASE: &[&str] = &["anchors", "offset", "min_size", "expand", "visible"];

const ANCHORS: &[(&str, Anchors)] = &[
    ("top_left", Anchors::TOP_LEFT),
    ("top_right", Anchors::TOP_RIGHT),
    ("bottom_left", Anchors::BOTTOM_LEFT),
    ("bottom_right", Anchors::BOTTOM_RIGHT),
    ("center", Anchors::CENTER),
    ("top_wide", Anchors::TOP_WIDE),
    ("bottom_wide", Anchors::BOTTOM_WIDE),
    ("full_rect", Anchors::FULL_RECT),
];

fn numbers(text: &str) -> Option<Vec<f32>> {
    text.split(',')
        .map(|p| p.trim().parse::<f32>().ok().filter(|x| x.is_finite()))
        .collect()
}

fn num(x: f32) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x}")
    }
}

/// `anchors` as a value: its preset's name, else `"l, t, r, b"`.
pub fn anchors_value(a: Anchors) -> Variant {
    let text = ANCHORS.iter().find(|(_, p)| *p == a).map_or_else(
        || {
            format!(
                "{}, {}, {}, {}",
                num(a.left),
                num(a.top),
                num(a.right),
                num(a.bottom)
            )
        },
        |(n, _)| (*n).to_string(),
    );
    Variant::String(text)
}

/// A preset name or four numbers.
pub fn anchors_from(v: &Variant) -> Option<Anchors> {
    let Variant::String(text) = v else {
        return None;
    };
    let text = text.trim();
    if let Some((_, a)) = ANCHORS.iter().find(|(n, _)| *n == text) {
        return Some(*a);
    }
    match numbers(text)?.as_slice() {
        [l, t, r, b] => Some(Anchors::new(*l, *t, *r, *b)),
        _ => None,
    }
}

/// `padding` as a value: one number when the sides agree.
pub fn margins_value(m: Margins) -> Variant {
    let text = if m.left == m.top && m.top == m.right && m.right == m.bottom {
        num(m.left)
    } else {
        format!(
            "{}, {}, {}, {}",
            num(m.left),
            num(m.top),
            num(m.right),
            num(m.bottom)
        )
    };
    Variant::String(text)
}

/// `"8"`, `"l, t, r, b"`, or a plain number.
pub fn margins_from(v: &Variant) -> Option<Margins> {
    if let Some(x) = float(v) {
        return Some(Margins::new(x, x, x, x));
    }
    let Variant::String(text) = v else {
        return None;
    };
    match numbers(text)?.as_slice() {
        [x] => Some(Margins::new(*x, *x, *x, *x)),
        [l, t, r, b] => Some(Margins::new(*l, *t, *r, *b)),
        _ => None,
    }
}

/// A number, from a float or an integer.
pub fn float(v: &Variant) -> Option<f32> {
    match v {
        Variant::Float(f) if f.is_finite() => Some(*f as f32),
        Variant::Int(i) => Some(*i as f32),
        _ => None,
    }
}

pub fn put_float(slot: &mut f32, v: &Variant) -> bool {
    float(v).map(|x| *slot = x).is_some()
}

pub fn put_bool(slot: &mut bool, v: &Variant) -> bool {
    match v {
        Variant::Bool(b) => {
            *slot = *b;
            true
        }
        _ => false,
    }
}

pub fn put_string(slot: &mut String, v: &Variant) -> bool {
    match v {
        Variant::String(s) => {
            slot.clone_from(s);
            true
        }
        _ => false,
    }
}

/// A theme colour left unset is `nil`.
pub fn opt_color(c: Option<Color>) -> Variant {
    c.map_or(Variant::Nil, Variant::Color)
}

pub fn put_opt_color(slot: &mut Option<Color>, v: &Variant) -> bool {
    match v {
        Variant::Nil => *slot = None,
        Variant::Color(c) => *slot = Some(*c),
        _ => return false,
    }
    true
}

/// A theme size left unset is `nil`.
pub fn opt_float(x: Option<f32>) -> Variant {
    x.map_or(Variant::Nil, |x| Variant::Float(f64::from(x)))
}

pub fn put_opt_float(slot: &mut Option<f32>, v: &Variant) -> bool {
    match v {
        Variant::Nil => *slot = None,
        other => match float(other) {
            Some(x) => *slot = Some(x),
            None => return false,
        },
    }
    true
}

/// An enum kept as one of `names`.
pub fn named<T: Copy + PartialEq>(value: T, names: &[(&str, T)]) -> Variant {
    names
        .iter()
        .find(|(_, v)| *v == value)
        .map_or(Variant::Nil, |(n, _)| Variant::String((*n).into()))
}

pub fn put_named<T: Copy>(slot: &mut T, v: &Variant, names: &[(&str, T)]) -> bool {
    let Variant::String(s) = v else {
        return false;
    };
    match names.iter().find(|(n, _)| n == s) {
        Some((_, x)) => {
            *slot = *x;
            true
        }
        None => false,
    }
}

/// The names of [`ALIGNMENTS`], for the inspector.
pub const ALIGN_NAMES: &[&str] = &[
    "top_left",
    "top",
    "top_right",
    "left",
    "center",
    "right",
    "bottom_left",
    "bottom",
    "bottom_right",
];

pub const ALIGNMENTS: &[(&str, Alignment)] = &[
    ("top_left", Alignment::TopLeft),
    ("top", Alignment::Top),
    ("top_right", Alignment::TopRight),
    ("left", Alignment::Left),
    ("center", Alignment::Center),
    ("right", Alignment::Right),
    ("bottom_left", Alignment::BottomLeft),
    ("bottom", Alignment::Bottom),
    ("bottom_right", Alignment::BottomRight),
];

/// A [`BASE`] property of `base`.
pub fn get_base(base: &ControlBase, key: &str) -> Option<Variant> {
    Some(match key {
        "anchors" => anchors_value(base.anchors),
        "offset" => Variant::Vec2(base.offset),
        "min_size" => Variant::Vec2(base.min_size),
        "expand" => Variant::Bool(base.expand),
        "visible" => Variant::Bool(base.visible),
        _ => return None,
    })
}

/// Set a [`BASE`] property of `base`; `false` for another key or a
/// value of the wrong kind.
pub fn set_base(base: &mut ControlBase, key: &str, v: &Variant) -> bool {
    let vec = |v: &Variant| match v {
        Variant::Vec2(p) => Some(*p),
        _ => None,
    };
    match key {
        "anchors" => anchors_from(v).map(|a| base.anchors = a).is_some(),
        "offset" => vec(v).map(|p| base.offset = p).is_some(),
        "min_size" => vec(v)
            .filter(|p: &Vec2| p.x >= 0.0 && p.y >= 0.0)
            .map(|p| base.min_size = p)
            .is_some(),
        "expand" => put_bool(&mut base.expand, v),
        "visible" => put_bool(&mut base.visible, v),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_read_as_a_preset_or_four_numbers() {
        assert_eq!(
            anchors_value(Anchors::FULL_RECT),
            Variant::String("full_rect".into())
        );
        let odd = Anchors::new(0.25, 0.0, 0.75, 1.0);
        assert_eq!(
            anchors_value(odd),
            Variant::String("0.25, 0, 0.75, 1".into())
        );
        assert_eq!(anchors_from(&anchors_value(odd)), Some(odd));
        assert_eq!(anchors_from(&Variant::String("middle".into())), None);
    }

    #[test]
    fn margins_read_as_one_or_four_numbers() {
        let m = Margins::new(8.0, 8.0, 8.0, 8.0);
        assert_eq!(margins_value(m), Variant::String("8".into()));
        assert_eq!(margins_from(&Variant::Int(8)), Some(m));
        let m = Margins::new(8.0, 4.0, 8.0, 6.0);
        assert_eq!(margins_from(&margins_value(m)), Some(m));
        assert_eq!(margins_from(&Variant::String("1, 2".into())), None);
    }
}
