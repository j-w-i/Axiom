//! Earlier conversations of the person's own programs, brought in from the programs' own files
//! (decision 0026).

use serde::{Deserialize, Serialize};

use crate::{AgentId, SessionId};

/// Where the beginning of a session is from. Everything of the session up to the event `until` was
/// said elsewhere: it is no usage, no request and no approval, and nobody here has checked it
/// (SI-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtIn {
    pub agent: AgentId,
    /// [`crate::HarnessInfo::id`] of the program it was held in.
    pub program: String,
    /// The conversation, as that program names it.
    pub id: String,
    /// When it was brought in, milliseconds.
    pub at: u64,
    pub until: u64,
    #[serde(default)]
    pub left: LeftOut,
}

/// What of a conversation was not kept, beside what never is: what tools were given and gave,
/// thinking, pictures.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// Messages between the first and the last that are kept.
    #[serde(default, skip_serializing_if = "crate::none")]
    pub messages: u64,
    /// Lines of its file that were too long to be read.
    #[serde(default, skip_serializing_if = "crate::none")]
    pub lines: u64,
    /// Secrets that were taken out.
    #[serde(default, skip_serializing_if = "crate::none")]
    pub secrets: u64,
    /// It goes on from another one, whose part is not here.
    #[serde(default, skip_serializing_if = "crate::not")]
    pub beginning: bool,
    /// The file is longer than what is read of one: its end is not here.
    #[serde(default, skip_serializing_if = "crate::not")]
    pub end: bool,
}

/// What was found of a program's conversations in one folder, the last first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looked {
    pub conversations: Vec<Conversation>,
    /// All of the program's files were looked at.
    pub whole: bool,
    /// Files, of whatever folder, that the program has compressed: they are not read.
    #[serde(default, skip_serializing_if = "crate::none")]
    pub packed: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// As the program names it.
    pub id: String,
    /// As the program calls it, or what was said first; empty if neither was found.
    pub title: String,
    /// When something was last said in it, milliseconds.
    pub at: u64,
    /// The size of its file.
    pub bytes: u64,
    /// It is here already, as this session: brought in before, or held here from the beginning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
}

/// What came of bringing one in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brought {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// It was here already.
    #[serde(default, skip_serializing_if = "crate::not")]
    pub before: bool,
    /// Why it is not here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The program's own file of a conversation that was brought in and not yet gone on with here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    pub agent: AgentId,
    pub program: String,
    pub state: OriginalState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginalState {
    /// As it was when it was read.
    Same,
    /// Something was written to it since.
    Changed,
    /// It is not where it was.
    Gone,
    #[serde(other)]
    Unknown,
}
