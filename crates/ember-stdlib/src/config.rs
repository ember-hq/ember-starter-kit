//! Configuration from environment variables.
//!
//! Helpers to read a `.env` file and parse typed values. A game calls
//! `load_dotenv_from` once, then reads its values with `env_f32`,
//! `env_i32`, `env_u32`, `env_color`.

use ember_core::Color;
use std::path::Path;
use std::sync::OnceLock;

/// Loads the `.env` file in `manifest_dir`.
///
/// Call it from the game's `config.rs`:
/// ```ignore
/// let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
/// ember_stdlib::config::load_dotenv_from(&manifest_dir, "Snake");
/// ```
pub fn load_dotenv_from(manifest_dir: &Path, game_name: &str) {
    let env_path = manifest_dir.join(".env");
    if env_path.exists() {
        dotenvy::from_path(&env_path).ok();
        println!(".env loaded for {}", game_name);
    } else {
        println!("no .env found for {}, using defaults", game_name);
    }
}

/// Reads an `f32` environment variable, or returns `default`.
pub fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// Reads an `i32` environment variable, or returns `default`.
pub fn env_i32(key: &str, default: i32) -> i32 {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// Reads a `u32` environment variable, or returns `default`.
pub fn env_u32(key: &str, default: u32) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// Reads an RGBA colour from 4 environment variables.
pub fn env_color(prefix: &str, default: Color) -> Color {
    let r = env_f32(&format!("{}_R", prefix), default.r);
    let g = env_f32(&format!("{}_G", prefix), default.g);
    let b = env_f32(&format!("{}_B", prefix), default.b);
    let a = env_f32(&format!("{}_A", prefix), default.a);
    Color::new(r, g, b, a)
}

/// Loads the calling crate's `.env` **once per process**.
///
/// Wraps the `OnceLock` + `load_dotenv_from` pattern games repeated.
/// `manifest_dir` must come from `env!("CARGO_MANIFEST_DIR")` **in the
/// calling crate** (not this one), or the `.env` looked for would be
/// `ember-stdlib`'s.
///
/// In a game's `config.rs`:
/// ```ignore
/// let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
/// ember_stdlib::config::load_dotenv_once(&manifest_dir, "Pong");
/// ```
pub fn load_dotenv_once(manifest_dir: &Path, game_name: &str) {
    // One global OnceLock: each game binary has a single `.env`. A binary
    // running several games would need a `HashMap<String, ()>` or a
    // `OnceLock` per game.
    static ENV_LOADED: OnceLock<()> = OnceLock::new();
    ENV_LOADED.get_or_init(|| {
        load_dotenv_from(manifest_dir, game_name);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_env_f32_returns_default_when_missing() {
        let v = env_f32("EMBER_TEST_DOES_NOT_EXIST_12345", 42.5);
        assert_eq!(v, 42.5);
    }

    #[test]
    fn test_env_i32_returns_default_when_missing() {
        let v = env_i32("EMBER_TEST_DOES_NOT_EXIST_12345", -7);
        assert_eq!(v, -7);
    }

    #[test]
    fn test_env_u32_returns_default_when_missing() {
        let v = env_u32("EMBER_TEST_DOES_NOT_EXIST_12345", 99);
        assert_eq!(v, 99);
    }

    #[test]
    fn test_env_color_returns_default_when_missing() {
        let default = Color::new(0.1, 0.2, 0.3, 0.4);
        let c = env_color("EMBER_TEST_COLOR_DOES_NOT_EXIST_12345", default);
        assert_eq!(c.r, 0.1);
        assert_eq!(c.g, 0.2);
        assert_eq!(c.b, 0.3);
        assert_eq!(c.a, 0.4);
    }

    #[test]
    fn test_load_dotenv_once_is_idempotent() {
        // Calling it twice must not panic, and loads only once. The folder
        // does not exist, so load_dotenv_from prints a warning and does not
        // panic.
        let fake = std::path::Path::new("/tmp/ember_test_does_not_exist_12345");
        load_dotenv_once(fake, "Test");
        load_dotenv_once(fake, "Test");
        // No assertion: the test checks there is no panic and that the
        // OnceLock does not block the second call.
    }
}
