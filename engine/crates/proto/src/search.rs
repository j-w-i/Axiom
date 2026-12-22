//! What a person looks for in all of their sessions: `session.search`.

use serde::{Deserialize, Serialize};

use crate::{AgentId, ItemId, SessionId, limits, not};

/// Most places of one answer, and as many as there are if nothing is said of it.
pub const MOST_HITS: u32 = 50;
/// Longest words that are looked for, in bytes.
pub const SEARCH_WORDS: usize = 500;
/// Of what was said around a place, in characters.
pub const SNIPPET: usize = 240;

/// The sessions that are called so, and those in which it was said, one place of each: a session can
/// be both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Searched {
    /// First those whose title or folder holds the words, then those in which they were said; the
    /// last first.
    pub hits: Vec<FoundSession>,
    /// What was said before Axiom kept an index is still being read: there may be more later.
    #[serde(default, skip_serializing_if = "not")]
    pub building: bool,
    /// There is more than is said here: it would have taken too long, or be too much.
    #[serde(default, skip_serializing_if = "not")]
    pub more: bool,
}

/// A session, and where in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSession {
    pub session: SessionId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// When it was said, or when the session was last worked in.
    pub at: u64,
    /// Absent: the session itself is called so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<FoundSaid>,
}

/// Something that was said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSaid {
    pub agent: AgentId,
    pub item: ItemId,
    /// Who said it: an agent, by its name. Empty: its person.
    pub by: String,
    /// At most [`SNIPPET`] characters of it, in one line.
    pub snippet: String,
    /// Where the words are in `snippet`: from and to, in characters (Unicode scalar values).
    pub marks: Vec<(u32, u32)>,
}

impl FoundSession {
    /// Within what a session may be called.
    pub fn fit(&mut self) {
        limits::clip(&mut self.title, limits::TITLE);
        if let Some(w) = &mut self.workspace {
            limits::clip(w, limits::WORKSPACE);
        }
        if let Some(p) = &mut self.said {
            limits::clip(&mut p.by, limits::TITLE);
        }
    }
}
