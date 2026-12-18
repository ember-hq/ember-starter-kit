# Ember editor icons

Original drawings made for the Ember editor (v0.4, round D7.2). They are
part of the engine and under its license: MIT OR Apache-2.0, at your
option (`LICENSE-MIT`, `LICENSE-APACHE` at the repository root).

## The style

- A 20 × 20 grid (`viewBox="0 0 20 20"`), kept 1 unit clear of the edge.
- Lines 1.5 wide, round caps and joins, no fill; solid marks (Play,
  Pause, Stop, small dots) are filled.
- White (`#fff`) only: the editor tints them.

## Files

- `*.svg`: commands, tools, panels, states and files.
- `nodes/<kind>/<Class>.svg`: one per built-in node class, by kind
  (`base`, `visual`, `physics`, `motion`); the file name is the class.

`make icons` (`cargo run -p xtask -- icons`) draws them into
`../icons@1x.png` (20 px cells) and `../icons@2x.png` (40 px cells) and
writes `../../src/icons_table.rs`. `cargo test -p xtask` fails while
those are older than the SVGs.
