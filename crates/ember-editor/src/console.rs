//! The console (D2, ADR-098): Luau typed into the running game, or,
//! with no game playing, into the open scene through D0's `editor`
//! table.
//!
//! [`Console`] is the transcript and the history the Console tab shows
//! (kept across Play). Running a line is [`EditorApp::run_console`]
//! (`app.rs`): while playing it goes to [`PlaySession::console`], the
//! game's own VM; otherwise to [`run_on_document`], which lends the
//! window's document to a [`Workspace`] for that line, so each `editor`
//! call is one undo step of the editor's own history (Cmd+Z undoes it).
//!
//! [`EditorApp::run_console`]: crate::app::EditorApp::run_console
//! [`PlaySession::console`]: crate::PlaySession::console

use crate::Document;
use crate::scripting::Workspace;
use ember_core::ClassDB;
use ember_scene::ConsoleReply;
use ember_script::editor::EditorConsole;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Lines of the transcript kept; older ones go.
pub const CONSOLE_KEEP: usize = 400;
/// Lines of history kept.
pub const HISTORY_KEEP: usize = 200;

/// One line of the Console tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleLine {
    /// What was typed, with where it ran.
    Input {
        text: String,
        playing: bool,
    },
    /// What it printed.
    Print(String),
    /// Its value.
    Value(String),
    Error(String),
    /// The names Tab could complete to, when more than one fits
    /// (ADR-106). Nothing ran.
    Choices(String),
}

impl ConsoleLine {
    pub fn text(&self) -> &str {
        match self {
            Self::Input { text, .. }
            | Self::Print(text)
            | Self::Value(text)
            | Self::Error(text)
            | Self::Choices(text) => text,
        }
    }
}

/// The transcript and the lines typed before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Console {
    pub lines: Vec<ConsoleLine>,
    /// Oldest first; a line typed twice in a row is kept once.
    pub history: Vec<String>,
}

/// Choices listed after a Tab, at most; the rest are counted.
pub const CHOICES_SHOWN: usize = 40;

impl Console {
    /// List the names Tab could complete to (more than one fit).
    pub fn choices(&mut self, names: &[String]) {
        let mut text = names
            .iter()
            .take(CHOICES_SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("  ");
        if names.len() > CHOICES_SHOWN {
            text.push_str(&format!("  … {} more", names.len() - CHOICES_SHOWN));
        }
        self.lines.push(ConsoleLine::Choices(text));
        if self.lines.len() > CONSOLE_KEEP {
            let extra = self.lines.len() - CONSOLE_KEEP;
            self.lines.drain(..extra);
        }
    }

    /// Note `line` (typed while `playing` or not; several lines are one
    /// entry of the history) and what it gave.
    pub fn record(&mut self, line: &str, playing: bool, reply: &ConsoleReply) {
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
            if self.history.len() > HISTORY_KEEP {
                self.history.remove(0);
            }
        }
        self.lines.push(ConsoleLine::Input {
            text: line.to_string(),
            playing,
        });
        self.lines
            .extend(reply.printed.iter().cloned().map(ConsoleLine::Print));
        self.lines
            .extend(reply.value.iter().cloned().map(ConsoleLine::Value));
        self.lines
            .extend(reply.error.iter().cloned().map(ConsoleLine::Error));
        if self.lines.len() > CONSOLE_KEEP {
            let extra = self.lines.len() - CONSOLE_KEEP;
            self.lines.drain(..extra);
        }
    }
}

/// The editing console's VM and workspace: not `Send` (a Luau VM), so
/// kept by the editor's thread, as Play's script hosts are.
struct EditVm {
    console: EditorConsole,
    workspace: Workspace,
    dir: PathBuf,
}

thread_local! {
    static EDIT: RefCell<Option<EditVm>> = const { RefCell::new(None) };
}

/// What [`run_on_document`] did.
pub struct EditRun {
    pub reply: ConsoleReply,
    /// The document to keep: the one lent, or the scene a line opened.
    pub doc: Document,
    /// A line opened or made another scene.
    pub replaced: bool,
}

/// Run `line` on `doc` (open as `scene`, from the project folder
/// `dir`), with D0's `editor` table. The VM is kept between lines (and
/// made again for another project).
pub fn run_on_document(
    dir: &Path,
    classes: Arc<ClassDB>,
    doc: Document,
    scene: Option<String>,
    line: &str,
) -> EditRun {
    EDIT.with(|cell| {
        let mut slot = cell.borrow_mut();
        let stale = slot.as_ref().is_none_or(|vm| vm.dir != dir);
        if stale {
            let made = EditorConsole::new()
                .map_err(|e| e.message)
                .and_then(|console| {
                    Workspace::with_classes(dir, classes)
                        .map(|workspace| EditVm {
                            console,
                            workspace,
                            dir: dir.to_path_buf(),
                        })
                        .map_err(|e| e.to_string())
                });
            match made {
                Ok(vm) => *slot = Some(vm),
                Err(e) => {
                    return EditRun {
                        reply: ConsoleReply::failed(format!("the console cannot start: {e}")),
                        doc,
                        replaced: false,
                    };
                }
            }
        }
        let Some(vm) = slot.as_mut() else {
            return EditRun {
                reply: ConsoleReply::failed("the console cannot start"),
                doc,
                replaced: false,
            };
        };
        vm.workspace.adopt(doc, scene);
        let before = vm.workspace.generation();
        let reply = vm.console.run(line, &mut vm.workspace);
        let replaced = vm.workspace.generation() != before;
        let (doc, _) = vm
            .workspace
            .take_document()
            .expect("the console's workspace holds a document");
        EditRun {
            reply,
            doc,
            replaced,
        }
    })
}

/// What Tab completes on the open scene for `before` (ADR-106): from
/// the editing console's VM, with the variables lines kept, or from a
/// fresh one before the first line. Nothing runs.
pub fn complete_on_scene(before: &str) -> ember_scene::Completion {
    EDIT.with(|cell| match cell.borrow().as_ref() {
        Some(vm) => vm.console.complete(before),
        None => EditorConsole::new()
            .map(|c| c.complete(before))
            .unwrap_or_default(),
    })
}

/// A document of nothing, held by the editor while its own is lent to
/// the console for one line.
pub fn stand_in(classes: Arc<ClassDB>) -> Document {
    let scene = ember_scene::PackedScene::from_ron(
        "(format: 1, uid: \"uid://lent\", nodes: [(name: \"Lent\", class: \"Node2D\")])",
    )
    .expect("a one-node scene parses");
    Document::from_scene(&scene, classes).expect("a one-node scene builds")
}
