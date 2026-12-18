//! The tile set editor (v0.3 F2, ADR-079): an `.etileset` edited over
//! the preview, behind the toolbar's Tiles tab.
//!
//! ```text
//! tiles/skin_ash.etileset •                     Undo  Redo  Save  ×
//! ATLAS            ┌──────────────────────┐   TILE
//! Texture  [art/…] │ A  B  C  D  E  F  …  │   Symbol  [A]   Name [skin_ash_0]
//! Tile     [12][12]│ Q  R  S  d  T  e  …  │   Collides ✓    Clear cell
//! Spacing  [2]     │ the atlas, each cell │   AUTOTILE ✓
//! Margin   [1]     │ labelled with the    │   ┌─┬─┬─┬─┐  the 16 neighbour
//! Pixel art ✓      │ symbol drawing it    │   ├─┼─┼─┼─┤  cases, each with
//! TILES            │                      │   └─┴─┴─┴─┘  its tile
//! A skin_ash_0 …   └──────────────────────┘   Variants [P>Q 12, …]
//! ```
//!
//! A click on an atlas cell gives the selected tile that cell. With an
//! autotile slot selected, a click on a tile (in the list or the atlas)
//! puts it in the slot and moves to the next one. `EditorApp` holds the
//! file (`TileDraft`).

use super::atlas::{AtlasView, CellPicked, editor_control};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, add, is_shown, node_mut, pin_panel, set_label,
    set_visible,
};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::MouseButton;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree, TileSet};
use ember_servers::TextureId;
use ember_ui::prelude::*;
use glam::Vec2;
use std::sync::Mutex;

/// A field of the tile set editor, applied on Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileField {
    Texture,
    TileW,
    TileH,
    Spacing,
    Margin,
    /// `x` or `x name`: a new tile.
    NewTile,
    Symbol,
    Name,
    Variants,
}

/// A slot of the autotile grid was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotPicked {
    pub view: NodeId,
    pub slot: usize,
}

const SLOT: f32 = 44.0;
const GAP: f32 = space::XS;

/// The 16 neighbour cases of an autotile rule, each drawn with its
/// tile and bars on the sides where the neighbour is terrain.
pub struct AutotileGrid {
    name: String,
    base: ControlBase,
    pub texture: Option<TextureId>,
    /// Each slot's tile region in the texture, if its tile has one.
    pub regions: [Option<Rect>; 16],
    /// Each slot's symbol.
    pub symbols: [char; 16],
    pub selected: Option<usize>,
    origin: Mutex<Vec2>,
}

impl AutotileGrid {
    pub fn new() -> Self {
        Self {
            name: "AutotileGrid".into(),
            base: ControlBase::new(),
            texture: None,
            regions: [None; 16],
            symbols: [' '; 16],
            selected: None,
            origin: Mutex::new(Vec2::ZERO),
        }
    }

    /// Slot `i`'s rectangle on screen: masks in reading order, 4 a row.
    pub fn slot_rect(&self, i: usize) -> Rect {
        let o = *self.origin.lock().unwrap_or_else(|e| e.into_inner());
        Rect::new(
            o.x + (i % 4) as f32 * (SLOT + GAP),
            o.y + (i / 4) as f32 * (SLOT + GAP),
            SLOT,
            SLOT,
        )
    }

    /// The grid's own size.
    pub fn size() -> Vec2 {
        Vec2::splat(4.0 * SLOT + 3.0 * GAP)
    }
}

impl Default for AutotileGrid {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(AutotileGrid, "EditorAutotileGrid");

impl Control for AutotileGrid {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        if let Some(slot) = (0..16).find(|&i| self.slot_rect(i).contains(pos)) {
            self.base.emit(move |view| SlotPicked { view, slot });
        }
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let rect = self.rect();
        *self.origin.lock().unwrap_or_else(|e| e.into_inner()) = Vec2::new(rect.x, rect.y);
        let theme = ui.theme().clone();
        let small = theme.font_size_small;
        for i in 0..16 {
            let r = self.slot_rect(i);
            ui.draw_background(r, style::palette().scene_view);
            let inner = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 16.0);
            match (self.texture, self.regions[i]) {
                (Some(t), Some(src)) => ui.render().draw_sprite(t, inner, Some(src), Color::WHITE),
                _ => ui.draw_text(
                    &self.symbols[i].to_string(),
                    Vec2::new(inner.x + 8.0, inner.y + inner.h / 2.0 + 5.0),
                    theme.font_size,
                    theme.text,
                ),
            }
            // A bar on each side whose neighbour is terrain.
            let bar = Color::new(
                style::palette().accent.r,
                style::palette().accent.g,
                style::palette().accent.b,
                0.85,
            );
            if i & 1 != 0 {
                ui.draw_background(Rect::new(r.x + 8.0, r.y + 1.0, r.w - 16.0, 4.0), bar);
            }
            if i & 2 != 0 {
                ui.draw_background(Rect::new(r.x + r.w - 5.0, r.y + 8.0, 4.0, r.h - 16.0), bar);
            }
            if i & 4 != 0 {
                ui.draw_background(Rect::new(r.x + 8.0, r.y + r.h - 5.0, r.w - 16.0, 4.0), bar);
            }
            if i & 8 != 0 {
                ui.draw_background(Rect::new(r.x + 1.0, r.y + 8.0, 4.0, r.h - 16.0), bar);
            }
            let on = self.selected == Some(i);
            ui.draw_border(
                r,
                if on { 2.0 } else { 1.0 },
                if on {
                    style::palette().accent
                } else {
                    style::palette().line
                },
            );
            ui.draw_text(
                &format!("{i}"),
                Vec2::new(r.x + 2.0, r.y + small),
                small - 1.0,
                theme.text_dim,
            );
        }
    }
}

ember_ui::control_node!(AutotileGrid);

/// What the panel shows, from `EditorApp`'s draft.
#[derive(Debug, Clone, PartialEq)]
pub struct TileShow {
    pub title: String,
    pub note: String,
    pub set: TileSet,
    pub tile: Option<usize>,
    pub slot: Option<usize>,
    pub texture: Option<(TextureId, Vec2)>,
    /// The atlas grid, in cells.
    pub grid: (u32, u32),
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorTilePanel"]
pub struct TilePanel {
    pub name: String,
    pub panel: NodeId,
    pub title: NodeId,
    pub undo: NodeId,
    pub redo: NodeId,
    pub save: NodeId,
    pub close: NodeId,
    pub fields: Vec<(NodeId, TileField)>,
    pub filter: NodeId,
    pub tile_list: NodeId,
    /// `(button, tile index)`.
    pub tiles: Vec<(NodeId, usize)>,
    pub add_tile: NodeId,
    pub remove_tile: NodeId,
    pub collides: NodeId,
    /// A colliding tile stops light, or lets it through (ADR-105).
    pub casts_shadow: NodeId,
    pub clear_atlas: NodeId,
    pub autotile: NodeId,
    pub grid: NodeId,
    pub atlas: NodeId,
    pub note: NodeId,
    pub shown: Option<TileShow>,
}

impl TilePanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            Panel::new()
                .with_background(style::palette().chrome)
                .with_border(1.0, Some(style::palette().line))
                .with_padding(space::panel()),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::SECTION_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        let head = add(tree, column, HBox::new().with_spacing(space::INLINE_GAP));
        let title = add(
            tree,
            head,
            Label::new("")
                .with_min_size(Vec2::new(0.0, CONTROL_H))
                .expanding(),
        );
        let small = |t: &str| {
            Button::new(t)
                .flat()
                .with_min_size(Vec2::new(0.0, CONTROL_H))
        };
        let undo = add(tree, head, small("Undo"));
        let redo = add(tree, head, small("Redo"));
        let save = add(tree, head, small("Save").with_hint(style::command_key("S")));
        let close = add(tree, head, small("×"));
        let body = add(
            tree,
            column,
            HBox::new().with_spacing(space::LG).expanding(),
        );

        let mut fields = Vec::new();
        let field_row = |tree: &mut NodeTree, parent: NodeId, caption: &str| {
            let row = add(tree, parent, HBox::new().with_spacing(space::LABEL_GAP));
            add(
                tree,
                row,
                Label::new(caption)
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(64.0, CONTROL_H)),
            );
            row
        };
        let input = |tree: &mut NodeTree, row: NodeId, w: f32| {
            add(
                tree,
                row,
                TextInput::new().with_min_size(Vec2::new(w, CONTROL_H)),
            )
        };

        // Left: the atlas fields and the tile list.
        let left = add(
            tree,
            body,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_min_size(Vec2::new(220.0, 0.0)),
        );
        add(tree, left, style::caption("Atlas"));
        let r = field_row(tree, left, "Texture");
        fields.push((input(tree, r, 148.0), TileField::Texture));
        let r = field_row(tree, left, "Tile");
        fields.push((input(tree, r, 54.0), TileField::TileW));
        add(
            tree,
            r,
            Label::new("×").with_min_size(Vec2::new(0.0, CONTROL_H)),
        );
        fields.push((input(tree, r, 54.0), TileField::TileH));
        for (caption, what) in [
            ("Spacing", TileField::Spacing),
            ("Margin", TileField::Margin),
        ] {
            let r = field_row(tree, left, caption);
            fields.push((input(tree, r, 54.0), what));
        }
        let filter = add(tree, left, small("Pixel art (sharp)"));
        add(tree, left, style::caption("Tiles"));
        let r = add(tree, left, HBox::new().with_spacing(space::INLINE_GAP));
        fields.push((
            add(
                tree,
                r,
                TextInput::new()
                    .with_placeholder("x name")
                    .with_min_size(Vec2::new(96.0, CONTROL_H)),
            ),
            TileField::NewTile,
        ));
        let add_tile = add(tree, r, small("Add"));
        let remove_tile = add(tree, r, small("Remove"));
        let scroll = add(tree, left, ScrollContainer::new().expanding());
        let tile_list = add(tree, scroll, VBox::new().with_spacing(0.0));

        // Middle: the atlas.
        let atlas = add(
            tree,
            body,
            AtlasView::new()
                .with_min_size(Vec2::new(160.0, 160.0))
                .expanding(),
        );

        // Right: the tile and the autotile rule.
        let right = add(
            tree,
            body,
            VBox::new()
                .with_spacing(space::ROW_GAP)
                .with_min_size(Vec2::new(AutotileGrid::size().x + space::SM, 0.0)),
        );
        add(tree, right, style::caption("Tile"));
        let r = field_row(tree, right, "Symbol");
        fields.push((input(tree, r, 40.0), TileField::Symbol));
        let r = field_row(tree, right, "Name");
        fields.push((input(tree, r, 120.0), TileField::Name));
        let r = add(tree, right, HBox::new().with_spacing(space::INLINE_GAP));
        let collides = add(tree, r, small("Collides"));
        let casts_shadow = add(tree, r, small("Casts shadow"));
        let r = add(tree, right, HBox::new().with_spacing(space::INLINE_GAP));
        let clear_atlas = add(tree, r, small("No atlas cell"));
        add(tree, right, style::caption("Autotile"));
        let autotile = add(tree, right, small("Paint terrain with this set"));
        let grid = add(
            tree,
            right,
            AutotileGrid::new().with_min_size(AutotileGrid::size()),
        );
        let r = field_row(tree, right, "Variants");
        fields.push((
            add(
                tree,
                r,
                TextInput::new()
                    .with_placeholder("P>Q 12")
                    .with_min_size(Vec2::new(120.0, CONTROL_H)),
            ),
            TileField::Variants,
        ));
        add(
            tree,
            right,
            Label::new("Click a slot, then its tile")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim),
        );
        let note = add(
            tree,
            column,
            Label::new("")
                .with_size(theme.font_size_small + 1.0)
                .with_color(theme.text_dim)
                .with_min_size(Vec2::new(0.0, ROW_H - 4.0)),
        );
        set_visible(tree, panel, false);
        let p = Self {
            name: "TilePanel".into(),
            panel,
            title,
            undo,
            redo,
            save,
            close,
            fields,
            filter,
            tile_list,
            tiles: Vec::new(),
            add_tile,
            remove_tile,
            collides,
            casts_shadow,
            clear_atlas,
            autotile,
            grid,
            atlas,
            note,
            shown: None,
        };
        p.place(tree, layout);
        p
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, layout.preview(), layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.panel)
    }

    pub fn field(&self, what: TileField) -> NodeId {
        self.fields
            .iter()
            .find(|(_, w)| *w == what)
            .map(|(f, _)| *f)
            .unwrap_or(self.panel)
    }

    fn field_texts(show: &TileShow) -> Vec<(TileField, String)> {
        let s = &show.set;
        let tile = show.tile.and_then(|i| s.tiles.get(i));
        vec![
            (TileField::Texture, s.texture.clone()),
            (TileField::TileW, num(s.tile_size.x)),
            (TileField::TileH, num(s.tile_size.y)),
            (TileField::Spacing, num(s.spacing)),
            (TileField::Margin, num(s.margin)),
            (
                TileField::Symbol,
                tile.map(|t| t.symbol.to_string()).unwrap_or_default(),
            ),
            (
                TileField::Name,
                tile.map(|t| t.name.clone()).unwrap_or_default(),
            ),
            (
                TileField::Variants,
                s.autotile
                    .as_ref()
                    .map(crate::tilesets::variants_text)
                    .unwrap_or_default(),
            ),
        ]
    }

    pub fn sync(&mut self, ctx: &mut NodeContext, open: bool, show: Option<&TileShow>) {
        set_visible(ctx.tree(), self.panel, open);
        let Some(show) = show else { return };
        if self.shown.as_ref() == Some(show) {
            return;
        }
        let tree = ctx.tree();
        set_label(tree, self.title, show.title.as_str());
        set_label(tree, self.note, show.note.as_str());
        let before = self.shown.as_ref().map(Self::field_texts);
        for (i, (what, text)) in Self::field_texts(show).into_iter().enumerate() {
            if before.as_ref().is_some_and(|b| b[i].1 == text) {
                continue;
            }
            if let Some(f) = node_mut::<TextInput>(tree, self.field(what)) {
                f.set_text(text);
            }
        }
        let set = &show.set;
        let tile = show.tile.and_then(|i| set.tiles.get(i));
        for (id, on, enabled) in [
            (
                self.filter,
                set.filter == ember_servers::TextureFilter::Nearest,
                true,
            ),
            (
                self.collides,
                tile.is_some_and(|t| t.collides),
                tile.is_some(),
            ),
            // Only a colliding tile can cast.
            (
                self.casts_shadow,
                tile.is_some_and(|t| t.casts()),
                tile.is_some_and(|t| t.collides),
            ),
            (
                self.clear_atlas,
                false,
                tile.is_some_and(|t| t.atlas.is_some()),
            ),
            (self.remove_tile, false, tile.is_some()),
            (self.autotile, set.autotile.is_some(), !set.tiles.is_empty()),
            (self.undo, false, show.can_undo),
            (self.redo, false, show.can_redo),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_selected(on);
                if b.is_disabled() == enabled {
                    b.set_disabled(!enabled);
                }
            }
        }
        if let Some(f) = node_mut::<TextInput>(tree, self.field(TileField::Variants)) {
            f.base_mut().visible = set.autotile.is_some();
        }
        // The atlas: each cell labelled with the symbol drawing it.
        let (cols, rows) = show.grid;
        if let Some(a) = node_mut::<AtlasView>(tree, self.atlas) {
            a.texture = show.texture;
            a.cells = (0..rows)
                .flat_map(|r| (0..cols).map(move |c| (c, r)))
                .map(|(c, r)| set.region(c, r))
                .collect();
            a.labels = (0..rows)
                .flat_map(|r| (0..cols).map(move |c| (c, r)))
                .map(|cell| {
                    set.tiles
                        .iter()
                        .filter(|t| t.atlas == Some(cell))
                        .map(|t| t.symbol.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            let slot_tile = show
                .slot
                .and_then(|s| set.autotile.as_ref().map(|a| a.edges[s]))
                .and_then(|sym| set.tile(sym));
            a.marks = [
                tile.map(|t| (t, "tile".to_string())),
                slot_tile.map(|t| (t, format!("slot {}", show.slot.unwrap_or(0)))),
            ]
            .into_iter()
            .flatten()
            .filter_map(|(t, text)| {
                let (c, r) = t.atlas?;
                (c < cols && r < rows).then_some(((r * cols + c) as usize, text))
            })
            .collect();
        }
        if let Some(g) = node_mut::<AutotileGrid>(tree, self.grid) {
            g.base_mut().visible = set.autotile.is_some();
            g.texture = show.texture.map(|(t, _)| t);
            g.selected = show.slot;
            if let Some(rule) = &set.autotile {
                g.symbols = rule.edges;
                for (i, sym) in rule.edges.iter().enumerate() {
                    g.regions[i] = set
                        .tile(*sym)
                        .and_then(|t| t.atlas)
                        .map(|(c, r)| set.region(c, r));
                }
            }
        }
        // The tile list, rebuilt when the tiles or the selection changed.
        let names = |s: &TileShow| -> (Vec<(char, String)>, Option<usize>) {
            (
                s.set
                    .tiles
                    .iter()
                    .map(|t| (t.symbol, t.name.clone()))
                    .collect(),
                s.tile,
            )
        };
        if self.shown.as_ref().map(names) != Some(names(show)) {
            for &(b, _) in &self.tiles {
                ctx.despawn(b);
            }
            self.tiles.clear();
            for (i, t) in set.tiles.iter().enumerate() {
                let b = ctx.spawn_child(
                    self.tile_list,
                    Button::new(format!("{}  {}", t.symbol, t.name))
                        .flat()
                        .with_selected(show.tile == Some(i))
                        .with_min_size(Vec2::new(0.0, ROW_H)),
                );
                self.tiles.push((b, i));
            }
        }
        self.shown = Some(show.clone());
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&self, button: NodeId, tree: &NodeTree) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(&(_, i)) = self.tiles.iter().find(|(b, _)| *b == button) {
            return Some(C::SelectTile(i));
        }
        if button == self.add_tile {
            let text = tree
                .get_as::<TextInput>(self.field(TileField::NewTile))
                .map(|f| f.text().to_string())
                .unwrap_or_default();
            return Some(C::TileEdit(TileField::NewTile, text));
        }
        [
            (self.undo, C::UndoTiles),
            (self.redo, C::RedoTiles),
            (self.save, C::SaveTiles),
            (self.close, C::CloseTiles),
            (self.filter, C::ToggleTileFilter),
            (self.collides, C::ToggleCollides),
            (self.casts_shadow, C::ToggleTileShadow),
            (self.clear_atlas, C::ClearAtlas),
            (self.remove_tile, C::RemoveTile),
            (self.autotile, C::ToggleAutotile),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

fn num(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

impl ember_scene::Node for TilePanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let tree = ctx.tree();
            let command = tree
                .get_as::<TilePanel>(me)
                .and_then(|p| p.on_click(ev.button, tree));
            if let Some(command) = command {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let what = ctx.tree().get_as::<TilePanel>(me).and_then(|p| {
                p.fields
                    .iter()
                    .find(|(f, _)| *f == ev.input)
                    .map(|(_, w)| *w)
            });
            if let Some(what) = what {
                if what == TileField::NewTile
                    && let Some(f) = node_mut::<TextInput>(ctx.tree(), ev.input)
                {
                    f.set_text("");
                }
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::TileEdit(what, ev.text.clone()),
                });
            }
        });
        ctx.connect::<CellPicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = ctx
                .tree()
                .get_as::<TilePanel>(me)
                .is_some_and(|p| p.atlas == ev.view);
            if ours {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::PickCell(ev.cell),
                });
            }
        });
        ctx.connect::<SlotPicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = ctx
                .tree()
                .get_as::<TilePanel>(me)
                .is_some_and(|p| p.grid == ev.view);
            if ours {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::SelectSlot(ev.slot),
                });
            }
        });
    }
}
