//! Property values as text: what the inspector shows and parses back.
//!
//! Text is parsed into the kind of [`Variant`] the property already
//! holds, so the same field always keeps its type:
//!
//! | Kind | Text |
//! |---|---|
//! | `Bool` | `true` / `false` |
//! | `Int` | `42` |
//! | `Float` | `1.5` (an integer is fine) |
//! | `String` | anything; `\n` is a line break (a `Label2D`'s lines) |
//! | `Vec2` | `64, 64` |
//! | `Color` | `r, g, b, a` in 0–1 (`a` optional) |
//! | point list (`Array` of `Vec2`) | `x, y; x, y; …` (empty: none) |
//! | `Nil` (unset) | a number, `x, y` or `r, g, b[, a]`; empty stays unset |

use ember_core::{Color, Variant};
use glam::Vec2;

/// `v` as the inspector shows it.
pub fn format(v: &Variant) -> String {
    match v {
        Variant::Nil => String::new(),
        Variant::Bool(b) => b.to_string(),
        Variant::Int(i) => i.to_string(),
        Variant::Float(f) => num(f.to_string()),
        Variant::String(s) => s.replace('\n', "\\n"),
        Variant::ObjectRef(s) => s.clone(),
        Variant::Vec2(p) => format!("{}, {}", num(p.x.to_string()), num(p.y.to_string())),
        Variant::Color(c) => [c.r, c.g, c.b, c.a]
            .iter()
            .map(|x| num(x.to_string()))
            .collect::<Vec<_>>()
            .join(", "),
        Variant::Array(items) if is_points(items) => {
            items.iter().map(format).collect::<Vec<_>>().join("; ")
        }
        other => format!("{other:?}"),
    }
}

/// An array the inspector edits as a point list: empty, or all `Vec2`.
fn is_points(items: &[Variant]) -> bool {
    items.iter().all(|v| matches!(v, Variant::Vec2(_)))
}

/// A float's shortest round-trip text, with `.0` added to whole numbers
/// so it still reads as a float.
fn num(s: String) -> String {
    if s.contains(['.', 'e', 'i', 'N']) {
        s
    } else {
        format!("{s}.0")
    }
}

fn floats(text: &str) -> Option<Vec<f32>> {
    text.split(',')
        .map(|p| p.trim().parse::<f32>().ok().filter(|f| f.is_finite()))
        .collect()
}

/// Parse `text` as the same kind as `current`. `Err` names the expected
/// form, for the inspector to show.
pub fn parse_like(current: &Variant, text: &str) -> Result<Variant, &'static str> {
    let t = text.trim();
    match current {
        Variant::Bool(_) => match t {
            "true" => Ok(Variant::Bool(true)),
            "false" => Ok(Variant::Bool(false)),
            _ => Err("true or false"),
        },
        Variant::Int(_) => t.parse().map(Variant::Int).map_err(|_| "an integer"),
        Variant::Float(_) => t
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Variant::Float)
            .ok_or("a number"),
        Variant::String(_) => Ok(Variant::String(text.replace("\\n", "\n"))),
        Variant::Vec2(_) => match floats(t).as_deref() {
            Some([x, y]) => Ok(Variant::Vec2(Vec2::new(*x, *y))),
            _ => Err("x, y"),
        },
        // `#RRGGBB` or `#RRGGBBAA`, as the inspector's colour field shows.
        Variant::Color(_) if t.starts_with('#') => crate::app::style::parse_hex(t)
            .map(Variant::Color)
            .map_err(|_| "#RRGGBB or r, g, b[, a]"),
        Variant::Color(_) => match floats(t).as_deref() {
            Some([r, g, b]) => Ok(Variant::Color(Color::new(*r, *g, *b, 1.0))),
            Some([r, g, b, a]) => Ok(Variant::Color(Color::new(*r, *g, *b, *a))),
            _ => Err("r, g, b[, a]"),
        },
        Variant::Array(items) if is_points(items) => t
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| match floats(p).as_deref() {
                Some([x, y]) => Some(Variant::Vec2(Vec2::new(*x, *y))),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(Variant::Array)
            .ok_or("x, y; x, y; …"),
        // An unset value (a `Tween`'s `from`) takes the kind the text
        // reads as.
        Variant::Nil if t.is_empty() => Ok(Variant::Nil),
        Variant::Nil => match floats(t).as_deref() {
            Some([f]) => Ok(Variant::Float(f64::from(*f))),
            Some([x, y]) => Ok(Variant::Vec2(Vec2::new(*x, *y))),
            Some([r, g, b]) => Ok(Variant::Color(Color::new(*r, *g, *b, 1.0))),
            Some([r, g, b, a]) => Ok(Variant::Color(Color::new(*r, *g, *b, *a))),
            _ => Err("a number, x, y, or r, g, b[, a]"),
        },
        _ => Err("a value this editor cannot edit yet"),
    }
}

/// The texts of `v`'s editable parts: `x`, `y` of a `Vec2`; `r`, `g`,
/// `b`, `a` of a `Color`; the whole value otherwise.
pub fn components(v: &Variant) -> Vec<String> {
    match v {
        Variant::Vec2(p) => [p.x, p.y].iter().map(|x| num(x.to_string())).collect(),
        Variant::Color(c) => [c.r, c.g, c.b, c.a]
            .iter()
            .map(|x| num(x.to_string()))
            .collect(),
        other => vec![format(other)],
    }
}

/// `current` with part `index` set from `text` (see [`components`]).
pub fn with_component(
    current: &Variant,
    index: usize,
    text: &str,
) -> Result<Variant, &'static str> {
    let part = || {
        text.trim()
            .parse::<f32>()
            .ok()
            .filter(|f| f.is_finite())
            .ok_or("a number")
    };
    match (current, index) {
        (Variant::Vec2(p), 0) => Ok(Variant::Vec2(Vec2::new(part()?, p.y))),
        (Variant::Vec2(p), 1) => Ok(Variant::Vec2(Vec2::new(p.x, part()?))),
        (Variant::Color(c), 0..=3) => {
            let mut parts = [c.r, c.g, c.b, c.a];
            parts[index] = part()?;
            let [r, g, b, a] = parts;
            Ok(Variant::Color(Color::new(r, g, b, a)))
        }
        (Variant::Vec2(_) | Variant::Color(_), _) => Err("a part this value does not have"),
        _ => parse_like(current, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_break_reads_and_writes_as_backslash_n() {
        let text = Variant::String("Tea\nfor two".into());
        assert_eq!(format(&text), "Tea\\nfor two");
        assert_eq!(
            parse_like(&text, "Hot\\ntea"),
            Ok(Variant::String("Hot\ntea".into()))
        );
        assert_eq!(parse_like(&text, &format(&text)), Ok(text));
    }

    #[test]
    fn components_edit_one_part_at_a_time() {
        let size = Variant::Vec2(Vec2::new(32.0, 48.0));
        assert_eq!(components(&size), ["32.0", "48.0"]);
        assert_eq!(
            with_component(&size, 1, " 64 "),
            Ok(Variant::Vec2(Vec2::new(32.0, 64.0)))
        );
        assert_eq!(with_component(&size, 0, "wide"), Err("a number"));
        let c = Variant::Color(Color::new(1.0, 0.5, 0.0, 1.0));
        assert_eq!(components(&c).len(), 4);
        assert_eq!(
            with_component(&c, 3, "0.5"),
            Ok(Variant::Color(Color::new(1.0, 0.5, 0.0, 0.5)))
        );
        assert_eq!(
            with_component(&Variant::Float(1.0), 0, "2"),
            Ok(Variant::Float(2.0))
        );
    }

    #[test]
    fn format_then_parse_gives_the_value_back() {
        for v in [
            Variant::Bool(true),
            Variant::Int(-3),
            Variant::Float(2.0),
            Variant::Float(0.25),
            Variant::String("player.png".into()),
            Variant::Vec2(Vec2::new(32.0, 48.5)),
            Variant::Color(Color::new(1.0, 0.5, 0.0, 0.75)),
        ] {
            assert_eq!(parse_like(&v, &format(&v)), Ok(v.clone()), "{v:?}");
        }
    }

    #[test]
    fn formats_read_naturally() {
        assert_eq!(format(&Variant::Vec2(Vec2::new(32.0, 32.0))), "32.0, 32.0");
        assert_eq!(format(&Variant::Float(5.0)), "5.0");
        assert_eq!(
            format(&Variant::Color(Color::new(1.0, 0.0, 0.0, 1.0))),
            "1.0, 0.0, 0.0, 1.0"
        );
    }

    #[test]
    fn parsing_keeps_the_kind_and_is_lenient_on_spaces() {
        let size = Variant::Vec2(Vec2::ZERO);
        assert_eq!(
            parse_like(&size, " 64,64 "),
            Ok(Variant::Vec2(Vec2::new(64.0, 64.0)))
        );
        assert_eq!(
            parse_like(&Variant::Float(0.0), "3"),
            Ok(Variant::Float(3.0))
        );
        assert_eq!(
            parse_like(&Variant::Color(Color::default()), "1, 0, 0"),
            Ok(Variant::Color(Color::new(1.0, 0.0, 0.0, 1.0)))
        );
    }

    #[test]
    fn bad_text_names_the_expected_form() {
        assert_eq!(parse_like(&Variant::Vec2(Vec2::ZERO), "64"), Err("x, y"));
        assert_eq!(parse_like(&Variant::Float(0.0), "fast"), Err("a number"));
        assert_eq!(parse_like(&Variant::Float(0.0), "inf"), Err("a number"));
        assert_eq!(parse_like(&Variant::Int(0), "1.5"), Err("an integer"));
        assert_eq!(
            parse_like(&Variant::Bool(false), "yes"),
            Err("true or false")
        );
        assert_eq!(
            parse_like(&Variant::Nil, "x"),
            Err("a number, x, y, or r, g, b[, a]")
        );
        assert_eq!(
            parse_like(&Variant::Array(vec![]), "1, 2; 3"),
            Err("x, y; x, y; …")
        );
        assert_eq!(
            parse_like(&Variant::Array(vec![Variant::Int(1)]), "1"),
            Err("a value this editor cannot edit yet")
        );
    }

    #[test]
    fn point_lists_read_and_parse_as_x_y_pairs() {
        let square = Variant::Array(vec![
            Variant::Vec2(Vec2::new(0.0, 0.0)),
            Variant::Vec2(Vec2::new(64.0, 0.0)),
            Variant::Vec2(Vec2::new(64.0, 64.5)),
        ]);
        assert_eq!(format(&square), "0.0, 0.0; 64.0, 0.0; 64.0, 64.5");
        assert_eq!(parse_like(&square, &format(&square)), Ok(square.clone()));
        assert_eq!(
            parse_like(&Variant::Array(vec![]), " 1,2 ;3, 4; "),
            Ok(Variant::Array(vec![
                Variant::Vec2(Vec2::new(1.0, 2.0)),
                Variant::Vec2(Vec2::new(3.0, 4.0)),
            ]))
        );
        assert_eq!(parse_like(&square, ""), Ok(Variant::Array(vec![])));
        assert_eq!(format(&Variant::Array(vec![])), "");
    }

    #[test]
    fn an_unset_value_takes_the_kind_its_text_reads_as() {
        assert_eq!(parse_like(&Variant::Nil, ""), Ok(Variant::Nil));
        assert_eq!(parse_like(&Variant::Nil, "2"), Ok(Variant::Float(2.0)));
        assert_eq!(
            parse_like(&Variant::Nil, "3, 4"),
            Ok(Variant::Vec2(Vec2::new(3.0, 4.0)))
        );
        assert_eq!(
            parse_like(&Variant::Nil, "1, 0, 0"),
            Ok(Variant::Color(Color::new(1.0, 0.0, 0.0, 1.0)))
        );
    }
}
