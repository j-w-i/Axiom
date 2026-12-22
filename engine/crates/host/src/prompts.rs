//! What has been said to an agent that it has not heard: taken back by who said it, or said now.
//!
//! The journal's `pending` is the truth of what waits. The events beside it are said after it has
//! changed, and before a program is told anything (`Attempt::give`): what was said, waits no longer
//! and has no word of having been heard or taken back was lost with a host in between, and nobody has
//! heard it.

use axiom_proto::{AgentId, Body, ErrorCode, ItemId, ItemKind, RunId, SessionId, WireError};

use crate::{agents::Slot, said::FROM_AGENT, store::Store};

/// Of a session's last events, those that are looked through.
const AMONG: u32 = 20_000;
/// Bytes of the longest event in which a prompt says its name: with as much as can go with it, each
/// name escaped.
const BEGINS: u32 = 16 * 1024;

/// What has become of something that was said.
enum Fate {
    /// It waits: its words.
    Waits(String),
    Heard,
    Taken,
}

fn internal(e: impl ToString) -> WireError {
    WireError::new(ErrorCode::Internal, e.to_string())
}

fn heard() -> WireError {
    WireError::new(ErrorCode::Heard, "the agent has heard it already")
}

fn gone() -> WireError {
    WireError::new(ErrorCode::NotFound, "it was taken back already")
}

/// What has become of `item`, as far as a person may ask: only of what they said themself.
async fn fate(
    store: &Store,
    session: &SessionId,
    agent: &AgentId,
    item: &ItemId,
) -> Result<Fate, WireError> {
    let waits = store.pending(session.clone(), agent.clone()).await.map_err(internal)?;
    if let Some((_, text)) = waits.into_iter().find(|(i, _)| i == item) {
        // It keeps its chain (SI-23), and nobody's words are passed off as another's (SI-17).
        if text.starts_with(FROM_AGENT) {
            return Err(WireError::new(
                ErrorCode::BadRequest,
                "another agent said it: it is not yours to take back",
            ));
        }
        return Ok(Fate::Waits(text));
    }
    let all = store
        .last_with(session.clone(), item.0.clone(), AMONG, u32::MAX)
        .await
        .map_err(internal)?;
    let (mut own, mut waited, mut text) = (false, false, None);
    for b in all {
        match b {
            Body::PromptHeard { items, .. } if items.contains(item) => return Ok(Fate::Heard),
            Body::PromptTaken { item: i, .. } if i == *item => return Ok(Fate::Taken),
            Body::PromptWaits { item: i, .. } if i == *item => waited = true,
            Body::ItemEnded { item: i, text: t, .. } if i == *item => text = Some(t),
            Body::ItemStarted { item: i, agent: a, kind: ItemKind::Prompt, name, .. }
                if i == *item =>
            {
                own = a == *agent && name.is_empty();
            }
            _ => {}
        }
    }
    match text {
        // Lost: it was never told.
        Some(t) if own && waited => Ok(Fate::Waits(t)),
        // Said before there was word of what waits, or nobody's.
        _ => Ok(Fate::Heard),
    }
}

/// Takes it back: its words. What is told the agent at this moment is told it whole.
pub async fn take(
    store: &Store,
    slot: &Slot,
    session: &SessionId,
    agent: &AgentId,
    item: &ItemId,
) -> Result<String, WireError> {
    let _telling = slot.telling.lock().await;
    let _saying = slot.saying.lock().await;
    match fate(store, session, agent, item).await? {
        Fate::Waits(text) => {
            let taken = store.take_back(session.clone(), agent.clone(), item.clone());
            taken.await.map_err(internal)?;
            slot.later().remove(item);
            Ok(text)
        }
        Fate::Heard => Err(heard()),
        Fate::Taken => Err(gone()),
    }
}

/// What waits, to be said now: its words. Kept again, if it was lost.
pub async fn waits(
    store: &Store,
    slot: &Slot,
    session: &SessionId,
    agent: &AgentId,
    item: &ItemId,
) -> Result<String, WireError> {
    let _telling = slot.telling.lock().await;
    let _saying = slot.saying.lock().await;
    match fate(store, session, agent, item).await? {
        Fate::Waits(text) => {
            let all = store.pending(session.clone(), agent.clone()).await.map_err(internal)?;
            if !all.iter().any(|(i, _)| i == item) {
                let put =
                    store.put_pending(session.clone(), agent.clone(), item.clone(), text.clone());
                put.await.map_err(internal)?;
            }
            Ok(text)
        }
        Fate::Heard => Err(heard()),
        Fate::Taken => Err(gone()),
    }
}

/// What was said under a name.
pub enum Before {
    /// In this run.
    Said(RunId),
    /// In this run, and it waits still.
    Waits(RunId),
    /// It was lost, and is nowhere: this was its item.
    Lost(ItemId),
}

/// Whether something of this name was said, if the host has forgotten that it was: it may have been
/// said to another host.
pub async fn before(
    store: &Store,
    slot: &Slot,
    session: &SessionId,
    agent: &AgentId,
    key: &str,
) -> Result<Option<Before>, WireError> {
    // As the journal has it, without its quotes: a name may have characters that are escaped there.
    let written = serde_json::to_string(key).map_err(internal)?;
    let written = written[1..written.len() - 1].to_owned();
    let all = store.last_with(session.clone(), written, AMONG, BEGINS).await.map_err(internal)?;
    let said =
        all.into_iter().find_map(|b| match b {
            Body::ItemStarted {
                item, run, agent: a, kind: ItemKind::Prompt, key: Some(k), ..
            } if a == *agent && k == key => Some((item, run)),
            _ => None,
        });
    let Some((item, run)) = said else { return Ok(None) };
    let _telling = slot.telling.lock().await;
    let waits = store.pending(session.clone(), agent.clone()).await.map_err(internal)?;
    if waits.iter().any(|(i, _)| *i == item) {
        return Ok(Some(Before::Waits(run)));
    }
    Ok(Some(match fate(store, session, agent, &item).await? {
        Fate::Waits(_) => Before::Lost(item),
        Fate::Heard | Fate::Taken => Before::Said(run),
    }))
}
