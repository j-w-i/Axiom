//! What a program in a terminal asks of the mouse.

use serde::{Deserialize, Serialize};

/// Which of a person's presses and moves a program in a terminal has asked to be told of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    /// None: the mouse selects text.
    #[default]
    None,
    Press,
    /// Presses and releases.
    Release,
    /// Those, and moves with a button held.
    Drag,
    /// Those, and every move.
    Motion,
}

impl Mouse {
    pub fn none(&self) -> bool {
        *self == Self::None
    }
}
