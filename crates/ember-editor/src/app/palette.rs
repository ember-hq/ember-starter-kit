//! The tile palette (ADR-055): a strip over the bottom of the preview,
//! shown while the selection is a `TileMap`. It holds the brush tools
//! (Select, Paint, Erase, Pick), a Terrain switch when the map's set has
//! an autotile rule (ADR-079), and one button per tile of the map's set,
//! each with its colour swatch, wrapped into rows that scroll when a
//! large set needs more (a big set shows symbols only). Clicks become
//! `CommandRequested(Tool | Tile | TerrainBrush)`; the painting itself
//! is done by `EditorApp` on the preview.

use super::style::{self, ROW_H, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, node_mut, pin_panel, set_visible,
};
use crate::Document;
use ember_core::Color;
use ember_core::math::Rect;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// Height of the palette strip: the tools row and three rows of tiles.
pub const PALETTE_H: f32 = 2.0 * space::SM + 4.0 * ROW_H + 3.0 * space::ROW_GAP;
/// Tile rows shown before the list scrolls.
const TILE_ROWS: f32 = 3.0;
const NO_SET: &str = "No tile set: name an .etileset in `tile_set`";
/// A set with more tiles than this shows their symbols only.
const NAMED_UP_TO: usize = 12;
const SWATCH: f32 = 12.0;
/// The "TOOLS" / "TILES" captions' column.
const CAPTION_W: f32 = 48.0;

/// What a click on the preview does while a `TileMap` is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Clicks select nodes, as without a map (the brush is off).
    #[default]
    Select,
    /// Left drag paints the current tile; right drag erases.
    Paint,
    /// Left drag erases.
    Erase,
    /// A click makes the cell's tile the current one, then paints.
    Pick,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Select, Tool::Paint, Tool::Erase, Tool::Pick];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Paint => "Paint",
            Tool::Erase => "Erase",
            Tool::Pick => "Pick",
        }
    }

    /// The tool's shortcut.
    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "Esc",
            Tool::Paint => "B",
            Tool::Erase => "E",
            Tool::Pick => "I",
        }
    }
}

/// The palette's area: under the preview, at the bottom of the centre
/// column (the preview shrinks while it shows).
pub fn palette_rect(layout: &EditorLayout) -> Rect {
    layout.palette_strip()
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorPalette"]
pub struct Palette {
    pub name: String,
    pub panel: NodeId,
    /// `(button, tool)`.
    pub tools: Vec<(NodeId, Tool)>,
    /// Paint and erase terrain with the set's autotile rule (shown only
    /// when the set has one).
    pub terrain: NodeId,
    /// The rows of tile buttons (a column of rows in a scroll box),
    /// rebuilt when the map, its set or the strip's width changes.
    pub list: NodeId,
    /// `(button, symbol)` per tile.
    pub tiles: Vec<(NodeId, char)>,
    /// The rows spawned in `list`, to despawn on a rebuild.
    pub entries: Vec<NodeId>,
    /// "no tile set" note, shown when the map has none.
    pub note: NodeId,
    /// The map, symbols and width (whole pixels) the tile rows were
    /// built for.
    pub shown: Option<(NodeId, Vec<char>, u32)>,
}

impl Palette {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(style::palette().chrome)
                .with_border(1.0, Some(style::palette().line))
                .with_padding(space::xy(space::PANEL_PAD, space::SM)),
        );
        // The column fills the strip, so the tile rows get its width.
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        let bar = add(tree, column, HBox::new().with_spacing(space::XXS));
        add(
            tree,
            bar,
            style::caption("Tools").with_min_size(Vec2::new(CAPTION_W, ROW_H)),
        );
        let tools = Tool::ALL
            .into_iter()
            .map(|t| {
                let b = Button::new(t.label())
                    .flat()
                    .with_hint(t.key())
                    .with_min_size(Vec2::new(0.0, ROW_H));
                (add(tree, bar, b), t)
            })
            .collect();
        let terrain = add(
            tree,
            bar,
            Button::new("Terrain")
                .flat()
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        let tiles_row = add(tree, column, HBox::new().with_spacing(space::XXS));
        add(
            tree,
            tiles_row,
            style::caption("Tiles").with_min_size(Vec2::new(CAPTION_W, ROW_H)),
        );
        let scroll = add(
            tree,
            tiles_row,
            ScrollContainer::new()
                .with_min_size(Vec2::new(
                    0.0,
                    TILE_ROWS * ROW_H + (TILE_ROWS - 1.0) * space::ROW_GAP,
                ))
                .expanding(),
        );
        let list = add(tree, scroll, VBox::new().with_spacing(space::ROW_GAP));
        let note = add(
            tree,
            tiles_row,
            Label::new(NO_SET)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        set_visible(tree, panel, false);
        let palette = Self {
            name: "Palette".into(),
            panel,
            tools,
            terrain,
            list,
            tiles: Vec::new(),
            entries: Vec::new(),
            note,
            shown: None,
        };
        palette.place(tree, layout);
        palette
    }

    /// Fit the strip to the bottom of `layout`'s centre column.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, palette_rect(layout), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show the palette for `map` (hide it for `None`), with `tool` and
    /// `tile` marked, and the Terrain switch `terrain` when the map's set
    /// has an autotile rule. `width` is the strip's: the tiles wrap in it.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &mut NodeContext,
        doc: &Document,
        map: Option<NodeId>,
        tool: Tool,
        tile: Option<char>,
        terrain: bool,
        width: f32,
    ) {
        let tree = ctx.tree();
        set_visible(tree, self.panel, map.is_some());
        let Some(map) = map else {
            return;
        };
        let set = doc.tile_map(map).and_then(|m| m.tile_set());
        let symbols: Vec<char> =
            set.map_or_else(Vec::new, |s| s.tiles.iter().map(|t| t.symbol).collect());
        if let Some(l) = node_mut::<Label>(tree, self.note) {
            // A hidden label still takes its room in the row: empty it so
            // the tiles get the width.
            l.base_mut().visible = set.is_none();
            l.text = if set.is_none() {
                NO_SET.into()
            } else {
                String::new()
            };
        }
        let key = (map, symbols.clone(), width.max(0.0) as u32);
        if self.shown.as_ref() != Some(&key) {
            for &e in &self.entries {
                ctx.despawn(e);
            }
            self.entries.clear();
            self.tiles.clear();
            if let Some(set) = doc.tile_map(map).and_then(|m| m.tile_set()) {
                let named = set.tiles.len() <= NAMED_UP_TO;
                // The room right of the caption, inside the padding.
                let room = width - 2.0 * space::PANEL_PAD - CAPTION_W - space::XXS - space::MD;
                let mut row: Option<NodeId> = None;
                let mut used = 0.0;
                let gap = if named { space::SM } else { space::XXS };
                for t in &set.tiles {
                    let text = if named {
                        tile_text(t.symbol, &t.name)
                    } else {
                        t.symbol.to_string()
                    };
                    let w = entry_width(ctx, &text, named);
                    let target = match row {
                        Some(r) if used + w <= room => r,
                        _ => {
                            let r = ctx.spawn_child(self.list, HBox::new().with_spacing(gap));
                            self.entries.push(r);
                            used = 0.0;
                            r
                        }
                    };
                    row = Some(target);
                    used += w + gap;
                    // A named tile gets its colour swatch; a big set's
                    // symbols go bare, to fit more in a row.
                    let parent = if named {
                        let entry = ctx.spawn_child(
                            target,
                            HBox::new().with_padding(Margins::new(0.0, space::SM, 0.0, space::SM)),
                        );
                        ctx.spawn_child(
                            entry,
                            Panel::new()
                                .with_background(t.color)
                                .with_border(1.0, Some(Color::new(1.0, 1.0, 1.0, 0.35)))
                                .with_min_size(Vec2::splat(SWATCH)),
                        );
                        entry
                    } else {
                        target
                    };
                    let b = ctx.spawn_child(
                        parent,
                        Button::new(text)
                            .flat()
                            .with_min_size(Vec2::new(0.0, ROW_H)),
                    );
                    self.tiles.push((b, t.symbol));
                }
            }
            self.shown = Some(key);
        }
        let has_rule = doc.autotile(map).is_some();
        let tree = ctx.tree();
        if let Some(b) = node_mut::<Button>(tree, self.terrain) {
            b.base_mut().visible = has_rule;
            b.set_selected(has_rule && terrain);
        }
        for &(b, t) in &self.tools {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(t == tool);
            }
        }
        for &(b, c) in &self.tiles {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(Some(c) == tile);
            }
        }
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        if let Some(&(_, t)) = self.tools.iter().find(|(b, _)| *b == button) {
            return Some(EditorCommand::Tool(t));
        }
        if button == self.terrain {
            return Some(EditorCommand::TerrainBrush);
        }
        self.tiles
            .iter()
            .find(|(b, _)| *b == button)
            .map(|&(_, c)| EditorCommand::Tile(c))
    }
}

/// How wide a tile entry is: its flat button around `text` as the
/// backend's font measures it, and for a named tile its swatch and
/// padding. The rows wrap on it.
fn entry_width(ctx: &mut NodeContext, text: &str, named: bool) -> f32 {
    let theme = style::theme();
    let text_w = ctx.render().measure_text(text, theme.font_size).width;
    let button = text_w + 2.0 * theme.button_padding.x;
    if named {
        6.0 + SWATCH + 2.0 + button + 6.0
    } else {
        button
    }
}

fn tile_text(symbol: char, name: &str) -> String {
    if name.is_empty() {
        format!("{symbol}")
    } else {
        format!("{symbol}  {name}")
    }
}

impl ember_scene::Node for Palette {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = node_mut::<Palette>(ctx.tree(), me).and_then(|p| p.on_click(ev.button));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
    }
}
