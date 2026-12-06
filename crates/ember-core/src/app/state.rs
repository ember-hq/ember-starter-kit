//! Game states.

/// The overall state of a game.
///
/// A shared skeleton for simple games:
/// - `Start`: the title screen, waiting for input to begin.
/// - `Playing`: the game is running.
/// - `LevelCleared`: between two levels (optional).
/// - `GameOver`: the player lost.
/// - `Win`: the player won.
///
/// **Convention**: a game without levels never sets `LevelCleared`;
/// it costs nothing, it is just there.
#[derive(PartialEq, Eq, Debug, Clone, Copy, Hash)]
pub enum GameState {
    Start,
    Playing,
    LevelCleared,
    GameOver,
    Win,
}

impl GameState {
    /// True while the game is active (`Playing` or `LevelCleared`).
    pub fn is_active(self) -> bool {
        matches!(self, GameState::Playing | GameState::LevelCleared)
    }

    /// True once the game is over (`GameOver` or `Win`).
    pub fn is_terminal(self) -> bool {
        matches!(self, GameState::GameOver | GameState::Win)
    }

    /// True on the title screen.
    pub fn is_start(self) -> bool {
        self == GameState::Start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_active() {
        assert!(GameState::Playing.is_active());
        assert!(GameState::LevelCleared.is_active());
        assert!(!GameState::Start.is_active());
        assert!(!GameState::GameOver.is_active());
        assert!(!GameState::Win.is_active());
    }

    #[test]
    fn test_is_terminal() {
        assert!(GameState::GameOver.is_terminal());
        assert!(GameState::Win.is_terminal());
        assert!(!GameState::Playing.is_terminal());
        assert!(!GameState::Start.is_terminal());
    }

    #[test]
    fn test_is_start() {
        assert!(GameState::Start.is_start());
        assert!(!GameState::Playing.is_start());
    }
}
