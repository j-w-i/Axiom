//! How a person has arranged their sessions: pinned, set aside, put off, named. What is kept is the
//! journal's; here is who may change it when, and what brings a session back by itself: its time, a
//! question, a failure, or a person's word in it.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_journal::Error;
use axiom_proto::{
    Arrange, Arranged, Before, Body, ErrorCode, MOST_ARRANGED, SessionId, WireError, limits,
};
use tokio::sync::{Notify, watch};

use crate::{log, store::Store, waiting::Waiting};

/// The time, in milliseconds since 1970. Another one in tests.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Of what a client gives back to be restored: longer is none of ours.
const TEXT: usize = 200;

pub struct Arranging {
    store: Store,
    waiting: Arc<Waiting>,
    clock: Clock,
    /// At least this often it looks at the clock while something is to come back: a timer does not
    /// run while the machine sleeps, and the clock may be set.
    look: Duration,
    /// What is set aside or snoozed, as the journal has it.
    away: Mutex<HashMap<SessionId, Arranged>>,
    /// One at a time looks whether something may be done, and does it.
    gate: tokio::sync::Mutex<()>,
    moved: Notify,
    /// Rises whenever the list of sessions is another.
    changed: watch::Sender<u64>,
}

impl Arranging {
    pub fn new(
        store: Store,
        waiting: Arc<Waiting>,
        clock: Clock,
        look: Duration,
        away: Vec<(SessionId, Arranged)>,
    ) -> Self {
        Self {
            store,
            waiting,
            clock,
            look,
            away: Mutex::new(away.into_iter().collect()),
            gate: tokio::sync::Mutex::default(),
            moved: Notify::new(),
            changed: watch::Sender::new(0),
        }
    }

    fn away(&self) -> MutexGuard<'_, HashMap<SessionId, Arranged>> {
        self.away.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The list of sessions is not what it was.
    pub fn told(&self) {
        self.changed.send_modify(|n| *n += 1);
    }
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
    pub fn snoozed(&self, id: &SessionId) -> bool {
        self.away().get(id).is_some_and(|a| a.snoozed_at.is_some())
    }

    /// Does it with all of them, or none. `live` says whether something runs in a session.
    pub async fn arrange(
        &self,
        ids: Vec<SessionId>,
        act: Arrange,
        live: impl Fn(&SessionId) -> bool,
    ) -> Result<Vec<Before>, WireError> {
        let bad = |m: &str| Err(WireError::new(ErrorCode::BadRequest, m));
        let all: Vec<&SessionId> = match &act {
            Arrange::Restore { before } if ids.is_empty() => {
                let long = |s: &Option<String>| s.as_ref().is_some_and(|s| s.len() > TEXT);
                if before.iter().any(|b| long(&b.was.place) || long(&b.was.aside_why)) {
                    return bad("this is not how it was");
                }
                before.iter().map(|b| &b.session).collect()
            }
            Arrange::Restore { .. } => return bad("what is put back names its own sessions"),
            Arrange::Place { .. } if ids.len() != 1 => return bad("one session has one place"),
            _ => ids.iter().collect(),
        };
        if all.is_empty() || all.len() > MOST_ARRANGED {
            return bad("between 1 and 100 sessions are arranged at once");
        }
        if all.iter().collect::<HashSet<_>>().len() != all.len() {
            return bad("a session is named twice");
        }
        let _one = self.gate.lock().await;
        if let Arrange::Snooze { until: Some(t) } = &act
            && *t <= (self.clock)()
        {
            return bad("that time has passed");
        }
        // Out of the way is for what is at rest: nothing is stopped for it, and nothing hidden that
        // waits for its person.
        let aside: Vec<&SessionId> = match &act {
            Arrange::Aside {} => all,
            Arrange::Restore { before } => {
                before.iter().filter(|b| b.was.aside.is_some()).map(|b| &b.session).collect()
            }
            _ => Vec::new(),
        };
        let one = if aside.len() == 1 { "it" } else { "one of them" };
        if aside.iter().any(|s| self.waiting.raised(s).asked.is_some()) {
            return Err(busy(format!("{one} asks something that has no answer yet")));
        }
        if aside.iter().any(|s| live(s)) {
            return Err(busy(format!("an agent is still at work in {one}")));
        }
        self.write(ids, act).await.map_err(words)
    }

    /// A person has spoken in it.
    pub async fn spoken(&self, id: &SessionId) {
        let _one = self.gate.lock().await;
        if self.away().contains_key(id) {
            self.bring(id).await;
        }
    }

    /// False if it could not be written.
    async fn bring(&self, id: &SessionId) -> bool {
        let r = self.write(vec![id.clone()], Arrange::Back {}).await;
        if let Err(e) = &r {
            log::note(format!("bringing a session back: {e}"));
        }
        r.is_ok()
    }

    async fn write(&self, ids: Vec<SessionId>, act: Arrange) -> Result<Vec<Before>, Error> {
        let (before, now) = self.store.arrange(ids, act, (self.clock)()).await?;
        {
            let mut away = self.away();
            for (id, a) in now {
                if a.aside.is_some() || a.snoozed_at.is_some() {
                    away.insert(id, a);
                } else {
                    away.remove(&id);
                }
            }
        }
        self.moved.notify_one();
        self.told();
        Ok(before)
    }

    /// Brings back what is to come back. Until the host ends.
    pub async fn keep(self: Arc<Self>) {
        let mut waiting = self.waiting.watch();
        loop {
            let done = self.look_through().await;
            let next = self.away().values().filter_map(|a| a.snoozed_until).min();
            let pause = match next {
                _ if !done => Some(self.look),
                Some(t) => {
                    let left = Duration::from_millis(t.saturating_sub((self.clock)()));
                    Some(left.min(self.look))
                }
                None => None,
            };
            let time = async {
                match pause {
                    Some(d) => tokio::time::sleep(d).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = time => {}
                () = self.moved.notified() => {}
                c = waiting.changed() => if c.is_err() {
                    return;
                },
            }
        }
    }

    /// False if something could not be brought back that should be.
    async fn look_through(&self) -> bool {
        let _one = self.gate.lock().await;
        let now = (self.clock)();
        let due: Vec<SessionId> = {
            let away = self.away();
            let is_due = |(id, a): (&SessionId, &Arranged)| {
                let r = self.waiting.raised(id);
                // What was there already when it was put off is what it was put off with. What has
                // ended well can wait too.
                let since = |t: Option<u64>, at: u64| t.is_some_and(|t| t > at);
                match (a.snoozed_at, a.aside) {
                    (Some(at), _) => {
                        a.snoozed_until.is_some_and(|t| t <= now)
                            || since(r.asked, at)
                            || since(r.failed, at)
                    }
                    (None, Some(at)) => since(r.asked, at),
                    _ => false,
                }
            };
            away.iter().filter(|e| is_due(*e)).map(|(id, _)| id.clone()).collect()
        };
        let mut done = true;
        for id in due {
            done &= self.bring(&id).await;
        }
        done
    }
}

fn busy(words: String) -> WireError {
    WireError::new(ErrorCode::Busy, words)
}

fn words(e: Error) -> WireError {
    let code = match e {
        Error::NoSession(_) => ErrorCode::NotFound,
        Error::Refused(_) => ErrorCode::Busy,
        _ => ErrorCode::Internal,
    };
    WireError::new(code, e.to_string())
}

/// What a person calls a session, as an event; with no words, what it was made with.
pub async fn titled(store: &Store, id: &SessionId, title: String) -> Result<Body, WireError> {
    let bad = |m| Err(WireError::new(ErrorCode::BadRequest, m));
    if title.chars().any(char::is_control) {
        return bad("a title is one line of words");
    }
    let title = title.trim().to_owned();
    if limits::text_len(&title) > limits::TITLE {
        return bad("a title has at most 500 bytes");
    }
    if !title.is_empty() {
        return Ok(Body::SessionTitled { title, person: true });
    }
    let first = store.read(id.clone(), 0).await.map_err(words)?;
    match first.into_iter().next().map(|e| e.body) {
        Some(Body::SessionCreated { title, .. }) => {
            Ok(Body::SessionTitled { title, person: false })
        }
        _ => Err(WireError::new(ErrorCode::NotFound, "no such session")),
    }
}
