//! Deleting a session (docs/decisions/0036-deleting-a-session.md): all that was said in it goes in one
//! commit, and what is left is that it is gone, until what it had outside the journal has gone too.

use axiom_proto::{AgentId, SessionId};
use rusqlite::{ErrorCode, OptionalExtension, params};

use crate::{Durability, Error, Journal, Reader, Result, as_i64};

/// It refers to no session: there is none any more.
pub(crate) const TABLE: &str = "create table gone(
       session text not null primary key, at integer not null, agents text not null) without rowid;";

impl Journal {
    /// Deletes the session if it is still called so, and says whose things are still to be removed:
    /// see [`Journal::cleaned`]. What was in the pages is written over.
    pub fn erase(&mut self, id: &SessionId, title: &str, at: u64) -> Result<Vec<AgentId>> {
        match self.erase_once(id, title, at) {
            // An index that is damaged is made anew: it is no reason to keep what is to go.
            Err(Error::Sql(e)) if e.sqlite_error_code() == Some(ErrorCode::DatabaseCorrupt) => {
                self.index_anew()?;
                self.erase_once(id, title, at)
            }
            r => r,
        }
    }

    fn erase_once(&mut self, id: &SessionId, title: &str, at: u64) -> Result<Vec<AgentId>> {
        self.commit(Durability::Intent, |j| {
            let now = j.session(id)?.ok_or_else(|| Error::NoSession(id.clone()))?;
            if now.title != title {
                return Err(Error::Refused(format!("it is called \"{}\" now", now.title)));
            }
            let agents: Vec<AgentId> = {
                let mut q = j.db.prepare_cached("select id from agent where session=?")?;
                let rows = q.query_map([&id.0], |r| r.get(0).map(AgentId))?;
                rows.collect::<std::result::Result<_, _>>()?
            };
            j.db.execute(
                "insert or replace into gone(session, at, agents) values(?,?,?)",
                params![id.0, as_i64(at), serde_json::to_string(&agents)?],
            )?;
            j.db.execute("delete from session where id=?", [&id.0])?;
            Ok(agents)
        })
    }

    /// Empties the file beside the journal, in which what was deleted still stands. False: somebody
    /// reads in it; try again.
    pub fn settle(&mut self) -> Result<bool> {
        let busy: i64 = self.db.query_row("pragma wal_checkpoint(truncate)", [], |r| r.get(0))?;
        Ok(busy == 0)
    }

    /// Nothing of the session is left anywhere.
    pub fn cleaned(&mut self, id: &SessionId) -> Result<()> {
        self.commit(Durability::Stream, |j| {
            j.db.execute("delete from gone where session=?", [&id.0])?;
            Ok(())
        })
    }

    /// Whether a session of this name was deleted, and something of it may still be there.
    pub(crate) fn going(&self, id: &SessionId) -> Result<bool> {
        let mut q = self.db.prepare_cached("select 1 from gone where session=?")?;
        Ok(q.query_row([&id.0], |_| Ok(())).optional()?.is_some())
    }
}

impl Reader {
    /// The deleted sessions of which something is left, and their agents.
    pub fn gone(&self) -> Result<Vec<(SessionId, Vec<AgentId>)>> {
        let mut q = self.db.prepare("select session, agents from gone order by at")?;
        let mut rows = q.query([])?;
        let mut all = Vec::new();
        while let Some(r) = rows.next()? {
            let agents = serde_json::from_str(r.get_ref(1)?.as_str().unwrap_or_default())?;
            all.push((SessionId(r.get(0)?), agents));
        }
        Ok(all)
    }
}
