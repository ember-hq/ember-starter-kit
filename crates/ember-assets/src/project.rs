//! A game as a project folder (ADR-067): `game.eproject` at its root
//! names the game, its window, its first scene and its action map.
//!
//! ```text
//! <game>/
//!   game.eproject     this file (RON)
//!   scenes/*.escene   the trees
//!   assets/           textures, sounds, fonts, tile sets
//!   actions.ron       the input action map (ADR-052)
//! ```
//!
//! Paths in the file are relative to the folder, `/`-separated, with no
//! `.` or `..`. A [`ProjectSource`] reads the folder: [`DirSource`] from
//! the disk, [`MemorySource`] from files already in memory (tests, and
//! the web, where there is no filesystem). [`Project::open`] reads the
//! project file and the files it names; building the tree from them is
//! the facade's job (`ember::run_project`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use ember_core::Image;

use crate::AssetError;
use crate::asset::decode_png;
use crate::server::normalize;

/// The project file's name, at the folder's root.
pub const PROJECT_FILE: &str = "game.eproject";

/// The version of the project format this build reads and writes.
pub const PROJECT_FORMAT: u32 = 1;

/// The contents of `game.eproject`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// The project format; [`PROJECT_FORMAT`] today.
    #[serde(default = "default_format")]
    pub format: u32,
    /// The game's name, as players read it.
    pub name: String,
    /// Lowercase letters, digits and `-`: save files and builds use it.
    pub slug: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub window: ProjectWindow,
    /// The `.escene` the game starts on.
    pub main_scene: String,
    /// The action map (`.ron`, ADR-052), if the game has one.
    #[serde(default)]
    pub actions: Option<String>,
    /// The window icon (`.png`), if any.
    #[serde(default)]
    pub icon: Option<String>,
}

/// How the game's window opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectWindow {
    /// The title bar; the project's `name` when `None`.
    pub title: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Draw on a fixed canvas, letterboxed into the window (ADR-041).
    pub virtual_resolution: Option<(u32, u32)>,
    pub high_dpi: bool,
    pub resizable: bool,
}

impl Default for ProjectWindow {
    fn default() -> Self {
        Self {
            title: None,
            width: 800,
            height: 600,
            virtual_resolution: None,
            high_dpi: false,
            resizable: true,
        }
    }
}

fn default_format() -> u32 {
    PROJECT_FORMAT
}

fn default_version() -> String {
    "0.1.0".into()
}

impl Project {
    /// A project named `name` starting on `main_scene`, with the default
    /// window.
    pub fn new(name: &str, slug: &str, main_scene: &str) -> Self {
        Self {
            format: PROJECT_FORMAT,
            name: name.into(),
            slug: slug.into(),
            version: default_version(),
            window: ProjectWindow::default(),
            main_scene: main_scene.into(),
            actions: None,
            icon: None,
        }
    }

    /// Parse and [`validate`](Self::validate) a project file.
    pub fn from_ron(text: &str) -> Result<Self, AssetError> {
        let project: Self =
            ron::from_str(text).map_err(|e| AssetError::Parse(format!("{PROJECT_FILE}: {e}")))?;
        project.validate()?;
        Ok(project)
    }

    /// The project file's text (`\n` line ends on every platform).
    pub fn to_ron(&self) -> String {
        let mut text = ron::ser::to_string_pretty(
            self,
            ron::ser::PrettyConfig::default().new_line("\n".into()),
        )
        .expect("a project serializes");
        text.push('\n');
        text
    }

    /// The window's title: `window.title`, else the name.
    pub fn title(&self) -> &str {
        self.window.title.as_deref().unwrap_or(&self.name)
    }

    /// Check what the file can get wrong on its own: the format, the
    /// slug, the window size, and that each path is relative and has the
    /// right extension. Whether the files exist is [`Project::open`]'s.
    pub fn validate(&self) -> Result<(), AssetError> {
        let bad = |m: String| Err(AssetError::Parse(format!("{PROJECT_FILE}: {m}")));
        if self.format == 0 || self.format > PROJECT_FORMAT {
            return bad(format!(
                "format {} (this build reads up to {PROJECT_FORMAT})",
                self.format
            ));
        }
        if self.name.trim().is_empty() {
            return bad("`name` is empty".into());
        }
        if !is_slug(&self.slug) {
            return bad(format!(
                "`slug` {:?} must be lowercase letters, digits and `-`",
                self.slug
            ));
        }
        let w = &self.window;
        if w.width == 0 || w.height == 0 {
            return bad("the window needs a width and a height".into());
        }
        if let Some((vw, vh)) = w.virtual_resolution
            && (vw == 0 || vh == 0)
        {
            return bad("`virtual_resolution` needs a width and a height".into());
        }
        check_path("main_scene", &self.main_scene, "escene")?;
        if let Some(p) = &self.actions {
            check_path("actions", p, "ron")?;
        }
        if let Some(p) = &self.icon {
            check_path("icon", p, "png")?;
        }
        Ok(())
    }

    /// Read `game.eproject` from `source`, then the files it names: the
    /// main scene's text, the action map's text and the icon.
    pub fn open(source: &dyn ProjectSource) -> Result<OpenProject, AssetError> {
        let project = Self::from_ron(&source.read_text(PROJECT_FILE)?)?;
        let main_scene = source.read_text(&project.main_scene)?;
        let actions = match &project.actions {
            Some(p) => Some(source.read_text(p)?),
            None => None,
        };
        let icon = match &project.icon {
            Some(p) => Some(
                decode_png(&source.read(p)?).map_err(|e| AssetError::Parse(format!("{p}: {e}")))?,
            ),
            None => None,
        };
        Ok(OpenProject {
            project,
            main_scene,
            actions,
            icon,
        })
    }
}

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_path(field: &str, path: &str, ext: &str) -> Result<(), AssetError> {
    if path.contains('\\') {
        return Err(AssetError::Parse(format!(
            "{PROJECT_FILE}: `{field}` {path:?} must use `/`, on every platform"
        )));
    }
    let key = normalize(path).map_err(|_| {
        AssetError::Parse(format!(
            "{PROJECT_FILE}: `{field}` {path:?} must be relative, with no `.` or `..`"
        ))
    })?;
    if key != path {
        return Err(AssetError::Parse(format!(
            "{PROJECT_FILE}: `{field}` {path:?} must use `/` (write {key:?})"
        )));
    }
    let ok = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if !ok {
        return Err(AssetError::Parse(format!(
            "{PROJECT_FILE}: `{field}` {path:?} must be a .{ext} file"
        )));
    }
    Ok(())
}

/// The list of a project's files, one path per line, that a web build
/// writes next to the project: the web player fetches it first, then
/// every file it lists (the web cannot list a folder).
pub const PROJECT_INDEX: &str = "project.files";

/// Every file under `root`, as project paths, sorted: what goes in
/// [`PROJECT_INDEX`]. Hidden files and folders (`.git`, `.DS_Store`)
/// and the index itself are left out.
pub fn index_files(root: &Path) -> Result<Vec<String>, AssetError> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), AssetError> {
        let entries = std::fs::read_dir(dir)
            .map_err(|e| AssetError::Io(format!("{}: {e}", dir.display())))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out)?;
            } else if let Ok(rel) = path.strip_prefix(root) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if rel != PROJECT_INDEX {
                    out.push(rel);
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort();
    Ok(out)
}

/// The paths in an index's text: one per line, blank lines and `#`
/// comments skipped, each checked like a project path.
pub fn parse_index(text: &str) -> Result<Vec<String>, AssetError> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            normalize(l).map_err(|_| AssetError::Parse(format!("{PROJECT_INDEX}: bad path {l:?}")))
        })
        .collect()
}

/// A project file and the files it names, read.
#[derive(Debug, Clone)]
pub struct OpenProject {
    pub project: Project,
    /// The main scene's `.escene` text.
    pub main_scene: String,
    /// The action map's text, if the project names one.
    pub actions: Option<String>,
    /// The icon, decoded, if the project names one.
    pub icon: Option<Image>,
}

/// Where a project's files are read from. Paths are the project's own:
/// relative to its folder, `/`-separated.
pub trait ProjectSource: Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>, AssetError>;

    /// When the file last changed, for hot reload (`None`: never
    /// reloads).
    fn modified(&self, _path: &str) -> Option<SystemTime> {
        None
    }

    /// Write a file (the `AssetServer` saves its `uid_registry.ron`).
    /// A source that cannot write ignores it.
    fn write(&self, _path: &str, _bytes: &[u8]) -> Result<(), AssetError> {
        Ok(())
    }

    /// [`read`](Self::read) as UTF-8.
    fn read_text(&self, path: &str) -> Result<String, AssetError> {
        String::from_utf8(self.read(path)?)
            .map_err(|_| AssetError::Parse(format!("{path}: not UTF-8")))
    }
}

/// A project folder on the disk.
#[derive(Debug, Clone)]
pub struct DirSource {
    root: PathBuf,
}

impl DirSource {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl ProjectSource for DirSource {
    fn read(&self, path: &str) -> Result<Vec<u8>, AssetError> {
        let key = normalize(path)?;
        std::fs::read(self.root.join(&key)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => AssetError::NotFound(key),
            _ => AssetError::Io(format!("{key}: {e}")),
        })
    }

    fn modified(&self, path: &str) -> Option<SystemTime> {
        std::fs::metadata(self.root.join(normalize(path).ok()?))
            .ok()?
            .modified()
            .ok()
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), AssetError> {
        let key = normalize(path)?;
        std::fs::write(self.root.join(&key), bytes)
            .map_err(|e| AssetError::Io(format!("{key}: {e}")))
    }
}

/// A project held in memory: path → bytes.
#[derive(Debug, Clone, Default)]
pub struct MemorySource {
    files: HashMap<String, Vec<u8>>,
}

impl MemorySource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add (or replace) the file at `path`.
    pub fn with(mut self, path: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.insert(path, bytes);
        self
    }

    pub fn insert(&mut self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.to_string(), bytes.into());
    }
}

impl ProjectSource for MemorySource {
    fn read(&self, path: &str) -> Result<Vec<u8>, AssetError> {
        let key = normalize(path)?;
        self.files
            .get(&key)
            .cloned()
            .ok_or(AssetError::NotFound(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str =
        r#"(name: "Coin Run", slug: "coin-run", main_scene: "scenes/main.escene")"#;

    #[test]
    fn a_minimal_file_gets_the_defaults() {
        let p = Project::from_ron(MINIMAL).unwrap();
        assert_eq!(
            p,
            Project::new("Coin Run", "coin-run", "scenes/main.escene")
        );
        assert_eq!(p.title(), "Coin Run");
        assert_eq!((p.window.width, p.window.height), (800, 600));
    }

    #[test]
    fn a_project_survives_a_round_trip() {
        let mut p = Project::new("Moon Gate", "moon-gate", "scenes/main.escene");
        p.window = ProjectWindow {
            title: Some("Moon Gate - Powered by Ember".into()),
            width: 960,
            height: 640,
            virtual_resolution: Some((960, 640)),
            high_dpi: true,
            resizable: false,
        };
        p.actions = Some("actions.ron".into());
        p.icon = Some("assets/icon.png".into());
        let text = p.to_ron();
        assert!(!text.contains('\r'));
        assert_eq!(Project::from_ron(&text).unwrap(), p);
    }

    #[test]
    fn validation_names_what_is_wrong() {
        let err = |text: &str| Project::from_ron(text).unwrap_err().to_string();
        assert!(err(r#"(name: "A", slug: "Bad Slug", main_scene: "a.escene")"#).contains("slug"));
        assert!(err(r#"(name: " ", slug: "a", main_scene: "a.escene")"#).contains("name"));
        assert!(err(r#"(name: "A", slug: "a", main_scene: "../a.escene")"#).contains("relative"));
        assert!(err(r#"(name: "A", slug: "a", main_scene: "/a.escene")"#).contains("relative"));
        assert!(err(r#"(name: "A", slug: "a", main_scene: "a.ron")"#).contains(".escene"));
        assert!(err(r#"(name: "A", slug: "a", main_scene: "scenes\\a.escene")"#).contains("`/`"));
        assert!(
            err(r#"(name: "A", slug: "a", main_scene: "a.escene", actions: Some("a.txt"))"#)
                .contains(".ron")
        );
        assert!(
            err(r#"(name: "A", slug: "a", main_scene: "a.escene", window: (width: 0))"#)
                .contains("width")
        );
        assert!(
            err(r#"(format: 9, name: "A", slug: "a", main_scene: "a.escene")"#)
                .contains("format 9")
        );
        assert!(err("(name: 3)").contains(PROJECT_FILE));
    }

    #[test]
    fn open_reads_the_files_the_project_names() {
        let src = MemorySource::new()
            .with(
                PROJECT_FILE,
                r#"(name: "A", slug: "a", main_scene: "scenes/main.escene", actions: Some("actions.ron"))"#,
            )
            .with("scenes/main.escene", "(scene)")
            .with("actions.ron", "(actions)");
        let open = Project::open(&src).unwrap();
        assert_eq!(open.main_scene, "(scene)");
        assert_eq!(open.actions.as_deref(), Some("(actions)"));
        assert_eq!(open.icon, None);
    }

    #[test]
    fn open_fails_on_a_missing_file() {
        let src = MemorySource::new().with(PROJECT_FILE, MINIMAL);
        assert_eq!(
            Project::open(&src).unwrap_err(),
            AssetError::NotFound("scenes/main.escene".into())
        );
        assert_eq!(
            Project::open(&MemorySource::new()).unwrap_err(),
            AssetError::NotFound(PROJECT_FILE.into())
        );
    }

    struct Note(String);

    impl crate::Asset for Note {
        fn extensions() -> &'static [&'static str] {
            &["txt"]
        }
        fn load(bytes: &[u8], _: &mut crate::AssetLoadContext) -> Result<Self, AssetError> {
            Ok(Self(String::from_utf8_lossy(bytes).into_owned()))
        }
    }

    #[test]
    fn an_asset_server_reads_a_project_held_in_memory() {
        let src = MemorySource::new().with("notes/a.txt", "hello").with(
            "uid_registry.ron",
            r#"(assets: {"notes/a.txt": "uid://note_a"})"#,
        );
        let assets = crate::AssetServer::from_source(src).unwrap();
        let note = assets.load::<Note>("notes/a.txt").unwrap();
        assert_eq!(note.get().0, "hello");
        assert_eq!(note.uid().as_str(), "uid://note_a");
        assert!(matches!(
            assets.load::<Note>("notes/b.txt"),
            Err(AssetError::NotFound(_))
        ));
        // A new file gets a uid; the memory source ignores the save.
        let fresh = MemorySource::new().with("b.txt", "b");
        let assets = crate::AssetServer::from_source(fresh).unwrap();
        assert!(assets.load::<Note>("b.txt").is_ok());
    }

    #[test]
    fn an_index_lists_the_folder_and_parses_back() {
        let dir = std::env::temp_dir().join(format!("ember-index-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        for f in [
            PROJECT_FILE,
            "scenes/main.escene",
            ".git/HEAD",
            ".DS_Store",
            PROJECT_INDEX,
        ] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let files = index_files(&dir).unwrap();
        assert_eq!(
            files,
            vec![PROJECT_FILE.to_string(), "scenes/main.escene".into()]
        );
        let text = format!("# made by the build\n{}\n\n", files.join("\n"));
        assert_eq!(parse_index(&text).unwrap(), files);
        assert!(parse_index("../secret").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_dir_source_reads_from_its_folder() {
        let dir = std::env::temp_dir().join(format!("ember-project-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(dir.join(PROJECT_FILE), MINIMAL).unwrap();
        std::fs::write(dir.join("scenes/main.escene"), "(scene)").unwrap();
        let open = Project::open(&DirSource::new(&dir)).unwrap();
        assert_eq!(open.project.slug, "coin-run");
        assert_eq!(open.main_scene, "(scene)");
        assert!(matches!(
            DirSource::new(&dir).read("../escape"),
            Err(AssetError::InvalidPath(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
