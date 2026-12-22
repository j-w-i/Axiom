//! How a person has arranged their sessions: pinned, set aside, put off, named. What is kept is the
//! journal's; here is who may change it when, and what brings a session back by itself: its time, a
//! question, a failure, or a person's word in it. And the one rule by which sessions are set aside.

use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_journal::Error;
use axiom_proto::{
    Arrange, Arranged, AsideRule, Before, Body, ErrorCode, MOST_ARRANGED, MOST_DAYS, SessionId,
    WireError, limits,
};
use tokio::sync::{Notify, watch};

use crate::{agents::Setup, log, paths::private_file, store::Store, waiting::Waiting};

/// The time, in milliseconds since 1970. Another one in tests.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Of what a client gives back to be restored: longer is none of ours.
const TEXT: usize = 200;

/// How often it looks whether something has become old. It is a matter of days.
const SWEEP: u64 = 3_600_000;
const DAY: u64 = 86_400_000;

/// The rule as it is kept.
pub struct Rule {
    file: PathBuf,
    now: Mutex<AsideRule>,
}
impl Rule {
    /// A file that cannot be read is an error: nothing is written over it.
    pub fn open(file: &Path) -> io::Result<Self> {
        let now = match std::fs::read_to_string(file) {
            Ok(t) => serde_json::from_str(&t)
                .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => AsideRule::default(),
            Err(e) => return Err(e),
        };
        Ok(Self { file: file.into(), now: Mutex::new(now) })
    }
    fn lock(&self) -> MutexGuard<'_, AsideRule> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Arranging {
    rule: Rule,
    /// When it last looked for what has become old.
    swept: Mutex<Option<u64>>,
    store: Store,
    waiting: Arc<Waiting>,
    clock: Clock,
    /// At least this often it looks at the clock while something is to come: a timer does not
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
        rule: Rule,
    ) -> Self {
        Self {
            rule,
            swept: Mutex::default(),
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

    pub fn rule(&self) -> AsideRule {
        *self.rule.lock()
    }

    /// From now on. Off the runtime's threads.
    pub fn set_rule(&self, rule: AsideRule) -> Result<(), WireError> {
        if rule.days.is_some_and(|d| d == 0 || d > MOST_DAYS) {
            return Err(WireError::new(ErrorCode::BadRequest, "between 1 and 365 days"));
        }
        let wrong = |e: String| WireError::new(ErrorCode::Internal, e);
        let text = serde_json::to_string_pretty(&rule).map_err(|e| wrong(e.to_string()))?;
        {
            let mut now = self.rule.lock();
            private_file(&self.rule.file, &text).map_err(|e| wrong(e.to_string()))?;
            *now = rule;
        }
        *self.swept.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.moved.notify_one();
        Ok(())
    }

    /// Sets aside what has become old, some at a time. True if it is done with all of it for now.
    async fn sweep(&self) -> Result<bool, Error> {
        let Some(days) = self.rule().days else { return Ok(true) };
        let now = (self.clock)();
        {
            let mut swept = self.swept.lock().unwrap_or_else(PoisonError::into_inner);
            // Also when the clock has been set back.
            if swept.is_some_and(|t| t <= now && now < t + SWEEP) {
                return Ok(true);
            }
            *swept = Some(now);
        }
        let _one = self.gate.lock().await;
        let old = self.store.old(now.saturating_sub(u64::from(days) * DAY)).await?;
        let mut ids = Vec::new();
        for id in old {
            if ids.len() == MOST_ARRANGED {
                break;
            }
            // What an agent has made in a copy of its own may be nowhere else.
            let made = |s: &(_, String)| {
                serde_json::from_str::<Setup>(&s.1)
                    .map_or(true, |s| s.apart.is_some_and(|a| a.made))
            };
            if !self.store.agents(id.clone()).await?.iter().any(made) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Ok(true);
        }
        let more = ids.len() == MOST_ARRANGED;
        let why = if days == 1 { "after a day".into() } else { format!("after {days} days") };
        self.store.aside_by(ids.clone(), why.clone(), now).await?;
        let row = Arranged { aside: Some(now), aside_why: Some(why), ..Arranged::default() };
        self.away().extend(ids.into_iter().map(|id| (id, row.clone())));
        self.told();
        if more {
            *self.swept.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        Ok(!more)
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
            let swept = self.sweep().await;
            if let Err(e) = &swept {
                log::note(format!("setting old sessions aside: {e}"));
            }
            if matches!(swept, Ok(false)) {
                tokio::task::yield_now().await;
                continue;
            }
            let next = self.away().values().filter_map(|a| a.snoozed_until).min();
            let pause = match next {
                _ if !done => Some(self.look),
                Some(t) => {
                    let left = Duration::from_millis(t.saturating_sub((self.clock)()));
                    Some(left.min(self.look))
                }
                None => self.rule().days.map(|_| self.look),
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

#[cfg(test)]
mod tests {
    use axiom_journal::{Journal, Unseen};
    use axiom_proto::{AgentId, Answerable, Event, RequestId, now_ms};

    use super::*;

    /// Nothing runs in what is set aside, but another agent's end may begin a run there.
    #[tokio::test]
    async fn a_question_brings_back_what_was_set_aside_and_an_end_does_not() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let store = Store::start(Journal::open(&p).unwrap(), &p).unwrap();
        let (s, at) = (SessionId::new(), now_ms());
        store.create(s.clone(), "t".into(), None, at).await.unwrap();
        let waiting = Arc::new(Waiting::default());
        let rule = Rule::open(&d.path().join("rule")).unwrap();
        let clock: Clock = Arc::new(now_ms);
        let hour = Duration::from_secs(3600);
        let a = Arranging::new(store.clone(), waiting.clone(), clock, hour, vec![], rule);
        let a = Arc::new(a);
        let keeper = tokio::spawn(a.clone().keep());
        a.arrange(vec![s.clone()], Arrange::Aside {}, |_| false).await.unwrap();
        let away = || a.away().contains_key(&s);
        waiting.unseen(Unseen {
            session: s.clone(),
            agent: AgentId("a".into()),
            kind: crate::waiting::FAILED.into(),
            words: "w".into(),
            at: at + 1_000_000,
        });
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(away());
        let body = Body::RequestOpened {
            request: RequestId("q".into()),
            agent: AgentId("a".into()),
            what: "asks".into(),
            subject: "x".into(),
            scope: String::new(),
            answerable: Answerable::Live,
            digest: String::new(),
            item: None,
            session: false,
        };
        waiting.note(&s, &[Event { seq: 2, at: at + 1_000_000, body }]);
        let gone = async {
            while away() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), gone).await.unwrap();
        assert_eq!(store.session(s.clone()).await.unwrap().unwrap().arranged.aside, None);
        // While it asks it is not set aside again.
        let e = a.arrange(vec![s], Arrange::Aside {}, |_| false).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Busy);
        keeper.abort();
    }
}
