//! Nodes locked in the scene view (v0.4 D7.5): a locked node cannot be
//! picked or dragged in the edit view; the tree still selects it.
//!
//! A lock is the editor's, never the game's: it is not written into
//! the scene. The locks are kept per scene file (its full path, so per
//! project too) as node paths (`Player/Gun`, `.` for the root) in the
//! editor's config folder (`scene-locks`, with `ember_assets` storage
//! like the recent games, ADR-058).

use ember_assets::storage::Storage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The storage key of the locks.
const KEY: &str = "scene-locks";

/// Locked node paths, by scene file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneLocks {
    #[serde(default)]
    pub scenes: BTreeMap<String, BTreeSet<String>>,
}

impl SceneLocks {
    /// The locks in `store`, or none.
    pub fn load(store: &Storage) -> Self {
        store.load(KEY).unwrap_or_default()
    }

    pub fn save(&self, store: &Storage) -> bool {
        store.save(KEY, self)
    }

    pub fn is_locked(&self, scene: &str, path: &str) -> bool {
        self.scenes.get(scene).is_some_and(|s| s.contains(path))
    }

    /// Lock `path` in `scene`, or unlock it: `true` when it is locked now.
    pub fn toggle(&mut self, scene: &str, path: &str) -> bool {
        let set = self.scenes.entry(scene.to_string()).or_default();
        let on = if set.remove(path) {
            false
        } else {
            set.insert(path.to_string());
            true
        };
        if set.is_empty() {
            self.scenes.remove(scene);
        }
        on
    }

    /// The locked paths of `scene`.
    pub fn paths(&self, scene: &str) -> impl Iterator<Item = &str> {
        self.scenes
            .get(scene)
            .into_iter()
            .flat_map(|s| s.iter().map(String::as_str))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_toggle_per_scene_and_round_trip() {
        let mut locks = SceneLocks::default();
        assert!(locks.toggle("/game/a.escene", "Player"));
        assert!(locks.is_locked("/game/a.escene", "Player"));
        assert!(!locks.is_locked("/game/b.escene", "Player"));
        let dir = std::env::temp_dir().join(format!("ember-locks-{}", std::process::id()));
        let store = Storage::in_dir("ember-editor", &dir);
        assert!(locks.save(&store));
        assert_eq!(SceneLocks::load(&store), locks);
        assert!(!locks.toggle("/game/a.escene", "Player"));
        assert!(locks.scenes.is_empty(), "an empty scene is forgotten");
        let _ = std::fs::remove_dir_all(dir);
    }
}
