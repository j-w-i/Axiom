//! The pull request of the branch that is out, as GitHub has it (decision 0040). What is in it was
//! written by others: it says nothing to an agent and allows nothing.

use serde::{Deserialize, Serialize};

use crate::not;

/// What was found for the branch that is out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullLook {
    /// Whose repository on github.com: `owner/name`.
    pub on: String,
    /// The branch there that the one that is out is sent to.
    pub branch: String,
    /// Absent: there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<Pull>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pull {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: PullState,
    #[serde(default, skip_serializing_if = "not")]
    pub draft: bool,
    /// The branch it is to go into.
    pub base: String,
    /// The commit GitHub has of it: its checks are of that one.
    pub head: String,
    /// It cannot go in as it is: both sides have changed the same.
    #[serde(default, skip_serializing_if = "not")]
    pub conflicts: bool,
    pub checks: Vec<PullCheck>,
    /// The last first.
    pub comments: Vec<PullComment>,
    /// There are more checks or comments than these, or longer ones.
    #[serde(default, skip_serializing_if = "not")]
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Merged,
    Closed,
    /// Of a later version.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullCheck {
    pub name: String,
    pub state: CheckState,
    /// Where more is said of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Running,
    Passed,
    Failed,
    Skipped,
    /// GitHub says something this version does not know.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullComment {
    pub id: String,
    /// Their name on GitHub.
    pub author: String,
    /// As GitHub writes a time: `2026-12-22T04:00:00Z`.
    pub at: String,
    /// The file it is about, if it is about one, and the line of it, if that is there still.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub body: String,
}

/// One was opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullOpened {
    pub number: u64,
    pub url: String,
}
