//! Every symbol the editor writes is in its font. A missing one draws as
//! nothing: folder arrows and the minus of "Vol -" were lost that way.

use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            out.push((path.display().to_string(), text));
        }
    }
}

#[test]
fn every_symbol_is_in_the_editors_font() {
    let data = include_bytes!("../assets/NotoSans-EditorSubset.ttf");
    let face = ttf_parser::Face::parse(data, 0).unwrap();
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut missing = Vec::new();
    for (path, text) in &files {
        for (n, line) in text.lines().enumerate() {
            let code = line.trim_start();
            // Printed to a terminal, which has its own font.
            if code.starts_with("//") || code.contains("println!") {
                continue;
            }
            for c in code.chars().filter(|c| !c.is_ascii()) {
                if face.glyph_index(c).is_none() {
                    missing.push(format!("{path}:{}: {c}", n + 1));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "not in the font:\n{}",
        missing.join("\n")
    );
}
