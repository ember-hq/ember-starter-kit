//! `icons` (v0.4 D7.2): the editor's icon sheets, from its SVG sources.
//!
//! Every `crates/ember-editor/assets/icons/*.svg` (commands, tools,
//! panels, files) and `assets/icons/nodes/<kind>/<Class>.svg` (one per
//! built-in node class, grouped by kind: base, visual, physics, motion)
//! is drawn into one committed sheet per scale, `icons@1x.png` (20 px
//! cells) and `icons@2x.png` (40 px cells), and a committed table,
//! `src/icons_table.rs`: the `Icon` enum, each icon's cell, name, class
//! and kind. The editor then needs no SVG library: resvg lives here only.
//!
//! The sheets are white with the coverage in alpha (grey + alpha PNG):
//! white even where nothing is drawn, so a linear filter never pulls a
//! dark fringe in from a transparent texel, and a tint colours them
//! exactly. resvg draws premultiplied; since every icon is white its
//! coverage is its alpha.
//!
//!   cargo run -p xtask -- icons            write the sheets and the table
//!   cargo run -p xtask -- icons --check    fail if they are stale
//!   cargo run -p xtask -- icons --preview out.png [--scale 8]
//!                                          one sheet at any scale, to look at

use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};

/// The icon grid, in SVG units and 1× pixels.
const CELL: u32 = 20;
/// Cells per sheet row.
const COLUMNS: u32 = 16;
/// The node kinds, in sheet order (directories under `icons/nodes`).
const KINDS: [&str; 4] = ["base", "visual", "physics", "motion"];
/// How far a committed pixel's alpha may be from a fresh render: the
/// rasteriser's SIMD paths differ by a step or two between machines.
const TOLERANCE: u8 = 3;

const SOURCES: &str = "crates/ember-editor/assets/icons";
const TABLE: &str = "crates/ember-editor/src/icons_table.rs";

fn sheet_path(scale: u32) -> String {
    format!("crates/ember-editor/assets/icons@{scale}x.png")
}

/// One SVG source.
struct Source {
    /// The enum variant: `chevron-right.svg` → `ChevronRight`; a node
    /// icon keeps its class name.
    variant: String,
    /// The file name without `.svg`.
    name: String,
    /// `Some((class, kind))` for a node class's icon.
    node: Option<(String, &'static str)>,
    file: PathBuf,
}

/// The workspace root (xtask lives one level down).
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the workspace")
        .to_path_buf()
}

pub fn run(args: &[String]) -> Result<(), String> {
    let root = root();
    match args.first().map(String::as_str) {
        None => write(&root),
        Some("--check") => check(&root),
        Some("--preview") => {
            let out = args.get(1).ok_or("--preview needs a file name")?;
            let scale = match (args.get(2).map(String::as_str), args.get(3)) {
                (Some("--scale"), Some(s)) => s.parse().map_err(|_| format!("bad scale: {s}"))?,
                (None, _) => 8,
                _ => return Err("usage: icons --preview <out.png> [--scale N]".into()),
            };
            let sources = sources(&root)?;
            let (w, h, alpha) = sheet(&sources, scale)?;
            let png = preview(w, h, &alpha, CELL * scale)?;
            std::fs::write(out, png).map_err(|e| format!("{out}: {e}"))?;
            eprintln!("wrote {out} ({w}×{h}, {} icons)", sources.len());
            Ok(())
        }
        Some(other) => Err(format!("icons: unknown option {other}")),
    }
}

/// Write the sheets and the table (only files whose bytes change).
fn write(root: &Path) -> Result<(), String> {
    let sources = sources(root)?;
    let mut changed = 0;
    for scale in [1, 2] {
        let (w, h, alpha) = sheet(&sources, scale)?;
        changed += put(&root.join(sheet_path(scale)), &encode(w, h, &alpha)?)?;
    }
    changed += put(&root.join(TABLE), table(&sources).as_bytes())?;
    eprintln!(
        "icons: {} icons, {changed} file(s) written ({}, {}, {TABLE})",
        sources.len(),
        sheet_path(1),
        sheet_path(2)
    );
    Ok(())
}

fn put(path: &Path, bytes: &[u8]) -> Result<usize, String> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(0);
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(1)
}

/// Fail when the committed sheets or table differ from the SVGs.
pub fn check(root: &Path) -> Result<(), String> {
    let sources = sources(root)?;
    let stale =
        |what: &str| format!("{what} is stale: run `make icons` (cargo run -p xtask -- icons)");
    let committed = std::fs::read_to_string(root.join(TABLE)).unwrap_or_default();
    if committed != table(&sources) {
        return Err(stale(TABLE));
    }
    for scale in [1, 2] {
        let path = sheet_path(scale);
        let (w, h, alpha) = sheet(&sources, scale)?;
        let bytes = std::fs::read(root.join(&path)).map_err(|_| stale(&path))?;
        let (cw, ch, old) = decode(&bytes).map_err(|e| format!("{path}: {e}"))?;
        let same = (cw, ch) == (w, h)
            && old
                .iter()
                .zip(&alpha)
                .all(|(a, b)| a.abs_diff(*b) <= TOLERANCE);
        if !same {
            return Err(stale(&path));
        }
    }
    Ok(())
}

/// Every source, commands first (by name), then the nodes by kind and
/// class.
fn sources(root: &Path) -> Result<Vec<Source>, String> {
    let dir = root.join(SOURCES);
    let mut out = Vec::new();
    for file in svgs(&dir)? {
        let name = stem(&file);
        out.push(Source {
            variant: pascal(&name),
            name,
            node: None,
            file,
        });
    }
    for kind in KINDS {
        for file in svgs(&dir.join("nodes").join(kind))? {
            let class = stem(&file);
            out.push(Source {
                variant: class.clone(),
                name: class.clone(),
                node: Some((class, kind)),
                file,
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    for s in &out {
        if !s
            .variant
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
            || !s.variant.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(format!("{}: not a usable icon name", s.file.display()));
        }
        if !seen.insert(s.variant.clone()) {
            return Err(format!("two icons are named {}", s.variant));
        }
    }
    if out.is_empty() {
        return Err(format!("no icons in {}", dir.display()));
    }
    Ok(out)
}

fn svgs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .collect();
    files.sort();
    Ok(files)
}

fn stem(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `chevron-right` → `ChevronRight`.
fn pascal(name: &str) -> String {
    name.split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// The sheet at `scale`: width, height and one alpha byte per pixel.
fn sheet(sources: &[Source], scale: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let cell = CELL * scale;
    let rows = (sources.len() as u32).div_ceil(COLUMNS);
    let (w, h) = (COLUMNS * cell, rows * cell);
    let mut alpha = vec![0u8; (w * h) as usize];
    for (i, s) in sources.iter().enumerate() {
        let icon = render(&s.file, cell)?;
        let (cx, cy) = ((i as u32 % COLUMNS) * cell, (i as u32 / COLUMNS) * cell);
        for y in 0..cell {
            for x in 0..cell {
                alpha[((cy + y) * w + cx + x) as usize] = icon[(y * cell + x) as usize];
            }
        }
    }
    Ok((w, h, alpha))
}

/// One icon drawn into a `cell`-pixel square: its alpha. Errors when it
/// is not a 20 × 20 drawing, not white, or touches the cell's edge (a
/// linear filter would then bleed it into the next cell).
fn render(file: &Path, cell: u32) -> Result<Vec<u8>, String> {
    let name = file.display();
    let data = std::fs::read(file).map_err(|e| format!("{name}: {e}"))?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default(), &Default::default())
        .map_err(|e| format!("{name}: {e}"))?;
    let size = tree.size();
    if size.width() != CELL as f32 || size.height() != CELL as f32 {
        return Err(format!(
            "{name}: the icon must be {CELL} × {CELL} (viewBox 0 0 {CELL} {CELL})"
        ));
    }
    let mut pixmap = tiny_skia::Pixmap::new(cell, cell).ok_or("empty cell")?;
    let k = cell as f32 / CELL as f32;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    let mut alpha = Vec::with_capacity((cell * cell) as usize);
    for (i, px) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
        let a = px[3];
        // Premultiplied white: every channel equals the alpha.
        if px[..3].iter().any(|&c| c.abs_diff(a) > 1) {
            return Err(format!(
                "{name}: draw icons in white (#fff) only, so they tint"
            ));
        }
        let (x, y) = (i as u32 % cell, i as u32 / cell);
        if a > 0 && (x == 0 || y == 0 || x == cell - 1 || y == cell - 1) {
            return Err(format!(
                "{name}: the drawing touches the cell's edge; keep 1 unit clear"
            ));
        }
        alpha.push(a);
    }
    Ok(alpha)
}

/// A grey + alpha PNG: grey 255 everywhere, the coverage in alpha.
fn encode(w: u32, h: u32, alpha: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::GrayscaleAlpha);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Best);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        let data: Vec<u8> = alpha.iter().flat_map(|&a| [255, a]).collect();
        writer.write_image_data(&data).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// The sheet as an opaque picture to look at: white icons on the
/// editor's dark grey, cells outlined.
fn preview(w: u32, h: u32, alpha: &[u8], cell: u32) -> Result<Vec<u8>, String> {
    let (bg, line) = ([0x1A, 0x1B, 0x1F], [0x2B, 0x2D, 0x33]);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for (i, &a) in alpha.iter().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let under = if x % cell == 0 || y % cell == 0 {
            line
        } else {
            bg
        };
        let a = a as u32;
        rgb.extend(under.map(|c| ((255 * a + c as u32 * (255 - a)) / 255) as u8));
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// A committed sheet's size and alpha.
fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let decoder = png::Decoder::new(bytes);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::GrayscaleAlpha || info.bit_depth != png::BitDepth::Eight {
        return Err("not an 8-bit grey + alpha PNG".into());
    }
    let alpha = buf[..info.buffer_size()]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| p[1])
        .collect();
    Ok((info.width, info.height, alpha))
}

/// The generated Rust table.
fn table(sources: &[Source]) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let rows = (sources.len() as u32).div_ceil(COLUMNS);
    s.push_str(
        "// Generated by `cargo run -p xtask -- icons` (`make icons`) from\n\
         // crates/ember-editor/assets/icons. Do not edit: change an SVG and run it again.\n\n\
         use super::NodeKind;\n\n",
    );
    let _ = writeln!(
        s,
        "/// The icon grid, in 1× pixels: each sheet cell is `CELL × scale` square."
    );
    let _ = writeln!(s, "pub const CELL: u32 = {CELL};");
    let _ = writeln!(s, "/// Cells per sheet row, and rows.");
    let _ = writeln!(s, "pub const COLUMNS: u32 = {COLUMNS};");
    let _ = writeln!(s, "pub const ROWS: u32 = {rows};\n");
    s.push_str(
        "/// Every icon of the sheet, in sheet order (row by row).\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum Icon {\n",
    );
    for src in sources {
        let _ = writeln!(s, "    {},", src.variant);
    }
    s.push_str("}\n\n");
    let _ = writeln!(s, "impl Icon {{");
    let _ = writeln!(s, "    /// Every icon, in sheet order.");
    let _ = writeln!(s, "    pub const ALL: [Icon; {}] = [", sources.len());
    for src in sources {
        let _ = writeln!(s, "        Icon::{},", src.variant);
    }
    s.push_str("    ];\n\n");
    s.push_str(
        "    /// Its cell in the sheet: (column, row).\n    \
         pub const fn cell(self) -> (u32, u32) {\n        \
         match self {\n",
    );
    for (i, src) in sources.iter().enumerate() {
        let (c, r) = (i as u32 % COLUMNS, i as u32 / COLUMNS);
        let _ = writeln!(s, "            Icon::{} => ({c}, {r}),", src.variant);
    }
    s.push_str("        }\n    }\n\n");
    s.push_str(
        "    /// Its source file's name (without `.svg`).\n    \
         pub const fn name(self) -> &'static str {\n        \
         match self {\n",
    );
    for src in sources {
        let _ = writeln!(s, "            Icon::{} => {:?},", src.variant, src.name);
    }
    s.push_str("        }\n    }\n\n");
    s.push_str(
        "    /// The kind of the node class it stands for; `None` for a command, tool or file.\n    \
         pub const fn kind(self) -> Option<NodeKind> {\n        \
         match self {\n",
    );
    for src in sources {
        if let Some((_, kind)) = &src.node {
            let kind = pascal(kind);
            let _ = writeln!(
                s,
                "            Icon::{} => Some(NodeKind::{kind}),",
                src.variant
            );
        }
    }
    s.push_str("            _ => None,\n        }\n    }\n\n");
    s.push_str(
        "    /// The icon of a built-in node class, by class name.\n    \
         pub fn for_class(class: &str) -> Option<Icon> {\n        \
         Some(match class {\n",
    );
    for src in sources {
        if let Some((class, _)) = &src.node {
            let _ = writeln!(s, "            {class:?} => Icon::{},", src.variant);
        }
    }
    s.push_str("            _ => return None,\n        })\n    }\n}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed sheets and table match the SVGs (as `API.md` is
    /// checked against the VM): `make icons` writes them again.
    #[test]
    fn committed_icons_are_current() {
        if let Err(e) = check(&root()) {
            panic!("{e}");
        }
    }

    #[test]
    fn names_become_variants() {
        assert_eq!(pascal("chevron-right"), "ChevronRight");
        assert_eq!(pascal("open"), "Open");
        assert_eq!(pascal("file-image"), "FileImage");
    }

    #[test]
    fn a_sheet_round_trips_through_png() {
        let alpha: Vec<u8> = (0..=255).collect();
        let png = encode(16, 16, &alpha).unwrap();
        assert_eq!(decode(&png).unwrap(), (16, 16, alpha));
    }
}
