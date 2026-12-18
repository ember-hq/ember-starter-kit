//! The one dialog shell every settings dialog is built on (v0.4 D7.7),
//! and the builders of its rows.
//!
//! ```text
//! ┌──────────────┬────────────────────────────────────────────┐
//! │ ▣ Title      │ Page title                               × │  header
//! │   subtitle   │ one-line hint                              │
//! │ [Search    ] ├────────────────────────────────────────────┤
//! │ ▸ Page one 3 │ SECTION                                    │
//! │   Page two   │ ┌────────────────────────────────────────┐ │  body
//! │   Later      │ │ Name                        [ field  ] │ │  (scrolls)
//! │              │ │ what it does                           │ │
//! │ footnote     │ └────────────────────────────────────────┘ │
//! │              ├────────────────────────────────────────────┤
//! │              │ ● 2 changes not saved yet  [Cancel] [Save] │  footer
//! └──────────────┴────────────────────────────────────────────┘
//! ```
//!
//! A centred card over a dimmed [scrim](Panel::scrim) that keeps the
//! keyboard inside (Tab never reaches the editor behind) and takes
//! every click. It grows with the window, [`MARGIN`] from its edges, up
//! to [`MAX_SIZE`], and never shrinks below [`MIN_SIZE`]; the page keeps
//! the same margins whether it scrolls or not (the scrollbar floats in
//! the right margin). The nav lists the pages (a page not built yet shows,
//! disabled, as "Coming later"); the search field filters the pages and
//! their rows. The owner decides what Cancel, the primary button and the
//! keys do ([`ShellAction`]); [`keys`] reads the shared ones (Esc,
//! Cmd+S, Return).
//!
//! Rows are built with [`Shell::section`], [`Shell::card`] and
//! [`Shell::row`]: a title, a description under it, and the control at
//! the right, as on the approved board. A row is a [`SettingRow`]: its
//! words take all the room the control leaves, and wrap to it.

use super::setting_row::SettingRow;
use super::style::{self, CONTROL_H, space};
use super::{add, is_shown, node_mut, place, set_label, set_visible};
use crate::icons::{Icon, IconSheet};
use ember_core::math::Rect;
use ember_input::{Input, Key};
use ember_scene::{NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

/// The most a settings dialog grows to, and the least it shrinks to.
pub const MAX_SIZE: Vec2 = Vec2::new(1080.0, 780.0);
pub const MIN_SIZE: Vec2 = Vec2::new(720.0, 440.0);
/// The room it leaves around it, in a window too small for its most.
pub const MARGIN: f32 = space::XXL;
/// The nav's width, the header's and footer's heights: the footer's
/// buttons sit [`space::LG`] from its edges.
pub const NAV_W: f32 = 224.0;
pub const HEADER_H: f32 = 2.0 * space::XXL;
pub const FOOTER_H: f32 = FIELD_H + 2.0 * space::LG;
/// The nav's inset from the card's edges: its tile centred on the
/// header's height, its rows [`space::MD`] from the sides.
pub const NAV_PAD: f32 = space::MD;
/// The nav's title tile.
const TILE: f32 = space::XXL;
/// The card's corners.
pub const RADIUS: f32 = 14.0;
/// The width of a field in a row (less on a narrow dialog).
pub const FIELD_W: f32 = 320.0;
/// Room left and right of the page's content, the header's and the
/// footer's: the scrollbar floats in the right one. Every dialog's
/// padding, [`space::DIALOG_PAD`].
pub const PAGE_PAD: f32 = space::DIALOG_PAD;

/// A dialog's or a page's title, in the theme's type scale
/// ([`TextRole::Title`]: SemiBold, the strongest colour). Every dialog
/// title and page title comes through here; the rest of a dialog's
/// words take the other roles (Heading, Secondary, Caption, Section).
pub fn title_label(text: impl Into<String>) -> Label {
    Label::new(text).with_role(TextRole::Title)
}

/// `text` cut into lines of at most `max` characters, at spaces.
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let fits = line.is_empty() || line.chars().count() + 1 + word.chars().count() <= max;
        if !fits {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// One page of a shell: its name in the nav, its icon, the hint under
/// its title, and whether it is built yet (else "Coming later").
#[derive(Debug, Clone, PartialEq)]
pub struct PageSpec {
    pub label: &'static str,
    pub icon: Icon,
    pub hint: &'static str,
    pub ready: bool,
}

/// What a click in the shell's own controls asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellAction {
    Page(usize),
    /// The × in the header.
    Close,
    Cancel,
    /// Save, or Done.
    Primary,
}

/// The keys every dialog shares, read from one frame's input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Keys {
    pub escape: bool,
    /// Cmd+S (Ctrl+S off macOS).
    pub save: bool,
    /// Return, when the focus is not in a field or on a button (which
    /// take it themselves).
    pub enter: bool,
    /// Cmd+Backspace: an alert's "Don't save".
    pub discard: bool,
}

/// Read [`Keys`] from `input`; `focused` is the UI's focused control.
pub fn keys(input: &Input, tree: &NodeTree, focused: Option<NodeId>) -> Keys {
    let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
    let command = down(&[
        Key::LeftControl,
        Key::RightControl,
        Key::LeftSuper,
        Key::RightSuper,
    ]);
    let takes_enter = focused.is_some_and(|f| {
        tree.get(f).is_some_and(|n| {
            let any = n.as_any();
            any.is::<TextInput>()
                || any.is::<TextEdit>()
                || any.is::<Button>()
                || any.is::<Switch>()
                || any.is::<Segmented>()
        })
    });
    Keys {
        escape: input.is_key_pressed(Key::Escape),
        save: command && input.is_key_pressed(Key::S),
        enter: input.is_key_pressed(Key::Enter) && !takes_enter,
        discard: command && input.is_key_pressed(Key::Backspace),
    }
}

/// A row of a page, for the search: its widgets and its words.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRow {
    pub page: usize,
    pub row: NodeId,
    /// The line above it in its card, if not the first.
    pub line: Option<NodeId>,
    pub card: NodeId,
    pub section: Option<NodeId>,
    pub words: String,
}

/// A card of rows on a page, and the section title above it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub page: usize,
    pub panel: NodeId,
    pub list: NodeId,
    pub section: Option<NodeId>,
}

/// The shell's widgets. See the [module docs](self).
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    pub scrim: NodeId,
    pub card: NodeId,
    /// The card's parts, placed by [`place`](Self::place).
    parts: Parts,
    pub title_icon: NodeId,
    /// The line under the title (the game's name).
    pub subtitle: NodeId,
    pub icon: Icon,
    pub search: NodeId,
    pub nav: Vec<NodeId>,
    pub specs: Vec<PageSpec>,
    /// Each page's column of content, in the body.
    pub pages: Vec<NodeId>,
    pub header_title: NodeId,
    pub header_hint: NodeId,
    pub close: NodeId,
    pub scroll: NodeId,
    pub dirty_dot: NodeId,
    pub footer_hint: NodeId,
    pub cancel: NodeId,
    pub primary: NodeId,
    pub page: usize,
    pub rows: Vec<SearchRow>,
    /// The search as last applied.
    pub query: String,
    pub icons: Option<IconSheet>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Parts {
    nav_round: NodeId,
    nav_square: NodeId,
    nav_line: NodeId,
    nav_box: NodeId,
    header_box: NodeId,
    header_line: NodeId,
    footer_a: NodeId,
    footer_b: NodeId,
    footer_c: NodeId,
    footer_line: NodeId,
    footer_box: NodeId,
    frame: NodeId,
}

fn fill(tree: &mut NodeTree, parent: NodeId, color: ember_core::Color, radius: f32) -> NodeId {
    let mut p = Panel::new().with_background(color).with_border(0.0, None);
    if radius > 0.0 {
        p = p.with_corner_radius(radius);
    }
    add(tree, parent, p)
}

/// A field-like button: a text field look that opens a list (a scene,
/// a picture), its words left and an icon right.
pub fn field_button(text: &str) -> Button {
    Button::new(text)
        .with_align(Alignment::Left)
        .with_min_size(Vec2::new(0.0, FIELD_H))
}

/// What a shell shows: its title tile, its pages, the note at the foot
/// of its nav and its primary button's word.
#[derive(Debug, Clone, Copy)]
pub struct ShellSpec<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub icon: Icon,
    pub pages: &'a [PageSpec],
    pub footnote: &'a str,
    pub primary: &'a str,
}

impl Shell {
    /// Build a hidden shell under `parent` (the `UiRoot`).
    pub fn build(tree: &mut NodeTree, parent: NodeId, spec: ShellSpec) -> Self {
        let ShellSpec {
            title,
            subtitle,
            icon,
            pages: specs,
            footnote,
            primary,
        } = spec;
        let p = style::palette();
        let scrim = add(tree, parent, Panel::scrim(p.overlay));
        let card = add(
            tree,
            scrim,
            Panel::new()
                .with_background(p.dialog)
                .with_border(0.0, None)
                .with_corner_radius(RADIUS)
                .floating(),
        );
        // The nav: rounded at the left, square where it meets the page.
        let nav_round = fill(tree, card, p.dialog_nav, RADIUS);
        let nav_square = fill(tree, card, p.dialog_nav, 0.0);
        let nav_line = fill(tree, card, p.line, 0.0);
        let nav_box = add(tree, card, VBox::new().with_spacing(space::XXS));
        // The tile lines up with the nav rows' icons (their padding).
        let head = add(
            tree,
            nav_box,
            HBox::new()
                .with_spacing(space::MD)
                .with_padding(Margins::new(space::SM, 0.0, 0.0, space::LG)),
        );
        let tile = add(
            tree,
            head,
            Panel::new()
                .with_background(p.tab_active)
                .with_border(0.0, None)
                .with_corner_radius(9.0)
                .with_min_size(Vec2::splat(TILE)),
        );
        let title_icon = add(
            tree,
            tile,
            // Flat, but centred: `flat` puts its content on the left.
            Button::new(title)
                .flat()
                .with_align(Alignment::Center)
                .disabled()
                .with_anchors(Anchors::FULL_RECT)
                .with_padding(Vec2::ZERO),
        );
        if let Some(b) = node_mut::<Button>(tree, title_icon) {
            b.set_text("");
        }
        let names = add(tree, head, VBox::new().with_spacing(0.0));
        add(tree, names, title_label(title));
        let subtitle = add(
            tree,
            names,
            Label::new(subtitle)
                .with_role(TextRole::Caption)
                .with_ellipsis()
                .with_min_size(Vec2::new(NAV_W - 80.0, 0.0)),
        );
        let search = add(
            tree,
            nav_box,
            TextInput::new()
                .with_placeholder("Search settings")
                .with_min_size(Vec2::new(0.0, FIELD_H)),
        );
        add(
            tree,
            nav_box,
            Panel::transparent().with_min_size(Vec2::new(0.0, space::SM)),
        );
        let mut nav = Vec::new();
        for spec in specs {
            let mut b = Button::new(spec.label)
                .with_style(ButtonStyle::Tab)
                .with_align(Alignment::Left)
                .with_padding(Vec2::new(space::SM, space::XS))
                .with_min_size(Vec2::new(0.0, FIELD_H));
            if !spec.ready {
                b = b.disabled().with_hint("Later").with_tooltip("Coming later");
            }
            nav.push(add(tree, nav_box, b));
        }
        style::spacer(tree, nav_box);
        for line in wrap(footnote, 30) {
            add(tree, nav_box, Label::new(line).with_role(TextRole::Caption));
        }
        add(
            tree,
            nav_box,
            Panel::transparent().with_min_size(Vec2::new(0.0, space::XXS)),
        );

        // The header.
        let header_box = add(tree, card, HBox::new().with_spacing(space::MD));
        let words = add(
            tree,
            header_box,
            VBox::new().with_spacing(space::XXS).expanding(),
        );
        style::spacer(tree, words);
        let header_title = add(tree, words, title_label(""));
        let header_hint = add(tree, words, Label::new("").with_role(TextRole::Secondary));
        style::spacer(tree, words);
        let close = close_centred(tree, header_box);
        let header_line = fill(tree, card, p.line, 0.0);

        // The body: one column per page, one shown.
        let scroll = add(tree, card, ScrollContainer::new().overlay_bar());
        let body = add(
            tree,
            scroll,
            VBox::new()
                .with_spacing(0.0)
                .with_padding(Margins::new(
                    PAGE_PAD,
                    space::XS,
                    PAGE_PAD,
                    space::DIALOG_PAD,
                ))
                .collapsing_hidden(),
        );
        let pages = specs
            .iter()
            .map(|_| {
                add(
                    tree,
                    body,
                    VBox::new().with_spacing(0.0).collapsing_hidden().hidden(),
                )
            })
            .collect();

        // The footer: square where it meets the nav, rounded at the
        // card's corner.
        // The rounded one first: the square ones cover its other
        // corners (and their soft edges).
        let footer_b = fill(tree, card, p.card, RADIUS);
        let footer_a = fill(tree, card, p.card, 0.0);
        let footer_c = fill(tree, card, p.card, 0.0);
        let footer_line = fill(tree, card, p.line, 0.0);
        let footer_box = add(tree, card, HBox::new().with_spacing(space::MD));
        let hint_col = add(tree, footer_box, VBox::new().expanding());
        style::spacer(tree, hint_col);
        let hint_row = add(tree, hint_col, HBox::new().with_spacing(space::SM));
        let dot_col = add(tree, hint_row, VBox::new());
        style::spacer(tree, dot_col);
        let dirty_dot = add(
            tree,
            dot_col,
            Panel::new()
                .with_background(p.switch_off)
                .with_border(0.0, None)
                .with_corner_radius(3.5)
                .with_min_size(Vec2::new(7.0, 7.0)),
        );
        style::spacer(tree, dot_col);
        let footer_hint = add(
            tree,
            hint_row,
            Label::new("").with_role(TextRole::Secondary),
        );
        style::spacer(tree, hint_col);
        let buttons = add(tree, footer_box, VBox::new());
        style::spacer(tree, buttons);
        let row = add(tree, buttons, HBox::new().with_spacing(space::SM));
        let cancel = add(tree, row, ghost("Cancel"));
        let primary = add(tree, row, self::primary(primary));
        style::spacer(tree, buttons);
        // The edge, over everything in the card.
        let frame = add(
            tree,
            card,
            Panel::new()
                .with_background(ember_core::Color::new(0.0, 0.0, 0.0, 0.0))
                .with_border(1.0, Some(p.dialog_border))
                .with_corner_radius(RADIUS),
        );
        Self {
            scrim,
            card,
            parts: Parts {
                nav_round,
                nav_square,
                nav_line,
                nav_box,
                header_box,
                header_line,
                footer_a,
                footer_b,
                footer_c,
                footer_line,
                footer_box,
                frame,
            },
            title_icon,
            subtitle,
            icon,
            search,
            nav,
            specs: specs.to_vec(),
            pages,
            header_title,
            header_hint,
            close,
            scroll,
            dirty_dot,
            footer_hint,
            cancel,
            primary,
            page: 0,
            rows: Vec::new(),
            query: String::new(),
            icons: None,
        }
    }

    /// The card's rect in a window of `window`'s size: [`MARGIN`] from
    /// its edges up to [`MAX_SIZE`], never below [`MIN_SIZE`], centred.
    pub fn rect_for(window: Vec2) -> Rect {
        let fit = (window - 2.0 * MARGIN).min(MAX_SIZE).max(MIN_SIZE).round();
        let x = ((window.x - fit.x) / 2.0).max(0.0).round();
        let y = ((window.y - fit.y) / 2.0).max(0.0).round();
        Rect::new(x, y, fit.x, fit.y)
    }

    /// The width of the page's column (its cards and rows) in a card
    /// `card_w` wide: the same whether the page scrolls or not.
    pub fn content_width(card_w: f32) -> f32 {
        (card_w - NAV_W - 1.0 - 2.0 * PAGE_PAD).max(0.0)
    }

    /// Centre the card in a window of `window`'s size and lay its parts
    /// out in it.
    pub fn place(&self, tree: &mut NodeTree, window: Vec2) {
        let r = Self::rect_for(window);
        let (w, h) = (r.w, r.h);
        place::<Panel>(tree, self.card, Vec2::new(r.x, r.y), Vec2::new(w, h));
        let at = |tree: &mut NodeTree, id: NodeId, x: f32, y: f32, pw: f32, ph: f32| {
            let size = Vec2::new(pw.max(0.0), ph.max(0.0));
            let p = Vec2::new(x, y);
            if let Some(n) = tree.get_mut(id) {
                let any = n.as_any_mut();
                let base = if let Some(c) = any.downcast_mut::<Panel>() {
                    Some(c.base_mut())
                } else if let Some(c) = any.downcast_mut::<VBox>() {
                    Some(c.base_mut())
                } else if let Some(c) = any.downcast_mut::<HBox>() {
                    Some(c.base_mut())
                } else {
                    any.downcast_mut::<ScrollContainer>().map(|c| c.base_mut())
                };
                if let Some(b) = base {
                    b.offset = p;
                    b.min_size = size;
                }
            }
        };
        let q = self.parts;
        let page_w = w - NAV_W - 1.0;
        at(tree, q.nav_round, 0.0, 0.0, NAV_W, h);
        at(tree, q.nav_square, NAV_W - RADIUS, 0.0, RADIUS, h);
        at(tree, q.nav_line, NAV_W, 0.0, 1.0, h);
        let nav_top = (HEADER_H - TILE) / 2.0;
        at(
            tree,
            q.nav_box,
            NAV_PAD,
            nav_top,
            NAV_W - 2.0 * NAV_PAD,
            h - nav_top - NAV_PAD,
        );
        // The × reaches past the column into the padding (its box
        // does): its icon lines up with the cards' edge.
        at(
            tree,
            q.header_box,
            NAV_W + 1.0 + PAGE_PAD,
            0.0,
            page_w - 2.0 * PAGE_PAD,
            HEADER_H,
        );
        at(tree, q.header_line, NAV_W + 1.0, HEADER_H, page_w, 1.0);
        at(
            tree,
            self.scroll,
            NAV_W + 1.0,
            HEADER_H + 1.0,
            page_w,
            h - HEADER_H - 1.0 - FOOTER_H,
        );
        let fy = h - FOOTER_H;
        at(tree, q.footer_a, NAV_W + 1.0, fy, page_w - RADIUS, FOOTER_H);
        at(
            tree,
            q.footer_b,
            w - 2.0 * RADIUS,
            fy,
            2.0 * RADIUS,
            FOOTER_H,
        );
        at(tree, q.footer_c, w - RADIUS, fy, RADIUS, FOOTER_H - RADIUS);
        at(tree, q.footer_line, NAV_W + 1.0, fy, page_w, 1.0);
        at(
            tree,
            q.footer_box,
            NAV_W + 1.0 + PAGE_PAD,
            fy + 1.0,
            page_w - 2.0 * PAGE_PAD,
            FOOTER_H - 1.0,
        );
        at(tree, q.frame, 0.0, 0.0, w, h);
        // The rows wrap their words to the column's width.
        let row_w = Self::content_width(w);
        for r in &self.rows {
            if let Some(row) = node_mut::<SettingRow>(tree, r.row) {
                row.width = row_w;
            }
        }
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        is_shown(tree, self.scrim)
    }

    /// Show it on `page`, the search cleared.
    pub fn open(&mut self, tree: &mut NodeTree, page: usize) {
        set_visible(tree, self.scrim, true);
        if let Some(f) = node_mut::<TextInput>(tree, self.search) {
            f.set_text("");
        }
        self.filter(tree, "");
        self.show_page(tree, page);
        if let Some(s) = node_mut::<ScrollContainer>(tree, self.scroll) {
            s.set_scroll(0.0);
        }
    }

    pub fn close(&self, tree: &mut NodeTree) {
        set_visible(tree, self.scrim, false);
    }

    /// Show page `page` (a page not ready is not shown).
    pub fn show_page(&mut self, tree: &mut NodeTree, page: usize) {
        if !self.specs.get(page).is_some_and(|s| s.ready) {
            return;
        }
        if self.page != page
            && let Some(s) = node_mut::<ScrollContainer>(tree, self.scroll)
        {
            s.set_scroll(0.0);
        }
        self.page = page;
        for (i, (&col, &b)) in self.pages.iter().zip(&self.nav).enumerate() {
            set_visible(tree, col, i == page);
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_selected(i == page);
            }
        }
        if let Some(spec) = self.specs.get(page) {
            set_label(tree, self.header_title, spec.label);
            set_label(tree, self.header_hint, spec.hint);
        }
    }

    /// The footer's words, and its dot lit while there is something to
    /// save.
    pub fn set_footer(&self, tree: &mut NodeTree, dirty: bool, hint: &str) {
        set_label(tree, self.footer_hint, hint);
        let p = style::palette();
        if let Some(d) = node_mut::<Panel>(tree, self.dirty_dot) {
            d.background = Some(if dirty { p.accent } else { p.switch_off });
        }
    }

    /// Give the nav and the title its icons (D7.2).
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        let p = style::palette();
        if let Some(b) = node_mut::<Button>(tree, self.title_icon) {
            b.set_icon(Some(ButtonIcon {
                size: space::ICON + space::XXS,
                tint: Some(p.accent_fg),
                only: true,
                ..ButtonIcon::new(sheet.image(self.icon))
            }));
        }
        for (spec, &b) in self.specs.iter().zip(&self.nav) {
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.set_icon(Some(ButtonIcon {
                    size: space::ICON,
                    ..ButtonIcon::new(sheet.image(spec.icon))
                }));
            }
        }
        paint_close(tree, self.close, sheet);
    }

    /// What a click on `button` asks, if it is one of the shell's.
    pub fn click(&self, button: NodeId) -> Option<ShellAction> {
        if let Some(i) = self.nav.iter().position(|&b| b == button) {
            return Some(ShellAction::Page(i));
        }
        [
            (self.close, ShellAction::Close),
            (self.cancel, ShellAction::Cancel),
            (self.primary, ShellAction::Primary),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, a)| a)
    }

    /// A click at `pos` fell on the scrim, outside the card.
    pub fn outside(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.is_open(tree)
            && tree
                .get_as::<Panel>(self.card)
                .is_some_and(|c| !c.rect().contains(pos))
    }

    // --- Rows -------------------------------------------------------

    /// A section's title on page `page` ("GAME").
    pub fn section(&self, tree: &mut NodeTree, page: usize, text: &str) -> NodeId {
        let col = add(
            tree,
            self.pages[page],
            // XXS: the capitals sit a hair inside the card's rounded
            // edge.
            VBox::new().with_padding(Margins::new(space::XXS, space::XL, 0.0, space::SM)),
        );
        add(
            tree,
            col,
            Label::new(text.to_uppercase()).with_role(TextRole::Section),
        );
        col
    }

    /// A card for rows on page `page`, under `section` (a title made
    /// with [`section`](Self::section), hidden with it by the search).
    pub fn card(&self, tree: &mut NodeTree, page: usize, section: Option<NodeId>) -> Card {
        let p = style::palette();
        let panel = add(
            tree,
            self.pages[page],
            Panel::new()
                .with_background(p.card)
                .with_border(1.0, Some(p.line))
                .with_corner_radius(10.0),
        );
        let list = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(0.0)
                .with_anchors(Anchors::FULL_RECT)
                .collapsing_hidden(),
        );
        Card {
            page,
            panel,
            list,
            section,
        }
    }

    /// A gap of `h` on page `page`.
    pub fn gap(&self, tree: &mut NodeTree, page: usize, h: f32) -> NodeId {
        add(
            tree,
            self.pages[page],
            Panel::transparent().with_min_size(Vec2::new(0.0, h)),
        )
    }

    /// A row in `card`: `title` with `description` under it, and an
    /// empty box at the right for its control (returned), centred on
    /// the row, or at its top with `top`. The box takes its content's
    /// width ([`text_field`] makes it a field's); the words take the
    /// rest of the row.
    pub fn row(
        &mut self,
        tree: &mut NodeTree,
        card: &Card,
        title: &str,
        description: &str,
        top: bool,
    ) -> NodeId {
        let p = style::palette();
        let first = tree.children(card.list).is_empty();
        let line = (!first).then(|| fill(tree, card.list, p.line, 0.0));
        if let Some(l) = line
            && let Some(panel) = node_mut::<Panel>(tree, l)
        {
            panel.base_mut().min_size = Vec2::new(0.0, 1.0);
        }
        let mut setting = SettingRow::new(title, description);
        setting.top = top;
        let row = add(tree, card.list, setting);
        let control = add(tree, row, HBox::new().with_spacing(space::SM));
        self.rows.push(SearchRow {
            page: card.page,
            row,
            line,
            card: card.panel,
            section: card.section,
            words: format!("{title} {description}").to_lowercase(),
        });
        control
    }

    /// Show only the rows whose words hold `query` (all when empty);
    /// cards and sections left empty hide; pages with nothing found dim
    /// in the nav, and the page shown moves to the first that has some.
    pub fn filter(&mut self, tree: &mut NodeTree, query: &str) {
        let q = query.trim().to_lowercase();
        self.query = q.clone();
        let mut found = vec![0usize; self.pages.len()];
        let mut cards: Vec<(NodeId, Option<NodeId>, bool)> = Vec::new();
        for r in &self.rows {
            let page_named = self
                .specs
                .get(r.page)
                .is_some_and(|s| s.label.to_lowercase().contains(&q));
            let on = q.is_empty() || r.words.contains(&q) || page_named;
            set_visible(tree, r.row, on);
            if let Some(l) = r.line {
                set_visible(tree, l, on);
            }
            if on {
                found[r.page] += 1;
            }
            match cards.iter_mut().find(|(c, _, _)| *c == r.card) {
                Some(entry) => entry.2 |= on,
                None => cards.push((r.card, r.section, on)),
            }
        }
        for (card, section, on) in cards {
            set_visible(tree, card, on);
            if let Some(s) = section {
                set_visible(tree, s, on);
            }
        }
        let p = style::palette();
        for (i, &b) in self.nav.iter().enumerate() {
            let has_rows = self.rows.iter().any(|r| r.page == i);
            let dim = !q.is_empty() && has_rows && found[i] == 0;
            if let Some(b) = node_mut::<Button>(tree, b) {
                b.text_color = dim.then_some(p.text_disabled);
            }
        }
        if !q.is_empty()
            && found.get(self.page).is_some_and(|&n| n == 0)
            && let Some(first) = (0..self.pages.len()).find(|&i| found[i] > 0)
        {
            self.show_page(tree, first);
        }
    }
}

/// The card of a small dialog (an alert, the start screen's New Game
/// and folder browser): the dialog colour, its edge, rounded, with a
/// shadow, padded.
pub fn small_card() -> Panel {
    let p = style::palette();
    Panel::new()
        .with_background(p.dialog)
        .with_border(1.0, Some(p.dialog_border))
        .with_corner_radius(RADIUS)
        .with_padding(space::dialog())
        .floating()
}

/// The side of a dialog's close button.
pub const CLOSE_SIZE: f32 = CONTROL_H;

/// A dialog's close cross (v0.4): a flat square button, dim until
/// hovered, "Close (Esc)". It reads × until [`paint_close`] gives it the
/// sheet's icon. Every dialog has one at its header's right, but a
/// question that must be answered (unsaved changes): there the buttons
/// are the answer.
pub fn close_button() -> Button {
    Button::new("×")
        .flat()
        .with_tooltip("Close (Esc)")
        .with_align(Alignment::Center)
        .with_text_color(style::palette().text_muted)
        .with_padding(Vec2::ZERO)
        .with_min_size(Vec2::splat(CLOSE_SIZE))
}

/// How far a close button reaches past its box's right edge: its ×
/// lines up with the content beside it, and its hover square sits in
/// the padding.
const CLOSE_BLEED: f32 = (CLOSE_SIZE - space::ICON) / 2.0;

/// The column a close button stands in, reaching [`CLOSE_BLEED`] past
/// `row`'s content.
fn close_column(tree: &mut NodeTree, row: NodeId) -> NodeId {
    add(
        tree,
        row,
        VBox::new().with_padding(Margins::new(0.0, 0.0, -CLOSE_BLEED, 0.0)),
    )
}

/// [`close_button`] at the right of the box `row`, centred on its
/// height.
pub fn close_centred(tree: &mut NodeTree, row: NodeId) -> NodeId {
    let col = close_column(tree, row);
    style::spacer(tree, col);
    let close = add(tree, col, close_button());
    style::spacer(tree, col);
    close
}

/// [`close_button`] at the right of the box `row`, at its top (beside
/// a title).
pub fn close_top(tree: &mut NodeTree, row: NodeId) -> NodeId {
    let col = close_column(tree, row);
    let close = add(tree, col, close_button());
    style::spacer(tree, col);
    close
}

/// Give the close button `id` the sheet's ×.
pub fn paint_close(tree: &mut NodeTree, id: NodeId, sheet: IconSheet) {
    let p = style::palette();
    if let Some(b) = node_mut::<Button>(tree, id) {
        b.set_icon(Some(ButtonIcon {
            size: space::ICON,
            only: true,
            tint: Some(p.text_muted),
            ..ButtonIcon::new(sheet.image(Icon::Close))
        }));
    }
}

/// A dialog's main button: the accent, its text in the accent's
/// foreground.
pub fn primary(text: &str) -> Button {
    Button::new(text)
        .with_style(ButtonStyle::Accent)
        .with_text_color(style::palette().accent_text)
        .with_padding(Vec2::new(space::LG, space::XS))
        .with_min_size(Vec2::new(0.0, FIELD_H))
}

/// The height of the shell's fields and buttons: a step roomier than
/// the docks' [`CONTROL_H`], as the boards have it.
pub const FIELD_H: f32 = space::XXL;

/// A text field filling the rest of `row`: in a [`Shell::row`]'s box,
/// [`FIELD_W`] wide (see [`wide`]).
pub fn text_field(tree: &mut NodeTree, row: NodeId, placeholder: &str) -> NodeId {
    wide(tree, row);
    add(
        tree,
        row,
        TextInput::new()
            .with_placeholder(placeholder)
            .with_min_size(Vec2::new(MIN_FIELD_W, FIELD_H))
            .expanding(),
    )
}

/// The least a field in a row shrinks to.
pub const MIN_FIELD_W: f32 = 120.0;

/// Give a [`Shell::row`]'s control box (`control`) a field's width,
/// [`FIELD_W`], so fields line up down the card (it shrinks when the
/// dialog is narrow). Nothing for another box.
pub fn wide(tree: &mut NodeTree, control: NodeId) {
    if let Some(parent) = tree.parent(control)
        && let Some(row) = node_mut::<SettingRow>(tree, parent)
    {
        row.control_w = Some(FIELD_W);
    }
}

/// A switch at the right of `row`.
pub fn switch(tree: &mut NodeTree, row: NodeId, on: bool) -> NodeId {
    add(
        tree,
        row,
        Switch::new(on).with_min_size(ember_ui::widgets::SWITCH_SIZE),
    )
}

/// A plain button (the board's "ghost" one).
pub fn ghost(text: &str) -> Button {
    Button::new(text)
        .with_padding(Vec2::new(space::LG, space::XS))
        .with_min_size(Vec2::new(0.0, FIELD_H))
}

/// A card that picks: a framed panel, a button over all of it that
/// takes the click, and a column for what it shows (drawn over the
/// button). See [`set_picked`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickCard {
    pub panel: NodeId,
    pub button: NodeId,
    pub content: NodeId,
}

impl PickCard {
    /// `size`: the least it takes (cards side by side with the same
    /// least share a row evenly).
    pub fn build(tree: &mut NodeTree, parent: NodeId, size: Vec2, radius: f32) -> Self {
        let p = style::palette();
        let panel = add(
            tree,
            parent,
            Panel::new()
                .with_background(p.field)
                .with_border(1.0, Some(p.field_border))
                .with_corner_radius(radius)
                .with_min_size(size)
                .expanding(),
        );
        let button = add(
            tree,
            panel,
            Button::new("")
                .flat()
                .with_anchors(Anchors::FULL_RECT)
                .with_padding(Vec2::ZERO),
        );
        let content = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::SM)
                .with_anchors(Anchors::FULL_RECT)
                .collapsing_hidden(),
        );
        Self {
            panel,
            button,
            content,
        }
    }

    /// Show it picked (accent edge) or not; `fill` replaces the
    /// background, and `labels` take the matching text colour.
    pub fn set_picked(
        &self,
        tree: &mut NodeTree,
        on: bool,
        fill: Option<ember_core::Color>,
        labels: &[NodeId],
    ) {
        let p = style::palette();
        if let Some(panel) = node_mut::<Panel>(tree, self.panel) {
            panel.border_color = Some(if on { p.accent } else { p.field_border });
            panel.background = Some(match (fill, on) {
                (Some(f), _) => f,
                (None, true) => p.tab_active,
                (None, false) => p.field,
            });
        }
        for &l in labels {
            if let Some(l) = node_mut::<Label>(tree, l) {
                l.color = Some(if on {
                    p.tab_active_text
                } else {
                    p.text_secondary
                });
            }
        }
    }
}

/// `child` centred across `row`'s width, in a strip of its own.
pub fn centred<C: Control + ember_scene::Node>(
    tree: &mut NodeTree,
    column: NodeId,
    child: C,
) -> NodeId {
    let strip = add(tree, column, HBox::new());
    style::spacer(tree, strip);
    let id = add(tree, strip, child);
    style::spacer(tree, strip);
    id
}

/// Dev aid (`EMBER_EDITOR_DIALOG`): open dialog `which` at start, for
/// pictures of it: `project-general`, `project-input`,
/// `editor-general`, `editor-appearance`, `editor-layout` or `unsaved`
/// (two renames that cancel out make the scene unsaved, then Quit asks).
pub fn preview_dialog(app: &mut super::EditorApp, which: &str) {
    use super::{EditorCommand as C, SettingsPage};
    let command = match which {
        "project-general" => C::OpenSettingsPage(SettingsPage::General),
        "project-input" => C::OpenSettingsPage(SettingsPage::Input),
        "unsaved" => {
            let root = app.doc.root();
            let name = app
                .doc
                .tree()
                .get(root)
                .map(|n| n.name().to_string())
                .unwrap_or_default();
            let _ = app.doc.rename_node(root, "Unsaved");
            let _ = app.doc.rename_node(root, &name);
            C::Quit
        }
        other => match super::editor_settings::page_named(other) {
            Some(page) => C::OpenEditorSettings { page },
            None => {
                eprintln!("ember-editor: EMBER_EDITOR_DIALOG: no dialog {other}");
                return;
            }
        },
    };
    app.request(command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_wrap_at_spaces() {
        assert_eq!(
            wrap(
                "The game draws at this size, then scales to the window.",
                24
            ),
            [
                "The game draws at this",
                "size, then scales to the",
                "window."
            ]
        );
        assert!(wrap("", 10).is_empty());
        assert_eq!(
            wrap("averyveryverylongword x", 5),
            ["averyveryverylongword", "x"]
        );
    }

    #[test]
    fn the_card_grows_with_the_window_between_its_least_and_its_most() {
        // A big window: the most, centred.
        let big = Shell::rect_for(Vec2::new(1920.0, 1200.0));
        assert_eq!(big.size(), MAX_SIZE);
        assert_eq!((big.x, big.y), (420.0, 210.0));
        // The usual window: all of it but the margin.
        let r = Shell::rect_for(Vec2::new(1100.0, 700.0));
        assert_eq!((r.w, r.h), (1036.0, 636.0));
        assert_eq!((r.x, r.y), (MARGIN, MARGIN));
        let wider = Shell::rect_for(Vec2::new(1300.0, 700.0));
        assert!(wider.w > r.w, "grows with the window");
        let small = Shell::rect_for(Vec2::new(800.0, 500.0));
        assert_eq!((small.w, small.h), (736.0, 440.0));
        let tiny = Shell::rect_for(Vec2::new(400.0, 300.0));
        assert_eq!(tiny.size(), MIN_SIZE);
        assert_eq!((tiny.x, tiny.y), (0.0, 0.0));
    }

    #[test]
    fn the_column_is_the_card_less_the_nav_and_the_margins() {
        assert_eq!(
            Shell::content_width(1036.0),
            1036.0 - NAV_W - 1.0 - 2.0 * PAGE_PAD
        );
        assert_eq!(Shell::content_width(10.0), 0.0);
    }
}
