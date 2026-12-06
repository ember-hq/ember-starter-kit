//! The tile palette (ADR-055): a strip over the bottom of the preview,
//! shown while the selection is a `TileMap`. It holds the brush tools
//! (Select, Paint, Erase, Pick) and one button per tile of the map's
//! set, each with its colour swatch. Clicks become
//! `CommandRequested(Tool | Tile)`; the painting itself is done by
//! `EditorApp` on the preview.

use super::style::{self, CHROME_BG, ROW_H, SEPARATOR};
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

/// Height of the palette strip.
pub const PALETTE_H: f32 = 72.0;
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

/// The palette's area, over the bottom of the preview.
pub fn palette_rect(layout: &EditorLayout) -> Rect {
    let preview = layout.preview();
    let h = PALETTE_H.min(preview.h);
    Rect::new(preview.x, preview.y + preview.h - h, preview.w, h)
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorPalette"]
pub struct Palette {
    pub name: String,
    pub panel: NodeId,
    /// `(button, tool)`.
    pub tools: Vec<(NodeId, Tool)>,
    /// The row of tile buttons, rebuilt when the map or its set changes.
    pub list: NodeId,
    /// `(button, symbol)` per tile.
    pub tiles: Vec<(NodeId, char)>,
    /// What each tile entry was spawned as: `(row hbox)`.
    pub entries: Vec<NodeId>,
    /// "no tile set" note, shown when the map has none.
    pub note: NodeId,
    /// The map and symbols the tile buttons show.
    pub shown: Option<(NodeId, Vec<char>)>,
}

impl Palette {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(CHROME_BG)
                .with_border(1.0, Some(SEPARATOR))
                .with_padding(Margins::new(8.0, 6.0, 8.0, 6.0)),
        );
        let column = add(tree, panel, VBox::new().with_spacing(4.0));
        let bar = add(tree, column, HBox::new().with_spacing(2.0));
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
        let tiles_row = add(tree, column, HBox::new().with_spacing(2.0));
        add(
            tree,
            tiles_row,
            style::caption("Tiles").with_min_size(Vec2::new(CAPTION_W, ROW_H)),
        );
        let list = add(tree, tiles_row, HBox::new().with_spacing(6.0));
        let note = add(
            tree,
            tiles_row,
            Label::new("No tile set: name an .etileset in `tile_set`")
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H)),
        );
        set_visible(tree, panel, false);
        let palette = Self {
            name: "Palette".into(),
            panel,
            tools,
            list,
            tiles: Vec::new(),
            entries: Vec::new(),
            note,
            shown: None,
        };
        palette.place(tree, layout);
        palette
    }

    /// Fit the strip to the bottom of `layout`'s preview.
    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, palette_rect(layout), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    /// Show the palette for `map` (hide it for `None`), with `tool` and
    /// `tile` marked.
    pub fn show(
        &mut self,
        ctx: &mut NodeContext,
        doc: &Document,
        map: Option<NodeId>,
        tool: Tool,
        tile: Option<char>,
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
            l.base_mut().visible = set.is_none();
        }
        if self.shown.as_ref() != Some(&(map, symbols.clone())) {
            for &e in &self.entries {
                ctx.despawn(e);
            }
            self.entries.clear();
            self.tiles.clear();
            if let Some(set) = doc.tile_map(map).and_then(|m| m.tile_set()) {
                for t in &set.tiles {
                    let entry = ctx.spawn_child(
                        self.list,
                        HBox::new().with_padding(Margins::new(0.0, 6.0, 0.0, 6.0)),
                    );
                    ctx.spawn_child(
                        entry,
                        Panel::new()
                            .with_background(t.color)
                            .with_border(1.0, Some(Color::new(1.0, 1.0, 1.0, 0.35)))
                            .with_min_size(Vec2::splat(SWATCH)),
                    );
                    let b = ctx.spawn_child(
                        entry,
                        Button::new(tile_text(t.symbol, &t.name))
                            .flat()
                            .with_min_size(Vec2::new(0.0, ROW_H)),
                    );
                    self.entries.push(entry);
                    self.tiles.push((b, t.symbol));
                }
            }
            self.shown = Some((map, symbols));
        }
        let tree = ctx.tree();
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
        self.tiles
            .iter()
            .find(|(b, _)| *b == button)
            .map(|&(_, c)| EditorCommand::Tile(c))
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
