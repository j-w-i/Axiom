//! A search over all sessions, for a person: what they are called, and what was said in them.
//!
//! It is offered to no agent. Sessions are of any folder, and one that works in one of them is not to
//! learn what was said in another (SI-21).

use axiom_proto::{ErrorCode, MOST_HITS, SEARCH_WORDS, Searched, WireError};

use crate::store::Store;

pub async fn search(
    store: &Store,
    words: String,
    limit: Option<u32>,
) -> Result<Searched, WireError> {
    if words.len() > SEARCH_WORDS {
        return Err(WireError::new(
            ErrorCode::BadRequest,
            format!("at most {SEARCH_WORDS} bytes are looked for"),
        ));
    }
    let limit = limit.unwrap_or(MOST_HITS).clamp(1, MOST_HITS) as usize;
    store.search(words, limit).await.map_err(|e| WireError::new(ErrorCode::Internal, e.to_string()))
}
