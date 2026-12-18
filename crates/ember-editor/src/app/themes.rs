//! The editor's colours as the user picks them (v0.4 D7.7): Ember Dark,
//! Ember Light or the user's own `theme.json`, with an accent laid
//! over; applied at start-up and live, while the editor runs.
//!
//! ## The theme file
//!
//! `theme.json` sits in the editor's config folder, beside
//! `settings.json`:
//!
//! ```json
//! { "extends": "ember-dark", "colors": { "accent": "#7C9CFF", "dock": "#16171A" } }
//! ```
//!
//! `extends` names the preset it starts from (`ember-dark`, the
//! default, or `ember-light`); `colors` sets any token of
//! [`EditorTheme`] (a colour as `#RRGGBB` or `#RRGGBBAA`, a radius as a
//! number). Tokens written beside `extends`, without `colors`, are read
//! too. A bad file never stops the editor: each problem (not JSON, an
//! unknown preset or token, a value that is not a colour) is reported
//! with the token's name, and the rest applies.
//!
//! ## Live
//!
//! [`restyle`] moves a built editor to new colours: each colour a
//! widget was built with that is a token of the old theme becomes the
//! same token of the new one, and the `UiRoot` gets the new ember-ui
//! theme. What the panels read each frame follows by itself.

use super::style::{self, EditorTheme, parse_hex};
use crate::prefs::{EditorSettings, ThemeChoice};
use ember_core::Color;
use ember_scene::{NodeId, NodeTree};
use ember_ui::prelude::*;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The theme file's name in the config folder.
pub const THEME_FILE: &str = "theme.json";

/// Where the theme file is for a config folder `dir`.
pub fn theme_path(dir: &Path) -> PathBuf {
    dir.join(THEME_FILE)
}

/// The theme a theme file's `text` describes, and its problems (each
/// starts with what it is about: `accent: …`, `extends: …`).
pub fn read_theme_file(text: &str) -> (EditorTheme, Vec<String>) {
    let mut problems = Vec::new();
    let map = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => m,
        Ok(_) => {
            return (
                EditorTheme::ember_dark(),
                vec!["a theme file is one JSON object".into()],
            );
        }
        Err(e) => return (EditorTheme::ember_dark(), vec![format!("not JSON: {e}")]),
    };
    let base = match map.get("extends") {
        None => EditorTheme::ember_dark(),
        Some(Value::String(name)) => EditorTheme::preset(name).unwrap_or_else(|| {
            problems.push(format!(
                "extends: no preset {name:?} (ember-dark or ember-light)"
            ));
            EditorTheme::ember_dark()
        }),
        Some(other) => {
            problems.push(format!(
                "extends: {other} is not a preset's name (ember-dark or ember-light)"
            ));
            EditorTheme::ember_dark()
        }
    };
    let mut tokens = Map::new();
    for (key, value) in &map {
        match key.as_str() {
            "extends" => {}
            "colors" => match value {
                Value::Object(c) => tokens.extend(c.clone()),
                _ => problems
                    .push("colors: an object of tokens, like {\"accent\": \"#F28C38\"}".into()),
            },
            _ => {
                tokens.insert(key.clone(), value.clone());
            }
        }
    }
    let (theme, more) = base.with_overrides(&Value::Object(tokens).to_string());
    problems.extend(more);
    (theme, problems)
}

/// A theme file for `theme`, extending the preset `extends`: the tokens
/// that differ from it (the accent, at least, to show the form).
pub fn theme_file_text(theme: &EditorTheme, extends: &str) -> String {
    let base = EditorTheme::preset(extends).unwrap_or_else(EditorTheme::ember_dark);
    let (now, was) = (
        serde_json::to_value(theme).unwrap_or_default(),
        serde_json::to_value(&base).unwrap_or_default(),
    );
    let mut colors = Map::new();
    for &token in EditorTheme::TOKENS {
        if now.get(token) != was.get(token)
            && let Some(v) = now.get(token)
        {
            colors.insert(token.to_string(), v.clone());
        }
    }
    if colors.is_empty()
        && let Some(v) = now.get("accent")
    {
        colors.insert("accent".into(), v.clone());
    }
    let mut file = Map::new();
    file.insert("extends".into(), extends.into());
    file.insert("colors".into(), Value::Object(colors));
    let mut text = serde_json::to_string_pretty(&Value::Object(file)).unwrap_or_default();
    text.push('\n');
    text
}

/// The preset a theme starts from: the light one if its window is
/// light, else the dark one.
pub fn closest_preset(theme: &EditorTheme) -> &'static str {
    let w = theme.window;
    if 0.2126 * w.r + 0.7152 * w.g + 0.0722 * w.b > 0.5 {
        "ember-light"
    } else {
        "ember-dark"
    }
}

/// The theme `settings` pick, the theme file read from the config
/// folder `dir` when they ask for it, and what was wrong.
pub fn resolve(settings: &EditorSettings, dir: &Path) -> (EditorTheme, Vec<String>) {
    let mut problems = Vec::new();
    let mut theme = match settings.theme_choice() {
        ThemeChoice::EmberDark => EditorTheme::ember_dark(),
        ThemeChoice::EmberLight => EditorTheme::ember_light(),
        ThemeChoice::File => match std::fs::read_to_string(theme_path(dir)) {
            Ok(text) => {
                let (t, p) = read_theme_file(&text);
                problems.extend(p.into_iter().map(|m| format!("{THEME_FILE}: {m}")));
                t
            }
            Err(e) => {
                problems.push(format!(
                    "{THEME_FILE}: cannot read it ({e}); Ember Dark meanwhile"
                ));
                EditorTheme::ember_dark()
            }
        },
    };
    if let Some(hex) = settings.accent() {
        match parse_hex(hex) {
            Ok(c) => theme = theme.with_accent(c),
            Err(e) => problems.push(format!("appearance.accent: {e}")),
        }
    }
    (theme, problems)
}

/// Read the settings in the config folder `dir` and draw with their
/// theme from now on (before the first window is built). The problems
/// are given back; the window reports them once it shows.
pub fn load_at_start(dir: &Path) -> Vec<String> {
    let settings = EditorSettings::load(dir);
    let (theme, problems) = resolve(&settings, dir);
    style::set_palette(theme);
    style::set_reduce_motion(settings.reduce_motion());
    problems
}

/// A colour as a map key: its four channels in 8 bits, as a theme file
/// writes them.
fn key(c: Color) -> [u8; 4] {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [b(c.r), b(c.g), b(c.b), b(c.a)]
}

/// Each colour token of `old` to the same token of `new` (when two
/// tokens of `old` share a colour, the first in [`EditorTheme::TOKENS`]
/// order speaks for both).
fn colour_map(old: &EditorTheme, new: &EditorTheme) -> HashMap<[u8; 4], Color> {
    let (o, n) = (
        serde_json::to_value(old).unwrap_or_default(),
        serde_json::to_value(new).unwrap_or_default(),
    );
    let mut map = HashMap::new();
    for &token in EditorTheme::TOKENS {
        let (Some(Value::String(a)), Some(Value::String(b))) = (o.get(token), n.get(token)) else {
            continue;
        };
        if let (Ok(a), Ok(b)) = (parse_hex(a), parse_hex(b)) {
            map.entry(key(a)).or_insert(b);
        }
    }
    map
}

/// Move the widgets under `root` from `old`'s colours to `new`'s (see
/// the [module docs](self)). Returns how many colours changed.
pub fn restyle(tree: &mut NodeTree, root: NodeId, old: &EditorTheme, new: &EditorTheme) -> usize {
    let map = colour_map(old, new);
    let ui_theme = new.ui_theme();
    let mut changed = 0;
    let mut swap = |c: &mut Color| {
        if let Some(n) = map.get(&key(*c))
            && key(*n) != key(*c)
        {
            *c = *n;
            changed += 1;
        }
    };
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        stack.extend(tree.children(id).iter().copied());
        let Some(node) = tree.get_mut(id) else {
            continue;
        };
        let any = node.as_any_mut();
        if let Some(p) = any.downcast_mut::<Panel>() {
            p.background.iter_mut().for_each(&mut swap);
            p.border_color.iter_mut().for_each(&mut swap);
        } else if let Some(l) = any.downcast_mut::<Label>() {
            l.color.iter_mut().for_each(&mut swap);
        } else if let Some(b) = any.downcast_mut::<Button>() {
            b.tint.iter_mut().for_each(&mut swap);
            b.text_color.iter_mut().for_each(&mut swap);
            b.hint_badge.iter_mut().for_each(&mut swap);
            if let Some(icon) = &mut b.icon {
                icon.tint.iter_mut().for_each(&mut swap);
            }
        } else if let Some(t) = any.downcast_mut::<TextInput>() {
            t.border_color.iter_mut().for_each(&mut swap);
        } else if let Some(k) = any.downcast_mut::<Keycap>() {
            k.fill.iter_mut().for_each(&mut swap);
            k.border.iter_mut().for_each(&mut swap);
            k.text_color.iter_mut().for_each(&mut swap);
            k.dot.iter_mut().for_each(&mut swap);
        } else if let Some(i) = any.downcast_mut::<ember_ui::Icon>() {
            swap(&mut i.tint);
        } else if let Some(b) = any.downcast_mut::<ProgressBar>() {
            b.fill.iter_mut().for_each(&mut swap);
            b.background.iter_mut().for_each(&mut swap);
        } else if let Some(s) = any.downcast_mut::<Splitter>() {
            s.line.iter_mut().for_each(&mut swap);
        } else if let Some(r) = any.downcast_mut::<UiRoot>() {
            r.set_theme(ui_theme.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_extends_a_preset_and_reports_each_bad_token() {
        let (t, problems) = read_theme_file(
            r##"{ "extends": "ember-light",
                 "colors": { "accent": "#7C9CFF", "dock": "blue", "nope": "#000" } }"##,
        );
        let light = EditorTheme::ember_light();
        assert_eq!(t.accent, parse_hex("#7C9CFF").unwrap());
        assert_eq!(t.dock, light.dock, "a bad value keeps the preset's");
        assert_eq!(t.window, light.window);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().any(|p| p.starts_with("dock:")));
        assert!(problems.iter().any(|p| p.starts_with("nope:")));

        // Tokens beside "extends" (as the proposal wrote them) are read.
        let (t, problems) =
            read_theme_file(r##"{ "extends": "ember-dark", "accent": "#E85D75" }"##);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(t.accent, parse_hex("#E85D75").unwrap());

        for (text, about) in [
            ("{ not json", "not JSON"),
            ("[1]", "one JSON object"),
            (r#"{"extends": "neon"}"#, "extends:"),
            (r#"{"colors": 3}"#, "colors:"),
        ] {
            let (t, problems) = read_theme_file(text);
            assert!(problems[0].contains(about), "{text}: {problems:?}");
            assert_eq!(t.window, EditorTheme::ember_dark().window);
        }
    }

    #[test]
    fn a_written_theme_file_reads_back_the_same() {
        let theme = EditorTheme::ember_dark().with_accent(parse_hex("#4FB6A0").unwrap());
        let text = theme_file_text(&theme, "ember-dark");
        assert!(text.contains("\"extends\": \"ember-dark\""), "{text}");
        assert!(text.contains("\"accent\": \"#4FB6A0\""), "{text}");
        assert!(!text.contains("\"window\""), "only what differs: {text}");
        let (back, problems) = read_theme_file(&text);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(back, theme);
        // An unchanged preset still shows the form, with its accent.
        let text = theme_file_text(&EditorTheme::ember_light(), "ember-light");
        assert!(text.contains("\"accent\""), "{text}");
        assert_eq!(read_theme_file(&text).0, EditorTheme::ember_light());
    }

    #[test]
    fn the_settings_pick_the_theme_and_the_accent() {
        let dir = std::env::temp_dir().join(format!("ember-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = EditorSettings::default();
        assert_eq!(resolve(&s, &dir).0, EditorTheme::ember_dark());
        s.set_theme_choice(ThemeChoice::EmberLight);
        assert_eq!(resolve(&s, &dir).0, EditorTheme::ember_light());
        s.set_accent(Some("#C79BF2"));
        let (t, problems) = resolve(&s, &dir);
        assert!(problems.is_empty());
        assert_eq!(t.accent, parse_hex("#C79BF2").unwrap());
        s.set_accent(Some("purple"));
        assert_eq!(resolve(&s, &dir).1.len(), 1);
        s.set_accent(None);
        // The file: missing is a problem (and Ember Dark), then read.
        s.set_theme_choice(ThemeChoice::File);
        let (t, problems) = resolve(&s, &dir);
        assert_eq!(t, EditorTheme::ember_dark());
        assert!(problems[0].starts_with("theme.json:"), "{problems:?}");
        std::fs::write(
            theme_path(&dir),
            r##"{"colors": {"dock": "#16171A", "x": 1}}"##,
        )
        .unwrap();
        let (t, problems) = resolve(&s, &dir);
        assert_eq!(t.dock, parse_hex("#16171A").unwrap());
        assert_eq!(problems, ["theme.json: x: no such token"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restyling_moves_built_widgets_to_the_new_tokens() {
        let (dark, light) = (EditorTheme::ember_dark(), EditorTheme::ember_light());
        let mut tree = NodeTree::new();
        let root = tree.insert(UiRoot::new(dark.ui_theme()));
        tree.set_root(root);
        fn put(tree: &mut NodeTree, root: NodeId, node: impl ember_scene::Node) -> NodeId {
            let id = tree.insert(node);
            tree.attach(id, root).unwrap();
            id
        }
        let panel = put(
            &mut tree,
            root,
            Panel::new()
                .with_background(dark.dock)
                .with_border(1.0, Some(dark.line)),
        );
        let label = put(&mut tree, root, Label::new("x").with_color(dark.text_muted));
        let odd = Color::new(0.1, 0.9, 0.3, 1.0);
        let other = put(&mut tree, root, Label::new("y").with_color(odd));
        assert_eq!(closest_preset(&light), "ember-light");
        assert_eq!(closest_preset(&dark), "ember-dark");
        let n = restyle(&mut tree, root, &dark, &light);
        assert_eq!(n, 3);
        let p = tree.get_as::<Panel>(panel).unwrap();
        assert_eq!(p.background, Some(light.dock));
        assert_eq!(p.border_color, Some(light.line));
        assert_eq!(
            tree.get_as::<Label>(label).unwrap().color,
            Some(light.text_muted)
        );
        assert_eq!(
            tree.get_as::<Label>(other).unwrap().color,
            Some(odd),
            "not a token"
        );
        assert_eq!(
            tree.get_as::<UiRoot>(root).unwrap().theme().text,
            light.text
        );
        // And back.
        restyle(&mut tree, root, &light, &dark);
        assert_eq!(
            tree.get_as::<Panel>(panel).unwrap().background,
            Some(dark.dock)
        );
    }
}
