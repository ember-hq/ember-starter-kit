//! The editor's commands without a window (ADR-091):
//!
//! ```text
//! ember-editor run <project> <script.luau>   edit scenes with a Luau script
//! ember-editor classes [--json]              every node class: properties, signals, methods;
//!                                             the built-in shaders and their parameters
//! ember-editor check [<project>]             find what is wrong in a project's files
//! ember-editor render <project> [<scene>]     a picture of a scene (D5, ADR-100)
//! ember-editor play <project> [<scene>]       play frames, with pictures and logs
//! ember-editor mcp                            the MCP server of the editor bridge (D6, ADR-103)
//! ember-editor export <project> --desktop|--web  File > Export, for CI (ADR-077)
//! ember-editor demo <script.luau> [<project>]  play a demo of the editor (a window)
//! ```
//!
//! Each returns the process's exit code: 0 when all went well, 1 when
//! the script failed or the check found something, 2 for a bad command.

use crate::scripting::Workspace;
use ember_core::ClassDB;
use ember_scene::ClassDbNodes;
use ember_script::reference::{self, Scope};
use std::fmt::Write;
use std::path::Path;

/// A command of `ember-editor` that opens no window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run {
        project: String,
        script: String,
    },
    Classes {
        json: bool,
    },
    Check {
        project: String,
    },
    /// `render` or `play` (D5, ADR-100).
    Pictures(crate::pictures::Shoot),
    /// `render --help` or `play --help`: print this, exit with 0.
    Help(&'static str),
    /// `mcp`: MCP on stdin and stdout, to the editor window whose bridge
    /// is on (D6, ADR-103).
    Mcp,
    /// `export`: what File > Export does, with no window (ADR-077).
    Export {
        project: String,
        target: crate::export::Target,
        /// `-o`: the folder made, instead of the game's `export/…`.
        out: Option<String>,
    },
    /// `demo`: play a demo script on the editor, in a window, on a copy
    /// of the game (`docs/guides/demos.md`).
    Demo(crate::demo::DemoArgs),
}

pub const USAGE: &str = "\
usage: ember-editor run <game folder> <script.luau>
       ember-editor classes [--json]
       ember-editor check [<game folder>]
       ember-editor render <game folder> [<scene>] [-o shot.png] [--size WxH] [--frames N]
       ember-editor play <game folder> [<scene>] [--frames N] [--snap A,B,…]
                         [--input file] [-o folder] [--size WxH] [--seed N]
       ember-editor mcp
       ember-editor export [<game folder>] --desktop|--web [-o folder]
       ember-editor demo <script.luau> [<game folder>] [--speed X] [--theme dark|light]
                         [--window max|editor|WxH] [--work <empty folder>] [--record <folder>]";

/// `ember-editor render --help` and `play --help`: the usage, and how an
/// input file is written.
pub const PICTURES_HELP: &str = "\
render and play draw the game as ember-player does, in a window nobody sees,
and save PNG files. Frame 1 is the first one drawn; each frame is one physics
step (1/60 s). render pictures its last frame (--frames, 1 by default).

play options:
  --frames N       frames to play (default: the last snap or input line, or 60)
  --snap A,B,…     frames to picture, saved as <folder>/<scene>-<frame>.png
  --input file     what the player's hands do (below)
  -o folder        where pictures go (default: here); for render, the file
  --size WxH       picture size in pixels (default: the game's window)
  --seed N         where math.random starts (default 1): runs are the same

stdout has one line per event, with its frame: [12] print: …, [12] error: …,
[12] warning: …, [12] asked: …, [30] snap: path. The last line starts done:.
Exit code: 0 all went well, 1 a script error or a missing scene, 2 a bad command.

An input file has one line per event: frame, then what happens.
  10 press jump        hold an action (its first binding) or a key down
  20 release jump      let it go
  30 tap Space         down on this frame only
  40 hold right 25     down for 25 frames
  50 mouse 160 90      move the mouse (picture pixels)
  60 click 200 120     move the mouse there and click the left button
  70 type Mila         type the rest of the line
  80 snap              picture this frame
A finger, as a phone's screen reports it:
  90 touch down 100 50     finger 1 touches the screen
  92 touch drag 140 50 8   slides there over 8 frames, still down
 100 touch up              lifts
  also: touch move x y, touch cancel, touch tap x y (one frame),
  touch hold x y frames. Put an id first for another finger (touch down
  2 60 50, touch up 2), as two fingers pinch. The mouse does not follow.
Names: an action of the game, else a key (Space, Left, A, Enter…);
key:Space, pad:South, mouse:Right and axis:LeftStickLeft name a control.
# starts a comment.";

/// `ember-editor export --help`.
pub const EXPORT_HELP: &str = "\
export makes the game ready to ship, as File > Export does, with no window.
It needs no screen, so it runs on a CI machine.

  --desktop   a folder with the player, named after the game's slug, and the
              game's files in game/. It runs on this computer's system only:
              export on Windows for Windows, on Linux for Linux, on macOS for
              macOS. There is no export for another system.
  --web       a folder to serve over HTTP, or to zip for itch.io: the web
              player's page and files, the game's files and project.files.
  -o folder   the folder to make (default: export/desktop/<slug> or
              export/web in the game folder). An earlier export there is
              replaced; a folder with other files in it is refused.

export copies prebuilt players. It looks for them in the folder this program
is in, or in EMBER_PLAYER_DIR. In the engine's folder, `make export-players`
builds the release editor with both players beside it, in target/release/.
For the desktop player alone (Windows, or no web tools):
  cargo build --release -p ember-editor -p ember-player

The game's files are those `ember-player --index` lists: not hidden files,
not the export/, dist/, target/, tools/ or node_modules/ folders, and not
what the game's leave_out names.

It prints the folder it made, its files and their size.
Exit code: 0 exported, 1 the export failed (the game's project file, a
missing player, a file not written), 2 a bad command (an unknown option, not
a game folder, an -o folder it will not replace).";

/// `ember-editor demo --help`.
pub const DEMO_HELP: &str = "\
demo plays a Luau script on the editor's own UI, in a window: a pointer glides
to each button, fields fill one character at a time, captions explain. The
same script runs in tests at full speed (docs/guides/demos.md).

  <game folder>      the game to play on. It is copied first: the demo never
                     changes the folder given. Without one, the demo starts on
                     the start screen, and New Game creates in the work folder.
  --speed X          play faster (2) or slower (0.5); the + and - keys too
  --theme dark|light the editor's theme for the run (default: dark)
  --work <folder>    where the copy, New Game and the editor's settings for the
                     run go (an empty or new folder; default: a new one in the
                     system's temp folder)
  --record <folder>  save every frame: an mp4 with ffmpeg on the PATH, else
                     numbered PNG files; the window closes when the demo ends
  --check            no window, full speed, Shell steps skipped: exits 0 when
                     the demo reaches its end, 1 with the step that failed

While it plays: Space pauses and resumes, Escape stops, + and - change the
speed. When it ends the editor is yours. A demo that types in the Shell lists
its commands first and types them only if you agree.";

/// The words that start a command; any other first argument is a path
/// to open (`./run` opens a folder named `run`).
pub const NAMES: &[&str] = &[
    "run", "classes", "check", "render", "play", "mcp", "export", "demo",
];

impl Command {
    /// From the arguments after the program name, when the first one is
    /// a command's name; `None` otherwise.
    pub fn parse(args: &[String]) -> Option<Result<Self, String>> {
        let (first, rest) = args.split_first()?;
        if !NAMES.contains(&first.as_str()) {
            return None;
        }
        if first == "render" || first == "play" {
            if rest.iter().any(|a| a == "--help" || a == "-h") {
                return Some(Ok(Self::Help(PICTURES_HELP)));
            }
            return Some(
                crate::pictures::Shoot::parse(first == "render", rest)
                    .map(Self::Pictures)
                    .map_err(|e| format!("{e}\n{USAGE}\n(more: ember-editor {first} --help)")),
            );
        }
        if first == "demo" {
            if rest.iter().any(|a| a == "--help" || a == "-h") {
                return Some(Ok(Self::Help(DEMO_HELP)));
            }
            return Some(
                crate::demo::DemoArgs::parse(rest)
                    .map(Self::Demo)
                    .map_err(|e| format!("{e}\n{}", crate::demo::USAGE)),
            );
        }
        if first == "export" {
            if rest.iter().any(|a| a == "--help" || a == "-h") {
                return Some(Ok(Self::Help(EXPORT_HELP)));
            }
            return Some(
                parse_export(rest)
                    .map_err(|e| format!("{e}\n{USAGE}\n(more: ember-editor export --help)")),
            );
        }
        let flags: Vec<&str> = rest
            .iter()
            .filter(|a| a.starts_with("--"))
            .map(String::as_str)
            .collect();
        let words: Vec<&String> = rest.iter().filter(|a| !a.starts_with("--")).collect();
        let bad = |why: String| Some(Err(format!("{why}\n{USAGE}")));
        if first == "mcp" {
            // The token comes from the session file or the environment,
            // never the command line (other users can read that).
            return match rest.first() {
                Some(extra) => bad(format!(
                    "mcp takes no arguments ({extra}); EMBER_BRIDGE_PORT and \
                     EMBER_BRIDGE_TOKEN name an editor by hand"
                )),
                None => Some(Ok(Self::Mcp)),
            };
        }
        Some(Ok(match first.as_str() {
            "run" => {
                if let Some(f) = flags.first() {
                    return bad(format!("unknown option {f}"));
                }
                let [project, script] = words[..] else {
                    return bad("run takes a game folder and a script".into());
                };
                Self::Run {
                    project: project.clone(),
                    script: script.clone(),
                }
            }
            "classes" => {
                if let Some(f) = flags.iter().find(|f| **f != "--json") {
                    return bad(format!("unknown option {f}"));
                }
                if !words.is_empty() {
                    return bad("classes takes no folder".into());
                }
                Self::Classes {
                    json: !flags.is_empty(),
                }
            }
            _ => {
                if let Some(f) = flags.first() {
                    return bad(format!("unknown option {f}"));
                }
                if words.len() > 1 {
                    return bad("check takes one game folder".into());
                }
                Self::Check {
                    project: words.first().map_or_else(|| ".".into(), |w| w.to_string()),
                }
            }
        }))
    }

    /// Run the command with `classes` (the built-in library is added);
    /// returns the exit code.
    pub fn run(self, classes: ClassDB) -> i32 {
        match self {
            Self::Run { project, script } => run_script(&project, &script, classes),
            Self::Classes { json } => {
                let classes = with_library(classes);
                print!(
                    "{}",
                    if json {
                        classes_json(&classes)
                    } else {
                        classes_text(&classes)
                    }
                );
                0
            }
            Self::Check { project } => crate::check::run(Path::new(&project), classes),
            Self::Pictures(shoot) => crate::pictures::run(shoot, classes),
            Self::Help(text) => {
                println!("{USAGE}\n\n{text}");
                0
            }
            Self::Mcp => crate::mcp::run(),
            Self::Export {
                project,
                target,
                out,
            } => crate::export::run(Path::new(&project), target, out.as_deref().map(Path::new)),
            Self::Demo(args) => crate::demo::play(args, classes),
        }
    }
}

/// `export`'s arguments: a folder (default `.`), one target, `-o folder`.
fn parse_export(args: &[String]) -> Result<Command, String> {
    use crate::export::Target;
    let (mut project, mut target, mut out) = (None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let chosen = match arg.as_str() {
            "--desktop" => Target::Desktop,
            "--web" => Target::Web,
            "-o" => {
                let Some(dir) = args.next() else {
                    return Err("-o needs a folder".into());
                };
                if out.replace(dir.clone()).is_some() {
                    return Err("-o comes once".into());
                }
                continue;
            }
            a if a.starts_with('-') => return Err(format!("unknown option {a}")),
            a => {
                if project.replace(a.to_string()).is_some() {
                    return Err("export takes one game folder".into());
                }
                continue;
            }
        };
        if target.replace(chosen).is_some_and(|t| t != chosen) {
            return Err("export makes one kind at a time: --desktop or --web".into());
        }
    }
    let Some(target) = target else {
        return Err("export needs --desktop or --web".into());
    };
    Ok(Command::Export {
        project: project.unwrap_or_else(|| ".".into()),
        target,
        out,
    })
}

fn with_library(mut classes: ClassDB) -> ClassDB {
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    classes
}

/// `ember-editor run`: the script edits the project's scenes.
pub fn run_script(project: &str, script: &str, classes: ClassDB) -> i32 {
    let mut ws = match Workspace::new(project, classes) {
        Ok(ws) => ws,
        Err(e) => {
            eprintln!("ember-editor: {e}");
            return 2;
        }
    };
    let source = match std::fs::read_to_string(script) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ember-editor: {script}: {e}");
            return 2;
        }
    };
    let mut out = |line: &str| println!("{line}");
    let result = ember_script::editor::run(script, &source, &mut ws, &mut out);
    let mut code = 0;
    if let Err(e) = result {
        eprintln!("{e}");
        code = 1;
    }
    if let Some(scene) = ws.unsaved() {
        eprintln!("{scene}: changes not saved (the script did not call editor.save())");
        code = 1;
    }
    code
}

/// One class's property: name, kind, default as Luau writes it, the
/// names an enum property takes, and what it does.
struct Property {
    name: &'static str,
    kind: &'static str,
    default: String,
    options: Vec<&'static str>,
    doc: &'static str,
}

fn properties(classes: &ClassDB, class: &str) -> Vec<Property> {
    let Some(node) = classes.instantiate_node(class) else {
        return Vec::new();
    };
    node.property_list()
        .iter()
        .map(|&p| {
            let (kind, default) = match node.get_property(p) {
                Some(v) => (reference::kind(&v), reference::literal(&v)),
                None => ("—", String::new()),
            };
            let options = match node.property_hint(p) {
                ember_scene::PropertyHint::Enum(o) => o.to_vec(),
                ember_scene::PropertyHint::None => Vec::new(),
            };
            Property {
                name: p,
                kind,
                default,
                options,
                doc: node.property_doc(p),
            }
        })
        .collect()
}

fn node_classes(classes: &ClassDB) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = classes
        .names()
        .into_iter()
        .filter(|n| classes.instantiate_node(n).is_some())
        .collect();
    names.sort_unstable();
    names
}

fn group(classes: &ClassDB, class: &str) -> &'static str {
    classes.node_group(class).map_or("Game", |g| g.label())
}

/// `ember-editor classes`: one block per class.
pub fn classes_text(classes: &ClassDB) -> String {
    let mut out = String::new();
    for class in node_classes(classes) {
        let _ = writeln!(out, "{class} ({})", group(classes, class));
        for p in properties(classes, class) {
            let _ = write!(out, "  {}: {} = {}", p.name, p.kind, p.default);
            if !p.options.is_empty() {
                let _ = write!(out, "  [{}]", p.options.join(", "));
            }
            out.push('\n');
            if !p.doc.is_empty() {
                let _ = writeln!(out, "      {}", p.doc);
            }
        }
        for (signal, of, gets) in reference::SIGNALS {
            if *of == class {
                let _ = writeln!(out, "  signal {signal} → {gets}");
            }
        }
        for e in reference::ENTRIES {
            if e.scope == Scope::Class(class) {
                let _ = writeln!(out, "  method {}", e.signature);
            }
        }
    }
    for shader in shaders() {
        let _ = writeln!(out, "shader {}: {}", shader.name, shader.about);
        for p in shader.params {
            let _ = writeln!(out, "  {}: {} = {}", p.name, p.kind, p.default);
            let _ = writeln!(out, "      {}", p.tooltip);
        }
    }
    out
}

/// A built-in shader as `classes` lists it (v0.4 L2).
struct ShaderInfo {
    name: &'static str,
    /// Its opening comment.
    about: String,
    params: Vec<ParamInfo>,
}

struct ParamInfo {
    name: String,
    /// The GLSL type: `float`, `vec4`…
    kind: &'static str,
    /// As Luau writes it.
    default: String,
    description: String,
    range: Option<[f32; 2]>,
    /// The description, range and default, as the inspector shows them.
    tooltip: String,
}

fn shaders() -> Vec<ShaderInfo> {
    use ember_servers::shader::Builtin;
    Builtin::ALL
        .iter()
        .map(|b| ShaderInfo {
            name: b.name(),
            about: b
                .source()
                .lines()
                .map_while(|l| l.strip_prefix("//"))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" "),
            params: b
                .code()
                .params
                .iter()
                .map(|p| ParamInfo {
                    name: p.name.clone(),
                    kind: p.kind.glsl(),
                    default: reference::literal(&p.default),
                    description: p.doc.clone(),
                    range: p.range,
                    tooltip: p.tooltip(),
                })
                .collect(),
        })
        .collect()
}

/// `ember-editor classes --json`.
pub fn classes_json(classes: &ClassDB) -> String {
    let mut out = String::from("{\n  \"classes\": [");
    for (i, class) in node_classes(classes).into_iter().enumerate() {
        out += if i == 0 { "\n" } else { ",\n" };
        let _ = write!(
            out,
            "    {{\n      \"name\": {},\n      \"group\": {},\n      \"properties\": [",
            json(class),
            json(group(classes, class))
        );
        for (j, p) in properties(classes, class).into_iter().enumerate() {
            out += if j == 0 { "\n" } else { ",\n" };
            let _ = write!(
                out,
                "        {{ \"name\": {}, \"kind\": {}, \"default\": {}, \"description\": {}",
                json(p.name),
                json(p.kind),
                json(&p.default),
                json(p.doc)
            );
            if !p.options.is_empty() {
                let list: Vec<String> = p.options.iter().map(|o| json(o)).collect();
                let _ = write!(out, ", \"options\": [{}]", list.join(", "));
            }
            out += " }";
        }
        out += "\n      ],\n      \"signals\": [";
        let signals: Vec<String> = reference::SIGNALS
            .iter()
            .filter(|(_, of, _)| *of == class)
            .map(|(s, _, gets)| {
                format!(
                    "{{ \"name\": {}, \"handler_gets\": {} }}",
                    json(s),
                    json(gets)
                )
            })
            .collect();
        out += &signals.join(", ");
        out += "],\n      \"methods\": [";
        let methods: Vec<String> = reference::ENTRIES
            .iter()
            .filter(|e| e.scope == Scope::Class(class))
            .map(|e| {
                format!(
                    "{{ \"signature\": {}, \"doc\": {} }}",
                    json(e.signature),
                    json(e.doc)
                )
            })
            .collect();
        out += &methods.join(", ");
        out += "]\n    }";
    }
    out += "\n  ],\n  \"shaders\": [";
    for (i, shader) in shaders().into_iter().enumerate() {
        out += if i == 0 { "\n" } else { ",\n" };
        let _ = write!(
            out,
            "    {{\n      \"name\": {},\n      \"about\": {},\n      \"params\": [",
            json(shader.name),
            json(&shader.about)
        );
        for (j, p) in shader.params.iter().enumerate() {
            out += if j == 0 { "\n" } else { ",\n" };
            let _ = write!(
                out,
                "        {{ \"name\": {}, \"kind\": {}, \"default\": {}, \"description\": {}",
                json(&p.name),
                json(p.kind),
                json(&p.default),
                json(&p.description)
            );
            if let Some([lo, hi]) = p.range {
                let _ = write!(out, ", \"range\": [{lo}, {hi}]");
            }
            out += " }";
        }
        out += "\n      ]\n    }";
    }
    out += "\n  ]\n}\n";
    out
}

/// `s` as a JSON string.
pub fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
