//! Generic application pieces.
//!
//! `GameState`, the game states a simple game moves through:
//! Start, Playing, LevelCleared, GameOver, Win.

pub mod state;

pub use state::GameState;
