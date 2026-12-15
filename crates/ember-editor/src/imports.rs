//! Import settings (F3): how the editor uses an image or a sound when
//! it makes a node from it. They live in `import.ron` at the project's
//! root, by path, and move or go with their file:
//!
//! ```ron
//! {
//!     "sprites/spark.png": Image(filter: Nearest),
//!     "sfx/fire.ogg": Sound(volume: 0.6, looping: true),
//! }
//! ```
//!
//! An image dropped on the preview becomes a `Sprite` with its filter;
//! a sound becomes an `AudioPlayer` at its volume, or a `MusicPlayer`
//! when it loops, and the Project tab's Play uses the volume. A file
//! with no entry uses [`ImportSetting::default_for`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The settings file, at the project's root.
pub const IMPORT_FILE: &str = "import.ron";

/// How a texture is sampled when scaled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Filter {
    /// Sharp pixels: pixel art.
    Nearest,
    /// Smooth.
    Linear,
}

impl Filter {
    pub fn name(self) -> &'static str {
        match self {
            Self::Nearest => "Nearest",
            Self::Linear => "Linear",
        }
    }

    pub fn texture(self) -> ember_servers::TextureFilter {
        match self {
            Self::Nearest => ember_servers::TextureFilter::Nearest,
            Self::Linear => ember_servers::TextureFilter::Linear,
        }
    }
}

/// One file's settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ImportSetting {
    Image { filter: Filter },
    Sound { volume: f32, looping: bool },
}

// Volumes are kept in 0..=1 (never NaN), so equality is total.
impl Eq for ImportSetting {}

impl ImportSetting {
    /// What a file of `kind` uses with no entry: an image is sharp
    /// (Ember games are pixel art first), a sound plays once at full
    /// volume. `None` for other kinds.
    pub fn default_for(kind: crate::files::FileKind) -> Option<Self> {
        use crate::files::FileKind;
        match kind {
            FileKind::Image => Some(Self::Image {
                filter: Filter::Nearest,
            }),
            FileKind::Sound => Some(Self::Sound {
                volume: 1.0,
                looping: false,
            }),
            _ => None,
        }
    }
}

/// Every file's settings, by path.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ImportSettings {
    pub files: BTreeMap<String, ImportSetting>,
}

impl ImportSettings {
    /// Read `import.ron` in `root`; none (or a broken one) reads empty.
    pub fn load(root: &Path) -> Self {
        std::fs::read_to_string(root.join(IMPORT_FILE))
            .ok()
            .and_then(|text| ron::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Write `import.ron` in `root`, or remove it when empty.
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let file = root.join(IMPORT_FILE);
        if self.files.is_empty() {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let text = ron::ser::to_string_pretty(
            self,
            ron::ser::PrettyConfig::default().new_line("\n".into()),
        )
        .map_err(std::io::Error::other)?;
        std::fs::write(file, text + "\n")
    }

    /// `rel`'s settings, or its kind's default.
    pub fn get(&self, rel: &str) -> Option<ImportSetting> {
        self.files
            .get(rel)
            .copied()
            .or_else(|| crate::files::FileKind::of_name(rel).and_then(ImportSetting::default_for))
    }

    /// Move the entries of `from` (and, for a folder, under it) to `to`.
    /// Returns how many moved.
    pub fn rename(&mut self, from: &str, to: &str, folder: bool) -> usize {
        let moved: Vec<String> = self
            .files
            .keys()
            .filter(|p| *p == from || (folder && p.starts_with(&format!("{from}/"))))
            .cloned()
            .collect();
        for p in &moved {
            if let Some(s) = self.files.remove(p) {
                self.files.insert(format!("{to}{}", &p[from.len()..]), s);
            }
        }
        moved.len()
    }

    /// Drop the entries of `rel` (and under it, for a folder).
    pub fn remove(&mut self, rel: &str, folder: bool) -> usize {
        let before = self.files.len();
        self.files
            .retain(|p, _| !(p == rel || (folder && p.starts_with(&format!("{rel}/")))));
        before - self.files.len()
    }
}
