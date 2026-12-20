//! Project > Project Settings… (v0.3 E6, ADR-076; on the dialog shell
//! since v0.4 D7.7).
//!
//! * **General**: the Game card (name, version, first scene), the
//!   Window card (size, Resizable, Open fullscreen) and the Canvas card
//!   (size, Sharp pixels, the four window-shape pictures, the picture
//!   behind the canvas). Every row says what it does under its name.
//! * **Input map**: a field and Add action at the top, then a table: an
//!   action per row, its keys and buttons as keycaps (× unbinds one),
//!   "Add" listening in place for a key or a pad button, Rename and
//!   Delete. A new action listens for its key at once.
//! * Export and Physics layers show, disabled, as "Coming later".
//!
//! Save writes `game.eproject` and the action map with their comments
//! kept (`crate::settings`). `EditorApp` holds the draft; this panel
//! shows it and turns clicks into `CommandRequested`. Esc cancels (and
//! asks first when something changed), Cmd+S or Return saves.

use super::dialog::{
    self, FIELD_H, PageSpec, PickCard, Shell, ShellSpec, centred, switch, text_field,
};
use super::setting_row::PAD_X;
use super::style::{self, CONTROL_H, space};
use super::{
    CommandRequested, EditorCommand, EditorLayout, SettingsDraft, add, node_mut, set_label,
};
use crate::icons::{Icon, IconSheet};
use crate::settings::binding_caps;
use ember_assets::project::{CanvasFit, Project, ProjectWindow};
use ember_input::ActionMap;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Input,
}

impl SettingsPage {
    fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Input => 1,
        }
    }
}

/// What the next press is bound as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    Key,
    Pad,
    /// A key, a pad button, or a stick or trigger pushed (the row's
    /// "Add").
    Any,
}

/// A change to one action of the Input map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionEdit {
    /// Remove its binding number `n` ([`binding_caps`]' order).
    Unbind(usize),
    /// Show its name as a field.
    StartRename,
    /// Rename it.
    Rename(String),
}

/// One action row's widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionRow {
    /// "Add": listens for a key or a pad button (both fields are it).
    pub key: NodeId,
    pub pad: NodeId,
    pub rename: NodeId,
    pub remove: NodeId,
    /// One closable keycap per binding.
    pub caps: Vec<NodeId>,
    /// The name field while renaming.
    pub name_field: Option<NodeId>,
}

/// The General page's fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fields {
    pub name: NodeId,
    pub version: NodeId,
    pub main_scene: NodeId,
    pub width: NodeId,
    pub height: NodeId,
    pub canvas_w: NodeId,
    pub canvas_h: NodeId,
    /// Switches.
    pub resizable: NodeId,
    pub fullscreen: NodeId,
    pub sharp: NodeId,
    /// The window-shape picture cards' buttons, in `CanvasFit::ALL`'s
    /// order.
    pub fits: [NodeId; 4],
    /// The most the canvas grows to (v0.5).
    pub max_w: NodeId,
    pub max_h: NodeId,
    pub backdrop: NodeId,
}

/// The General page's texts, as typed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Typed {
    pub name: String,
    pub version: String,
    pub main_scene: String,
    pub width: String,
    pub height: String,
    pub canvas_w: String,
    pub canvas_h: String,
    pub max_w: String,
    pub max_h: String,
    pub backdrop: String,
}

/// What the action rows show: the map, the listening row, the renamed
/// row.
pub type Shown = (ActionMap, Option<(usize, Listen)>, Option<usize>);

#[derive(Node, Clone, Debug)]
#[class_name = "EditorSettings"]
pub struct SettingsPanel {
    pub name: String,
    pub shell: Shell,
    pub general_tab: NodeId,
    pub input_tab: NodeId,
    pub fields: Fields,
    /// The window-shape cards, and their words.
    pub fit_cards: [PickCard; 4],
    pub fit_labels: [NodeId; 4],
    /// "16:9" and "×3" beside the sizes.
    pub window_hint: NodeId,
    pub canvas_hint: NodeId,
    /// The action table's rows column.
    pub list: NodeId,
    pub rows: Vec<ActionRow>,
    pub entries: Vec<NodeId>,
    pub new_action: NodeId,
    pub add_action: NodeId,
    pub save: NodeId,
    pub cancel: NodeId,
    /// The actions as last listed, which one listens, which is renamed.
    pub shown: Option<Shown>,
    pub page: SettingsPage,
    pub icons: Option<IconSheet>,
    /// A field to give the keyboard to at the next sync.
    pub focus_next: Option<NodeId>,
}

/// The pages, as the board lists them.
fn pages() -> [PageSpec; 4] {
    [
        PageSpec {
            label: "General",
            icon: Icon::Game,
            hint: "The game, its window and its canvas",
            ready: true,
        },
        PageSpec {
            label: "Input map",
            icon: Icon::Keyboard,
            hint: "Actions your scripts read, and the keys and buttons that trigger them",
            ready: true,
        },
        PageSpec {
            label: "Export",
            icon: Icon::Export,
            hint: "Coming from File › Export",
            ready: false,
        },
        PageSpec {
            label: "Physics layers",
            icon: Icon::Layers,
            hint: "Names for collision layers",
            ready: false,
        },
    ]
}

/// What each window-shape card says.
pub fn fit_text(fit: CanvasFit) -> &'static str {
    match fit {
        CanvasFit::Bars => "Bars",
        CanvasFit::Taller => "More above and below",
        CanvasFit::Wider => "More at the sides",
        CanvasFit::Both => "Either, never bars",
    }
}

/// The shape `w`×`h` has, when it is a common one ("16:9").
pub fn aspect_text(w: &str, h: &str) -> String {
    let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) else {
        return String::new();
    };
    if w == 0 || h == 0 {
        return String::new();
    }
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let (x, y) = (w / a, h / a);
    if x <= 32 && y <= 32 {
        format!("{x}:{y}")
    } else {
        String::new()
    }
}

/// How many times the canvas fits the window, when it fits whole.
pub fn scale_text(window: (&str, &str), canvas: (&str, &str)) -> String {
    let n = |t: &str| t.trim().parse::<u32>().ok().filter(|&v| v > 0);
    let (Some(ww), Some(wh), Some(cw), Some(ch)) =
        (n(window.0), n(window.1), n(canvas.0), n(canvas.1))
    else {
        return String::new();
    };
    if ww % cw == 0 && wh % ch == 0 && ww / cw == wh / ch {
        format!("×{}", ww / cw)
    } else {
        String::new()
    }
}

/// How many things differ between the draft and the files as read.
pub fn change_count(d: &SettingsDraft, typed: &Typed) -> usize {
    let o = &d.original;
    let (w, ow) = (&d.project.window, &o.window);
    let (ocw, och) = ow
        .virtual_resolution
        .map_or((String::new(), String::new()), |(a, b)| {
            (a.to_string(), b.to_string())
        });
    let (omw, omh) = ow
        .max_canvas
        .map_or((String::new(), String::new()), |(a, b)| {
            (a.to_string(), b.to_string())
        });
    let general = [
        typed.name != o.name,
        typed.version != o.version,
        typed.main_scene != o.main_scene,
        typed.width != ow.width.to_string(),
        typed.height != ow.height.to_string(),
        typed.canvas_w != ocw || typed.canvas_h != och,
        typed.max_w != omw || typed.max_h != omh,
        typed.backdrop != ow.backdrop.clone().unwrap_or_default(),
        w.resizable != ow.resizable,
        w.fullscreen != ow.fullscreen,
        w.sharp_pixels != ow.sharp_pixels,
        w.fit != ow.fit,
    ]
    .into_iter()
    .filter(|&c| c)
    .count();
    let none = ActionMap::new();
    let now = d.actions.as_ref().unwrap_or(&none);
    let before = d.original_actions.as_ref().unwrap_or(&none);
    let changed = now
        .actions
        .iter()
        .filter(|a| !before.actions.contains(a))
        .count();
    let removed = before
        .actions
        .iter()
        .filter(|b| !now.actions.iter().any(|a| a.name == b.name))
        .count();
    let added = now
        .actions
        .iter()
        .filter(|a| !before.actions.iter().any(|b| b.name == a.name))
        .count();
    // A rename is a change and a removal: count it once.
    general + changed + removed - added.min(removed)
}

/// The footer's words for `n` changes.
pub fn changes_text(n: usize) -> String {
    match n {
        0 => "No changes yet".into(),
        1 => "1 change not saved yet".into(),
        n => format!("{n} changes not saved yet"),
    }
}

/// Room in the input table's head and rows: the setting rows' sides
/// (the tool buttons at the right reach into it, so their icons sit on
/// that edge), SM above and below.
fn table_pad() -> Margins {
    Margins::new(
        PAD_X,
        space::SM,
        PAD_X - (CONTROL_H - space::ICON) / 2.0,
        space::SM,
    )
}

/// A size row's two fields, the × between, and a hint at the right.
fn size_fields(tree: &mut NodeTree, row: NodeId) -> (NodeId, NodeId, NodeId) {
    let p = style::palette();
    dialog::wide(tree, row);
    let field = |tree: &mut NodeTree| {
        add(
            tree,
            row,
            TextInput::new().with_min_size(Vec2::new(96.0, FIELD_H)),
        )
    };
    let w = field(tree);
    let col = add(tree, row, VBox::new());
    style::spacer(tree, col);
    add(tree, col, Label::new("×").with_color(p.text_muted));
    style::spacer(tree, col);
    let h = field(tree);
    style::spacer(tree, row);
    let col = add(tree, row, VBox::new());
    style::spacer(tree, col);
    let hint = add(tree, col, Label::new("").with_role(TextRole::Secondary));
    style::spacer(tree, col);
    (w, h, hint)
}

/// The little picture of what a window of another shape shows.
fn fit_picture(tree: &mut NodeTree, column: NodeId, fit: CanvasFit) {
    let p = style::palette();
    let (w, h) = (46.0, 28.0);
    let frame = centred(
        tree,
        column,
        Panel::new()
            .with_background(p.scene_view)
            .with_border(1.0, Some(p.dialog_border))
            .with_corner_radius(3.0)
            .with_min_size(Vec2::new(w, h)),
    );
    let mut part = |x: f32, y: f32, pw: f32, ph: f32, color, radius: f32| {
        let mut panel = Panel::new()
            .with_background(color)
            .with_border(0.0, None)
            .with_min_size(Vec2::new(pw, ph))
            .with_offset(Vec2::new(x, y));
        if radius > 0.0 {
            panel = panel.with_corner_radius(radius);
        }
        add(tree, frame, panel);
    };
    let side = (w * 0.18).round();
    let band = (h * 0.22).round();
    match fit {
        CanvasFit::Bars => part(side, 1.0, w - 2.0 * side, h - 2.0, p.picture_canvas, 0.0),
        CanvasFit::Taller => {
            part(1.0, 1.0, w - 2.0, h - 2.0, p.picture_more, 0.0);
            part(1.0, band, w - 2.0, h - 2.0 * band, p.picture_canvas, 0.0);
        }
        CanvasFit::Wider => {
            part(1.0, 1.0, w - 2.0, h - 2.0, p.picture_more, 0.0);
            part(side, 1.0, w - 2.0 * side, h - 2.0, p.picture_canvas, 0.0);
        }
        CanvasFit::Both => {
            part(1.0, 1.0, w - 2.0, h - 2.0, p.picture_more, 0.0);
            let d = 22.0;
            part(
                (w - d) / 2.0,
                (h - d) / 2.0,
                d,
                d,
                p.picture_canvas,
                d / 2.0,
            );
        }
    }
}

impl SettingsPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let p = style::palette();
        let specs = pages();
        let mut shell = Shell::build(
            tree,
            ui_root,
            ShellSpec {
                title: "Project Settings",
                subtitle: "",
                icon: Icon::Game,
                pages: &specs,
                footnote: "Saved in game.eproject and actions.ron, with your comments kept.",
                primary: "Save",
            },
        );

        // General: Game.
        let sec = shell.section(tree, 0, "Game");
        let card = shell.card(tree, 0, Some(sec));
        let row = shell.row(
            tree,
            &card,
            "Name",
            "Shown in the window's title and the export's file name.",
            false,
        );
        let name = text_field(tree, row, "");
        let row = shell.row(
            tree,
            &card,
            "Version",
            "Your game's own version, like 1.2.0.",
            false,
        );
        let version = text_field(tree, row, "0.1.0");
        let row = shell.row(
            tree,
            &card,
            "First scene",
            "The scene the game opens with.",
            false,
        );
        let main_scene = text_field(tree, row, "scenes/main.escene");

        // Window.
        let sec = shell.section(tree, 0, "Window");
        let card = shell.card(tree, 0, Some(sec));
        let row = shell.row(
            tree,
            &card,
            "Size",
            "The window the game opens with, in screen points.",
            false,
        );
        let (width, height, window_hint) = size_fields(tree, row);
        let row = shell.row(
            tree,
            &card,
            "Resizable",
            "Players can drag the window's edges.",
            false,
        );
        let resizable = switch(tree, row, false);
        let row = shell.row(
            tree,
            &card,
            "Open fullscreen",
            "The window covers the whole screen.",
            false,
        );
        let fullscreen = switch(tree, row, false);

        // Canvas.
        let sec = shell.section(tree, 0, "Canvas");
        let card = shell.card(tree, 0, Some(sec));
        let row = shell.row(
            tree,
            &card,
            "Canvas size",
            "The game draws at this size, then scales to the window. Leave empty to draw at the window's size.",
            false,
        );
        let (canvas_w, canvas_h, canvas_hint) = size_fields(tree, row);
        let row = shell.row(
            tree,
            &card,
            "Sharp pixels",
            "Scale by whole steps with no smoothing: right for pixel art.",
            false,
        );
        let sharp = switch(tree, row, false);
        let row = shell.row(
            tree,
            &card,
            "Other window shapes",
            "What shows when the window's shape is not the canvas's.",
            false,
        );
        dialog::wide(tree, row);
        let grid = add(tree, row, VBox::new().with_spacing(space::SM).expanding());
        let mut cards = Vec::new();
        let mut labels = Vec::new();
        for pair in CanvasFit::ALL.chunks(2) {
            let line = add(tree, grid, HBox::new().with_spacing(space::SM));
            for &fit in pair {
                let c = PickCard::build(tree, line, Vec2::new(140.0, 70.0), 8.0);
                style::spacer(tree, c.content);
                fit_picture(tree, c.content, fit);
                let l = centred(
                    tree,
                    c.content,
                    Label::new(fit_text(fit))
                        .with_role(TextRole::Caption)
                        .with_color(p.text_secondary),
                );
                style::spacer(tree, c.content);
                if let Some(b) = node_mut::<Button>(tree, c.button) {
                    b.base_mut().tooltip = fit_text(fit).into();
                }
                cards.push(c);
                labels.push(l);
            }
        }
        let row = shell.row(
            tree,
            &card,
            "Grow up to",
            "The most the canvas grows in a window of another shape; past it, the picture behind shows. Leave empty for no limit.",
            false,
        );
        let (max_w, max_h, _) = size_fields(tree, row);
        let row = shell.row(
            tree,
            &card,
            "Behind the canvas",
            "A picture for the bars, like assets/sides.png.",
            false,
        );
        let backdrop = text_field(tree, row, "None");

        // Input map.
        let top = add(
            tree,
            shell.pages[1],
            HBox::new()
                .with_spacing(space::SM)
                .with_padding(Margins::new(0.0, space::XL, 0.0, space::MD)),
        );
        let new_action = text_field(tree, top, "New action, like dash");
        let add_action = add(
            tree,
            top,
            Button::new("Add action")
                .with_style(ButtonStyle::Accent)
                .with_text_color(p.accent_text)
                .with_padding(Vec2::new(space::LG, space::XS))
                .with_min_size(Vec2::new(0.0, FIELD_H)),
        );
        let table = shell.card(tree, 1, None);
        let head = add(
            tree,
            table.list,
            HBox::new()
                .with_spacing(space::LG)
                .with_padding(table_pad()),
        );
        for (text, w) in [("Action", 150.0), ("Keys and buttons", 0.0)] {
            add(
                tree,
                head,
                Label::new(text)
                    .with_role(TextRole::Caption)
                    .with_min_size(Vec2::new(w, 0.0)),
            );
        }
        let list = add(
            tree,
            table.list,
            VBox::new().with_spacing(0.0).collapsing_hidden(),
        );
        shell.gap(tree, 1, space::MD);
        let note = add(
            tree,
            shell.pages[1],
            VBox::new()
                .with_spacing(space::XXS)
                .with_padding(Margins::new(space::XXS, 0.0, 0.0, 0.0)),
        );
        for line in [
            "Scripts read an action with input.pressed(\"jump\"). Keys are matched",
            "by position, so WASD stays WASD on any keyboard.",
        ] {
            add(tree, note, Label::new(line).with_role(TextRole::Secondary));
        }

        let fit_cards: [PickCard; 4] = cards.try_into().expect("four shapes");
        let panel = Self {
            name: "Settings".into(),
            general_tab: shell.nav[0],
            input_tab: shell.nav[1],
            fields: Fields {
                name,
                version,
                main_scene,
                width,
                height,
                canvas_w,
                canvas_h,
                resizable,
                fullscreen,
                sharp,
                fits: fit_cards.map(|c| c.button),
                max_w,
                max_h,
                backdrop,
            },
            fit_cards,
            fit_labels: labels.try_into().expect("four shapes"),
            window_hint,
            canvas_hint,
            list,
            rows: Vec::new(),
            entries: Vec::new(),
            new_action,
            add_action,
            save: shell.primary,
            cancel: shell.cancel,
            shell,
            shown: None,
            page: SettingsPage::General,
            icons: None,
            focus_next: None,
        };
        panel.place(tree, layout);
        panel
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        self.shell.place(tree, layout.window);
    }

    pub fn is_open(&self, tree: &NodeTree) -> bool {
        self.shell.is_open(tree)
    }

    /// Open on `project`'s values (General page).
    pub fn open(&mut self, tree: &mut NodeTree, project: &Project) {
        self.shell.open(tree, 0);
        set_label(tree, self.shell.subtitle, project.name.as_str());
        let w = &project.window;
        let (cw, ch) = w
            .virtual_resolution
            .map_or((String::new(), String::new()), |(a, b)| {
                (a.to_string(), b.to_string())
            });
        let (mw, mh) = w
            .max_canvas
            .map_or((String::new(), String::new()), |(a, b)| {
                (a.to_string(), b.to_string())
            });
        for (id, text) in [
            (self.fields.name, project.name.clone()),
            (self.fields.version, project.version.clone()),
            (self.fields.main_scene, project.main_scene.clone()),
            (self.fields.width, w.width.to_string()),
            (self.fields.height, w.height.to_string()),
            (self.fields.canvas_w, cw),
            (self.fields.canvas_h, ch),
            (self.fields.max_w, mw),
            (self.fields.max_h, mh),
            (self.fields.backdrop, w.backdrop.clone().unwrap_or_default()),
        ] {
            if let Some(f) = node_mut::<TextInput>(tree, id) {
                f.set_text(text);
            }
        }
        if let Some(f) = node_mut::<TextInput>(tree, self.new_action) {
            f.set_text("");
        }
        self.shown = None;
        self.show_page(tree, SettingsPage::General);
    }

    pub fn close(&mut self, tree: &mut NodeTree) {
        self.shell.close(tree);
    }

    pub fn show_page(&mut self, tree: &mut NodeTree, page: SettingsPage) {
        self.page = page;
        self.shell.show_page(tree, page.index());
    }

    /// The General page's texts.
    pub fn typed(&self, tree: &NodeTree) -> Typed {
        let get = |id: NodeId| {
            tree.get_as::<TextInput>(id)
                .map(|f| f.text().trim().to_string())
                .unwrap_or_default()
        };
        let f = self.fields;
        Typed {
            name: get(f.name),
            version: get(f.version),
            main_scene: get(f.main_scene),
            width: get(f.width),
            height: get(f.height),
            canvas_w: get(f.canvas_w),
            canvas_h: get(f.canvas_h),
            max_w: get(f.max_w),
            max_h: get(f.max_h),
            backdrop: get(f.backdrop),
        }
    }

    /// Show the draft: the switches and shape cards, the hints, the
    /// footer, and the action rows (rebuilt when the map, the listening
    /// row or the renamed row changed).
    pub fn sync(&mut self, ctx: &mut NodeContext, d: &SettingsDraft) {
        let tree = ctx.tree();
        if let Some(id) = self.focus_next.take()
            && let Some(root) = tree.parent(self.shell.scrim)
            && let Some(r) = node_mut::<UiRoot>(tree, root)
        {
            r.request_focus(Some(id));
        }
        let window: &ProjectWindow = &d.project.window;
        for (id, on) in [
            (self.fields.resizable, window.resizable),
            (self.fields.fullscreen, window.fullscreen),
            (self.fields.sharp, window.sharp_pixels),
        ] {
            if let Some(s) = node_mut::<Switch>(tree, id)
                && s.is_on() != on
            {
                s.set_on(on);
            }
        }
        for (i, fit) in CanvasFit::ALL.into_iter().enumerate() {
            self.fit_cards[i].set_picked(tree, fit == window.fit, None, &[self.fit_labels[i]]);
        }
        let typed = self.typed(tree);
        let aspect = aspect_text(&typed.width, &typed.height);
        set_label(tree, self.window_hint, aspect);
        let scale = scale_text(
            (&typed.width, &typed.height),
            (&typed.canvas_w, &typed.canvas_h),
        );
        set_label(tree, self.canvas_hint, scale);
        let n = change_count(d, &typed);
        if d.note.is_empty() {
            self.shell.set_footer(tree, n > 0, &changes_text(n));
        } else {
            self.shell.set_footer(tree, n > 0, &d.note);
        }
        let count = d.actions.as_ref().map_or(0, |m| m.actions.len());
        if let Some(b) = node_mut::<Button>(tree, self.input_tab) {
            let hint = if count > 0 {
                count.to_string()
            } else {
                String::new()
            };
            if b.hint != hint {
                b.hint = hint;
            }
        }

        let now = d
            .actions
            .as_ref()
            .map(|a| (a.clone(), d.listening, d.renaming));
        if now == self.shown {
            return;
        }
        self.rebuild_rows(ctx, d);
        self.shown = now;
    }

    fn rebuild_rows(&mut self, ctx: &mut NodeContext, d: &SettingsDraft) {
        for &e in &self.entries {
            ctx.despawn(e);
        }
        self.entries.clear();
        self.rows.clear();
        let p = style::palette();
        let Some(map) = d.actions.as_ref() else {
            let l = ctx.spawn_child(
                self.list,
                Label::new("The game has no action map yet: Add action makes actions.ron")
                    .with_color(p.text_muted)
                    .with_min_size(Vec2::new(0.0, FIELD_H + 2.0 * space::SM))
                    .with_offset(Vec2::new(PAD_X, 0.0)),
            );
            self.entries.push(l);
            return;
        };
        let icons = self.icons;
        for (i, a) in map.actions.iter().enumerate() {
            let line = ctx.spawn_child(
                self.list,
                Panel::new()
                    .with_background(p.line)
                    .with_border(0.0, None)
                    .with_min_size(Vec2::new(0.0, 1.0)),
            );
            self.entries.push(line);
            let listening = d.listening.filter(|(at, _)| *at == i).map(|(_, l)| l);
            let mut row_box = HBox::new()
                .with_spacing(space::LG)
                .with_padding(table_pad());
            row_box.base_mut().min_size = Vec2::new(0.0, FIELD_H + 2.0 * space::SM);
            let row = ctx.spawn_child(self.list, row_box);
            self.entries.push(row);
            // The name, or a field while renamed.
            let col = ctx.spawn_child(row, VBox::new().with_min_size(Vec2::new(150.0, 0.0)));
            ctx.spawn_child(col, Panel::transparent().expanding());
            let name_field = if d.renaming == Some(i) {
                let mut f = TextInput::new().with_min_size(Vec2::new(150.0, CONTROL_H));
                f.set_text(a.name.as_str());
                let id = ctx.spawn_child(col, f);
                // The keyboard goes to it once it is laid out.
                self.focus_next = Some(id);
                Some(id)
            } else {
                ctx.spawn_child(
                    col,
                    Label::new(a.name.as_str()).with_role(TextRole::Heading),
                );
                None
            };
            ctx.spawn_child(col, Panel::transparent().expanding());
            // The keycaps.
            let col = ctx.spawn_child(row, VBox::new().expanding());
            ctx.spawn_child(col, Panel::transparent().expanding());
            let caps_row = ctx.spawn_child(col, HBox::new().with_spacing(space::XS));
            ctx.spawn_child(col, Panel::transparent().expanding());
            let mut caps = Vec::new();
            for text in binding_caps(a) {
                let cap = Keycap::new(text)
                    .closable()
                    .with_size(style::theme().font_size_small)
                    .with_colors(p.keycap, p.keycap_border, p.text);
                caps.push(ctx.spawn_child(caps_row, cap));
            }
            if let Some(l) = listening {
                let words = match l {
                    Listen::Key => "Press a key…",
                    Listen::Pad => "Press a pad button…",
                    Listen::Any => "Press a key or a pad button…",
                };
                ctx.spawn_child(
                    caps_row,
                    Keycap::new(words)
                        .with_dot(p.accent)
                        .with_size(style::theme().font_size_small)
                        .with_colors(p.tab_active, p.accent, p.tab_active_text),
                );
            }
            let mut add_b = Button::new("Add")
                .flat()
                .with_size(style::theme().font_size_small)
                .with_padding(Vec2::new(space::SM, space::XXS))
                .with_tooltip("Add a key or a pad button")
                .with_min_size(Vec2::new(0.0, space::XL));
            if let Some(sheet) = icons {
                add_b = add_b
                    .with_icon(sheet.image(Icon::Plus))
                    .with_icon_size(space::MD);
            }
            let key = ctx.spawn_child(caps_row, add_b);
            // Rename and Delete.
            let tool = |ctx: &mut NodeContext, text: &str, tip: &str, icon: Icon| {
                let mut b = Button::new(text)
                    .flat()
                    .with_tooltip(tip)
                    .with_padding(Vec2::splat(space::XS))
                    .with_min_size(Vec2::splat(CONTROL_H));
                if let Some(sheet) = icons {
                    b.set_icon(Some(ButtonIcon {
                        size: space::ICON,
                        only: true,
                        tint: Some(p.text_muted),
                        ..ButtonIcon::new(sheet.image(icon))
                    }));
                }
                let col = ctx.spawn_child(row, VBox::new());
                ctx.spawn_child(col, Panel::transparent().expanding());
                let id = ctx.spawn_child(col, b);
                ctx.spawn_child(col, Panel::transparent().expanding());
                id
            };
            let rename = tool(ctx, "Rename", "Rename", Icon::Rename);
            let remove = tool(ctx, "×", "Delete the action", Icon::Delete);
            self.rows.push(ActionRow {
                key,
                pad: key,
                rename,
                remove,
                caps,
                name_field,
            });
        }
    }

    /// Give the shell and the rows their icons.
    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.icons = Some(sheet);
        self.shell.set_icons(tree, sheet);
        if let Some(b) = node_mut::<Button>(tree, self.add_action) {
            b.set_icon(Some(ButtonIcon {
                size: 14.0,
                tint: Some(style::palette().accent_text),
                ..ButtonIcon::new(sheet.image(Icon::Plus))
            }));
        }
        // Rows are rebuilt with them.
        self.shown = None;
    }

    /// The command a click on `button` asks for, if it is ours.
    pub fn on_click(&mut self, tree: &mut NodeTree, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(action) = self.shell.click(button) {
            return match action {
                dialog::ShellAction::Page(0) => {
                    self.show_page(tree, SettingsPage::General);
                    None
                }
                dialog::ShellAction::Page(1) => {
                    self.show_page(tree, SettingsPage::Input);
                    None
                }
                dialog::ShellAction::Page(_) => None,
                dialog::ShellAction::Close | dialog::ShellAction::Cancel => Some(C::CancelSettings),
                dialog::ShellAction::Primary => Some(C::SaveSettings),
            };
        }
        for (i, r) in self.rows.iter().enumerate() {
            let command = match button {
                b if b == r.key => C::ListenAction(i, Listen::Any),
                b if b == r.rename => C::EditAction(i, ActionEdit::StartRename),
                b if b == r.remove => C::RemoveAction(i),
                _ => continue,
            };
            return Some(command);
        }
        if button == self.add_action {
            let name = tree
                .get_as::<TextInput>(self.new_action)
                .map(|f| f.text().trim().to_string())
                .unwrap_or_default();
            if let Some(f) = node_mut::<TextInput>(tree, self.new_action) {
                f.set_text("");
            }
            return Some(C::AddAction(name));
        }
        let fit = self.fields.fits.iter().position(|&b| b == button)?;
        Some(C::SetCanvasFit(CanvasFit::ALL[fit]))
    }

    /// The unbind a click on a keycap's × asks for.
    fn on_keycap(&self, keycap: NodeId) -> Option<EditorCommand> {
        self.rows.iter().enumerate().find_map(|(i, r)| {
            let j = r.caps.iter().position(|&c| c == keycap)?;
            Some(EditorCommand::EditAction(i, ActionEdit::Unbind(j)))
        })
    }

    /// What a switch flip asks.
    fn on_toggle(&self, switch: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        [
            (self.fields.resizable, C::ToggleResizable),
            (self.fields.fullscreen, C::ToggleFullscreen),
            (self.fields.sharp, C::ToggleSharpPixels),
        ]
        .into_iter()
        .find(|(s, _)| *s == switch)
        .map(|(_, c)| c)
    }
}

fn emit(ctx: &mut NodeContext, command: Option<EditorCommand>) {
    if let Some(command) = command {
        let me = ctx.current_id();
        ctx.emit(CommandRequested {
            sender: me,
            command,
        });
    }
}

impl ember_scene::Node for SettingsPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<SettingsPanel>(me).cloned() else {
                return;
            };
            let command = panel.on_click(ctx.tree(), ev.button);
            if let Some(slot) = node_mut::<SettingsPanel>(ctx.tree(), me) {
                *slot = panel;
            }
            emit(ctx, command);
        });
        ctx.connect::<Toggled>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<SettingsPanel>(me)
                .and_then(|p| p.on_toggle(ev.switch));
            emit(ctx, command);
        });
        ctx.connect::<KeycapClosed>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<SettingsPanel>(me)
                .and_then(|p| p.on_keycap(ev.keycap));
            emit(ctx, command);
        });
        ctx.connect::<TextChanged>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<SettingsPanel>(me).cloned() else {
                return;
            };
            if ev.input == panel.shell.search {
                let query = ctx
                    .tree()
                    .get_as::<TextInput>(ev.input)
                    .map(|f| f.text().to_string())
                    .unwrap_or_default();
                panel.shell.filter(ctx.tree(), &query);
                panel.page = if panel.shell.page == 1 {
                    SettingsPage::Input
                } else {
                    SettingsPage::General
                };
                if let Some(slot) = node_mut::<SettingsPanel>(ctx.tree(), me) {
                    *slot = panel;
                }
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<SettingsPanel>(me).cloned() else {
                return;
            };
            if ev.input == panel.new_action {
                let command = panel.on_click(ctx.tree(), panel.add_action);
                emit(ctx, command);
                return;
            }
            let renamed = panel
                .rows
                .iter()
                .position(|r| r.name_field == Some(ev.input));
            if let Some(i) = renamed {
                let name = ctx
                    .tree()
                    .get_as::<TextInput>(ev.input)
                    .map(|f| f.text().trim().to_string())
                    .unwrap_or_default();
                emit(
                    ctx,
                    Some(EditorCommand::EditAction(i, ActionEdit::Rename(name))),
                );
            }
        });
    }
}

// --- The editor's side ------------------------------------------------------

impl super::EditorApp {
    /// Keys while Project Settings is open: listening and renaming
    /// first (Esc stops them), then Esc cancels, Cmd+S or Return saves,
    /// and a click beside the dialog closes it when nothing changed.
    pub(super) fn project_settings_keys(
        &mut self,
        input: &ember_input::Input,
        escape: bool,
        tree: &mut NodeTree,
        panels: super::Panels,
    ) {
        let Some(d) = self.settings.as_mut() else {
            return;
        };
        if d.renaming.is_some() {
            if escape {
                d.renaming = None;
            }
            return;
        }
        let listening = d.listening.is_some();
        self.settings_keys(input, escape);
        if listening {
            return;
        }
        let Some(sp) = super::panel_of::<SettingsPanel>(tree, panels.settings).cloned() else {
            return;
        };
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        let keys = dialog::keys(input, tree, focused);
        if escape {
            self.cancel_settings(tree, panels);
        } else if keys.save || keys.enter {
            self.request(EditorCommand::SaveSettings);
        } else if input.mouse_left_pressed
            && sp.shell.outside(tree, input.mouse_pos)
            && self.settings_changes(tree, panels) == 0
        {
            self.request(EditorCommand::CloseSettings);
        }
    }

    /// How many changes Project Settings holds.
    fn settings_changes(&self, tree: &NodeTree, panels: super::Panels) -> usize {
        let (Some(d), Some(sp)) = (
            self.settings.as_ref(),
            super::panel_of::<SettingsPanel>(tree, panels.settings),
        ) else {
            return 0;
        };
        change_count(d, &sp.typed(tree))
    }

    /// Close Project Settings, asking first when something changed.
    pub(super) fn cancel_settings(&mut self, tree: &mut NodeTree, panels: super::Panels) {
        let n = self.settings_changes(tree, panels);
        let Some(d) = self.settings.as_ref() else {
            return;
        };
        if n == 0 {
            self.request(EditorCommand::CloseSettings);
            return;
        }
        let project_changed =
            super::panel_of::<SettingsPanel>(tree, panels.settings).is_some_and(|sp| {
                let mut general = d.clone();
                general.actions = general.original_actions.clone();
                change_count(&general, &sp.typed(tree)) > 0
            });
        let actions_changed = d.actions != d.original_actions;
        let actions_file = d
            .project
            .actions
            .clone()
            .unwrap_or_else(|| "actions.ron".into());
        let files = match (project_changed, actions_changed) {
            (true, true) => format!("{} and {actions_file}", ember_assets::project::PROJECT_FILE),
            (false, true) => actions_file,
            _ => ember_assets::project::PROJECT_FILE.to_string(),
        };
        let lost = if n == 1 {
            "your change is lost".to_string()
        } else {
            format!("your {n} changes are lost")
        };
        let text = super::AlertText {
            title: format!("Save the changes to {files}?"),
            message: format!("You are closing Project Settings. Without saving, {lost}."),
            danger: Some("Don't save".into()),
            primary: "Save".into(),
        };
        let commands = super::alert::AlertCommands {
            primary: EditorCommand::SaveSettings,
            cancel: EditorCommand::CancelQuit,
            danger: Some(EditorCommand::CloseSettings),
        };
        if let Some(mut a) = node_mut::<super::UnsavedAlert>(tree, panels.alert).cloned() {
            a.ask(tree, &text, commands);
            if let Some(slot) = node_mut::<super::UnsavedAlert>(tree, panels.alert) {
                *slot = a;
            }
        }
    }

    /// Unbind, start renaming or rename action `i`.
    pub(super) fn edit_action(
        &mut self,
        i: usize,
        edit: ActionEdit,
        tree: &mut NodeTree,
        panels: super::Panels,
    ) {
        let Some(d) = self.settings.as_mut() else {
            return;
        };
        let Some(map) = d.actions.as_mut() else {
            return;
        };
        if i >= map.actions.len() {
            return;
        }
        match edit {
            ActionEdit::Unbind(j) => {
                if crate::settings::unbind(&mut map.actions[i], j) {
                    d.note.clear();
                }
            }
            ActionEdit::StartRename => {
                d.listening = None;
                d.renaming = Some(i);
            }
            ActionEdit::Rename(name) => {
                let old = map.actions[i].name.clone();
                if name == old {
                    d.renaming = None;
                } else if name.is_empty() {
                    d.note = "Type the action's name first".into();
                } else if name.chars().any(char::is_whitespace) {
                    d.note = "An action's name has no spaces: use move_left".into();
                } else if map.actions.iter().any(|a| a.name == name) {
                    d.note = format!("There is already an action {name}");
                } else {
                    map.actions[i].name = name.clone();
                    d.renaming = None;
                    d.note = format!("Renamed {old} to {name}: scripts asking for {old} get false");
                }
                if d.renaming.is_none()
                    && let Some(r) = node_mut::<UiRoot>(tree, panels.ui_root)
                {
                    r.request_focus(None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_hints_name_common_shapes_and_whole_scales() {
        assert_eq!(aspect_text("960", "540"), "16:9");
        assert_eq!(aspect_text("1024", "768"), "4:3");
        assert_eq!(aspect_text("1000", "333"), "");
        assert_eq!(aspect_text("", "540"), "");
        assert_eq!(scale_text(("960", "540"), ("320", "180")), "×3");
        assert_eq!(scale_text(("960", "540"), ("400", "180")), "");
        assert_eq!(scale_text(("960", "540"), ("", "")), "");
    }

    #[test]
    fn the_footer_counts_changes() {
        assert_eq!(changes_text(0), "No changes yet");
        assert_eq!(changes_text(1), "1 change not saved yet");
        assert_eq!(changes_text(2), "2 changes not saved yet");
    }
}
