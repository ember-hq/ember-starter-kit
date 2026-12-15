//! Layer discipline: every ember-* crate may depend only on strictly
//! lower layers (the engine's layer table), and every game under `games/`
//! reaches the engine through the `ember` facade only (v0.3 A4); the
//! editor is allowed as a dev-dependency, since it is a tool.
//! Some third-party crates belong to one engine crate only (`OWNED`): the
//! script VM lives in `ember-script` (ADR-068), like macroquad lives in the
//! backends (check-macroquad).
//! Uses package names (hyphenated), matching `cargo metadata`.

use std::process::Command;

const ALLOWED: &[(&str, &[&str])] = &[
    (
        "ember",
        &[
            "ember-scene",
            "ember-ui",
            "ember-assets",
            "ember-servers",
            "ember-input",
            "ember-core",
            "ember-render-macroquad",
            "ember-audio-macroquad",
            "ember-macros",
            // Behind the `script` feature (ADR-068).
            "ember-script",
        ],
    ),
    // L4 tool: plays any project folder through the facade (ADR-067).
    ("ember-player", &["ember"]),
    // L4 tool: everything below it, like the facade.
    (
        "ember-editor",
        &[
            "ember-scene",
            "ember-ui",
            "ember-assets",
            "ember-servers",
            "ember-input",
            "ember-core",
            "ember-render-macroquad",
            "ember-audio-macroquad",
            "ember-macros",
            // Reads scripts' exports and signals; runs them in Play (v0.3 E4).
            "ember-script",
        ],
    ),
    (
        "ember-scene",
        &[
            "ember-servers",
            "ember-assets",
            "ember-core",
            "ember-input",
            "ember-macros",
        ],
    ),
    (
        "ember-ui",
        &["ember-scene", "ember-servers", "ember-input", "ember-core"],
    ),
    ("ember-assets", &["ember-core", "ember-servers"]),
    ("ember-input", &["ember-core"]),
    (
        "ember-render-macroquad",
        &["ember-servers", "ember-core", "ember-input"],
    ),
    ("ember-audio-macroquad", &["ember-servers", "ember-core"]),
    ("ember-servers", &["ember-core"]),
    ("ember-macros", &[]), // ADR-016: proc-macro hygiene
    ("ember-core", &[]),
    // L3: the script VM (ADR-068); S1 adds the scene, input and asset links.
    (
        "ember-script",
        &[
            "ember-scene",
            "ember-servers",
            "ember-assets",
            "ember-input",
            "ember-core",
        ],
    ),
];

/// Third-party crates only one workspace crate may depend on directly.
const OWNED: &[(&str, &str)] = &[("mlua", "ember-script")];

/// What a game may depend on: the facade, and the editor as a
/// dev-dependency (its `edit` example or tests).
fn game_may_use(dep: &str, dev: bool) -> bool {
    dep == "ember" || (dev && dep == "ember-editor")
}

pub fn run() -> Result<(), String> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("parse metadata: {e}"))?;
    let packages = json["packages"]
        .as_array()
        .ok_or("metadata has no packages")?;

    // Crates listed in ALLOWED follow the layer table. Games follow
    // GAME_ALLOWED. Everything else (xtask, future tools) may depend on
    // any engine crate.
    let engine_names: std::collections::HashSet<&str> = ALLOWED.iter().map(|(n, _)| *n).collect();

    let mut errors = Vec::new();
    for pkg in packages {
        let name = pkg["name"].as_str().unwrap_or("");
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let dn = dep["name"].as_str().unwrap_or("");
            if let Some((_, owner)) = OWNED.iter().find(|(d, _)| *d == dn)
                && *owner != name
            {
                errors.push(format!("{name} -> {dn}: only {owner} may use it"));
            }
        }
        let manifest = pkg["manifest_path"]
            .as_str()
            .unwrap_or("")
            .replace('\\', "/");
        if manifest.contains("/games/") {
            for dep in pkg["dependencies"].as_array().into_iter().flatten() {
                let dn = dep["name"].as_str().unwrap_or("");
                let dev = dep["kind"].as_str() == Some("dev");
                if engine_names.contains(dn) && !game_may_use(dn, dev) {
                    let kind = if dev { " (dev)" } else { "" };
                    errors.push(format!("{name} -> {dn}{kind}: games use `ember` only"));
                }
            }
            continue;
        }
        let Some(allowed) = ALLOWED.iter().find(|(n, _)| *n == name).map(|(_, a)| *a) else {
            // Not a recognized engine crate — skip.
            continue;
        };
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let dn = dep["name"].as_str().unwrap_or("");
            if engine_names.contains(dn) && !allowed.contains(&dn) {
                errors.push(format!("{name} -> {dn}"));
            }
        }
    }

    if errors.is_empty() {
        eprintln!("check-layers: OK");
        Ok(())
    } else {
        Err(format!(
            "layer violations (see xtask/src/check_layers.rs):\n  {}",
            errors.join("\n  ")
        ))
    }
}
