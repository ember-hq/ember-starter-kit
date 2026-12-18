//! The live inspector's data (D4, ADR-102): the running game's tree,
//! a running node's values, changes made to them while playing, and
//! **Keep**, which writes those changes into the open scene as one
//! undo step. No window: the editor's Game tree and live inspector
//! show this, and a tool driving the editor (D6) reads the same.
//!
//! A running node is matched to the open scene by where it sat in the
//! scene file the running scene was built from
//! ([`PlaySession::scene_path_of`]), and only while that file is the
//! open scene's (or the open scene itself, played with F6). A node the
//! game made while playing, one inside an instance, and any node of
//! another scene can be changed, but not kept ([`NotKept`]).
//!
//! What Keep writes is the value the user set, not where the game took
//! it since: a node set to `(100, 50)` that walked away is kept at
//! `(100, 50)`.

use crate::{Document, EditorError, PlaySession, value};
use ember_core::Variant;
use ember_scene::{NodeId, NodeTree, PropertyHint};

/// Why a running node's changes cannot be written into the open scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKept {
    /// The game made it while playing.
    Spawned,
    /// It is inside an instance: its own scene file holds it.
    InInstance,
    /// The running scene is not the open one.
    OtherScene,
}

impl NotKept {
    /// Why, in a few words, for the inspector and the status bar.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Spawned => "made while playing: cannot be kept",
            Self::InInstance => "inside an instance: keep it in its own scene",
            Self::OtherScene => "not the open scene: cannot be kept here",
        }
    }
}

/// Where a running node is in the open scene: its node there, or why
/// it has none.
pub type Origin = Result<NodeId, NotKept>;

/// One line of the Game tree.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveRow {
    /// The node in the running tree.
    pub id: NodeId,
    pub name: String,
    pub class: &'static str,
    /// 0 for the root and for persistent nodes.
    pub depth: usize,
    pub origin: Origin,
}

/// A value of a running node: a property, or its script's export.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LiveKey {
    Property(&'static str),
    Export(String),
}

impl LiveKey {
    pub fn name(&self) -> &str {
        match self {
            Self::Property(k) => k,
            Self::Export(k) => k,
        }
    }
}

/// One value the live inspector shows.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveValue {
    pub key: LiveKey,
    pub value: Variant,
    pub hint: PropertyHint,
    /// It can be changed while playing (a file a node loads cannot).
    pub editable: bool,
    /// Changed while playing and not kept yet.
    pub changed: bool,
}

/// A running node as the live inspector shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveNode {
    pub id: NodeId,
    pub name: String,
    pub class: &'static str,
    /// Its path in the running tree (`.` for the root).
    pub path: String,
    pub script: Option<String>,
    pub origin: Origin,
    /// Its properties in declaration order, then its script's exports
    /// by name.
    pub values: Vec<LiveValue>,
}

/// A change made while playing, not kept yet.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveChange {
    /// The node in the running tree (it may be gone since).
    pub node: NodeId,
    /// Its name when last changed, for the lists.
    pub name: String,
    pub key: LiveKey,
    /// What the user set last.
    pub value: Variant,
    /// The running value before the first change: what × puts back.
    pub before: Variant,
    /// Where Keep writes it.
    pub target: Origin,
}

impl LiveChange {
    /// `Player.speed = 300`.
    pub fn text(&self) -> String {
        format!(
            "{}.{} = {}",
            self.name,
            self.key.name(),
            value::format(&self.value)
        )
    }
}

/// What a Keep did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeepReport {
    /// The changes written into the scene (`Player.speed = 300`).
    pub kept: Vec<String>,
    /// Those that could not be, and why. They stay in the list.
    pub failed: Vec<(String, String)>,
}

impl KeepReport {
    /// One line for the status bar.
    pub fn summary(&self) -> String {
        let kept = match self.kept.as_slice() {
            [] => String::new(),
            [one] => format!("Kept {one} in the scene"),
            many => format!("Kept {} changes in the scene", many.len()),
        };
        match (kept.is_empty(), self.failed.first()) {
            (true, None) => "Nothing to keep".into(),
            (false, None) => format!("{kept} (one undo step)"),
            (true, Some((what, why))) => format!("Cannot keep {what}: {why}"),
            (false, Some((what, why))) => format!("{kept}; not {what}: {why}"),
        }
    }
}

/// Properties that name a file a node loads in `ready`: a running node
/// cannot load another one, so they are shown but not changed.
const FILE_KEYS: &[&str] = &[
    "texture", "font", "stream", "frames", "tile_set", "material",
];

/// Shown in a section of their own in the scene's inspector; left out.
const HIDDEN_KEYS: &[&str] = &["material_params"];

/// Is the running scene the open one, so its nodes map to the open
/// scene's? `from_doc`: Play started from the editor's copy of the open
/// scene (F6, or F5 on the main scene).
pub fn plays_document(play: &PlaySession, doc: &Document, from_doc: bool) -> bool {
    if from_doc && play.scene_changes() == 0 {
        return true;
    }
    match (doc.path(), play.running_file()) {
        (Some(open), Some(running)) => crate::play::canonical(open) == running,
        _ => false,
    }
}

/// Where running node `id` is in the open scene.
pub fn origin(play: &PlaySession, doc: &Document, from_doc: bool, id: NodeId) -> Origin {
    origin_in(play, doc, plays_document(play, doc, from_doc), id)
}

/// [`origin`], once [`plays_document`] is known (`keeps`).
fn origin_in(play: &PlaySession, doc: &Document, keeps: bool, id: NodeId) -> Origin {
    let path = play.scene_path_of(id).ok_or(NotKept::Spawned)?;
    if !keeps {
        return Err(NotKept::OtherScene);
    }
    let found = doc.find(path).ok_or(NotKept::Spawned)?;
    if doc.is_locked(found) {
        return Err(NotKept::InInstance);
    }
    Ok(found)
}

/// The class `id` is registered as.
fn class_of(play: &PlaySession, doc: &Document, id: NodeId) -> &'static str {
    play.tree()
        .get(id)
        .and_then(|n| doc.classes().class_of(std::any::Any::type_id(n.as_any())))
        .unwrap_or("?")
}

/// The running tree, depth first: the scene from its root, then each
/// persistent node (ADR-059) at depth 0.
pub fn rows(play: &PlaySession, doc: &Document, from_doc: bool) -> Vec<LiveRow> {
    let tree = play.tree();
    let keeps = plays_document(play, doc, from_doc);
    let mut out = Vec::new();
    let tops = tree.root().into_iter().chain(
        tree.persistent_nodes()
            .iter()
            .copied()
            .filter(|&p| tree.parent(p).is_none()),
    );
    for top in tops {
        let mut stack = vec![(top, 0usize)];
        while let Some((id, depth)) = stack.pop() {
            let Some(node) = tree.get(id) else { continue };
            let origin = origin_in(play, doc, keeps, id);
            out.push(LiveRow {
                id,
                name: node.name().to_string(),
                class: class_of(play, doc, id),
                depth,
                origin,
            });
            for &child in tree.children(id).iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }
    out
}

/// `id`'s path in the running tree: `.` for the root, `Player/Gun`
/// below it; a persistent node's starts with its own name.
pub fn path_of(tree: &NodeTree, id: NodeId) -> String {
    if tree.root() == Some(id) {
        return ".".into();
    }
    let mut names = Vec::new();
    let mut at = Some(id);
    while let Some(n) = at {
        if tree.root() == Some(n) {
            break;
        }
        match tree.get(n) {
            Some(node) => names.push(node.name().to_string()),
            None => break,
        }
        at = tree.parent(n);
    }
    names.reverse();
    names.join("/")
}

/// The running node at `path` (as [`path_of`] writes it).
pub fn find(tree: &NodeTree, path: &str) -> Option<NodeId> {
    let root = tree.root()?;
    let path = path.trim().trim_start_matches("./");
    if path.is_empty() || path == "." {
        return Some(root);
    }
    tree.find(root, path).or_else(|| {
        let (top, rest) = path.split_once('/').unwrap_or((path, ""));
        let top = tree.find_persistent(top)?;
        if rest.is_empty() {
            Some(top)
        } else {
            tree.find(top, rest)
        }
    })
}

/// The live state the editor keeps while playing: the pending changes
/// and the running node shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub changes: Vec<LiveChange>,
    pub selected: Option<NodeId>,
}

impl Live {
    /// Running node `id` as the inspector shows it.
    pub fn node(
        &self,
        play: &PlaySession,
        doc: &Document,
        from_doc: bool,
        id: NodeId,
    ) -> Option<LiveNode> {
        let tree = play.tree();
        let node = tree.get(id)?;
        let changed = |key: &LiveKey| self.changes.iter().any(|c| c.node == id && c.key == *key);
        let mut values: Vec<LiveValue> = node
            .property_list()
            .iter()
            .filter(|k| !HIDDEN_KEYS.contains(k))
            .filter_map(|&k| {
                let key = LiveKey::Property(k);
                Some(LiveValue {
                    value: node.get_property(k)?,
                    hint: node.property_hint(k),
                    editable: !FILE_KEYS.contains(&k),
                    changed: changed(&key),
                    key,
                })
            })
            .collect();
        for (k, v) in play.exports(id) {
            let key = LiveKey::Export(k);
            values.push(LiveValue {
                value: v,
                hint: PropertyHint::None,
                editable: true,
                changed: changed(&key),
                key,
            });
        }
        Some(LiveNode {
            id,
            name: node.name().to_string(),
            class: class_of(play, doc, id),
            path: path_of(tree, id),
            script: tree.script(id).map(|s| s.path.clone()),
            origin: origin(play, doc, from_doc, id),
            values,
        })
    }

    /// The key `name` names on `id`: a property first, then an export
    /// of its running script.
    pub fn key_of(play: &PlaySession, id: NodeId, name: &str) -> Option<LiveKey> {
        let node = play.tree().get(id)?;
        if let Some(&k) = node.property_list().iter().find(|&&k| k == name) {
            return Some(LiveKey::Property(k));
        }
        play.exports(id)
            .into_iter()
            .any(|(k, _)| k == name)
            .then(|| LiveKey::Export(name.to_string()))
    }

    /// The running value of `key` on `id`.
    pub fn value(play: &PlaySession, id: NodeId, key: &LiveKey) -> Option<Variant> {
        match key {
            LiveKey::Property(k) => play.tree().get(id)?.get_property(k),
            LiveKey::Export(k) => play
                .exports(id)
                .into_iter()
                .find(|(e, _)| e == k)
                .map(|(_, v)| v),
        }
    }

    /// Set `name` (a property or an export) of running node `id` and
    /// note the change for Keep. Returns the value stored. Setting it
    /// back to where it was before the first change drops the change.
    pub fn set(
        &mut self,
        play: &mut PlaySession,
        doc: &Document,
        from_doc: bool,
        id: NodeId,
        name: &str,
        value: &Variant,
    ) -> Result<Variant, String> {
        let key = Self::key_of(play, id, name)
            .ok_or_else(|| format!("the node has no `{name}` to change"))?;
        if let LiveKey::Property(k) = key
            && FILE_KEYS.contains(&k)
        {
            return Err(format!("`{k}` names a file: change it after Stop"));
        }
        let before = Self::value(play, id, &key).ok_or("the node is gone")?;
        let stored = match &key {
            LiveKey::Property(k) => play.set_property(id, k, value)?,
            LiveKey::Export(k) => play.set_export(id, k, value)?,
        };
        let name = play
            .tree()
            .get(id)
            .map(|n| n.name().to_string())
            .unwrap_or_default();
        match self
            .changes
            .iter()
            .position(|c| c.node == id && c.key == key)
        {
            Some(i) if self.changes[i].before == stored => {
                self.changes.remove(i);
            }
            Some(i) => {
                self.changes[i].value = stored.clone();
                self.changes[i].name = name;
            }
            None if before == stored => {}
            None => self.changes.push(LiveChange {
                node: id,
                name,
                key,
                value: stored.clone(),
                before,
                target: origin(play, doc, from_doc, id),
            }),
        }
        Ok(stored)
    }

    /// Set `name` from text, read as the kind of its running value
    /// (`300`, `40, 12` for a `Vec2`, `true`).
    pub fn set_text(
        &mut self,
        play: &mut PlaySession,
        doc: &Document,
        from_doc: bool,
        id: NodeId,
        name: &str,
        text: &str,
    ) -> Result<Variant, String> {
        let key = Self::key_of(play, id, name)
            .ok_or_else(|| format!("the node has no `{name}` to change"))?;
        let current = Self::value(play, id, &key).ok_or("the node is gone")?;
        let v = value::parse_like(&current, text).map_err(|e| format!("`{name}`: {e}"))?;
        self.set(play, doc, from_doc, id, name, &v)
    }

    /// Set part `index` of `name` (`x` or `y` of a `Vec2`, a channel of
    /// a `Color`) from text, as the inspector's fields do.
    #[allow(clippy::too_many_arguments)]
    pub fn set_part(
        &mut self,
        play: &mut PlaySession,
        doc: &Document,
        from_doc: bool,
        id: NodeId,
        name: &str,
        index: usize,
        text: &str,
    ) -> Result<Variant, String> {
        let key = Self::key_of(play, id, name)
            .ok_or_else(|| format!("the node has no `{name}` to change"))?;
        let current = Self::value(play, id, &key).ok_or("the node is gone")?;
        let v =
            value::with_component(&current, index, text).map_err(|e| format!("`{name}`: {e}"))?;
        self.set(play, doc, from_doc, id, name, &v)
    }

    /// Put `name` of `id` back to its value before the first change,
    /// and forget the change.
    pub fn revert(&mut self, play: &mut PlaySession, id: NodeId, name: &str) -> Result<(), String> {
        let i = self
            .changes
            .iter()
            .position(|c| c.node == id && c.key.name() == name)
            .ok_or_else(|| format!("`{name}` was not changed"))?;
        let change = self.changes.remove(i);
        if play.tree().contains(id) {
            match &change.key {
                LiveKey::Property(k) => play.set_property(id, k, &change.before)?,
                LiveKey::Export(k) => play.set_export(id, k, &change.before)?,
            };
        }
        Ok(())
    }

    /// The changes Keep would write for `node` (`None`: all of them).
    pub fn pending(&self, node: Option<NodeId>) -> impl Iterator<Item = &LiveChange> {
        self.changes
            .iter()
            .filter(move |c| node.is_none_or(|n| c.node == n))
    }

    /// Write the changes of `node` (`None`: every change) into the open
    /// scene, as one undo step. Kept changes leave the list; those that
    /// cannot be kept stay, with why in the report.
    pub fn keep(&mut self, doc: &mut Document, node: Option<NodeId>) -> KeepReport {
        let mut report = KeepReport::default();
        let mark = doc.history_mark();
        let mut left = Vec::new();
        for change in std::mem::take(&mut self.changes) {
            if node.is_some_and(|n| n != change.node) {
                left.push(change);
                continue;
            }
            let what = format!("{}.{}", change.name, change.key.name());
            let done = match change.target {
                Err(why) => Err(why.reason().to_string()),
                Ok(target) => match &change.key {
                    LiveKey::Property(k) => doc.set_property(target, k, &change.value),
                    LiveKey::Export(k) => {
                        doc.set_script_export(target, k, Some(change.value.clone()))
                    }
                }
                .map_err(|e: EditorError| e.to_string()),
            };
            match done {
                Ok(()) => report.kept.push(change.text()),
                Err(why) => {
                    report.failed.push((what, why));
                    left.push(change);
                }
            }
        }
        doc.group_since(mark);
        self.changes = left;
        report
    }
}
