//! Branches, as a person chooses among them (decision 0018).

use serde::{Deserialize, Serialize};

use crate::not;

/// A branch of a repository's own, or one of a remote's as of the last fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    /// `main`, or `origin/main` of a remote's.
    pub name: String,
    /// It is a remote's.
    #[serde(default, skip_serializing_if = "not")]
    pub remote: bool,
    /// It is the one that is out.
    #[serde(default, skip_serializing_if = "not")]
    pub current: bool,
    /// The one it follows, if git knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// When its last commit was made, in seconds.
    pub at: u64,
}

/// A branch is out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switched {
    pub branch: String,
    /// In words: also what it was made from, or that it was here already.
    pub said: String,
}
