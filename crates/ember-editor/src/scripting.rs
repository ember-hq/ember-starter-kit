//! Editor scripts (ADR-091): a project folder and its open scene,
//! reached from Luau's `editor` table through
//! [`ember_script::editor::SceneEditor`].
//!
//! [`Workspace`] is what `ember-editor run` edits; the console (D2) and
//! the bridge (D6) will put the window's own document behind the same
//! trait.

use crate::{Document, EditorError};
use ember_assets::AssetServer;
use ember_core::{ClassDB, Variant};
use ember_scene::{ClassDbNodes, NodeId, PropertyHint};
use ember_script::LuaHost;
use ember_script::editor::{NodeInfo, SceneEditor};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A project folder with at most one scene open.
pub struct Workspace {
    dir: PathBuf,
    classes: Arc<ClassDB>,
    doc: Option<Document>,
    /// The open scene, from the project folder.
    scene: Option<String>,
    /// Reads scripts for their exports (never runs them on a node).
    scripts: LuaHost,
    /// The open step: the document it began on and its undo mark.
    step: Option<(u64, usize)>,
    /// Counts opened documents, so a step that opened another one does
    /// not group the new one's history.
    generation: u64,
}

impl Workspace {
    /// The project folder `dir` (it holds `game.eproject`), with
    /// `classes` and the built-in library.
    pub fn new(dir: impl AsRef<Path>, mut classes: ClassDB) -> Result<Self, EditorError> {
        let dir = crate::project::project_dir(dir.as_ref()).ok_or_else(|| {
            EditorError::Io(format!(
                "{}: not a game folder (no game.eproject)",
                dir.as_ref().display()
            ))
        })?;
        ember_scene::register_builtin(&mut classes);
        ember_ui::register_classes(&mut classes);
        Self::with_classes(dir, Arc::new(classes))
    }

    /// The project folder `dir` with `classes` as they are (the open
    /// editor's, built-in ones included): the console's workspace (D2).
    pub fn with_classes(dir: impl AsRef<Path>, classes: Arc<ClassDB>) -> Result<Self, EditorError> {
        let dir = crate::project::project_dir(dir.as_ref()).ok_or_else(|| {
            EditorError::Io(format!(
                "{}: not a game folder (no game.eproject)",
                dir.as_ref().display()
            ))
        })?;
        let root = dir.clone();
        let scripts = LuaHost::new(move |p| std::fs::read_to_string(root.join(p)).ok())
            .map_err(|e| EditorError::Io(e.to_string()))?;
        Ok(Self {
            dir,
            classes,
            doc: None,
            scene: None,
            scripts,
            step: None,
            generation: 0,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn document(&self) -> Option<&Document> {
        self.doc.as_ref()
    }

    /// Edit `doc`, open as `scene` (from the project folder): the
    /// window's own document, lent to the console for one line (D2).
    pub fn adopt(&mut self, doc: Document, scene: Option<String>) {
        self.doc = Some(doc);
        self.scene = scene;
        self.generation += 1;
    }

    /// Give the document back, with the scene it is (`editor.open` or
    /// `editor.new` may have changed it).
    pub fn take_document(&mut self) -> Option<(Document, Option<String>)> {
        let doc = self.doc.take()?;
        Some((doc, self.scene.take()))
    }

    /// Counts the documents opened or adopted: a call that opened
    /// another scene changes it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The open scene, when it has unsaved changes.
    pub fn unsaved(&self) -> Option<&str> {
        self.doc
            .as_ref()
            .filter(|d| d.is_dirty())
            .and(self.scene.as_deref())
    }

    fn doc(&self) -> Result<&Document, String> {
        self.doc
            .as_ref()
            .ok_or_else(|| "no scene is open: editor.open(scene) first".to_string())
    }

    fn doc_mut(&mut self) -> Result<&mut Document, String> {
        self.doc
            .as_mut()
            .ok_or_else(|| "no scene is open: editor.open(scene) first".to_string())
    }

    /// A file path from the project folder, checked to stay inside it.
    fn file(&self, rel: &str) -> Result<PathBuf, String> {
        crate::files::check_rel(rel).map_err(|e| format!("`{rel}`: {e}"))?;
        Ok(self.dir.join(rel))
    }

    fn load(&mut self, rel: &str, path: &Path) -> Result<(), String> {
        let assets = AssetServer::new(&self.dir).map_err(|e| e.to_string())?;
        let doc = Document::open_with(path, self.classes.clone(), assets)
            .map_err(|e| format!("{rel}: {e}"))?;
        self.doc = Some(doc);
        self.scene = Some(rel.to_string());
        self.generation += 1;
        Ok(())
    }

    /// The node at `path` (`.` or empty is the root).
    fn node(&self, path: &str) -> Result<NodeId, String> {
        let doc = self.doc()?;
        let rel = relative(path);
        doc.find(rel).ok_or_else(|| {
            let scene = self.scene.as_deref().unwrap_or("the scene");
            format!("{scene} has no node `{path}`")
        })
    }

    /// The path of `id` from the root (`.` for the root).
    fn path_of(&self, id: NodeId) -> String {
        let Ok(doc) = self.doc() else {
            return String::new();
        };
        let tree = doc.tree();
        let mut names = Vec::new();
        let mut at = id;
        while at != doc.root() {
            let Some(node) = tree.get(at) else { break };
            names.push(node.name().to_string());
            let Some(parent) = tree.parent(at) else { break };
            at = parent;
        }
        if names.is_empty() {
            return ".".into();
        }
        names.reverse();
        names.join("/")
    }

    /// The exports of the node's script, with their defaults.
    fn exports(&self, id: NodeId) -> Vec<(String, Variant)> {
        let Ok(doc) = self.doc() else {
            return Vec::new();
        };
        let Some(script) = doc.script_of(id) else {
            return Vec::new();
        };
        match self.scripts.describe(&script.path) {
            Ok(info) => info.exports.into_iter().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// A file that `key` names must be in the project: `Err` says so,
    /// with the nearest file when one is a slip away. A text names a file
    /// when the key is one the inspector picks a file for (`texture`,
    /// `tile_set`…) or when it ends in a file's extension (a scene, a
    /// script, a shader…). Empty clears it, and is always allowed.
    fn check_file(&self, key: &str, value: &Variant) -> Result<(), String> {
        let Variant::String(s) = value else {
            return Ok(());
        };
        if s.is_empty() || s.starts_with("uid://") {
            return Ok(());
        }
        // `material` also takes a built-in's name, which is no file.
        let picked = key != ember_scene::material::MATERIAL
            && crate::app::inspector::RESOURCE_KEYS
                .iter()
                .any(|(k, _)| *k == key);
        if !picked && !crate::check::names_a_file(s) {
            return Ok(());
        }
        if let Err(e) = crate::files::check_rel(s) {
            return Err(e.to_string());
        }
        if self.dir.join(s).is_file() {
            return Ok(());
        }
        let near = crate::check::nearest_file(&self.dir, s)
            .map(|f| format!(" (did you mean `{f}`?)"))
            .unwrap_or_default();
        Err(format!(
            "no file `{s}` in the project{near}; \"\" clears it"
        ))
    }

    /// Why `key` is not on the node, with a near name when there is one.
    fn unknown_key(&self, id: NodeId, key: &str) -> String {
        let doc = self.doc.as_ref();
        let class = doc.and_then(|d| d.class_of(id)).unwrap_or("?");
        let mut names: Vec<String> = doc
            .and_then(|d| d.tree().get(id))
            .map(|n| n.property_list().iter().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        names.extend(self.exports(id).into_iter().map(|(k, _)| k));
        let mut msg = format!("{class} has no property `{key}`");
        if doc.is_some_and(|d| d.script_of(id).is_some()) {
            msg += " and its script exports none of that name";
        }
        if let Some(near) = nearest(key, names.iter().map(String::as_str)) {
            msg += &format!(" (did you mean `{near}`?)");
        }
        msg
    }
}

/// `path` as `Document::find` takes it: `.`, `./` and empty mean the root.
fn relative(path: &str) -> &str {
    let p = path.trim().trim_start_matches("./");
    if p == "." {
        ""
    } else {
        p.trim_end_matches('/')
    }
}

/// `v` as the kind of `like` (a property's or an export's value): a
/// whole number becomes an integer where one is held, an integer a
/// number. `Err` says what was expected.
pub fn coerce(v: &Variant, like: &Variant) -> Result<Variant, String> {
    let kind = |v: &Variant| match v {
        Variant::Int(_) => "an integer",
        Variant::Float(_) => "a number",
        Variant::Bool(_) => "a boolean",
        Variant::String(_) | Variant::ObjectRef(_) => "a string",
        Variant::Vec2(_) => "a vector (vec2(x, y))",
        Variant::Color(_) => "a colour { r =, g =, b =, a = }",
        Variant::Array(_) => "a list",
        Variant::Map(_) => "a table",
        Variant::Nil => "nil",
        _ => "another kind",
    };
    match (like, v) {
        // Optional values (a theme's colour) take what they are given.
        (Variant::Nil, _) | (_, Variant::Nil) => Ok(v.clone()),
        (Variant::Float(_), Variant::Int(i)) => Ok(Variant::Float(*i as f64)),
        (Variant::Int(_), Variant::Float(f)) if f.fract() == 0.0 && f.is_finite() => {
            Ok(Variant::Int(*f as i64))
        }
        (Variant::ObjectRef(_), Variant::String(s)) => Ok(Variant::ObjectRef(s.clone())),
        (a, b) if std::mem::discriminant(a) == std::mem::discriminant(b) => Ok(v.clone()),
        _ => Err(format!("expects {}, got {}", kind(like), kind(v))),
    }
}

/// The name in `names` nearest to `key`, if it is near enough to be a
/// slip (`colour` → `color`).
pub fn nearest<'a>(key: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (key.chars().count() / 3).clamp(1, 3);
    names
        .into_iter()
        .map(|n| (distance(&key.to_lowercase(), &n.to_lowercase()), n))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, n)| (*d, *n))
        .map(|(_, n)| n)
}

/// Edit distance (Levenshtein) between two names.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

fn text(e: EditorError) -> String {
    e.to_string()
}

impl SceneEditor for Workspace {
    fn open(&mut self, scene: &str) -> Result<(), String> {
        if let Some(open) = self.unsaved() {
            return Err(format!(
                "{open} has unsaved changes: editor.save() before opening another scene"
            ));
        }
        let path = self.file(scene)?;
        if !path.is_file() {
            return Err(format!("no scene `{scene}` in the project"));
        }
        self.load(scene, &path)
    }

    fn create(&mut self, scene: &str, class: &str) -> Result<(), String> {
        if let Some(open) = self.unsaved() {
            return Err(format!(
                "{open} has unsaved changes: editor.save() before making another scene"
            ));
        }
        if !scene.ends_with(".escene") {
            return Err(format!("`{scene}`: a scene's name ends in .escene"));
        }
        let path = self.file(scene)?;
        if path.exists() {
            return Err(format!("`{scene}` already exists: editor.open it"));
        }
        if self.classes.instantiate_node(class).is_none() {
            let names = self.classes.names();
            let near = nearest(class, names.iter().copied())
                .map(|n| format!(" (did you mean `{n}`?)"))
                .unwrap_or_default();
            return Err(format!("no node class `{class}`{near}"));
        }
        let file = scene.rsplit('/').next().unwrap_or(scene);
        let root = crate::files::node_name(crate::files::stem(file));
        let uid = crate::files::scene_uid(scene);
        // As the editor writes a new scene (`Files::new_scene`).
        let text = format!(
            "(\n    format: 1,\n    uid: \"{uid}\",\n    nodes: [\n        (\n            name: \"{root}\",\n            class: \"{class}\",\n        ),\n    ],\n)"
        );
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{scene}: {e}"))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{scene}: {e}"))?;
        self.load(scene, &path)
    }

    fn save(&mut self) -> Result<(), String> {
        self.doc_mut()?.save().map_err(text)
    }

    fn scene(&self) -> Option<String> {
        self.scene.clone()
    }

    fn scenes(&self) -> Vec<String> {
        crate::list_scenes(&self.dir)
    }

    fn nodes(&self, under: &str) -> Result<Vec<NodeInfo>, String> {
        let doc = self.doc()?;
        let top = self.node(under)?;
        let rows = doc.outline();
        let mut out = Vec::new();
        let mut inside: Option<usize> = None;
        for row in rows {
            match inside {
                None if row.id == top => inside = Some(row.depth),
                None => continue,
                Some(d) if row.depth <= d => break,
                Some(_) => {}
            }
            out.push(NodeInfo {
                path: self.path_of(row.id),
                name: row.name,
                class: row.class.to_string(),
                script: doc.script_of(row.id).map(|s| s.path.clone()),
                instance: row.instance,
                locked: row.locked,
            });
        }
        Ok(out)
    }

    fn add(&mut self, class: &str, parent: &str, name: Option<&str>) -> Result<String, String> {
        let at = self.node(parent)?;
        if self.classes.instantiate_node(class).is_none() {
            let names = self.classes.names();
            let near = nearest(class, names.iter().copied())
                .map(|n| format!(" (did you mean `{n}`?)"))
                .unwrap_or_default();
            return Err(format!("no node class `{class}`{near}"));
        }
        if let Some(n) = name {
            let doc = self.doc()?;
            let taken = doc
                .tree()
                .children(at)
                .iter()
                .any(|&c| doc.tree().get(c).is_some_and(|x| x.name() == n));
            if taken {
                return Err(format!("`{parent}` already has a child called `{n}`"));
            }
        }
        let doc = self.doc_mut()?;
        let id = match name {
            Some(n) => doc.add_node_with(at, class, n, &[]),
            None => doc.add_node(at, class),
        }
        .map_err(text)?;
        Ok(self.path_of(id))
    }

    fn instance(
        &mut self,
        scene: &str,
        parent: &str,
        name: Option<&str>,
    ) -> Result<String, String> {
        let at = self.node(parent)?;
        if !self.file(scene)?.is_file() {
            return Err(format!("no scene `{scene}` in the project"));
        }
        let doc = self.doc_mut()?;
        let id = doc.add_instance(at, scene, None).map_err(text)?;
        if let Some(n) = name {
            doc.rename_node(id, n).map_err(text)?;
        }
        Ok(self.path_of(id))
    }

    fn remove(&mut self, node: &str) -> Result<(), String> {
        let id = self.node(node)?;
        self.doc_mut()?.remove_node(id).map_err(text)
    }

    fn rename(&mut self, node: &str, name: &str) -> Result<String, String> {
        let id = self.node(node)?;
        self.doc_mut()?.rename_node(id, name).map_err(text)?;
        Ok(self.path_of(id))
    }

    fn reparent(
        &mut self,
        node: &str,
        parent: &str,
        index: Option<usize>,
    ) -> Result<String, String> {
        let id = self.node(node)?;
        let to = self.node(parent)?;
        self.doc_mut()?.reparent(id, to, index).map_err(text)?;
        Ok(self.path_of(id))
    }

    fn get(&self, node: &str, key: &str) -> Result<Variant, String> {
        let id = self.node(node)?;
        let doc = self.doc()?;
        if let Some(v) = doc.tree().get(id).and_then(|n| n.get_property(key)) {
            return Ok(v);
        }
        if let Some(v) = doc.script_of(id).and_then(|s| s.overrides.get(key)) {
            return Ok(v.clone());
        }
        self.exports(id)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
            .ok_or_else(|| self.unknown_key(id, key))
    }

    fn set(&mut self, node: &str, key: &str, value: &Variant) -> Result<(), String> {
        let id = self.node(node)?;
        let doc = self.doc()?;
        if let Some(like) = doc.tree().get(id).and_then(|n| n.get_property(key)) {
            let v = coerce(value, &like)?;
            self.check_file(key, &v)?;
            let doc = self.doc()?;
            let hint = doc.property_hint(id, key);
            return self
                .doc_mut()?
                .set_property(id, key, &v)
                .map_err(|e| match (e, hint) {
                    (EditorError::Rejected(_), PropertyHint::Enum(options)) => {
                        format!("one of {}", options.join(", "))
                    }
                    (EditorError::Rejected(_), _) => "the node refused that value".into(),
                    (e, _) => e.to_string(),
                });
        }
        let Some((_, like)) = self.exports(id).into_iter().find(|(k, _)| k == key) else {
            return Err(self.unknown_key(id, key));
        };
        let v = coerce(value, &like)?;
        self.check_file(key, &v)?;
        self.doc_mut()?
            .set_script_export(id, key, Some(v))
            .map_err(text)
    }

    fn set_script(&mut self, node: &str, script: Option<&str>) -> Result<(), String> {
        let id = self.node(node)?;
        if let Some(s) = script {
            if !s.ends_with(".luau") {
                return Err(format!("`{s}`: a script's name ends in .luau"));
            }
            if !self.file(s)?.is_file() {
                return Err(format!("no script `{s}` in the project"));
            }
            self.scripts.describe(s)?;
        }
        self.doc_mut()?.set_script(id, script).map_err(text)
    }

    fn set_group(&mut self, node: &str, group: &str, on: bool) -> Result<(), String> {
        let id = self.node(node)?;
        self.doc_mut()?.set_group(id, group, on).map_err(text)
    }

    fn connect(&mut self, from: &str, signal: &str, to: &str, method: &str) -> Result<(), String> {
        let a = self.node(from)?;
        let b = self.node(to)?;
        self.doc_mut()?.connect(a, signal, b, method).map_err(text)
    }

    fn undo(&mut self) -> Result<bool, String> {
        self.doc_mut()?.undo().map_err(text)
    }

    fn redo(&mut self) -> Result<bool, String> {
        self.doc_mut()?.redo().map_err(text)
    }

    fn begin_step(&mut self) {
        let generation = self.generation;
        self.step = self.doc.as_mut().map(|d| (generation, d.history_mark()));
    }

    fn end_step(&mut self, ok: bool) {
        let Some((generation, mark)) = self.step.take() else {
            return;
        };
        if generation != self.generation {
            return;
        }
        if let Some(doc) = self.doc.as_mut() {
            if ok {
                doc.group_since(mark);
            } else if let Err(e) = doc.rollback_to(mark) {
                eprintln!("warning: could not undo a failed editor call: {e}");
            }
        }
    }
}
