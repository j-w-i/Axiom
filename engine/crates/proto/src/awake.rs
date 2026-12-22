//! Whether the computer is kept awake while agents work.

use serde::{Deserialize, Serialize};

/// When its person wants that.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StayAwake {
    #[default]
    Never,
    /// While agents work.
    Working,
    /// While agents work and it is not on its battery.
    Plugged,
    #[serde(other)]
    Unknown,
}

/// Whether it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    #[default]
    No,
    Yes,
    /// It cannot be done here: [`Awake::why`].
    Unavailable,
    #[serde(other)]
    Unknown,
}

/// What `awake.look` and `awake.set` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Awake {
    pub stay: StayAwake,
    pub held: Held,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}
