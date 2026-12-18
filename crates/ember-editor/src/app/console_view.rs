//! The Console panel (D2, ADR-098): a tab of the bottom dock beside
//! Output and Shell, with the lines typed and what they gave, and a
//! line to type into.
//!
//! ```text
//!  [Output] [Console] [Shell] [Profiler]                  (● Scene) 🗑 │ ×
//!  ›  tree.find("Player").position
//!     vec2(40, 200)
//!  ×  console:1: attempt to call a nil value
//!  ╭──────────────────────────────────────────────────────────────╮
//!  │ ›  speed(0.5)▏                                               │
//!  ╰──────────────────────────────────────────────────────────────╯
//! ```
//!
//! While a game plays a line runs in it; otherwise on the open scene
//! with the `editor` table. A small chip in the head says which
//! (**Scene** or **Game**, its tooltip says more). With nothing typed
//! yet the tab says what a line does there and offers a line or two to
//! try: a click puts one in the line (D7). Up and Down go through the
//! lines typed before ([`ConsoleInput`]), Enter runs one, Escape gives
//! the keys back (to the game while playing).
//!
//! Each row of the transcript has a narrow column for its mark, as the
//! Output's rows have one for the time: `›` before a line typed on the
//! scene, `▶` before one run in the game, `…` before a chunk's next
//! lines, `×` before an error (in the error colour). Code (what was
//! typed, values, the names Tab lists) is in the monospace font.
//!
//! Tab completes the word before the caret (ADR-106): the common part of
//! the names that fit, and the names listed in the transcript when there
//! are several. A line that leaves a chunk open (`function`, `do`, `if`,
//! a bracket or a long string) waits for the next one, shown above the
//! line with a `…` prompt; Shift+Enter always adds a line; Escape drops
//! the waiting lines. The history keeps such a chunk as one entry.

use std::sync::Mutex;

use super::atlas::editor_control;
use super::shell_view::{StripTabs, bottom_rect, dock_frame, head_button, head_icons};
use super::style::{self, CONTROL_H, ROW_H, space};
use super::{
    BottomTab, CommandRequested, DockPlace, EditorCommand, EditorLayout, add, pin_panel,
    set_button, set_label, set_visible,
};
use crate::console::ConsoleLine;
use crate::icons::{Icon, IconSheet};
use ember_core::Color;
use ember_core::math::Rect;
use ember_input::{Key, MouseButton};
use ember_macros::Node;
use ember_scene::{NodeContext, NodeId, NodeTree};
use ember_ui::CARET_BLINK;
use ember_ui::prelude::*;
use glam::Vec2;

/// The transcript's text size (the Output's rows').
fn text_size() -> f32 {
    style::theme().font_size_small + 1.0
}

/// The column a row's mark (`›`, `▶`, `…`, `×`) sits in.
pub const MARK_W: f32 = 18.0;

/// About how many characters of the transcript's font fit in a row
/// (the strip's padding and the mark's column taken off), erring short:
/// a monospace advance is about 0.6 of the size.
pub fn columns(layout: &EditorLayout) -> usize {
    let char_w = text_size() * 0.62;
    ((console_rect(layout).w - 2.0 * space::PANEL_PAD - MARK_W) / char_w).max(20.0) as usize
}

/// `text` cut into rows of at most `cols` characters, at spaces where it
/// can; rows after the first keep the first's indent, so a reply reads
/// as one block. `cols` 0 (not placed yet) keeps it whole.
pub fn wrap(text: &str, cols: usize) -> Vec<String> {
    if cols == 0 || text.chars().count() <= cols {
        return vec![text.to_string()];
    }
    let indent: String = text.chars().take_while(|c| *c == ' ').collect();
    let indent = if indent.len() * 2 < cols {
        indent
    } else {
        String::new()
    };
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut len = 0;
    for word in text.split_inclusive(' ') {
        let mut word = word;
        loop {
            let n = word.chars().count();
            if len + n <= cols || (len == 0 && n <= cols) {
                row.push_str(word);
                len += n;
                break;
            }
            if len > indent.len() {
                rows.push(row.trim_end().to_string());
                row = indent.clone();
                len = indent.len();
                continue;
            }
            // A word longer than a row: cut it.
            let room = cols.saturating_sub(len).max(1);
            let cut = word.char_indices().nth(room).map_or(word.len(), |(i, _)| i);
            row.push_str(&word[..cut]);
            rows.push(row);
            row = indent.clone();
            len = indent.len();
            word = &word[cut..];
            if word.is_empty() {
                break;
            }
        }
    }
    if !row.trim().is_empty() {
        rows.push(row.trim_end().to_string());
    }
    rows
}

/// The panel's area: the bottom dock.
pub fn console_rect(layout: &EditorLayout) -> Rect {
    bottom_rect(layout)
}

/// How a transcript row looks: its mark, the mark's colour, the text's
/// colour, and whether the text is code (monospace).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowLook {
    pub mark: &'static str,
    pub mark_color: Color,
    pub color: Color,
    pub code: bool,
}

/// The rows `line` shows before wrapping: each with its text and look.
/// A chunk typed in several lines gives a row a line, `…` after the
/// first.
pub fn rows_of(line: &ConsoleLine) -> Vec<(String, RowLook)> {
    let p = style::palette();
    let look = |mark, mark_color, color, code| RowLook {
        mark,
        mark_color,
        color,
        code,
    };
    match line {
        ConsoleLine::Input { text, playing } => text
            .split('\n')
            .enumerate()
            .map(|(i, l)| {
                let mark = match (i, *playing) {
                    (0, true) => "▶",
                    (0, false) => "›",
                    _ => "…",
                };
                (
                    l.to_string(),
                    look(mark, p.text_muted, p.text_secondary, true),
                )
            })
            .collect(),
        ConsoleLine::Value(t) => vec![(t.clone(), look("", p.text_muted, p.console_value, true))],
        ConsoleLine::Print(t) => vec![(t.clone(), look("", p.text_muted, p.text, false))],
        ConsoleLine::Error(t) => vec![(t.clone(), look("×", p.error, p.error, false))],
        ConsoleLine::Choices(t) => {
            vec![(t.clone(), look("", p.text_muted, p.text_secondary, true))]
        }
    }
}

/// What the head's chip says, and its tooltip, while a game plays
/// (`playing`) or not.
pub fn mode_words(playing: bool) -> (&'static str, &'static str) {
    if playing {
        (
            "Game",
            "A line runs Luau in the running game: its nodes, root, tree, input, \
             speed(), pause(). Stop the game to edit the scene again.",
        )
    } else {
        (
            "Scene",
            "A line runs Luau on the open scene through the editor table \
             (editor.add, editor.set, spawn…). Each line is one undo step.",
        )
    }
}

/// The empty tab's title and the line under it, while a game plays or
/// not.
pub fn empty_words(playing: bool) -> (&'static str, String) {
    if playing {
        (
            "Type Luau to try things in the running game",
            "Read and change its nodes as it plays: root, tree, input, speed()".into(),
        )
    } else {
        (
            "Type Luau to change the open scene",
            format!(
                "Each line works through the editor table and is one undo step ({} undoes it)",
                style::command_key("Z")
            ),
        )
    }
}

/// The lines the empty tab offers to try, while a game plays or not.
pub fn examples(playing: bool) -> [&'static str; 2] {
    if playing {
        ["speed(0.5)", "help()"]
    } else {
        ["spawn(\"Sprite\", vec2(40, 40))", "help()"]
    }
}

#[derive(Node, Clone, Debug)]
#[class_name = "EditorConsole"]
pub struct ConsolePanel {
    pub name: String,
    pub panel: NodeId,
    /// The dock's chips.
    pub tabs: StripTabs,
    /// Where a line runs: the [`ModeChip`] in the head.
    pub mode: NodeId,
    pub clear: NodeId,
    pub hide: NodeId,
    pub scroll: NodeId,
    pub list: NodeId,
    /// While nothing was typed: a quiet page saying what a line does,
    /// its icon, title and note, and the lines to try (a click puts one
    /// in the line).
    pub empty: NodeId,
    pub empty_icon: NodeId,
    pub empty_title: NodeId,
    pub empty_note: NodeId,
    pub examples: Vec<NodeId>,
    /// The lines of an unfinished chunk, above the line (ADR-106).
    pub pending_list: NodeId,
    pub pending_labels: Vec<NodeId>,
    pub shown_pending: Vec<String>,
    pub input: NodeId,
    pub labels: Vec<NodeId>,
    pub shown: Vec<ConsoleLine>,
    pub follow: u8,
    /// Characters a transcript row holds at the strip's width: longer
    /// lines wrap, as labels do not.
    pub cols: usize,
    pub shown_cols: usize,
    /// Whether a game played, as last shown (`None`: not yet).
    pub playing: Option<bool>,
}

impl ConsolePanel {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId, layout: &EditorLayout) -> Self {
        let frame = dock_frame(tree, ui_root, BottomTab::Console);
        let (panel, column) = (frame.panel, frame.column);
        let mode = add(tree, frame.actions, ModeChip::new());
        let clear = head_button(tree, frame.actions, "Clear", "Clear the console");
        let hide = frame.hide;
        let p = style::palette();
        // The transcript, or a quiet page while there is none.
        let room = add(tree, column, Panel::transparent().expanding());
        let empty = add(
            tree,
            room,
            VBox::new()
                .with_spacing(space::STACK_GAP)
                .with_anchors(Anchors::FULL_RECT),
        );
        style::spacer(tree, empty);
        let empty_icon = add(
            tree,
            empty,
            ember_ui::Icon::default()
                .with_size(28.0)
                .with_tint(p.text_disabled)
                .with_min_size(Vec2::new(0.0, 36.0)),
        );
        let empty_title = add(
            tree,
            empty,
            Label::new("")
                .with_align(Alignment::Center)
                .with_color(p.text_secondary),
        );
        let empty_note = add(
            tree,
            empty,
            Label::new("")
                .with_align(Alignment::Center)
                .with_size(text_size())
                .with_color(p.text_muted),
        );
        // The lines to try, centred, a little under the note.
        add(
            tree,
            empty,
            Panel::transparent().with_min_size(Vec2::new(0.0, space::XS)),
        );
        let tries = add(tree, empty, HBox::new().with_spacing(space::SM));
        style::spacer(tree, tries);
        let examples = (0..2)
            .map(|_| {
                add(
                    tree,
                    tries,
                    Button::new("")
                        .with_font(FontRole::Mono)
                        .with_size(style::theme().font_size_small)
                        .with_text_color(p.text_secondary)
                        .with_padding(Vec2::new(space::SM, space::XXS))
                        .with_tooltip("Put this line in the console: Enter runs it"),
                )
            })
            .collect();
        style::spacer(tree, tries);
        style::spacer(tree, empty);
        let scroll = add(
            tree,
            room,
            ScrollContainer::new().with_anchors(Anchors::FULL_RECT),
        );
        set_visible(tree, scroll, false);
        let list = add(tree, scroll, VBox::new().with_spacing(0.0));
        let pending_list = add(tree, column, VBox::new().with_spacing(0.0));
        let input = add(
            tree,
            column,
            ConsoleInput::new().with_placeholder("Type Luau, Enter runs it"),
        );
        let mut out = Self {
            name: "Console".into(),
            panel,
            tabs: frame.tabs,
            mode,
            clear,
            hide,
            scroll,
            list,
            empty,
            empty_icon,
            empty_title,
            empty_note,
            examples,
            pending_list,
            pending_labels: Vec::new(),
            shown_pending: Vec::new(),
            input,
            labels: Vec::new(),
            shown: Vec::new(),
            follow: 0,
            cols: 0,
            shown_cols: 0,
            playing: None,
        };
        out.place(tree, layout);
        out.cols = columns(layout);
        out
    }

    pub fn place(&self, tree: &mut NodeTree, layout: &EditorLayout) {
        pin_panel(tree, self.panel, console_rect(layout), layout.window);
    }

    /// The head buttons' icons, and the empty page's.
    pub fn set_icons(&self, tree: &mut NodeTree, sheet: IconSheet) {
        head_icons(
            tree,
            sheet,
            &[(self.clear, Icon::Delete), (self.hide, Icon::Close)],
        );
        if let Some(i) = super::node_mut::<ember_ui::Icon>(tree, self.empty_icon) {
            i.image = sheet.image(Icon::Console);
        }
    }

    /// Show or hide the strip, say where a line runs, give the input the
    /// history, and show `lines` (new ones appended; all again after a
    /// clear), kept scrolled to the last; with none, the quiet page.
    pub fn sync(
        &mut self,
        ctx: &mut NodeContext,
        open: bool,
        playing: bool,
        lines: &[ConsoleLine],
        history: &[String],
    ) {
        set_visible(ctx.tree(), self.panel, open);
        self.show_mode(ctx.tree(), playing);
        let mut pending = Vec::new();
        if let Some(i) = ctx.tree().get_as_mut::<ConsoleInput>(self.input) {
            if i.history.len() != history.len() || i.history.last() != history.last() {
                i.history = history.to_vec();
                i.browsing = None;
            }
            pending.clone_from(&i.pending);
        }
        self.show_pending(ctx, &pending);
        if self.follow > 0 {
            self.follow -= 1;
            if let Some(s) = ctx.tree().get_as_mut::<ScrollContainer>(self.scroll) {
                s.set_scroll(f32::MAX);
            }
        }
        let cols = self.cols;
        if lines == self.shown.as_slice() && cols == self.shown_cols {
            return;
        }
        set_visible(ctx.tree(), self.empty, lines.is_empty());
        set_visible(ctx.tree(), self.scroll, !lines.is_empty());
        self.follow = 3;
        let appended = cols == self.shown_cols
            && lines.len() >= self.shown.len()
            && lines.starts_with(&self.shown);
        self.shown_cols = cols;
        if !appended {
            for &l in &self.labels {
                ctx.despawn(l);
            }
            self.labels.clear();
            self.shown.clear();
        }
        for line in &lines[self.shown.len()..] {
            for (text, look) in rows_of(line) {
                for (i, row) in wrap(&text, cols).into_iter().enumerate() {
                    let mark = if i == 0 { look.mark } else { "" };
                    let r = transcript_row(ctx, self.list, mark, &row, look);
                    self.labels.push(r);
                }
            }
        }
        self.shown = lines.to_vec();
    }

    /// The head's chip and the empty page follow where a line runs.
    fn show_mode(&mut self, tree: &mut NodeTree, playing: bool) {
        if self.playing == Some(playing) {
            return;
        }
        self.playing = Some(playing);
        if let Some(chip) = tree.get_as_mut::<ModeChip>(self.mode) {
            chip.set_playing(playing);
        }
        let (title, note) = empty_words(playing);
        set_label(tree, self.empty_title, title);
        set_label(tree, self.empty_note, note);
        for (&b, text) in self.examples.iter().zip(examples(playing)) {
            set_button(tree, b, format!("› {text}"));
        }
    }

    /// The line an example button puts in the console, if `button` is
    /// one.
    pub fn example_line(&self, button: NodeId) -> Option<&'static str> {
        let i = self.examples.iter().position(|&b| b == button)?;
        Some(examples(self.playing.unwrap_or(false))[i])
    }

    /// Show the lines of an unfinished chunk above the line, and the
    /// prompt that says more is expected.
    fn show_pending(&mut self, ctx: &mut NodeContext, pending: &[String]) {
        if pending == self.shown_pending.as_slice() {
            return;
        }
        for &l in &self.pending_labels {
            ctx.despawn(l);
        }
        self.pending_labels.clear();
        let p = style::palette();
        for (i, line) in pending.iter().enumerate() {
            let look = RowLook {
                mark: if i == 0 { "›" } else { "…" },
                mark_color: p.text_muted,
                color: p.text,
                code: true,
            };
            let r = transcript_row(ctx, self.pending_list, look.mark, line, look);
            self.pending_labels.push(r);
        }
        self.shown_pending = pending.to_vec();
    }

    pub fn on_click(&self, button: NodeId) -> Option<EditorCommand> {
        use EditorCommand as C;
        if let Some(c) = self.tabs.command(button) {
            return Some(c);
        }
        [
            (self.clear, C::ClearConsole),
            (self.hide, C::ToggleDock(super::DockSide::Bottom)),
        ]
        .into_iter()
        .find(|(b, _)| *b == button)
        .map(|(_, c)| c)
    }
}

/// One row of the transcript under `list`: the mark in its column, then
/// `text` in `look`'s colour (monospace for code).
fn transcript_row(
    ctx: &mut NodeContext,
    list: NodeId,
    mark: &str,
    text: &str,
    look: RowLook,
) -> NodeId {
    let size = text_size();
    let h = ROW_H - 6.0;
    let row = ctx.spawn_child(list, HBox::new().with_spacing(0.0));
    // The marks line up with the line's prompt.
    ctx.spawn_child(
        row,
        Panel::transparent().with_min_size(Vec2::new(PROMPT_PAD, 0.0)),
    );
    ctx.spawn_child(
        row,
        Label::new(mark)
            .with_font(FontRole::Mono)
            .with_size(size)
            .with_color(look.mark_color)
            .with_min_size(Vec2::new(MARK_W, h)),
    );
    let mut label = Label::new(text)
        .with_size(size)
        .with_color(look.color)
        .with_min_size(Vec2::new(0.0, h))
        .expanding();
    if look.code {
        label = label.with_font(FontRole::Mono);
    }
    ctx.spawn_child(row, label);
    row
}

impl ember_scene::Node for ConsolePanel {
    fn ready(&mut self, ctx: &mut NodeContext) {
        let me = ctx.current_id();
        ctx.connect::<ButtonClicked>(me, |ctx, ev| {
            let me = ctx.current_id();
            let Some(p) = ctx.tree().get_as::<ConsolePanel>(me).cloned() else {
                return;
            };
            // A line to try: into the line, the keys to it.
            if let Some(line) = p.example_line(ev.button) {
                if let Some(i) = ctx.tree().get_as_mut::<ConsoleInput>(p.input) {
                    i.set_text(line);
                }
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Console)),
                });
                return;
            }
            if let Some(command) = p.on_click(ev.button) {
                ctx.emit(CommandRequested {
                    sender: me,
                    command,
                });
            }
        });
        ctx.connect::<TextSubmitted>(me, |ctx, ev| {
            let me = ctx.current_id();
            let ours = ctx
                .tree()
                .get_as::<ConsolePanel>(me)
                .is_some_and(|p| p.input == ev.input);
            if ours && !ev.text.trim().is_empty() {
                ctx.emit(CommandRequested {
                    sender: me,
                    command: EditorCommand::ConsoleRun(ev.text.clone()),
                });
            }
        });
    }
}

/// The head's chip that says where a console line runs: a small pill,
/// "Scene" in the quiet text colour, or "Game" in the playing green
/// with a dot; its tooltip says what that means.
pub struct ModeChip {
    name: String,
    base: ControlBase,
    playing: bool,
}

/// The chip's height, inside the head's row.
const CHIP_H: f32 = 20.0;

impl ModeChip {
    pub fn new() -> Self {
        let mut chip = Self {
            name: "ModeChip".into(),
            base: ControlBase::new(),
            playing: true,
        };
        chip.set_playing(false);
        chip
    }

    /// What the chip says: "Scene" or "Game".
    pub fn text(&self) -> &'static str {
        mode_words(self.playing).0
    }

    pub fn set_playing(&mut self, playing: bool) {
        if self.playing != playing {
            self.playing = playing;
            self.base.tooltip = mode_words(playing).1.into();
        }
    }

    /// The text's colour and the dot's, over the head's strip.
    pub fn colors(&self) -> (Color, Color) {
        let p = style::palette();
        if self.playing {
            (p.playing_text, p.playing_frame)
        } else {
            (p.text_secondary, p.text_muted)
        }
    }
}

impl Default for ModeChip {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(ModeChip, "EditorConsoleMode");

/// Room in the chip: the ends, the dot and the gap after it.
const CHIP_PAD: f32 = space::SM;
const DOT: f32 = 6.0;

impl Control for ModeChip {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn measure(&self, _available: Vec2, m: &Measure) -> Vec2 {
        let w = m.text(self.text(), style::theme().font_size_small).x;
        Vec2::new(2.0 * CHIP_PAD + DOT + space::XS + w, CHIP_H)
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let p = style::palette();
        let size = ui.theme().font_size_small;
        let pill = Rect::new(r.x, r.y + ((r.h - CHIP_H) / 2.0).round(), r.w, CHIP_H);
        let (text, dot) = self.colors();
        let border = if self.playing {
            Color::new(dot.r, dot.g, dot.b, 0.55)
        } else {
            p.line
        };
        ui.draw_border_rounded(pill, CHIP_H / 2.0, 1.0, border);
        let mid = pill.y + pill.h / 2.0;
        let d = Rect::new(pill.x + CHIP_PAD, mid - DOT / 2.0, DOT, DOT);
        ui.draw_background_rounded(d, DOT / 2.0, dot);
        let m = ui.render().measure_line(None, self.text(), size);
        let x = d.x + DOT + space::XS;
        let y = (mid - m.height / 2.0 + m.offset_y).round();
        ui.draw_text(self.text(), Vec2::new(x, y), size, text);
    }
}

ember_ui::control_node!(ModeChip);

/// The console's line: a text field (as `TextInput`) that keeps Up and
/// Down for the history, Enter to run and Tab to complete, so focus
/// stays in it. Emits [`TextSubmitted`] with the whole chunk and clears
/// itself when Enter ends one (ADR-106).
///
/// It draws as a prompt line of the pane rather than a form field: a
/// soft fill, its prompt (`›`, or `…` while lines wait) inside at the
/// transcript's mark column, the text in the monospace font. Focused,
/// the prompt and the caret take the accent and the edge the theme's
/// focus ring colour; nothing else is orange.
pub struct ConsoleInput {
    name: String,
    field: TextInput,
    /// The lines typed before, oldest first (the editor's copy). An
    /// entry of several lines is one chunk.
    pub history: Vec<String>,
    /// The history entry shown, counted from the newest; and what was
    /// being typed before Up was pressed (the waiting lines, the line).
    pub browsing: Option<(usize, Vec<String>, String)>,
    /// The lines of a chunk not finished yet, oldest first.
    pub pending: Vec<String>,
    /// Shift is held, so Enter adds a line (the editor sets it each
    /// frame: a control hears presses only).
    pub shift: bool,
    /// Tab asked to complete the text up to the caret; the editor
    /// answers with [`complete`](Self::complete).
    pub asked: Option<String>,
    /// Seconds since the caret last moved: it shows, then hides, each
    /// `CARET_BLINK`.
    blink: f32,
    /// Where each character boundary was drawn last frame (screen x),
    /// for a click to place the caret.
    xs: Mutex<Vec<f32>>,
}

/// Room before the prompt, inside the line: the transcript's rows start
/// their marks as far in.
pub const PROMPT_PAD: f32 = space::SM;
/// The caret's width.
const CARET_W: f32 = 1.5;

impl ConsoleInput {
    pub fn new() -> Self {
        Self {
            name: "ConsoleInput".into(),
            field: TextInput::new(),
            history: Vec::new(),
            browsing: None,
            pending: Vec::new(),
            shift: false,
            asked: None,
            blink: 0.0,
            xs: Mutex::new(Vec::new()),
        }
    }

    /// The prompt drawn inside the line: `›`, or `…` while the lines of
    /// an unfinished chunk wait above it.
    pub fn prompt(&self) -> &'static str {
        if self.pending.is_empty() {
            "›"
        } else {
            "…"
        }
    }

    /// The placeholder shown while the line is empty.
    pub fn placeholder(&self) -> &str {
        &self.field.placeholder
    }

    /// The character boundary nearest `x` (screen points), as last drawn.
    fn index_at(&self, x: f32) -> usize {
        let xs = self.xs.lock().unwrap_or_else(|e| e.into_inner());
        let mut best = (0, f32::MAX);
        for (i, &bx) in xs.iter().enumerate() {
            let d = (bx - x).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0
    }

    pub fn with_placeholder(mut self, text: &str) -> Self {
        self.field.placeholder = text.to_string();
        self
    }

    pub fn text(&self) -> &str {
        self.field.text()
    }

    pub fn set_text(&mut self, text: &str) {
        self.field.set_text(text);
    }

    /// The text up to the caret: what Tab completes.
    pub fn before_caret(&self) -> &str {
        let text = self.field.text();
        let at = text
            .char_indices()
            .nth(self.field.caret())
            .map_or(text.len(), |(i, _)| i);
        &text[..at]
    }

    /// Put in what Tab found for `before` (the text up to the caret when
    /// it was asked): the part every match shares, the caret after it.
    /// Nothing when the line changed since, or nothing is shared.
    pub fn complete(&mut self, before: &str, found: &ember_scene::Completion) {
        if self.before_caret() != before || found.start > before.len() {
            return;
        }
        let word = &before[found.start..];
        let common = found.common();
        if common.len() <= word.len() || !common.starts_with(word) {
            return;
        }
        let text = self.field.text().to_string();
        let after = &text[before.len()..];
        let back = after.chars().count();
        self.field
            .set_text(format!("{}{common}{after}", &before[..found.start]));
        for _ in 0..back {
            self.field.on_key_press(Key::Left);
        }
    }

    /// Drop the waiting lines of an unfinished chunk, and the line;
    /// `false` when none waited.
    pub fn drop_pending(&mut self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        self.pending.clear();
        self.field.set_text("");
        self.browsing = None;
        true
    }

    /// Enter: the line ends the chunk and it is sent, or it waits for
    /// more (Luau says the chunk is open, or Shift is held).
    fn enter(&mut self) {
        let line = self.field.text().to_string();
        self.field.set_text("");
        self.browsing = None;
        self.pending.push(line);
        if self.shift {
            return;
        }
        let chunk = self.pending.join("\n");
        let blank = self.pending.len() == 1 && chunk.trim().is_empty();
        if !blank && ember_script::console::needs_more(&chunk) {
            return;
        }
        self.pending.clear();
        self.field
            .base_mut()
            .emit(move |input| TextSubmitted { input, text: chunk });
    }

    /// Up (`older`) or Down through the history. An entry of several
    /// lines comes back as waiting lines and the last one.
    fn browse(&mut self, older: bool) {
        let n = self.history.len();
        if n == 0 {
            return;
        }
        let at = match (&self.browsing, older) {
            (None, true) => Some(0),
            (None, false) => return,
            (Some((i, ..)), true) => Some((*i + 1).min(n - 1)),
            (Some((0, ..)), false) => None,
            (Some((i, ..)), false) => Some(i - 1),
        };
        match at {
            Some(i) => {
                let (pending, typed) = match self.browsing.take() {
                    Some((_, pending, typed)) => (pending, typed),
                    None => (
                        std::mem::take(&mut self.pending),
                        self.field.text().to_string(),
                    ),
                };
                let mut lines: Vec<String> = self.history[n - 1 - i]
                    .split('\n')
                    .map(str::to_string)
                    .collect();
                let last = lines.pop().unwrap_or_default();
                self.pending = lines;
                self.field.set_text(last);
                self.browsing = Some((i, pending, typed));
            }
            None => {
                let (pending, typed) = self
                    .browsing
                    .take()
                    .map(|(_, p, t)| (p, t))
                    .unwrap_or_default();
                self.pending = pending;
                self.field.set_text(typed);
            }
        }
    }
}

impl Default for ConsoleInput {
    fn default() -> Self {
        Self::new()
    }
}

editor_control!(ConsoleInput, "EditorConsoleInput");

impl Control for ConsoleInput {
    fn base(&self) -> &ControlBase {
        self.field.base()
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        self.field.base_mut()
    }
    fn measure(&self, _available: Vec2, _m: &Measure) -> Vec2 {
        Vec2::new(120.0, CONTROL_H)
    }

    fn focusable(&self) -> bool {
        true
    }
    fn captures_text(&self) -> bool {
        true
    }
    fn captures_keys(&self) -> bool {
        true
    }
    fn cursor(&self) -> ember_core::CursorIcon {
        self.field.cursor()
    }
    fn animate(&mut self, dt: f32) {
        if self.base().focused {
            self.blink = (self.blink + dt.max(0.0)) % (2.0 * CARET_BLINK);
        }
    }
    /// A click puts the caret at the nearest character.
    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        let at = self.index_at(pos.x);
        self.field.on_key_press(Key::Home);
        for _ in 0..at {
            self.field.on_key_press(Key::Right);
        }
        self.blink = 0.0;
    }
    fn on_text_input(&mut self, ch: char) {
        self.blink = 0.0;
        self.field.on_text_input(ch);
    }
    fn on_paste(&mut self, text: &str) {
        self.blink = 0.0;
        self.field.on_paste(text);
    }
    fn on_key_press(&mut self, key: Key) {
        self.blink = 0.0;
        match key {
            Key::Up => self.browse(true),
            Key::Down => self.browse(false),
            Key::Enter => self.enter(),
            Key::Tab => {
                let before = self.before_caret().to_string();
                if before.is_empty() || before.ends_with(char::is_whitespace) {
                    // Nothing to complete: indent.
                    self.field.on_text_input(' ');
                    self.field.on_text_input(' ');
                } else {
                    self.asked = Some(before);
                }
            }
            other => self.field.on_key_press(other),
        }
    }

    fn draw_control(&self, ui: &mut UiDrawContext) {
        let r = self.rect();
        let theme = ui.theme().clone();
        let p = style::palette();
        let focused = ui.is_focused();
        let radius = theme.corner_radius;
        let border = if focused {
            theme.focus_ring
        } else if ui.is_hovered() {
            theme.field_border_hover
        } else {
            p.line
        };
        ui.draw_background_rounded(r, radius, p.field);
        ui.draw_border_rounded(r, radius, 1.0, border);
        let size = text_size();
        let font = theme.font_mono;
        let line = ui.render().measure_line(font, "Mg|", size);
        let top = r.y + ((r.h - line.height) / 2.0).round();
        let baseline = top + line.offset_y;
        let prompt = if focused { p.accent_fg } else { p.text_muted };
        ui.draw_text_in(
            font,
            self.prompt(),
            Vec2::new(r.x + PROMPT_PAD, baseline),
            size,
            prompt,
        );
        let left_edge = r.x + PROMPT_PAD + MARK_W;
        let inner_w = (r.x + r.w - space::SM - left_edge).max(0.0);
        let text = self.field.text();
        // Each character boundary's x from the text's start.
        let mut xs = Vec::with_capacity(text.chars().count() + 1);
        xs.push(0.0);
        for (b, ch) in text.char_indices() {
            let end = b + ch.len_utf8();
            xs.push(ui.render().measure_line(font, &text[..end], size).width);
        }
        let caret_x = xs.get(self.field.caret()).copied().unwrap_or(0.0);
        // Scroll the text left so the caret stays in the line.
        let shift = if focused {
            (caret_x - inner_w + CARET_W).max(0.0)
        } else {
            0.0
        };
        let left = left_edge - shift;
        *self.xs.lock().unwrap_or_else(|e| e.into_inner()) = xs.iter().map(|x| left + x).collect();
        ui.push_clip(Rect::new(left_edge, r.y, inner_w + CARET_W, r.h));
        let line_h = line.height.max(size);
        if focused && let Some(sel) = self.field.selection() {
            let (a, b) = (xs[sel.start], xs[sel.end]);
            let band = Rect::new(left + a, top - 1.0, b - a, line_h + 2.0);
            ui.draw_background_rounded(band, 2.0, theme.text_selection);
        }
        if text.is_empty() {
            ui.draw_text(
                &self.field.placeholder,
                Vec2::new(left_edge, baseline),
                size,
                theme.text_placeholder,
            );
        } else {
            ui.draw_text_in(font, text, Vec2::new(left, baseline), size, theme.text);
        }
        let lit = theme.reduce_motion || self.blink < CARET_BLINK;
        if focused && lit && self.field.selection().is_none() {
            // On a half unit, so its edges stay sharp on a 2x screen.
            let x = ((left + caret_x) * 2.0).round() / 2.0;
            ui.draw_background(Rect::new(x, top - 1.0, CARET_W, line_h + 2.0), theme.caret);
        }
        ui.pop_clip();
    }
}

ember_ui::control_node!(ConsoleInput);

impl super::EditorApp {
    /// The console strip is on screen.
    pub fn console_shown(&self) -> bool {
        self.layout.docks.bottom_on(super::BottomTab::Console)
    }

    /// The console's line has focus (its keys are the console's).
    pub(super) fn console_focused(&self, tree: &mut NodeTree) -> bool {
        let Some(panels) = self.panels else {
            return false;
        };
        if !self.console_shown() {
            return false;
        }
        let input = super::node_mut::<ConsolePanel>(tree, panels.console).map(|p| p.input);
        let focused = super::node_mut::<UiRoot>(tree, panels.ui_root).and_then(|r| r.focused());
        input.is_some() && input == focused
    }

    /// Typing goes to the console's line (`true`) or nowhere.
    pub(super) fn focus_console(&mut self, ctx: &mut NodeContext, on: bool) {
        self.console_focus_pending = if on { 2 } else { 0 };
        let Some(panels) = self.panels else { return };
        let tree = ctx.tree();
        let input = super::node_mut::<ConsolePanel>(tree, panels.console).map(|p| p.input);
        if let Some(root) = super::node_mut::<UiRoot>(tree, panels.ui_root) {
            if on {
                root.set_keyboard(true);
            }
            root.request_focus(if on { input } else { None });
        }
    }

    /// What Tab completes in the console for `before`, the line up to
    /// the cursor (ADR-106): in the running game's VM while playing, else
    /// in the editing console's. Nothing runs. What a tool driving the
    /// editor calls too (D6).
    pub fn complete_console(
        &mut self,
        before: &str,
        rendering: &mut dyn ember_servers::RenderingServer,
    ) -> ember_scene::Completion {
        match self.play.as_mut() {
            Some(play) => play.complete_console(before, rendering),
            None => crate::console::complete_on_scene(before),
        }
    }

    /// Each frame, before the panels hear the keys: tell the console's
    /// line whether Shift is held, and answer a Tab it asked about.
    pub(super) fn console_frame(&mut self, ctx: &mut NodeContext, input: &ember_input::Input) {
        let Some(panels) = self.panels else { return };
        let shift = input.is_key_down(Key::LeftShift) || input.is_key_down(Key::RightShift);
        let Some(id) = super::node_mut::<ConsolePanel>(ctx.tree(), panels.console).map(|p| p.input)
        else {
            return;
        };
        let asked = ctx.tree().get_as_mut::<ConsoleInput>(id).and_then(|i| {
            i.shift = shift;
            i.asked.take()
        });
        let Some(before) = asked else { return };
        let canvas = super::game_canvas(self.viewport, &self.layout);
        let mut rendering = ember_servers::Canvas::new(ctx.render(), canvas);
        let found = self.complete_console(&before, &mut rendering);
        if let Some(i) = ctx.tree().get_as_mut::<ConsoleInput>(id) {
            i.complete(&before, &found);
        }
        match found.matches.len() {
            0 => self.status = "Tab: nothing to complete there".into(),
            1 => {}
            _ => self.console.choices(&found.matches),
        }
    }

    /// Escape in the console with lines waiting: drop them, keep the
    /// keys. `false` when none waited.
    pub(super) fn drop_console_lines(&mut self, tree: &mut NodeTree) -> bool {
        let Some(panels) = self.panels else {
            return false;
        };
        let input = super::node_mut::<ConsolePanel>(tree, panels.console).map(|p| p.input);
        let dropped = input
            .and_then(|id| tree.get_as_mut::<ConsoleInput>(id))
            .is_some_and(ConsoleInput::drop_pending);
        if dropped {
            self.status = "Dropped the unfinished lines".into();
        }
        dropped
    }

    /// Escape in the console: the keys go back to the editor, or the game.
    pub(super) fn blur_console(&mut self, ctx: &mut NodeContext) {
        self.focus_console(ctx, false);
        if self.play.is_some() {
            self.status = "The keys are the game's again — F5 stops".into();
        }
    }

    pub(super) fn console_command(&mut self, command: EditorCommand, ctx: &mut NodeContext) {
        use EditorCommand as C;
        match command {
            C::ToggleConsole if self.console_shown() => {
                self.layout.docks.set_shown(super::DockSide::Bottom, false);
                self.focus_console(ctx, false);
            }
            C::ToggleConsole => {
                self.open_dock(super::DockPlace::Bottom(super::BottomTab::Console), ctx);
            }
            C::ClearConsole => self.console.lines.clear(),
            C::ConsoleRun(line) => {
                let canvas = super::game_canvas(self.viewport, &self.layout);
                let mut rendering = ember_servers::Canvas::new(ctx.render(), canvas);
                self.run_console(&line, &mut rendering);
            }
            _ => {}
        }
    }

    /// Run one console line (D2, ADR-098) and note it in the Console tab:
    /// in the running game while playing, else on the open scene with
    /// the `editor` table (each call one undo step). What a tool driving
    /// the editor calls too (D6).
    pub fn run_console(
        &mut self,
        line: &str,
        rendering: &mut dyn ember_servers::RenderingServer,
    ) -> ember_scene::ConsoleReply {
        let line = line.trim();
        let playing = self.play.is_some();
        let reply = match self.play.as_mut() {
            Some(play) => {
                let reply = play.console(line, rendering, self.doc.classes());
                let lines = play.take_output();
                if lines
                    .iter()
                    .any(|l| matches!(l, crate::play::OutputLine::Error(_)))
                {
                    self.status = "The console's line made a script error: see Output".into();
                }
                self.output.extend(lines);
                reply
            }
            None => self.console_on_scene(line, rendering),
        };
        self.console.record(line, playing, &reply);
        reply
    }

    /// A console line on the open scene: the document is lent to the
    /// console's workspace for it, and taken back (or the scene a line
    /// opened).
    fn console_on_scene(
        &mut self,
        line: &str,
        rendering: &mut dyn ember_servers::RenderingServer,
    ) -> ember_scene::ConsoleReply {
        let Some(dir) = self.files_root() else {
            return ember_scene::ConsoleReply::failed(
                "the console edits a game's scenes: open a game folder (File > Open Game…)",
            );
        };
        let dir = crate::project::project_dir(&dir).unwrap_or(dir);
        self.doc.end_stroke();
        let classes = self.doc.shared_classes();
        let scene = self.doc.path().and_then(|p| crate::scene_rel_path(&dir, p));
        let from = self.doc.path().map(std::path::Path::to_path_buf);
        let doc = std::mem::replace(&mut self.doc, crate::console::stand_in(classes.clone()));
        let run = crate::console::run_on_document(&dir, classes, doc, scene, line);
        self.doc = run.doc;
        if run.replaced {
            self.selected = None;
            self.also.clear();
            self.placing = None;
            self.hover = None;
            self.last_cell = None;
            self.swap_scene_view(from);
            self.status = format!(
                "Opened {}",
                self.doc
                    .path()
                    .and_then(|p| p.file_name())
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            );
        }
        let mut servers = ember_scene::Servers {
            rendering,
            audio: &mut self.preview_audio,
            physics: &mut self.preview_physics,
            input: &self.preview_input,
            assets: None,
            scripts: None,
        };
        self.doc.ready(&mut servers);
        if self.selected.is_some_and(|s| !self.doc.is_live(s)) {
            self.selected = None;
        }
        self.also.retain(|&n| self.doc.is_live(n));
        self.outline_stale = true;
        self.inspector_stale = true;
        self.files_stale = true;
        self.scenes = self
            .scene_root
            .as_deref()
            .map(crate::list_scenes)
            .unwrap_or_default();
        run.reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_go_through_the_history_and_back_to_the_typing() {
        let mut i = ConsoleInput::new();
        i.history = vec!["a = 1".into(), "a + 1".into()];
        i.set_text("pri");
        i.on_key_press(Key::Up);
        assert_eq!(i.text(), "a + 1");
        i.on_key_press(Key::Up);
        assert_eq!(i.text(), "a = 1");
        i.on_key_press(Key::Up);
        assert_eq!(i.text(), "a = 1", "the oldest stays");
        i.on_key_press(Key::Down);
        assert_eq!(i.text(), "a + 1");
        i.on_key_press(Key::Down);
        assert_eq!(i.text(), "pri", "back to what was typed");
        i.on_key_press(Key::Down);
        assert_eq!(i.text(), "pri");
    }

    #[test]
    fn enter_clears_the_line_and_queues_it() {
        let mut i = ConsoleInput::new();
        for c in "1+1".chars() {
            i.on_text_input(c);
        }
        let before = i.base().queued_signals();
        i.on_key_press(Key::Enter);
        assert_eq!(i.text(), "");
        assert_eq!(i.base().queued_signals(), before + 1);
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    #[test]
    fn each_line_takes_its_mark_and_colour() {
        let p = style::palette();
        let rows = rows_of(&ConsoleLine::Input {
            text: "function f()\nend".into(),
            playing: true,
        });
        let marks: Vec<_> = rows.iter().map(|(_, l)| l.mark).collect();
        assert_eq!(marks, ["▶", "…"], "a chunk run in the game");
        assert!(
            rows.iter()
                .all(|(_, l)| l.code && l.color == p.text_secondary)
        );
        let rows = rows_of(&ConsoleLine::Input {
            text: "1 + 1".into(),
            playing: false,
        });
        assert_eq!((rows[0].0.as_str(), rows[0].1.mark), ("1 + 1", "›"));
        let (text, look) = &rows_of(&ConsoleLine::Error("console:1: no".into()))[0];
        assert_eq!(text, "console:1: no", "the mark is not in the text");
        assert_eq!(
            (look.mark, look.mark_color, look.color),
            ("×", p.error, p.error)
        );
        assert!(!look.code);
        assert!(rows_of(&ConsoleLine::Value("2".into()))[0].1.code);
        assert!(!rows_of(&ConsoleLine::Print("hi".into()))[0].1.code);
    }

    #[test]
    fn the_chip_says_where_a_line_runs_and_reads_on_the_head() {
        let mut chip = ModeChip::new();
        assert_eq!(chip.text(), "Scene");
        assert!(chip.base().tooltip.contains("undo step"));
        chip.set_playing(true);
        assert_eq!(chip.text(), "Game");
        assert!(chip.base().tooltip.contains("running game"));
        // Its words read on the head's strip in both looks.
        for p in [
            style::EditorTheme::ember_dark(),
            style::EditorTheme::ember_light(),
        ] {
            for text in [p.playing_text, p.text_secondary] {
                let c = ember_ui::contrast(text, p.chrome);
                assert!(c >= 4.5, "{c:.2}");
            }
        }
    }

    #[test]
    fn the_empty_page_and_its_lines_follow_the_mode() {
        assert_ne!(empty_words(true).0, empty_words(false).0);
        assert!(examples(false).iter().all(|l| !l.is_empty()));
        assert!(examples(true).contains(&"speed(0.5)"));
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::wrap;

    #[test]
    fn short_lines_stay_whole_and_long_ones_wrap_at_spaces() {
        assert_eq!(wrap("  a b", 0), vec!["  a b"]);
        assert_eq!(wrap("  a b", 10), vec!["  a b"]);
        let rows = wrap("  one two three four five", 12);
        assert_eq!(rows, vec!["  one two", "  three", "  four five"]);
        assert!(rows.iter().all(|r| r.chars().count() <= 12));
    }

    #[test]
    fn a_word_longer_than_a_row_is_cut() {
        let rows = wrap("abcdefghijklmnop", 6);
        assert_eq!(rows, vec!["abcdef", "ghijkl", "mnop"]);
    }
}
