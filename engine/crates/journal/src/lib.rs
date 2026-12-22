//! The append-only journal (docs/decisions/0004-journal.md).
//!
//! One writer. Every append is one transaction: events, the session's row, what is open, and the
//! folding of an ended item's deltas into its final text. What is on disk replays to what was shown.

use std::{path::Path, time::Duration};

use axiom_proto::{
    AgentId, AgentState, Arranged, Body, Event, ItemId, ItemKind, Outcome, QuestionId, RequestId,
    RunId, SessionId, SessionInfo, UsageBy, UsageSum, limits, questions,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

mod arranged;
mod gone;
mod search;
mod usage;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("journal: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("journal: {0}")]
    Json(#[from] serde_json::Error),
    #[error("journal: {0}")]
    File(#[from] std::io::Error),
    #[error("journal: made by a newer Axiom (schema {0})")]
    TooNew(i64),
    #[error("journal: damaged: {0}")]
    Damaged(String),
    #[error("no such session")]
    NoSession(SessionId),
    /// It can be written, and is not to be: why, in words.
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Unavailable(String),
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Another try may succeed: someone else holds the file, or the system failed to read or write.
    pub fn transient(&self) -> bool {
        use rusqlite::ErrorCode::SystemIoFailure;
        self.busy() || self.code() == Some(SystemIoFailure)
    }
    pub fn busy(&self) -> bool {
        use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
        matches!(self.code(), Some(DatabaseBusy | DatabaseLocked))
    }
    fn code(&self) -> Option<rusqlite::ErrorCode> {
        match self {
            Error::Sql(e) => e.sqlite_error_code(),
            _ => None,
        }
    }
}

const SCHEMA: i64 = 7;
/// How long opening waits for another process.
const OPENING: Duration = Duration::from_secs(1);
/// How long a read does. It needs to only while another process recovers the file.
const READING: Duration = Duration::from_millis(100);

/// What began and has not ended. Recovery needs nothing else.
const OPEN_TABLE: &str = "create table open(
       session text not null references session(id) on delete cascade,
       kind integer not null, id text not null, seq integer not null,
       primary key(session, kind, id)) without rowid;";
/// Beside the events, what only the host needs: how each agent is set up, and the audit record. A
/// setup goes with its session; the audit record stays. `message` held the conversation of an agent
/// of Axiom's own loop as its model had it, before decision 0023: nothing writes it any more, and
/// it goes with its session.
const HOST_TABLES: &str = "create table agent(
       session text not null references session(id) on delete cascade,
       id text not null, setup text not null,
       primary key(session, id)) without rowid;
     create table message(
       session text not null references session(id) on delete cascade,
       agent text not null, n integer not null, body text not null,
       primary key(session, agent, n)) without rowid;
     create table pending(
       session text not null references session(id) on delete cascade,
       agent text not null, n integer not null, item text not null, body text not null,
       primary key(session, agent, n)) without rowid;
     create table frame(
       session text not null references session(id) on delete cascade,
       agent text not null, n integer not null, at integer not null, body text not null,
       primary key(session, agent, n)) without rowid;
     create table audit(seq integer primary key, body text not null);";
/// What agents have told others to do and not been told the end of, and what each came to last.
const OWED_TABLES: &str = "create table owed(
       session text not null references session(id) on delete cascade,
       parent text not null, run text not null, child text not null, ended text,
       primary key(session, parent, run)) without rowid;
     create table finished(
       session text not null references session(id) on delete cascade,
       agent text not null, body text not null,
       primary key(session, agent)) without rowid;
     create table unseen(
       session text not null references session(id) on delete cascade,
       agent text not null, kind text not null, words text not null, at integer not null,
       primary key(session, agent)) without rowid;";
/// Where a conversation of Axiom's own loop could be branched from (decision 0015, which 0023
/// reversed). Nothing writes it any more; it is there so that every journal has the same tables.
const CUT_TABLE: &str = "create table cut(
       session text not null references session(id) on delete cascade,
       agent text not null, item text not null, n integer not null, kept integer not null,
       primary key(session, agent, item)) without rowid;";
/// Of what was said on an agent's wire, this much is kept: the last.
pub const FRAMES: u64 = 2000;
/// The planner would scan the whole session for these; `indexed by` makes it an error not to use
/// the index.
const FOLD: &str = "delete from event indexed by event_delta where session=? and delta_of=?";
const DELTAS: &str = "select body from event indexed by event_delta
     where session=? and delta_of=? order by seq";

/// Kinds of open things, in the order in which recovery ends them.
const ITEM: i64 = 0;
const REQUEST: i64 = 1;
const RUN: i64 = 2;
const AGENT: i64 = 3;
const QUESTION: i64 = 4;

/// The writer. There is one per file (the host holds a lock).
pub struct Journal {
    db: Connection,
    walk: search::Walk,
    #[cfg(test)]
    synced: Vec<i64>,
}

/// What an agent came to that its person has not seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unseen {
    pub session: SessionId,
    pub agent: AgentId,
    pub kind: String,
    pub words: String,
    pub at: u64,
}

/// The kind of what was cut short by the end of the host. The first line of its words is the run.
pub const CUT: &str = "cut";
/// Why a run ended that was on when its host ended.
pub const HOST_ENDED: &str = "the host ended meanwhile";
/// What is said of it to its person.
pub const WORKED: &str = "The host ended while it worked.";
/// Why one ended whose session could not be written any more, and is opened again.
const NOT_WRITTEN: &str = "what it did could not be put in the journal any more";

/// The end of what a session has open.
struct Ending {
    last: u64,
    events: Vec<Event>,
    /// Runs nobody had asked to stop, whose they are, and what is said of it.
    cut: Vec<(AgentId, RunId, &'static str)>,
}

/// What an agent did last, as its session has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastRun {
    pub run: RunId,
    /// None: it is on.
    pub outcome: Option<Outcome>,
    /// What a person said to it last, in this run or before.
    pub prompt: Option<String>,
}

/// How much a commit must survive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// A crash of the process loses nothing; power loss may lose what followed the last Intent.
    Stream,
    /// Power loss loses nothing. For intents before effects, and for what a person did.
    Intent,
}

pub fn durability(b: &Body) -> Durability {
    match b {
        Body::SessionCreated { .. }
        | Body::SessionTitled { .. }
        | Body::AgentAdded { .. }
        | Body::RunStarted { .. }
        | Body::RunStopping { .. }
        | Body::ItemStarted { kind: ItemKind::Prompt | ItemKind::Tool, .. }
        | Body::RequestOpened { .. }
        | Body::RequestClosed { .. }
        | Body::QuestionOpened { .. }
        | Body::QuestionClosed { .. }
        | Body::PromptHeard { .. }
        | Body::PromptTaken { .. } => Durability::Intent,
        _ => Durability::Stream,
    }
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self> {
        private(path)?;
        Self::setup(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::setup(Connection::open_in_memory()?)
    }

    fn setup(mut db: Connection) -> Result<Self> {
        db.busy_timeout(OPENING)?;
        let v: i64 = db.query_row("pragma user_version", [], |r| r.get(0))?;
        if v > SCHEMA {
            return Err(Error::TooNew(v));
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        // macOS: a FULL commit asks the drive to flush its cache, or it is not durable.
        db.pragma_update(None, "fullfsync", true)?;
        db.pragma_update(None, "foreign_keys", true)?;
        // What is deleted is not to be read in the file: also what waited, and texts as they came.
        db.pragma_update(None, "secure_delete", true)?;
        if v < SCHEMA {
            let figures = usage::readable(&db, v);
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if v == 0 {
                tx.execute_batch(
                    "create table session(
                       id text primary key, title text not null, workspace text,
                       created integer not null, updated integer not null,
                       last_seq integer not null);
                     create table event(
                       session text not null references session(id) on delete cascade,
                       seq integer not null, at integer not null,
                       delta_of text, body text not null,
                       primary key(session, seq)) without rowid;
                     create index event_delta on event(session, delta_of) where delta_of is not null;",
                )?;
                tx.execute_batch(OPEN_TABLE)?;
            }
            if v == 1 {
                from_1(&tx)?;
            }
            if v < 3 {
                tx.execute_batch(HOST_TABLES)?;
            }
            if v < 4 {
                tx.execute_batch(OWED_TABLES)?;
            }
            if v < 5 {
                tx.execute_batch(CUT_TABLE)?;
            }
            if v < 6 {
                tx.execute_batch(arranged::TABLE)?;
            }
            if v < 7 {
                tx.execute_batch(search::TABLES)?;
                tx.execute_batch(gone::TABLE)?;
                tx.execute_batch(usage::TABLES)?;
                if figures {
                    usage::fill(&tx)?;
                }
            }
            tx.pragma_update(None, "user_version", SCHEMA)?;
            tx.commit()?;
        }
        Ok(Self {
            db,
            walk: search::Walk::default(),
            #[cfg(test)]
            synced: Vec::new(),
        })
    }

    /// From here on nothing waits for another process: the caller decides how long to try.
    pub fn hurry(&self) -> Result<()> {
        Ok(self.db.busy_timeout(Duration::ZERO)?)
    }

    pub fn create(
        &mut self,
        id: &SessionId,
        title: &str,
        workspace: Option<&str>,
        at: u64,
    ) -> Result<Event> {
        let mut body =
            Body::SessionCreated { title: title.into(), workspace: workspace.map(Into::into) };
        body.fit();
        self.commit(durability(&body), |j| {
            j.db.prepare_cached(
                "insert into session(id, title, workspace, created, updated, last_seq)
                 values(?,?,?,?,?,1)",
            )?
            .execute(params![id.0, title, workspace, as_i64(at), as_i64(at)])?;
            j.db.prepare_cached("insert into event(session, seq, at, body) values(?,1,?,?)")?
                .execute(params![id.0, as_i64(at), serde_json::to_string(&body)?])?;
            Ok(())
        })?;
        Ok(Event { seq: 1, at, body })
    }

    /// A session that is there with all of what was said in it, and its agent, at once: all of it or
    /// nothing. False, and nothing changed, if there is a session of that name. `events` begin with
    /// the session's own.
    pub fn bring(
        &mut self,
        id: &SessionId,
        events: &[Event],
        agent: &AgentId,
        setup: &str,
    ) -> Result<bool> {
        let Some((first, rest)) = events.split_first() else {
            return Err(Error::Damaged("a session without a beginning".into()));
        };
        let Body::SessionCreated { title, workspace } = &first.body else {
            return Err(Error::Damaged("a session begins with its creation".into()));
        };
        self.commit(Durability::Intent, |j| {
            if j.going(id)? {
                return Err(Error::Refused(
                    "it was deleted, and something of it is still to be removed".into(),
                ));
            }
            let new = j.db.prepare_cached(
                "insert or ignore into session(id, title, workspace, created, updated, last_seq)
                 values(?,?,?,?,?,1)",
            )?
            .execute(params![id.0, title, workspace, as_i64(first.at), as_i64(first.at)])?;
            if new == 0 {
                return Ok(false);
            }
            j.db.prepare_cached("insert into event(session, seq, at, body) values(?,1,?,?)")?
                .execute(params![id.0, as_i64(first.at), serde_json::to_string(&first.body)?])?;
            j.append_in(id, rest)?;
            j.db.prepare_cached("insert into agent(session, id, setup) values(?,?,?)")?
                .execute(params![id.0, agent.0, setup])?;
            Ok(true)
        })
    }

    /// Appends in order. Sequence numbers must follow on; nothing is written if they do not.
    pub fn append(&mut self, id: &SessionId, events: &[Event]) -> Result<()> {
        self.append_group(&[(id, events)])?.pop().unwrap_or(Ok(()))
    }

    /// Appends for several sessions in one commit. One that is refused undoes only itself; after
    /// an `Err` of the whole, nothing of any of them is on disk.
    pub fn append_group(&mut self, group: &[(&SessionId, &[Event])]) -> Result<Vec<Result<()>>> {
        let intent = |e: &Event| durability(&e.body) == Durability::Intent;
        let how = if group.iter().any(|(_, events)| events.iter().any(intent)) {
            Durability::Intent
        } else {
            Durability::Stream
        };
        self.commit(how, |j| {
            let mut each = Vec::with_capacity(group.len());
            for (id, events) in group {
                let r = j.append_in(id, events);
                // After some failures (a full disk, a failed write) SQLite has already rolled the
                // whole transaction back. Going on would commit the next append by itself.
                if j.db.is_autocommit() {
                    return Err(match r {
                        Err(e) => e,
                        Ok(()) => Error::Unavailable("journal: the transaction was lost".into()),
                    });
                }
                each.push(r);
            }
            Ok(each)
        })
    }

    /// Runs `f` in one commit, or undoes it.
    fn commit<T>(&mut self, how: Durability, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if how == Durability::Intent {
            self.db.pragma_update(None, "synchronous", "FULL")?;
        }
        let r = (|| {
            self.db.execute_batch("begin immediate")?;
            let r = f(self).and_then(|r| {
                #[cfg(test)]
                self.synced.push(self.db.query_row("pragma synchronous", [], |r| r.get(0))?);
                self.db.execute_batch("commit")?;
                Ok(r)
            });
            if r.is_err() && !self.db.is_autocommit() {
                self.db.execute_batch("rollback")?;
            }
            r
        })();
        if how == Durability::Intent {
            // If this fails, the next commits are only more durable than they need to be.
            let _ = self.db.pragma_update(None, "synchronous", "NORMAL");
        }
        r
    }

    fn append_in(&mut self, id: &SessionId, events: &[Event]) -> Result<()> {
        let Some(last) = events.last() else {
            return Ok(());
        };
        let tx = self.db.savepoint()?;
        let have: i64 = tx
            .prepare_cached("select last_seq from session where id=?")?
            .query_row([&id.0], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NoSession(id.clone()))?;
        let mut want = have;
        let mut notes = Vec::new();
        {
            let mut put = tx.prepare_cached(
                "insert into event(session, seq, at, delta_of, body) values(?,?,?,?,?)",
            )?;
            for e in events {
                want += 1;
                if as_i64(e.seq) != want {
                    return Err(Error::Damaged(format!("event {} where {want} is next", e.seq)));
                }
                let mut delta_of = None;
                match &e.body {
                    Body::ItemDelta { item, .. } => delta_of = Some(item.0.as_str()),
                    Body::ItemEnded { item, .. } => {
                        tx.prepare_cached(FOLD)?.execute(params![id.0, item.0])?;
                    }
                    Body::SessionTitled { title, person } => {
                        tx.prepare_cached("update session set title=? where id=?")?
                            .execute(params![title, id.0])?;
                        arranged::titled(&tx, id, person.then_some(axiom_proto::PERSON), e.at)?;
                    }
                    _ => {}
                }
                notes.extend(search::note(&tx, id, e.at, &e.body)?);
                track(&tx, id, e.seq, &e.body)?;
                usage::note(&tx, id, e)?;
                put.execute(params![
                    id.0,
                    as_i64(e.seq),
                    as_i64(e.at),
                    delta_of,
                    serde_json::to_string(&e.body)?
                ])?;
            }
            // A session is not worked in by being called something else.
            let worked = events.iter().rfind(|e| !matches!(e.body, Body::SessionTitled { .. }));
            tx.prepare_cached(
                "update session set last_seq=?, updated=coalesce(?, updated) where id=?",
            )?
            .execute(params![as_i64(last.seq), worked.map(|e| as_i64(e.at)), id.0])?;
        }
        search::keep(&tx, id, &notes)?;
        tx.commit()?;
        Ok(())
    }

    pub fn read(&self, id: &SessionId, after: u64, bytes: usize) -> Result<Vec<Event>> {
        read(&self.db, id, after, bytes)
    }
    pub fn sessions(&self, limit: u32, offset: u32) -> Result<Vec<SessionInfo>> {
        sessions(&self.db, limit, offset)
    }
    pub fn session(&self, id: &SessionId) -> Result<Option<SessionInfo>> {
        session(&self.db, id)
    }

    /// Ends what was open when the last host went away. Nothing is run again. Says how many
    /// sessions it ended, and which it could not: those do not keep the others from opening.
    pub fn recover(&mut self, at: u64) -> Result<(usize, Vec<(SessionId, Error)>)> {
        let unfinished: Vec<String> = {
            let mut q = self.db.prepare("select distinct session from open")?;
            let rows = q.query_map([], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let (mut n, mut failed) = (0, Vec::new());
        for id in unfinished.into_iter().map(SessionId) {
            match self.recover_session(&id, at) {
                Ok(()) => n += 1,
                Err(e) => failed.push((id, e)),
            }
        }
        Ok((n, failed))
    }

    /// Ends what is open in one session. The caller knows that nothing runs in it. What was cut short
    /// waits for its person from the same commit on.
    fn recover_session(&mut self, id: &SessionId, at: u64) -> Result<()> {
        let Some(e) = ending(&self.db, id, at, HOST_ENDED)? else { return Ok(()) };
        self.commit(Durability::Intent, |j| {
            j.append_in(id, &e.events)?;
            let mut put = j.db.prepare_cached(
                "insert or replace into unseen(session, agent, kind, words, at) values(?,?,?,?,?)",
            )?;
            for (agent, run, words) in &e.cut {
                let words = format!("{run}\n{words}");
                put.execute(params![id.0, agent.0, CUT, words, as_i64(at)])?;
            }
            Ok(())
        })
    }

    /// Keeps how an agent is set up.
    pub fn put_agent(&mut self, id: &SessionId, agent: &AgentId, setup: &str) -> Result<()> {
        self.commit(Durability::Intent, |j| {
            j.db.prepare_cached("insert or replace into agent(session, id, setup) values(?,?,?)")?
                .execute(params![id.0, agent.0, setup])?;
            Ok(())
        })
    }

    /// Lets go of an agent that was never said to be there.
    pub fn remove_agent(&mut self, id: &SessionId, agent: &AgentId) -> Result<()> {
        self.commit(Durability::Stream, |j| {
            j.db.execute("delete from agent where session=? and id=?", params![id.0, agent.0])?;
            Ok(())
        })
    }

    /// Keeps what a person said until the agent has heard it.
    pub fn put_pending(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        item: &ItemId,
        body: &str,
    ) -> Result<()> {
        self.commit(Durability::Intent, |j| {
            j.db.prepare_cached(
                "insert into pending(session, agent, n, item, body) values(?1, ?2,
                   (select coalesce(max(n), 0) + 1 from pending where session=?1 and agent=?2),
                   ?3, ?4)",
            )?
            .execute(params![id.0, agent.0, item.0, body])?;
            Ok(())
        })
    }

    /// What a person said has gone to who hears it. Those that still waited: what is not among them
    /// was taken back, and is not to be told. Each with its place, for [`Self::unheard`].
    pub fn heard(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        items: &[ItemId],
    ) -> Result<Vec<(u64, ItemId)>> {
        self.commit(Durability::Intent, |j| {
            let mut q = j.db.prepare_cached(
                "delete from pending where session=? and agent=? and item=? returning n",
            )?;
            let mut waited = Vec::new();
            for i in items {
                let n = q.query_row(params![id.0, agent.0, i.0], |r| r.get(0)).optional()?;
                if let Some(n) = n {
                    waited.push((as_u64(n), i.clone()));
                }
            }
            Ok(waited)
        })
    }

    /// It was not heard after all: it waits again, where it stood. What was said since comes after.
    pub fn unheard(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        items: &[(u64, ItemId, String)],
    ) -> Result<()> {
        self.commit(Durability::Intent, |j| {
            let mut free = j.db.prepare_cached(
                "select not exists(select 1 from pending where session=? and agent=? and n=?)",
            )?;
            let mut put = j.db.prepare_cached(
                "insert into pending(session, agent, n, item, body) values(?1, ?2, ?3, ?4, ?5)",
            )?;
            // The last number is given again once its owner is gone: whoever has it moves up, with
            // all behind it.
            let mut up = j.db.prepare_cached(
                "update pending set n = -n - 1 where session=? and agent=? and n>=?",
            )?;
            let mut there = j
                .db
                .prepare_cached("update pending set n = -n where session=? and agent=? and n<0")?;
            for (n, item, body) in items {
                if !free.query_row(params![id.0, agent.0, as_i64(*n)], |r| r.get::<_, bool>(0))? {
                    up.execute(params![id.0, agent.0, as_i64(*n)])?;
                    there.execute(params![id.0, agent.0])?;
                }
                put.execute(params![id.0, agent.0, as_i64(*n), item.0, body])?;
            }
            Ok(())
        })
    }

    /// Takes back what waits to be heard: what it was, or none if it has been heard.
    pub fn take_back(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        item: &ItemId,
    ) -> Result<Option<String>> {
        self.commit(Durability::Intent, |j| {
            Ok(j.db
                .prepare_cached(
                    "delete from pending where session=? and agent=? and item=? returning body",
                )?
                .query_row(params![id.0, agent.0, item.0], |r| r.get(0))
                .optional()?)
        })
    }

    /// What an agent came to that its person has not seen. Another in its place.
    pub fn put_unseen(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        kind: &str,
        words: &str,
        at: u64,
    ) -> Result<()> {
        self.commit(Durability::Stream, |j| {
            j.db.prepare_cached(
                "insert or replace into unseen(session, agent, kind, words, at) values(?,?,?,?,?)",
            )?
            .execute(params![id.0, agent.0, kind, words, as_i64(at)])?;
            Ok(())
        })
    }

    /// Its person has seen it, or it is at work again.
    pub fn drop_unseen(&mut self, id: &SessionId, agent: &AgentId) -> Result<()> {
        self.commit(Durability::Stream, |j| {
            j.db.prepare_cached("delete from unseen where session=? and agent=?")?
                .execute(params![id.0, agent.0])?;
            Ok(())
        })
    }

    /// An agent has told another to do something, and is owed its end.
    pub fn put_owed(
        &mut self,
        id: &SessionId,
        parent: &AgentId,
        run: &RunId,
        child: &AgentId,
    ) -> Result<()> {
        self.commit(Durability::Intent, |j| {
            j.db.prepare_cached(
                "insert or ignore into owed(session, parent, run, child) values(?,?,?,?)",
            )?
            .execute(params![id.0, parent.0, run.0, child.0])?;
            Ok(())
        })
    }

    /// An agent's runs have ended, and what they came to. Whoever is owed that.
    pub fn end_owed(
        &mut self,
        id: &SessionId,
        child: &AgentId,
        runs: &[RunId],
        body: &str,
    ) -> Result<Vec<AgentId>> {
        self.commit(Durability::Intent, |j| {
            j.db.prepare_cached(
                "insert or replace into finished(session, agent, body) values(?,?,?)",
            )?
            .execute(params![id.0, child.0, body])?;
            let mut parents = Vec::new();
            let mut q = j.db.prepare_cached(
                "update owed set ended=? where session=? and run=? and ended is null
                 returning parent",
            )?;
            for r in runs {
                let rows = q.query_map(params![body, id.0, r.0], |r| r.get(0).map(AgentId))?;
                parents.extend(rows.collect::<std::result::Result<Vec<_>, _>>()?);
            }
            parents.sort();
            parents.dedup();
            Ok(parents)
        })
    }

    /// What an agent was owed is, at once, no longer owed and waits to be heard by it: `items` with
    /// the runs each is of. One whose runs are not owed any more is left out; the rest is said.
    pub fn deliver(
        &mut self,
        id: &SessionId,
        parent: &AgentId,
        items: &[(Vec<RunId>, ItemId, String)],
    ) -> Result<Vec<ItemId>> {
        self.commit(Durability::Intent, |j| {
            let mut done = Vec::new();
            for (runs, item, body) in items {
                if j.drop_in(id, parent, runs)? == 0 {
                    continue;
                }
                j.db.prepare_cached(
                    "insert into pending(session, agent, n, item, body) values(?1, ?2,
                       (select coalesce(max(n), 0) + 1 from pending where session=?1 and agent=?2),
                       ?3, ?4)",
                )?
                .execute(params![id.0, parent.0, item.0, body])?;
                done.push(item.clone());
            }
            Ok(done)
        })
    }

    fn drop_in(&mut self, id: &SessionId, parent: &AgentId, runs: &[RunId]) -> Result<usize> {
        let mut q =
            self.db.prepare_cached("delete from owed where session=? and parent=? and run=?")?;
        let mut n = 0;
        for r in runs {
            n += q.execute(params![id.0, parent.0, r.0])?;
        }
        Ok(n)
    }

    /// An agent has been told in another way, or is owed it no more.
    pub fn drop_owed(&mut self, id: &SessionId, parent: &AgentId, runs: &[RunId]) -> Result<()> {
        self.commit(Durability::Intent, |j| j.drop_in(id, parent, runs).map(drop))
    }

    /// Keeps what was said on an agent's wire, and forgets what is older than [`FRAMES`] of it.
    pub fn put_frames(
        &mut self,
        id: &SessionId,
        agent: &AgentId,
        frames: &[(u64, String)],
    ) -> Result<()> {
        self.commit(Durability::Stream, |j| {
            let last: u64 =
                j.db.prepare_cached(
                    "select coalesce(max(n), 0) from frame where session=? and agent=?",
                )?
                .query_row(params![id.0, agent.0], |r| r.get(0).map(as_u64))?;
            let mut q = j.db.prepare_cached(
                "insert into frame(session, agent, n, at, body) values(?,?,?,?,?)",
            )?;
            for (n, (at, body)) in (last + 1..).zip(frames) {
                q.execute(params![id.0, agent.0, as_i64(n), as_i64(*at), body])?;
            }
            let old = (last + frames.len() as u64).saturating_sub(FRAMES);
            j.db.prepare_cached("delete from frame where session=? and agent=? and n<=?")?
                .execute(params![id.0, agent.0, as_i64(old)])?;
            Ok(())
        })
    }

    /// Adds to the audit record, on the drive before this returns. `seq` follows the last.
    pub fn put_audit(&mut self, seq: u64, body: &str) -> Result<()> {
        self.commit(Durability::Intent, |j| {
            let last: Option<i64> =
                j.db.query_row("select max(seq) from audit", [], |r| r.get(0))?;
            let next = last.map_or(1, |l| as_u64(l) + 1);
            if next != seq {
                return Err(Error::Damaged(format!("audit entry {seq} where {next} is next")));
            }
            j.db.prepare_cached("insert into audit(seq, body) values(?,?)")?
                .execute(params![as_i64(seq), body])?;
            Ok(())
        })
    }

    /// The last entry of the audit record.
    pub fn last_audit(&self) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("select body from audit order by seq desc limit 1", [], |r| r.get(0))
            .optional()?)
    }

    pub fn delete(&mut self, id: &SessionId) -> Result<bool> {
        Ok(self.db.execute("delete from session where id=?", [&id.0])? > 0)
    }
}

/// Reads while the [`Journal`] writes.
pub struct Reader {
    db: Connection,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(READING)?;
        Ok(Self { db })
    }
    /// Events after `after`, in order, of about `bytes` as they are encoded, and at least one if
    /// there is one. Deltas of ended items are gone; their text is in `item.ended`.
    pub fn read(&self, id: &SessionId, after: u64, bytes: usize) -> Result<Vec<Event>> {
        read(&self.db, id, after, bytes)
    }
    /// The last changed first.
    pub fn sessions(&self, limit: u32, offset: u32) -> Result<Vec<SessionInfo>> {
        sessions(&self.db, limit, offset)
    }
    pub fn session(&self, id: &SessionId) -> Result<Option<SessionInfo>> {
        session(&self.db, id)
    }
    /// Where a session's history ends, and the events that would end what is open in it. `None` if
    /// there is no such session.
    pub fn ending(&self, id: &SessionId, at: u64) -> Result<Option<(u64, Vec<Event>)>> {
        Ok(ending(&self.db, id, at, NOT_WRITTEN)?.map(|e| (e.last, e.events)))
    }
    /// The last run of an agent. Reads back from the end, as far as it must.
    pub fn last_run(&self, id: &SessionId, agent: &AgentId) -> Result<Option<LastRun>> {
        let mut q = self.db.prepare_cached(
            "select seq, body from event where session=? and delta_of is null order by seq desc",
        )?;
        let mut rows = q.query([&id.0])?;
        let (mut last, mut ends) = (None::<LastRun>, Vec::new());
        while let Some(r) = rows.next()? {
            let text = r.get_ref(1)?.as_str().unwrap_or_default();
            // Most of a session is neither, and need not be understood.
            if !["\"run.", "\"prompt\""].iter().any(|t| text.contains(t)) {
                continue;
            }
            match (decode(text), &mut last) {
                (Some(Body::RunEnded { run, outcome, .. }), None) => ends.push((run, outcome)),
                (Some(Body::RunStarted { run, agent: a, .. }), None) if a == *agent => {
                    let outcome = ends.iter().find(|e| e.0 == run).map(|e| e.1);
                    // What began it follows it.
                    let prompt = said_after(&self.db, id, as_u64(r.get(0)?), &run)?;
                    let found = prompt.is_some();
                    last = Some(LastRun { run, outcome, prompt });
                    if found {
                        break;
                    }
                }
                (
                    Some(Body::ItemStarted {
                        item, agent: a, kind: ItemKind::Prompt, name, ..
                    }),
                    Some(l),
                ) if a == *agent && name.is_empty() => {
                    l.prompt = text_of(&self.db, id, as_u64(r.get(0)?), &item)?;
                    break;
                }
                _ => {}
            }
        }
        Ok(last)
    }
    /// The agents of a session, with how they are set up.
    pub fn agents(&self, id: &SessionId) -> Result<Vec<(AgentId, String)>> {
        let mut q =
            self.db.prepare_cached("select id, setup from agent where session=? order by id")?;
        let rows = q.query_map([&id.0], |r| Ok((AgentId(r.get(0)?), r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// How every agent of every session is set up, one after the other.
    pub fn setups(&self, mut each: impl FnMut(SessionId, &str)) -> Result<()> {
        let mut q = self.db.prepare_cached("select session, setup from agent order by session")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            each(SessionId(r.get(0)?), r.get_ref(1)?.as_str().unwrap_or_default());
        }
        Ok(())
    }
    /// What was said on an agent's wire, as far as it is kept, in order.
    pub fn frames(&self, id: &SessionId, agent: &AgentId) -> Result<Vec<String>> {
        let mut q = self
            .db
            .prepare_cached("select body from frame where session=? and agent=? order by n")?;
        let rows = q.query_map(params![id.0, agent.0], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The last events of a session that hold `words`, the last first; looked for in the last
    /// `among` of them, in those of `most` bytes at most: longer ones are not even read.
    pub fn last_with(
        &self,
        id: &SessionId,
        words: &str,
        among: u32,
        most: u32,
    ) -> Result<Vec<Body>> {
        let mut q = self.db.prepare_cached(
            "select body from (select body from event where session=? order by seq desc limit ?)
             where octet_length(body) <= ? and instr(body, ?) > 0",
        )?;
        let mut rows = q.query(params![id.0, among, most, words])?;
        let mut all = Vec::new();
        while let Some(r) = rows.next()? {
            all.extend(decode(r.get_ref(0)?.as_str().unwrap_or_default()));
        }
        Ok(all)
    }

    /// What a person said to an agent that it has not heard, in order.
    pub fn pending(&self, id: &SessionId, agent: &AgentId) -> Result<Vec<(ItemId, String)>> {
        let mut q = self.db.prepare_cached(
            "select item, body from pending where session=? and agent=? order by n",
        )?;
        let rows = q.query_map(params![id.0, agent.0], |r| Ok((ItemId(r.get(0)?), r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// What an agent is owed: the run, whose it is, and what it came to if it has ended.
    pub fn owed(
        &self,
        id: &SessionId,
        parent: &AgentId,
    ) -> Result<Vec<(RunId, AgentId, Option<String>)>> {
        // A run's name begins with when it was made.
        let mut q = self.db.prepare_cached(
            "select run, child, ended from owed where session=? and parent=? order by run",
        )?;
        let rows = q.query_map(params![id.0, parent.0], |r| {
            Ok((RunId(r.get(0)?), AgentId(r.get(1)?), r.get(2)?))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// What has not been seen, of all sessions: whose, what it is, words for it, and since when.
    pub fn unseen(&self) -> Result<Vec<Unseen>> {
        let mut q = self
            .db
            .prepare_cached("select session, agent, kind, words, at from unseen order by at")?;
        let rows = q.query_map([], |r| {
            Ok(Unseen {
                session: SessionId(r.get(0)?),
                agent: AgentId(r.get(1)?),
                kind: r.get(2)?,
                words: r.get(3)?,
                at: as_u64(r.get(4)?),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// What an agent came to last.
    pub fn finished(&self, id: &SessionId, agent: &AgentId) -> Result<Option<String>> {
        let mut q =
            self.db.prepare_cached("select body from finished where session=? and agent=?")?;
        Ok(q.query_row(params![id.0, agent.0], |r| r.get(0)).optional()?)
    }
    /// How many sessions there are, and the schema.
    pub fn stand(&self) -> Result<(u64, i64)> {
        let one = |q| self.db.query_row(q, [], |r| r.get::<_, i64>(0));
        Ok((as_u64(one("select count(*) from session")?), one("pragma user_version")?))
    }
    /// What was used from `from` on and before `to`, and what it cost; a day begins at midnight
    /// `offset` minutes from UTC.
    pub fn used(&self, from: u64, to: u64, by: UsageBy, offset: i32) -> Result<UsageSum> {
        usage::sum(&self.db, from, to, by, offset)
    }
    /// The sessions that are set aside or snoozed.
    pub fn away(&self) -> Result<Vec<(SessionId, Arranged)>> {
        arranged::away(&self.db)
    }
    /// What every agent of a session came to last.
    pub fn all_finished(&self, id: &SessionId) -> Result<Vec<(AgentId, String)>> {
        let mut q = self.db.prepare_cached("select agent, body from finished where session=?")?;
        let rows = q.query_map([&id.0], |r| Ok((AgentId(r.get(0)?), r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// When a run ended. Looked for from the end, where it mostly is.
    pub fn ended(&self, id: &SessionId, run: &RunId) -> Result<Option<u64>> {
        let mut q = self
            .db
            .prepare_cached("select at, body from event where session=? order by seq desc")?;
        let mut rows = q.query([&id.0])?;
        while let Some(r) = rows.next()? {
            let body = r.get_ref(1)?.as_str().unwrap_or_default();
            // Most are something else, and need not be read for that.
            if body.contains("\"run.ended\"")
                && matches!(decode(body), Some(Body::RunEnded { run: r, .. }) if r == *run)
            {
                return Ok(Some(as_u64(r.get(0)?)));
            }
        }
        Ok(None)
    }
    /// Sessions at rest that nobody has worked in or had in hand since then, the oldest first.
    pub fn old(&self, since: u64) -> Result<Vec<SessionId>> {
        arranged::old(&self.db, since)
    }
    /// The audit record after `after`, at most `most` entries.
    pub fn audit(&self, after: u64, most: u32) -> Result<Vec<String>> {
        let mut q =
            self.db.prepare_cached("select body from audit where seq>? order by seq limit ?")?;
        let rows = q.query_map(params![as_i64(after), most], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// What is on record of one session, the last first, before the entry `before`: at most `most`.
    pub fn audit_of(&self, id: &SessionId, before: Option<u64>, most: u32) -> Result<Vec<String>> {
        let mut q = self.db.prepare_cached(
            "select body from audit where seq<? and json_extract(body, '$.session')=?
             order by seq desc limit ?",
        )?;
        let before = before.map_or(i64::MAX, as_i64);
        let rows = q.query_map(params![before, id.0, most], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// Looks through the whole file.
    pub fn check(&self) -> Result<()> {
        let ok: String = self.db.query_row("pragma quick_check(1)", [], |r| r.get(0))?;
        if ok == "ok" { Ok(()) } else { Err(Error::Damaged(ok)) }
    }
}

/// Around a body in its event: names, numbers, a comma.
const AROUND: usize = 64;

fn read(db: &Connection, id: &SessionId, after: u64, bytes: usize) -> Result<Vec<Event>> {
    let mut q = db
        .prepare_cached("select seq, at, body from event where session=? and seq>? order by seq")?;
    let mut rows = q.query(params![id.0, as_i64(after)])?;
    let (mut out, mut size) = (Vec::new(), 0);
    while let Some(r) = rows.next()? {
        let (seq, at) = (as_u64(r.get(0)?), as_u64(r.get(1)?));
        let body = r.get_ref(2)?.as_str().unwrap_or_default();
        size += body.len() + AROUND;
        if !out.is_empty() && size > bytes {
            break;
        }
        match decode(body) {
            Some(body) => out.push(Event { seq, at, body }),
            // What comes before a damaged event can still be read.
            None if !out.is_empty() => break,
            None => return Err(Error::Damaged(format!("event {seq} cannot be read"))),
        }
    }
    Ok(out)
}

/// `None` if this build would have written the type otherwise. A newer type decodes.
fn decode(text: &str) -> Option<Body> {
    let mut b: Body = serde_json::from_str(text).ok()?;
    if b.malformed() {
        return None;
    }
    // What was written before there were limits.
    b.fit();
    Some(b)
}

/// What a person said last in a run that began at `seq`.
fn said_after(db: &Connection, id: &SessionId, seq: u64, run: &RunId) -> Result<Option<String>> {
    let mut q = db.prepare_cached(
        "select seq, body from event where session=? and seq>? and delta_of is null order by seq",
    )?;
    let mut rows = q.query(params![id.0, as_i64(seq)])?;
    let mut last = None;
    while let Some(r) = rows.next()? {
        let text = r.get_ref(1)?.as_str().unwrap_or_default();
        if !text.contains("\"prompt\"") {
            continue;
        }
        if let Some(Body::ItemStarted { item, run: of, kind: ItemKind::Prompt, name, .. }) =
            decode(text)
            && of == *run
            && name.is_empty()
        {
            last = Some((as_u64(r.get(0)?), item));
        }
    }
    last.map_or(Ok(None), |(seq, item)| text_of(db, id, seq, &item))
}

/// The text of an item that began at `seq` and has ended.
fn text_of(db: &Connection, id: &SessionId, seq: u64, item: &ItemId) -> Result<Option<String>> {
    let mut q = db.prepare_cached(
        "select body from event where session=? and seq>? and delta_of is null order by seq",
    )?;
    let mut rows = q.query(params![id.0, as_i64(seq)])?;
    while let Some(r) = rows.next()? {
        let body = r.get_ref(0)?.as_str().unwrap_or_default();
        if body.contains(&item.0)
            && let Some(Body::ItemEnded { item: i, text, .. }) = decode(body)
            && i == *item
        {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// `why`: of the runs that are open.
fn ending(db: &Connection, id: &SessionId, at: u64, why: &str) -> Result<Option<Ending>> {
    let Some(last) = session(db, id)?.map(|s| s.last_seq) else {
        return Ok(None);
    };
    let open: Vec<(i64, String, i64)> = {
        let mut q =
            db.prepare_cached("select kind, id, seq from open where session=? order by kind, seq")?;
        let rows = q.query_map([&id.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let working: Vec<String> = open.iter().filter(|o| o.0 == AGENT).map(|o| o.1.clone()).collect();
    let mut events = Vec::new();
    // Whose runs were on, and whose questions.
    let (mut runs, mut asked) = (Vec::new(), Vec::new());
    for (kind, it, seq) in open {
        let body = match kind {
            ITEM => Body::ItemEnded {
                text: text_so_far(db, id, &it)?,
                item: ItemId(it),
                outcome: Outcome::Interrupted,
                result: None,
                result_cut: 0,
            },
            REQUEST => {
                if let Some(Body::RequestOpened { agent, .. }) = at_seq(db, id, seq)? {
                    asked.push(agent);
                }
                Body::RequestClosed { request: RequestId(it), answer: "expired".into() }
            }
            RUN => {
                let run = RunId(it);
                match at_seq(db, id, seq)? {
                    // A stop had been asked for: whatever became of it, it is stopped.
                    Some(Body::RunStopping { .. }) => Body::RunEnded {
                        run,
                        outcome: Outcome::Cancelled,
                        error: None,
                        limit: None,
                    },
                    began => {
                        if let Some(Body::RunStarted { agent, .. }) = began {
                            runs.push((agent, run.clone()));
                        }
                        let error = Some(why.to_owned());
                        Body::RunEnded { run, outcome: Outcome::Interrupted, error, limit: None }
                    }
                }
            }
            AGENT => Body::AgentState { agent: AgentId(it), state: AgentState::Paused },
            QUESTION => Body::QuestionClosed {
                question: QuestionId(it),
                how: questions::Closed::Expired,
                said: vec![],
            },
            k => return Err(Error::Damaged(format!("an open thing of kind {k}"))),
        };
        events.push(Event { seq: last + 1 + events.len() as u64, at, body });
    }
    let mut cut = Vec::new();
    for (agent, run) in runs {
        // One that is not set up (a replay's) cannot go on.
        let mut q = db.prepare_cached("select 1 from agent where session=? and id=?")?;
        if !q.exists(params![id.0, agent.0])? {
            continue;
        }
        // Of one whose teller was at work too, the teller is told when it goes on; and if that was
        // stopped, so is this.
        let mut q = db.prepare_cached("select parent from owed where session=? and run=?")?;
        let tellers = q.query_map(params![id.0, run.0], |r| r.get(0))?;
        let tellers = tellers.collect::<std::result::Result<Vec<String>, _>>()?;
        if !tellers.iter().any(|t| working.contains(t)) {
            let words = match asked.contains(&agent) {
                true => "What it asked can no longer be answered.",
                false => WORKED,
            };
            cut.push((agent, run, words));
        }
    }
    Ok(Some(Ending { last, events, cut }))
}

/// One event, if it can be read.
fn at_seq(db: &Connection, id: &SessionId, seq: i64) -> Result<Option<Body>> {
    let mut q = db.prepare_cached("select body from event where session=? and seq=?")?;
    let text: Option<String> = q.query_row(params![id.0, seq], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| decode(&t)))
}

/// Stands where a part of an unfinished item's text cannot be read.
const LOST: &str = "\n[a part of this is damaged and could not be read]\n";

fn text_so_far(db: &Connection, id: &SessionId, item: &str) -> Result<String> {
    let mut q = db.prepare_cached(DELTAS)?;
    let mut rows = q.query(params![id.0, item])?;
    let mut text = String::new();
    while let Some(r) = rows.next()? {
        match serde_json::from_str(r.get_ref(0)?.as_str().unwrap_or_default()) {
            Ok(Body::ItemDelta { text: t, .. }) => text.push_str(&t),
            _ if text.ends_with(LOST) => {}
            _ => text.push_str(LOST),
        }
    }
    Ok(text)
}

fn infos(rest: &str) -> String {
    format!(
        "select id, title, workspace, created, updated, last_seq,
           exists(select 1 from open where session=session.id and kind=2), {}
         from session left join arranged a on a.session=session.id {rest}",
        arranged::COLUMNS
    )
}

fn sessions(db: &Connection, limit: u32, offset: u32) -> Result<Vec<SessionInfo>> {
    let mut q = db.prepare_cached(&infos("order by updated desc, id desc limit ? offset ?"))?;
    let rows = q.query_map([limit, offset], info)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn session(db: &Connection, id: &SessionId) -> Result<Option<SessionInfo>> {
    let mut q = db.prepare_cached(&infos("where id=?"))?;
    Ok(q.query_row([&id.0], info).optional()?)
}

fn info(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionInfo> {
    let mut i = SessionInfo {
        id: SessionId(r.get(0)?),
        title: r.get(1)?,
        workspace: r.get(2)?,
        created: as_u64(r.get(3)?),
        updated: as_u64(r.get(4)?),
        last_seq: as_u64(r.get(5)?),
        running: r.get(6)?,
        arranged: arranged::from_row(r, 7)?,
    };
    limits::clip(&mut i.title, limits::TITLE);
    if let Some(w) = &mut i.workspace {
        limits::clip(w, limits::WORKSPACE);
    }
    Ok(i)
}

/// Keeps the table of open things.
fn track(db: &Connection, id: &SessionId, seq: u64, body: &Body) -> Result<()> {
    let (kind, it, open) = match body {
        Body::ItemStarted { item, .. } => (ITEM, &item.0, true),
        Body::ItemEnded { item, .. } => (ITEM, &item.0, false),
        Body::RequestOpened { request, .. } => (REQUEST, &request.0, true),
        Body::RequestClosed { request, .. } => (REQUEST, &request.0, false),
        Body::QuestionOpened { question, .. } => (QUESTION, &question.0, true),
        Body::QuestionClosed { question, .. } => (QUESTION, &question.0, false),
        Body::RunStarted { run, .. } => (RUN, &run.0, true),
        Body::RunEnded { run, .. } => (RUN, &run.0, false),
        Body::AgentState { agent, state } => {
            (AGENT, &agent.0, matches!(state, AgentState::Running | AgentState::Asking))
        }
        // Where it stands says that a stop was asked for.
        Body::RunStopping { run } => {
            db.prepare_cached("update open set seq=? where session=? and kind=? and id=?")?
                .execute(params![as_i64(seq), id.0, RUN, run.0])?;
            return Ok(());
        }
        _ => return Ok(()),
    };
    if open {
        db.prepare_cached("insert or replace into open(session, kind, id, seq) values(?,?,?,?)")?
            .execute(params![id.0, kind, it, as_i64(seq)])?;
    } else {
        db.prepare_cached("delete from open where session=? and kind=? and id=?")?
            .execute(params![id.0, kind, it])?;
    }
    Ok(())
}

/// Schema 1 had a counter of open runs, and recovery read every event.
fn from_1(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(OPEN_TABLE)?;
    let mut q = tx.prepare("select session, seq, body from event order by session, seq")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        // A damaged event opens nothing here; reading it later is what reports it.
        if let Ok(body) = serde_json::from_str(r.get_ref(2)?.as_str().unwrap_or_default()) {
            track(tx, &SessionId(r.get(0)?), as_u64(r.get(1)?), &body)?;
        }
    }
    drop(rows);
    drop(q);
    tx.execute_batch("alter table session drop column open_runs;")?;
    Ok(())
}

/// The journal holds everything anyone said; SQLite gives its side files the same mode.
#[cfg(unix)]
fn private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    let side = |s: &str| {
        let mut p = path.as_os_str().to_owned();
        p.push(s);
        std::fs::File::open(p)
    };
    for f in [Ok(file), side("-wal"), side("-shm")].into_iter().flatten() {
        if f.metadata()?.permissions().mode() & 0o077 != 0 {
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}
#[cfg(not(unix))]
fn private(_: &Path) -> std::io::Result<()> {
    Ok(())
}

fn as_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}
fn as_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use axiom_proto::{Answerable, Covers, Execution, Provenance, Usage};

    use super::*;

    fn bodies() -> Vec<(Body, Durability)> {
        use Durability::{Intent, Stream};
        let (a, r, i, q) = (AgentId::new(), RunId::new(), ItemId::new(), RequestId::new());
        let item = |kind| Body::ItemStarted {
            item: i.clone(),
            run: r.clone(),
            agent: a.clone(),
            kind,
            name: String::new(),
            args: None,
            args_cut: 0,
            key: None,
            with: Vec::new(),
        };
        vec![
            (Body::SessionTitled { title: "t".into(), person: false }, Intent),
            (
                Body::AgentAdded {
                    agent: a.clone(),
                    name: "n".into(),
                    execution: Box::new(Execution {
                        harness: "h".into(),
                        provider: None,
                        model: None,
                        connection: None,
                        effort: None,
                        environment: None,
                        ..Execution::default()
                    }),
                    parent: None,
                    access: None,
                    apart: false,
                    from: None,
                    plan: false,
                },
                Intent,
            ),
            (Body::RunStarted { run: r.clone(), agent: a.clone(), why: None }, Intent),
            (Body::RunStopping { run: r.clone() }, Intent),
            (item(ItemKind::Prompt), Intent),
            // Its program acts on what it is told: without this it would be said again.
            (Body::PromptHeard { agent: a.clone(), items: vec![i.clone()] }, Intent),
            (Body::PromptTaken { agent: a.clone(), item: i.clone() }, Intent),
            (item(ItemKind::Tool), Intent),
            (item(ItemKind::Prose), Stream),
            (item(ItemKind::Reasoning), Stream),
            (Body::ItemDelta { item: i.clone(), text: "t".into() }, Stream),
            (
                Body::RequestOpened {
                    request: q.clone(),
                    agent: a.clone(),
                    what: "w".into(),
                    subject: "s".into(),
                    scope: "c".into(),
                    answerable: Answerable::Live,
                    digest: String::new(),
                    item: None,
                    session: false,
                },
                Intent,
            ),
            (Body::RequestClosed { request: q, answer: "a".into() }, Intent),
            (
                Body::QuestionOpened {
                    question: QuestionId("w".into()),
                    agent: a.clone(),
                    run: None,
                    asks: vec![],
                    digest: String::new(),
                },
                Intent,
            ),
            (
                Body::QuestionClosed {
                    question: QuestionId("w".into()),
                    how: questions::Closed::Answered,
                    said: vec![],
                },
                Intent,
            ),
            (Body::AgentState { agent: a.clone(), state: AgentState::Running }, Stream),
            (
                Body::Usage {
                    agent: a,
                    usage: Usage::default(),
                    provenance: Provenance::Measured,
                    of: Covers::Answer,
                    run: None,
                    on: None,
                    cost: None,
                    totals: vec![],
                    cut: false,
                    aside: false,
                },
                Stream,
            ),
            (
                Body::ItemEnded {
                    item: i,
                    outcome: Outcome::Completed,
                    text: "t".into(),
                    result: None,
                    result_cut: 0,
                },
                Stream,
            ),
            (
                Body::RunEnded { run: r, outcome: Outcome::Completed, error: None, limit: None },
                Stream,
            ),
        ]
    }

    /// `pragma synchronous` as it was when each commit was made: 1 is NORMAL, 2 is FULL.
    #[test]
    fn intents_are_committed_for_good_and_the_stream_is_not_made_to_wait() {
        let mut j = Journal::in_memory().unwrap();
        let now = |j: &Journal, p| j.db.query_row(p, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(now(&j, "pragma fullfsync"), 1);
        let (a, b) = (SessionId::new(), SessionId::new());
        j.create(&a, "A", None, 1).unwrap();
        j.create(&b, "B", None, 1).unwrap();
        assert_eq!(std::mem::take(&mut j.synced), [2, 2], "session.created");
        let mut seq = 1;
        for (body, how) in bodies() {
            seq += 1;
            j.append(&a, &[Event { seq, at: 1, body: body.clone() }]).unwrap();
            let want = if how == Durability::Intent { 2 } else { 1 };
            assert_eq!(std::mem::take(&mut j.synced), [want], "{body:?}");
            assert_eq!(now(&j, "pragma synchronous"), 1, "what follows is a stream again");
        }
        // One intent anywhere in a group is enough.
        let state = AgentState::Done;
        let quiet = Body::AgentState { agent: AgentId::new(), state };
        let one = [Event { seq: seq + 1, at: 1, body: quiet }];
        let two = [Event {
            seq: 2,
            at: 1,
            body: Body::SessionTitled { title: "t".into(), person: false },
        }];
        j.append_group(&[(&a, &one), (&b, &two)]).unwrap();
        assert_eq!(j.synced, [2]);
    }

    #[test]
    fn a_rollback_by_sqlite_leaves_nothing_of_the_group() {
        let d = tempfile::tempdir().unwrap();
        let mut j = Journal::open(&d.path().join("j")).unwrap();
        let ids: Vec<_> = ["a", "b", "c"].into_iter().map(|s| SessionId(s.into())).collect();
        for s in &ids {
            j.create(s, "t", None, 1).unwrap();
        }
        j.db.pragma_update(None, "max_page_count", 30).unwrap();
        let t = |n| {
            [Event {
                seq: 2,
                at: 1,
                body: Body::SessionTitled { title: "x".repeat(n), person: false },
            }]
        };
        let (small, big) = (t(10), t(400_000));
        let r = j.append_group(&[(&ids[0], &small), (&ids[1], &big), (&ids[2], &small)]);
        assert!(r.is_err(), "{r:?}");
        for s in &ids {
            assert_eq!(j.session(s).unwrap().unwrap().last_seq, 1, "{s}");
        }
        // Alone, only the one that does not fit is refused.
        assert!(j.append(&ids[0], &small).is_ok());
        assert!(j.append(&ids[1], &big).is_err());
        assert!(j.append(&ids[2], &small).is_ok());
    }

    #[test]
    fn deltas_are_found_by_their_index() {
        let j = Journal::in_memory().unwrap();
        for sql in [FOLD, DELTAS] {
            let plan: String =
                j.db.query_row(&format!("explain query plan {sql}"), ["s", "i"], |r| r.get(3))
                    .unwrap();
            assert!(plan.contains("event_delta (session=? AND delta_of=?)"), "{plan}");
        }
    }

    #[test]
    fn what_was_not_seen_is_one_for_each_agent() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("j");
        let mut j = Journal::open(&path).unwrap();
        let reader = Reader::open(&path).unwrap();
        let (s, a, b) = (SessionId("s".into()), AgentId("a".into()), AgentId("b".into()));
        j.create(&s, "t", None, 1).unwrap();
        j.put_unseen(&s, &a, "finished", "x", 7).unwrap();
        j.put_unseen(&s, &b, "failed", "y", 5).unwrap();
        j.put_unseen(&s, &a, "failed", "z", 9).unwrap();
        let all = |r: &Reader| -> Vec<(String, String, u64)> {
            r.unseen().unwrap().into_iter().map(|u| (u.agent.0, u.words, u.at)).collect()
        };
        assert_eq!(all(&reader), [("b".into(), "y".into(), 5), ("a".into(), "z".into(), 9)]);
        j.drop_unseen(&s, &a).unwrap();
        j.drop_unseen(&s, &a).unwrap();
        assert_eq!(all(&reader).len(), 1);
    }

    #[test]
    fn what_is_owed_is_told_once() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("j");
        let mut j = Journal::open(&path).unwrap();
        let reader = Reader::open(&path).unwrap();
        let s = SessionId("s".into());
        j.create(&s, "t", None, 1).unwrap();
        let (a, b, c) = (AgentId("a".into()), AgentId("b".into()), AgentId("c".into()));
        let run = |r: &str| RunId(r.into());
        j.put_owed(&s, &a, &run("r1"), &c).unwrap();
        j.put_owed(&s, &a, &run("r1"), &c).unwrap();
        j.put_owed(&s, &b, &run("r1"), &c).unwrap();
        j.put_owed(&s, &a, &run("r2"), &b).unwrap();
        let of = |p: &AgentId| reader.owed(&s, p).unwrap();
        assert_eq!(of(&a), [(run("r1"), c.clone(), None), (run("r2"), b.clone(), None)]);
        let told = j.end_owed(&s, &c, &[run("r1"), run("r9")], "done").unwrap();
        assert_eq!(told, [a.clone(), b.clone()]);
        // What it came to first stands; what it came to last is another matter.
        assert!(j.end_owed(&s, &c, &[run("r1")], "later").unwrap().is_empty());
        assert_eq!(of(&b)[0].2.as_deref(), Some("done"));
        assert_eq!(reader.finished(&s, &c).unwrap().as_deref(), Some("later"));
        assert_eq!(reader.finished(&s, &a).unwrap(), None);
        let item = |i: &str, r: &str| (vec![run(r)], ItemId(i.into()), format!("text {i}"));
        let first = [item("i1", "r1"), item("i2", "r2")];
        assert_eq!(j.deliver(&s, &a, &first).unwrap(), [ItemId("i1".into()), ItemId("i2".into())]);
        assert!(j.deliver(&s, &a, &first).unwrap().is_empty(), "once");
        assert_eq!(reader.pending(&s, &a).unwrap().len(), 2);
        assert!(of(&a).is_empty() && of(&b).len() == 1);
        j.drop_owed(&s, &b, &[run("r1")]).unwrap();
        assert!(of(&b).is_empty());
    }

    #[test]
    fn another_process_that_holds_the_file_is_a_passing_error() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("j");
        let mut j = Journal::open(&p).unwrap();
        j.hurry().unwrap();
        let s = SessionId::new();
        j.create(&s, "t", None, 1).unwrap();
        let other = Connection::open(&p).unwrap();
        other.execute_batch("begin immediate").unwrap();
        let e = [Event {
            seq: 2,
            at: 1,
            body: Body::SessionTitled { title: "u".into(), person: false },
        }];
        let r = j.append(&s, &e);
        assert!(matches!(&r, Err(e) if e.transient() && e.busy()), "{r:?}");
        other.execute_batch("rollback").unwrap();
        j.append(&s, &e).unwrap();
        let again = j.append(&s, &e).unwrap_err();
        assert!(!again.transient(), "{again}");
    }
}
