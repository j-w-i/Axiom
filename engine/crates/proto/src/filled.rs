//! Words from outside for the box of a new session.

use serde::{Deserialize, Serialize};

/// So many characters are handed in at once, and no more.
pub const PROMPT: usize = 8000;

/// What stands in the box, and where it is from is said beside it. Nothing is sent of itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
    pub prompt: String,
    /// Characters that cannot be seen were in it, and were taken out: so many.
    #[serde(default, skip_serializing_if = "none")]
    pub hidden: u32,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn none(n: &u32) -> bool {
    *n == 0
}
