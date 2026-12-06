//! The level scenes: each `.escene` reads back into a
//! board, is solvable in exactly its `par` export, and its pieces are
//! the templates in `scenes/pieces/`. Chapters 1 to 3 are complete.

use ember::prelude::*;
use moon_gate::levels::LEVELS;
use moon_gate::scene::{
    self, BoardError, Courtyard, LEVEL_FILES, PIECE_FILES, Pool, level_text, read_level,
};
use moon_gate::{Game, Level, solve};
use std::path::Path;

fn tree_of(text: &str) -> (NodeTree, NodeId) {
    let mut tree = NodeTree::new();
    let root = PackedScene::from_ron(text)
        .unwrap()
        .instantiate_with(&scene::classes(), scene::pieces(), &mut tree)
        .unwrap();
    tree.set_root(root);
    (tree, root)
}

fn normalized(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Levels per chapter: 8 in the Courtyard, 9 in the Garden, 8 in
/// the Pond: 25 in all.
const CHAPTERS: [(u32, usize); 3] = [(1, 8), (2, 9), (3, 8)];

fn chapter(id: &str) -> u32 {
    id.split('-').next().unwrap().parse().unwrap()
}

#[test]
fn the_three_chapters_are_complete() {
    for (ch, count) in CHAPTERS {
        let ids: Vec<&str> = LEVEL_FILES
            .iter()
            .map(|f| f.id)
            .filter(|id| chapter(id) == ch)
            .collect();
        let expected: Vec<String> = (1..=count).map(|n| format!("{ch}-{n:02}")).collect();
        assert_eq!(ids, expected, "chapter {ch}");
    }
    assert_eq!(LEVEL_FILES.len(), 25);
}

#[test]
fn titles_are_unique_and_name_their_level() {
    let mut seen = std::collections::HashSet::new();
    for (i, file) in LEVEL_FILES.iter().enumerate() {
        let (tree, root) = tree_of(file.text);
        let c = tree.get_as::<Courtyard>(root).unwrap();
        assert!(!c.title.is_empty(), "{}", file.id);
        assert!(
            seen.insert(c.title.clone()),
            "{}: title used twice",
            file.id
        );
        assert_eq!(scene::level_index(&c.title), Some(i), "{}", file.id);
    }
    assert_eq!(scene::level_index("No Such Level"), None);
}

/// Chapter 1 has no stones; in chapter 2 every level needs its stones,
/// in chapter 3 its ink pools: without them it has no solution in par.
/// Pools come in chapter 3 only, bridges in none yet.
#[test]
fn each_chapter_uses_its_pieces() {
    for file in LEVEL_FILES {
        let (tree, root) = tree_of(file.text);
        let (text, _) = level_text(&tree, root).unwrap();
        let level = Level::parse(&text).unwrap();
        let par = tree.get_as::<Courtyard>(root).unwrap().par as usize;
        assert!(
            !text.contains(['=', 'x']),
            "{}: bridges come in a later chapter",
            file.id
        );
        let has_pools = text.contains(|c: char| c.is_ascii_digit());
        assert_eq!(has_pools, chapter(file.id) == 3, "{}: pools", file.id);
        match chapter(file.id) {
            1 => assert!(level.stones().is_empty(), "{}", file.id),
            3 => {
                let dry = text.replace(|c: char| c.is_ascii_digit(), ".");
                if let Some(moves) = solve(&Level::parse(&dry).unwrap()) {
                    assert!(moves.len() > par, "{} is solvable without pools", file.id);
                }
            }
            _ => {
                assert!(!level.stones().is_empty(), "{}", file.id);
                let bare = Level::parse(&text.replace('o', ".")).unwrap();
                if let Some(moves) = solve(&bare) {
                    assert!(moves.len() > par, "{} is solvable without stones", file.id);
                }
            }
        }
    }
}

/// Par grows through a chapter (never drops by more than one).
#[test]
fn par_climbs_through_each_chapter() {
    let pars: Vec<(u32, i32)> = LEVEL_FILES
        .iter()
        .map(|f| {
            let (tree, root) = tree_of(f.text);
            (chapter(f.id), tree.get_as::<Courtyard>(root).unwrap().par)
        })
        .collect();
    for pair in pars.windows(2) {
        let [(c1, p1), (c2, p2)] = [pair[0], pair[1]];
        if c1 == c2 {
            assert!(p2 >= p1 - 1, "{pars:?}");
        }
    }
}

#[test]
fn every_level_is_solvable_in_its_par() {
    for file in LEVEL_FILES {
        let (tree, root) = tree_of(file.text);
        let par = tree.get_as::<Courtyard>(root).unwrap().par;
        let (level, _) = read_level(&tree, root).unwrap_or_else(|e| panic!("{}: {e}", file.id));
        let solution = solve(&level).unwrap_or_else(|| panic!("{} has no solution", file.id));
        assert_eq!(solution.len() as i32, par, "{}: par", file.id);
        let mut game = Game::new(level);
        for dir in solution {
            game.play(dir).unwrap();
        }
        assert!(
            game.is_won() && game.within_par(par as usize),
            "{}",
            file.id
        );
    }
}

#[test]
fn the_files_on_disk_are_the_ones_built_in() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut on_disk: Vec<_> = std::fs::read_dir(crate_dir.join("scenes/levels"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "escene"))
        .collect();
    on_disk.sort();
    let built_in: Vec<_> = LEVEL_FILES.iter().map(|f| crate_dir.join(f.path)).collect();
    assert_eq!(
        on_disk, built_in,
        "every level file is in LEVEL_FILES, in order"
    );
    for f in LEVEL_FILES {
        assert_eq!(
            std::fs::read_to_string(crate_dir.join(f.path)).unwrap(),
            f.text
        );
        assert!(f.path.ends_with(&format!("{}.escene", f.id)));
    }
}

/// The first draft levels that shipped keep their board, name and
/// par (1-01, 1-02, 2-01, 2-02, 3-01, 3-02; the others came from a
/// solver search).
#[test]
fn the_scenes_are_the_g1_draft_boards() {
    let mut shipped = 0;
    for file in LEVEL_FILES {
        let Some(draft) = LEVELS.iter().find(|l| l.id == file.id) else {
            continue;
        };
        shipped += 1;
        let (tree, root) = tree_of(file.text);
        let (text, _) = level_text(&tree, root).unwrap();
        assert_eq!(text, normalized(draft.text), "{}", file.id);
        let courtyard = tree.get_as::<Courtyard>(root).unwrap();
        assert_eq!(courtyard.title, draft.name);
        assert_eq!(courtyard.par as usize, draft.par);
    }
    assert_eq!(shipped, 6);
}

#[test]
fn the_board_is_a_tilemap_with_the_courtyard_tiles() {
    let set = scene::tile_set();
    for file in LEVEL_FILES {
        let (tree, root) = tree_of(file.text);
        let board = tree.find(root, "Board").unwrap();
        let map = tree.get_as::<TileMap>(board).unwrap();
        assert_eq!(map.tile_set_path, "courtyard.etileset");
        assert_eq!(map.cell_size, Vec2::splat(48.0));
        let b = map.bounds();
        assert!(b.x >= 0.0 && b.x + b.w <= scene::CANVAS.x, "{}", file.id);
        assert!(
            b.y >= 80.0 && b.y + b.h <= scene::CANVAS.y - 32.0,
            "{}",
            file.id
        );
        for (_, _, symbol) in map.used_cells() {
            assert!(
                set.tile(symbol).is_some(),
                "{}: `{symbol}` has a tile",
                file.id
            );
        }
    }
}

#[test]
fn piece_templates_instantiate_their_class() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for &(class, path, text) in PIECE_FILES {
        assert_eq!(std::fs::read_to_string(crate_dir.join(path)).unwrap(), text);
        let (tree, root) = tree_of(text);
        assert_eq!(tree.get(root).unwrap().name(), class);
        assert_eq!(tree.children(root).len(), 0, "{class} is one node");
        assert!(scene::classes().is_registered(class), "{class}");
    }
}

/// The levels place their pieces as `instance:` entries
/// (ADR-060). Each reads the same board through the pieces built into the
/// game ([`scene::pieces`]), through the files on disk (an
/// `AssetServer` on `scenes/`, as the editor opens them), and in the old
/// class-node form.
#[test]
fn every_level_places_its_pieces_as_instances() {
    let assets =
        ember::assets::AssetServer::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("scenes"))
            .unwrap();
    for file in LEVEL_FILES {
        assert!(file.text.contains("instance: \"pieces/"), "{}", file.id);
        for (class, _, _) in PIECE_FILES {
            assert!(
                !file.text.contains(&format!("class: \"{class}\"")),
                "{}: {class} is an instance",
                file.id
            );
        }
        let (embedded, root) = tree_of(file.text);
        let mut tree = NodeTree::new();
        let from_disk = PackedScene::from_ron(file.text)
            .unwrap()
            .instantiate_with(&scene::classes(), &assets, &mut tree)
            .unwrap();
        tree.set_root(from_disk);
        let class_form = PIECE_FILES
            .iter()
            .fold(file.text.to_string(), |t, (class, path, _)| {
                let inst = format!("instance: \"{}\"", path.trim_start_matches("scenes/"));
                t.replace(&inst, &format!("class: \"{class}\""))
            });
        let (classes, root2) = tree_of(&class_form);
        let board = level_text(&embedded, root).unwrap().0;
        assert_eq!(
            board,
            level_text(&tree, from_disk).unwrap().0,
            "{}",
            file.id
        );
        assert_eq!(board, level_text(&classes, root2).unwrap().0, "{}", file.id);
    }
}

#[test]
fn bad_boards_are_reported() {
    let base = LEVEL_FILES[0].text;
    let read = |text: &str| {
        let (tree, root) = tree_of(text);
        read_level(&tree, root).map(|(l, _)| l)
    };
    // The lantern moved onto the spirit.
    let overlap = base.replace("Vec2(312.0, 208.0)", "Vec2(120.0, 208.0)");
    assert!(matches!(read(&overlap), Err(BoardError::Overlap(_))));
    // The gate moved off the board.
    let off = base.replace("Vec2(312.0, 304.0)", "Vec2(900.0, 304.0)");
    assert_eq!(read(&off).unwrap_err(), BoardError::OffBoard("Gate".into()));
    // No spirit at all: the parser's rule.
    let (mut tree, root) = tree_of(base);
    let spirit = tree.find(root, "Spirit").unwrap();
    tree.remove(spirit);
    assert!(matches!(read_level(&tree, root), Err(BoardError::Parse(_))));
    // A lone pool, and a pool with a bad pair.
    let (mut tree, root) = tree_of(base);
    let pool = tree.insert(Pool {
        position: Vec2::new(168.0, 256.0),
        ..Pool::default()
    });
    tree.attach(pool, root).unwrap();
    assert!(matches!(read_level(&tree, root), Err(BoardError::Parse(_))));
    tree.get_as_mut::<Pool>(pool).unwrap().pair = 12;
    assert!(matches!(
        read_level(&tree, root),
        Err(BoardError::BadPair(_))
    ));
    // Still a valid level once the pool is gone.
    tree.remove(pool);
    let _: Level = read_level(&tree, root).unwrap().0;
}
