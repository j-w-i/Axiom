//! What is said to an agent that is at work, until it has heard it.

use serde::{Deserialize, Serialize};

/// When something said to an agent that is at work is told it. One that is not is told at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// As soon as it can hear it.
    #[default]
    Now,
    /// After the turn it is in.
    After,
}

/// What an agent's program does with words that reach it while it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hears {
    /// It hears them in the turn it is in.
    Now,
    /// It takes one thing at a time: it is told them after its turn.
    After,
    /// It takes them, and decides itself when it hears them.
    Decides,
    #[serde(other)]
    Unknown,
}
