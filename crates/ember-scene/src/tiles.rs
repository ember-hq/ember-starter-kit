//! `TileSet` and the `TileMap` node (ADR-053).
//!
//! A tile is named by **one character**, its *symbol*: the same legend a
//! level is written in (`#` wall, `.` floor). A `TileMap` stores a
//! symbol per cell and saves its cells in `.escene` as one string per
//! row; `' '` (a space) is an empty cell. A `TileSet` says how each
//! symbol draws: a cell of an atlas texture, tinted, or a plain colour
//! when there is no texture (procedural art, tests).

use crate::library::FilterWire;
use crate::material::{MaterialParams, MaterialRef, MaterialSlot, Shading};
use crate::{DrawContext, Node, NodeContext, NodeName, PropertyHint, SceneError};
use ember_assets::{Asset, AssetError, AssetLoadContext, AssetServer, Handle, Texture};
use ember_core::math::{Rect, Transform2D};
use ember_core::{Color, Object, Variant, VariantValue};
use ember_servers::{Light, Outlines, RenderingServer, TextureFilter, TextureId};
use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::sync::Arc;

/// The symbol of an empty cell.
pub const EMPTY: char = ' ';

/// One kind of tile.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The tile's id: one printable, non-space character.
    pub symbol: char,
    /// A readable name (an editor palette shows it).
    pub name: String,
    /// The atlas cell `(col, row)` it draws from; `None` draws a
    /// `color` rectangle instead.
    pub atlas: Option<(u32, u32)>,
    /// Sprite tint, or the fill colour without an atlas cell or texture.
    pub color: Color,
    /// Bodies stop against it when its map has a `collision_layer`
    /// (ADR-070). On by default; turn it off for decoration (grass,
    /// background).
    pub collides: bool,
    /// Whether it stops the light of a `Light2D` with `shadows` when it
    /// collides (v0.4 L3b, ADR-105). On by default; turn it off for a
    /// tile that stops bodies but lets light through (a low fence,
    /// glass). A tile that does not collide never casts.
    pub casts_shadow: bool,
}

impl Tile {
    /// A tile drawn as a plain `color` rectangle.
    pub fn solid(symbol: char, name: &str, color: Color) -> Self {
        Self {
            symbol,
            name: name.into(),
            atlas: None,
            color,
            collides: true,
            casts_shadow: true,
        }
    }

    /// A tile drawn from atlas cell `(col, row)`, untinted.
    pub fn atlas(symbol: char, name: &str, col: u32, row: u32) -> Self {
        Self {
            symbol,
            name: name.into(),
            atlas: Some((col, row)),
            color: Color::WHITE,
            collides: true,
            casts_shadow: true,
        }
    }

    /// True if it stops light: it collides and `casts_shadow` (ADR-105).
    pub fn casts(&self) -> bool {
        self.collides && self.casts_shadow
    }
}

/// Which tile a terrain cell takes from its neighbours (ADR-079): the
/// 4-neighbour rule. A map cell is *terrain* when its symbol is one of
/// `edges` or a variant. Its *mask* says which of its four neighbours
/// are terrain too: up 1, right 2, down 4, left 8 (cells past the map
/// are not). `edges[mask]` is its tile, unless a variant of that tile
/// takes the cell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Autotile {
    /// One symbol per mask, 0 to 15.
    pub edges: [char; 16],
    /// `(base, variant, per_mille)`: on about `per_mille` of 1000 cells
    /// that would take `base`, `variant` instead (fills, cracks, moss).
    /// A cell's choice comes from a hash of its position, so it is the
    /// same every time; variants of one base share the 1000 in order.
    pub variants: Vec<(char, char, u32)>,
}

impl Autotile {
    /// `edges` from a 16-character string.
    pub fn new(edges: &str) -> Option<Self> {
        let chars: Vec<char> = edges.chars().collect();
        Some(Self {
            edges: chars.try_into().ok()?,
            variants: Vec::new(),
        })
    }

    pub fn with_variant(mut self, base: char, variant: char, per_mille: u32) -> Self {
        self.variants.push((base, variant, per_mille));
        self
    }

    /// `symbol` is one of the terrain's tiles.
    pub fn contains(&self, symbol: char) -> bool {
        self.edges.contains(&symbol) || self.variants.iter().any(|v| v.1 == symbol)
    }

    /// A cell's stable number in `0..1000`.
    pub fn hash(col: usize, row: usize) -> u32 {
        (((col as u64).wrapping_mul(73_856_093) ^ (row as u64).wrapping_mul(19_349_663)) % 1000)
            as u32
    }

    /// The tile for a terrain cell at `(col, row)` with `mask`.
    pub fn pick(&self, mask: u8, col: usize, row: usize) -> char {
        let base = self.edges[(mask & 15) as usize];
        let h = Self::hash(col, row);
        let mut upto = 0;
        for &(b, variant, share) in &self.variants {
            if b == base {
                upto += share;
                if h < upto {
                    return variant;
                }
            }
        }
        base
    }
}

/// The tiles a map can use, and the atlas they draw from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TileSet {
    /// The atlas image, as an asset path (`"tiles.png"`); empty for none.
    pub texture: String,
    /// Size of one atlas cell, in texture pixels.
    pub tile_size: Vec2,
    /// Gap between atlas cells, and around them, in texture pixels.
    pub spacing: f32,
    pub margin: f32,
    pub tiles: Vec<Tile>,
    /// How the atlas is sampled when scaled; `Nearest` for pixel art.
    pub filter: TextureFilter,
    /// How painted terrain picks its tiles (ADR-079), if it does.
    pub autotile: Option<Autotile>,
    /// The loaded atlas: set by [`Self::load_texture`] or
    /// [`Self::with_texture_id`]. Never saved.
    pub texture_id: Option<TextureId>,
}

// --- File format: plain tuples, as `glam` / `Color` have no serde. ---

fn white() -> (f32, f32, f32, f32) {
    (1.0, 1.0, 1.0, 1.0)
}
fn is_white(c: &(f32, f32, f32, f32)) -> bool {
    *c == white()
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// The fields a tile takes in a `.etileset` file, in the order written.
pub const TILE_FIELDS: &[&str] = &[
    "symbol",
    "name",
    "atlas",
    "color",
    "collides",
    "casts_shadow",
];

/// The fields of a `.etileset` file itself.
pub const TILE_SET_FIELDS: &[&str] = &[
    "texture",
    "filter",
    "tile_size",
    "spacing",
    "margin",
    "autotile",
    "tiles",
];

#[derive(Serialize, Deserialize)]
struct TileWire {
    symbol: char,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    atlas: Option<(u32, u32)>,
    #[serde(default = "white", skip_serializing_if = "is_white")]
    color: (f32, f32, f32, f32),
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    collides: bool,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    casts_shadow: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

#[derive(Serialize, Deserialize)]
struct AutotileWire {
    edges: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    variants: Vec<(char, char, u32)>,
}

#[derive(Serialize, Deserialize)]
struct TileSetWire {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    texture: String,
    #[serde(default, skip_serializing_if = "FilterWire::is_linear")]
    filter: FilterWire,
    #[serde(default)]
    tile_size: (f32, f32),
    #[serde(default, skip_serializing_if = "is_zero")]
    spacing: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    margin: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    autotile: Option<AutotileWire>,
    tiles: Vec<TileWire>,
}

impl TileSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder: an atlas `texture` with `tile_size`-pixel cells.
    pub fn with_atlas(mut self, texture: &str, tile_size: Vec2) -> Self {
        self.texture = texture.into();
        self.tile_size = tile_size;
        self
    }

    pub fn with_tile(mut self, tile: Tile) -> Self {
        self.tiles.push(tile);
        self
    }

    pub fn with_texture_id(mut self, id: TextureId) -> Self {
        self.texture_id = Some(id);
        self
    }

    /// The tile drawn for `symbol`.
    pub fn tile(&self, symbol: char) -> Option<&Tile> {
        self.tiles.iter().find(|t| t.symbol == symbol)
    }

    /// Where atlas cell `(col, row)` sits in the texture, in pixels.
    pub fn region(&self, col: u32, row: u32) -> Rect {
        let step = self.tile_size + Vec2::splat(self.spacing);
        Rect::new(
            self.margin + col as f32 * step.x,
            self.margin + row as f32 * step.y,
            self.tile_size.x,
            self.tile_size.y,
        )
    }

    /// Symbols are printable, not a space, and unique.
    pub fn validate(&self) -> Result<(), SceneError> {
        for (i, t) in self.tiles.iter().enumerate() {
            if t.symbol == EMPTY || t.symbol.is_control() {
                return Err(SceneError::Parse(format!(
                    "tile `{}` has a blank or control symbol",
                    t.name
                )));
            }
            if self.tiles[..i].iter().any(|u| u.symbol == t.symbol) {
                return Err(SceneError::Parse(format!(
                    "tile symbol `{}` is used twice",
                    t.symbol
                )));
            }
        }
        if let Some(a) = &self.autotile {
            let known = |s: char| self.tile(s).is_some();
            if let Some(s) = a.edges.iter().find(|s| !known(**s)) {
                return Err(SceneError::Parse(format!(
                    "autotile edge `{s}` is not a tile"
                )));
            }
            for &(base, variant, share) in &a.variants {
                if !a.edges.contains(&base) {
                    return Err(SceneError::Parse(format!(
                        "autotile variant `{variant}`: `{base}` is not an edge"
                    )));
                }
                if !known(variant) {
                    return Err(SceneError::Parse(format!(
                        "autotile variant `{variant}` is not a tile"
                    )));
                }
                if share == 0 || share > 1000 {
                    return Err(SceneError::Parse(format!(
                        "autotile variant `{variant}`: {share} is not 1 to 1000 per mille"
                    )));
                }
            }
            for base in a.edges {
                let sum: u32 = a.variants.iter().filter(|v| v.0 == base).map(|v| v.2).sum();
                if sum > 1000 {
                    return Err(SceneError::Parse(format!(
                        "autotile variants of `{base}` take {sum} of 1000 cells"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Parse a `.etileset` file:
    /// `(texture: "tiles.png", tile_size: (16.0, 16.0), tiles: [(symbol: '#', name: "wall", atlas: Some((0, 0)))])`.
    pub fn from_ron(text: &str) -> Result<Self, SceneError> {
        let w: TileSetWire = ron::from_str(text).map_err(|e| SceneError::Parse(e.to_string()))?;
        let set = Self {
            texture: w.texture,
            filter: w.filter.into(),
            tile_size: Vec2::new(w.tile_size.0, w.tile_size.1),
            spacing: w.spacing,
            margin: w.margin,
            autotile: match w.autotile {
                Some(a) => Some(Autotile {
                    variants: a.variants,
                    ..Autotile::new(&a.edges).ok_or_else(|| {
                        SceneError::Parse(format!(
                            "autotile edges {:?}: 16 symbols, one per mask",
                            a.edges
                        ))
                    })?
                }),
                None => None,
            },
            tiles: w
                .tiles
                .into_iter()
                .map(|t| Tile {
                    symbol: t.symbol,
                    name: t.name,
                    atlas: t.atlas,
                    color: Color::new(t.color.0, t.color.1, t.color.2, t.color.3),
                    collides: t.collides,
                    casts_shadow: t.casts_shadow,
                })
                .collect(),
            texture_id: None,
        };
        set.validate()?;
        Ok(set)
    }

    pub fn to_ron(&self) -> String {
        let w = TileSetWire {
            texture: self.texture.clone(),
            filter: self.filter.into(),
            tile_size: (self.tile_size.x, self.tile_size.y),
            spacing: self.spacing,
            margin: self.margin,
            autotile: self.autotile.as_ref().map(|a| AutotileWire {
                edges: a.edges.iter().collect(),
                variants: a.variants.clone(),
            }),
            tiles: self
                .tiles
                .iter()
                .map(|t| TileWire {
                    symbol: t.symbol,
                    name: t.name.clone(),
                    atlas: t.atlas,
                    color: (t.color.r, t.color.g, t.color.b, t.color.a),
                    collides: t.collides,
                    casts_shadow: t.casts_shadow,
                })
                .collect(),
        };
        ron::ser::to_string_pretty(&w, ron::ser::PrettyConfig::default().new_line("\n".into()))
            .expect("a tile set always serializes")
    }

    /// Load `texture` through `assets` and keep its id. A set with no
    /// texture is left as is.
    pub fn load_texture(
        &mut self,
        assets: &AssetServer,
        rendering: &mut dyn RenderingServer,
    ) -> Result<(), AssetError> {
        if !self.texture.is_empty() {
            let id = assets.texture(&self.texture, rendering)?.get().id;
            if self.filter == TextureFilter::Nearest {
                rendering.set_texture_filter(id, self.filter);
            }
            self.texture_id = Some(id);
        }
        Ok(())
    }
}

impl Asset for TileSet {
    fn extensions() -> &'static [&'static str] {
        &["etileset"]
    }

    /// The data only; call [`TileSet::load_texture`] for the atlas.
    fn load(bytes: &[u8], _ctx: &mut AssetLoadContext) -> Result<Self, AssetError> {
        let text = std::str::from_utf8(bytes).map_err(|e| AssetError::Parse(e.to_string()))?;
        Self::from_ron(text).map_err(|e| AssetError::Parse(e.to_string()))
    }
}

// --- TileMap ---------------------------------------------------------

/// A grid of tile symbols drawn through a [`TileSet`]. Cell `(0, 0)` is
/// the top-left one, at the map's local origin; each cell is
/// `cell_size` local units. The `transform` (ADR-064) places the map in
/// its parent's space: `position` is cell `(0, 0)`'s corner there.
///
/// The cell helpers (`cell_to_world`, `world_to_cell`, `cell_rect`, …)
/// work in the **parent's space**, which is world space for a map with
/// no transformed ancestor. Rects are exact while the map is not
/// rotated; points always are.
///
/// Saved properties: `position`, `rotation`, `scale`, `cell_size`, `tile_set` (the set's
/// asset path), `rows` (one string per row, `' '` for empty) and
/// `modulate` (multiplies every tile), plus `visible` and `z` as the
/// scene entry's own fields.
///
/// In `ready`, with the loop's `AssetServer`, a set that names an atlas
/// without a loaded texture gets it (ADR-069).
#[derive(Debug, Clone)]
pub struct TileMap {
    name: String,
    pub transform: Transform2D,
    pub cell_size: Vec2,
    pub z: f32,
    pub visible: bool,
    /// Multiplies every tile's colour (`CanvasItem`).
    pub modulate: Color,
    /// The layers its colliding tiles sit on (ADR-070); `0`, the
    /// default, gives it no collision.
    pub collision_layer: u32,
    /// Whether its colliding tiles stop the light of a `Light2D` whose
    /// `shadows` are on (v0.4 L3, ADR-101): on by default, so walls cast
    /// shadows once a light asks. A map without a `collision_layer` has
    /// no colliding tiles, and casts none.
    pub casts_shadow: bool,
    /// Asset path of the tile set, saved with the scene; the loaded set
    /// is given with [`Self::set_tile_set`].
    pub tile_set_path: String,
    /// The shader it is drawn through (v0.4 L2, see [`crate::material`]).
    pub material: String,
    /// The values its parameters take, by name.
    pub material_params: MaterialParams,
    tile_set: Option<Arc<TileSet>>,
    /// Keeps the atlas loaded in `ready` cached.
    texture_handle: Option<Handle<Texture>>,
    width: usize,
    height: usize,
    cells: Vec<char>,
    material_slot: MaterialSlot,
}

impl Default for TileMap {
    fn default() -> Self {
        Self {
            name: "TileMap".into(),
            transform: Transform2D::IDENTITY,
            cell_size: Vec2::splat(32.0),
            z: 0.0,
            visible: true,
            modulate: Color::WHITE,
            collision_layer: 0,
            casts_shadow: true,
            tile_set_path: String::new(),
            material: String::new(),
            material_params: MaterialParams::default(),
            tile_set: None,
            texture_handle: None,
            width: 0,
            height: 0,
            cells: Vec::new(),
            material_slot: MaterialSlot::default(),
        }
    }
}

impl TileMap {
    /// An empty `width × height` map with `cell_size` cells.
    pub fn new(width: usize, height: usize, cell_size: Vec2) -> Self {
        Self {
            cell_size,
            width,
            height,
            cells: vec![EMPTY; width * height],
            ..Self::default()
        }
    }

    /// A map read from `rows` (see [`Self::set_rows`]).
    pub fn from_rows(rows: &[&str], cell_size: Vec2) -> Self {
        let mut map = Self::new(0, 0, cell_size);
        map.set_rows(rows);
        map
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub fn with_tile_set(mut self, set: Arc<TileSet>) -> Self {
        self.tile_set = Some(set);
        self
    }

    pub fn at(mut self, position: Vec2) -> Self {
        self.transform.position = position;
        self
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    // --- Cells ---

    /// The symbol at `(col, row)`; `None` when empty or out of bounds.
    pub fn cell(&self, col: usize, row: usize) -> Option<char> {
        self.index(col, row)
            .map(|i| self.cells[i])
            .filter(|c| *c != EMPTY)
    }

    /// Put `symbol` at `(col, row)` (`None` empties it). Returns `false`
    /// out of bounds or for a control character.
    pub fn set_cell(&mut self, col: usize, row: usize, symbol: Option<char>) -> bool {
        let symbol = symbol.unwrap_or(EMPTY);
        if symbol.is_control() {
            return false;
        }
        match self.index(col, row) {
            Some(i) => {
                self.cells[i] = symbol;
                true
            }
            None => false,
        }
    }

    /// The 4-neighbour mask of `(col, row)` under `rule`: up 1, right
    /// 2, down 4, left 8 for each neighbour that is terrain.
    pub fn terrain_mask(&self, rule: &Autotile, col: usize, row: usize) -> u8 {
        let is = |c: Option<usize>, r: Option<usize>| match (c, r) {
            (Some(c), Some(r)) => self.cell(c, r).is_some_and(|s| rule.contains(s)),
            _ => false,
        };
        (is(Some(col), row.checked_sub(1)) as u8)
            | (is(Some(col + 1), Some(row)) as u8) << 1
            | (is(Some(col), Some(row + 1)) as u8) << 2
            | (is(col.checked_sub(1), Some(row)) as u8) << 3
    }

    /// Paint terrain with `rule` (ADR-079): `on` makes `(col, row)`
    /// terrain, otherwise empties it; then it and its four neighbours
    /// that are terrain take the tile their neighbours call for. Cells
    /// that are not terrain are never changed. Returns the cells that
    /// changed.
    pub fn paint_terrain(
        &mut self,
        rule: &Autotile,
        col: usize,
        row: usize,
        on: bool,
    ) -> Vec<(usize, usize)> {
        let mut changed = Vec::new();
        if self.index(col, row).is_none() {
            return changed;
        }
        let was = self.cell(col, row);
        let now = if on { rule.edges[0] } else { EMPTY };
        if was != Some(now) && !(on && was.is_some_and(|s| rule.contains(s))) {
            self.set_cell(col, row, Some(now));
            changed.push((col, row));
        }
        let around = [
            Some((col, row)),
            row.checked_sub(1).map(|r| (col, r)),
            Some((col + 1, row)),
            Some((col, row + 1)),
            col.checked_sub(1).map(|c| (c, row)),
        ];
        for (c, r) in around.into_iter().flatten() {
            let Some(s) = self.cell(c, r) else { continue };
            if !rule.contains(s) {
                continue;
            }
            let pick = rule.pick(self.terrain_mask(rule, c, r), c, r);
            if pick != s {
                self.set_cell(c, r, Some(pick));
                if !changed.contains(&(c, r)) {
                    changed.push((c, r));
                }
            }
        }
        changed
    }

    /// Re-pick every terrain cell under `rule` (after the rule changed).
    pub fn retile(&mut self, rule: &Autotile) -> usize {
        let mut n = 0;
        for row in 0..self.height {
            for col in 0..self.width {
                let Some(s) = self.cell(col, row) else {
                    continue;
                };
                if rule.contains(s) {
                    let pick = rule.pick(self.terrain_mask(rule, col, row), col, row);
                    if pick != s {
                        self.set_cell(col, row, Some(pick));
                        n += 1;
                    }
                }
            }
        }
        n
    }

    /// Set every cell to `symbol`.
    pub fn fill(&mut self, symbol: Option<char>) {
        let s = symbol.filter(|c| !c.is_control()).unwrap_or(EMPTY);
        self.cells.fill(s);
    }

    /// Change the size, keeping what fits from the top-left; new cells
    /// are empty.
    pub fn resize(&mut self, width: usize, height: usize) {
        let mut cells = vec![EMPTY; width * height];
        for row in 0..height.min(self.height) {
            for col in 0..width.min(self.width) {
                cells[row * width + col] = self.cells[row * self.width + col];
            }
        }
        self.width = width;
        self.height = height;
        self.cells = cells;
    }

    /// Every non-empty cell, row by row: `(col, row, symbol)`.
    pub fn used_cells(&self) -> impl Iterator<Item = (usize, usize, char)> + '_ {
        let w = self.width.max(1);
        self.cells
            .iter()
            .enumerate()
            .filter(|(_, c)| **c != EMPTY)
            .map(move |(i, c)| (i % w, i / w, *c))
    }

    /// The columns and rows that can show on screen, through the node's
    /// transform and the camera (v0.4 Q1): all of them when the renderer
    /// does not know its visible area.
    fn cells_shown(
        &self,
        render: &dyn ember_servers::RenderingServer,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let to_screen = render.camera().to_affine() * render.transform();
        match render.visible_area() {
            Some(area) => self.cells_in(to_screen, area),
            None => (0..self.width, 0..self.height),
        }
    }

    /// The columns and rows whose cells may reach into `area`, where
    /// `to` maps the map's own space to `area`'s.
    fn cells_in(
        &self,
        to: Affine2,
        area: Rect,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let all = (0..self.width, 0..self.height);
        let size = self.cell_size;
        if to.matrix2.determinant().abs() < 1e-9 || size.x <= 0.0 || size.y <= 0.0 {
            return all;
        }
        let back = to.inverse();
        let (mut lo, mut hi) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for (x, y) in [(0.0, 0.0), (area.w, 0.0), (0.0, area.h), (area.w, area.h)] {
            let p = back.transform_point2(Vec2::new(area.x + x, area.y + y)) / size;
            lo = lo.min(p);
            hi = hi.max(p);
        }
        // A cell of margin: rounding must never drop a tile at the edge.
        let span = |lo: f32, hi: f32, len: usize| {
            let from = (lo.floor() - 1.0).max(0.0) as usize;
            let to = (hi.ceil() + 1.0).max(0.0) as usize;
            from.min(len)..to.min(len)
        };
        (span(lo.x, hi.x, self.width), span(lo.y, hi.y, self.height))
    }

    /// One string per row, trailing empty cells kept (every row is
    /// `width` characters).
    pub fn rows(&self) -> Vec<String> {
        self.cells
            .chunks(self.width.max(1))
            .take(self.height)
            .map(|r| r.iter().collect())
            .collect()
    }

    /// Replace the cells with `rows`: the map becomes as wide as the
    /// longest row (shorter rows are padded with empty cells) and as tall
    /// as `rows`. Control characters read as empty.
    pub fn set_rows<S: AsRef<str>>(&mut self, rows: &[S]) {
        let width = rows
            .iter()
            .map(|r| r.as_ref().chars().count())
            .max()
            .unwrap_or(0);
        let mut cells = vec![EMPTY; width * rows.len()];
        for (y, r) in rows.iter().enumerate() {
            for (x, c) in r.as_ref().chars().enumerate() {
                if !c.is_control() {
                    cells[y * width + x] = c;
                }
            }
        }
        self.width = width;
        self.height = if width == 0 { 0 } else { rows.len() };
        if width == 0 {
            cells.clear();
        }
        self.cells = cells;
    }

    // --- Tile set ---

    pub fn set_tile_set(&mut self, set: Arc<TileSet>) {
        self.tile_set = Some(set);
    }

    pub fn tile_set(&self) -> Option<&TileSet> {
        self.tile_set.as_deref()
    }

    /// The tile drawn at `(col, row)`, when the cell is used and the set
    /// knows its symbol.
    pub fn tile_at(&self, col: usize, row: usize) -> Option<&Tile> {
        self.tile_set()?.tile(self.cell(col, row)?)
    }

    // --- Cell <-> world ---

    /// The parent-space rectangle of `(col, row)` (any cell, in bounds
    /// or not).
    pub fn cell_rect(&self, col: usize, row: usize) -> Rect {
        let p = self.cell_to_world(col, row);
        let size = self.cell_size * self.transform.scale;
        Rect::new(p.x, p.y, size.x, size.y)
    }

    /// `(col, row)`'s rectangle in the map's own space.
    pub fn local_cell_rect(&self, col: usize, row: usize) -> Rect {
        let p = Vec2::new(col as f32, row as f32) * self.cell_size;
        Rect::new(p.x, p.y, self.cell_size.x, self.cell_size.y)
    }

    /// The parent-space position of `(col, row)`'s top-left corner.
    pub fn cell_to_world(&self, col: usize, row: usize) -> Vec2 {
        self.transform
            .apply(Vec2::new(col as f32, row as f32) * self.cell_size)
    }

    /// The parent-space position of `(col, row)`'s centre.
    pub fn cell_center(&self, col: usize, row: usize) -> Vec2 {
        self.transform
            .apply((Vec2::new(col as f32, row as f32) + 0.5) * self.cell_size)
    }

    /// The cell under the parent-space point `world`, or `None` outside
    /// the map (or with a non-positive `cell_size`). A point on a shared
    /// edge belongs to the cell right / below it.
    pub fn world_to_cell(&self, world: Vec2) -> Option<(usize, usize)> {
        let local = self.transform.to_affine().inverse().transform_point2(world);
        self.local_to_cell(local)
    }

    /// The cell under `local`, a point in the map's own space.
    pub fn local_to_cell(&self, local: Vec2) -> Option<(usize, usize)> {
        if self.cell_size.x <= 0.0 || self.cell_size.y <= 0.0 {
            return None;
        }
        let local = local / self.cell_size;
        if local.x < 0.0 || local.y < 0.0 {
            return None;
        }
        let (col, row) = (local.x.floor() as usize, local.y.floor() as usize);
        (col < self.width && row < self.height).then_some((col, row))
    }

    /// The colliding cells (ADR-070), merged into horizontal runs, in
    /// the map's own space: one rectangle per run of neighbouring cells
    /// in a row whose tile `collides`. Merging keeps a body sliding along
    /// a floor from catching on the seams between cells. Empty without
    /// a tile set.
    pub fn collision_runs(&self) -> Vec<Rect> {
        let Some(set) = self.tile_set() else {
            return Vec::new();
        };
        let collides = |c: Option<char>| c.and_then(|c| set.tile(c)).is_some_and(|t| t.collides);
        let mut runs = Vec::new();
        for row in 0..self.height {
            let mut col = 0;
            while col < self.width {
                if !collides(self.cell(col, row)) {
                    col += 1;
                    continue;
                }
                let start = col;
                while col < self.width && collides(self.cell(col, row)) {
                    col += 1;
                }
                runs.push(Rect::new(
                    start as f32 * self.cell_size.x,
                    row as f32 * self.cell_size.y,
                    (col - start) as f32 * self.cell_size.x,
                    self.cell_size.y,
                ));
            }
        }
        runs
    }

    /// The whole map's parent-space rectangle.
    pub fn bounds(&self) -> Rect {
        let p = self.transform.position;
        let size = Vec2::new(self.width as f32, self.height as f32)
            * self.cell_size
            * self.transform.scale;
        Rect::new(p.x, p.y, size.x, size.y)
    }

    fn index(&self, col: usize, row: usize) -> Option<usize> {
        (col < self.width && row < self.height).then(|| row * self.width + col)
    }
}

impl Object for TileMap {
    fn class_name() -> &'static str {
        "TileMap"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

const PROPERTIES: &[&str] = &[
    "position",
    "rotation",
    "scale",
    "cell_size",
    "tile_set",
    "rows",
    "modulate",
    "collision_layer",
    "casts_shadow",
    "material",
    "material_params",
    "visible",
    "z",
];

impl NodeName for TileMap {
    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn property_list(&self) -> &'static [&'static str] {
        PROPERTIES
    }

    fn get_property(&self, key: &str) -> Option<Variant> {
        Some(match key {
            "position" => Variant::Vec2(self.transform.position),
            "rotation" => self.transform.rotation.to_variant(),
            "scale" => Variant::Vec2(self.transform.scale),
            "cell_size" => Variant::Vec2(self.cell_size),
            "tile_set" => Variant::String(self.tile_set_path.clone()),
            "rows" => Variant::Array(self.rows().into_iter().map(Variant::String).collect()),
            "modulate" => Variant::Color(self.modulate),
            "collision_layer" => self.collision_layer.to_variant(),
            "casts_shadow" => Variant::Bool(self.casts_shadow),
            "material" => Variant::String(self.material.clone()),
            "material_params" => self.material_params.to_variant(),
            "visible" => Variant::Bool(self.visible),
            "z" => Variant::Float(f64::from(self.z)),
            _ => return None,
        })
    }

    fn set_property(&mut self, key: &str, value: &Variant) -> bool {
        match (key, value) {
            ("position", Variant::Vec2(v)) => self.transform.position = *v,
            ("rotation", v) if v.as_f64().is_some() => {
                self.transform.rotation = v.as_f64().unwrap_or_default() as f32
            }
            ("scale", Variant::Vec2(v)) => self.transform.scale = *v,
            ("cell_size", Variant::Vec2(v)) => self.cell_size = *v,
            ("tile_set", Variant::String(s)) => self.tile_set_path = s.clone(),
            ("rows", Variant::Array(items)) => {
                let mut rows = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Variant::String(s) => rows.push(s.as_str()),
                        _ => return false,
                    }
                }
                self.set_rows(&rows);
            }
            ("modulate", Variant::Color(c)) => self.modulate = *c,
            ("collision_layer", v) => match u32::from_variant(v) {
                Some(layer) => self.collision_layer = layer,
                None => return false,
            },
            ("casts_shadow", Variant::Bool(b)) => self.casts_shadow = *b,
            ("visible", Variant::Bool(b)) => self.visible = *b,
            ("material", Variant::String(s)) => self.material = s.clone(),
            ("material_params", v) => match MaterialParams::from_variant(v) {
                Some(p) => self.material_params = p,
                None => return false,
            },
            ("z", Variant::Float(f)) => self.z = *f as f32,
            ("z", Variant::Int(i)) => self.z = *i as f32,
            _ => return false,
        }
        true
    }

    fn property_hint(&self, _key: &str) -> PropertyHint {
        PropertyHint::None
    }

    fn property_doc(&self, key: &str) -> &'static str {
        match key {
            "position" => "Where the map's top-left cell is, in pixels from its parent's origin.",
            "cell_size" => "The width and height of one cell, in pixels.",
            "tile_set" => {
                "The tile set file (.etileset): its symbols and the picture they come from."
            }
            "rows" => {
                "The map, one text per row: each symbol is a tile of the set, a space is empty."
            }
            "modulate" => "Tints every tile: white keeps their colours, and its alpha fades them.",
            "collision_layer" => {
                "The layers its solid tiles are on, as bits (1, 2, 4…). 0: bodies pass through."
            }
            _ => crate::common_property_doc(key),
        }
    }

    fn transform(&self) -> Option<&Transform2D> {
        Some(&self.transform)
    }

    fn transform_mut(&mut self) -> Option<&mut Transform2D> {
        Some(&mut self.transform)
    }
}

impl Node for TileMap {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn material(&self) -> Option<MaterialRef<'_>> {
        Some(MaterialRef {
            name: &self.material,
            params: &self.material_params,
            slot: &self.material_slot,
            shading: Shading::Layer(self.local_bounds()),
        })
    }

    fn material_params_mut(&mut self) -> Option<&mut MaterialParams> {
        Some(&mut self.material_params)
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
    }

    fn casts_shadow(&self) -> bool {
        self.casts_shadow && self.collision_layer != 0 && self.tile_set.is_some()
    }

    /// The faces of its colliding cells that may reach into the light:
    /// each edge between a colliding cell and one that is not, merged
    /// along a row or a column, so a wall is lit evenly on its face and
    /// light that comes in goes on through it (ADR-101). A cell the light
    /// stands in counts as open: a lamp set in a wall shines out of it.
    /// A tile whose `casts_shadow` is off counts as open too (ADR-105).
    fn occluders(&self, space: Affine2, light: &Light, out: &mut Outlines) {
        let Some(set) = self.tile_set() else { return };
        if self.cell_size.x <= 0.0 || self.cell_size.y <= 0.0 {
            return;
        }
        let det = space.matrix2.determinant();
        if !det.is_finite() || det.abs() < 1e-9 {
            return;
        }
        let lamp = space
            .inverse()
            .transform_point2(light.center)
            .div_euclid(self.cell_size);
        let solid = |col: i64, row: i64| {
            if col < 0 || row < 0 || (col as f32, row as f32) == (lamp.x, lamp.y) {
                return false;
            }
            self.cell(col as usize, row as usize)
                .and_then(|c| set.tile(c))
                .is_some_and(Tile::casts)
        };
        // Solid on the right of a to b, as `Outlines::push_edge` wants;
        // a mirrored map turns it the other way.
        let mut edge = |a: Vec2, b: Vec2| {
            let (a, b) = (
                space.transform_point2(a * self.cell_size),
                space.transform_point2(b * self.cell_size),
            );
            if det > 0.0 {
                out.push_edge(a, b)
            } else {
                out.push_edge(b, a)
            }
        };
        let (cols, rows) = self.cells_in(space, light.bounds());
        if cols.is_empty() || rows.is_empty() {
            return;
        }
        let (c0, c1) = (cols.start as i64, cols.end as i64);
        let (r0, r1) = (rows.start as i64, rows.end as i64);
        // Horizontal faces, on the line between row `r - 1` and row `r`.
        face_runs(
            r0..=r1,
            c0..c1,
            |r, c| (solid(c, r - 1), solid(c, r)),
            |r, from, to, above| {
                let (a, b) = (
                    Vec2::new(from as f32, r as f32),
                    Vec2::new(to as f32, r as f32),
                );
                // Solid above: the face looks down, and runs back.
                if above { edge(b, a) } else { edge(a, b) }
            },
        );
        // Vertical faces, on the line between column `c - 1` and `c`.
        face_runs(
            c0..=c1,
            r0..r1,
            |c, r| (solid(c - 1, r), solid(c, r)),
            |c, from, to, left| {
                let (a, b) = (
                    Vec2::new(c as f32, from as f32),
                    Vec2::new(c as f32, to as f32),
                );
                // Solid on the left: the face looks right, and runs down.
                if left { edge(a, b) } else { edge(b, a) }
            },
        );
    }

    fn local_bounds(&self) -> Option<Rect> {
        Some(Rect::new(
            0.0,
            0.0,
            self.width as f32 * self.cell_size.x,
            self.height as f32 * self.cell_size.y,
        ))
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn visible(&self) -> bool {
        self.visible
    }

    /// Load the set's atlas through the loop's `AssetServer` if it names
    /// one that is not loaded (ADR-069).
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.material_slot.sync(ctx, &self.name, &self.material);
        let Some(set) = &self.tile_set else { return };
        if set.texture_id.is_some() || set.texture.is_empty() {
            return;
        }
        let path = set.texture.clone();
        if let Some(handle) = crate::library::load_texture(ctx, &self.name, &path, set.filter) {
            let id = handle.get().id;
            Arc::make_mut(self.tile_set.as_mut().expect("checked above")).texture_id = Some(id);
            self.texture_handle = Some(handle);
        }
    }

    /// Row by row, top-left first. A cell whose symbol the set does not
    /// know, or every cell without a set, draws nothing.
    fn draw(&self, ctx: &mut DrawContext) {
        let Some(set) = self.tile_set() else { return };
        let (cols, rows) = self.cells_shown(ctx.render());
        for (col, row) in rows.flat_map(|row| cols.clone().map(move |col| (col, row))) {
            let symbol = self.cells[row * self.width + col];
            if symbol == EMPTY {
                continue;
            }
            let Some(tile) = set.tile(symbol) else {
                continue;
            };
            let dst = self.local_cell_rect(col, row);
            let color = crate::library::tint(tile.color, self.modulate);
            match (set.texture_id, tile.atlas) {
                (Some(tex), Some((c, r))) => {
                    ctx.render()
                        .draw_sprite(tex, dst, Some(set.region(c, r)), color)
                }
                _ => ctx.render().draw_rect(dst, color),
            }
        }
    }
}

/// The faces on each of `lines`, merged into runs along it: where one
/// side of the line is solid and the other is not (`sides(line, i)`),
/// and the same side all along. `emit(line, from, to, first)` gets each
/// run, `first` when the solid side is the line's lower-numbered one.
fn face_runs(
    lines: std::ops::RangeInclusive<i64>,
    along: std::ops::Range<i64>,
    sides: impl Fn(i64, i64) -> (bool, bool),
    mut emit: impl FnMut(i64, i64, i64, bool),
) {
    for line in lines {
        let mut run: Option<(i64, bool)> = None;
        for i in along.start..=along.end {
            let side = match (i < along.end).then(|| sides(line, i)) {
                Some((true, false)) => Some(true),
                Some((false, true)) => Some(false),
                _ => None,
            };
            if let Some((from, first)) = run
                && side != Some(first)
            {
                emit(line, from, i, first);
                run = None;
            }
            if run.is_none() {
                run = side.map(|first| (i, first));
            }
        }
    }
}
