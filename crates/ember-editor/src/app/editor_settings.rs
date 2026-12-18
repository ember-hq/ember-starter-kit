//! Editor Settings (⌘, — v0.4 D7.7): the editor's own settings, saved
//! for you in the editor's folder (`settings.json`, `crate::prefs`),
//! never in a game. On the dialog shell, three pages:
//!
//! * **General**: what the Play button does by default (in the editor
//!   or in a window), whether the game pauses on the Scene tab, and
//!   whether each Play clears the Output (the Output's own switch,
//!   `general.clear_output_on_play`, shows the same setting).
//! * **Appearance**: Ember Dark, Ember Light or your own `theme.json`;
//!   an accent; Reduce motion; the theme file (Open file, Import… from
//!   the clipboard, Copy).
//! * **Layout**: whether the docks remember their sizes, Reset, and the
//!   dock shortcuts.
//!
//! General and Appearance end with **Put back the defaults**: the
//! page's keys leave `settings.json` (a default is a key the file does
//! not have), nothing else changes, and the button is disabled while
//! the page already shows its defaults. The Layout page's Reset is View
//! › Reset Layout: it moves the docks at once, so it stays as it is.
//!
//! Changes apply as they are made (the colours at once, through
//! `themes::restyle`); Cancel or Esc puts back what was there when the
//! dialog opened, Done (Cmd+S, Return) keeps it; putting back the
//! defaults is a change like the others. A theme problem (a bad
//! colour, a token that is not one) goes to the Output tab by name.

use super::dialog::{self, Card, FIELD_H, PageSpec, PickCard, Shell, ShellSpec, ghost, switch};
use super::setting_row::PAD_X;
use super::style::{self, ACCENTS, EditorTheme, space};
use super::themes;
use super::{CommandRequested, EditorCommand, EditorLayout, add, node_mut, set_label};
use crate::icons::{Icon, IconSheet};
use crate::prefs::{EditorSettings, PlayDefault, ThemeChoice};
use ember_core::Color;
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// The dialog's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorPage {
    #[default]
    General,
    Appearance,
    Layout,
}

impl EditorPage {
    pub const ALL: [EditorPage; 3] = [Self::General, Self::Appearance, Self::Layout];

    fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap_or(0)
    }
}

/// The page called `name` (`general`, `appearance`, `layout`, with or
/// without `editor-` before it).
pub fn page_named(name: &str) -> Option<EditorPage> {
    match name.strip_prefix("editor-").unwrap_or(name) {
        "general" => Some(EditorPage::General),
        "appearance" => Some(EditorPage::Appearance),
        "layout" => Some(EditorPage::Layout),
        _ => None,
    }
}

/// A change made in the dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    PlayDefault(PlayDefault),
    PauseOnSceneTab(bool),
    /// Each Play starts with an empty Output (`general.clear_output_on_play`).
    ClearOutputOnPlay(bool),
    ReduceMotion(bool),
    Theme(ThemeChoice),
    Accent(String),
    RememberLayout(bool),
    /// Put back the General page's defaults.
    GeneralDefaults,
    /// Put back the Appearance page's defaults (`theme.json` stays).
    AppearanceDefaults,
    /// Open `theme.json` (made from the theme shown when missing).
    OpenThemeFile,
    /// The next paste (Cmd+V) is a theme file.
    ImportTheme,
    /// The theme shown, as a theme file, to the clipboard.
    CopyTheme,
    /// Close: keep the changes (Done) or put back the ones from before
    /// (Cancel).
    Close {
        keep: bool,
    },
}

/// The editor's side of the dialog, kept in `EditorApp`.
#[derive(Debug, Clone, Default)]
pub struct PrefsState {
    pub open: bool,
    /// The settings as they are now, and as they were at open.
    pub current: EditorSettings,
    pub before: Option<EditorSettings>,
    /// Waiting for a pasted theme.
    pub importing: bool,
    /// The footer's words, when not the default ones.
    pub note: String,
    /// `theme.json`'s change time when last read, and the last look.
    pub theme_stamp: Option<SystemTime>,
    pub last_poll: Option<Instant>,
}

/// How often `theme.json` is looked at while it is the theme.
pub const POLL: Duration = Duration::from_secs(1);

/// An accent swatch's side: a 24 point dot with room for its ring.
const SWATCH: f32 = 32.0;

fn shortcut(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        mac.to_string()
    } else {
        mac.replace("⌘", "Ctrl")
            .replace("⌥", "Alt")
            .replace("⇧", "Shift")
    }
}

/// A theme card's three colours: the window, the dock, the text, and
/// the accent.
fn preview_colours(t: &EditorTheme) -> [Color; 4] {
    [t.window, t.dock, t.text, t.accent]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeCard {
    pub card: PickCard,
    pub window: NodeId,
    pub dock: NodeId,
    pub bars: [NodeId; 3],
    pub name: NodeId,
    pub note: NodeId,
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorPrefsDialog"]
pub struct EditorSettingsPanel {
    pub name: String,
    pub shell: Shell,
    pub play: NodeId,
    pub pause: NodeId,
    /// Clear on play: the same setting as the Output's switch.
    pub clear_output: NodeId,
    pub themes: [ThemeCard; 3],
    /// The accent swatches, one button each.
    pub accents: Vec<NodeId>,
    pub reduce_motion: NodeId,
    pub open_file: NodeId,
    pub import: NodeId,
    pub copy: NodeId,
    /// The theme file's first lines.
    pub file_lines: Vec<NodeId>,
    pub remember: NodeId,
    pub reset: NodeId,
    /// Put back the defaults, on General and on Appearance.
    pub general_defaults: NodeId,
    pub appearance_defaults: NodeId,
    pub page: EditorPage,
}

fn pages() -> [PageSpec; 3] {
    [
        PageSpec {
            label: "General",
            icon: Icon::Inspector,
            hint: "How the editor plays and moves around",
            ready: true,
        },
        PageSpec {
            label: "Appearance",
            icon: Icon::Brush,
            hint: "Colours, accent and motion",
            ready: true,
        },
        PageSpec {
            label: "Layout",
            icon: Icon::DockLeft,
            hint: "Docks and their shortcuts",
            ready: true,
        },
    ]
}

fn theme_card(tree: &mut NodeTree, parent: NodeId, name: &str, note: &str) -> ThemeCard {
    let p = style::palette();
    let card = PickCard::build(tree, parent, Vec2::new(180.0, 126.0), 10.0);
    if let Some(c) = node_mut::<VBox>(tree, card.content) {
        c.padding = Margins::all(space::SM);
        c.spacing = space::SM;
    }
    let window = add(
        tree,
        card.content,
        Panel::new()
            .with_border(1.0, Some(p.line))
            .with_corner_radius(7.0)
            .with_min_size(Vec2::new(0.0, 82.0)),
    );
    let dock = add(
        tree,
        window,
        Panel::new()
            .with_border(0.0, None)
            .with_anchors(Anchors {
                left: 0.0,
                top: 0.0,
                right: 0.28,
                bottom: 1.0,
            })
            .with_offset(Vec2::new(1.0, 1.0)),
    );
    let lines = add(
        tree,
        window,
        VBox::new()
            .with_spacing(space::XS)
            .with_padding(Margins::all(space::SM))
            .with_anchors(Anchors {
                left: 0.28,
                top: 0.0,
                right: 1.0,
                bottom: 1.0,
            }),
    );
    let bars = [0.6, 0.4, 0.7].map(|f| {
        let strip = add(tree, lines, HBox::new());
        let bar = add(
            tree,
            strip,
            Panel::new()
                .with_border(0.0, None)
                .with_corner_radius(3.0)
                .with_min_size(Vec2::new(70.0 * f, 6.0)),
        );
        style::spacer(tree, strip);
        bar
    });
    let words = add(
        tree,
        card.content,
        HBox::new().with_spacing(space::INLINE_GAP),
    );
    let name = add(tree, words, Label::new(name).with_role(TextRole::Body));
    style::spacer(tree, words);
    let note = add(tree, words, Label::new(note).with_role(TextRole::Caption));
    ThemeCard {
        card,
        window,
        dock,
        bars,
        name,
        note,
    }
}

/// The last card of page `page`: "Put back the defaults", saying what
/// they are, with its Reset button (returned).
fn defaults_row(tree: &mut NodeTree, shell: &mut Shell, page: usize, what: &str) -> NodeId {
    shell.gap(tree, page, space::MD);
    let card = shell.card(tree, page, None);
    let row = shell.row(tree, &card, "Put back the defaults", what, false);
    style::spacer(tree, row);
    add(tree, row, ghost("Reset"))
}

impl EditorSettingsPanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let p = style::palette();
        let specs = pages();
        let mut shell = Shell::build(
            tree,
            ui_root,
            ShellSpec {
                title: "Editor Settings",
                subtitle: "Just for you",
                icon: Icon::Settings,
                pages: &specs,
                footnote: "Saved in your editor folder, never in a game.",
                primary: "Done",
            },
        );

        // General.
        let sec = shell.section(tree, 0, "Playing");
        let card = shell.card(tree, 0, Some(sec));
        let row = shell.row(
            tree,
            &card,
            "Play button",
            "F5 does this; ⇧F5 does the other.",
            false,
        );
        let play = add(
            tree,
            row,
            Segmented::new(["In the editor", "In a window"], 0)
                .with_min_size(Vec2::new(0.0, FIELD_H))
                .expanding(),
        );
        let row = shell.row(
            tree,
            &card,
            "Pause when I go to the Scene tab",
            "Edit the scene while the game waits.",
            false,
        );
        let pause = switch(tree, row, true);
        let row = shell.row(
            tree,
            &card,
            "Clear the Output on play",
            "Each Play starts with an empty Output. Off, the lines stay and each Play adds a divider.",
            false,
        );
        let clear_output = switch(tree, row, false);
        let general_defaults = defaults_row(
            tree,
            &mut shell,
            0,
            "Play in the editor, pause on the Scene tab, keep the Output's lines.",
        );

        // Appearance.
        shell.section(tree, 1, "Theme");
        let strip = add(tree, shell.pages[1], HBox::new().with_spacing(space::MD));
        let themes = [
            theme_card(tree, strip, "Ember Dark", "default"),
            theme_card(tree, strip, "Ember Light", ""),
            theme_card(tree, strip, "Your file", themes::THEME_FILE),
        ];
        shell.gap(tree, 1, space::MD);
        let card: Card = shell.card(tree, 1, None);
        let row = shell.row(
            tree,
            &card,
            "Accent",
            "Selection, focus and the main buttons.",
            false,
        );
        style::spacer(tree, row);
        let mut accents = Vec::new();
        for hex in ACCENTS {
            let colour = style::parse_hex(hex).unwrap_or(p.accent);
            let col = add(tree, row, VBox::new());
            style::spacer(tree, col);
            let mut b = Button::new("")
                .with_style(ButtonStyle::Swatch)
                .with_tint(colour)
                .with_min_size(Vec2::splat(SWATCH));
            b.base_mut().tooltip = hex.into();
            let button = add(tree, col, b);
            style::spacer(tree, col);
            accents.push(button);
        }
        let row = shell.row(
            tree,
            &card,
            "Reduce motion",
            "The flame keeps still; panels, switches, menus, folds and hover fades change at once.",
            false,
        );
        let reduce_motion = switch(tree, row, false);
        let row = shell.row(
            tree,
            &card,
            "Theme file",
            "Your own colours, as JSON. Saving it applies it at once.",
            false,
        );
        style::spacer(tree, row);
        let open_file = add(tree, row, ghost("Open file"));
        let import = add(tree, row, ghost("Import…"));
        let copy = add(tree, row, ghost("Copy"));
        shell.gap(tree, 1, space::MD);
        let pre = add(
            tree,
            shell.pages[1],
            Panel::new()
                .with_background(p.field)
                .with_border(1.0, Some(p.line))
                .with_corner_radius(8.0),
        );
        let pre_col = add(
            tree,
            pre,
            VBox::new()
                .with_spacing(space::XXS)
                // Its lines start where the rows' words do.
                .with_padding(space::xy(PAD_X, space::MD))
                .with_anchors(Anchors::FULL_RECT)
                .collapsing_hidden(),
        );
        let file_lines = (0..4)
            .map(|_| {
                add(
                    tree,
                    pre_col,
                    Label::new("")
                        .with_role(TextRole::Caption)
                        .with_color(p.text_secondary)
                        .with_ellipsis(),
                )
            })
            .collect();
        let appearance_defaults = defaults_row(
            tree,
            &mut shell,
            1,
            "Theme, accent and motion go back to Ember Dark. Your theme file is kept.",
        );

        // Layout.
        let sec = shell.section(tree, 2, "Docks");
        let card = shell.card(tree, 2, Some(sec));
        let row = shell.row(
            tree,
            &card,
            "Remember the layout",
            "Dock sizes and tabs come back next time.",
            false,
        );
        let remember = switch(tree, row, true);
        let row = shell.row(
            tree,
            &card,
            "Put back the default layout",
            "Docks and their sizes as they came; the tabs you picked stay.",
            false,
        );
        style::spacer(tree, row);
        let reset = add(tree, row, ghost("Reset"));
        let sec = shell.section(tree, 2, "Shortcuts");
        let card = shell.card(tree, 2, Some(sec));
        for (what, keys) in [
            ("Left dock", "⌘ B"),
            ("Inspector", "⌥ ⌘ B"),
            ("Bottom dock", "⌘ J"),
            ("Only the scene", "⇧ ⌘ F"),
        ] {
            let row = shell.row(tree, &card, what, "", false);
            style::spacer(tree, row);
            add(
                tree,
                row,
                Keycap::new(shortcut(keys))
                    .with_size(style::theme().font_size_small)
                    .with_colors(p.keycap, p.keycap_border, p.text),
            );
        }
        let panel = Self {
            name: "EditorSettings".into(),
            shell,
            play,
            pause,
            clear_output,
            themes,
            accents,
            reduce_motion,
            open_file,
            import,
            copy,
            file_lines,
            remember,
            reset,
            general_defaults,
            appearance_defaults,
            page: EditorPage::General,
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

    pub fn open(&mut self, tree: &mut NodeTree, page: EditorPage) {
        self.shell.open(tree, page.index());
        self.page = page;
    }

    pub fn close(&self, tree: &mut NodeTree) {
        self.shell.close(tree);
    }

    pub fn set_icons(&mut self, tree: &mut NodeTree, sheet: IconSheet) {
        self.shell.set_icons(tree, sheet);
    }

    /// Show `s`: the controls, the picked theme and accent, the theme
    /// cards' colours, the theme file's first lines, the footer.
    pub fn sync(&self, tree: &mut NodeTree, s: &EditorSettings, file: Option<&str>, note: &str) {
        let p = style::palette();
        if let Some(c) = node_mut::<Segmented>(tree, self.play) {
            c.set_selected(match s.play_default() {
                PlayDefault::Editor => 0,
                PlayDefault::Window => 1,
            });
        }
        for (id, on) in [
            (self.pause, s.pause_on_scene_tab()),
            (self.clear_output, s.clear_output_on_play()),
            (self.reduce_motion, s.reduce_motion()),
            (self.remember, s.remember_layout()),
        ] {
            if let Some(sw) = node_mut::<Switch>(tree, id)
                && sw.is_on() != on
            {
                sw.set_on(on);
            }
        }
        // The cards show each theme with the accent picked.
        let accent = s.accent().and_then(|h| style::parse_hex(h).ok());
        let file_theme = file.map(|t| themes::read_theme_file(t).0);
        let looks = [
            EditorTheme::ember_dark(),
            EditorTheme::ember_light(),
            file_theme.unwrap_or_else(EditorTheme::ember_dark),
        ];
        for (i, (card, look)) in self.themes.iter().zip(looks).enumerate() {
            let look = match accent {
                Some(a) if i < 2 => look.with_accent(a),
                _ => look,
            };
            let [window, dock, text, accent] = preview_colours(&look);
            let picked = ThemeChoice::ALL[i] == s.theme_choice();
            card.card.set_picked(tree, picked, Some(p.card), &[]);
            if let Some(panel) = node_mut::<Panel>(tree, card.window) {
                panel.background = Some(window);
            }
            if let Some(panel) = node_mut::<Panel>(tree, card.dock) {
                panel.background = Some(dock);
            }
            for (j, &bar) in card.bars.iter().enumerate() {
                if let Some(panel) = node_mut::<Panel>(tree, bar) {
                    let mut c = if j == 1 { accent } else { text };
                    if j == 2 {
                        c.a *= 0.5;
                    }
                    panel.background = Some(c);
                }
            }
            if let Some(l) = node_mut::<Label>(tree, card.name) {
                l.color = Some(p.text);
            }
        }
        let picked = s.accent().map(str::to_ascii_uppercase);
        for (hex, &swatch) in ACCENTS.iter().zip(&self.accents) {
            let colour = style::parse_hex(hex).unwrap_or(p.accent);
            let on = picked.as_deref() == Some(*hex)
                || (picked.is_none() && colour == EditorTheme::preset_accent(s.theme_choice()));
            if let Some(b) = node_mut::<Button>(tree, swatch) {
                b.tint = Some(colour);
                b.selected = on;
            }
        }
        let text = file.map_or_else(
            || {
                format!(
                    "No {} yet: Open file makes one from the theme you see.",
                    themes::THEME_FILE
                )
            },
            str::to_string,
        );
        let lines: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.replace('\t', "  "))
            .collect();
        for (i, &l) in self.file_lines.iter().enumerate() {
            let line = match (lines.get(i), i) {
                (Some(_), 3) if lines.len() > 4 => "…".to_string(),
                (Some(t), _) => t.clone(),
                (None, _) => String::new(),
            };
            super::set_visible(tree, l, !line.is_empty());
            set_label(tree, l, line);
        }
        for (id, at_default) in [
            (self.general_defaults, s.general_is_default()),
            (self.appearance_defaults, s.appearance_is_default()),
        ] {
            if let Some(b) = node_mut::<Button>(tree, id) {
                b.set_disabled(at_default);
                b.base_mut().tooltip = if at_default {
                    "These are already the defaults".into()
                } else {
                    String::new()
                };
            }
        }
        let note = if note.is_empty() {
            "Applied as you change them"
        } else {
            note
        };
        self.shell.set_footer(tree, false, note);
    }

    /// What a click on `button` asks.
    fn on_click(&mut self, tree: &mut NodeTree, button: NodeId) -> Option<EditorCommand> {
        if let Some(action) = self.shell.click(button) {
            return match action {
                dialog::ShellAction::Page(i) => {
                    self.shell.show_page(tree, i);
                    self.page = EditorPage::ALL[i.min(2)];
                    None
                }
                dialog::ShellAction::Close | dialog::ShellAction::Cancel => {
                    Some(Change::Close { keep: false })
                }
                dialog::ShellAction::Primary => Some(Change::Close { keep: true }),
            }
            .map(EditorCommand::EditorSetting);
        }
        if button == self.reset {
            return Some(EditorCommand::ResetLayout);
        }
        let change = if let Some(i) = self.themes.iter().position(|t| t.card.button == button) {
            Change::Theme(ThemeChoice::ALL[i])
        } else if let Some(i) = self.accents.iter().position(|&b| b == button) {
            Change::Accent(ACCENTS[i].to_string())
        } else if button == self.open_file {
            Change::OpenThemeFile
        } else if button == self.import {
            Change::ImportTheme
        } else if button == self.copy {
            Change::CopyTheme
        } else if button == self.general_defaults {
            Change::GeneralDefaults
        } else if button == self.appearance_defaults {
            Change::AppearanceDefaults
        } else {
            return None;
        };
        Some(EditorCommand::EditorSetting(change))
    }

    fn on_toggle(&self, switch: NodeId, on: bool) -> Option<EditorCommand> {
        let change = if switch == self.pause {
            Change::PauseOnSceneTab(on)
        } else if switch == self.clear_output {
            Change::ClearOutputOnPlay(on)
        } else if switch == self.reduce_motion {
            Change::ReduceMotion(on)
        } else if switch == self.remember {
            Change::RememberLayout(on)
        } else {
            return None;
        };
        Some(EditorCommand::EditorSetting(change))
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

impl ember_scene::Node for EditorSettingsPanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<EditorSettingsPanel>(me).cloned() else {
                return;
            };
            let command = panel.on_click(ctx.tree(), ev.button);
            if let Some(slot) = node_mut::<EditorSettingsPanel>(ctx.tree(), me) {
                *slot = panel;
            }
            emit(ctx, command);
        });
        ctx.connect::<Toggled>(me, |ctx, ev| {
            let me = ctx.current_id();
            let command = ctx
                .tree()
                .get_as::<EditorSettingsPanel>(me)
                .and_then(|p| p.on_toggle(ev.switch, ev.on));
            emit(ctx, command);
        });
        ctx.connect::<SegmentPicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = ctx
                .tree()
                .get_as::<EditorSettingsPanel>(me)
                .is_some_and(|p| p.play == ev.control);
            if ours {
                let play = if ev.index == 1 {
                    PlayDefault::Window
                } else {
                    PlayDefault::Editor
                };
                emit(
                    ctx,
                    Some(EditorCommand::EditorSetting(Change::PlayDefault(play))),
                );
            }
        });
        ctx.connect::<TextChanged>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(mut panel) = ctx.tree().get_as::<EditorSettingsPanel>(me).cloned() else {
                return;
            };
            if ev.input != panel.shell.search {
                return;
            }
            let query = ctx
                .tree()
                .get_as::<TextInput>(ev.input)
                .map(|f| f.text().to_string())
                .unwrap_or_default();
            panel.shell.filter(ctx.tree(), &query);
            panel.page = EditorPage::ALL[panel.shell.page.min(2)];
            if let Some(slot) = node_mut::<EditorSettingsPanel>(ctx.tree(), me) {
                *slot = panel;
            }
        });
    }
}

// --- The editor's side ------------------------------------------------------

impl super::EditorApp {
    fn prefs_folder(&self) -> Option<PathBuf> {
        self.prefs_dir()
    }

    /// `theme.json`'s text, if there is one.
    fn theme_file(&self) -> Option<String> {
        let dir = self.prefs_folder()?;
        std::fs::read_to_string(themes::theme_path(&dir)).ok()
    }

    /// Show the dialog's state.
    pub(super) fn sync_prefs(&mut self, tree: &mut NodeTree, panels: super::Panels) {
        let file = self.theme_file();
        let (s, note) = (self.prefs.current.clone(), self.prefs.note.clone());
        if let Some(panel) =
            super::panel_of::<EditorSettingsPanel>(tree, panels.editor_settings).cloned()
        {
            panel.sync(tree, &s, file.as_deref(), &note);
        }
    }

    /// Draw with the theme the settings ask for, and report its
    /// problems in the Output tab.
    pub(super) fn apply_theme(&mut self, tree: &mut NodeTree, panels: super::Panels) {
        let dir = self.prefs_folder().unwrap_or_default();
        let (theme, problems) = themes::resolve(&self.prefs.current, &dir);
        style::set_reduce_motion(self.prefs.current.reduce_motion());
        let old = (*style::palette()).clone();
        style::set_palette(theme.clone());
        themes::restyle(tree, panels.ui_root, &old, &theme);
        for p in problems {
            self.output.push(crate::play::OutputLine::Warning(p));
        }
        self.prefs.theme_stamp = std::fs::metadata(themes::theme_path(&dir))
            .and_then(|m| m.modified())
            .ok();
    }

    /// Save the settings (when there is a folder for them).
    pub(super) fn save_prefs(&mut self) {
        if let Some(dir) = self.prefs_folder()
            && let Err(e) = self.prefs.current.save(&dir)
        {
            self.prefs.note = format!("Cannot save the settings: {e}");
        }
    }

    /// Open Editor Settings on `page`.
    pub(super) fn open_editor_settings(
        &mut self,
        page: EditorPage,
        tree: &mut NodeTree,
        panels: super::Panels,
    ) {
        if let Some(dir) = self.prefs_folder() {
            self.prefs.current = EditorSettings::load(&dir);
        }
        // Remember the docks as they are, so Cancel keeps them.
        if self.prefs.current.remember_layout() {
            self.prefs.current.set_layout(&self.layout.docks);
        }
        self.prefs.before = Some(self.prefs.current.clone());
        self.prefs.open = true;
        self.prefs.importing = false;
        self.prefs.note.clear();
        if let Some(mut p) =
            super::panel_of::<EditorSettingsPanel>(tree, panels.editor_settings).cloned()
        {
            p.open(tree, page);
            if let Some(slot) = node_mut::<EditorSettingsPanel>(tree, panels.editor_settings) {
                *slot = p;
            }
        }
        self.sync_prefs(tree, panels);
    }

    /// Apply a change made in Editor Settings.
    pub(super) fn editor_setting(
        &mut self,
        change: Change,
        ctx: &mut NodeContext,
        panels: super::Panels,
    ) {
        let theme_before = (
            self.prefs.current.theme_choice(),
            self.prefs.current.accent().map(str::to_string),
            self.prefs.current.reduce_motion(),
        );
        self.prefs.note.clear();
        match change {
            Change::PlayDefault(play) => self.prefs.current.set_play_default(play),
            Change::PauseOnSceneTab(on) => self.prefs.current.set_pause_on_scene_tab(on),
            Change::ClearOutputOnPlay(on) => self.prefs.current.set_clear_output_on_play(on),
            Change::ReduceMotion(on) => self.prefs.current.set_reduce_motion(on),
            Change::Theme(t) => self.prefs.current.set_theme_choice(t),
            Change::Accent(hex) => {
                let own = style::parse_hex(&hex).ok()
                    == Some(EditorTheme::preset_accent(
                        self.prefs.current.theme_choice(),
                    ));
                self.prefs
                    .current
                    .set_accent(if own { None } else { Some(&hex) });
            }
            Change::RememberLayout(on) => {
                self.prefs.current.set_remember_layout(on);
                if on {
                    self.prefs.current.set_layout(&self.layout.docks);
                }
            }
            Change::GeneralDefaults => self.prefs.current.reset_general(),
            Change::AppearanceDefaults => self.prefs.current.reset_appearance(),
            Change::OpenThemeFile => self.open_theme_file(ctx),
            Change::ImportTheme => {
                self.prefs.importing = true;
                self.prefs.note = "Paste the theme now (⌘V); Esc stops".replace(
                    "⌘",
                    if cfg!(target_os = "macos") {
                        "⌘"
                    } else {
                        "Ctrl+"
                    },
                );
                if let Some(r) = node_mut::<UiRoot>(ctx.tree(), panels.ui_root) {
                    r.request_focus(None);
                }
            }
            Change::CopyTheme => {
                let theme = (*style::palette()).clone();
                let text = themes::theme_file_text(&theme, themes::closest_preset(&theme));
                ctx.copy_text(text);
                self.prefs.note = "Copied the theme as JSON".into();
            }
            Change::Close { keep } => {
                if !keep && let Some(before) = self.prefs.before.take() {
                    self.prefs.current = before;
                    self.save_prefs();
                    self.apply_theme(ctx.tree(), panels);
                }
                self.prefs.open = false;
                self.prefs.importing = false;
                self.prefs.before = None;
                if let Some(p) =
                    super::panel_of::<EditorSettingsPanel>(ctx.tree(), panels.editor_settings)
                        .cloned()
                {
                    p.close(ctx.tree());
                }
                return;
            }
        }
        self.save_prefs();
        let theme_after = (
            self.prefs.current.theme_choice(),
            self.prefs.current.accent().map(str::to_string),
            self.prefs.current.reduce_motion(),
        );
        if theme_after != theme_before {
            self.apply_theme(ctx.tree(), panels);
        }
        self.sync_prefs(ctx.tree(), panels);
    }

    /// Open `theme.json`, made from the theme shown when missing; it is
    /// the theme from then on.
    fn open_theme_file(&mut self, ctx: &mut NodeContext) {
        let Some(dir) = self.prefs_folder() else {
            self.prefs.note = "No editor folder to keep a theme file in".into();
            return;
        };
        let path = themes::theme_path(&dir);
        if !path.is_file() {
            let theme = (*style::palette()).clone();
            let text = themes::theme_file_text(&theme, themes::closest_preset(&theme));
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text))
            {
                self.prefs.note = format!("Cannot write {}: {e}", themes::THEME_FILE);
                return;
            }
        }
        // The file is the theme now; the colours stay as they are.
        self.prefs.current.set_theme_choice(ThemeChoice::File);
        self.prefs.current.set_accent(None);
        let _ = ctx;
        self.prefs.note = match crate::files::open_outside(&path) {
            Ok(()) => format!("Opened {}: saving it applies it", themes::THEME_FILE),
            Err(e) => format!("Cannot open {}: {e}", themes::THEME_FILE),
        };
    }

    /// Keys while Editor Settings is open: a paste when importing; Esc
    /// cancels (or stops importing), Cmd+S or Return is Done; a click
    /// beside it keeps the changes.
    pub(super) fn editor_settings_keys(
        &mut self,
        input: &ember_input::Input,
        escape: bool,
        ctx: &mut NodeContext,
        panels: super::Panels,
    ) {
        if self.prefs.importing {
            if escape {
                self.prefs.importing = false;
                self.prefs.note.clear();
                self.sync_prefs(ctx.tree(), panels);
                return;
            }
            if let Some(text) = input.pasted.clone() {
                self.import_theme(&text, ctx.tree(), panels);
            }
            return;
        }
        let tree = ctx.tree();
        let focused = node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        let keys = dialog::keys(input, tree, focused);
        let outside = input.mouse_left_pressed
            && super::panel_of::<EditorSettingsPanel>(tree, panels.editor_settings)
                .is_some_and(|p| p.shell.outside(tree, input.mouse_pos));
        if escape {
            self.request(EditorCommand::EditorSetting(Change::Close { keep: false }));
        } else if keys.save || keys.enter || outside {
            self.request(EditorCommand::EditorSetting(Change::Close { keep: true }));
        }
    }

    /// Take `text` as a theme file: checked, saved as `theme.json` and
    /// drawn with; problems go to the Output tab.
    fn import_theme(&mut self, text: &str, tree: &mut NodeTree, panels: super::Panels) {
        self.prefs.importing = false;
        if serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text).is_err() {
            self.prefs.note = "That is not a theme: a JSON object like the Copy one".into();
            self.sync_prefs(tree, panels);
            return;
        }
        let Some(dir) = self.prefs_folder() else {
            self.prefs.note = "No editor folder to keep a theme file in".into();
            self.sync_prefs(tree, panels);
            return;
        };
        let path = themes::theme_path(&dir);
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text)) {
            Ok(()) => {
                self.prefs.current.set_theme_choice(ThemeChoice::File);
                self.prefs.current.set_accent(None);
                self.save_prefs();
                self.apply_theme(tree, panels);
                self.prefs.note = format!("Imported as {}", themes::THEME_FILE);
            }
            Err(e) => self.prefs.note = format!("Cannot write {}: {e}", themes::THEME_FILE),
        }
        self.sync_prefs(tree, panels);
    }

    /// About once a second while `theme.json` is the theme: draw with
    /// it again when it changed on disk.
    pub(super) fn watch_theme_file(&mut self, tree: &mut NodeTree, panels: super::Panels) {
        let now = Instant::now();
        if self
            .prefs
            .last_poll
            .is_some_and(|t| now.duration_since(t) < POLL)
        {
            return;
        }
        self.prefs.last_poll = Some(now);
        let Some(dir) = self.prefs_folder() else {
            return;
        };
        if !self.prefs.open {
            self.prefs.current = EditorSettings::load(&dir);
        }
        if self.prefs.current.theme_choice() != ThemeChoice::File {
            return;
        }
        let stamp = std::fs::metadata(themes::theme_path(&dir))
            .and_then(|m| m.modified())
            .ok();
        if stamp.is_some() && stamp != self.prefs.theme_stamp {
            let first = self.prefs.theme_stamp.is_none();
            self.apply_theme(tree, panels);
            if !first {
                self.status = format!("{} changed: drawn with it", themes::THEME_FILE);
            }
            if self.prefs.open {
                self.sync_prefs(tree, panels);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_named_for_the_dev_aid() {
        assert_eq!(
            page_named("editor-appearance"),
            Some(EditorPage::Appearance)
        );
        assert_eq!(page_named("layout"), Some(EditorPage::Layout));
        assert_eq!(page_named("editor-nope"), None);
        assert_eq!(EditorPage::Layout.index(), 2);
    }

    #[test]
    fn shortcuts_name_the_keys_of_the_platform() {
        let s = shortcut("⇧ ⌘ F");
        if cfg!(target_os = "macos") {
            assert_eq!(s, "⇧ ⌘ F");
        } else {
            assert_eq!(s, "Shift Ctrl F");
        }
    }
}
