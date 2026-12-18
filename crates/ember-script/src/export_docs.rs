//! What a script's exports do, read from its comments: the inspector
//! shows them as tooltips.
//!
//! Inside a multi-line `export = { … }` table, a `-- comment` after a
//! field on its line, or on `--` lines just above it, describes that
//! field (both together are joined, the lines above first):
//!
//! ```lua
//! export = {
//!     -- How fast the door opens.
//!     speed = 120,      -- in pixels a second
//!     locked = false,   -- Starts locked; a key opens it
//! }
//! ```
//!
//! The file's text is read as text, not run: only fields written as
//! `name = value` at the table's first level count.

use std::collections::BTreeMap;

/// Each described export's comment, by name.
pub fn export_docs(text: &str) -> BTreeMap<String, String> {
    let mut docs = BTreeMap::new();
    // Brace depth inside `export = {`; 0 outside it.
    let mut depth = 0i32;
    let mut above: Vec<&str> = Vec::new();
    for line in text.lines() {
        let (code, comment) = match line.find("--") {
            Some(at) => (
                &line[..at],
                Some(line[at + 2..].trim_start_matches('-').trim()),
            ),
            None => (line, None),
        };
        let trimmed = code.trim();
        if depth == 0 {
            let opens = trimmed
                .strip_prefix("export")
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix('='))
                .map(str::trim_start)
                .is_some_and(|r| r.starts_with('{'));
            if opens {
                depth = braces(code);
                above.clear();
            }
            continue;
        }
        if trimmed.is_empty() {
            match comment {
                Some(c) if !c.is_empty() && !c.starts_with('[') => above.push(c),
                _ => above.clear(),
            }
            continue;
        }
        if depth == 1
            && let Some(name) = field_name(trimmed)
        {
            let mut parts: Vec<&str> = std::mem::take(&mut above);
            if let Some(c) = comment.filter(|c| !c.is_empty()) {
                parts.push(c);
            }
            if !parts.is_empty() {
                docs.insert(name.to_string(), parts.join(" "));
            }
        } else {
            above.clear();
        }
        depth += braces(code);
    }
    docs
}

/// `{` minus `}` on a line of code.
fn braces(code: &str) -> i32 {
    code.matches('{').count() as i32 - code.matches('}').count() as i32
}

/// `speed` in `speed = 120,`.
fn field_name(code: &str) -> Option<&str> {
    let end = code
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(code.len());
    let name = &code[..end];
    let rest = code[end..].trim_start();
    let first = name.chars().next()?;
    let assigns = rest.starts_with('=') && !rest.starts_with("==");
    (assigns && (first.is_ascii_alphabetic() || first == '_')).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_after_and_above_a_field_describe_it() {
        let text = "
local speed = 3 -- not an export
export = {
    -- How fast the door opens.
    speed = 120,      -- in pixels a second
    locked = false,   -- Starts locked
    plain = 1,

    -- A table's own fields do not count.
    colour = { r = 1,
        g = 0 }, -- green
    open = false,
}
function ready(self) end -- not one either
";
        let docs = export_docs(text);
        assert_eq!(
            docs.get("speed").map(String::as_str),
            Some("How fast the door opens. in pixels a second")
        );
        assert_eq!(
            docs.get("locked").map(String::as_str),
            Some("Starts locked")
        );
        assert_eq!(
            docs.get("colour").map(String::as_str),
            Some("A table's own fields do not count.")
        );
        assert_eq!(docs.get("plain"), None);
        assert_eq!(docs.get("r"), None);
        assert_eq!(docs.get("g"), None);
        assert_eq!(docs.get("open"), None);
        assert_eq!(docs.len(), 3);
    }

    #[test]
    fn a_one_line_table_has_no_descriptions() {
        assert!(export_docs("export = { speed = 2 } -- fields").is_empty());
    }
}
