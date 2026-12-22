//! The journal on three threads: one writes, one reads, one searches. Callers wait for the commit, or the page.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use axiom_journal::{Error, Journal, LastRun, Reader, Result};
use axiom_proto::{
    AgentId, Arrange, Arranged, Before, Body, Event, ItemId, RunId, Searched, SessionId,
    SessionInfo, UsageBy, UsageSum, limits,
};
use tokio::sync::{
    mpsc::{self, error::TryRecvError},
    oneshot,
};

use crate::log;

/// An append waits with others and shares their commit.
struct Append {
    id: SessionId,
    events: Vec<Event>,
    done: oneshot::Sender<Result<()>>,
}
type Write = Box<dyn FnOnce(&mut Journal, &mut Outage) + Send>;
enum Job {
    Append(Append),
    Other(Write),
}
type Read = Box<dyn FnOnce(&Reader) + Send>;
type Search = Box<dyn FnOnce(&mut Reader) + Send>;

/// Most appends in one commit: bounds how long the first one waits.
const GROUP: usize = 64;
/// How long the journal may be locked by another process before what wants to be written fails.
/// Sessions wait meanwhile, and say nothing.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often a write the system failed is tried again: seldom of use, so soon over.
const TRIES: u32 = 3;
/// Searches that wait for one another.
const SEARCHES: usize = 16;

#[derive(Clone)]
pub struct Store {
    write: mpsc::Sender<Job>,
    read: mpsc::Sender<Read>,
    search: mpsc::Sender<Search>,
}

impl Store {
    pub fn start(mut j: Journal, path: &Path) -> Result<Self> {
        let reader = Reader::open(path)?;
        let mut searcher = Reader::open(path)?;
        j.hurry()?;
        let (write, mut rx) = mpsc::channel::<Job>(256);
        std::thread::Builder::new().name("journal".into()).spawn(move || {
            let mut outage = Outage::new(PATIENCE);
            // What was said before there was an index is read while there is nothing else to do.
            let mut older = true;
            loop {
                let job = match rx.try_recv() {
                    Ok(job) => job,
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) if older => {
                        older = more(&mut j);
                        continue;
                    }
                    Err(TryRecvError::Empty) => match rx.blocking_recv() {
                        Some(job) => job,
                        None => break,
                    },
                };
                let (group, other) = gather(job, &mut rx);
                commit(&mut j, &mut outage, group);
                if let Some(f) = other {
                    f(&mut j, &mut outage);
                }
            }
        })?;
        let (read, mut rx) = mpsc::channel::<Read>(256);
        std::thread::Builder::new().name("journal reads".into()).spawn(move || {
            while let Some(f) = rx.blocking_recv() {
                f(&reader);
            }
        })?;
        // A search takes a while, and opening a session does not wait for it.
        let (search, mut rx) = mpsc::channel::<Search>(SEARCHES);
        std::thread::Builder::new().name("journal search".into()).spawn(move || {
            while let Some(f) = rx.blocking_recv() {
                f(&mut searcher);
            }
        })?;
        Ok(Self { write, read, search })
    }

    async fn write<T: Send + 'static>(
        &self,
        f: impl Fn(&mut Journal) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        let job: Write = Box::new(move |j, outage| {
            let _ = tx.send(outage.over(|| f(j)));
        });
        self.write.send(Job::Other(job)).await.map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    async fn read_with<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Reader) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        // Once: whoever reads next does not wait for what this one could not read.
        let job: Read = Box::new(move |r| {
            let _ = tx.send(f(r));
        });
        self.read.send(job).await.map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// What was called or said so. Nothing is looked for that nobody waits for any more.
    pub async fn search(&self, words: String, limit: usize) -> Result<Searched> {
        let (tx, rx) = oneshot::channel();
        let job: Search = Box::new(move |r| {
            if !tx.is_closed() {
                let _ = tx.send(r.search(&words, limit));
            }
        });
        self.search.send(job).await.map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Answers once the events are committed.
    pub async fn append(&self, id: SessionId, events: Vec<Event>) -> Result<()> {
        let (done, rx) = oneshot::channel();
        let job = Job::Append(Append { id, events, done });
        self.write.send(job).await.map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }
    pub async fn create(
        &self,
        id: SessionId,
        title: String,
        workspace: Option<String>,
        at: u64,
    ) -> Result<()> {
        self.write(move |j| j.create(&id, &title, workspace.as_deref(), at).map(drop)).await
    }
    /// A session with all of what was said in it, at once. False: there is one of that name.
    pub async fn bring(
        &self,
        id: SessionId,
        events: Vec<Event>,
        agent: AgentId,
        setup: String,
    ) -> Result<bool> {
        self.write(move |j| j.bring(&id, &events, &agent, &setup)).await
    }
    /// Where a session's history ends, after ending what its last writer left open. The caller
    /// knows that it has no writer now.
    pub async fn open(&self, id: SessionId, at: u64) -> Result<Option<u64>> {
        let s = id.clone();
        let Some((mut last, events)) = self.read_with(move |r| r.ending(&s, at)).await? else {
            return Ok(None);
        };
        if let Some(e) = events.last() {
            last = e.seq;
            self.append(id, events).await?;
        }
        Ok(Some(last))
    }
    /// A page of history.
    pub async fn read(&self, id: SessionId, after: u64) -> Result<Vec<Event>> {
        self.read_with(move |r| r.read(&id, after, limits::PAGE)).await
    }
    pub async fn sessions(&self, limit: u32, offset: u32) -> Result<Vec<SessionInfo>> {
        self.read_with(move |r| r.sessions(limit, offset)).await
    }
    pub async fn session(&self, id: SessionId) -> Result<Option<SessionInfo>> {
        self.read_with(move |r| r.session(&id)).await
    }
    /// How each was before, and how it is now.
    #[allow(clippy::type_complexity)]
    pub async fn arrange(
        &self,
        ids: Vec<SessionId>,
        act: Arrange,
        at: u64,
    ) -> Result<(Vec<Before>, Vec<(SessionId, Arranged)>)> {
        self.write(move |j| {
            let before = j.arrange(&ids, &act, at)?;
            let mut now = Vec::with_capacity(before.len());
            for b in &before {
                let s = j.session(&b.session)?;
                now.push((b.session.clone(), s.map(|s| s.arranged).unwrap_or_default()));
            }
            Ok((before, now))
        })
        .await
    }
    /// Deletes what the journal has of a session, if it is called so: whose things are left.
    pub async fn erase(&self, id: SessionId, title: String, at: u64) -> Result<Vec<AgentId>> {
        self.write(move |j| j.erase(&id, &title, at)).await
    }
    pub async fn settle(&self) -> Result<bool> {
        self.write(Journal::settle).await
    }
    pub async fn cleaned(&self, id: SessionId) -> Result<()> {
        self.write(move |j| j.cleaned(&id)).await
    }
    /// The deleted sessions of which something is left, and their agents.
    pub async fn gone(&self) -> Result<Vec<(SessionId, Vec<AgentId>)>> {
        self.read_with(Reader::gone).await
    }
    pub async fn put_agent(&self, id: SessionId, agent: AgentId, setup: String) -> Result<()> {
        self.write(move |j| j.put_agent(&id, &agent, &setup)).await
    }
    pub async fn agents(&self, id: SessionId) -> Result<Vec<(AgentId, String)>> {
        self.read_with(move |r| r.agents(&id)).await
    }
    /// What `pick` makes of how agents are set up, in all sessions.
    pub async fn setups<T: Send + 'static>(
        &self,
        pick: impl Fn(&str) -> Option<T> + Send + 'static,
    ) -> Result<Vec<(T, SessionId)>> {
        self.read_with(move |r| {
            let mut out = Vec::new();
            r.setups(|id, setup| out.extend(pick(setup).map(|t| (t, id))))?;
            Ok(out)
        })
        .await
    }
    pub async fn remove_agent(&self, id: SessionId, agent: AgentId) -> Result<()> {
        self.write(move |j| j.remove_agent(&id, &agent)).await
    }
    pub async fn put_pending(
        &self,
        id: SessionId,
        agent: AgentId,
        item: ItemId,
        body: String,
    ) -> Result<()> {
        self.write(move |j| j.put_pending(&id, &agent, &item, &body)).await
    }
    pub async fn heard(
        &self,
        id: SessionId,
        agent: AgentId,
        items: Vec<ItemId>,
    ) -> Result<Vec<(u64, ItemId)>> {
        self.write(move |j| j.heard(&id, &agent, &items)).await
    }
    pub async fn unheard(
        &self,
        id: SessionId,
        agent: AgentId,
        items: Vec<(u64, ItemId, String)>,
    ) -> Result<()> {
        self.write(move |j| j.unheard(&id, &agent, &items)).await
    }
    pub async fn take_back(
        &self,
        id: SessionId,
        agent: AgentId,
        item: ItemId,
    ) -> Result<Option<String>> {
        self.write(move |j| j.take_back(&id, &agent, &item)).await
    }
    pub async fn last_with(
        &self,
        id: SessionId,
        words: String,
        among: u32,
        most: u32,
    ) -> Result<Vec<Body>> {
        self.read_with(move |r| r.last_with(&id, &words, among, most)).await
    }
    pub async fn put_frames(
        &self,
        id: SessionId,
        agent: AgentId,
        frames: Vec<(u64, String)>,
    ) -> Result<()> {
        self.write(move |j| j.put_frames(&id, &agent, &frames)).await
    }
    pub async fn put_unseen(
        &self,
        id: SessionId,
        agent: AgentId,
        kind: String,
        words: String,
        at: u64,
    ) -> Result<()> {
        self.write(move |j| j.put_unseen(&id, &agent, &kind, &words, at)).await
    }
    pub async fn drop_unseen(&self, id: SessionId, agent: AgentId) -> Result<()> {
        self.write(move |j| j.drop_unseen(&id, &agent)).await
    }
    pub async fn put_owed(
        &self,
        id: SessionId,
        parent: AgentId,
        run: RunId,
        child: AgentId,
    ) -> Result<()> {
        self.write(move |j| j.put_owed(&id, &parent, &run, &child)).await
    }
    pub async fn end_owed(
        &self,
        id: SessionId,
        child: AgentId,
        runs: Vec<RunId>,
        body: String,
    ) -> Result<Vec<AgentId>> {
        self.write(move |j| j.end_owed(&id, &child, &runs, &body)).await
    }
    pub async fn deliver(
        &self,
        id: SessionId,
        parent: AgentId,
        items: Vec<(Vec<RunId>, ItemId, String)>,
    ) -> Result<Vec<ItemId>> {
        self.write(move |j| j.deliver(&id, &parent, &items)).await
    }
    pub async fn drop_owed(&self, id: SessionId, parent: AgentId, runs: Vec<RunId>) -> Result<()> {
        self.write(move |j| j.drop_owed(&id, &parent, &runs)).await
    }
    pub async fn owed(
        &self,
        id: SessionId,
        parent: AgentId,
    ) -> Result<Vec<(RunId, AgentId, Option<String>)>> {
        self.read_with(move |r| r.owed(&id, &parent)).await
    }
    pub async fn last_run(&self, id: SessionId, agent: AgentId) -> Result<Option<LastRun>> {
        self.read_with(move |r| r.last_run(&id, &agent)).await
    }
    pub async fn finished(&self, id: SessionId, agent: AgentId) -> Result<Option<String>> {
        self.read_with(move |r| r.finished(&id, &agent)).await
    }
    pub async fn old(&self, since: u64) -> Result<Vec<SessionId>> {
        self.read_with(move |r| r.old(since)).await
    }
    pub async fn aside_by(&self, ids: Vec<SessionId>, why: String, at: u64) -> Result<Vec<Before>> {
        self.write(move |j| j.aside_by(&ids, &why, at)).await
    }
    pub async fn all_finished(&self, id: SessionId) -> Result<Vec<(AgentId, String)>> {
        self.read_with(move |r| r.all_finished(&id)).await
    }
    pub async fn ended(&self, id: SessionId, run: RunId) -> Result<Option<u64>> {
        self.read_with(move |r| r.ended(&id, &run)).await
    }
    pub async fn pending(&self, id: SessionId, agent: AgentId) -> Result<Vec<(ItemId, String)>> {
        self.read_with(move |r| r.pending(&id, &agent)).await
    }
    pub async fn put_audit(&self, seq: u64, body: String) -> Result<()> {
        self.write(move |j| j.put_audit(seq, &body)).await
    }
    pub async fn last_audit(&self) -> Result<Option<String>> {
        self.write(|j| j.last_audit()).await
    }
    pub async fn audit(&self, after: u64, most: u32) -> Result<Vec<String>> {
        self.read_with(move |r| r.audit(after, most)).await
    }
    /// How many sessions there are, and the schema.
    pub async fn stand(&self) -> Result<(u64, i64)> {
        self.read_with(|r| r.stand()).await
    }
    pub async fn used(&self, from: u64, to: u64, by: UsageBy, offset: i32) -> Result<UsageSum> {
        self.read_with(move |r| r.used(from, to, by, offset)).await
    }
    pub async fn audit_of(
        &self,
        id: SessionId,
        before: Option<u64>,
        most: u32,
    ) -> Result<Vec<String>> {
        self.read_with(move |r| r.audit_of(&id, before, most)).await
    }
}

fn stopped() -> Error {
    Error::Unavailable("journal: its thread has stopped".into())
}

/// Reads a little of what has no index yet. False: there is no more, or it cannot be read now; the
/// next host goes on with it.
fn more(j: &mut Journal) -> bool {
    match j.index_more() {
        Ok(more) => more,
        // Another process holds the file for a moment.
        Err(e) if e.busy() => {
            std::thread::sleep(Duration::from_millis(20));
            true
        }
        Err(e) => {
            log::note(format!("what was said before cannot be read to be found: {e}"));
            false
        }
    }
}

/// The appends that share the next commit, and what comes after them.
fn gather(first: Job, rx: &mut mpsc::Receiver<Job>) -> (Vec<Append>, Option<Write>) {
    let mut group = Vec::new();
    let mut next = Some(first);
    while let Some(job) = next {
        match job {
            Job::Append(a) => group.push(a),
            Job::Other(f) => return (group, Some(f)),
        }
        next = if group.len() < GROUP { rx.try_recv().ok() } else { None };
    }
    (group, None)
}

/// Nobody is answered before the commit that holds their events.
fn commit(j: &mut Journal, outage: &mut Outage, group: Vec<Append>) {
    if group.is_empty() {
        return;
    }
    let parts: Vec<_> = group.iter().map(|a| (&a.id, a.events.as_slice())).collect();
    let each = match outage.over(|| j.append_group(&parts)) {
        Ok(each) => each,
        Err(e) if e.busy() => {
            let text = e.to_string();
            group.iter().map(|_| Err(Error::Unavailable(text.clone()))).collect()
        }
        // Something in the group cannot be written. Alone, it costs nobody else theirs.
        Err(_) => {
            group.iter().map(|a| outage.over(|| again(|| j.append(&a.id, &a.events)))).collect()
        }
    };
    for (a, r) in group.into_iter().zip(each) {
        let _ = a.done.send(r);
    }
}

/// Tries a few times what the system failed.
fn again(mut f: impl FnMut() -> Result<()>) -> Result<()> {
    let mut r = f();
    for n in 1..TRIES {
        match &r {
            Err(e) if e.transient() && !e.busy() => {
                std::thread::sleep(Duration::from_millis(20 << n));
                r = f();
            }
            _ => break,
        }
    }
    r
}

/// A time in which another process holds the journal. All who want to write wait for its end
/// together: there is one limit, not one for each, and after it everybody is told at once.
struct Outage {
    patience: Duration,
    /// When it is too long, and when it was last met: one not met for as long is another one.
    until: Option<(Instant, Instant)>,
}

impl Outage {
    fn new(patience: Duration) -> Self {
        Self { patience, until: None }
    }
    fn over<T>(&mut self, mut f: impl FnMut() -> Result<T>) -> Result<T> {
        let mut pause = Duration::from_millis(1);
        loop {
            let r = f();
            if !r.as_ref().is_err_and(Error::busy) {
                self.until = None;
                return r;
            }
            let now = Instant::now();
            let until = match self.until {
                Some((until, met)) if now < met + self.patience => until,
                _ => now + self.patience,
            };
            self.until = Some((until, now));
            if now >= until {
                return r;
            }
            std::thread::sleep(pause.min(until - now));
            pause = (pause * 2).min(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use axiom_proto::Body;

    use super::*;

    fn titled(seq: u64) -> Vec<Event> {
        vec![Event { seq, at: 1, body: Body::SessionTitled { title: "x".into(), person: false } }]
    }
    fn job(id: &SessionId, events: Vec<Event>) -> (Append, oneshot::Receiver<Result<()>>) {
        let (done, rx) = oneshot::channel();
        (Append { id: id.clone(), events, done }, rx)
    }

    #[test]
    fn a_commit_takes_a_bounded_number_and_stops_at_other_work() {
        let (tx, mut rx) = mpsc::channel(256);
        let s = SessionId::new();
        for _ in 0..GROUP + 10 {
            tx.try_send(Job::Append(job(&s, vec![]).0)).ok().unwrap();
        }
        tx.try_send(Job::Other(Box::new(|_, _| {}))).ok().unwrap();
        tx.try_send(Job::Append(job(&s, vec![]).0)).ok().unwrap();
        for (n, other) in [(GROUP, false), (10, true), (1, false)] {
            let first = rx.try_recv().unwrap();
            let (group, f) = gather(first, &mut rx);
            assert_eq!((group.len(), f.is_some()), (n, other));
        }
    }

    #[test]
    fn one_that_cannot_be_written_costs_the_others_nothing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let mut j = Journal::open(&p).unwrap();
        let ids: Vec<_> = (0..3).map(|_| SessionId::new()).collect();
        for s in &ids {
            j.create(s, "t", None, 1).unwrap();
        }
        // As a full disk does, it makes SQLite give up the whole transaction.
        rusqlite::Connection::open(&p)
            .unwrap()
            .execute_batch(&format!(
                "create trigger full before insert on event when new.session='{}'
                 begin select raise(rollback, 'full'); end",
                ids[1]
            ))
            .unwrap();
        let (jobs, answers): (Vec<_>, Vec<_>) = ids.iter().map(|s| job(s, titled(2))).unzip();
        commit(&mut j, &mut Outage::new(PATIENCE), jobs);
        let ok: Vec<_> = answers.into_iter().map(|mut a| a.try_recv().unwrap().is_ok()).collect();
        assert_eq!(ok, [true, false, true]);
        for (s, seq) in ids.iter().zip([2, 1, 2]) {
            assert_eq!(j.session(s).unwrap().unwrap().last_seq, seq, "as they were told");
        }
    }

    #[tokio::test]
    async fn a_lock_held_for_a_while_is_waited_for() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let store = Store::start(Journal::open(&p).unwrap(), &p).unwrap();
        let s = SessionId::new();
        store.create(s.clone(), "t".into(), None, 1).await.unwrap();
        let other = rusqlite::Connection::open(&p).unwrap();
        other.execute_batch("begin immediate").unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1600));
            drop(other);
        });
        store.append(s.clone(), titled(2)).await.unwrap();
        assert_eq!(store.open(s, 1).await.unwrap(), Some(2));
    }

    #[tokio::test]
    async fn reading_does_not_wait_for_writing() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let store = Store::start(Journal::open(&p).unwrap(), &p).unwrap();
        let s = SessionId::new();
        store.create(s.clone(), "t".into(), None, 1).await.unwrap();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let writer = store.clone();
        let busy = tokio::spawn(async move {
            writer.write(move |_| wait.lock().unwrap().recv().map_err(|_| stopped())).await
        });
        tokio::task::yield_now().await;
        let append = store.append(s.clone(), titled(2));
        tokio::pin!(append);
        let soon = Duration::from_millis(50);
        assert!(tokio::time::timeout(soon, &mut append).await.is_err());
        assert_eq!(store.read(s.clone(), 0).await.unwrap().len(), 1);
        assert_eq!(store.sessions(9, 0).await.unwrap().len(), 1);
        go.send(()).unwrap();
        busy.await.unwrap().unwrap();
        append.await.unwrap();
        assert_eq!(store.read(s, 0).await.unwrap().len(), 2);
    }

    #[test]
    fn an_outage_has_one_limit_for_everybody() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let mut j = Journal::open(&p).unwrap();
        j.hurry().unwrap();
        let ids: Vec<_> = (0..20).map(|_| SessionId::new()).collect();
        for s in &ids {
            j.create(s, "t", None, 1).unwrap();
        }
        let lock = rusqlite::Connection::open(&p).unwrap();
        lock.execute_batch("begin immediate").unwrap();
        let mut outage = Outage::new(Duration::from_millis(300));
        let t = Instant::now();
        for (n, s) in ids.iter().enumerate() {
            let (one, mut answer) = job(s, titled(2));
            commit(&mut j, &mut outage, vec![one]);
            let e = answer.try_recv().unwrap().unwrap_err().to_string();
            assert_eq!(e, "journal: database is locked");
            if n == 0 {
                assert!(t.elapsed() >= Duration::from_millis(300));
            }
        }
        assert!(t.elapsed() < Duration::from_millis(600), "{:?}", t.elapsed());
        lock.execute_batch("rollback").unwrap();
        let (one, mut answer) = job(&ids[0], titled(2));
        commit(&mut j, &mut outage, vec![one]);
        answer.try_recv().unwrap().unwrap();
        // The next outage is another one, whether something was written in between or not.
        lock.execute_batch("begin immediate").unwrap();
        for _ in 0..2 {
            let t = Instant::now();
            let (one, mut answer) = job(&ids[0], titled(3));
            commit(&mut j, &mut outage, vec![one]);
            assert!(answer.try_recv().unwrap().is_err());
            assert!(t.elapsed() >= Duration::from_millis(300));
            std::thread::sleep(Duration::from_millis(350));
        }
    }

    #[tokio::test]
    async fn a_session_is_opened_without_waiting_for_the_writer() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let store = Store::start(Journal::open(&p).unwrap(), &p).unwrap();
        let s = SessionId::new();
        store.create(s.clone(), "t".into(), None, 1).await.unwrap();
        let lock = rusqlite::Connection::open(&p).unwrap();
        lock.execute_batch("begin immediate").unwrap();
        let append = store.append(s.clone(), titled(2));
        tokio::pin!(append);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut append).await.is_err());
        // Nothing is open in it, so nothing is written to open it.
        let open = tokio::time::timeout(Duration::from_secs(1), store.open(s, 1)).await;
        assert_eq!(open.unwrap().unwrap(), Some(1));
        lock.execute_batch("rollback").unwrap();
        append.await.unwrap();
    }

    #[test]
    fn what_the_system_fails_is_tried_a_few_times() {
        use rusqlite::{Error as Sql, ffi};
        let io = || Error::Sql(Sql::SqliteFailure(ffi::Error::new(ffi::SQLITE_IOERR), None));
        let mut tries = 0;
        let t = Instant::now();
        let r = again(|| {
            tries += 1;
            Err(io())
        });
        assert!(r.is_err() && t.elapsed() < Duration::from_secs(1));
        assert_eq!(tries, TRIES);
        let mut tries = 0;
        again(|| {
            tries += 1;
            if tries == 1 { Err(io()) } else { Ok(()) }
        })
        .unwrap();
        // What will not pass is not tried again, and is nobody's outage.
        let mut tries = 0;
        let mut outage = Outage::new(PATIENCE);
        let t = Instant::now();
        let r: Result<()> = outage.over(|| {
            tries += 1;
            Err(Error::Damaged("d".into()))
        });
        assert!(r.is_err() && tries == 1 && t.elapsed() < Duration::from_secs(1));
    }
}
