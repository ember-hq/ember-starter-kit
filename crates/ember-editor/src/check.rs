//! `ember-editor check` (ADR-091): what is wrong in a project's files,
//! as `path:line: message`, before anything runs.
//!
//! Loading a scene only warns about a property a node does not take
//! and skips it; a missing picture shows as nothing. The check makes
//! them errors, with a near name when there is one:
//!
//! - `game.eproject`: its main scene and action file exist;
//! - every script compiles (its top level runs in the sandbox, as the
//!   inspector reads its exports); editor scripts, in `tools/`, are
//!   compiled only;
//! - no two scenes share a `uid` (a file copied outside the editor
//!   keeps it, and the two then cannot be placed in each other);
//! - every scene parses; each node's class is known, its parent comes
//!   before it, its script and instance exist; each property is one the
//!   class or the script exports, of a kind the node takes; each file a
//!   property names exists; each connection joins two nodes of the
//!   scene and, on a scripted target, a function the script defines;
//! - each `Tween` a scene sets up names a node of the scene in
//!   `target` (a path from the tween) and, in `property`, one the node
//!   has, of a kind a tween moves (a number, a Vec2, a colour), or a
//!   parameter of its material, `material_params/<name>`, of such a
//!   kind; a tween with its own script is left alone, as it may set
//!   them before it starts;
//! - every shader (`.eshader`, v0.4 L2) parses, with its parameters'
//!   ranges written as `[min, max]`, and a node's
//!   `material` names one built in or a file, its `material_params`
//!   ones the shader has, of their kind (a GPU's own compiler runs only
//!   when the game draws);
//! - every tile set (`.etileset`) parses, with no field its tiles or
//!   the set do not take (v0.4 L3b: a tile's `casts_shadow`);
//! - then the scene opens as the editor opens it (instance cycles…).
//!
//! A scene names files from the game folder, as the player reads them
//! (ADR-067). A folder below it with its own `uid_registry.ron` is one
//! the game's own editor opened as its scene folder (ADR-060): the
//! scenes in it name files from there, as that editor reads them; but
//! the project's main scene, which the player opens, from the game
//! folder.

use crate::scripting::nearest;
use ember_assets::project::{PROJECT_FILE, Project};
use ember_core::{ClassDB, Variant};
use ember_scene::ClassDbNodes;
use ember_script::LuaHost;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The file the editor keeps scene uids in, in its scene folder.
const REGISTRY_FILE: &str = "uid_registry.ron";

/// The extensions of files a property may name.
const FILE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "ttf", "otf", "wav", "ogg", "mp3", "esprites", "etileset", "escene",
    "luau", "ron", "eshader",
];

/// One thing found wrong.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    /// From the project folder.
    pub file: String,
    /// 1-based; 0 when the whole file is meant.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "{}: {}", self.file, self.message)
        } else {
            write!(f, "{}:{}: {}", self.file, self.line, self.message)
        }
    }
}

/// What the check went through, and what it found.
#[derive(Debug, Default)]
pub struct Report {
    pub scenes: usize,
    pub scripts: usize,
    pub problems: Vec<Problem>,
    /// What may explain the problems, printed once after them.
    pub notes: Vec<String>,
}

/// `ember-editor check <dir>`: prints the problems and a summary;
/// returns the exit code.
pub fn run(dir: &Path, classes: ClassDB) -> i32 {
    match check(dir, classes) {
        Err(e) => {
            eprintln!("ember-editor: {e}");
            2
        }
        Ok(report) => {
            for p in &report.problems {
                println!("{p}");
            }
            for note in &report.notes {
                println!("note: {note}");
            }
            let n = report.problems.len();
            if n == 0 {
                println!(
                    "ok: {} scenes and {} scripts, nothing wrong",
                    report.scenes, report.scripts
                );
                0
            } else {
                println!(
                    "{n} problem{} in {} scenes and {} scripts",
                    if n == 1 { "" } else { "s" },
                    report.scenes,
                    report.scripts
                );
                1
            }
        }
    }
}

/// Check the project folder `dir` with `classes` (the built-in library
/// is added).
pub fn check(dir: &Path, mut classes: ClassDB) -> Result<Report, String> {
    let dir = crate::project::project_dir(dir)
        .ok_or_else(|| format!("{}: not a game folder (no {PROJECT_FILE})", dir.display()))?;
    ember_scene::register_builtin(&mut classes);
    ember_ui::register_classes(&mut classes);
    let classes = Arc::new(classes);
    let root = dir.clone();
    let host = LuaHost::new(move |p| std::fs::read_to_string(root.join(p)).ok())
        .map_err(|e| e.to_string())?;
    let mut c = Checker {
        dir,
        classes,
        host,
        report: Report::default(),
        scene_roots: HashMap::new(),
        shaders: HashMap::new(),
        uids: HashMap::new(),
        roots: Vec::new(),
        unknown_classes: BTreeSet::new(),
        main_scene: None,
    };
    c.project();
    let (scenes, scripts, roots) = c.files();
    c.roots = roots;
    for s in &scripts {
        if s.ends_with(".eshader") {
            c.shader(s);
        } else if s.ends_with(".etileset") {
            c.tile_set(s);
        } else {
            c.script(s);
        }
    }
    for s in &scenes {
        c.scene(s);
    }
    c.report.scenes = scenes.len();
    c.report.scripts = scripts.iter().filter(|s| s.ends_with(".luau")).count();
    c.report.problems.sort();
    c.report.problems.dedup();
    c.rust_classes_note();
    Ok(c.report)
}

/// A scene file as the check reads it: the parts it looks at.
#[derive(Deserialize)]
struct SceneFile {
    #[serde(default)]
    uid: String,
    #[serde(default)]
    nodes: Vec<NodeEntry>,
    #[serde(default)]
    connections: Vec<Connection>,
}

#[derive(Deserialize)]
struct NodeEntry {
    name: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    parent: String,
    #[serde(default)]
    instance: String,
    #[serde(default)]
    script: String,
    #[serde(default)]
    properties: BTreeMap<String, Variant>,
}

#[derive(Deserialize)]
struct Connection {
    signal: String,
    from: String,
    to: String,
    method: String,
}

/// A node of the scene a tween may move: what check knows of it.
struct Known {
    /// Its entry in the scene's node list.
    index: usize,
    class: String,
    script: Option<String>,
    /// Its script's exports, when the script is read.
    exports: Option<BTreeMap<String, Variant>>,
    instance: bool,
}

/// A scene's nodes, as the tween check reads them.
struct SceneNodes<'a> {
    rel: &'a str,
    nodes: &'a [NodeEntry],
    lines: &'a NodeLines<'a>,
    /// Every node path of the scene.
    paths: &'a BTreeSet<String>,
    known: &'a HashMap<String, Known>,
    /// Paths of the instances: what is inside one is not in the file.
    instances: &'a [String],
}

/// A scene's root, as an instance of it shows: its class and script
/// (from the project folder).
#[derive(Clone, Default)]
struct RootInfo {
    class: String,
    script: Option<String>,
}

struct Checker {
    dir: PathBuf,
    classes: Arc<ClassDB>,
    host: LuaHost,
    report: Report,
    /// Scenes' roots, read once (instances of them).
    scene_roots: HashMap<String, Option<RootInfo>>,
    /// Shader files, read once: their parameters, `None` if broken.
    shaders: HashMap<String, Option<ember_servers::ShaderCode>>,
    /// Each scene uid seen, and the first scene that has it.
    uids: HashMap<String, String>,
    /// Scene folders with their own `uid_registry.ron`, from the
    /// project folder (ADR-060): the scenes in them name files from
    /// there.
    roots: Vec<String>,
    /// Classes scenes name that nobody registered.
    unknown_classes: BTreeSet<String>,
    /// The project's main scene, from the project folder.
    main_scene: Option<String>,
}

impl Checker {
    fn problem(&mut self, file: &str, line: usize, message: impl Into<String>) {
        self.report.problems.push(Problem {
            file: file.to_string(),
            line,
            message: message.into(),
        });
    }

    /// A game that is also a Rust crate may make node classes in its
    /// code: `ember-editor` alone does not know them, the game's own
    /// editor does (ADR-039).
    fn rust_classes_note(&mut self) {
        if self.unknown_classes.is_empty() || !self.dir.join("Cargo.toml").is_file() {
            return;
        }
        let names: Vec<String> = self
            .unknown_classes
            .iter()
            .map(|c| format!("`{c}`"))
            .collect();
        let manifest = std::fs::read_to_string(self.dir.join("Cargo.toml")).unwrap_or_default();
        let has_edit = self.dir.join(EDIT_EXAMPLE).is_file();
        let command = match edit_example(&manifest, has_edit) {
            Some((package, example)) => format!(
                "cargo run -p {package} --example {example} -- check {}",
                self.dir.display()
            ),
            None => "cargo run -p <game> --example <its edit example> -- check <game folder>"
                .to_string(),
        };
        self.report.notes.push(format!(
            "{} {} not built in, and this game folder is a Rust crate: if its code \
             makes {}, run check from the game's own editor, which knows its classes: \
             `{command}`",
            names.join(", "),
            if names.len() == 1 { "is" } else { "are" },
            if names.len() == 1 { "it" } else { "them" },
        ));
    }

    fn exists(&self, rel: &str) -> bool {
        crate::files::check_rel(rel).is_ok() && self.dir.join(rel).is_file()
    }

    /// The folder the scene at `rel` names files from, from the project
    /// folder: the deepest scene folder with its own registry that holds
    /// it, else the project folder (`""`). The main scene is the
    /// player's, which reads it from the project folder.
    fn root_for(&self, rel: &str) -> String {
        if self.main_scene.as_deref() == Some(rel) {
            return String::new();
        }
        self.roots
            .iter()
            .filter(|r| {
                rel.strip_prefix(r.as_str())
                    .is_some_and(|p| p.starts_with('/'))
            })
            .max_by_key(|r| r.len())
            .cloned()
            .unwrap_or_default()
    }

    /// Every scene, and every other file read on its own (scripts,
    /// shaders, tile sets), from the project folder, sorted, and the
    /// folders below it with their own `uid_registry.ron`. Hidden
    /// folders, `target` and the game's `export/` are skipped.
    fn files(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        fn walk(
            dir: &Path,
            prefix: &str,
            scenes: &mut Vec<String>,
            scripts: &mut Vec<String>,
            roots: &mut Vec<String>,
        ) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            if !prefix.is_empty() && dir.join(REGISTRY_FILE).is_file() {
                roots.push(prefix.to_string());
            }
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let rel = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                let path = entry.path();
                if path.is_dir() {
                    if !skipped_dir(prefix, &name) {
                        walk(&path, &rel, scenes, scripts, roots);
                    }
                } else if name.ends_with(".escene") {
                    scenes.push(rel);
                } else if [".luau", ".eshader", ".etileset"]
                    .iter()
                    .any(|e| name.ends_with(e))
                {
                    scripts.push(rel);
                }
            }
        }
        let (mut scenes, mut scripts, mut roots) = (Vec::new(), Vec::new(), Vec::new());
        walk(&self.dir, "", &mut scenes, &mut scripts, &mut roots);
        scenes.sort();
        scripts.sort();
        roots.sort();
        (scenes, scripts, roots)
    }

    fn project(&mut self) {
        let text = match std::fs::read_to_string(self.dir.join(PROJECT_FILE)) {
            Ok(t) => t,
            Err(e) => return self.problem(PROJECT_FILE, 0, e.to_string()),
        };
        let project = match Project::from_ron(&text) {
            Ok(p) => p,
            Err(e) => return self.problem(PROJECT_FILE, 0, e.to_string()),
        };
        self.main_scene = Some(project.main_scene.clone());
        if !self.exists(&project.main_scene) {
            let line = line_of(&text, "main_scene");
            self.problem(
                PROJECT_FILE,
                line,
                format!("no main scene `{}`", project.main_scene),
            );
        }
        if let Some(actions) = &project.actions
            && !self.exists(actions)
        {
            let line = line_of(&text, "actions");
            self.problem(PROJECT_FILE, line, format!("no action file `{actions}`"));
        }
    }

    fn script(&mut self, path: &str) {
        // Editor scripts (ADR-091) live in `tools/`, which exports leave
        // out; they need `editor`, so they are compiled, not run.
        if path.starts_with("tools/") {
            let source = std::fs::read_to_string(self.dir.join(path)).unwrap_or_default();
            if let Err(e) = ember_script::editor::compile(path, &source) {
                let (line, message) = split_located(path, &e.message);
                self.problem(path, line, message);
            }
            return;
        }
        if let Err(e) = self.host.describe(path) {
            // `path:line: message` already, from the VM.
            let (line, message) = split_located(path, &e);
            self.problem(path, line, message);
        }
    }

    /// A shader file parses (its parameters and `fragment`).
    fn shader(&mut self, path: &str) -> Option<ember_servers::ShaderCode> {
        if let Some(known) = self.shaders.get(path) {
            return known.clone();
        }
        let code = match std::fs::read_to_string(self.dir.join(path)) {
            Ok(text) => match ember_servers::ShaderCode::parse(path, &text) {
                Ok(code) => {
                    for w in &code.warnings {
                        let line = w.line.map_or(0, |l| l as usize);
                        self.problem(path, line, w.message.clone());
                    }
                    Some(code)
                }
                Err(e) => {
                    let line = e.line.map_or(0, |l| l as usize);
                    self.problem(path, line, e.message);
                    None
                }
            },
            Err(e) => {
                self.problem(path, 0, e.to_string());
                None
            }
        };
        self.shaders.insert(path.to_string(), code.clone());
        code
    }

    /// A tile set parses, and names only fields the set and its tiles
    /// take: a mistyped `casts_shadow` would be dropped without a word
    /// when the game loads it.
    fn tile_set(&mut self, path: &str) {
        let text = match std::fs::read_to_string(self.dir.join(path)) {
            Ok(t) => t,
            Err(e) => return self.problem(path, 0, e.to_string()),
        };
        let value = match ron::from_str::<ron::Value>(&text) {
            Ok(v) => v,
            Err(e) => {
                let line = e.position.line;
                return self.problem(path, line, format!("does not parse: {}", e.code));
            }
        };
        let before = self.report.problems.len();
        let mut unknown = |what: &str, key: &str, known: &[&str], at: usize| {
            let near = nearest(key, known.iter().copied())
                .map(|c| format!(" (did you mean `{c}`?)"))
                .unwrap_or_default();
            self.report.problems.push(Problem {
                file: path.to_string(),
                line: at,
                message: format!("{what} has no field `{key}`{near}"),
            });
        };
        for key in keys(&value) {
            if !ember_scene::TILE_SET_FIELDS.contains(&key.as_str()) {
                let at = line_of(&text, &format!("{key}:"));
                unknown("a tile set", &key, ember_scene::TILE_SET_FIELDS, at);
            }
        }
        let tiles = match &value {
            ron::Value::Map(m) => m
                .iter()
                .find(|(k, _)| **k == ron::Value::String("tiles".into()))
                .map(|(_, v)| v),
            _ => None,
        };
        if let Some(ron::Value::Seq(tiles)) = tiles {
            for tile in tiles {
                for key in keys(tile) {
                    if !ember_scene::TILE_FIELDS.contains(&key.as_str()) {
                        let at = line_of(&text, &format!("{key}:"));
                        unknown("a tile", &key, ember_scene::TILE_FIELDS, at);
                    }
                }
            }
        }
        if self.report.problems.len() == before
            && let Err(e) = ember_scene::TileSet::from_ron(&text)
        {
            let message = match e {
                ember_scene::SceneError::Parse(m) => m,
                e => e.to_string(),
            };
            self.problem(path, 0, message);
        }
    }

    /// A node's `material` and its `material_params` (v0.4 L2).
    fn material(&mut self, rel: &str, n: &NodeEntry, lines: &NodeLines, i: usize) {
        let root = self.root_for(rel);
        use ember_scene::MaterialName;
        let Some(Variant::String(name)) = n.properties.get("material") else {
            return;
        };
        let at = lines.key(i, "material").unwrap_or(lines.node(i));
        let code = match MaterialName::of(name) {
            MaterialName::None => return,
            MaterialName::Builtin(b) => b.code().clone(),
            // A missing file is told with the other files.
            MaterialName::File(path) if !self.exists(&join(&root, path)) => return,
            MaterialName::File(path) => match self.shader(&join(&root, path)) {
                Some(code) => code,
                None => return,
            },
            MaterialName::Unknown => {
                let near = nearest(name, ember_servers::Builtin::NAMES.iter().copied())
                    .map(|c| format!(" (did you mean `{c}`?)"))
                    .unwrap_or_default();
                return self.problem(
                    rel,
                    at,
                    format!(
                        "`{}`: no material called `{name}`: one built in ({}) or a `.eshader` file{near}",
                        n.name,
                        ember_servers::Builtin::NAMES.join(", ")
                    ),
                );
            }
        };
        let Some(Variant::Map(params)) = n.properties.get("material_params") else {
            return;
        };
        let at = lines.key(i, "material_params").unwrap_or(at);
        for (key, value) in params {
            if let Err(e) = code.check(key, value) {
                self.problem(rel, at, format!("`{}`: {e}", n.name));
            }
        }
    }

    /// A `Tween`'s `target` and `property`, as the scene sets them: the
    /// node is there, has the property, and a tween can move it. What
    /// the scene leaves out (a script may set it) is not checked, nor
    /// a node inside an instance or above the scene.
    fn tween(&mut self, s: &SceneNodes, i: usize, path: &str) {
        let n = &s.nodes[i];
        let set = |key: &str| match n.properties.get(key) {
            Some(Variant::String(v)) if !v.trim().is_empty() => Some(v.trim().to_string()),
            _ => None,
        };
        let (target, property) = (set("target"), set("property"));
        if target.is_none() && property.is_none() {
            return;
        }
        let line = s.lines.node(i);
        let target_named = target.is_some();
        let target = target.unwrap_or_else(|| "..".to_string());
        // Above the scene: its parent where it is placed, unknown here.
        let Some(to) = resolve(path, &target) else {
            return;
        };
        if inside_instance(s.instances, &to) {
            return;
        }
        if !s.paths.contains(&to) {
            let at = s.lines.key(i, "target").unwrap_or(line);
            let near = near_path(path, &target, s.paths)
                .map(|p| format!(" (did you mean `{p}`?)"))
                .unwrap_or_default();
            let from = if target_named {
                ""
            } else {
                " (its default target)"
            };
            return self.problem(
                s.rel,
                at,
                format!(
                    "`{}` (Tween): no node at `{target}`{from}; the path starts at the tween, \
                     `..` is its parent{near}",
                    n.name
                ),
            );
        }
        let Some(property) = property else {
            return;
        };
        // A node whose class is unknown: told above.
        let Some(k) = s.known.get(&to) else {
            return;
        };
        let at = s.lines.key(i, "property").unwrap_or(line);
        let name = &s.nodes[k.index].name;
        let class = &k.class;
        let Some(mut node) = self.classes.instantiate_node(class) else {
            return;
        };
        let message = if let Some(param) = ember_scene::material::param_of_path(&property) {
            self.tween_param(s, k, param)
        } else if let Some(value) = node.get_property(&property) {
            match tween_sample(&value) {
                // A property that holds any value: it may take one.
                None if value == Variant::Nil => None,
                None => Some(format!(
                    "`{name}` ({class})'s `{property}` is {}; {TWEEN_KINDS}",
                    a_kind(&value)
                )),
                Some(sample) if !node.set_property(&property, &sample) => Some(format!(
                    "`{name}` ({class})'s `{property}` is {}, and a tween writes numbers \
                     with a fraction, which it does not take",
                    a_kind(&value)
                )),
                Some(_) => None,
            }
        } else if let Some(script) = &k.script {
            // Unknown when the script itself is broken: told there.
            k.exports.as_ref().and_then(|ex| match ex.get(&property) {
                Some(Variant::Nil) => None,
                Some(value) if tween_sample(value).is_none() => Some(format!(
                    "`{name}`'s `{property}` (exported by {}) is {}; {TWEEN_KINDS}",
                    as_named(&self.root_for(s.rel), script),
                    a_kind(value)
                )),
                Some(_) => None,
                None => {
                    let mut names: Vec<&str> = node.property_list().to_vec();
                    names.extend(ex.keys().map(String::as_str));
                    let near = nearest(&property, names)
                        .map(|c| format!(" (did you mean `{c}`?)"))
                        .unwrap_or_default();
                    Some(format!(
                        "`{name}` ({class}) has no property `{property}`, and {} exports \
                         none{near}",
                        as_named(&self.root_for(s.rel), script)
                    ))
                }
            })
        } else {
            let near = nearest(&property, node.property_list().iter().copied())
                .map(|c| format!(" (did you mean `{c}`?)"))
                .unwrap_or_default();
            Some(format!(
                "`{name}` ({class}) has no property `{property}`{near}"
            ))
        };
        if let Some(m) = message {
            self.problem(
                s.rel,
                at,
                format!("`{}` (Tween) moves `{property}`: {m}", n.name),
            );
        }
    }

    /// What is wrong with a tween moving the parameter `param` of the
    /// material of `k`, if anything.
    fn tween_param(&mut self, s: &SceneNodes, k: &Known, param: &str) -> Option<String> {
        use ember_scene::MaterialName;
        use ember_servers::shader::ParamKind;
        let entry = &s.nodes[k.index];
        let (name, class) = (&entry.name, &k.class);
        let node = self.classes.instantiate_node(class)?;
        if node.material().is_none() {
            return Some(format!("`{name}` ({class}) takes no material"));
        }
        let material = match entry.properties.get("material") {
            Some(Variant::String(m)) => m.as_str(),
            _ => "",
        };
        let root = self.root_for(s.rel);
        let code = match MaterialName::of(material) {
            // Its scene or its script may give it one.
            MaterialName::None if k.instance || k.script.is_some() => return None,
            MaterialName::None => {
                return Some(format!(
                    "`{name}` has no material: give it one in `material`"
                ));
            }
            MaterialName::Builtin(b) => b.code().clone(),
            // A missing or broken file, or a mistaken name: told with
            // the material.
            MaterialName::File(path) if !self.exists(&join(&root, path)) => return None,
            MaterialName::File(path) => self.shader(&join(&root, path))?,
            MaterialName::Unknown => return None,
        };
        let Some(p) = code.param(param) else {
            let near = nearest(param, code.params.iter().map(|p| p.name.as_str()))
                .map(|c| format!(" (did you mean `{c}`?)"))
                .unwrap_or_default();
            return Some(format!(
                "{} has no parameter `{param}` (it has: {}){near}",
                code.label,
                code.param_names()
            ));
        };
        match p.kind {
            ParamKind::Int | ParamKind::Bool => Some(format!(
                "{}'s `{param}` is {}; a tween moves a float, a vec2 or a colour (vec3, vec4)",
                code.label,
                p.kind.glsl()
            )),
            _ => None,
        }
    }

    /// The root of the scene at `rel`, `None` if it cannot be read.
    fn root_of(&mut self, rel: &str) -> Option<RootInfo> {
        if let Some(known) = self.scene_roots.get(rel) {
            return known.clone();
        }
        // A placeholder first: a scene that instances itself ends here.
        self.scene_roots.insert(rel.to_string(), None);
        let info = std::fs::read_to_string(self.dir.join(rel))
            .ok()
            .and_then(|t| ron::from_str::<SceneFile>(&t).ok())
            .and_then(|f| f.nodes.into_iter().next())
            .and_then(|root| {
                let from = self.root_for(rel);
                let script = (!root.script.is_empty()).then(|| join(&from, &root.script));
                if root.class.is_empty() && !root.instance.is_empty() {
                    let inner = self.root_of(&join(&from, &root.instance))?;
                    Some(RootInfo {
                        class: inner.class,
                        script: script.or(inner.script),
                    })
                } else {
                    Some(RootInfo {
                        class: root.class,
                        script,
                    })
                }
            });
        self.scene_roots.insert(rel.to_string(), info.clone());
        info
    }

    fn scene(&mut self, rel: &str) {
        let text = match std::fs::read_to_string(self.dir.join(rel)) {
            Ok(t) => t,
            Err(e) => return self.problem(rel, 0, e.to_string()),
        };
        let file = match ron::from_str::<SceneFile>(&text) {
            Ok(f) => f,
            Err(e) => {
                let line = e.position.line;
                return self.problem(rel, line, format!("does not parse: {}", e.code));
            }
        };
        if let Some(first) = self.uids.get(&file.uid) {
            let message = format!(
                "uid `{}` is also `{first}`'s: a copied scene keeps its uid; give this \
                 one a new one, such as `{}`",
                file.uid,
                crate::files::scene_uid(rel)
            );
            self.problem(rel, line_of(&text, "uid:"), message);
        } else if !file.uid.is_empty() {
            self.uids.insert(file.uid.clone(), rel.to_string());
        }
        let before = self.report.problems.len();
        let lines = NodeLines::new(&text);
        // Where the scene's paths start, and its folder (ADR-060).
        let root = self.root_for(rel);
        let root_dir = self.dir.join(&root);
        // Paths of the nodes seen so far, and their scripts.
        let mut paths: BTreeSet<String> = BTreeSet::new();
        let mut scripts: HashMap<String, Option<String>> = HashMap::new();
        let mut instances: Vec<String> = Vec::new();
        let mut known: HashMap<String, Known> = HashMap::new();
        let mut tweens: Vec<(usize, String)> = Vec::new();
        // An instanced scene that is wrong itself: it cannot open either.
        let mut broken_instance = false;
        for (i, n) in file.nodes.iter().enumerate() {
            let line = lines.node(i);
            let path = if i == 0 {
                ".".to_string()
            } else if n.parent.is_empty() || n.parent == "." {
                n.name.clone()
            } else {
                format!("{}/{}", n.parent, n.name)
            };
            if i > 0 {
                let parent = if n.parent.is_empty() { "." } else { &n.parent };
                if !paths.contains(parent) {
                    self.problem(
                        rel,
                        line,
                        format!("`{}`: no node `{parent}` above it to be its parent", n.name),
                    );
                }
            }
            // The class and script the entry's properties go to.
            let (class, script) = if !n.instance.is_empty() {
                instances.push(path.clone());
                let instance = join(&root, &n.instance);
                if !self.exists(&instance) {
                    let near = nearest_file(&root_dir, &n.instance)
                        .map(|f| format!(" (did you mean `{f}`?)"))
                        .unwrap_or_default();
                    self.problem(
                        rel,
                        line,
                        format!(
                            "`{}` instances `{}`, which is not there{near}",
                            n.name, n.instance
                        ),
                    );
                    paths.insert(path);
                    continue;
                }
                let inner = self.root_of(&instance).unwrap_or_default();
                let script = if n.script.is_empty() {
                    inner.script
                } else {
                    Some(join(&root, &n.script))
                };
                (inner.class, script)
            } else {
                (
                    n.class.clone(),
                    (!n.script.is_empty()).then(|| join(&root, &n.script)),
                )
            };
            let Some(node) = self.classes.instantiate_node(&class) else {
                // An instance's class is its scene's: told there.
                broken_instance |= !n.instance.is_empty();
                if n.instance.is_empty() {
                    if !class.is_empty() {
                        self.unknown_classes.insert(class.clone());
                    }
                    let names = self.classes.names();
                    let near = nearest(&class, names.iter().copied())
                        .map(|c| format!(" (did you mean `{c}`?)"))
                        .unwrap_or_default();
                    self.problem(
                        rel,
                        line,
                        format!("`{}`: no node class `{class}`{near}", n.name),
                    );
                }
                paths.insert(path);
                continue;
            };
            let mut exports: Option<BTreeMap<String, Variant>> = None;
            if let Some(s) = &script {
                if !self.exists(s) {
                    let named = as_named(&root, s);
                    let near = nearest_file(&root_dir, named)
                        .map(|f| format!(" (did you mean `{f}`?)"))
                        .unwrap_or_default();
                    self.problem(
                        rel,
                        line,
                        format!("`{}`: no script `{named}`{near}", n.name),
                    );
                } else if let Ok(info) = self.host.describe(s) {
                    exports = Some(info.exports);
                }
            }
            for (key, value) in &n.properties {
                let at = lines.key(i, key).unwrap_or(line);
                if let Some(default) = node.get_property(key) {
                    let mut fresh = self.classes.instantiate_node(&class).expect("built above");
                    if !fresh.set_property(key, value) {
                        let options = match node.property_hint(key) {
                            ember_scene::PropertyHint::Enum(o) => {
                                format!(": one of {}", o.join(", "))
                            }
                            ember_scene::PropertyHint::None => {
                                format!(": it takes {}", ember_script::reference::kind(&default))
                            }
                        };
                        self.problem(
                            rel,
                            at,
                            format!(
                                "`{}` ({class}) refuses `{key}` = {}{options}",
                                n.name,
                                ember_script::reference::literal(value)
                            ),
                        );
                    }
                } else if script.is_some() {
                    // Unknown when the script itself is broken: reported there.
                    if let Some(ex) = &exports
                        && !ex.contains_key(key)
                    {
                        let mut names: Vec<&str> = node.property_list().to_vec();
                        names.extend(ex.keys().map(String::as_str));
                        let near = nearest(key, names)
                            .map(|c| format!(" (did you mean `{c}`?)"))
                            .unwrap_or_default();
                        self.problem(
                            rel,
                            at,
                            format!(
                                "`{}`: {class} has no property `{key}`, and {} exports none{near}",
                                n.name,
                                as_named(&root, script.as_deref().unwrap_or_default())
                            ),
                        );
                    }
                } else {
                    let near = nearest(key, node.property_list().iter().copied())
                        .map(|c| format!(" (did you mean `{c}`?)"))
                        .unwrap_or_default();
                    self.problem(
                        rel,
                        at,
                        format!("`{}`: {class} has no property `{key}`{near}", n.name),
                    );
                }
                if let Variant::String(s) = value
                    && names_a_file(s)
                    && !self.exists(&join(&root, s))
                {
                    let near = nearest_file(&root_dir, s)
                        .map(|f| format!(" (did you mean `{f}`?)"))
                        .unwrap_or_default();
                    self.problem(
                        rel,
                        at,
                        format!(
                            "`{}`: `{key}` names `{s}`, which is not there{near}",
                            n.name
                        ),
                    );
                }
            }
            self.material(rel, n, &lines, i);
            if class == "Tween" && n.instance.is_empty() && script.is_none() {
                tweens.push((i, path.clone()));
            }
            known.insert(
                path.clone(),
                Known {
                    index: i,
                    class,
                    script: script.clone(),
                    exports,
                    instance: !n.instance.is_empty(),
                },
            );
            scripts.insert(path.clone(), script);
            paths.insert(path);
        }
        let nodes = SceneNodes {
            rel,
            nodes: &file.nodes,
            lines: &lines,
            paths: &paths,
            known: &known,
            instances: &instances,
        };
        for (i, path) in &tweens {
            self.tween(&nodes, *i, path);
        }
        // Inside an instance: its own scene is checked on its own.
        let inside = |p: &str| inside_instance(&instances, p);
        for c in &file.connections {
            let line = lines.connection(&c.signal, &c.method).unwrap_or(0);
            for end in [&c.from, &c.to] {
                let end = if end.is_empty() { "." } else { end.as_str() };
                if !paths.contains(end) && !inside(end) {
                    self.problem(
                        rel,
                        line,
                        format!("connection `{}`: no node `{end}`", c.signal),
                    );
                }
            }
            let to = if c.to.is_empty() { "." } else { c.to.as_str() };
            if let Some(Some(script)) = scripts.get(to)
                && let Ok(info) = self.host.describe(script)
                && !info.functions.contains(&c.method)
            {
                let near = nearest(&c.method, info.functions.iter().map(String::as_str))
                    .map(|m| format!(" (did you mean `{m}`?)"))
                    .unwrap_or_default();
                self.problem(
                    rel,
                    line,
                    format!(
                        "connection `{}`: {script} has no function `{}`{near}",
                        c.signal, c.method
                    ),
                );
            }
        }
        // Then as the editor opens it, if nothing was found so far.
        if self.report.problems.len() == before && !broken_instance {
            // The check only reads: a new uid stays in memory.
            let assets = match ember_assets::AssetServer::new(&root_dir) {
                Ok(a) => a.read_only(),
                Err(e) => return self.problem(rel, 0, e.to_string()),
            };
            if let Err(e) =
                crate::Document::open_with(self.dir.join(rel), self.classes.clone(), assets)
            {
                self.problem(rel, 0, format!("does not open: {e}"));
            }
        }
    }
}

/// What kinds of value a tween moves, for its problems.
const TWEEN_KINDS: &str = "a tween moves a number, a Vec2 or a colour";

/// The value a tween would write to a property that holds `v`, `None`
/// if it cannot move it: it writes an integer as a number.
fn tween_sample(v: &Variant) -> Option<Variant> {
    match v {
        Variant::Float(_) | Variant::Vec2(_) | Variant::Color(_) => Some(v.clone()),
        Variant::Int(i) => Some(Variant::Float(*i as f64)),
        _ => None,
    }
}

/// A game crate's editor, from its folder (ADR-039).
const EDIT_EXAMPLE: &str = "examples/edit.rs";

/// The package and the example that run a game crate's editor, from its
/// `Cargo.toml`: the example entry whose path is [`EDIT_EXAMPLE`], else
/// `edit`, the name cargo gives that file, when `has_edit`. `None` when
/// the manifest names no package or the game has no editor example.
fn edit_example(manifest: &str, has_edit: bool) -> Option<(String, String)> {
    #[derive(PartialEq)]
    enum Section {
        Package,
        Example,
        Other,
    }
    let mut section = Section::Other;
    let mut package = None;
    let mut examples: Vec<(Option<String>, Option<String>)> = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = match line {
                "[package]" => Section::Package,
                "[[example]]" => {
                    examples.push((None, None));
                    Section::Example
                }
                _ => Section::Other,
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(value) = value
            .trim()
            .strip_prefix('"')
            .and_then(|v| v.split('"').next())
        else {
            continue;
        };
        match (&section, key.trim()) {
            (Section::Package, "name") => package = Some(value.to_string()),
            (Section::Example, "name") => {
                if let Some(e) = examples.last_mut() {
                    e.0 = Some(value.to_string());
                }
            }
            (Section::Example, "path") => {
                if let Some(e) = examples.last_mut() {
                    e.1 = Some(value.to_string());
                }
            }
            _ => {}
        }
    }
    let named = examples
        .into_iter()
        .find(|(_, path)| path.as_deref() == Some(EDIT_EXAMPLE))
        .and_then(|(name, _)| name);
    let example = named.or_else(|| has_edit.then(|| "edit".to_string()))?;
    Some((package?, example))
}

/// `v`'s kind, as a problem names it: "a bool".
fn a_kind(v: &Variant) -> &'static str {
    match v {
        Variant::Nil => "empty",
        Variant::Bool(_) => "a bool",
        Variant::Int(_) => "an integer",
        Variant::Float(_) => "a number",
        Variant::String(_) => "a string",
        Variant::Vec2(_) => "a Vec2",
        Variant::Color(_) => "a colour",
        Variant::Array(_) => "a list",
        Variant::Map(_) => "a map",
        Variant::ObjectRef(_) => "a scene reference",
        _ => "a value of another kind",
    }
}

/// Whether the node path `p` is inside one of the instances at
/// `instances`: its own scene holds it.
fn inside_instance(instances: &[String], p: &str) -> bool {
    instances.iter().any(|i| {
        p.strip_prefix(i.as_str())
            .is_some_and(|r| r.starts_with('/'))
    })
}

/// The scene path `target` names from the node at `from` (`"."` the
/// root), as the tree finds it: `..` the parent, `A/B` children by
/// name. `None` when it goes above the scene's root.
fn resolve(from: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = parts(from);
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    })
}

/// A scene path's names: none for the root.
fn parts(path: &str) -> Vec<&str> {
    path.split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect()
}

/// The scene path `to` as a path from the node at `from`.
fn relative(from: &str, to: &str) -> String {
    let (from, to) = (parts(from), parts(to));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out: Vec<&str> = vec![".."; from.len() - common];
    out.extend(&to[common..]);
    if out.is_empty() {
        ".".to_string()
    } else {
        out.join("/")
    }
}

/// A path from the node at `from` to a node of the scene, near
/// `target`, which names none: the node `target` names from the root
/// (a path written from the wrong node), else a path a slip away,
/// else the node of the same or a near name.
fn near_path(from: &str, target: &str, paths: &BTreeSet<String>) -> Option<String> {
    let from_root = resolve(".", target).filter(|p| p != "." && paths.contains(p));
    if let Some(p) = from_root {
        return Some(relative(from, &p));
    }
    let options: Vec<String> = paths
        .iter()
        .filter(|p| p.as_str() != from)
        .map(|p| relative(from, p))
        .collect();
    if let Some(near) = nearest(target, options.iter().map(String::as_str)) {
        return Some(near.to_string());
    }
    let last = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let names: Vec<String> = paths
        .iter()
        .filter(|p| p.as_str() != "." && p.as_str() != from)
        .map(|p| last(p))
        .collect();
    let near = nearest(&last(target), names.iter().map(String::as_str))?;
    let p = paths.iter().find(|p| last(p) == near)?;
    Some(relative(from, p))
}

/// The field names of a RON struct read as a value.
fn keys(v: &ron::Value) -> Vec<String> {
    match v {
        ron::Value::Map(m) => m
            .keys()
            .filter_map(|k| match k {
                ron::Value::String(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a property's text names a file of the project: a path
/// ending in the extension of a file a node loads.
pub fn names_a_file(s: &str) -> bool {
    !s.contains(char::is_whitespace)
        && s.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty() && FILE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
        })
}

/// A folder `check` does not read: build output, and the game's
/// `export/` folder, which holds copies of its scenes (File > Export).
fn skipped_dir(prefix: &str, name: &str) -> bool {
    name == "target" || (prefix.is_empty() && name == "export")
}

/// The project file nearest to `rel`, a path that is not there, among
/// those of its extension (any a property may name, if it has none):
/// one a slip away (`art/bnoe.png` → `art/bone.png`), else one of the
/// same name in another folder, else one whose name is a slip away.
/// Hidden folders, `target` and the game's `export/` are skipped.
pub fn nearest_file(dir: &Path, rel: &str) -> Option<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || skipped_dir(prefix, &name) {
                continue;
            }
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let path = entry.path();
            if path.is_dir() {
                walk(&path, &rel, out);
            } else {
                out.push(rel);
            }
        }
    }
    let ext = |p: &str| {
        let name = p.rsplit('/').next().unwrap_or(p);
        name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())
    };
    let wanted = ext(rel).filter(|e| FILE_EXTENSIONS.contains(&e.as_str()));
    let mut files = Vec::new();
    walk(dir, "", &mut files);
    files.retain(|f| match (&wanted, ext(f)) {
        (Some(w), Some(e)) => *w == e,
        (None, Some(e)) => FILE_EXTENSIONS.contains(&e.as_str()),
        (_, None) => false,
    });
    files.sort();
    if let Some(near) = nearest(rel, files.iter().map(String::as_str)) {
        return Some(near.to_string());
    }
    let name_of = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let name = name_of(rel);
    if let Some(same) = files
        .iter()
        .find(|f| name_of(f).eq_ignore_ascii_case(&name))
    {
        return Some(same.clone());
    }
    let names: Vec<String> = files.iter().map(|f| name_of(f)).collect();
    let near = nearest(&name, names.iter().map(String::as_str))?;
    files.iter().find(|f| name_of(f) == near).cloned()
}

/// `path`, named from the folder `root` (from the project folder; `""`
/// is the project folder), from the project folder.
fn join(root: &str, path: &str) -> String {
    if root.is_empty() {
        path.to_string()
    } else {
        format!("{root}/{path}")
    }
}

/// `path`, from the project folder, as a scene named from `root` names
/// it: [`join`] undone.
fn as_named<'a>(root: &str, path: &'a str) -> &'a str {
    match path.strip_prefix(root) {
        Some(rest) if !root.is_empty() && rest.starts_with('/') => &rest[1..],
        _ => path,
    }
}

/// The first line holding `word`, 1-based (0 if none).
fn line_of(text: &str, word: &str) -> usize {
    text.lines()
        .position(|l| l.contains(word))
        .map_or(0, |i| i + 1)
}

/// `path:line: message` from the VM, as a line and the message.
fn split_located(path: &str, e: &str) -> (usize, String) {
    let rest = e.strip_prefix(path).and_then(|r| r.strip_prefix(':'));
    if let Some(rest) = rest
        && let Some((line, message)) = rest.split_once(':')
        && let Ok(line) = line.trim().parse()
    {
        return (line, message.trim().to_string());
    }
    (0, e.to_string())
}

/// Where each node entry and connection starts in a scene's text, as
/// the editor writes it: one `name:` line per node, properties as
/// `"key":` lines below it.
struct NodeLines<'a> {
    lines: Vec<&'a str>,
    /// 0-based line of each node's `name:`.
    starts: Vec<usize>,
}

impl<'a> NodeLines<'a> {
    fn new(text: &'a str) -> Self {
        let lines: Vec<&str> = text.lines().collect();
        let starts = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.trim_start().starts_with("name:"))
            .map(|(i, _)| i)
            .collect();
        Self { lines, starts }
    }

    /// The node's line, 1-based (0 if not found).
    fn node(&self, i: usize) -> usize {
        self.starts.get(i).map_or(0, |l| l + 1)
    }

    /// The line of the node's `"key":`.
    fn key(&self, i: usize, key: &str) -> Option<usize> {
        let from = *self.starts.get(i)?;
        let to = self.starts.get(i + 1).copied().unwrap_or(self.lines.len());
        let needle = format!("\"{key}\":");
        (from..to)
            .find(|&l| self.lines[l].trim_start().starts_with(&needle))
            .map(|l| l + 1)
    }

    /// The line of a connection with `signal` and `method`.
    fn connection(&self, signal: &str, method: &str) -> Option<usize> {
        let s = format!("\"{signal}\"");
        let m = format!("\"{method}\"");
        let at = self.lines.iter().position(|l| l.contains("connections:"))?;
        (at..self.lines.len())
            .find(|&l| {
                let window = self.lines[l..(l + 6).min(self.lines.len())].join(" ");
                self.lines[l].contains(&s) && window.contains(&m)
            })
            .map(|l| l + 1)
    }
}
