//! A person deletes a session (docs/decisions/0036-deleting-a-session.md).

use axiom_proto::{DELETED, Deleted, OnlyIn};

use super::*;

/// How long what is stopped may take to end.
const ENDS: Duration = Duration::from_secs(15);
/// How often it is looked whether somebody still reads the journal, and how many times.
const LOOK: Duration = Duration::from_millis(100);
const TIMES: u32 = 50;

pub(super) fn going() -> WireError {
    WireError::new(ErrorCode::Busy, "this session is being deleted")
}

/// While it is there, nothing begins in the session.
struct Going {
    st: Arc<State>,
    session: SessionId,
}
impl Going {
    fn new(st: &Arc<State>, session: &SessionId) -> Result<Self, WireError> {
        if !st.runs().going.insert(session.clone()) {
            return Err(going());
        }
        Ok(Self { st: st.clone(), session: session.clone() })
    }
}
impl Drop for Going {
    fn drop(&mut self) {
        self.st.runs().going.remove(&self.session);
    }
}

/// All of it, or nothing. Once the journal has let it go it is gone, whatever comes after: what is
/// left on the drive is removed now, or by the next host.
pub(super) async fn delete(
    st: &Arc<State>,
    session: SessionId,
    title: String,
    stop: bool,
    lose: bool,
) -> Result<Deleted, WireError> {
    let fails = |e: axiom_journal::Error| match e {
        axiom_journal::Error::NoSession(_) => {
            WireError::new(ErrorCode::NotFound, "no such session")
        }
        axiom_journal::Error::Refused(w) => agents::bad(w),
        e => internal(e.to_string()),
    };
    let none = || WireError::new(ErrorCode::NotFound, "no such session");
    let info = st.store.session(session.clone()).await.map_err(fails)?.ok_or_else(none)?;
    // Before anything is stopped for it.
    if info.title != title {
        return Err(agents::bad(format!("it is called \"{}\" now", info.title)));
    }
    let _going = Going::new(st, &session)?;

    let live = |st: &State| -> Vec<RunId> {
        let runs = st.runs();
        runs.live.iter().filter(|(_, (s, _))| *s == session).map(|(r, _)| r.clone()).collect()
    };
    let on = live(st);
    if !on.is_empty() {
        // All there is to be asked, at once, and before anything is stopped.
        let only = if lose { vec![] } else { only(st, &session).await? };
        if !stop || !only.is_empty() {
            return Ok(Deleted { works: !stop, only, ..Deleted::default() });
        }
    }
    for run in on {
        let _ = told::cancel(st, session.clone(), run).await;
    }
    // Nobody is there any more who would hear an answer.
    st.agents.questions(&session).end();
    let slots: Vec<_> = {
        let all = stored(st, &session).await?;
        all.iter().map(|(a, _)| st.agents.slot(&session, a)).collect()
    };
    // Nothing is said to its agents meanwhile, and nothing of them runs.
    let held = timeout(ENDS, async {
        let mut held = Vec::new();
        for slot in &slots {
            loop {
                match slot.hold().await {
                    Ok(h) => break held.push(h),
                    Err(_) => tokio::time::sleep(LOOK / 2).await,
                }
            }
        }
        while !live(st).is_empty() {
            tokio::time::sleep(LOOK / 2).await;
        }
        held
    })
    .await;
    let _held = held
        .map_err(|_| WireError::new(ErrorCode::Busy, "something in it does not end; try again"))?;
    for slot in &slots {
        slot.still().await?;
    }
    if !lose {
        let only = only(st, &session).await?;
        if !only.is_empty() {
            return Ok(Deleted { only, ..Deleted::default() });
        }
    }

    // Whoever wants to open it waits, and finds nothing.
    let place = st.sessions().entry(session.clone()).or_default().clone();
    let mut place = place.lock_owned().await;
    let mut followers = Vec::new();
    if let Some(open) = place.take() {
        if let Some(s) = open.session() {
            followers = s.leave().await.unwrap_or_default();
        }
        open.end().await;
    }
    let done = async {
        let folder = info.workspace.unwrap_or_default();
        person(st, &session, &folder, "session", "the session deleted".into()).await?;
        st.store.erase(session.clone(), title, now_ms()).await.map_err(fails)
    }
    .await;
    let words = match &done {
        Ok(_) => DELETED.to_owned(),
        Err(e) => format!("it could not be deleted: {}", e.message),
    };
    followers.iter().for_each(|f| f.fault(&words));
    let of = done?;
    drop(place);

    st.waiting.gone(&session);
    st.faults.clear(&session, Access::Read);
    st.faults.clear(&session, Access::Write);
    #[cfg(unix)]
    for t in st.terminals.list().into_iter().filter(|t| t.session == session) {
        let _ = st.terminals.close(&t.terminal, true).await;
    }
    st.agents.forget(&session);
    st.arranging.told();
    clean(st, session, of).await;
    Ok(Deleted { gone: true, ..Deleted::default() })
}

/// The agents whose copy has what the folder has not.
async fn only(st: &Arc<State>, session: &SessionId) -> Result<Vec<OnlyIn>, WireError> {
    let mut all = Vec::new();
    for (agent, text) in stored(st, session).await? {
        let Ok(s) = serde_json::from_str::<Setup>(&text) else {
            all.push(OnlyIn { name: agent.0.clone(), agent, files: None });
            continue;
        };
        if !s.apart.as_ref().is_some_and(|a| a.made) {
            continue;
        }
        let name = s.name.clone();
        let files = copies::only(&st.agents, session.clone(), agent.clone(), s).await;
        // What cannot be compared may have anything in it.
        let files = files.ok().map(|n| n as u64);
        if files != Some(0) {
            all.push(OnlyIn { agent, name, files });
        }
    }
    Ok(all)
}

/// Removes what a deleted session had outside the journal, and what the journal's files still show.
async fn clean(st: &Arc<State>, session: SessionId, of: Vec<AgentId>) {
    let r = async {
        st.agents.erase(&session, of).await?;
        let (a, s) = (st.attachments.clone(), session.clone());
        tokio::task::spawn_blocking(move || a.forget(&s))
            .await
            .map_err(|e| internal(e.to_string()))??;
        for _ in 0..TIMES {
            if st.store.settle().await.map_err(|e| internal(e.to_string()))? {
                let done = st.store.cleaned(session.clone()).await;
                return done.map_err(|e| internal(e.to_string()));
            }
            tokio::time::sleep(LOOK).await;
        }
        Err(internal("the journal is being read"))
    }
    .await;
    if let Err(e) = r {
        log::note(format!(
            "session {session} is deleted, and something of it is left until the next start: {}",
            e.message
        ));
    }
}

/// What an earlier host did not come to.
pub(super) async fn again(st: Arc<State>) {
    let Ok(all) = st.store.gone().await else { return };
    for (session, of) in all {
        clean(&st, session, of).await;
    }
}
