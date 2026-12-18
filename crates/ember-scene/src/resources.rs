//! The resources a built-in node names by path, attached after a scene
//! is built (ADR-067): a `TileMap`'s tile set and an `AnimatedSprite`'s
//! frames, loaded through the `AssetServer`. A game that attaches its own
//! (Moon Gate's procedural tile set) is left alone: only nodes with a
//! path and nothing attached are filled in.
//!
//! The data only. Atlas and sheet textures need a `RenderingServer`;
//! they come with the node library (ADR-069, round N1).

use std::sync::Arc;

use ember_assets::AssetServer;

use crate::{AnimatedSprite, NodeId, NodeTree, SpriteFrames, TileMap, TileSet};

/// Attach what `root` and its descendants name, through `assets`.
/// Returns the paths that failed, with why; the nodes stay without.
pub fn attach_resources(tree: &mut NodeTree, root: NodeId, assets: &AssetServer) -> Vec<String> {
    let ids: Vec<NodeId> = std::iter::once(root)
        .chain(tree.descendants(root))
        .collect();
    let mut failed = Vec::new();
    for id in ids {
        if let Some(map) = tree.get_as::<TileMap>(id)
            && map.tile_set().is_none()
            && !map.tile_set_path.is_empty()
        {
            let path = map.tile_set_path.clone();
            match assets.load::<TileSet>(&path) {
                Ok(set) => {
                    let set = Arc::new(set.get().clone());
                    if let Some(map) = tree.get_as_mut::<TileMap>(id) {
                        map.set_tile_set(set);
                    }
                }
                Err(e) => failed.push(format!("{path}: {e}")),
            }
        }
        if let Some(sprite) = tree.get_as::<AnimatedSprite>(id)
            && sprite.frames().is_none()
            && !sprite.frames_path.is_empty()
        {
            let path = sprite.frames_path.clone();
            match assets.load::<SpriteFrames>(&path) {
                Ok(frames) => {
                    let frames = Arc::new(frames.get().clone());
                    if let Some(sprite) = tree.get_as_mut::<AnimatedSprite>(id) {
                        sprite.attach_frames(frames);
                    }
                }
                Err(e) => failed.push(format!("{path}: {e}")),
            }
        }
    }
    failed
}
