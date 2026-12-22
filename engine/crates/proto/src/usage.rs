//! What was used and what it cost, added up over time (decision 0037).

use serde::{Deserialize, Serialize};

use crate::{Lane, Provenance};

/// Most rows in one answer.
pub const USAGE_ROWS: usize = 400;
/// Most costs in one row: one for each currency, who is paid and how it is known.
pub const USAGE_COSTS: usize = 16;

/// What a row is of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageBy {
    #[default]
    Day,
    Model,
    Account,
    Session,
}

/// One cost. Two currencies are never added up, nor what is paid with what would have been.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageCost {
    pub amount: f64,
    pub currency: String,
    /// Only by [`Lane::Key`] it was paid. By a plan or a program it is what the API would have
    /// charged.
    #[serde(default)]
    pub lane: Lane,
    pub provenance: Provenance,
}

/// What was used in one day, of one model, on one account or in one session. A figure that is absent
/// was told by nobody, and is not nothing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageRow {
    /// The day as `2026-12-22`, the model, the connection or the session. Absent: not known, or a
    /// session that is gone; of an account, the program's own sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Of an account: the program that ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    /// Of a session: what it is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Tokens that were read anew: without what came from a cache or was written to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
    /// With what it thought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    /// Of `output`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    /// The least certain of how the tokens are known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub costs: Vec<UsageCost>,
    /// Runs that have ended.
    #[serde(default)]
    pub runs: u64,
    /// Of `runs`, those of which nobody said how many tokens they took.
    #[serde(default)]
    pub untold: u64,
    /// Of `runs`, those of which nobody said what they cost.
    #[serde(default)]
    pub unpriced: u64,
}

/// What `usage.sum` answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageSum {
    /// All of it together, also what is in no row.
    pub all: UsageRow,
    /// Days in their order; of anything else, what used most first.
    #[serde(default)]
    pub rows: Vec<UsageRow>,
    /// How many rows there were beyond [`USAGE_ROWS`].
    #[serde(default, skip_serializing_if = "crate::none")]
    pub more: u64,
}
