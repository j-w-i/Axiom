//! Why a run began that nobody's word began, and what comes of going on with one that was cut short.

use serde::{Deserialize, Serialize};

use crate::RunId;

/// Why a run began, where nothing new was said to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Its program went on by itself: something it had left in the background came to an end.
    Itself,
    /// The run before it was cut short by the end of the host, and its person had it go on.
    Continued,
    #[serde(other)]
    Unknown,
}

/// What came of `agent.continue`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Continued {
    /// The run that began. None: nothing did, see `anew`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    /// Its program cannot take up what was said before. Asked again with `anew`, it begins again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anew: bool,
}
