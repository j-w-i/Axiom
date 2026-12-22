//! Runs that nobody's word begins: one that goes on after the host was gone, at the asking of its
//! person, and what a program does by itself (decision 0032). And the stop that is written down before
//! it is told, so that what was stopped is never taken for cut short.

use super::*;
use crate::agents::Slot as Place;
use axiom_journal::WORKED;

/// How long a stop waits to be in the journal. It is told all the same.
const WRITTEN: Duration = Duration::from_secs(1);
/// How long a run may take to let go of its place for the next.
const ROOM: Duration = Duration::from_secs(5);

/// Axiom's own words, told as that, to one whose last turn was cut short.
const CUT_SHORT: &str = "Your last turn was cut short when Axiom's host ended. What you had started \
     may be done, half done or still running. Look before you repeat anything that changes something; \
     if you cannot tell, say so.";
/// To one that does not know of it.
const ANEW: &str = "This was asked of you before, and was cut short when Axiom's host ended. You do \
     not have what was said then. What had been started may be done, half done or still running. Look \
     before you repeat anything that changes something; if you cannot tell, say so.";
/// Who says so, where it is shown.
pub(super) const AXIOM: &str = "Axiom";

/// Writes that these runs are to stop, before they are told.
pub(super) async fn stopping(st: &Arc<State>, session: &SessionId, runs: &[RunId]) {
    let live = |r: &&RunId| st.runs().live.get(r).is_some_and(|(_, c)| !*c.borrow());
    let say: Vec<Say> = runs
        .iter()
        .filter(live)
        .map(|run| Say::Event(Body::RunStopping { run: run.clone() }))
        .collect();
    if say.is_empty() {
        return;
    }
    // One that cannot be written is stopped all the same: only a crash in this moment would then
    // show it as cut short.
    let _ = timeout(WRITTEN, async {
        let s = st.open(session).await.ok()?;
        s.say(say).await.ok()?;
        s.sync().await.ok()
    })
    .await;
}

/// The host ends, and nobody has asked for what runs to stop. A `host.shutdown` with force has: its
/// person was told what runs.
pub(super) fn cut(st: &State) {
    let runs = st.runs();
    let on = runs.live.iter().filter(|(_, (_, c))| !*c.borrow());
    let _ = st.agents.cut.set(on.map(|(r, _)| r.clone()).collect());
}

/// What the end of this host cut short waits for its person at the next. One whose teller was at work
/// too is that one's to hear of, as after a crash; a teller that had finished hears nothing by itself.
pub(super) async fn kept(
    st: &Arc<State>,
    session: &SessionId,
    agent: &AgentId,
    tellers: &[AgentId],
    end: &Finished,
) {
    let Some(run) = end.runs.last().filter(|r| st.agents.cut_short(r)) else { return };
    if end.outcome != Outcome::Interrupted {
        return;
    }
    for t in tellers {
        let last = st.store.last_run(session.clone(), t.clone()).await;
        if last.is_ok_and(|l| l.is_some_and(|l| st.agents.cut_short(&l.run))) {
            return;
        }
    }
    let words = format!("{run}\n{WORKED}");
    let (s, a) = (session.clone(), agent.clone());
    let _ = st.store.put_unseen(s, a, axiom_journal::CUT.into(), words, now_ms()).await;
}

pub(super) async fn cancel(
    st: &Arc<State>,
    session: SessionId,
    run: RunId,
) -> Result<Value, WireError> {
    let none = || WireError::new(ErrorCode::NotFound, "no such run in this session");
    if st.runs().live.get(&run).is_none_or(|(s, _)| *s != session) {
        return Err(none());
    }
    stopping(st, &session, std::slice::from_ref(&run)).await;
    // It may have ended meanwhile: then there is nothing to stop, as was asked.
    st.stop(&run);
    Ok(json!({}))
}

/// An agent whose last run was cut short goes on, once.
pub(super) async fn go_on(
    st: &Arc<State>,
    session: SessionId,
    agent: AgentId,
    run: RunId,
    key: Option<String>,
    anew: bool,
) -> Result<Value, WireError> {
    if key.as_ref().is_some_and(|k| k.len() > KEY) {
        return Err(agents::bad("a prompt's name has at most 100 bytes"));
    }
    let of = setup(st, &session, &agent).await?;
    let slot = st.agents.slot(&session, &agent);
    let spoken = slot.speak().await;
    if let Some(v) = key.as_deref().and_then(|k| slot.answered(k)) {
        return Ok(v);
    }
    let Spoken::Start(turnstile) = spoken? else {
        return Err(WireError::new(ErrorCode::Busy, "the agent is at work"));
    };
    // Looked at while nobody else can begin one.
    let last = st.store.last_run(session.clone(), agent.clone()).await;
    let last = last.map_err(|e| internal(e.to_string()))?;
    let last = last.filter(|l| l.run == run && l.outcome == Some(Outcome::Interrupted));
    let Some(last) = last else {
        return Err(agents::bad("that run was not cut short, or the agent has gone on since"));
    };
    let waits = st.store.pending(session.clone(), agent.clone()).await;
    let waits = !waits.map_err(|e| internal(e.to_string()))?.is_empty();
    let word = |told: &str, asked: Option<&str>| {
        let more = asked.map(|a| format!("\n\n{a}")).unwrap_or_default();
        let shown = Some((AXIOM.to_owned(), format!("{told}{more}")));
        let text = format!("{} {told}){more}", said::FROM_AXIOM);
        let with = Vec::new();
        Some(Word { text, item: None, shown, chain: None, key: None, after: false, with })
    };
    let word = match (of.resume.is_some(), of.began) {
        // It has not heard yet what it was to do.
        (false, false) if waits => None,
        (true, _) => word(CUT_SHORT, None),
        (false, _) if !anew => return value(Continued { run: None, anew: true }),
        // What waits is what was said last.
        (false, _) if waits => word(ANEW, None),
        (false, _) => match last.prompt {
            Some(p) => word(ANEW, Some(&p)),
            None => return Err(agents::bad("nothing was said to it that it could begin with")),
        },
    };
    slot.wakes.store(0, Relaxed);
    let opening = Opening::Continued { word, key };
    let run = start(st, session, agent, turnstile, opening).await?;
    value(Continued { run: Some(run), anew: false })
}

/// The program of an agent works by itself: a run for that, or why there is none.
pub(super) async fn itself(
    st: &Arc<State>,
    session: SessionId,
    agent: AgentId,
) -> Result<RunId, WireError> {
    let slot = st.agents.slot(&session, &agent);
    let turnstile = place(&slot).await?;
    if slot.wakes.fetch_add(1, Relaxed) >= WAKES {
        return Err(agents::bad(format!("nobody has spoken to it for {WAKES} runs")));
    }
    start(st, session, agent, turnstile, Opening::Itself).await
}

/// The run before lets go of its place a moment after its program's turn has ended. If somebody else
/// has it first, their run is the one the program is followed in, and this is not waited for.
async fn place(slot: &Place) -> Result<Box<agents::Turnstile>, WireError> {
    let until = Instant::now() + ROOM;
    loop {
        match slot.speak().await {
            Ok(Spoken::Start(t)) => return Ok(t),
            Ok(Spoken::Heard(_)) | Err(_) if Instant::now() < until => {}
            Ok(Spoken::Heard(_)) => {
                return Err(WireError::new(ErrorCode::Busy, "the run before it has not ended"));
            }
            Err(e) => return Err(e),
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
