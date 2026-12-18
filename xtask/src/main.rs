//! Workspace housekeeping. Run with `cargo run -p xtask -- <command>`.
//!
//!   check-layers    — every ember-* crate's declared deps follow the
//!                     layer table in check_layers.rs.
//!   check-macroquad — macroquad/miniquad imports appear only in the
//!                     two backend crates or in the allowlist.
//!   icons [--check] — the editor's icon sheets and table from its SVGs
//!                     (icons.rs); `--check` fails when they are stale.

mod check_layers;
mod check_macroquad;
mod icons;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().cloned().unwrap_or_else(|| "help".into());
    let result = match cmd.as_str() {
        "check-layers" => check_layers::run(),
        "check-macroquad" => check_macroquad::run(),
        "icons" => icons::run(&args[1..]),
        "help" | "--help" | "-h" => {
            eprintln!(
                "Usage: cargo run -p xtask -- <check-layers|check-macroquad|icons [--check]>"
            );
            Ok(())
        }
        other => Err(format!("unknown command: {other}")),
    };
    if let Err(e) = result {
        eprintln!("xtask: {e}");
        std::process::exit(1);
    }
}
