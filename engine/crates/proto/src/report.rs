//! How the host is, for its person to read and, if they want to, to give to somebody.

use serde::{Deserialize, Serialize};

use crate::Fault;

/// What `host.report` answers. Names, titles, folders and words of sessions are in no part of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub version: String,
    /// As `linux x86_64`.
    pub os: String,
    /// Seconds since it began.
    pub up: u64,
    pub clients: u64,
    /// Runs that are on.
    pub runs: u64,
    pub journal: JournalStand,
    /// The programs that run agents, and whether each was found.
    #[serde(default)]
    pub harnesses: Vec<Runner>,
    /// What is wrong, in words, each with what to do about it. None: all is well.
    #[serde(default)]
    pub wrong: Vec<String>,
    /// Sessions that cannot be read or written, the first of them.
    #[serde(default)]
    pub faults: Vec<Fault>,
    /// The last lines of its log.
    #[serde(default)]
    pub log: Vec<Logged>,
    /// All of this to be read, and to be given away as it stands here.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalStand {
    /// Of all its files.
    pub bytes: u64,
    pub sessions: u64,
    pub schema: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runner {
    /// [`crate::HarnessInfo::id`].
    pub id: String,
    pub found: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logged {
    pub at: u64,
    pub words: String,
}
