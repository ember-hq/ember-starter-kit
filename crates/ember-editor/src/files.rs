//! The project's files (E2, ADR-072): what the Project tab lists and
//! what it does to them. No window: the dock ([`crate::app::Outline`])
//! and the tests drive it.
//!
//! Paths are relative to the project folder, `/`-separated, as
//! `game.eproject`, scenes and scripts write them. Other files name a
//! file by that path, in quotes (`"art/spark.png"`), so renaming or
//! moving one rewrites those quoted paths in every text file of the
//! project and moves its entry in `uid_registry.ron`, keeping its UID.
//! Deleting moves the file to the system trash (never removes it) and
//! drops its registry entry; the files still naming it are reported.

use crate::EditorError;
use ember_assets::UidRegistry;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The registry file, at the project's root (the `AssetServer` root).
pub const REGISTRY_FILE: &str = "uid_registry.ron";

/// What a file is, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Folder,
    Scene,
    Script,
    Image,
    Sound,
    TileSet,
    Sprites,
    Font,
    /// A shader, `.eshader` (v0.4 L2): text, opened in the script view.
    Shader,
    /// `game.eproject`.
    Project,
    /// Other RON: `actions.ron`.
    Data,
}

impl FileKind {
    /// The kind of the file at `path` (a folder is checked on disk);
    /// `None` for files the editor does not list.
    pub fn of(path: &Path) -> Option<Self> {
        if path.is_dir() {
            return Some(Self::Folder);
        }
        Self::of_name(&path.file_name()?.to_string_lossy())
    }

    /// The kind a file named `name` has, by its extension.
    pub fn of_name(name: &str) -> Option<Self> {
        if name == REGISTRY_FILE || name == crate::imports::IMPORT_FILE {
            return None;
        }
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        Some(match ext.as_str() {
            "escene" => Self::Scene,
            "luau" | "lua" => Self::Script,
            "png" => Self::Image,
            "wav" | "ogg" => Self::Sound,
            "etileset" => Self::TileSet,
            "esprites" => Self::Sprites,
            "ttf" | "otf" => Self::Font,
            "eshader" => Self::Shader,
            "eproject" => Self::Project,
            "ron" => Self::Data,
            _ => return None,
        })
    }

    /// One word, shown dim on the file's row.
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "",
            Self::Scene => "scene",
            Self::Script => "script",
            Self::Image => "image",
            Self::Sound => "sound",
            Self::TileSet => "tiles",
            Self::Sprites => "sprites",
            Self::Font => "font",
            Self::Shader => "shader",
            Self::Project => "project",
            Self::Data => "data",
        }
    }

    /// Text files: the ones whose quoted paths a rename rewrites.
    pub fn is_text(self) -> bool {
        matches!(
            self,
            Self::Scene
                | Self::Script
                | Self::Shader
                | Self::TileSet
                | Self::Sprites
                | Self::Project
                | Self::Data
        )
    }

    /// Files the preview can take by drag and drop: a scene (an
    /// instance), an image (a `Sprite`) or a sound (an `AudioPlayer`, a
    /// `MusicPlayer` when it loops; F3).
    pub fn is_droppable(self) -> bool {
        matches!(self, Self::Scene | Self::Image | Self::Sound)
    }
}

/// One row of the Project tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Relative to the project folder, `/`-separated.
    pub rel: String,
    pub name: String,
    pub kind: FileKind,
    /// 0 for the root's children.
    pub depth: usize,
    /// A folder whose children are listed under it.
    pub expanded: bool,
}

/// Folders the tree never shows: build output and tools.
fn skipped_folder(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "export" | "tools" | "node_modules")
}

/// The rows of the tree under `root`: folders first, then files, each
/// sorted by name; a folder's contents follow it when `expanded` holds
/// its path. Files of unknown kinds are left out.
pub fn list_files(root: &Path, expanded: &BTreeSet<String>) -> Vec<FileEntry> {
    let mut out = Vec::new();
    walk(root, "", 0, expanded, &mut out);
    out
}

fn children(dir: &Path) -> (Vec<String>, Vec<(String, FileKind)>) {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            if !skipped_folder(&name) {
                folders.push(name);
            }
        } else if !name.starts_with('.')
            && let Some(kind) = FileKind::of_name(&name)
        {
            files.push((name, kind));
        }
    }
    folders.sort_by_key(|n| n.to_lowercase());
    files.sort_by_key(|(n, _)| n.to_lowercase());
    (folders, files)
}

fn walk(
    dir: &Path,
    prefix: &str,
    depth: usize,
    expanded: &BTreeSet<String>,
    out: &mut Vec<FileEntry>,
) {
    let (folders, files) = children(dir);
    for name in folders {
        let rel = join(prefix, &name);
        let open = expanded.contains(&rel);
        out.push(FileEntry {
            rel: rel.clone(),
            name: name.clone(),
            kind: FileKind::Folder,
            depth,
            expanded: open,
        });
        if open {
            walk(&dir.join(&name), &rel, depth + 1, expanded, out);
        }
    }
    for (name, kind) in files {
        out.push(FileEntry {
            rel: join(prefix, &name),
            name,
            kind,
            depth,
            expanded: false,
        });
    }
}

/// Every folder the tree shows under `root` (to open them all).
pub fn all_folders(root: &Path) -> BTreeSet<String> {
    fn go(dir: &Path, prefix: &str, out: &mut BTreeSet<String>) {
        for name in children(dir).0 {
            let rel = join(prefix, &name);
            go(&dir.join(&name), &rel, out);
            out.insert(rel);
        }
    }
    let mut out = BTreeSet::new();
    go(root, "", &mut out);
    out
}

/// `folder/name`, or `name` at the root.
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

/// The folder holding `rel` (`""` for the root).
pub fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// What a rename or a move did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// The files whose quoted paths were rewritten.
    pub rewritten: Vec<String>,
    /// `uid_registry.ron` entries moved (same UIDs).
    pub registry: usize,
}

/// What [`ProjectFiles::convert_to_ogg`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Converted {
    /// Each WAV and the OGG that replaced it.
    pub files: Vec<(String, String)>,
    /// The text files whose quoted paths now name the OGGs.
    pub rewritten: Vec<String>,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// What a delete did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    pub rel: String,
    /// Where it went in the trash.
    pub trashed: PathBuf,
    /// Files that still name it (now broken).
    pub used_by: Vec<String>,
}

/// A project folder's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    pub root: PathBuf,
}

fn io(what: &str, e: impl std::fmt::Display) -> EditorError {
    EditorError::Io(format!("{what}: {e}"))
}

impl ProjectFiles {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `rel` on disk.
    pub fn path(&self, rel: &str) -> PathBuf {
        if rel.is_empty() {
            self.root.clone()
        } else {
            self.root.join(rel)
        }
    }

    /// The rows of the tree.
    pub fn list(&self, expanded: &BTreeSet<String>) -> Vec<FileEntry> {
        list_files(&self.root, expanded)
    }

    /// A new, empty scene `name` (`.escene` added) in `folder`: a
    /// `Node2D` root named after the file. Returns its path.
    pub fn new_scene(&self, folder: &str, name: &str) -> Result<String, EditorError> {
        let name = with_extension(name, &["escene"], "escene");
        let rel = self.free_target(folder, &name)?;
        let root = node_name(stem(&name));
        let uid = scene_uid(&rel);
        // As the editor saves a scene: no line end after the last `)`.
        let text = format!(
            "(\n    format: 1,\n    uid: \"{uid}\",\n    nodes: [\n        (\n            name: \"{root}\",\n            class: \"Node2D\",\n        ),\n    ],\n)"
        );
        self.write_new(&rel, text.as_bytes())?;
        Ok(rel)
    }

    /// Copy the file `from` to the new path `to` (same extension). A
    /// scene copy gets a UID of its own, so the two are not one scene to
    /// the engine. Returns `to`.
    pub fn duplicate(&self, from: &str, to: &str) -> Result<String, EditorError> {
        check_rel(from)?;
        let to = to.trim().trim_matches('/');
        check_rel(to)?;
        let src = self.path(from);
        if !src.is_file() {
            return Err(EditorError::Io(format!("{from}: not a file")));
        }
        if extension(from) != extension(to) {
            return Err(EditorError::Io(format!(
                "keep the .{} extension",
                extension(from).unwrap_or_default()
            )));
        }
        if self.path(to).exists() {
            return Err(EditorError::Io(format!("{to} already exists")));
        }
        let bytes = std::fs::read(&src).map_err(|e| io(from, e))?;
        let bytes = match (extension(to).as_deref(), String::from_utf8(bytes)) {
            (Some("escene"), Ok(text)) => with_uid(&text, &scene_uid(to)).into_bytes(),
            (_, Ok(text)) => text.into_bytes(),
            (_, Err(e)) => e.into_bytes(),
        };
        self.write_new(to, &bytes)?;
        Ok(to.to_string())
    }

    /// A free path for a copy of `rel` beside it: `name_copy.ext`, then
    /// `name_copy2.ext`…
    pub fn copy_name(&self, rel: &str) -> String {
        let (base, ext) = match rel.rsplit_once('.') {
            Some((b, e)) if !e.contains('/') => (b, format!(".{e}")),
            _ => (rel, String::new()),
        };
        (1..)
            .map(|n| match n {
                1 => format!("{base}_copy{ext}"),
                n => format!("{base}_copy{n}{ext}"),
            })
            .find(|p| !self.path(p).exists())
            .unwrap_or_default()
    }

    /// A new script `name` (`.luau` added unless it ends in `.lua`) in
    /// `folder`, with empty `ready` and `process`. Returns its path.
    pub fn new_script(&self, folder: &str, name: &str) -> Result<String, EditorError> {
        let name = with_extension(name, &["luau", "lua"], "luau");
        let rel = self.free_target(folder, &name)?;
        let text = format!(
            "-- {}: attach it to a node with `script:` in a scene.\n\nfunction ready(self)\nend\n\nfunction process(self, dt)\nend\n",
            stem(&name)
        );
        self.write_new(&rel, text.as_bytes())?;
        Ok(rel)
    }

    /// A new shader `name` in `folder` (`.eshader` added), from a short
    /// template a node can use at once (v0.4 L2). Returns its path.
    pub fn new_shader(&self, folder: &str, name: &str) -> Result<String, EditorError> {
        let name = with_extension(name, &["eshader"], "eshader");
        let rel = self.free_target(folder, &name)?;
        let text = format!(
            "// {}: a shader. Give it to a node with `material` in the inspector.
// Each `uniform` is a parameter, with its default; the inspector shows it.
// The comment after it is its tooltip; `[min, max]` first gives its range.
uniform vec4 tint = vec4(1.0, 0.8, 0.4, 1.0); // The colour it leans to
uniform float amount = 0.5; // [0, 1] How far it leans: 0 not at all, 1 all the way

// The colour of one pixel. pick(UV) is the node's own colour there;
// TIME is the scene's clock in seconds, SIZE the node's size in pixels.
vec4 fragment() {{
    vec4 c = pick(UV);
    return vec4(mix(c.rgb, tint.rgb, amount), c.a);
}}
",
            stem(&name)
        );
        self.write_new(&rel, text.as_bytes())?;
        Ok(rel)
    }

    /// A new folder `name` in `folder`. Returns its path.
    pub fn new_folder(&self, folder: &str, name: &str) -> Result<String, EditorError> {
        let rel = self.free_target(folder, name.trim())?;
        std::fs::create_dir_all(self.path(&rel)).map_err(|e| io(&rel, e))?;
        Ok(rel)
    }

    /// `folder/name`, checked, with nothing there yet.
    fn free_target(&self, folder: &str, name: &str) -> Result<String, EditorError> {
        if name.contains('/') || name.contains('\\') {
            return Err(EditorError::Io(format!("{name:?}: a name, not a path")));
        }
        let rel = join(folder, name);
        check_rel(&rel)?;
        if self.path(&rel).exists() {
            return Err(EditorError::Io(format!("{rel} already exists")));
        }
        Ok(rel)
    }

    fn write_new(&self, rel: &str, bytes: &[u8]) -> Result<(), EditorError> {
        let path = self.path(rel);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| io(rel, e))?;
        }
        std::fs::write(&path, bytes).map_err(|e| io(rel, e))
    }

    /// Rename or move `from` (a file or a folder) to `to`, both relative
    /// paths. A file keeps its extension. Quoted references to it in the
    /// project's text files are rewritten (a folder's: every path under
    /// it), and its `uid_registry.ron` entries move with it.
    pub fn rename(&self, from: &str, to: &str) -> Result<Moved, EditorError> {
        check_rel(from)?;
        let to = to.trim().trim_matches('/');
        check_rel(to)?;
        let src = self.path(from);
        if !src.exists() {
            return Err(EditorError::Io(format!("{from}: no such file")));
        }
        if from == to {
            return Err(EditorError::Io(format!("{from} already has that name")));
        }
        let dst = self.path(to);
        if dst.exists() {
            return Err(EditorError::Io(format!("{to} already exists")));
        }
        let folder = src.is_dir();
        if folder && (to.starts_with(&format!("{from}/"))) {
            return Err(EditorError::Io(format!("{from} cannot go inside itself")));
        }
        if !folder && extension(from) != extension(to) {
            return Err(EditorError::Io(format!(
                "keep the .{} extension",
                extension(from).unwrap_or_default()
            )));
        }
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).map_err(|e| io(to, e))?;
        }
        std::fs::rename(&src, &dst).map_err(|e| io(from, e))?;
        let registry = self.edit_registry(|reg| {
            let moved: Vec<String> = reg
                .paths()
                .filter(|p| under(p, from, folder))
                .map(str::to_string)
                .collect();
            for p in &moved {
                let new = format!("{to}{}", &p[from.len()..]);
                let _ = reg.rename(p, &new);
            }
            moved.len()
        })?;
        self.edit_imports(|s| s.rename(from, to, folder))?;
        let rewritten = self.rewrite_references(from, to, folder)?;
        Ok(Moved {
            from: from.to_string(),
            to: to.to_string(),
            rewritten,
            registry,
        })
    }

    /// The text files that name `rel` in quotes (for a folder: any path
    /// under it), sorted.
    pub fn references(&self, rel: &str) -> Vec<String> {
        let folder = self.path(rel).is_dir();
        self.text_files()
            .into_iter()
            .filter(|f| f != rel)
            .filter(|f| {
                std::fs::read_to_string(self.path(f)).is_ok_and(|text| {
                    !quoted_hits(&text, rel, folder).is_empty()
                        || required_as(rel, f, folder)
                            .is_some_and(|name| !quoted_hits(&text, name, false).is_empty())
                })
            })
            .collect()
    }

    /// Move `rel` to the trash ([`trash_dir`]) and drop its registry
    /// entries. Reports the files that still name it.
    pub fn delete(&self, rel: &str) -> Result<Deleted, EditorError> {
        self.delete_to(rel, &trash_dir(&self.root))
    }

    /// [`Self::delete`], into the folder `trash`.
    pub fn delete_to(&self, rel: &str, trash: &Path) -> Result<Deleted, EditorError> {
        check_rel(rel)?;
        let path = self.path(rel);
        if !path.exists() {
            return Err(EditorError::Io(format!("{rel}: no such file")));
        }
        let folder = path.is_dir();
        let used_by = self.references(rel);
        let trashed = move_to_trash(&path, trash)?;
        self.edit_registry(|reg| {
            let gone: Vec<String> = reg
                .paths()
                .filter(|p| under(p, rel, folder))
                .map(str::to_string)
                .collect();
            for p in &gone {
                reg.remove(p);
            }
            gone.len()
        })?;
        self.edit_imports(|s| s.remove(rel, folder))?;
        Ok(Deleted {
            rel: rel.to_string(),
            trashed,
            used_by,
        })
    }

    /// Copy `source` (a file of a listed kind, or a folder: its listed
    /// files, kept in their subfolders) into `folder`. Nothing is
    /// overwritten. Returns the new files' paths.
    pub fn import(&self, source: &Path, folder: &str) -> Result<Vec<String>, EditorError> {
        if !folder.is_empty() {
            check_rel(folder)?;
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| EditorError::Io(format!("{}: no file name", source.display())))?;
        if source.starts_with(&self.root) {
            return Err(EditorError::Io(format!(
                "{} is already in the project",
                source.display()
            )));
        }
        let mut plan = Vec::new();
        if source.is_dir() {
            collect_import(source, &join(folder, &name), &mut plan);
            if plan.is_empty() {
                return Err(EditorError::Io(format!(
                    "{}: no file the editor knows",
                    source.display()
                )));
            }
        } else if source.is_file() {
            if FileKind::of_name(&name).is_none() {
                return Err(EditorError::Io(format!(
                    "{name}: not a kind the editor knows (png, wav, ogg, ttf, escene, luau…)"
                )));
            }
            plan.push((source.to_path_buf(), join(folder, &name)));
        } else {
            return Err(EditorError::Io(format!("{}: not found", source.display())));
        }
        if let Some((_, rel)) = plan.iter().find(|(_, rel)| self.path(rel).exists()) {
            return Err(EditorError::Io(format!("{rel} already exists")));
        }
        let mut done = Vec::new();
        for (src, rel) in plan {
            check_rel(&rel)?;
            let bytes = std::fs::read(&src).map_err(|e| io(&src.display().to_string(), e))?;
            self.write_new(&rel, &bytes)?;
            done.push(rel);
        }
        Ok(done)
    }

    /// Every text file of the project, as relative paths, sorted.
    fn text_files(&self) -> Vec<String> {
        fn go(dir: &Path, prefix: &str, out: &mut Vec<String>) {
            let (folders, files) = children(dir);
            for name in folders {
                go(&dir.join(&name), &join(prefix, &name), out);
            }
            out.extend(
                files
                    .into_iter()
                    .filter(|(_, k)| k.is_text())
                    .map(|(n, _)| join(prefix, &n)),
            );
        }
        let mut out = Vec::new();
        go(&self.root, "", &mut out);
        out.sort();
        out
    }

    /// Replace the quoted paths naming `from` (for a folder: any path
    /// under it) by `to` in every text file. Returns the files changed.
    fn rewrite_references(
        &self,
        from: &str,
        to: &str,
        folder: bool,
    ) -> Result<Vec<String>, EditorError> {
        let mut changed = Vec::new();
        for rel in self.text_files() {
            let path = self.path(&rel);
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut out = replace_quoted(&text, from, to, folder);
            if let Some(name) = required_as(from, &rel, folder) {
                out = replace_quoted(
                    &out,
                    name,
                    required_as(to, &rel, folder).unwrap_or(to),
                    false,
                );
            }
            if out == text {
                continue;
            }
            ember_assets::storage::write_file(&path, out.as_bytes()).map_err(|e| io(&rel, e))?;
            changed.push(rel);
        }
        Ok(changed)
    }

    /// The import settings (F3), `import.ron`.
    pub fn imports(&self) -> crate::imports::ImportSettings {
        crate::imports::ImportSettings::load(&self.root)
    }

    /// Set `rel`'s import settings. Setting a kind's default removes
    /// its entry, so `import.ron` holds only what differs.
    pub fn set_import(
        &self,
        rel: &str,
        setting: crate::imports::ImportSetting,
    ) -> Result<(), EditorError> {
        check_rel(rel)?;
        let default = FileKind::of_name(rel).and_then(crate::imports::ImportSetting::default_for);
        self.edit_imports(|s| {
            if Some(setting) == default {
                s.files.remove(rel);
            } else {
                s.files.insert(rel.to_string(), setting);
            }
            1
        })
        .map(|_| ())
    }

    /// Load `import.ron`, apply `edit`, save it when `edit` changed
    /// anything (returned a count above 0).
    fn edit_imports(
        &self,
        edit: impl FnOnce(&mut crate::imports::ImportSettings) -> usize,
    ) -> Result<usize, EditorError> {
        let mut s = self.imports();
        let n = edit(&mut s);
        if n > 0 {
            s.save(&self.root)
                .map_err(|e| io(crate::imports::IMPORT_FILE, e))?;
        }
        Ok(n)
    }

    /// Turn the `.wav` at `rel` (or every one under the folder `rel`)
    /// into an `.ogg` next to it (F3): its quoted references, UID and
    /// import settings move to the new file, and the WAV goes to the
    /// trash. Nothing is overwritten: an `.ogg` already there stops it
    /// before any file changes.
    pub fn convert_to_ogg(&self, rel: &str) -> Result<Converted, EditorError> {
        self.convert_to_ogg_in(rel, &trash_dir(&self.root))
    }

    /// [`Self::convert_to_ogg`], the WAVs going to the folder `trash`.
    pub fn convert_to_ogg_in(&self, rel: &str, trash: &Path) -> Result<Converted, EditorError> {
        if !rel.is_empty() {
            check_rel(rel)?;
        }
        let path = self.path(rel);
        let mut wavs = Vec::new();
        if path.is_dir() {
            collect_wavs(&path, rel, &mut wavs);
        } else if path.is_file() && extension(rel).is_some_and(|e| e.eq_ignore_ascii_case("wav")) {
            wavs.push(rel.to_string());
        } else if path.is_file() {
            return Err(EditorError::Io(format!("{rel}: not a .wav")));
        } else {
            return Err(EditorError::Io(format!("{rel}: no such file")));
        }
        if wavs.is_empty() {
            return Err(EditorError::Io(format!("{rel}: no .wav in it")));
        }
        wavs.sort();
        let ogg_of = |wav: &str| format!("{}.ogg", &wav[..wav.len() - 4]);
        if let Some(w) = wavs.iter().find(|w| self.path(&ogg_of(w)).exists()) {
            return Err(EditorError::Io(format!("{} already exists", ogg_of(w))));
        }
        // Encode everything first: a bad WAV stops it with no file changed.
        let mut encoded = Vec::new();
        for wav in &wavs {
            let bytes = std::fs::read(self.path(wav)).map_err(|e| io(wav, e))?;
            let ogg = crate::ogg::wav_to_ogg(&bytes)
                .map_err(|e| EditorError::Io(format!("{wav}: {e}")))?;
            encoded.push((wav.clone(), bytes.len(), ogg));
        }
        let mut out = Converted::default();
        for (wav, before, ogg) in encoded {
            let to = ogg_of(&wav);
            self.write_new(&to, &ogg)?;
            self.edit_registry(|reg| usize::from(reg.rename(&wav, &to).is_ok()))?;
            self.edit_imports(|s| s.rename(&wav, &to, false))?;
            for f in self.rewrite_references(&wav, &to, false)? {
                if !out.rewritten.contains(&f) {
                    out.rewritten.push(f);
                }
            }
            move_to_trash(&self.path(&wav), trash)?;
            out.bytes_before += before as u64;
            out.bytes_after += ogg.len() as u64;
            out.files.push((wav, to));
        }
        out.rewritten.sort();
        Ok(out)
    }

    /// Load `uid_registry.ron` (if the project has one), apply `edit`,
    /// save it when it changed anything. Returns what `edit` returned.
    fn edit_registry(
        &self,
        edit: impl FnOnce(&mut UidRegistry) -> usize,
    ) -> Result<usize, EditorError> {
        let file = self.root.join(REGISTRY_FILE);
        if !file.is_file() {
            return Ok(0);
        }
        let mut reg = UidRegistry::load(&file).map_err(|e| io(REGISTRY_FILE, e))?;
        let n = edit(&mut reg);
        if n > 0 {
            reg.save(&file).map_err(|e| io(REGISTRY_FILE, e))?;
        }
        Ok(n)
    }
}

/// How a script `in_file` may also name the script `rel`:
/// `require("scripts/name")` leaves the extension off.
fn required_as<'a>(rel: &'a str, in_file: &str, folder: bool) -> Option<&'a str> {
    let script = |p: &str| FileKind::of_name(p) == Some(FileKind::Script);
    if folder || !script(rel) || !script(in_file) {
        return None;
    }
    rel.rsplit_once('.').map(|(name, _)| name)
}

/// `text` with the quoted paths naming `from` changed to `to`.
fn replace_quoted(text: &str, from: &str, to: &str, folder: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for start in quoted_hits(text, from, folder) {
        out.push_str(&text[at..start]);
        out.push_str(to);
        at = start + from.len();
    }
    out.push_str(&text[at..]);
    out
}

/// Where `rel` starts inside a quoted path in `text`: `"rel"` or
/// `'rel'` exactly, or, for a folder, `"rel/…` and `'rel/…`.
fn quoted_hits(text: &str, rel: &str, folder: bool) -> Vec<usize> {
    let mut hits = Vec::new();
    for (start, _) in text.match_indices(rel) {
        let before = text[..start].chars().next_back();
        let after = text[start + rel.len()..].chars().next();
        let quote = match before {
            Some(q @ ('"' | '\'')) => q,
            _ => continue,
        };
        let ends = if folder {
            after == Some('/')
        } else {
            after == Some(quote)
        };
        if ends {
            hits.push(start);
        }
    }
    hits
}

/// `path` is `rel` itself, or (for a folder) under it.
fn under(path: &str, rel: &str, folder: bool) -> bool {
    path == rel || (folder && path.starts_with(&format!("{rel}/")))
}

/// A path the project may use: relative, `/`-separated, no `.` or `..`
/// parts, no hidden names, no characters other files cannot quote.
pub fn check_rel(rel: &str) -> Result<(), EditorError> {
    let bad = |why: &str| Err(EditorError::Io(format!("{rel:?}: {why}")));
    if rel.is_empty() {
        return bad("give it a name");
    }
    if rel.starts_with('/') || rel.contains('\\') || rel.contains(':') {
        return bad("a path inside the project, with `/`");
    }
    if rel.contains(['"', '\'', '\n']) {
        return bad("no quotes in names");
    }
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return bad("no empty, `.` or `..` parts");
        }
        if part.starts_with('.') {
            return bad("no hidden names");
        }
        if part != part.trim() {
            return bad("no spaces around a name");
        }
    }
    Ok(())
}

/// `name`, with `default` added unless it ends in one of `allowed`.
fn with_extension(name: &str, allowed: &[&str], default: &str) -> String {
    let name = name.trim();
    match name.rsplit_once('.') {
        Some((_, ext)) if allowed.contains(&ext.to_ascii_lowercase().as_str()) => name.into(),
        _ => format!("{name}.{default}"),
    }
}

fn extension(rel: &str) -> Option<String> {
    let name = rel.rsplit('/').next()?;
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())
}

pub(crate) fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// A node name from a file stem: `level_one` → `LevelOne`.
pub(crate) fn node_name(stem: &str) -> String {
    let name: String = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect();
    if name.is_empty() { "Main".into() } else { name }
}

/// The UID a new scene at `rel` gets: its stem and a hash of the path.
pub(crate) fn scene_uid(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    format!(
        "uid://{}_{:08x}",
        stem(name)
            .to_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "_"),
        fnv(rel.as_bytes())
    )
}

/// `text` (a scene) with its first `uid: "…"` set to `uid`; unchanged
/// without one.
fn with_uid(text: &str, uid: &str) -> String {
    let Some(at) = text.find("uid: \"") else {
        return text.to_string();
    };
    let start = at + "uid: \"".len();
    let Some(len) = text[start..].find('"') else {
        return text.to_string();
    };
    format!("{}{uid}{}", &text[..start], &text[start + len..])
}

fn fnv(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5_u32, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// The listed files under `dir`, as `(source, rel)` with `rel` under
/// `prefix`.
fn collect_import(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) {
    let (folders, files) = children(dir);
    for name in folders {
        collect_import(&dir.join(&name), &join(prefix, &name), out);
    }
    for (name, _) in files {
        out.push((dir.join(&name), join(prefix, &name)));
    }
}

/// Where deleted files go: `$EMBER_TRASH_DIR` if set (tests), else the
/// system trash (`~/.Trash`, or `$XDG_DATA_HOME/Trash/files`), else a
/// `.trash` folder in the project.
pub fn trash_dir(project: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("EMBER_TRASH_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = crate::project::home_dir();
    if cfg!(target_os = "macos")
        && let Some(home) = &home
    {
        return home.join(".Trash");
    }
    if cfg!(all(unix, not(target_os = "macos"))) {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".local/share")));
        if let Some(data) = data {
            return data.join("Trash/files");
        }
    }
    project.join(".trash")
}

/// Move `path` into `trash` under a free name (`name`, `name 2`…).
/// The `.wav` files under `dir` (relative path `prefix`), sorted.
fn collect_wavs(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let (folders, files) = children(dir);
    for name in folders {
        collect_wavs(&dir.join(&name), &join(prefix, &name), out);
    }
    out.extend(
        files
            .into_iter()
            .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".wav"))
            .map(|(n, _)| join(prefix, &n)),
    );
}

fn move_to_trash(path: &Path, trash: &Path) -> Result<PathBuf, EditorError> {
    std::fs::create_dir_all(trash).map_err(|e| io(&trash.display().to_string(), e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let (base, ext) = match name.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() => (b.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut target = trash.join(&name);
    let mut n = 2;
    while target.exists() {
        target = trash.join(format!("{base} {n}{ext}"));
        n += 1;
    }
    if std::fs::rename(path, &target).is_err() {
        // Another disk: copy, then remove the original.
        copy_all(path, &target)?;
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        removed.map_err(|e| io(&path.display().to_string(), e))?;
    }
    Ok(target)
}

fn copy_all(from: &Path, to: &Path) -> Result<(), EditorError> {
    let err = |e: std::io::Error| io(&from.display().to_string(), e);
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(err)?;
        for entry in std::fs::read_dir(from).map_err(err)?.flatten() {
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ()).map_err(err)
    }
}

/// A PNG's width and height, read from its header (the first 24
/// bytes): what the Project tab shows beside an image.
pub fn png_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    if &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let word = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some((word(16), word(20)))
}

/// A sound's length in seconds and its sample rate, from the file's
/// headers only: a WAV's format chunk, an Ogg Vorbis file's first page
/// and the granule position of its last page. `None` when it cannot be
/// told cheaply.
pub fn sound_info(path: &Path) -> Option<(f32, u32)> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "wav" => {
            let reader = hound::WavReader::open(path).ok()?;
            let rate = reader.spec().sample_rate;
            (rate > 0).then(|| (reader.duration() as f32 / rate as f32, rate))
        }
        "ogg" => ogg_info(path),
        _ => None,
    }
}

/// The length and rate of an Ogg Vorbis file: the identification
/// header gives the rate, the last page's granule position the samples.
fn ogg_info(path: &Path) -> Option<(f32, u32)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = vec![0u8; 512];
    let n = file.read(&mut head).ok()?;
    head.truncate(n);
    let at = head.windows(7).position(|w| w == b"\x01vorbis")?;
    // After the tag: version (4 bytes), channels (1), rate (4).
    let r = head.get(at + 12..at + 16)?;
    let rate = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
    let len = file.seek(SeekFrom::End(0)).ok()?;
    let tail_len = len.min(65_536);
    file.seek(SeekFrom::Start(len - tail_len)).ok()?;
    let mut tail = vec![0u8; tail_len as usize];
    file.read_exact(&mut tail).ok()?;
    let page = tail.windows(4).rposition(|w| w == b"OggS")?;
    let g = tail.get(page + 6..page + 14)?;
    let samples = u64::from_le_bytes([g[0], g[1], g[2], g[3], g[4], g[5], g[6], g[7]]);
    (rate > 0 && samples != u64::MAX).then(|| (samples as f32 / rate as f32, rate))
}

/// Show `path` in the system's file manager (Finder, Explorer, or the
/// folder holding it elsewhere).
pub fn reveal(path: &Path) -> Result<(), EditorError> {
    use std::process::Command;
    let spawned = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn()
    } else if cfg!(windows) {
        Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
    } else {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        Command::new("xdg-open").arg(dir).spawn()
    };
    spawned
        .map(|_| ())
        .map_err(|e| io(&path.display().to_string(), e))
}

/// Open `path` in the system's app for it (a `.luau` in the user's code
/// editor, E5).
pub fn open_outside(path: &Path) -> Result<(), EditorError> {
    use std::process::Command;
    let spawned = if cfg!(target_os = "macos") {
        Command::new("open").arg(path).spawn()
    } else if cfg!(windows) {
        Command::new("cmd")
            .arg("/C")
            .arg("start")
            .arg("")
            .arg(path)
            .spawn()
    } else {
        Command::new("xdg-open").arg(path).spawn()
    };
    spawned
        .map(|_| ())
        .map_err(|e| io(&path.display().to_string(), e))
}
