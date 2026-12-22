//! How a person has arranged their sessions: what is pinned, set aside and put off. It is their desk
//! and not a session's history: no event says it, and nothing about it makes a session look worked in.

use serde::{Deserialize, Serialize};

use crate::{SessionId, not};

/// Most sessions of one `session.arrange`.
pub const MOST_ARRANGED: usize = 100;
/// Most that are pinned.
pub const MOST_PINNED: usize = 50;
/// Of [`Arranged::titled_by`]: a person's own title, which nothing names over.
pub const PERSON: &str = "person";

/// What is said of one session. It is set aside, or snoozed, or neither; never both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arranged {
    #[serde(default, skip_serializing_if = "not")]
    pub pinned: bool,
    /// Where it stands among the pinned: they are in the order of this text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Since when it is set aside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<u64>,
    /// What set it aside, if that was no person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside_why: Option<String>,
    /// Since when it is snoozed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_at: Option<u64>,
    /// When it is back; absent while `snoozed_at` is there: when it is woken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<u64>,
    /// Who gave it its title, if somebody did: [`PERSON`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titled_by: Option<String>,
}

/// What `session.arrange` does with each of its sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Arrange {
    /// Among the pinned, after the last. It is brought back from where it was put.
    Pin {},
    Unpin {},
    /// Of one that is pinned: behind another, or first.
    Place {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<SessionId>,
    },
    /// Out of the way until somebody speaks in it. Refused while something runs in it or asks.
    Aside {},
    Back {},
    /// Out of sight until then (milliseconds since 1970), or until it is woken.
    Snooze {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<u64>,
    },
    Wake {},
    /// Puts back what an earlier answer said was there. The call names no sessions; these do. Refused
    /// if one of them has been arranged since.
    Restore {
        before: Vec<Before>,
    },
}

/// How a session was arranged before it was changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
    pub session: SessionId,
    /// Of the change that was made: it rises with each of this session.
    pub revision: u64,
    pub was: Arranged,
}

/// Sessions are set aside by themselves after so many days without a word; absent: they are not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
}
/// Most days of an [`AsideRule`].
pub const MOST_DAYS: u32 = 365;
