//! The shell panel's terminals (D1, ADR-096): the user's own shell in a
//! PTY, on `alacritty_terminal` (the escape codes, the grid, scrollback
//! and selection). This module has no UI: the panel (`app/shell_view.rs`)
//! draws a [`Screen`] and sends keys through [`key_bytes`].
//!
//! Only the user types here. Nothing in a project starts a command: the
//! shell opens in the game's folder and waits.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use ember_core::Color;
use ember_input::Key;

/// Lines kept above the screen.
pub const SCROLLBACK: usize = 5000;

/// The terminal's events, passed from its reading thread to the editor.
#[derive(Clone)]
struct Events(Sender<Event>);

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

/// A grid's size in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows.clamp(1, u16::MAX as usize) as u16,
            num_cols: self.cols.clamp(1, u16::MAX as usize) as u16,
            cell_width: 8,
            cell_height: 16,
        }
    }
}

/// One cell to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenCell {
    pub c: char,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub underline: bool,
    /// The cell holds the left half of a wide character.
    pub wide: bool,
    pub selected: bool,
}

/// What the terminal shows now, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub size: Size,
    /// `size.rows * size.cols` cells.
    pub cells: Vec<ScreenCell>,
    /// Where the cursor is drawn (column, row), when it is shown and in
    /// view.
    pub cursor: Option<(usize, usize)>,
    /// Lines scrolled back from the bottom.
    pub scrolled: usize,
}

impl Screen {
    pub fn cell(&self, col: usize, row: usize) -> Option<&ScreenCell> {
        (col < self.size.cols).then(|| self.cells.get(row * self.size.cols + col))?
    }

    /// Row `row` as text, trailing spaces cut (tests read it).
    pub fn row_text(&self, row: usize) -> String {
        let cols = self.size.cols;
        let line: String = self.cells[row * cols..(row + 1) * cols]
            .iter()
            .map(|c| c.c)
            .collect();
        line.trim_end().to_string()
    }

    /// Every row as text.
    pub fn text(&self) -> String {
        (0..self.size.rows)
            .map(|r| self.row_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// One running shell.
pub struct Shell {
    term: Arc<FairMutex<Term<Events>>>,
    to_pty: EventLoopSender,
    /// Behind a lock only so a `Shell` is `Sync` (editor nodes are).
    events: Mutex<Receiver<Event>>,
    size: Size,
    /// The title the shell set (a prompt may set the folder), else "".
    pub title: String,
    /// The shell has ended.
    pub exited: bool,
}

impl Shell {
    /// The user's shell (`$SHELL`; on Windows PowerShell), in `dir`.
    pub fn spawn(dir: &Path, size: Size) -> std::io::Result<Self> {
        Self::spawn_with(dir, size, None)
    }

    /// `program` with `args` instead of the user's shell (tests).
    pub fn spawn_program(
        dir: &Path,
        size: Size,
        program: &str,
        args: &[&str],
    ) -> std::io::Result<Self> {
        let shell = tty::Shell::new(program.into(), args.iter().map(|a| a.to_string()).collect());
        Self::spawn_with(dir, size, Some(shell))
    }

    fn spawn_with(dir: &Path, size: Size, shell: Option<tty::Shell>) -> std::io::Result<Self> {
        let size = Size {
            cols: size.cols.max(2),
            rows: size.rows.max(1),
        };
        let mut env = std::collections::HashMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
        env.insert("TERM_PROGRAM".to_string(), "ember".to_string());
        let options = tty::Options {
            shell,
            working_directory: Some(dir.to_path_buf()),
            drain_on_exit: true,
            env,
            #[cfg(target_os = "windows")]
            escape_args: true,
        };
        let pty = tty::new(&options, size.window(), 0)?;
        let (tx, events) = mpsc::channel();
        let config = Config {
            scrolling_history: SCROLLBACK,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, Events(tx.clone()))));
        let event_loop = EventLoop::new(term.clone(), Events(tx), pty, true, false)?;
        let to_pty = event_loop.channel();
        event_loop.spawn();
        Ok(Self {
            term,
            to_pty,
            events: Mutex::new(events),
            size,
            title: String::new(),
            exited: false,
        })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Sends `bytes` to the shell, as if typed. Back at the bottom.
    pub fn write(&self, bytes: &[u8]) {
        if bytes.is_empty() || self.exited {
            return;
        }
        let mut term = self.term.lock();
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        drop(term);
        let _ = self.to_pty.send(Msg::Input(bytes.to_vec().into()));
    }

    /// Pasted text: bracketed when the program asked for it, so a shell
    /// does not run each line as it comes.
    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            let text = text.replace("\x1b[201~", "");
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            self.write(text.as_bytes());
        }
    }

    /// Whether the arrows should send their "application" codes.
    pub fn app_cursor(&self) -> bool {
        self.term.lock().mode().contains(TermMode::APP_CURSOR)
    }

    /// The grid becomes `size` (the panel was resized).
    pub fn resize(&mut self, size: Size) {
        let size = Size {
            cols: size.cols.max(2),
            rows: size.rows.max(1),
        };
        if size == self.size {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        let _ = self.to_pty.send(Msg::Resize(size.window()));
    }

    /// Takes what the terminal said since the last frame. `true` when
    /// something may have changed on screen.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let events: Vec<Event> = {
            let rx = self.events.lock().unwrap_or_else(|e| e.into_inner());
            rx.try_iter().collect()
        };
        for event in events {
            changed = true;
            match event {
                Event::PtyWrite(text) => {
                    let _ = self.to_pty.send(Msg::Input(text.into_bytes().into()));
                }
                Event::Title(t) => self.title = t,
                Event::ResetTitle => self.title.clear(),
                Event::ChildExit(_) | Event::Exit => self.exited = true,
                Event::TextAreaSizeRequest(answer) => {
                    let text = answer(self.size.window());
                    let _ = self.to_pty.send(Msg::Input(text.into_bytes().into()));
                }
                Event::ColorRequest(i, answer) => {
                    let rgb = self.term.lock().colors()[i].unwrap_or_else(|| default_rgb(i));
                    let _ = self
                        .to_pty
                        .send(Msg::Input(answer(rgb).into_bytes().into()));
                }
                _ => {}
            }
        }
        changed
    }

    /// Scrolls the view `lines` back (up) or forward (down, negative).
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    /// Starts a selection at cell (col, row) of the view.
    pub fn select_from(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let point = view_point(&term, col, row);
        term.selection = Some(Selection::new(SelectionType::Simple, point, Side::Left));
    }

    /// Stretches the selection to cell (col, row).
    pub fn select_to(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let point = view_point(&term, col, row);
        if let Some(s) = term.selection.as_mut() {
            s.update(point, Side::Right);
        }
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    /// The selected text, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.term
            .lock()
            .selection_to_string()
            .filter(|s| !s.is_empty())
    }

    /// What to draw now.
    pub fn screen(&self) -> Screen {
        let term = self.term.lock();
        let content = term.renderable_content();
        let size = Size {
            cols: term.columns(),
            rows: term.screen_lines(),
        };
        let offset = content.display_offset as i32;
        let colors = content.colors;
        let blank = ScreenCell {
            c: ' ',
            fg: rgb(default_rgb(NamedColor::Foreground as usize)),
            bg: rgb(default_rgb(NamedColor::Background as usize)),
            bold: false,
            underline: false,
            wide: false,
            selected: false,
        };
        let mut cells = vec![blank; size.cols * size.rows];
        let selection = content.selection;
        for item in content.display_iter {
            let row = item.point.line.0 + offset;
            let col = item.point.column.0;
            if row < 0 || row as usize >= size.rows || col >= size.cols {
                continue;
            }
            let cell = item.cell;
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER) {
                cells[row as usize * size.cols + col].c = ' ';
                continue;
            }
            let bold = flags.contains(Flags::BOLD);
            let mut fg = resolve(cell.fg, colors, bold);
            let mut bg = resolve(cell.bg, colors, false);
            if flags.contains(Flags::DIM) {
                fg = Color::new(fg.r * 0.66, fg.g * 0.66, fg.b * 0.66, 1.0);
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            let selected = selection.is_some_and(|s| s.contains(item.point));
            cells[row as usize * size.cols + col] = ScreenCell {
                c: if cell.c == '\0' { ' ' } else { cell.c },
                fg,
                bg,
                bold,
                underline: flags.intersects(Flags::ALL_UNDERLINES),
                wide: flags.contains(Flags::WIDE_CHAR),
                selected,
            };
        }
        let cursor = content.cursor.point;
        let shown = term.mode().contains(TermMode::SHOW_CURSOR);
        let cursor_row = cursor.line.0 + offset;
        let cursor = (shown && cursor_row >= 0 && (cursor_row as usize) < size.rows)
            .then_some((cursor.column.0, cursor_row as usize));
        Screen {
            size,
            cells,
            cursor,
            scrolled: content.display_offset,
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = self.to_pty.send(Msg::Shutdown);
    }
}

/// Cell (col, row) of the view as a grid point.
fn view_point(term: &Term<Events>, col: usize, row: usize) -> Point {
    let offset = term.grid().display_offset() as i32;
    let rows = term.screen_lines().max(1);
    let cols = term.columns().max(1);
    Point::new(
        Line(row.min(rows - 1) as i32 - offset),
        Column(col.min(cols - 1)),
    )
}

fn rgb(c: Rgb) -> Color {
    Color::new(
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        1.0,
    )
}

/// A cell's colour: the program's own (`colors`, set by escape codes),
/// else the palette. Bold brightens the first eight.
fn resolve(
    color: AnsiColor,
    colors: &alacritty_terminal::term::color::Colors,
    bold: bool,
) -> Color {
    let index = match color {
        AnsiColor::Spec(c) => return rgb(c),
        AnsiColor::Indexed(i) => {
            let i = usize::from(i);
            if bold && i < 8 { i + 8 } else { i }
        }
        AnsiColor::Named(n) => {
            let i = n as usize;
            if bold && i < 8 { i + 8 } else { i }
        }
    };
    rgb(colors[index].unwrap_or_else(|| default_rgb(index)))
}

/// The palette: 16 colours close to the editor's chrome, the 6×6×6 cube,
/// the greys, then the named ones (foreground, background, cursor, dim).
pub fn default_rgb(index: usize) -> Rgb {
    const BASE: [(u8, u8, u8); 16] = [
        (0x1d, 0x1f, 0x24),
        (0xe0, 0x6c, 0x75),
        (0x98, 0xc3, 0x79),
        (0xe5, 0xc0, 0x7b),
        (0x61, 0xaf, 0xef),
        (0xc6, 0x78, 0xdd),
        (0x56, 0xb6, 0xc2),
        (0xc8, 0xcc, 0xd4),
        (0x5c, 0x63, 0x70),
        (0xff, 0x7b, 0x86),
        (0xb5, 0xe8, 0x90),
        (0xff, 0xd6, 0x8a),
        (0x8a, 0xc8, 0xff),
        (0xe0, 0x9b, 0xf0),
        (0x7f, 0xd6, 0xe0),
        (0xf2, 0xf4, 0xf8),
    ];
    let (r, g, b) = match index {
        0..16 => BASE[index],
        16..232 => {
            let i = index - 16;
            let step = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            (step(i / 36), step(i / 6 % 6), step(i % 6))
        }
        232..256 => {
            let v = (8 + (index - 232) * 10) as u8;
            (v, v, v)
        }
        i if i == NamedColor::Background as usize => (0x16, 0x18, 0x1c),
        i if i == NamedColor::Cursor as usize => (0xf2, 0xa1, 0x4a),
        i if i >= NamedColor::DimBlack as usize => {
            let (r, g, b) = BASE[(i - NamedColor::DimBlack as usize) % 8];
            (
                (r as u16 * 2 / 3) as u8,
                (g as u16 * 2 / 3) as u8,
                (b as u16 * 2 / 3) as u8,
            )
        }
        _ => (0xd4, 0xd7, 0xdd),
    };
    Rgb { r, g, b }
}

/// Modifier keys held with a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
}

/// The bytes a key sends, as xterm does; `None` for a key that sends
/// nothing (letters come as typed text, unless Ctrl is held).
pub fn key_bytes(key: Key, mods: Mods, app_cursor: bool) -> Option<Vec<u8>> {
    let modifier = 1 + u8::from(mods.shift) + 4 * u8::from(mods.ctrl);
    let arrow = |c: char| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{c}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{c}").into_bytes()
        } else {
            format!("\x1b[{c}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[{n};{modifier}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    let ss3 = |c: char| format!("\x1bO{c}").into_bytes();
    let bytes = match key {
        Key::Enter => b"\r".to_vec(),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::Backspace if mods.ctrl => b"\x08".to_vec(),
        Key::Backspace => b"\x7f".to_vec(),
        Key::Escape => b"\x1b".to_vec(),
        Key::Space if mods.ctrl => b"\0".to_vec(),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => ss3('P'),
        Key::F2 => ss3('Q'),
        Key::F3 => ss3('R'),
        Key::F4 => ss3('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        k if mods.ctrl => vec![ctrl_letter(k)?],
        _ => return None,
    };
    Some(bytes)
}

/// A letter key (its Ctrl chord is a control character).
pub fn is_letter(key: Key) -> bool {
    ctrl_letter(key).is_some()
}

/// Ctrl with a letter: 1 for A … 26 for Z.
fn ctrl_letter(key: Key) -> Option<u8> {
    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    LETTERS.iter().position(|k| *k == key).map(|i| i as u8 + 1)
}

/// Keys that repeat while held: the terminal's own repeat, since the
/// window sends them once.
pub fn repeats(key: Key) -> bool {
    matches!(
        key,
        Key::Backspace
            | Key::Delete
            | Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::PageUp
            | Key::PageDown
            | Key::Enter
            | Key::Tab
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::time::{Duration, Instant};

    fn plain() -> Mods {
        Mods::default()
    }

    #[test]
    fn keys_send_what_xterm_sends() {
        assert_eq!(key_bytes(Key::Enter, plain(), false).unwrap(), b"\r");
        assert_eq!(key_bytes(Key::Backspace, plain(), false).unwrap(), b"\x7f");
        assert_eq!(key_bytes(Key::Up, plain(), false).unwrap(), b"\x1b[A");
        assert_eq!(key_bytes(Key::Up, plain(), true).unwrap(), b"\x1bOA");
        let ctrl = Mods {
            ctrl: true,
            shift: false,
        };
        assert_eq!(key_bytes(Key::Right, ctrl, true).unwrap(), b"\x1b[1;5C");
        assert_eq!(key_bytes(Key::C, ctrl, false).unwrap(), [3]);
        assert_eq!(key_bytes(Key::Z, ctrl, false).unwrap(), [26]);
        assert_eq!(key_bytes(Key::Delete, plain(), false).unwrap(), b"\x1b[3~");
        let shift = Mods {
            ctrl: false,
            shift: true,
        };
        assert_eq!(key_bytes(Key::Tab, shift, false).unwrap(), b"\x1b[Z");
        assert_eq!(key_bytes(Key::F5, plain(), false).unwrap(), b"\x1b[15~");
        // Letters come as typed text.
        assert_eq!(key_bytes(Key::A, plain(), false), None);
    }

    #[test]
    fn the_palette_has_all_256_and_the_named_ones() {
        assert_eq!(default_rgb(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(
            default_rgb(231),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(default_rgb(232), Rgb { r: 8, g: 8, b: 8 });
        let bg = default_rgb(NamedColor::Background as usize);
        let fg = default_rgb(NamedColor::Foreground as usize);
        assert_ne!(bg, fg);
    }

    /// Polls `shell` until `done` holds for its screen, or two seconds pass.
    /// Only the Unix tests run a program in a terminal.
    #[cfg(unix)]
    fn wait(shell: &mut Shell, done: impl Fn(&Screen) -> bool) -> Screen {
        let start = Instant::now();
        loop {
            shell.poll();
            let screen = shell.screen();
            if done(&screen) || start.elapsed() > Duration::from_secs(2) {
                return screen;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_runs_in_the_folder_and_its_colours_and_exit_come_back() {
        let dir = std::env::temp_dir();
        let size = Size { cols: 200, rows: 6 };
        let mut shell = Shell::spawn_program(
            &dir,
            size,
            "/bin/sh",
            &["-c", "pwd; printf '\\033[31mred\\033[0m plain\\n'"],
        )
        .unwrap();
        let screen = wait(&mut shell, |s| s.text().contains("plain"));
        let text = screen.text();
        let here = std::fs::canonicalize(&dir).unwrap();
        assert!(
            text.contains(here.to_str().unwrap())
                || text.contains(dir.to_str().unwrap().trim_end_matches('/')),
            "{text}"
        );
        let row = (0..6)
            .find(|r| screen.row_text(*r).starts_with("red"))
            .unwrap();
        let red = screen.cell(0, row).unwrap().fg;
        let plain = screen.cell(4, row).unwrap().fg;
        assert_eq!(red, rgb(default_rgb(1)));
        assert_ne!(red, plain);
        let start = Instant::now();
        while !shell.exited && start.elapsed() < Duration::from_secs(2) {
            shell.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(shell.exited);
    }

    #[cfg(unix)]
    #[test]
    fn typed_bytes_reach_the_program_and_the_grid_follows_a_resize() {
        let dir = std::env::temp_dir();
        let mut shell =
            Shell::spawn_program(&dir, Size { cols: 30, rows: 5 }, "/bin/cat", &[]).unwrap();
        shell.write(b"hello\r");
        let screen = wait(&mut shell, |s| s.text().matches("hello").count() >= 2);
        assert_eq!(
            screen.text().matches("hello").count(),
            2,
            "{}",
            screen.text()
        );
        shell.resize(Size { cols: 50, rows: 8 });
        assert_eq!(shell.screen().size, Size { cols: 50, rows: 8 });
        shell.select_from(0, 0);
        shell.select_to(4, 0);
        assert_eq!(shell.selected_text().as_deref(), Some("hello"));
        // Typing drops the selection and goes back to the bottom.
        shell.write(b"x");
        assert_eq!(shell.selected_text(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_paste_arrives_with_its_lines_as_returns() {
        let dir = std::env::temp_dir();
        let mut shell =
            Shell::spawn_program(&dir, Size { cols: 30, rows: 6 }, "/bin/cat", &[]).unwrap();
        // `cat` asks for no bracketed paste: the text goes as typed.
        shell.paste("first\nsecond\n");
        let screen = wait(&mut shell, |s| s.text().matches("second").count() >= 2);
        assert_eq!(
            screen.text().matches("first").count(),
            2,
            "{}",
            screen.text()
        );
        assert_eq!(
            screen.text().matches("second").count(),
            2,
            "{}",
            screen.text()
        );
    }
}
