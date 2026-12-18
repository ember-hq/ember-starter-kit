//! Tile sets as files (v0.3 F2, ADR-079): `.etileset` written back as
//! the sprite sheets are (ADR-078): changed fields on their own line,
//! the tiles one per line under their comments, an unchanged tile on
//! its line as written, the result read back, else the whole set
//! written fresh under the file's first comment lines.

use crate::settings::{entry_lines, header, remove_field, set_before, write_list};
use ember_scene::{Autotile, Tile, TileSet};
use ember_servers::TextureFilter;

fn filter_text(f: TextureFilter) -> &'static str {
    match f {
        TextureFilter::Nearest => "Nearest",
        TextureFilter::Linear => "Linear",
    }
}

/// One tile on one line, as the format writes it.
pub fn tile_line(t: &Tile) -> String {
    let mut line = format!("(symbol: {:?}, name: {:?}", t.symbol, t.name);
    if let Some((c, r)) = t.atlas {
        line.push_str(&format!(", atlas: Some(({c}, {r}))"));
    }
    if t.color != ember_core::Color::WHITE {
        let k = t.color;
        line.push_str(&format!(
            ", color: ({:?}, {:?}, {:?}, {:?})",
            k.r, k.g, k.b, k.a
        ));
    }
    if !t.collides {
        line.push_str(", collides: false");
    }
    if !t.casts_shadow {
        line.push_str(", casts_shadow: false");
    }
    line.push(')');
    line
}

/// The autotile rule on one line.
pub fn autotile_line(a: &Autotile) -> String {
    let edges: String = a.edges.iter().collect();
    if a.variants.is_empty() {
        return format!("(edges: {edges:?})");
    }
    let variants: Vec<String> = a
        .variants
        .iter()
        .map(|(b, v, n)| format!("({b:?}, {v:?}, {n})"))
        .collect();
    format!("(edges: {edges:?}, variants: [{}])", variants.join(", "))
}

/// Variants as people type them: `P>Q 12, P>R 7` (percent of the
/// cells that would take the base).
pub fn variants_text(a: &Autotile) -> String {
    a.variants
        .iter()
        .map(|(b, v, n)| {
            let pct = *n as f32 / 10.0;
            format!("{b}>{v} {pct}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `P>Q 12, P>R 7.5` into `(base, variant, per_mille)`.
pub fn parse_variants(text: &str) -> Result<Vec<(char, char, u32)>, String> {
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || format!("{part:?}: write a variant as P>Q 12 (Q on 12% of P's cells)");
        let (pair, pct) = part.split_once(' ').ok_or_else(bad)?;
        let (b, v) = pair.split_once('>').ok_or_else(bad)?;
        let one = |s: &str| {
            let mut c = s.trim().chars();
            match (c.next(), c.next()) {
                (Some(ch), None) => Some(ch),
                _ => None,
            }
        };
        let (b, v) = (one(b).ok_or_else(bad)?, one(v).ok_or_else(bad)?);
        let pct: f32 = pct
            .trim()
            .trim_end_matches('%')
            .parse()
            .map_err(|_| bad())?;
        if !(pct > 0.0 && pct <= 100.0) {
            return Err(format!("{part:?}: a share from 0.1 to 100 percent"));
        }
        out.push((b, v, (pct * 10.0).round() as u32));
    }
    Ok(out)
}

/// The atlas grid's size in cells, from the texture's pixel size.
pub fn grid(set: &TileSet, texture: (u32, u32)) -> (u32, u32) {
    let fit = |size: u32, tile: f32| {
        let step = tile + set.spacing;
        let room = size as f32 - 2.0 * set.margin + set.spacing;
        if tile <= 0.0 || step <= 0.0 || room < tile {
            0
        } else {
            (room / step).floor() as u32
        }
    };
    (
        fit(texture.0, set.tile_size.x),
        fit(texture.1, set.tile_size.y),
    )
}

/// The `.etileset` text for `after`, from the `original` file read as
/// `before`.
pub fn write_tileset(original: &str, before: &TileSet, after: &TileSet) -> String {
    let clean = TileSet {
        texture_id: None,
        ..after.clone()
    };
    match edit(original, before, after) {
        Some(text) if TileSet::from_ron(&text).ok().as_ref() == Some(&clean) => text,
        _ => format!("{}{}\n", header(original), after.to_ron().trim_end()),
    }
}

fn set(text: &str, key: &str, value: &str) -> Option<String> {
    set_before(text, key, value, "tiles")
}

fn edit(original: &str, b: &TileSet, a: &TileSet) -> Option<String> {
    let mut text = original.to_string();
    let fields = [
        (
            "texture",
            format!("{:?}", b.texture),
            format!("{:?}", a.texture),
        ),
        (
            "filter",
            filter_text(b.filter).into(),
            filter_text(a.filter).into(),
        ),
        (
            "tile_size",
            format!("({:?}, {:?})", b.tile_size.x, b.tile_size.y),
            format!("({:?}, {:?})", a.tile_size.x, a.tile_size.y),
        ),
        (
            "spacing",
            format!("{:?}", b.spacing),
            format!("{:?}", a.spacing),
        ),
        (
            "margin",
            format!("{:?}", b.margin),
            format!("{:?}", a.margin),
        ),
    ];
    for (key, before, after) in fields {
        if before != after {
            text = set(&text, key, &after)?;
        }
    }
    if a.autotile != b.autotile {
        text = match &a.autotile {
            Some(rule) => set(&text, "autotile", &format!("Some({})", autotile_line(rule)))?,
            None => remove_field(&text, "autotile")?,
        };
    }
    if a.tiles != b.tiles {
        let written = entry_lines(original, "tiles");
        let entries: Vec<(String, String)> = a
            .tiles
            .iter()
            .map(|t| {
                let same = b.tiles.iter().any(|u| u == t);
                let line = written
                    .get(&t.name)
                    .filter(|_| same)
                    .cloned()
                    .unwrap_or_else(|| tile_line(t));
                (t.name.clone(), line)
            })
            .collect();
        text = write_list(&text, "tiles", &entries)?;
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORGE: &str = r#"// The stone.
(
    texture: "art/tiles.png",
    filter: Nearest,
    tile_size: (12.0, 12.0),
    // Each cell has a 1-pixel copy of its edge around it.
    margin: 1.0,
    spacing: 2.0,
    tiles: [
        (symbol: '#', name: "rock", atlas: Some((0, 0))),
        (symbol: 'b', name: "brick", atlas: Some((2, 0)), collides: false),
    ],
)
"#;

    #[test]
    fn tile_sets_change_in_place_with_comments() {
        let before = TileSet::from_ron(FORGE).unwrap();
        assert_eq!(write_tileset(FORGE, &before, &before), FORGE);
        let mut after = before.clone();
        after.tiles[1].collides = true;
        after.tiles.push(Tile::atlas('=', "crust", 1, 0));
        after.spacing = 0.0;
        let mut rule = Autotile::new("################").unwrap();
        rule.variants.push(('#', '=', 125));
        after.autotile = Some(rule);
        let text = write_tileset(FORGE, &before, &after);
        assert_eq!(
            text,
            "// The stone.\n(\n    texture: \"art/tiles.png\",\n    filter: Nearest,\n    tile_size: (12.0, 12.0),\n    // Each cell has a 1-pixel copy of its edge around it.\n    margin: 1.0,\n    spacing: 0.0,\n    autotile: Some((edges: \"################\", variants: [('#', '=', 125)])),\n    tiles: [\n        (symbol: '#', name: \"rock\", atlas: Some((0, 0))),\n        (symbol: 'b', name: \"brick\", atlas: Some((2, 0))),\n        (symbol: '=', name: \"crust\", atlas: Some((1, 0))),\n    ],\n)\n"
        );
        // And the rule taken away again.
        let back = TileSet::from_ron(&text).unwrap();
        let mut none = back.clone();
        none.autotile = None;
        assert!(!write_tileset(&text, &back, &none).contains("autotile"));
    }

    #[test]
    fn a_tile_that_lets_light_through_says_so_on_its_line() {
        let mut glass = Tile::atlas('-', "glass", 3, 0);
        assert_eq!(
            tile_line(&glass),
            r#"(symbol: '-', name: "glass", atlas: Some((3, 0)))"#
        );
        glass.casts_shadow = false;
        let line = tile_line(&glass);
        assert_eq!(
            line,
            r#"(symbol: '-', name: "glass", atlas: Some((3, 0)), casts_shadow: false)"#
        );
        let set = TileSet::from_ron(&format!("(tiles: [{line}])")).unwrap();
        assert_eq!(set.tiles, [glass]);
    }

    #[test]
    fn variants_typed_and_the_grid_counted() {
        assert_eq!(
            parse_variants("P>Q 12, P>R 7.5%").unwrap(),
            [('P', 'Q', 120), ('P', 'R', 75)]
        );
        assert!(parse_variants("PQ 12").is_err());
        assert!(parse_variants("P>Q 0").is_err());
        let rule = Autotile::new("ABCDEFGHIJKLMNOP")
            .unwrap()
            .with_variant('P', 'Q', 125);
        assert_eq!(variants_text(&rule), "P>Q 12.5");
        // skin_ash.png: 16 x 3 cells of 12 px, spacing 2, margin 1.
        let set = TileSet {
            tile_size: glam::Vec2::splat(12.0),
            spacing: 2.0,
            margin: 1.0,
            ..TileSet::new()
        };
        assert_eq!(grid(&set, (16 * 14, 3 * 14)), (16, 3));
    }
}
