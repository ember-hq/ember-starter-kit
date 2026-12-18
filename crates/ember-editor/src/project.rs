//! Making and opening games (E1, ADR-071): the templates a new game
//! starts from, the New Game form's checks, and opening a project
//! folder (`game.eproject`) in the editor. No window: the start screen
//! ([`crate::app::start`]) and the tests drive it.
//!
//! A template is a small project folder embedded in the editor
//! (`crates/ember-editor/templates/<id>/`), valid as it is: the player
//! can run it straight from the source tree. Creating a game copies it
//! into a hidden folder next to the target, rewrites `game.eproject`
//! (name, slug, window) and the scenes' uids, then renames the folder
//! into place, so a failed creation never leaves half a game behind.

use crate::app::EditorApp;
use crate::{Document, EditorError};
use ember_assets::AssetServer;
use ember_assets::project::{PROJECT_FILE, Project};
use ember_core::ClassDB;
use ember_input::ActionMap;
use glam::Vec2;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A game to start from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    /// Its folder under `templates/`.
    pub id: &'static str,
    pub name: &'static str,
    /// One line, under the name in the New Game form.
    pub description: &'static str,
    /// `(path in the project, contents)`.
    pub files: &'static [(&'static str, &'static [u8])],
}

macro_rules! template_files {
    ($id:literal: $($path:literal),+ $(,)?) => {
        &[$(($path, include_bytes!(concat!("../templates/", $id, "/", $path)))),+]
    };
}

/// Every template, in the order the New Game form lists them.
pub const TEMPLATES: &[Template] = &[
    Template {
        id: "empty",
        name: "Empty",
        description: "A Node2D and a camera: start from nothing.",
        files: template_files!("empty": "game.eproject", "actions.ron", "scenes/main.escene"),
    },
    Template {
        id: "platformer",
        name: "Platformer",
        description: "A player that runs and jumps on a tile floor, and a camera following it.",
        files: template_files!(
            "platformer":
            "game.eproject",
            "actions.ron",
            "scenes/main.escene",
            "scripts/player.luau",
            "tiles/ground.etileset",
        ),
    },
];

/// The resolutions the New Game form offers; the third is the default.
pub const RESOLUTIONS: &[(u32, u32)] = &[(320, 180), (640, 360), (960, 540), (1280, 720)];

/// The default game name.
pub const DEFAULT_NAME: &str = "My Game";
/// Longest game name, in characters.
pub const MAX_NAME_LEN: usize = 40;

/// The uid prefix the templates' scenes use, rewritten per game.
const TEMPLATE_UID: &str = "uid://my_game_";

/// The Empty template's camera, at the middle of the default 960×540
/// canvas: rewritten to the middle of the game's own.
const TEMPLATE_CAMERA: &str = "\"position\": Vec2(480.0, 270.0)";

/// The New Game form's values.
#[derive(Debug, Clone, PartialEq)]
pub struct NewGame {
    pub name: String,
    pub slug: String,
    /// The folder the game's folder goes in.
    pub location: PathBuf,
    /// An index into [`TEMPLATES`].
    pub template: usize,
    /// The canvas the game draws on (its virtual resolution).
    pub resolution: (u32, u32),
    /// Pixel art: tile sets and sprites sample `Nearest`; else `Linear`.
    pub pixel: bool,
}

/// What the slug field shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlugState {
    Ok,
    /// Not `[a-z0-9-]+`.
    Invalid,
    /// `location/slug` is already there.
    Exists,
}

impl NewGame {
    /// The form as it opens: "My Game", the Empty template, 960×540.
    pub fn new(location: impl Into<PathBuf>) -> Self {
        let mut game = Self {
            name: DEFAULT_NAME.into(),
            slug: slugify(DEFAULT_NAME),
            location: location.into(),
            template: 0,
            resolution: RESOLUTIONS[2],
            pixel: false,
        };
        game.pixel = pixel_by_default(game.resolution);
        game
    }

    /// The folder the game will be created in.
    pub fn path(&self) -> PathBuf {
        self.location.join(&self.slug)
    }

    pub fn slug_state(&self) -> SlugState {
        if !is_slug(&self.slug) {
            SlugState::Invalid
        } else if self.path().exists() {
            SlugState::Exists
        } else {
            SlugState::Ok
        }
    }

    /// Why Create is disabled, or `None` when the game can be created.
    pub fn problem(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Some("Give the game a name".into());
        }
        if name.chars().count() > MAX_NAME_LEN {
            return Some(format!("The name is longer than {MAX_NAME_LEN} characters"));
        }
        match self.slug_state() {
            SlugState::Invalid => {
                return Some("The slug takes lowercase letters, digits and `-`".into());
            }
            SlugState::Exists => {
                return Some(format!("{} already exists", self.path().display()));
            }
            SlugState::Ok => {}
        }
        if self.location.as_os_str().is_empty() {
            return Some("Choose where to create the game".into());
        }
        if self.location.exists() && !self.location.is_dir() {
            return Some(format!("{} is not a folder", self.location.display()));
        }
        let (w, h) = self.resolution;
        if !(16..=7680).contains(&w) || !(16..=4320).contains(&h) {
            return Some("The resolution goes from 16×16 to 7680×4320".into());
        }
        if TEMPLATES.get(self.template).is_none() {
            return Some("Pick a template".into());
        }
        None
    }

    /// The `game.eproject` the game gets: the template's, with this
    /// name, slug and window.
    pub fn project(&self) -> Result<Project, EditorError> {
        let template = TEMPLATES
            .get(self.template)
            .ok_or_else(|| EditorError::Io("no such template".into()))?;
        let text = template_text(template, PROJECT_FILE)?;
        let mut project = Project::from_ron(&text).map_err(|e| EditorError::Io(e.to_string()))?;
        project.name = self.name.trim().into();
        project.slug = self.slug.clone();
        let (w, h) = self.resolution;
        let scale = window_scale(self.resolution);
        project.window.width = w * scale;
        project.window.height = h * scale;
        project.window.virtual_resolution = Some((w, h));
        Ok(project)
    }

    /// Write the game: the template's files into a hidden folder next to
    /// [`path`](Self::path), then rename it into place. Returns the new
    /// folder. Nothing is left behind on error.
    pub fn create(&self) -> Result<PathBuf, EditorError> {
        if let Some(problem) = self.problem() {
            return Err(EditorError::Io(problem));
        }
        let io = |what: &str, e: std::io::Error| EditorError::Io(format!("{what}: {e}"));
        let template = &TEMPLATES[self.template];
        let project = self.project()?;
        std::fs::create_dir_all(&self.location)
            .map_err(|e| io(&self.location.display().to_string(), e))?;
        let target = self.path();
        let temp = self
            .location
            .join(format!(".{}.creating-{}", self.slug, std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let written = (|| {
            for (rel, bytes) in template.files {
                let path = temp.join(rel);
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| io(rel, e))?;
                }
                let bytes = self.rewrite(rel, bytes, &project);
                std::fs::write(&path, bytes).map_err(|e| io(rel, e))?;
            }
            if target.exists() {
                return Err(EditorError::Io(format!(
                    "{} already exists",
                    target.display()
                )));
            }
            std::fs::rename(&temp, &target).map_err(|e| io(&target.display().to_string(), e))
        })();
        if written.is_err() {
            let _ = std::fs::remove_dir_all(&temp);
        }
        written.map(|()| target)
    }

    /// A template file as this game writes it.
    fn rewrite(&self, rel: &str, bytes: &[u8], project: &Project) -> Vec<u8> {
        if rel == PROJECT_FILE {
            let header = format!("// {}: made with the Ember editor.\n", project.name);
            return (header + &project.to_ron()).into_bytes();
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            return bytes.to_vec();
        };
        let text = if rel.ends_with(".escene") {
            let (w, h) = self.resolution;
            text.replace(
                TEMPLATE_UID,
                &format!("uid://{}_", self.slug.replace('-', "_")),
            )
            // A camera looks at the middle of the screen: where the
            // template's sits, for this game's canvas, so the game shows
            // what the scene view frames.
            .replace(
                TEMPLATE_CAMERA,
                &format!(
                    "\"position\": Vec2({:.1}, {:.1})",
                    w as f32 / 2.0,
                    h as f32 / 2.0
                ),
            )
        } else if rel.ends_with(".etileset") || rel.ends_with(".esprites") {
            let (from, to) = if self.pixel {
                ("filter: Linear", "filter: Nearest")
            } else {
                ("filter: Nearest", "filter: Linear")
            };
            text.replace(from, to)
        } else {
            text.to_string()
        };
        text.into_bytes()
    }
}

fn template_text(template: &Template, rel: &str) -> Result<String, EditorError> {
    template
        .files
        .iter()
        .find(|(p, _)| *p == rel)
        .and_then(|(_, b)| std::str::from_utf8(b).ok())
        .map(str::to_string)
        .ok_or_else(|| EditorError::Io(format!("template {}: no {rel}", template.id)))
}

/// Pixel art by default for small canvases (up to 640 wide).
pub fn pixel_by_default((w, _): (u32, u32)) -> bool {
    w <= 640
}

/// The window opens at the canvas times this: at least 960 wide where
/// a whole multiple allows it.
pub fn window_scale((w, _): (u32, u32)) -> u32 {
    (960 / w.max(1)).max(1)
}

/// The slug a name suggests: lowercase, words joined by `-`, other
/// characters dropped ("My Game!" → "my-game").
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_string()
}

/// `[a-z0-9-]+`, as `game.eproject` wants it.
pub fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The user's home folder, if the environment names it.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Where new games go when nothing else was chosen: `~/EmberGames`.
pub fn default_location() -> PathBuf {
    home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("EmberGames")
}

/// The project folder `path` names: a folder holding `game.eproject`,
/// or that file itself.
pub fn project_dir(path: &Path) -> Option<PathBuf> {
    if path.is_dir() && path.join(PROJECT_FILE).is_file() {
        return Some(path.to_path_buf());
    }
    if path.file_name().is_some_and(|n| n == PROJECT_FILE) && path.is_file() {
        return path.parent().map(Path::to_path_buf);
    }
    None
}

/// A project read for the editor: its file, folder and main scene.
pub struct OpenedProject {
    pub project: Project,
    pub dir: PathBuf,
    pub app: EditorApp,
}

/// Open the project folder `dir` in an `EditorApp`: its main scene,
/// with the game's canvas size and action map (ADR-067).
pub fn open_project(dir: &Path, classes: Arc<ClassDB>) -> Result<OpenedProject, EditorError> {
    open_project_on(dir, None, classes)
}

/// The project folder `scene` is in: the nearest folder above it that
/// holds a `game.eproject`.
pub fn project_of_scene(scene: &Path) -> Option<PathBuf> {
    let scene = scene.canonicalize().ok()?;
    scene.ancestors().skip(1).find_map(project_dir)
}

/// [`open_project`], showing `scene` instead of the main scene
/// (`None`: the main scene).
pub fn open_project_on(
    dir: &Path,
    scene: Option<&Path>,
    classes: Arc<ClassDB>,
) -> Result<OpenedProject, EditorError> {
    let dir = project_dir(dir).ok_or_else(|| {
        EditorError::Io(format!(
            "{}: no {PROJECT_FILE} in this folder",
            dir.display()
        ))
    })?;
    let read = |rel: &str| {
        std::fs::read_to_string(dir.join(rel)).map_err(|e| EditorError::Io(format!("{rel}: {e}")))
    };
    let project =
        Project::from_ron(&read(PROJECT_FILE)?).map_err(|e| EditorError::Io(e.to_string()))?;
    let actions = match &project.actions {
        Some(rel) => Some(
            ActionMap::from_ron(&read(rel)?).map_err(|e| EditorError::Io(format!("{rel}: {e}")))?,
        ),
        None => None,
    };
    let scene = scene.map_or_else(|| dir.join(&project.main_scene), Path::to_path_buf);
    // In a project, `instance:` paths are relative to the project folder,
    // as the player reads them (ADR-067, ADR-072).
    let assets = AssetServer::new(&dir).map_err(|e| EditorError::Io(e.to_string()))?;
    let doc = Document::open_with(&scene, classes, assets)?;
    let (w, h) = project
        .window
        .virtual_resolution
        .unwrap_or((project.window.width, project.window.height));
    let app = EditorApp::new(doc)
        .with_viewport(Some(Vec2::new(w as f32, h as f32)))
        .with_sharp_pixels(
            project.window.sharp_pixels && project.window.virtual_resolution.is_some(),
        )
        .with_action_map(actions)
        .with_project(dir.clone(), project.name.clone());
    Ok(OpenedProject { project, dir, app })
}
