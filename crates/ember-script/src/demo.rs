//! The `demo` table (v0.4): a script that plays the editor's own UI, so
//! a tour of the engine replays the same way every time
//! (`docs/guides/demos.md`).
//!
//! The script runs as a coroutine. Each `demo.*` call yields to the
//! editor, which acts it out over real frames (a pointer glides, a
//! field fills one character at a time) and resumes the script with the
//! result. Only this crate may use `mlua`, so the editor sees plain
//! data: [`DemoCall`] out, [`Reply`] in.
//!
//! The sandbox is a game script's: `math`, `string`, `table`, `vector`
//! and `print`; no `os`, `io`, `require`, no `coroutine` (the yield the
//! `demo` table needs is kept out of the script's reach) and no
//! `editor` table: a demo changes the game only through the UI.
//!
//! [`shell_commands`] reads the commands a script types in the Shell
//! from its text, before it runs: each `demo.shell` must be given a
//! plain string, so the editor can list them all and ask first.

use crate::ScriptError;
use mlua::thread::ThreadStatus;
use mlua::{Lua, LuaOptions, MultiValue, StdLib, Table, Thread, Value};
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long a script may run between two `demo` calls.
pub const STEP_LIMIT: Duration = Duration::from_secs(10);

/// The `demo` table's functions: name, signature, what it does
/// (`docs/guides/demos.md`); checked against the table the script gets.
pub const ENTRIES: &[(&str, &str, &str)] = &[
    (
        "say",
        "demo.say(text, seconds?)",
        "Shows a caption, and the next steps play under it. It stays until the next `say`, which waits until this one has been read (0.4 s a word and 1.5 s, at least 2.5 s); `demo.say()` hides it. With `seconds`, also waits that long first.",
    ),
    (
        "wait",
        "demo.wait(seconds)",
        "Waits, the editor running as usual.",
    ),
    (
        "speed",
        "demo.speed(factor)",
        "Plays faster (2) or slower (0.5) from here on. The viewer's + and − keys multiply it.",
    ),
    (
        "timeout",
        "demo.timeout(seconds)",
        "How long a step waits for its target to show before the demo stops with an error (default 3).",
    ),
    (
        "click",
        "demo.click(target, mods?)",
        "Glides the pointer to `target` and clicks it. `mods` holds keys down meanwhile: `\"cmd\"`, `\"shift\"`, `\"alt\"`, joined with `+`.",
    ),
    (
        "double_click",
        "demo.double_click(target, mods?)",
        "As `click`, twice quickly.",
    ),
    (
        "right_click",
        "demo.right_click(target, mods?)",
        "As `click`, with the right button.",
    ),
    (
        "hover",
        "demo.hover(target, seconds?)",
        "Glides the pointer to `target` and rests there `seconds` (default 1.2: a tooltip shows).",
    ),
    (
        "drag",
        "demo.drag(from, to, mods?)",
        "Presses on `from`, moves to `to` and lets go. `to` is a target, or `{ dx = 80, dy = 0 }` from where the drag started: drag a value's label to scrub it, a dock's edge to resize it.",
    ),
    (
        "scroll",
        "demo.scroll(target, notches)",
        "Turns the wheel over `target`: positive scrolls down, negative up.",
    ),
    (
        "type",
        "demo.type(text)",
        "Types `text` into the focused field, one character at a time; `\\n` presses Enter, `\\t` Tab and `\\b` Backspace, as a person would (a code field indents new lines itself). Never into the Shell: that is `demo.shell`.",
    ),
    (
        "key",
        "demo.key(chord, seconds?)",
        "Presses a key or a shortcut: `\"enter\"`, `\"escape\"`, `\"tab\"`, `\"cmd+s\"`, `\"shift+f5\"`. `cmd` is Cmd on macOS and Ctrl elsewhere. Shown on screen as a key chip. With `seconds`, holds it down that long: a player walks in the game.",
    ),
    (
        "shell",
        "demo.shell(command)",
        "Types `command` and Enter in the Shell, which must have the keys (click it first). `command` must be a plain string written in the script: before the demo starts the editor lists every one and asks; if the viewer declines, these steps are skipped.",
    ),
    (
        "find",
        "demo.find(target) -> found?",
        "Where `target` is now, or nil: `{ text, kind, x, y, w, h, within?, count }` (`count`: how many matched). Does not wait.",
    ),
    (
        "wait_for",
        "demo.wait_for(target, seconds?)",
        "Waits until `target` shows (default 5 s), else stops the demo with an error.",
    ),
    (
        "wait_gone",
        "demo.wait_gone(target, seconds?)",
        "Waits until `target` no longer shows (default 5 s): a dialog closed, a list emptied.",
    ),
    (
        "dump",
        "demo.dump(within?)",
        "Prints every target on screen, or inside `within`: its text or tooltip, its kind and where it is. For writing a demo.",
    ),
];

/// What a target table may hold.
pub const TARGET_KEYS: &[&str] = &[
    "text", "tooltip", "tab", "row", "node", "field", "within", "in", "index", "exact", "dx", "dy",
    "fx", "fy",
];

/// What names the control a target points at.
#[derive(Debug, Clone, PartialEq)]
pub enum Name {
    /// A plain string: a visible text or a tooltip.
    Any(String),
    Text(String),
    Tooltip(String),
    /// A tab of a dock or a dialog, by its title.
    Tab(String),
    /// A property row, by its label: the label itself, or with
    /// [`Target::field`] a field of the row.
    Row(String),
    /// A node of the open scene, as the scene view shows it: its name,
    /// or names joined with `/` (`Firefly/Glow`). The point is its move
    /// gizmo's square while it is selected (drag it to move the node),
    /// else its origin; `fx`/`fy` pick a point of the box it covers.
    Node(String),
    /// No name: a point of the [`Target::within`] region.
    Region,
}

/// A control, named by what a person sees (`docs/guides/demos.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub name: Name,
    /// Only inside this region: a part of the editor (`"right dock"`,
    /// `"dialog"`) or the area holding a text (`"Inspector"`).
    pub within: Option<String>,
    /// With [`Name::Row`]: the row's n-th field, from 1, left to right.
    pub field: Option<usize>,
    /// The n-th match, from 1, in reading order, when several match.
    pub index: Option<usize>,
    /// Only exact matches (no case or prefix leeway).
    pub exact: bool,
    /// Moved this far from the point found, in window points.
    pub offset: (f32, f32),
    /// Where in the match (or region) to point: 0 is the left or top
    /// edge, 1 the other, 0.5 the middle (the default).
    pub fraction: Option<(f32, f32)>,
}

impl Target {
    pub fn named(name: Name) -> Self {
        Self {
            name,
            within: None,
            field: None,
            index: None,
            exact: false,
            offset: (0.0, 0.0),
            fraction: None,
        }
    }
}

impl fmt::Display for Target {
    /// As a script writes it: `"Add Node"`, `{ row = "Position", field = 2 }`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        match &self.name {
            Name::Any(s) => {
                let plain = self.within.is_none()
                    && self.field.is_none()
                    && self.index.is_none()
                    && !self.exact
                    && self.offset == (0.0, 0.0)
                    && self.fraction.is_none();
                if plain {
                    return write!(f, "{s:?}");
                }
                parts.push(format!("text = {s:?}"));
            }
            Name::Text(s) => parts.push(format!("text = {s:?}")),
            Name::Tooltip(s) => parts.push(format!("tooltip = {s:?}")),
            Name::Tab(s) => parts.push(format!("tab = {s:?}")),
            Name::Row(s) => parts.push(format!("row = {s:?}")),
            Name::Node(s) => parts.push(format!("node = {s:?}")),
            Name::Region => {}
        }
        if let Some(n) = self.field {
            parts.push(format!("field = {n}"));
        }
        if let Some(w) = &self.within {
            parts.push(format!("within = {w:?}"));
        }
        if let Some(n) = self.index {
            parts.push(format!("index = {n}"));
        }
        if self.exact {
            parts.push("exact = true".into());
        }
        if self.offset.0 != 0.0 {
            parts.push(format!("dx = {}", self.offset.0));
        }
        if self.offset.1 != 0.0 {
            parts.push(format!("dy = {}", self.offset.1));
        }
        if let Some((x, y)) = self.fraction {
            parts.push(format!("fx = {x}, fy = {y}"));
        }
        write!(f, "{{ {} }}", parts.join(", "))
    }
}

/// Where a drag ends.
#[derive(Debug, Clone, PartialEq)]
pub enum Point {
    Target(Target),
    /// This far from where it started.
    By(f32, f32),
}

/// The mouse button of a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

/// What a `demo.*` call asks the editor to do.
#[derive(Debug, Clone, PartialEq)]
pub enum DemoCall {
    /// `None`: hide the caption. `seconds`: also wait that long.
    Say {
        text: Option<String>,
        seconds: Option<f64>,
    },
    Wait(f64),
    Speed(f64),
    Timeout(f64),
    Click {
        target: Target,
        button: Button,
        count: u8,
        mods: Option<String>,
    },
    Hover {
        target: Target,
        seconds: Option<f64>,
    },
    Drag {
        from: Target,
        to: Point,
        mods: Option<String>,
    },
    Scroll {
        target: Target,
        notches: f64,
    },
    Type(String),
    /// A key or chord; `hold`: kept down that many seconds (a player
    /// moved in the game).
    Key {
        chord: String,
        hold: Option<f64>,
    },
    Shell(String),
    Find(Target),
    WaitFor {
        target: Target,
        seconds: Option<f64>,
        /// Wait until it no longer shows.
        gone: bool,
    },
    Dump(Option<String>),
}

/// A target as `demo.find` returns it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub text: String,
    /// `"text"` or `"tooltip"`.
    pub kind: String,
    /// `x, y, w, h` in window points.
    pub rect: (f32, f32, f32, f32),
    pub within: Option<String>,
    /// How many matched (the first is returned).
    pub count: usize,
}

/// What the editor answers a call with.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Done; the call returns nothing.
    Done,
    /// `demo.find`'s answer.
    Found(Option<Found>),
    /// The call failed: raised at the script's line.
    Error(String),
}

/// What the script does next (one a step: its size does not matter).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Call(DemoCall),
    /// It returned: the demo is over.
    Done,
}

/// The `demo` table, written in Luau over a yield the script cannot
/// reach. `error(…, 3)` blames the script's line (Luau makes no tail
/// calls, so the levels hold).
const PRELUDE: &str = r#"
local yield, names = ...
local demo = {}
local function call(name, ...)
    local ok, result = yield(name, ...)
    if not ok then
        error(result, 3)
    end
    return result
end
for _, name in names do
    demo[name] = function(...)
        local result = call(name, ...)
        return result
    end
end
return demo
"#;

/// A demo script, paused between two `demo` calls.
pub struct DemoScript {
    lua: Lua,
    thread: Thread,
    printed: Rc<RefCell<Vec<String>>>,
    deadline: Rc<Cell<Instant>>,
    /// The first resume runs the script from its top.
    started: bool,
    shell: Vec<String>,
}

impl DemoScript {
    /// Compile `source` (named `path` in errors) with the `demo` table;
    /// nothing runs yet. Fails on a syntax error, and on a `demo.shell`
    /// not given a plain string ([`shell_commands`]).
    pub fn new(path: &str, source: &str) -> crate::Result<Self> {
        let shell = shell_commands(path, source).map_err(|message| ScriptError { message })?;
        let libs =
            StdLib::MATH | StdLib::STRING | StdLib::TABLE | StdLib::VECTOR | StdLib::COROUTINE;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        let g = lua.globals();
        let coroutine: Table = g.get("coroutine")?;
        let yield_fn: mlua::Function = coroutine.get("yield")?;
        // The script gets no coroutines (it could yield past `demo`),
        // no file `require` and no code loading.
        for name in ["coroutine", "require", "loadstring", "getfenv", "setfenv"] {
            g.raw_set(name, mlua::Nil)?;
        }
        let names: Vec<&str> = ENTRIES.iter().map(|e| e.0).collect();
        let demo: Table = lua
            .load(PRELUDE)
            .set_name("=demo")
            .call((yield_fn, names))?;
        g.set("demo", demo)?;
        let printed = Rc::new(RefCell::new(Vec::new()));
        let sink = printed.clone();
        g.set(
            "print",
            lua.create_function(move |lua, args: mlua::Variadic<Value>| {
                let tostring: mlua::Function = lua.globals().get("tostring")?;
                let mut parts = Vec::with_capacity(args.len());
                for v in args {
                    parts.push(tostring.call::<String>(v)?);
                }
                sink.borrow_mut().push(parts.join("\t"));
                Ok(())
            })?,
        )?;
        g.set(
            "vec2",
            lua.create_function(|_, (x, y): (f32, f32)| Ok(mlua::Vector::new(x, y, 0.0)))?,
        )?;
        lua.sandbox(true)?;
        let deadline = Rc::new(Cell::new(Instant::now() + STEP_LIMIT));
        let until = deadline.clone();
        lua.set_interrupt(move |lua| {
            if Instant::now() >= until.get() {
                return Err(crate::node::located(
                    lua,
                    format!(
                        "ran for more than {} s between two demo calls (a loop that never ends?)",
                        STEP_LIMIT.as_secs()
                    ),
                ));
            }
            Ok(mlua::VmState::Continue)
        });
        let main = lua
            .load(source)
            .set_name(format!("@{path}"))
            .into_function()?;
        let thread = lua.create_thread(main)?;
        Ok(Self {
            lua,
            thread,
            printed,
            deadline,
            started: false,
            shell,
        })
    }

    /// The commands the script types in the Shell, in the order written
    /// ([`shell_commands`]).
    pub fn shell_commands(&self) -> &[String] {
        &self.shell
    }

    /// Lines `print` wrote since the last call.
    pub fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed.borrow_mut())
    }

    /// Run the script until its next `demo` call, answering the last one
    /// with `reply` (ignored on the first run). An error names the
    /// script's file and line.
    pub fn resume(&mut self, reply: Reply) -> crate::Result<Step> {
        if self.thread.status() != ThreadStatus::Resumable {
            return Ok(Step::Done);
        }
        self.deadline.set(Instant::now() + STEP_LIMIT);
        let values: MultiValue = if !self.started {
            self.started = true;
            self.thread.resume(())?
        } else {
            match reply {
                Reply::Done => self.thread.resume((true, Value::Nil))?,
                Reply::Found(found) => {
                    let value = match found {
                        Some(f) => Value::Table(found_table(&self.lua, &f)?),
                        None => Value::Nil,
                    };
                    self.thread.resume((true, value))?
                }
                Reply::Error(message) => self.thread.resume((false, message))?,
            }
        };
        if self.thread.status() != ThreadStatus::Resumable {
            return Ok(Step::Done);
        }
        let mut values = values.into_iter();
        let name = match values.next() {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => {
                return Err(ScriptError {
                    message: "a demo script may not yield on its own".into(),
                });
            }
        };
        let args: Vec<Value> = values.collect();
        match parse_call(&name, &args) {
            Ok(call) => Ok(Step::Call(call)),
            // A bad argument is raised at the call's line.
            Err(message) => self.resume(Reply::Error(format!("demo.{name}: {message}"))),
        }
    }
}

fn found_table(lua: &Lua, f: &Found) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("text", f.text.as_str())?;
    t.set("kind", f.kind.as_str())?;
    t.set("x", f.rect.0)?;
    t.set("y", f.rect.1)?;
    t.set("w", f.rect.2)?;
    t.set("h", f.rect.3)?;
    t.set("within", f.within.as_deref())?;
    t.set("count", f.count)?;
    Ok(t)
}

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Nil)
}

fn number(v: &Value, what: &str) -> Result<f64, String> {
    match v {
        Value::Integer(i) => Ok(*i as f64),
        Value::Number(n) if n.is_finite() => Ok(*n),
        other => Err(format!("{what} must be a number, not {}", type_name(other))),
    }
}

fn opt_number(v: &Value, what: &str) -> Result<Option<f64>, String> {
    match v {
        Value::Nil => Ok(None),
        v => number(v, what).map(Some),
    }
}

fn string(v: &Value, what: &str) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(s.to_string_lossy()),
        other => Err(format!("{what} must be a string, not {}", type_name(other))),
    }
}

fn opt_string(v: &Value, what: &str) -> Result<Option<String>, String> {
    match v {
        Value::Nil => Ok(None),
        v => string(v, what).map(Some),
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Nil => "nil",
        Value::Boolean(_) => "a boolean",
        Value::Integer(_) | Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Table(_) => "a table",
        Value::Function(_) => "a function",
        _ => "another kind of value",
    }
}

fn parse_call(name: &str, args: &[Value]) -> Result<DemoCall, String> {
    let click = |button, count| -> Result<DemoCall, String> {
        Ok(DemoCall::Click {
            target: target(arg(args, 0))?,
            button,
            count,
            mods: opt_string(arg(args, 1), "mods")?,
        })
    };
    Ok(match name {
        "say" => DemoCall::Say {
            text: opt_string(arg(args, 0), "the text")?.filter(|t| !t.is_empty()),
            seconds: non_negative(opt_number(arg(args, 1), "seconds")?)?,
        },
        "wait" => {
            DemoCall::Wait(non_negative(Some(number(arg(args, 0), "seconds")?))?.unwrap_or(0.0))
        }
        "speed" => {
            let x = number(arg(args, 0), "the factor")?;
            if !(0.1..=10.0).contains(&x) {
                return Err(format!("{x}: the factor goes from 0.1 to 10"));
            }
            DemoCall::Speed(x)
        }
        "timeout" => {
            let s = number(arg(args, 0), "seconds")?;
            if !(0.0..=120.0).contains(&s) {
                return Err(format!("{s}: from 0 to 120 seconds"));
            }
            DemoCall::Timeout(s)
        }
        "click" => click(Button::Left, 1)?,
        "double_click" => click(Button::Left, 2)?,
        "right_click" => click(Button::Right, 1)?,
        "hover" => DemoCall::Hover {
            target: target(arg(args, 0))?,
            seconds: non_negative(opt_number(arg(args, 1), "seconds")?)?,
        },
        "drag" => DemoCall::Drag {
            from: target(arg(args, 0))?,
            to: point(arg(args, 1))?,
            mods: opt_string(arg(args, 2), "mods")?,
        },
        "scroll" => DemoCall::Scroll {
            target: target(arg(args, 0))?,
            notches: number(arg(args, 1), "notches")?,
        },
        "type" => DemoCall::Type(string(arg(args, 0), "the text")?),
        "key" => DemoCall::Key {
            chord: string(arg(args, 0), "the key")?,
            hold: match non_negative(opt_number(arg(args, 1), "seconds")?)? {
                Some(s) if s > 60.0 => {
                    return Err(format!("{s}: a key is held 60 seconds at most"));
                }
                other => other,
            },
        },
        "shell" => DemoCall::Shell(string(arg(args, 0), "the command")?),
        "find" => DemoCall::Find(target(arg(args, 0))?),
        "wait_for" | "wait_gone" => DemoCall::WaitFor {
            target: target(arg(args, 0))?,
            seconds: non_negative(opt_number(arg(args, 1), "seconds")?)?,
            gone: name == "wait_gone",
        },
        "dump" => DemoCall::Dump(opt_string(arg(args, 0), "within")?),
        other => return Err(format!("no such call ({other})")),
    })
}

fn non_negative(x: Option<f64>) -> Result<Option<f64>, String> {
    match x {
        Some(s) if s < 0.0 => Err(format!("{s}: seconds may not be negative")),
        other => Ok(other),
    }
}

/// A target from a script's value: a string, or a table of
/// [`TARGET_KEYS`].
pub fn target(v: &Value) -> Result<Target, String> {
    match v {
        Value::String(s) => {
            let s = s.to_string_lossy();
            if s.trim().is_empty() {
                return Err("an empty target names nothing".into());
            }
            Ok(Target::named(Name::Any(s)))
        }
        Value::Table(t) => target_table(t),
        Value::Nil => Err(
            "a target is missing: a text (\"Add Node\") or a table ({ tooltip = \"Play\" })".into(),
        ),
        other => Err(format!(
            "a target is a string or a table, not {}",
            type_name(other)
        )),
    }
}

fn target_table(t: &Table) -> Result<Target, String> {
    let mut keys: Vec<(String, Value)> = Vec::new();
    for pair in t.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        let Value::String(k) = k else {
            return Err(format!(
                "a target's keys are names ({}), not {}",
                TARGET_KEYS.join(", "),
                type_name(&k)
            ));
        };
        let k = k.to_string_lossy();
        if !TARGET_KEYS.contains(&k.as_str()) {
            return Err(format!(
                "a target has no key `{k}`; it takes {}",
                TARGET_KEYS.join(", ")
            ));
        }
        keys.push((k, v));
    }
    let get = |k: &str| keys.iter().find(|(key, _)| key == k).map(|(_, v)| v);
    let text = |k: &str| get(k).map(|v| string(v, k)).transpose();
    let mut names = Vec::new();
    if let Some(s) = text("text")? {
        names.push(Name::Text(s));
    }
    if let Some(s) = text("tooltip")? {
        names.push(Name::Tooltip(s));
    }
    if let Some(s) = text("tab")? {
        names.push(Name::Tab(s));
    }
    if let Some(s) = text("row")? {
        names.push(Name::Row(s));
    }
    if let Some(s) = text("node")? {
        names.push(Name::Node(s));
    }
    if names.len() > 1 {
        return Err("a target takes one of text, tooltip, tab, row and node".into());
    }
    let within = match (text("within")?, text("in")?) {
        (Some(_), Some(_)) => return Err("give `within` once (`in` is the same)".into()),
        (a, b) => a.or(b),
    };
    let name = match names.pop() {
        Some(n) => n,
        None if within.is_some() => Name::Region,
        None => {
            return Err(
                "a target table needs text, tooltip, tab, row or node (or within, for a point of a region)"
                    .into(),
            );
        }
    };
    let count = |k: &str| -> Result<Option<usize>, String> {
        match get(k) {
            None => Ok(None),
            Some(v) => {
                let n = number(v, k)?;
                if n < 1.0 || n.fract() != 0.0 {
                    return Err(format!("`{k}` counts from 1 ({n})"));
                }
                Ok(Some(n as usize))
            }
        }
    };
    let field = count("field")?;
    if field.is_some() && !matches!(name, Name::Row(_)) {
        return Err("`field` goes with `row`: { row = \"Position\", field = 1 }".into());
    }
    let float = |k: &str| get(k).map(|v| number(v, k).map(|n| n as f32)).transpose();
    let fraction = match (float("fx")?, float("fy")?) {
        (None, None) => None,
        (x, y) => Some((x.unwrap_or(0.5), y.unwrap_or(0.5))),
    };
    let exact = match get("exact") {
        None => false,
        Some(Value::Boolean(b)) => *b,
        Some(other) => {
            return Err(format!(
                "`exact` is true or false, not {}",
                type_name(other)
            ));
        }
    };
    Ok(Target {
        name,
        within,
        field,
        index: count("index")?,
        exact,
        offset: (float("dx")?.unwrap_or(0.0), float("dy")?.unwrap_or(0.0)),
        fraction,
    })
}

/// Where a drag goes: a target, or `{ dx, dy }` alone.
fn point(v: &Value) -> Result<Point, String> {
    if let Value::Table(t) = v {
        let mut only_offset = true;
        let mut any = false;
        for pair in t.pairs::<Value, Value>() {
            let (k, _) = pair.map_err(|e| e.to_string())?;
            any = true;
            if !matches!(&k, Value::String(s) if s == "dx" || s == "dy") {
                only_offset = false;
            }
        }
        if any && only_offset {
            let dx = t.get::<Option<f32>>("dx").map_err(|e| e.to_string())?;
            let dy = t.get::<Option<f32>>("dy").map_err(|e| e.to_string())?;
            return Ok(Point::By(dx.unwrap_or(0.0), dy.unwrap_or(0.0)));
        }
    }
    target(v).map(Point::Target)
}

/// The commands `source` types in the Shell: the argument of each
/// `demo.shell(…)`, which must be one plain string (`"ls -la"`,
/// `'make'`, or a long bracket string) so it can be read without running the
/// script. Any other use of `demo.shell` (a variable, a joined string,
/// `local s = demo.shell`) is an error naming its line. Comments and
/// strings are skipped, so a `demo.shell` inside them is not counted.
pub fn shell_commands(path: &str, source: &str) -> Result<Vec<String>, String> {
    let tokens = lex(source).map_err(|(line, m)| format!("{path}:{line}: {m}"))?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let is = |j: usize, t: &Tok| tokens.get(j).is_some_and(|(_, x)| x == t);
        if is(i, &Tok::Name("demo".into()))
            && is(i + 1, &Tok::Punct('.'))
            && is(i + 2, &Tok::Name("shell".into()))
        {
            let line = tokens[i].0;
            let bad = || {
                format!(
                    "{path}:{line}: demo.shell takes one command written as a plain string \
                     (demo.shell(\"ls\")), so the editor can show it before the demo starts"
                )
            };
            match (tokens.get(i + 3), tokens.get(i + 4), tokens.get(i + 5)) {
                (
                    Some((_, Tok::Punct('('))),
                    Some((_, Tok::Str(s))),
                    Some((_, Tok::Punct(')'))),
                ) => {
                    if s.trim().is_empty() {
                        return Err(format!("{path}:{line}: demo.shell is given no command"));
                    }
                    out.push(s.clone());
                    i += 6;
                    continue;
                }
                // `demo.shell "ls"`: Luau's call with one string.
                (Some((_, Tok::Str(s))), _, _) => {
                    out.push(s.clone());
                    i += 4;
                    continue;
                }
                _ => return Err(bad()),
            }
        }
        i += 1;
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Str(String),
    /// A string we do not read (interpolated, or with an escape we keep
    /// out): never a shell command.
    OtherStr,
    Punct(char),
}

/// Just enough of Luau's lexer to find `demo.shell("…")`: names, strings
/// (decoded), comments skipped, every other character a `Punct`.
fn lex(source: &str) -> Result<Vec<(usize, Tok)>, (usize, String)> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    // `[[`, `[=[`…: the closing bracket, or None.
    let long_open = |i: usize| -> Option<(usize, usize)> {
        if chars.get(i) != Some(&'[') {
            return None;
        }
        let mut j = i + 1;
        while chars.get(j) == Some(&'=') {
            j += 1;
        }
        (chars.get(j) == Some(&'[')).then_some((j - i - 1, j + 1))
    };
    let long_close = |from: usize, level: usize, line: &mut usize| -> Option<(String, usize)> {
        let mut j = from;
        let mut text = String::new();
        while j < chars.len() {
            if chars[j] == ']' {
                let mut k = j + 1;
                let mut n = 0;
                while chars.get(k) == Some(&'=') {
                    k += 1;
                    n += 1;
                }
                if n == level && chars.get(k) == Some(&']') {
                    return Some((text, k + 1));
                }
            }
            if chars[j] == '\n' {
                *line += 1;
            }
            text.push(chars[j]);
            j += 1;
        }
        None
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\n' => {
                line += 1;
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            '-' if chars.get(i + 1) == Some(&'-') => {
                if let Some((level, start)) = long_open(i + 2) {
                    let at = line;
                    let (_, end) = long_close(start, level, &mut line)
                        .ok_or((at, "a comment is not closed".to_string()))?;
                    i = end;
                } else {
                    while i < chars.len() && chars[i] != '\n' {
                        i += 1;
                    }
                }
            }
            '[' if long_open(i).is_some() => {
                let (level, start) = long_open(i).unwrap_or((0, i + 2));
                let at = line;
                let (text, end) = long_close(start, level, &mut line)
                    .ok_or((at, "a string is not closed".to_string()))?;
                // Luau drops a first newline right after the opening.
                let text = text.strip_prefix('\n').unwrap_or(&text).to_string();
                out.push((at, Tok::Str(text)));
                i = end;
            }
            '"' | '\'' | '`' => {
                let at = line;
                let mut j = i + 1;
                let mut text = String::new();
                let mut plain = c != '`';
                loop {
                    let Some(&d) = chars.get(j) else {
                        return Err((at, "a string is not closed".into()));
                    };
                    if d == c {
                        j += 1;
                        break;
                    }
                    if d == '\n' {
                        return Err((at, "a string is not closed".into()));
                    }
                    if d == '\\' {
                        let e = chars.get(j + 1).copied().unwrap_or(' ');
                        match e {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            '\\' => text.push('\\'),
                            '"' => text.push('"'),
                            '\'' => text.push('\''),
                            '\n' => {
                                line += 1;
                                text.push('\n');
                            }
                            _ => plain = false,
                        }
                        j += 2;
                        continue;
                    }
                    text.push(d);
                    j += 1;
                }
                out.push((at, if plain { Tok::Str(text) } else { Tok::OtherStr }));
                i = j;
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut j = i;
                let mut name = String::new();
                while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                    name.push(chars[j]);
                    j += 1;
                }
                out.push((line, Tok::Name(name)));
                i = j;
            }
            c => {
                out.push((line, Tok::Punct(c)));
                i += 1;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(source: &str, replies: &mut dyn FnMut(&DemoCall) -> Reply) -> Vec<DemoCall> {
        let mut script = DemoScript::new("t.luau", source).unwrap();
        let mut calls = Vec::new();
        let mut reply = Reply::Done;
        loop {
            match script.resume(reply).unwrap() {
                Step::Done => return calls,
                Step::Call(c) => {
                    reply = replies(&c);
                    calls.push(c);
                }
            }
        }
    }

    #[test]
    fn calls_come_out_in_order_with_their_targets() {
        let calls = steps(
            r#"
            demo.say("Hello")
            demo.click("Add Node")
            demo.click({ row = "Position", field = 2, within = "Inspector" })
            demo.drag({ row = "Position" }, { dx = 60 })
            demo.key("cmd+s")
            "#,
            &mut |_| Reply::Done,
        );
        assert_eq!(calls.len(), 5);
        assert_eq!(
            calls[1],
            DemoCall::Click {
                target: Target::named(Name::Any("Add Node".into())),
                button: Button::Left,
                count: 1,
                mods: None
            }
        );
        let DemoCall::Click { target, .. } = &calls[2] else {
            panic!("{:?}", calls[2]);
        };
        assert_eq!(target.name, Name::Row("Position".into()));
        assert_eq!(target.field, Some(2));
        assert_eq!(target.within.as_deref(), Some("Inspector"));
        assert_eq!(
            target.to_string(),
            r#"{ row = "Position", field = 2, within = "Inspector" }"#
        );
        assert!(matches!(
            &calls[3],
            DemoCall::Drag {
                to: Point::By(60.0, 0.0),
                ..
            }
        ));
    }

    #[test]
    fn an_error_reply_is_raised_at_the_scripts_line() {
        let mut script =
            DemoScript::new("first.luau", "demo.wait(0)\n\ndemo.click('Nope')\n").unwrap();
        assert!(matches!(
            script.resume(Reply::Done).unwrap(),
            Step::Call(DemoCall::Wait(_))
        ));
        assert!(matches!(
            script.resume(Reply::Done).unwrap(),
            Step::Call(DemoCall::Click { .. })
        ));
        let e = script
            .resume(Reply::Error("no control shows \"Nope\"".into()))
            .unwrap_err();
        assert_eq!(e.message, "first.luau:3: no control shows \"Nope\"");
    }

    #[test]
    fn a_bad_argument_names_the_line() {
        let mut script = DemoScript::new("t.luau", "demo.click({ txt = 'Play' })").unwrap();
        let e = script.resume(Reply::Done).unwrap_err();
        assert!(
            e.message
                .starts_with("t.luau:1: demo.click: a target has no key `txt`"),
            "{}",
            e.message
        );
    }

    #[test]
    fn find_returns_a_table_or_nil() {
        let mut script = DemoScript::new(
            "t.luau",
            "local f = demo.find('Play')\nprint(f.text, f.count)\nprint(demo.find('X'))",
        )
        .unwrap();
        let found = Found {
            text: "Play".into(),
            kind: "tooltip".into(),
            rect: (1.0, 2.0, 3.0, 4.0),
            within: None,
            count: 2,
        };
        assert!(matches!(
            script.resume(Reply::Done).unwrap(),
            Step::Call(DemoCall::Find(_))
        ));
        assert!(matches!(
            script.resume(Reply::Found(Some(found))).unwrap(),
            Step::Call(DemoCall::Find(_))
        ));
        assert_eq!(script.resume(Reply::Found(None)).unwrap(), Step::Done);
        assert_eq!(script.take_printed(), ["Play\t2", "nil"]);
    }

    #[test]
    fn the_sandbox_has_no_coroutines_files_or_editor() {
        for source in [
            "coroutine.yield('click', 'x')",
            "os.exit()",
            "io.open('x')",
            "require('x')",
            "editor.save()",
            "loadstring('x')",
        ] {
            let mut script = DemoScript::new("t.luau", source).unwrap();
            assert!(script.resume(Reply::Done).is_err(), "{source}");
        }
    }

    #[test]
    fn the_table_has_every_entry() {
        let mut script =
            DemoScript::new("t.luau", "local n = 0 for k in demo do n += 1 end print(n)").unwrap();
        assert_eq!(script.resume(Reply::Done).unwrap(), Step::Done);
        assert_eq!(script.take_printed(), [ENTRIES.len().to_string()]);
    }

    #[test]
    fn shell_commands_are_read_from_the_text() {
        let source = r#"
            -- demo.shell("not this: a comment")
            local s = "demo.shell('nor this')"
            demo.shell("ls -la")
            demo.shell 'make demo'
            demo.shell([[cargo --version]])
        "#;
        assert_eq!(
            shell_commands("t.luau", source).unwrap(),
            ["ls -la", "make demo", "cargo --version"]
        );
        for bad in [
            "demo.shell(cmd)",
            "demo.shell('a' .. b)",
            "local s = demo.shell",
            "demo.shell(`ls {x}`)",
            "demo.shell('\\x41')",
        ] {
            let e = shell_commands("t.luau", bad).unwrap_err();
            assert!(e.starts_with("t.luau:1: demo.shell"), "{bad}: {e}");
        }
        assert!(DemoScript::new("t.luau", "demo.shell(x)").is_err());
    }

    #[test]
    fn a_script_loops_over_calls() {
        let calls = steps("for i = 1, 3 do demo.wait(0) end", &mut |_| Reply::Done);
        assert_eq!(calls.len(), 3);
    }
}
