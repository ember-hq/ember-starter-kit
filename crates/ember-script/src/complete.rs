//! Tab in the console (ADR-106): the names that fit the word before the
//! cursor, found without running any of the line.
//!
//! The text before the cursor ends in a word, maybe after a chain of
//! plain names joined by `.` (and a last `:`): `pri`, `tree.fi`,
//! `root.Player:` . The chain is followed with raw reads only (a table's
//! own keys, then the tables its metatable's `__index` names), so no
//! `__index` function, getter or call runs. A node is asked for its
//! properties, methods and script fields by the host. Anything else
//! before the word (a call, an index in brackets, a string) completes
//! nothing, rather than guess.

use ember_scene::Completion;
use mlua::{AnyUserData, Table, Value};
use std::collections::BTreeSet;

/// Luau's keywords, offered at the start of a word.
pub(crate) const KEYWORDS: &[&str] = &[
    "and", "break", "continue", "do", "else", "elseif", "end", "false", "for", "function", "if",
    "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// How many `__index` tables a lookup follows.
const DEPTH: usize = 6;

/// The word before the cursor and the chain of names before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// Byte where the word starts.
    pub start: usize,
    pub word: String,
    /// The names before the word, outermost first; empty at the top.
    pub path: Vec<String>,
    /// The word follows `:` (a method).
    pub method: bool,
}

fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `before` ends inside a string or a line comment.
fn in_string_or_comment(before: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut chars = before.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match quote {
            Some(_) if c == '\\' => {
                chars.next();
            }
            Some(q) if c == q || (c == '\n' && q != '`') => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'' | '`') => quote = Some(c),
            None if c == '-' && before[i + 1..].starts_with('-') => {
                // A comment, to the end of its line.
                match before[i..].find('\n') {
                    Some(n) => {
                        while chars.peek().is_some_and(|&(j, _)| j <= i + n) {
                            chars.next();
                        }
                    }
                    None => return true,
                }
            }
            None => {}
        }
    }
    quote.is_some()
}

/// The word before the cursor, and what it is a field of. `None` when
/// it cannot be told without running code.
pub(crate) fn target(before: &str) -> Option<Target> {
    if in_string_or_comment(before) {
        return None;
    }
    let word_len: usize = before
        .chars()
        .rev()
        .take_while(|&c| ident_char(c))
        .map(char::len_utf8)
        .sum();
    let start = before.len() - word_len;
    let word = &before[start..];
    if word.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let head = &before[..start];
    let mut path = Vec::new();
    let mut method = false;
    let mut rest = head;
    let mut first = true;
    while let Some(sep @ ('.' | ':')) = rest.chars().last() {
        let without = &rest[..rest.len() - 1];
        // `a .. b` joins strings: the word is a name of its own.
        if sep == '.' && without.ends_with('.') {
            break;
        }
        if sep == ':' {
            if !first {
                return None;
            }
            method = true;
        }
        let name_len: usize = without
            .chars()
            .rev()
            .take_while(|&c| ident_char(c))
            .map(char::len_utf8)
            .sum();
        let name = &without[without.len() - name_len..];
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
            // `f().x`, `t[1].x`, `"s":up`: needs running.
            return None;
        }
        path.push(name.to_string());
        rest = &without[..without.len() - name_len];
        first = false;
    }
    path.reverse();
    Some(Target {
        start,
        word: word.to_string(),
        path,
        method,
    })
}

/// `t[name]` without metamethods, then through each `__index` table.
pub(crate) fn lookup(t: &Table, name: &str) -> Value {
    let mut at = t.clone();
    for _ in 0..DEPTH {
        let v: Value = at.raw_get(name).unwrap_or(Value::Nil);
        if !v.is_nil() {
            return v;
        }
        match index_table(&at) {
            Some(next) => at = next,
            None => break,
        }
    }
    Value::Nil
}

/// The table `t`'s metatable names as `__index`, if a table.
fn index_table(t: &Table) -> Option<Table> {
    match t.metatable()?.raw_get::<Value>("__index").ok()? {
        Value::Table(next) => Some(next),
        _ => None,
    }
}

/// Every name `t` reaches without metamethods: its own string keys and
/// those of its `__index` tables. `only_functions` for a method.
pub(crate) fn table_names(t: &Table, only_functions: bool, out: &mut BTreeSet<String>) {
    let mut at = Some(t.clone());
    for _ in 0..DEPTH {
        let Some(table) = at else { break };
        for (k, v) in table.pairs::<Value, Value>().flatten() {
            if only_functions && !matches!(v, Value::Function(_)) {
                continue;
            }
            if let Value::String(s) = k {
                out.insert(s.to_string_lossy());
            }
        }
        at = index_table(&table);
    }
}

/// What the host knows of userdata (a node): its names, and a field's
/// value. The editor's console has none.
pub(crate) trait Reach {
    fn names(&self, ud: &AnyUserData, method: bool) -> Option<Vec<String>>;
    fn field(&self, ud: &AnyUserData, name: &str) -> Option<Value>;
}

/// No userdata is reached (the editor's API uses it, so not on the web).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct NoReach;

#[cfg(not(target_arch = "wasm32"))]
impl Reach for NoReach {
    fn names(&self, _: &AnyUserData, _: bool) -> Option<Vec<String>> {
        None
    }
    fn field(&self, _: &AnyUserData, _: &str) -> Option<Value> {
        None
    }
}

/// Complete `before` in `env` (the console's environment: its own
/// variables, then the globals through `__index`). `top` adds names
/// offered at the top (helpers set later, `editor`). `fixed` answers a
/// path the VM cannot (the editor's `editor` table before its first line).
pub(crate) fn complete(
    env: &Table,
    before: &str,
    top: &[&str],
    fixed: &dyn Fn(&[String]) -> Option<Vec<String>>,
    reach: &dyn Reach,
) -> Completion {
    let Some(target) = target(before) else {
        return Completion {
            start: before.len(),
            matches: Vec::new(),
        };
    };
    let mut names = BTreeSet::new();
    if target.path.is_empty() {
        table_names(env, false, &mut names);
        names.extend(KEYWORDS.iter().map(|k| k.to_string()));
        names.extend(top.iter().map(|k| k.to_string()));
    } else if let Some(given) = fixed(&target.path) {
        names.extend(given);
    } else {
        let mut value = lookup(env, &target.path[0]);
        for name in &target.path[1..] {
            value = match &value {
                Value::Table(t) => lookup(t, name),
                Value::UserData(ud) => reach.field(ud, name).unwrap_or(Value::Nil),
                _ => Value::Nil,
            };
        }
        match &value {
            Value::Table(t) => table_names(t, target.method, &mut names),
            Value::UserData(ud) => names.extend(reach.names(ud, target.method).unwrap_or_default()),
            Value::Vector(_) if !target.method => names.extend(["x".into(), "y".into()]),
            Value::String(_) if target.method => {
                if let Value::Table(string) = lookup(env, "string") {
                    table_names(&string, true, &mut names);
                }
            }
            _ => {}
        }
    }
    let matches = names
        .into_iter()
        .filter(|n| {
            n.starts_with(target.word.as_str())
                && !n.starts_with("__")
                && !n.is_empty()
                && n.chars().all(ident_char)
                && !n.starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    Completion {
        start: target.start,
        matches,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(before: &str) -> Option<(String, Vec<String>, bool)> {
        target(before).map(|t| (t.word, t.path, t.method))
    }

    #[test]
    fn the_word_and_its_chain_are_found() {
        assert_eq!(t("pri"), Some(("pri".into(), vec![], false)));
        assert_eq!(
            t("x = tree.fi"),
            Some(("fi".into(), vec!["tree".into()], false))
        );
        assert_eq!(
            t("root.Player.po"),
            Some(("po".into(), vec!["root".into(), "Player".into()], false))
        );
        assert_eq!(t("perf:"), Some(("".into(), vec!["perf".into()], true)));
        assert_eq!(t("\"a\" .. na"), Some(("na".into(), vec![], false)));
        assert_eq!(t(""), Some(("".into(), vec![], false)));
    }

    #[test]
    fn what_needs_running_or_sits_in_a_string_completes_nothing() {
        assert_eq!(t("tree.find(\"P\").po"), None);
        assert_eq!(t("t[1].x"), None);
        assert_eq!(t("print(\"pri"), None);
        assert_eq!(t("a:b.c"), None);
        assert_eq!(t("x = 12"), None);
        assert_eq!(t("-- a comment pri"), None);
        assert!(t("x = 1 -- done\npri").is_some());
    }
}
