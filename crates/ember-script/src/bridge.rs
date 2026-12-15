//! Engine values in Lua and back (ADR-068).
//!
//! | `Variant` | Lua |
//! |---|---|
//! | `Bool`, `String` | boolean, string |
//! | `Int` / `Float` | integer / number; a number goes back as the kind the property holds |
//! | `Vec2` | a Luau `vector` (`z` is 0 and ignored) |
//! | `Color` | `{ r =, g =, b =, a = }` (`a` defaults to 1) |
//! | `Array` / `Map` | a sequence / a table with string keys |
//!
//! `float(x)` and `int(x)` ([`Typed`]) give a value its kind where a
//! number alone would not: `export = { phase = float(0) }` (v0.3 U3).

use ember_core::{Color, Variant};
use glam::Vec2;
use mlua::{Lua, Table, UserData, Value, Vector};
use std::collections::BTreeMap;

/// A number with its kind said: what `float(x)` and `int(x)` return.
/// Read back as that `Variant` (an export's default, an argument).
#[derive(Clone, Debug, PartialEq)]
pub struct Typed(pub Variant);

impl UserData for Typed {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(mlua::MetaMethod::ToString, |_, this, ()| {
            Ok(match &this.0 {
                Variant::Float(f) => format!("float({f})"),
                Variant::Int(i) => format!("int({i})"),
                other => format!("{other:?}"),
            })
        });
    }
}

/// `v` as a Lua value.
pub fn to_lua(lua: &Lua, v: &Variant) -> mlua::Result<Value> {
    Ok(match v {
        Variant::Nil => Value::Nil,
        Variant::Bool(b) => Value::Boolean(*b),
        Variant::Int(i) => int_to_lua(*i),
        Variant::Float(f) => Value::Number(*f),
        Variant::String(s) | Variant::ObjectRef(s) => Value::String(lua.create_string(s)?),
        Variant::Vec2(p) => Value::Vector(Vector::new(p.x, p.y, 0.0)),
        Variant::Color(c) => {
            let t = lua.create_table_with_capacity(0, 4)?;
            t.raw_set("r", c.r)?;
            t.raw_set("g", c.g)?;
            t.raw_set("b", c.b)?;
            t.raw_set("a", c.a)?;
            Value::Table(t)
        }
        Variant::Array(items) => {
            let t = lua.create_table_with_capacity(items.len(), 0)?;
            for item in items {
                t.raw_push(to_lua(lua, item)?)?;
            }
            Value::Table(t)
        }
        Variant::Map(map) => {
            let t = lua.create_table_with_capacity(0, map.len())?;
            for (k, item) in map {
                t.raw_set(k.as_str(), to_lua(lua, item)?)?;
            }
            Value::Table(t)
        }
        _ => Value::Nil,
    })
}

/// `value` as the same kind of `Variant` as `like` (a property's current
/// value). `Err` names what was expected.
pub fn from_lua_like(value: &Value, like: &Variant) -> Result<Variant, String> {
    let wrong = |what: &str| Err(format!("expected {what}, got {}", value.type_name()));
    match like {
        Variant::Bool(_) => match value {
            Value::Boolean(b) => Ok(Variant::Bool(*b)),
            _ => wrong("a boolean"),
        },
        Variant::Int(_) => match number(value) {
            Some(n) if n.fract() == 0.0 && n.is_finite() => Ok(Variant::Int(n as i64)),
            _ => wrong("an integer"),
        },
        Variant::Float(_) => match number(value) {
            Some(n) => Ok(Variant::Float(n)),
            None => wrong("a number"),
        },
        Variant::String(_) | Variant::ObjectRef(_) => match value {
            Value::String(s) => Ok(Variant::String(s.to_string_lossy())),
            _ => wrong("a string"),
        },
        Variant::Vec2(_) => match value {
            Value::Vector(v) => Ok(Variant::Vec2(Vec2::new(v.x(), v.y()))),
            _ => wrong("a vector"),
        },
        Variant::Color(_) => match value {
            Value::Table(t) => color(t).map(Variant::Color).ok_or_else(|| {
                "expected a colour { r =, g =, b =, a = }, got a table without them".to_string()
            }),
            _ => wrong("a colour"),
        },
        _ => from_lua(value),
    }
}

/// How deep tables may nest in a value ([`from_lua`]).
const MAX_DEPTH: usize = 64;

/// `value` as a `Variant`, its kind read from the value itself. A table
/// is a list or has names, not both, and nests at most 64 deep (one that
/// holds itself has no end).
pub fn from_lua(value: &Value) -> Result<Variant, String> {
    nested(value, 0)
}

fn nested(value: &Value, depth: usize) -> Result<Variant, String> {
    if depth > MAX_DEPTH {
        return Err("a table nested too deep (does it hold itself?)".into());
    }
    Ok(match value {
        Value::Nil => Variant::Nil,
        Value::Boolean(b) => Variant::Bool(*b),
        // `i32` on wasm32 (see `int_to_lua`).
        #[allow(clippy::useless_conversion)]
        Value::Integer(i) => Variant::Int(i64::from(*i)),
        Value::Number(n) => Variant::Float(*n),
        Value::String(s) => Variant::String(s.to_string_lossy()),
        Value::Vector(v) => Variant::Vec2(Vec2::new(v.x(), v.y())),
        Value::Table(t) => {
            if let Some(c) = color(t) {
                return Ok(Variant::Color(c));
            }
            let len = t.raw_len();
            if len > 0 {
                let mut items = Vec::with_capacity(len);
                for i in 1..=len {
                    let v: Value = t.raw_get(i).map_err(|e| e.to_string())?;
                    items.push(nested(&v, depth + 1)?);
                }
                for pair in t.pairs::<Value, Value>() {
                    if let (Value::String(k), _) = pair.map_err(|e| e.to_string())? {
                        return Err(format!(
                            "a table with both a list and names (`{}`); use one or the other",
                            k.to_string_lossy()
                        ));
                    }
                }
                Variant::Array(items)
            } else {
                let mut map = BTreeMap::new();
                for pair in t.pairs::<Value, Value>() {
                    let (k, v) = pair.map_err(|e| e.to_string())?;
                    let Value::String(k) = k else {
                        return Err("a table with non-string keys".into());
                    };
                    map.insert(k.to_string_lossy(), nested(&v, depth + 1)?);
                }
                Variant::Map(map)
            }
        }
        Value::UserData(ud) if ud.is::<Typed>() => {
            return ud
                .borrow::<Typed>()
                .map(|t| t.0.clone())
                .map_err(|e| e.to_string());
        }
        other => return Err(format!("a {} cannot be saved", other.type_name())),
    })
}

/// An integer as Lua holds it: mlua's `Integer` is `i64` natively but
/// `i32` on wasm32, where a larger one becomes a number.
#[allow(clippy::useless_conversion)] // identity natively, narrowing on wasm32
fn int_to_lua(i: i64) -> Value {
    match mlua::Integer::try_from(i) {
        Ok(n) => Value::Integer(n),
        Err(_) => Value::Number(i as f64),
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

/// `{ r, g, b[, a] }` as a colour.
fn color(t: &Table) -> Option<Color> {
    let part = |k: &str| t.raw_get::<Option<f32>>(k).ok().flatten();
    Some(Color::new(
        part("r")?,
        part("g")?,
        part("b")?,
        part("a").unwrap_or(1.0),
    ))
}
