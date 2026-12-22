//! Schedules (decision 0027): a time and a prompt, in a folder, with an access.

use serde::{Deserialize, Serialize};

use crate::{Access, AgentId, Execution, Outcome, SessionId, not};

/// What is to be done, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub name: String,
    /// The folder, by its whole path.
    pub workspace: String,
    /// As `agent.add` takes it.
    pub execution: Execution,
    pub access: Access,
    #[serde(default, skip_serializing_if = "not")]
    pub trust: bool,
    #[serde(default, skip_serializing_if = "not")]
    pub apart: bool,
    /// What the agent is told.
    pub text: String,
    pub when: When,
}

/// By the clock of the computer the host runs on. `minute` is of the day, from 0 to 1439.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum When {
    /// `day` as in `2026-12-24`.
    Once { day: String, minute: u16 },
    /// 1 is Monday, 7 Sunday; none: every day.
    Daily {
        minute: u16,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        days: Vec<u8>,
    },
    /// So many minutes after it was set or turned on, and again after as many.
    Every { minutes: u32 },
    #[serde(other)]
    Unknown,
}

/// A schedule as the host keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleInfo {
    pub id: String,
    #[serde(flatten)]
    pub what: Schedule,
    pub on: bool,
    /// Why the host turned it off itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// When it starts next, in milliseconds; absent while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
    /// The last times it came, the last one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub past: Vec<Turn>,
}

/// One time that it came, and what came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// The time it was for.
    pub at: u64,
    /// When the host turned to it: later than `at` if it was away.
    pub began: u64,
    pub came: Came,
    /// Where it can be read. One that was refused has it if there was a session of it already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentId>,
    /// How its run ended, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// What went wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Times right before this one at which nothing was started either: the host was away, or what
    /// had been started was still at work.
    #[serde(default, skip_serializing_if = "none")]
    pub before: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Came {
    Started,
    /// It could not be started.
    Refused,
    /// The host was away, for too long.
    Missed,
    /// What it had started before was still at work, or waited for a person.
    Skipped,
    #[serde(other)]
    Unknown,
}

// By reference: serde calls it.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn none(n: &u32) -> bool {
    *n == 0
}
