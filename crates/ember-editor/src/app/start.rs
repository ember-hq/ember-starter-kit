//! The start screen (E1, ADR-071): what the editor shows with no game
//! open.
//!
//! ```text
//! StartScreen               root: the recent list, the New Game form
//! └── UiRoot
//!     ├── Home              Ember · New Game… · Open Game… | Recent games
//!     ├── NewGameModal      name, slug, location, template, resolution,
//!     │                     filter; Cancel · Create
//!     └── FolderBrowser     a folder's subfolders: Browse… picks the
//!                           location, Open Game… a project folder
//! ```
//!
//! macroquad has no native file dialogs, so folders are picked in the
//! [`FolderBrowser`](StartUi::browser) popup. Opening a game (a recent
//! row, Open Game…, or Create) builds the editor for its main scene and
//! changes the window's scene to it (`NodeContext::change_scene`); File
//! › Close Game in the editor comes back here the same way.

use super::dialog::{self, FIELD_H, ghost, primary, small_card, title_label};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    add, attach_editor, is_shown, node_mut, place, set_button, set_field, set_label, set_visible,
};
use crate::project::{
    self, NewGame, RESOLUTIONS, SlugState, TEMPLATES, open_project, pixel_by_default, project_dir,
    slugify,
};
use crate::recent::{self, RecentGames};
use ember_assets::storage::Storage;
use ember_core::ClassDB;
use ember_core::math::Rect;
use ember_input::Key;
use ember_scene::{
    Node, NodeContext, NodeId, NodeName, NodeTree, SceneChange, SceneError, SceneLibrary,
};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MODAL_W: f32 = 560.0;
const BROWSER_W: f32 = 560.0;
/// The folder list's least and most height: it grows with the window.
const BROWSER_LIST_H: f32 = 260.0;
const BROWSER_LIST_MAX: f32 = 520.0;
/// The browser's card without its list (title, path, footer, padding).
const BROWSER_CHROME_H: f32 = 196.0;
const FIELD_LABEL_W: f32 = 96.0;
/// The room a popup leaves to the window's edges.
const POPUP_MARGIN: f32 = space::XXL;
/// The home's room to the window's edges, and between its columns.
const MARGIN: f32 = space::XXL;
const COLUMN_GAP: f32 = space::XXL;
const LEFT_W: f32 = 260.0;

/// What the start screen opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartMode {
    #[default]
    Home,
    /// The New Game form open (File › New Game… in the editor).
    NewGame,
    /// The folder browser open to pick a game (File › Open Game…).
    OpenGame,
}

/// What the folder browser picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseFor {
    /// The New Game form's location.
    Location,
    /// A project folder to open.
    Game,
}

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Click(NodeId),
    Text(NodeId, String),
    Submit(NodeId),
}

/// The start screen's widget ids.
#[derive(Debug, Clone)]
pub struct StartUi {
    pub ui_root: NodeId,
    pub home: NodeId,
    pub new_game: NodeId,
    pub open_game: NodeId,
    /// "Watch a demo": one button per built-in demo, in
    /// `crate::demo::BUILT_IN`'s order.
    pub demos: Vec<NodeId>,
    pub recent_scroll: NodeId,
    pub recent_list: NodeId,
    pub status: NodeId,
    // The New Game form.
    pub modal: NodeId,
    pub card: NodeId,
    pub name_field: NodeId,
    pub slug_field: NodeId,
    pub slug_state: NodeId,
    pub location_field: NodeId,
    pub browse: NodeId,
    pub templates: Vec<NodeId>,
    pub template_text: NodeId,
    pub resolutions: Vec<NodeId>,
    pub width_field: NodeId,
    pub height_field: NodeId,
    pub pixel: NodeId,
    pub smooth: NodeId,
    pub path_text: NodeId,
    pub error_text: NodeId,
    pub cancel: NodeId,
    pub create: NodeId,
    /// The form's × (Esc).
    pub close: NodeId,
    // The folder browser.
    pub browser: NodeId,
    pub browser_card: NodeId,
    pub browser_title: NodeId,
    pub browser_path: NodeId,
    pub browser_scroll: NodeId,
    pub browser_list: NodeId,
    pub up: NodeId,
    pub browser_cancel: NodeId,
    pub choose: NodeId,
    /// The browser's × (Esc).
    pub browser_close: NodeId,
}

/// One row of the recent list.
#[derive(Debug, Clone)]
pub struct RecentRow {
    pub row: NodeId,
    pub open: NodeId,
    /// "Remove from list", on a game whose folder is gone.
    pub remove: Option<NodeId>,
    pub path: PathBuf,
}

/// The start screen: owns the recent list and the New Game form.
pub struct StartScreen {
    name: String,
    classes: Arc<ClassDB>,
    /// Where the recent list is kept.
    pub store: Storage,
    pub recent: RecentGames,
    /// The message under the buttons.
    pub status: String,
    pub ui: Option<StartUi>,
    /// The New Game form's values, while it is open.
    pub form: Option<NewGame>,
    /// The slug was typed by hand: the name no longer rewrites it.
    slug_edited: bool,
    /// Why the last Create failed.
    create_error: Option<String>,
    /// The folder browser: what it picks and the folder it shows.
    pub browse: Option<(BrowseFor, PathBuf)>,
    pub rows: Vec<RecentRow>,
    /// The browser's subfolder buttons.
    pub folders: Vec<(NodeId, PathBuf)>,
    rows_stale: bool,
    folders_stale: bool,
    mode: StartMode,
    pending: Vec<Event>,
}

impl StartScreen {
    pub fn new(classes: impl Into<Arc<ClassDB>>, store: Storage) -> Self {
        let recent = RecentGames::load(&store);
        Self {
            name: "StartScreen".into(),
            classes: classes.into(),
            store,
            recent,
            status: String::new(),
            ui: None,
            form: None,
            slug_edited: false,
            create_error: None,
            browse: None,
            rows: Vec::new(),
            folders: Vec::new(),
            rows_stale: true,
            folders_stale: false,
            mode: StartMode::Home,
            pending: Vec::new(),
        }
    }

    /// Open on the New Game form or the folder browser.
    pub fn with_mode(mut self, mode: StartMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_status(mut self, status: impl Into<String>) -> Self {
        self.status = status.into();
        self
    }

    /// The folder a new game goes in: the last one used, else
    /// `~/EmberGames`.
    pub fn default_location(&self) -> PathBuf {
        self.recent
            .last_location
            .clone()
            .unwrap_or_else(project::default_location)
    }

    /// Open the New Game form, reset.
    pub fn open_form(&mut self, tree: &mut NodeTree) {
        let form = NewGame::new(self.default_location());
        self.slug_edited = false;
        self.create_error = None;
        if let Some(ui) = &self.ui {
            set_field(tree, ui.name_field, form.name.as_str());
            set_field(tree, ui.slug_field, form.slug.as_str());
            set_field(tree, ui.location_field, form.location.display().to_string());
            set_field(tree, ui.width_field, form.resolution.0.to_string());
            set_field(tree, ui.height_field, form.resolution.1.to_string());
            set_visible(tree, ui.modal, true);
            if let Some(root) = node_mut::<UiRoot>(tree, ui.ui_root) {
                root.request_focus(Some(ui.name_field));
            }
        }
        self.form = Some(form);
    }

    pub fn close_form(&mut self, tree: &mut NodeTree) {
        self.form = None;
        if let Some(ui) = &self.ui {
            set_visible(tree, ui.modal, false);
            if let Some(root) = node_mut::<UiRoot>(tree, ui.ui_root) {
                root.request_focus(None);
            }
        }
    }

    /// Show the folder browser at `dir` (its nearest existing folder).
    pub fn open_browser(&mut self, tree: &mut NodeTree, what: BrowseFor, dir: PathBuf) {
        let dir = dir
            .ancestors()
            .find(|d| d.is_dir())
            .map(Path::to_path_buf)
            .or_else(project::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        self.browse = Some((what, dir));
        self.folders_stale = true;
        if let Some(ui) = &self.ui {
            let title = match what {
                BrowseFor::Location => "Choose where to create the game",
                BrowseFor::Game => "Open a game folder",
            };
            set_label(tree, ui.browser_title, title);
            set_visible(tree, ui.browser, true);
        }
    }

    pub fn close_browser(&mut self, tree: &mut NodeTree) {
        self.browse = None;
        if let Some(ui) = &self.ui {
            set_visible(tree, ui.browser, false);
        }
    }

    /// Show `dir` in the open browser.
    pub fn browse_to(&mut self, dir: PathBuf) {
        if let Some((_, current)) = &mut self.browse {
            *current = dir;
            self.folders_stale = true;
        }
    }

    /// Open the project folder `path` in the editor: the window's scene
    /// becomes the editor. On error the start screen stays and says why.
    pub fn open_game(&mut self, path: &Path, ctx: &mut NodeContext, status: Option<String>) {
        match open_project(path, Arc::clone(&self.classes)) {
            Ok(opened) => {
                self.recent
                    .touch(&opened.project.name, &opened.dir, recent::now());
                self.recent.save(&self.store);
                let mut app = opened.app.with_storage(self.store.clone());
                app.status = status.unwrap_or_else(|| format!("Opened {}", opened.project.name));
                ctx.change_scene(SceneChange::build(
                    move |tree: &mut NodeTree, _: &SceneLibrary| -> Result<NodeId, SceneError> {
                        Ok(attach_editor(tree, app))
                    },
                ));
            }
            Err(e) => self.status = format!("Cannot open {}: {e}", short_path(path, 28)),
        }
    }

    /// Create the game the form describes, then open it.
    pub fn create(&mut self, ctx: &mut NodeContext) {
        let Some(form) = self.form.clone() else {
            return;
        };
        match form.create() {
            Ok(path) => {
                self.recent.last_location = Some(form.location.clone());
                self.recent.save(&self.store);
                self.close_form(ctx.tree());
                let name = form.name.trim().to_string();
                self.open_game(&path, ctx, Some(format!("Created {name}")));
            }
            Err(e) => self.create_error = Some(e.to_string()),
        }
    }

    fn rebuild_recent(&mut self, ctx: &mut NodeContext, ui: &StartUi) {
        for row in std::mem::take(&mut self.rows) {
            ctx.despawn(row.row);
        }
        let theme = style::theme();
        let now = recent::now();
        if self.recent.games.is_empty() {
            let row = ctx.spawn_child(
                ui.recent_list,
                Label::new("Games you open or create show up here.")
                    .with_color(theme.text_dim)
                    .with_min_size(Vec2::new(0.0, CONTROL_H)),
            );
            let open = row;
            self.rows.push(RecentRow {
                row,
                open,
                remove: None,
                path: PathBuf::new(),
            });
            return;
        }
        for game in self.recent.games.clone() {
            let row = ctx.spawn_child(ui.recent_list, HBox::new().with_spacing(space::SM));
            let exists = game.exists();
            let hint = if exists {
                format!(
                    "{}   ·   {}",
                    short_path(&game.path, 48),
                    recent::ago(game.opened, now)
                )
            } else {
                format!("missing: {}", short_path(&game.path, 40))
            };
            let open = Button::new(game.name.as_str())
                .flat()
                .with_hint(hint)
                .with_min_size(Vec2::new(0.0, ROW_H + space::MD))
                .expanding();
            let open = ctx.spawn_child(row, if exists { open } else { open.disabled() });
            let remove = (!exists).then(|| {
                ctx.spawn_child(
                    row,
                    Button::new("Remove from list").with_min_size(Vec2::new(0.0, FIELD_H)),
                )
            });
            self.rows.push(RecentRow {
                row,
                open,
                remove,
                path: game.path.clone(),
            });
        }
    }

    fn rebuild_folders(&mut self, ctx: &mut NodeContext, ui: &StartUi) {
        for (button, _) in std::mem::take(&mut self.folders) {
            ctx.despawn(button);
        }
        let Some((_, dir)) = self.browse.clone() else {
            return;
        };
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .filter(|p| {
                        p.file_name()
                            .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
                    })
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for path in dirs {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let game = project_dir(&path).is_some();
            let b = Button::new(format!("{}  {name}", if game { "◆" } else { "▶" }))
                .flat()
                .with_hint(if game { "game" } else { "" })
                .with_min_size(Vec2::new(0.0, ROW_H));
            self.folders
                .push((ctx.spawn_child(ui.browser_list, b), path));
        }
        if let Some(s) = node_mut::<ScrollContainer>(ctx.tree(), ui.browser_scroll) {
            s.set_scroll(0.0);
        }
    }

    /// Fit the home columns and centre the popups in `viewport` (each
    /// by its height as last laid out); the folder list grows with the
    /// window's height.
    fn place(&self, tree: &mut NodeTree, ui: &StartUi, viewport: Rect) {
        let w = viewport.w;
        let h = viewport.h;
        let list = Vec2::new(
            (w - MARGIN * 2.0 - LEFT_W - COLUMN_GAP).max(120.0),
            (h - MARGIN * 2.0 - 44.0).max(80.0),
        );
        place::<ScrollContainer>(tree, ui.recent_scroll, Vec2::ZERO, list);
        let at = |tree: &NodeTree, card: NodeId, width: f32| {
            let height = tree.get_as::<Panel>(card).map_or(0.0, |c| c.rect().h);
            Vec2::new(
                ((w - width) * 0.5).max(space::SM).round(),
                ((h - height) * 0.5).max(space::LG).round(),
            )
        };
        let card_at = at(tree, ui.card, MODAL_W);
        place::<Panel>(tree, ui.card, card_at, Vec2::new(MODAL_W, 0.0));
        let browser_at = at(tree, ui.browser_card, BROWSER_W);
        place::<Panel>(tree, ui.browser_card, browser_at, Vec2::new(BROWSER_W, 0.0));
        place::<ScrollContainer>(
            tree,
            ui.browser_scroll,
            Vec2::ZERO,
            // The card's padding and the list's 1 pt frame.
            Vec2::new(
                BROWSER_W - 2.0 * space::DIALOG_PAD - 2.0,
                browser_list_height(h),
            ),
        );
    }

    fn handle(&mut self, event: Event, ctx: &mut NodeContext, ui: &StartUi) {
        match event {
            Event::Click(b) => self.click(b, ctx, ui),
            Event::Text(field, text) => self.typed(field, text, ctx.tree(), ui),
            Event::Submit(field) => {
                let in_form = [
                    ui.name_field,
                    ui.slug_field,
                    ui.location_field,
                    ui.width_field,
                    ui.height_field,
                ]
                .contains(&field);
                if in_form && self.form.is_some() && self.browse.is_none() {
                    self.create(ctx);
                }
            }
        }
    }

    fn click(&mut self, b: NodeId, ctx: &mut NodeContext, ui: &StartUi) {
        if b == ui.new_game {
            self.open_form(ctx.tree());
        } else if b == ui.open_game {
            let dir = self
                .recent
                .games
                .first()
                .and_then(|g| g.path.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| self.default_location());
            self.open_browser(ctx.tree(), BrowseFor::Game, dir);
        } else if let Some(index) = ui.demos.iter().position(|&d| d == b) {
            // Only a click here starts one: the bridge cannot.
            self.status = match crate::demo::launch_built_in(index) {
                Ok(()) => "A demo opens in a new window".into(),
                Err(e) => format!("The demo cannot start: {e}"),
            };
        } else if let Some(row) = self.rows.iter().find(|r| r.open == b).cloned() {
            self.open_game(&row.path, ctx, None);
        } else if let Some(row) = self.rows.iter().find(|r| r.remove == Some(b)).cloned() {
            let name = self
                .recent
                .games
                .iter()
                .find(|g| g.path == row.path)
                .map(|g| g.name.clone());
            self.recent.remove(&row.path);
            self.recent.save(&self.store);
            self.rows_stale = true;
            self.status = format!(
                "Removed {} from the list",
                name.unwrap_or_else(|| short_path(&row.path, 28))
            );
        } else if b == ui.browser_cancel || b == ui.browser_close {
            self.close_browser(ctx.tree());
        } else if b == ui.up {
            if let Some(parent) = self
                .browse
                .as_ref()
                .and_then(|(_, d)| d.parent().map(Path::to_path_buf))
            {
                self.browse_to(parent);
            }
        } else if let Some((_, path)) = self.folders.iter().find(|(f, _)| *f == b).cloned() {
            self.browse_to(path);
        } else if b == ui.choose {
            match self.browse.clone() {
                Some((BrowseFor::Location, dir)) => {
                    if let Some(form) = &mut self.form {
                        form.location = dir.clone();
                    }
                    set_field(ctx.tree(), ui.location_field, dir.display().to_string());
                    self.close_browser(ctx.tree());
                }
                Some((BrowseFor::Game, dir)) if project_dir(&dir).is_some() => {
                    self.close_browser(ctx.tree());
                    self.open_game(&dir, ctx, None);
                }
                _ => {}
            }
        } else if self.form.is_some() {
            self.form_click(b, ctx, ui);
        }
    }

    fn form_click(&mut self, b: NodeId, ctx: &mut NodeContext, ui: &StartUi) {
        if b == ui.cancel || b == ui.close {
            self.close_form(ctx.tree());
            return;
        }
        if b == ui.create {
            self.create(ctx);
            return;
        }
        if b == ui.browse {
            let dir = self
                .form
                .as_ref()
                .map_or_else(|| self.default_location(), |f| f.location.clone());
            self.open_browser(ctx.tree(), BrowseFor::Location, dir);
            return;
        }
        let tree = ctx.tree();
        let Some(form) = &mut self.form else { return };
        if let Some(i) = ui.templates.iter().position(|&t| t == b) {
            form.template = i;
        } else if let Some(i) = ui.resolutions.iter().position(|&r| r == b) {
            form.resolution = RESOLUTIONS[i];
            form.pixel = pixel_by_default(form.resolution);
            set_field(tree, ui.width_field, form.resolution.0.to_string());
            set_field(tree, ui.height_field, form.resolution.1.to_string());
        } else if b == ui.pixel {
            form.pixel = true;
        } else if b == ui.smooth {
            form.pixel = false;
        }
    }

    fn typed(&mut self, field: NodeId, text: String, tree: &mut NodeTree, ui: &StartUi) {
        let Some(form) = &mut self.form else { return };
        self.create_error = None;
        if field == ui.name_field {
            form.name = text;
            if !self.slug_edited {
                form.slug = slugify(&form.name);
                set_field(tree, ui.slug_field, form.slug.as_str());
            }
        } else if field == ui.slug_field {
            form.slug = text;
            self.slug_edited = true;
        } else if field == ui.location_field {
            form.location = expand_home(&text);
        } else if field == ui.width_field {
            form.resolution.0 = text.trim().parse().unwrap_or(0);
        } else if field == ui.height_field {
            form.resolution.1 = text.trim().parse().unwrap_or(0);
        }
    }

    /// Push the state into the widgets.
    fn sync(&self, tree: &mut NodeTree, ui: &StartUi) {
        set_label(tree, ui.status, self.status.as_str());
        if let Some(form) = &self.form {
            let (slug, color) = match form.slug_state() {
                SlugState::Ok => ("✓", style::palette().success),
                SlugState::Invalid => ("a-z 0-9 -", style::palette().error),
                SlugState::Exists => ("already exists", style::palette().error),
            };
            set_label(tree, ui.slug_state, slug);
            if let Some(l) = node_mut::<Label>(tree, ui.slug_state) {
                l.color = Some(color);
            }
            for (i, &t) in ui.templates.iter().enumerate() {
                if let Some(button) = node_mut::<Button>(tree, t) {
                    button.set_selected(i == form.template);
                }
            }
            let description = TEMPLATES.get(form.template).map_or("", |t| t.description);
            set_label(tree, ui.template_text, description);
            for (i, &r) in ui.resolutions.iter().enumerate() {
                if let Some(button) = node_mut::<Button>(tree, r) {
                    button.set_selected(RESOLUTIONS[i] == form.resolution);
                }
            }
            for (id, on) in [(ui.pixel, form.pixel), (ui.smooth, !form.pixel)] {
                if let Some(button) = node_mut::<Button>(tree, id) {
                    button.set_selected(on);
                }
            }
            set_label(tree, ui.path_text, short_path(&form.path(), PATH_CHARS));
            let problem = self.create_error.clone().or_else(|| form.problem());
            set_label(tree, ui.error_text, problem.clone().unwrap_or_default());
            if let Some(button) = node_mut::<Button>(tree, ui.create)
                && button.is_disabled() != problem.is_some()
            {
                button.set_disabled(problem.is_some());
            }
        }
        if let Some((what, dir)) = &self.browse {
            set_label(tree, ui.browser_path, short_path(dir, 56));
            let (text, enabled) = match what {
                BrowseFor::Location => ("Choose this folder", true),
                BrowseFor::Game => ("Open", project_dir(dir).is_some()),
            };
            set_button(tree, ui.choose, text);
            if let Some(button) = node_mut::<Button>(tree, ui.choose)
                && button.is_disabled() == enabled
            {
                button.set_disabled(!enabled);
            }
            if let Some(button) = node_mut::<Button>(tree, ui.up)
                && button.is_disabled() == dir.parent().is_some()
            {
                button.set_disabled(dir.parent().is_none());
            }
        }
    }

    /// The popup on top is open: the New Game form or the browser.
    pub fn popup_open(&self, tree: &NodeTree) -> bool {
        self.ui
            .as_ref()
            .is_some_and(|ui| is_shown(tree, ui.modal) || is_shown(tree, ui.browser))
    }
}

/// How many characters of a path the form and the browser show.
pub const PATH_CHARS: usize = 64;

/// `path` for a label: the home folder as `~`, and at most `max`
/// characters, cut from the front (`…/games/my-game`).
pub fn short_path(path: &Path, max: usize) -> String {
    let full = path.display().to_string();
    let text = match project::home_dir().map(|h| h.display().to_string()) {
        Some(home) if !home.is_empty() && full.starts_with(&home) => {
            format!("~{}", &full[home.len()..])
        }
        _ => full,
    };
    let count = text.chars().count();
    if count <= max {
        return text;
    }
    let tail: String = text.chars().skip(count - (max - 1)).collect();
    format!("…{tail}")
}

/// `~` or `~/…` from the home folder.
pub fn expand_home(text: &str) -> PathBuf {
    let text = text.trim();
    if text == "~" {
        return project::home_dir().unwrap_or_else(|| PathBuf::from(text));
    }
    if let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = project::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(text)
}

impl ember_core::Object for StartScreen {
    fn class_name() -> &'static str {
        "EditorStartScreen"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl NodeName for StartScreen {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

fn queue(ctx: &mut NodeContext, event: Event) {
    let me = ctx.current_id();
    if let Some(screen) = node_mut::<StartScreen>(ctx.tree(), me) {
        screen.pending.push(event);
    }
}

impl Node for StartScreen {
    fn ready(&mut self, ctx: &mut NodeContext) {
        crate::font::install_default_font(ctx.render());
        let me = ctx.current_id();
        // The logo's name in SemiBold (D7.6).
        crate::font::install_ui_fonts(ctx.render());
        let ui_root = ctx.tree().children(me).first().copied();
        if let Some(root) = ui_root.and_then(|id| node_mut::<UiRoot>(ctx.tree(), id)) {
            root.set_theme(style::theme());
        }
        ctx.connect::<ButtonClicked>(me, |ctx, ev| queue(ctx, Event::Click(ev.button)));
        ctx.connect::<TextChanged>(me, |ctx, ev| {
            queue(ctx, Event::Text(ev.input, ev.text.clone()));
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| queue(ctx, Event::Submit(ev.input)));
        // The dialogs' crosses get the sheet's ×.
        if let (Some(ui), Some(sheet)) =
            (self.ui.clone(), crate::icons::IconSheet::load(ctx.render()))
        {
            for close in [ui.close, ui.browser_close] {
                dialog::paint_close(ctx.tree(), close, sheet);
            }
        }
        match self.mode {
            StartMode::Home => {}
            StartMode::NewGame => self.open_form(ctx.tree()),
            StartMode::OpenGame => {
                let dir = self.default_location();
                self.open_browser(ctx.tree(), BrowseFor::Game, dir);
            }
        }
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        let Some(ui) = self.ui.clone() else { return };
        let viewport = ctx.viewport();
        self.place(ctx.tree(), &ui, viewport);
        let input = ctx.input().clone();
        if input.close_requested {
            ctx.quit();
            return;
        }
        let down = |keys: &[Key]| keys.iter().any(|&k| input.is_key_down(k));
        let ctrl = down(&[
            Key::LeftControl,
            Key::RightControl,
            Key::LeftSuper,
            Key::RightSuper,
        ]);
        let shift = down(&[Key::LeftShift, Key::RightShift]);
        if input.is_key_pressed(Key::Escape) {
            if self.browse.is_some() {
                self.close_browser(ctx.tree());
            } else if self.form.is_some() {
                self.close_form(ctx.tree());
            }
        }
        if ctrl && shift && input.is_key_pressed(Key::N) && self.form.is_none() {
            self.close_browser(ctx.tree());
            self.open_form(ctx.tree());
        }
        if ctrl && input.is_key_pressed(Key::O) && self.browse.is_none() {
            self.pending.push(Event::Click(ui.open_game));
        }
        for event in std::mem::take(&mut self.pending) {
            self.handle(event, ctx, &ui);
            if ctx.tree().scene_change_pending() {
                return;
            }
        }
        if self.rows_stale {
            self.rows_stale = false;
            self.rebuild_recent(ctx, &ui);
        }
        if self.folders_stale {
            self.folders_stale = false;
            self.rebuild_folders(ctx, &ui);
        }
        self.sync(ctx.tree(), &ui);
    }
}

// --- Building ------------------------------------------------------------

fn field_row(tree: &mut NodeTree, column: NodeId, label: &str) -> NodeId {
    let row = add(tree, column, HBox::new().with_spacing(space::LABEL_GAP));
    add(
        tree,
        row,
        Label::new(label)
            .with_role(TextRole::Secondary)
            .with_min_size(Vec2::new(FIELD_LABEL_W, FIELD_H)),
    );
    row
}

fn segment(text: &str) -> Button {
    Button::new(text)
        .flat()
        .with_align(Alignment::Center)
        .with_padding(Vec2::new(space::MD, space::XXS))
        .with_min_size(Vec2::new(0.0, SEGMENT_H))
}

/// A segment's height, inside its [`track`].
const SEGMENT_H: f32 = FIELD_H - 2.0 * TRACK_INSET;
const TRACK_INSET: f32 = space::XXS;

/// A track for segments of which one is picked (a template, a
/// resolution): a field's colours and edge around them, as a segmented
/// control. Returns the row the segments go in.
fn track(tree: &mut NodeTree, row: NodeId) -> NodeId {
    let p = style::palette();
    let track = add(
        tree,
        row,
        Panel::new()
            .with_background(p.field)
            .with_border(1.0, Some(p.field_border))
            .with_corner_radius(8.0)
            .with_padding(Margins::all(TRACK_INSET)),
    );
    add(tree, track, HBox::new().with_spacing(space::XXS))
}

/// The folder list's height in a window `window_h` high.
pub fn browser_list_height(window_h: f32) -> f32 {
    (window_h - 2.0 * POPUP_MARGIN - BROWSER_CHROME_H).clamp(BROWSER_LIST_H, BROWSER_LIST_MAX)
}

/// A popup's footer: a line across, then `left` (expanding) and the
/// buttons at the right, returned as the row they go in.
fn footer(tree: &mut NodeTree, column: NodeId) -> NodeId {
    add(
        tree,
        column,
        Panel::transparent().with_min_size(Vec2::new(0.0, space::XS)),
    );
    add(tree, column, HBox::new().with_spacing(space::SM))
}

/// Build the start screen under `screen` as the root of a new tree.
pub fn build_start_tree(screen: StartScreen) -> NodeTree {
    let mut tree = NodeTree::new();
    let root = build_start_into(&mut tree, screen);
    tree.set_root(root);
    tree
}

/// Build the start screen as a floating subtree of `tree` (for a scene
/// change); returns its root.
pub fn build_start_into(tree: &mut NodeTree, screen: StartScreen) -> NodeId {
    let theme = style::theme();
    let prefs = Some(screen.store.dir().to_path_buf());
    let root = tree.insert(screen);
    let ui_root = add(
        tree,
        root,
        UiRoot::new(theme.clone()).register::<super::flame::FlameMark>(),
    );

    // Home: two columns.
    let home = add(
        tree,
        ui_root,
        Panel::new()
            .with_background(style::palette().scene_view)
            .with_border(0.0, None)
            .with_anchors(Anchors::FULL_RECT),
    );
    let columns = add(
        tree,
        home,
        HBox::new()
            .with_spacing(COLUMN_GAP)
            .with_padding(Margins::all(MARGIN))
            .with_anchors(Anchors::FULL_RECT),
    );
    let left = add(
        tree,
        columns,
        VBox::new()
            .with_spacing(space::SM)
            .with_min_size(Vec2::new(LEFT_W, 0.0)),
    );
    // The logo: the flame, fully animated (D7.6), and the name.
    let brand = add(tree, left, HBox::new().with_spacing(space::MD));
    add(
        tree,
        brand,
        super::flame::FlameMark::new(48.0)
            .with_motion(super::flame::FlameMotion::Full)
            .with_prefs(prefs)
            .with_min_size(Vec2::new(48.0, 56.0)),
    );
    add(
        tree,
        brand,
        Label::new("Ember")
            .with_font(FontRole::Strong)
            .with_size(40.0)
            .with_color(style::palette().text_strong)
            .with_min_size(Vec2::new(0.0, 56.0)),
    );
    add(
        tree,
        left,
        Label::new(format!("Editor {}", env!("CARGO_PKG_VERSION"))).with_color(theme.text_dim),
    );
    add(
        tree,
        left,
        Panel::transparent().with_min_size(Vec2::new(0.0, space::LG)),
    );
    let new_game = add(
        tree,
        left,
        Button::new("New Game…")
            .with_style(ButtonStyle::Accent)
            .with_hint(style::shift_command_key("N"))
            .with_min_size(Vec2::new(LEFT_W, FIELD_H)),
    );
    let open_game = add(
        tree,
        left,
        Button::new("Open Game…")
            .with_hint(style::command_key("O"))
            .with_min_size(Vec2::new(LEFT_W, FIELD_H)),
    );
    add(
        tree,
        left,
        Panel::transparent().with_min_size(Vec2::new(0.0, space::LG)),
    );
    // The built-in demos: the editor shows itself, in a new window.
    add(tree, left, title_label("Watch a demo"));
    let demos = crate::demo::BUILT_IN
        .iter()
        .map(|demo| {
            let name = demo.title.strip_prefix("Demo: ").unwrap_or(demo.title);
            add(
                tree,
                left,
                Button::new(format!("▶  {name}"))
                    .with_style(ButtonStyle::Flat)
                    .with_align(Alignment::Left)
                    .with_hint(demo.length)
                    .with_tooltip("Plays in a new window: Space pauses, Esc stops")
                    .with_min_size(Vec2::new(LEFT_W, FIELD_H)),
            )
        })
        .collect::<Vec<_>>();
    add(
        tree,
        left,
        Panel::transparent().with_min_size(Vec2::new(0.0, space::MD)),
    );
    // Cut with "…" at the column's width: a long message (a path) must
    // never widen the column and push the recent games off the screen.
    let status = add(
        tree,
        left,
        Label::new("")
            .with_role(TextRole::Caption)
            .with_ellipsis()
            .with_min_size(Vec2::new(LEFT_W, 0.0)),
    );
    let right = add(
        tree,
        columns,
        VBox::new().with_spacing(space::SM).expanding(),
    );
    add(tree, right, title_label("Recent games"));
    let recent_scroll = add(tree, right, ScrollContainer::new());
    let recent_list = add(tree, recent_scroll, VBox::new().with_spacing(space::XXS));

    // The New Game form.
    let modal = add(
        tree,
        ui_root,
        // Dims the screen, takes every click and keeps the keyboard.
        Panel::scrim(style::palette().overlay),
    );
    let card = add(
        tree,
        modal,
        small_card().with_min_size(Vec2::new(MODAL_W, 0.0)),
    );
    // The whole card's width: the fields reach its right padding.
    let column = add(
        tree,
        card,
        VBox::new()
            .with_spacing(space::MD)
            .with_anchors(Anchors::FULL_RECT),
    );
    let head_row = add(tree, column, HBox::new().with_spacing(space::MD));
    let head = add(
        tree,
        head_row,
        VBox::new().with_spacing(space::STACK_GAP).expanding(),
    );
    add(tree, head, title_label("New Game"));
    add(
        tree,
        head,
        Label::new("A folder with a game, a first scene and a camera.")
            .with_role(TextRole::Secondary),
    );
    let close = dialog::close_top(tree, head_row);
    add(
        tree,
        column,
        Panel::transparent().with_min_size(Vec2::new(0.0, space::XS)),
    );
    let row = field_row(tree, column, "Name");
    let name_field = add(
        tree,
        row,
        TextInput::new()
            .with_max_len(project::MAX_NAME_LEN)
            .with_min_size(Vec2::new(0.0, FIELD_H))
            .expanding(),
    );
    let row = field_row(tree, column, "Slug");
    let slug_field = add(
        tree,
        row,
        TextInput::new()
            .with_max_len(64)
            .with_min_size(Vec2::new(0.0, FIELD_H))
            .expanding(),
    );
    let slug_state = add(
        tree,
        row,
        Label::new("")
            .with_role(TextRole::Caption)
            .with_min_size(Vec2::new(96.0, FIELD_H)),
    );
    let row = field_row(tree, column, "Location");
    let location_field = add(
        tree,
        row,
        TextInput::new()
            .with_max_len(1024)
            .with_min_size(Vec2::new(0.0, FIELD_H))
            .expanding(),
    );
    let browse = add(
        tree,
        row,
        ghost("Browse…").with_padding(Vec2::new(space::MD, space::XS)),
    );
    let row = field_row(tree, column, "Template");
    let segs = track(tree, row);
    let templates = TEMPLATES
        .iter()
        .map(|t| {
            add(
                tree,
                segs,
                segment(t.name).with_min_size(Vec2::new(110.0, SEGMENT_H)),
            )
        })
        .collect();
    let row = field_row(tree, column, "");
    let template_text = add(tree, row, Label::new("").with_role(TextRole::Caption));
    let row = field_row(tree, column, "Resolution");
    let segs = track(tree, row);
    let resolutions = RESOLUTIONS
        .iter()
        .map(|(w, h)| add(tree, segs, segment(&format!("{w}×{h}"))))
        .collect();
    let row = field_row(tree, column, "");
    let width_field = add(
        tree,
        row,
        TextInput::new()
            .with_max_len(5)
            .with_min_size(Vec2::new(64.0, FIELD_H)),
    );
    add(tree, row, Label::new("×").with_color(theme.text_dim));
    let height_field = add(
        tree,
        row,
        TextInput::new()
            .with_max_len(5)
            .with_min_size(Vec2::new(64.0, FIELD_H)),
    );
    add(
        tree,
        row,
        Label::new("the canvas the game draws on").with_role(TextRole::Caption),
    );
    let row = field_row(tree, column, "Filter");
    let segs = track(tree, row);
    let pixel = add(
        tree,
        segs,
        segment("Pixel").with_min_size(Vec2::new(90.0, SEGMENT_H)),
    );
    let smooth = add(
        tree,
        segs,
        segment("Smooth").with_min_size(Vec2::new(90.0, SEGMENT_H)),
    );
    let error_text = add(
        tree,
        column,
        Label::new("")
            .with_role(TextRole::Caption)
            .with_color(style::palette().error),
    );
    // The footer: where the game goes, and the buttons.
    let row = footer(tree, column);
    let where_col = add(tree, row, VBox::new().expanding());
    style::spacer(tree, where_col);
    let path_text = add(
        tree,
        where_col,
        Label::new("").with_role(TextRole::Caption).with_ellipsis(),
    );
    style::spacer(tree, where_col);
    let cancel = add(tree, row, ghost("Cancel"));
    let create = add(tree, row, primary("Create"));

    // The folder browser, over the form.
    let browser = add(
        tree,
        ui_root,
        // Dims the screen, takes every click and keeps the keyboard.
        Panel::scrim(style::palette().overlay),
    );
    let browser_card = add(
        tree,
        browser,
        small_card().with_min_size(Vec2::new(BROWSER_W, 0.0)),
    );
    let column = add(tree, browser_card, VBox::new().with_spacing(space::MD));
    let head_row = add(tree, column, HBox::new().with_spacing(space::MD));
    let title_col = add(tree, head_row, VBox::new().expanding());
    style::spacer(tree, title_col);
    let browser_title = add(tree, title_col, title_label(""));
    style::spacer(tree, title_col);
    let browser_close = dialog::close_centred(tree, head_row);
    let row = add(tree, column, HBox::new().with_spacing(space::SM));
    let up = add(tree, row, ghost("↑ Up"));
    let path_col = add(tree, row, VBox::new().expanding());
    style::spacer(tree, path_col);
    let browser_path = add(
        tree,
        path_col,
        Label::new("").with_role(TextRole::Caption).with_ellipsis(),
    );
    style::spacer(tree, path_col);
    let list_panel = add(
        tree,
        column,
        Panel::new()
            .with_background(style::palette().field)
            .with_border(1.0, Some(style::palette().field_border))
            .with_corner_radius(8.0)
            .with_padding(Margins::all(1.0)),
    );
    let browser_scroll = add(tree, list_panel, ScrollContainer::new().overlay_bar());
    let browser_list = add(
        tree,
        browser_scroll,
        VBox::new()
            .with_spacing(0.0)
            // MD at the right: room for the floating scrollbar.
            .with_padding(Margins::new(space::XS, space::XS, space::MD, space::XS)),
    );
    let row = footer(tree, column);
    let hint_col = add(tree, row, VBox::new().expanding());
    style::spacer(tree, hint_col);
    add(
        tree,
        hint_col,
        Label::new("◆ marks a game folder (it holds game.eproject).")
            .with_role(TextRole::Caption)
            .with_ellipsis(),
    );
    style::spacer(tree, hint_col);
    let browser_cancel = add(tree, row, ghost("Cancel"));
    let choose = add(tree, row, primary("Open"));

    let ui = StartUi {
        ui_root,
        home,
        new_game,
        open_game,
        demos,
        recent_scroll,
        recent_list,
        status,
        modal,
        card,
        name_field,
        slug_field,
        slug_state,
        location_field,
        browse,
        templates,
        template_text,
        resolutions,
        width_field,
        height_field,
        pixel,
        smooth,
        path_text,
        error_text,
        cancel,
        create,
        close,
        browser,
        browser_card,
        browser_title,
        browser_path,
        browser_scroll,
        browser_list,
        up,
        browser_cancel,
        choose,
        browser_close,
    };
    if let Some(screen) = node_mut::<StartScreen>(tree, root) {
        screen.ui = Some(ui);
    }
    root
}
