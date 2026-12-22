//! What comes of `session.delete`.

use serde::{Deserialize, Serialize};

use crate::{AgentId, not};

/// What whoever has a session open is told, as a fault, when it was deleted.
pub const DELETED: &str = "this session was deleted";

/// It is gone; or it is not, and why: then nothing was changed. What is said here can be allowed with
/// `stop` and `lose`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleted {
    #[serde(default, skip_serializing_if = "not")]
    pub gone: bool,
    /// Agents are at work in it.
    #[serde(default, skip_serializing_if = "not")]
    pub works: bool,
    /// Agents whose copy of the folder has something that is nowhere else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<OnlyIn>,
}

/// An agent whose copy has something that the folder has not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlyIn {
    pub agent: AgentId,
    pub name: String,
    /// Files or folders. Absent: that cannot be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
}
