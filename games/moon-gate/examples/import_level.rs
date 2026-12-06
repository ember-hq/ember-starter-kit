//! Turn an ASCII board into a level scene through the editor's own
//! commands, so the file is exactly what `make edit` writes:
//!
//! ```text
//! cargo run -p moon-gate --example import_level -- 1-03 "Three Wicks" <<'EOF'
//! ########
//! #@...L.#
//! ...
//! EOF
//! ```
//!
//! It writes `scenes/levels/<id>.escene` with an empty floor board, then
//! opens it in `ember_editor::Document` (ADR-039) and, as a person would
//! in the editor: paints the walls with the tile brush in one stroke
//! (ADR-055), places every piece from the Scenes tab as an `instance:`
//! snapped to its cell (ADR-060), names the pieces, sets `title` and
//! `par` (the solver's optimum) in the inspector, and saves. Polish the
//! level afterwards with `make edit GAME=moon-gate`, and add its id to
//! `LEVEL_FILES` in `src/scene.rs`.

use ember::prelude::*;
use ember_editor::Document;
use moon_gate::scene::{self, CANVAS};
use moon_gate::{Level, solve};
use std::io::Read;
use std::path::Path;

/// Cell size of every level board.
const CELL: f32 = 48.0;
/// The board is centred on this point of the canvas (below the HUD).
const BOARD_CENTER: Vec2 = Vec2::new(CANVAS.x / 2.0, 280.0);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, title] = args.as_slice() else {
        eprintln!("usage: import_level <chapter>-<nn> <title>  (board on stdin)");
        std::process::exit(2);
    };
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).unwrap();
    let rows: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let level = Level::parse(&rows.join("\n")).unwrap_or_else(|e| fail(&e.to_string()));
    let par = solve(&level).unwrap_or_else(|| fail("the board has no solution"));
    let (w, h) = (level.width(), level.height());
    let origin = BOARD_CENTER - Vec2::new(w as f32, h as f32) * CELL / 2.0;
    if origin.x < 0.0 || origin.y < 96.0 {
        fail("the board is too big for the canvas (10 x 7 cells at most)");
    }

    let scenes = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenes");
    let path = scenes.join("levels").join(format!("{id}.escene"));
    std::fs::write(&path, blank_level(id, w, h, origin)).unwrap();

    let assets = ember::assets::AssetServer::new(&scenes).unwrap();
    let mut doc = Document::open_with(&path, scene::classes(), assets).unwrap();
    let board = doc.find("Board").unwrap();
    let root = doc.root();

    // The tile brush: one stroke of walls. Pieces stand on floor, except a
    // gate set into the courtyard's outer wall.
    let walls: Vec<(usize, usize)> = cells(&rows)
        .filter(|&(c, r, ch)| ch == '#' || (ch == 'G' && on_edge(c, r, w, h)))
        .map(|(c, r, _)| (c, r))
        .collect();
    doc.paint(board, &walls, Some('#')).unwrap();

    // Place: one instance per piece, snapped to its cell's top-left.
    let mut placed: Vec<(&str, NodeId)> = Vec::new();
    for (c, r, ch) in cells(&rows) {
        let piece = match ch {
            '@' => "spirit",
            'L' => "lantern",
            'G' => "gate",
            'o' => "stone",
            '1'..='9' => "pool",
            _ => continue,
        };
        let at = origin + Vec2::new(c as f32, r as f32) * CELL;
        let node = doc
            .add_instance(root, &format!("pieces/{piece}.escene"), Some(at))
            .unwrap();
        if piece == "pool" {
            doc.set_property_text(node, "pair", &ch.to_string())
                .unwrap();
        }
        placed.push((piece, node));
    }
    // Names: `Lantern` alone, `Lantern1`, `Lantern2`… when there are more.
    for kind in ["spirit", "lantern", "gate", "stone", "pool"] {
        let nodes: Vec<NodeId> = placed
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|&(_, n)| n)
            .collect();
        let base = capitalized(kind);
        for (i, &node) in nodes.iter().enumerate() {
            let name = if nodes.len() == 1 {
                base.clone()
            } else {
                format!("{base}{}", i + 1)
            };
            doc.rename_node(node, &name).unwrap();
        }
    }

    doc.set_property_text(root, "title", title).unwrap();
    doc.set_property_text(root, "par", &par.len().to_string())
        .unwrap();
    doc.save().unwrap();

    // The level reads back as the board it was made from.
    let (read, _) = scene::read_level(doc.tree(), root).unwrap();
    assert_eq!(read.width(), w);
    println!(
        "{} written: {w}x{h}, par {} ({})",
        path.display(),
        par.len(),
        moon_gate::Dir::format_moves(&par)
    );
}

fn cells<'a>(rows: &'a [&str]) -> impl Iterator<Item = (usize, usize, char)> + 'a {
    rows.iter()
        .enumerate()
        .flat_map(|(r, row)| row.chars().enumerate().map(move |(c, ch)| (c, r, ch)))
}

fn on_edge(c: usize, r: usize, w: usize, h: usize) -> bool {
    c == 0 || r == 0 || c + 1 == w || r + 1 == h
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|f| f.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// A level with an all-floor board and no pieces.
fn blank_level(id: &str, w: usize, h: usize, origin: Vec2) -> String {
    let uid = format!("uid://moon_gate_level_{}", id.replace('-', "_"));
    let row = format!("String(\"{}\")", ".".repeat(w));
    let rows = vec![row; h].join(", ");
    format!(
        "(format: 1, uid: \"{uid}\", nodes: [
            (name: \"Courtyard\", class: \"Courtyard\", properties: {{ \"par\": Int(0), \"title\": String(\"\") }}),
            (name: \"Board\", class: \"TileMap\", parent: \".\", properties: {{
                \"cell_size\": Vec2({CELL:?}, {CELL:?}),
                \"position\": Vec2({:?}, {:?}),
                \"rows\": Array([{rows}]),
                \"tile_set\": String(\"courtyard.etileset\"),
            }}),
        ])",
        origin.x, origin.y
    )
}

fn fail(why: &str) -> ! {
    eprintln!("import_level: {why}");
    std::process::exit(1);
}
