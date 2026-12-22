//! What was said, kept so that it is found: what a person or another agent said to an agent, and what
//! an agent answered. Never what a tool was given or gave, reasoning, or what was asked for: those
//! are the likeliest to hold what is secret. The words stand in `said`, their index in `said_fts`,
//! written in the commit that ends the item and gone with their session.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use axiom_proto::{
    AgentId, Body, FoundSaid, FoundSession, ItemId, ItemKind, SNIPPET, Searched, SessionId,
};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::{Durability, Error, ITEM, Journal, Reader, Result, as_i64, as_u64, at_seq, decode};

/// `said.n` rises with time. What was there before the index has numbers below 0, the sessions that
/// were worked in last nearest to it, so that the newest is always found first. `said_left` are the
/// sessions that have not been read for it, up to where they stood.
pub(crate) const TABLES: &str = "create table said(
       n integer primary key,
       session text not null references session(id) on delete cascade,
       agent text not null, item text not null, by text, at integer not null,
       body text not null);
     create index said_item on said(session, item);
     create virtual table said_fts using fts5(body, content='said', content_rowid='n',
       tokenize='trigram remove_diacritics 1');
     insert into said_fts(said_fts, rank) values('secure-delete', 1);
     create trigger said_in after insert on said begin
       insert into said_fts(rowid, body) values(new.n, new.body); end;
     create trigger said_out after delete on said begin
       insert into said_fts(said_fts, rowid, body) values('delete', old.n, old.body); end;
     create table said_left(
       n integer primary key,
       session text not null references session(id) on delete cascade,
       upto integer not null);
     create index said_left_session on said_left(session);
     insert into said_left(session, upto)
       select id, last_seq from session order by updated desc, id desc;";

const REBUILD: &str = "insert into said_fts(said_fts) values('rebuild')";
/// Of one item, this much can be found: its beginning.
const INDEXED: usize = 256 << 10;
/// Events read in one turn of the writer, and bytes after which it is enough.
const TURN: usize = 500;
const TURN_BYTES: usize = 1 << 20;
/// Places looked at for one answer.
const LOOKED: usize = 2000;
/// How long an answer may take.
const LONG: Duration = Duration::from_millis(200);
/// Characters of the snippet before the first of the words.
const BEFORE: usize = 48;
/// Stand around what was found while SQLite shows it: no text has them for anything else.
const FROM: char = '\u{FDD0}';
const TO: char = '\u{FDD1}';

/// How far a session has been read that was there before the index.
#[derive(Default)]
pub(crate) struct Walk {
    n: i64,
    after: i64,
    open: HashMap<ItemId, Who>,
}

/// Whose words they are: the agent they were said to or by, and the name of who said them to it.
/// `None`: it said them itself.
type Who = (AgentId, Option<String>);

fn who(body: Body) -> Option<(ItemId, Who)> {
    match body {
        Body::ItemStarted { item, agent, kind: ItemKind::Prompt, name, .. } => {
            Some((item, (agent, Some(name))))
        }
        Body::ItemStarted { item, agent, kind: ItemKind::Prose, .. } => Some((item, (agent, None))),
        _ => None,
    }
}

/// In one line, with one space where there was any: what is looked for may stand across two.
fn in_line(text: &str, most: usize) -> String {
    let mut out = String::new();
    for w in text.split_whitespace() {
        let mut end = w.len().min(most.saturating_sub(out.len() + 1));
        while !w.is_char_boundary(end) {
            end -= 1;
        }
        if end == 0 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&w[..end]);
    }
    out
}

fn put(
    db: &Connection,
    n: Option<i64>,
    id: &SessionId,
    item: &ItemId,
    (agent, by): &Who,
    at: i64,
    text: &str,
) -> Result<()> {
    if text.trim().is_empty() {
        return Ok(());
    }
    // After the last, and above 0, which divides what was there before from what came since.
    let mut q = db.prepare_cached(
        "insert or ignore into said(n, session, agent, item, by, at, body)
         values(coalesce(?, (select max(coalesce(max(n), 0), 0) + 1 from said)), ?,?,?,?,?,?)",
    )?;
    q.execute(params![n, id.0, agent.0, item.0, by, at, in_line(text, INDEXED)])?;
    Ok(())
}

fn forget(db: &Connection, id: &SessionId, item: &ItemId) -> Result<()> {
    let mut q = db.prepare_cached("delete from said where session=? and item=?")?;
    q.execute(params![id.0, item.0])?;
    Ok(())
}

/// What an event changes of what can be found.
pub(crate) enum Note<'a> {
    Said(&'a ItemId, Who, u64, &'a str),
    /// Whoever takes back what they said is not to find it either.
    Gone(&'a ItemId),
}

/// Asked before the item of an event that ends it is noted as ended.
pub(crate) fn note<'a>(
    db: &Connection,
    id: &SessionId,
    at: u64,
    body: &'a Body,
) -> Result<Option<Note<'a>>> {
    match body {
        Body::ItemEnded { item, text, .. } if !text.trim().is_empty() => {
            let mut q =
                db.prepare_cached("select seq from open where session=? and kind=? and id=?")?;
            let seq: Option<i64> =
                q.query_row(params![id.0, ITEM, item.0], |r| r.get(0)).optional()?;
            let Some(seq) = seq else { return Ok(None) };
            let who = at_seq(db, id, seq)?.and_then(who);
            Ok(who.map(|(_, who)| Note::Said(item, who, at, text)))
        }
        Body::PromptTaken { item, .. } => Ok(Some(Note::Gone(item))),
        _ => Ok(None),
    }
}

/// Keeps it, in the commit that is on. An index that is damaged costs what can be found, not what is
/// said: then nothing is noted.
pub(crate) fn keep(db: &Connection, id: &SessionId, notes: &[Note<'_>]) -> Result<()> {
    if notes.is_empty() {
        return Ok(());
    }
    db.execute_batch("savepoint noted")?;
    let r = (|| {
        for n in notes {
            match n {
                Note::Said(item, who, at, text) => {
                    put(db, None, id, item, who, as_i64(*at), text)?;
                }
                Note::Gone(item) => forget(db, id, item)?,
            }
        }
        // The index is written when something is begun after it: now, and not with the commit, which
        // its failure would undo.
        Ok(db.execute_batch("savepoint written; release written; release noted")?)
    })();
    match r {
        Err(Error::Sql(e))
            if matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::ConstraintViolation)
            ) && !db.is_autocommit() =>
        {
            Ok(db.execute_batch("rollback to noted; release noted")?)
        }
        r => r,
    }
}

impl Journal {
    /// Makes the index again, from the words it is of.
    pub(crate) fn index_anew(&mut self) -> Result<()> {
        Ok(self.db.execute_batch(REBUILD)?)
    }

    /// Reads some more of what was said before there was an index. False: there is no more.
    pub fn index_more(&mut self) -> Result<bool> {
        let mut q = self.db.prepare_cached("select n, session, upto from said_left order by n")?;
        let next = q
            .query_row([], |r| Ok((r.get::<_, i64>(0)?, SessionId(r.get(1)?), r.get::<_, i64>(2)?)))
            .optional()?;
        drop(q);
        let Some((n, id, upto)) = next else { return Ok(false) };
        let mut walk = std::mem::take(&mut self.walk);
        if walk.n != n {
            walk = Walk { n, ..Walk::default() };
        }
        // What fails is begun anew: a place that is there already is passed over.
        self.commit(Durability::Stream, |j| {
            let mut q = j.db.prepare_cached(
                "select seq, at, body from event where session=? and seq>? and seq<=?
                 and delta_of is null order by seq",
            )?;
            let mut rows = q.query(params![id.0, walk.after, upto])?;
            let (mut events, mut bytes) = (0, 0);
            while events < TURN && bytes < TURN_BYTES {
                let Some(r) = rows.next()? else {
                    drop(rows);
                    j.db.execute("delete from said_left where n=?", [n])?;
                    walk = Walk::default();
                    return Ok(());
                };
                let seq: i64 = r.get(0)?;
                walk.after = seq;
                let text = r.get_ref(2)?.as_str().unwrap_or_default();
                events += 1;
                bytes += text.len();
                match decode(text) {
                    Some(Body::ItemEnded { item, text, .. }) => {
                        if let Some(who) = walk.open.remove(&item) {
                            let place = (seq & 0xffff_ffff) - (n << 32);
                            put(&j.db, Some(place), &id, &item, &who, r.get(1)?, &text)?;
                        }
                    }
                    Some(Body::PromptTaken { item, .. }) => forget(&j.db, &id, &item)?,
                    Some(b @ Body::ItemStarted { .. }) => walk.open.extend(who(b)),
                    _ => {}
                }
            }
            Ok(())
        })?;
        self.walk = walk;
        Ok(true)
    }
}

/// What is looked for: parted at spaces, but not between quotation marks. Never passed on as it was
/// written: SQLite has a language of its own for it.
fn parts(words: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut quoted = false;
    for c in words.chars() {
        let c = if c.is_control() || c == FROM || c == TO { ' ' } else { c };
        match c {
            '"' => {
                quoted = !quoted;
                all.push(String::new());
            }
            c if c.is_whitespace() && !quoted => all.push(String::new()),
            c => all.last_mut().into_iter().for_each(|w| w.push(c)),
        }
    }
    all.into_iter().map(|w| in_line(&w, usize::MAX)).filter(|w| !w.is_empty()).collect()
}

fn holds(text: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let text = text.to_lowercase();
    words.iter().all(|w| text.contains(w.as_str()))
}

/// Some of a text around the first of what was found in it, and where that is.
fn snippet(text: &str) -> (String, Vec<(u32, u32)>) {
    let first = text.find(FROM).unwrap_or(0);
    let start = text[..first].char_indices().rev().take(BEFORE).last().map_or(first, |(i, _)| i);
    let (mut out, mut n, mut marks, mut from) = (String::new(), 0u32, Vec::new(), None);
    if !text[..start].trim().is_empty() {
        out.push('…');
        n = 1;
    }
    let most = SNIPPET as u32;
    for c in text[start..].chars() {
        match c {
            FROM => from = Some(n),
            TO => marks.extend(from.take().filter(|f| *f < n).map(|f| (f, n))),
            _ if n + 1 == most => {
                out.push('…');
                break;
            }
            c => {
                out.push(c);
                n += 1;
            }
        }
    }
    marks.extend(from.filter(|f| *f < n).map(|f| (f, n)));
    (out, marks)
}

impl Reader {
    /// The sessions that are called so, and those in which it was said: at most `limit` of each.
    pub fn search(&mut self, words: &str, limit: usize) -> Result<Searched> {
        let until = Instant::now() + LONG;
        self.db.progress_handler(1000, Some(move || Instant::now() >= until))?;
        let mut found = Searched::default();
        let r = self.search_in(&parts(words), limit, until, &mut found);
        self.db.progress_handler(0, None::<fn() -> bool>)?;
        match r {
            // What was found by then is an answer.
            Err(Error::Sql(e))
                if e.sqlite_error_code() == Some(ErrorCode::OperationInterrupted) =>
            {
                found.more = true;
            }
            r => r?,
        }
        found.hits.sort_by_key(|h| (h.said.is_some(), std::cmp::Reverse(h.at)));
        found.hits.iter_mut().for_each(FoundSession::fit);
        Ok(found)
    }

    fn search_in(
        &self,
        words: &[String],
        limit: usize,
        until: Instant,
        found: &mut Searched,
    ) -> Result<()> {
        if words.is_empty() {
            return Ok(());
        }
        let mut left = self.db.prepare_cached("select exists(select 1 from said_left)")?;
        found.building = left.query_row([], |r| r.get(0))?;
        let low: Vec<_> = words.iter().map(|w| w.to_lowercase()).collect();
        self.called(&low, limit, found)?;

        // The index is of three characters and more: what is shorter narrows what the others find.
        let (long, short): (Vec<_>, Vec<_>) = low.into_iter().partition(|w| w.chars().count() > 2);
        if long.is_empty() {
            return Ok(());
        }
        let quoted: Vec<_> =
            long.iter().map(|w| format!("\"{}\"", w.replace('"', "\"\""))).collect();
        let query = quoted.join(" AND ");
        let mut q = self.db.prepare_cached(
            "select s.n, s.session, s.body from said_fts f cross join said s on s.n=f.rowid
             where said_fts match ? order by f.rowid desc",
        )?;
        let mut show = self.db.prepare_cached(
            "select t.title, t.workspace, s.at, s.agent, s.item, s.by,
               (select case when json_valid(a.setup) then a.setup->>'$.name' end
                from agent a where a.session=s.session and a.id=s.agent),
               highlight(said_fts, 0, ?, ?)
             from said_fts f join said s on s.n=f.rowid join session t on t.id=s.session
             where said_fts match ? and f.rowid=?",
        )?;
        let mut rows = q.query([&query])?;
        let (mut seen, mut looked) = (HashSet::new(), 0);
        while let Some(r) = rows.next()? {
            looked += 1;
            if looked > LOOKED || Instant::now() >= until {
                found.more = true;
                break;
            }
            let session = SessionId(r.get(1)?);
            if seen.contains(&session)
                || !short.is_empty() && !holds(r.get_ref(2)?.as_str().unwrap_or_default(), &short)
            {
                continue;
            }
            if seen.len() == limit {
                found.more = true;
                break;
            }
            let n: i64 = r.get(0)?;
            let marks = (FROM.to_string(), TO.to_string());
            let hit = show.query_row(params![marks.0, marks.1, query, n], |r| {
                let by: Option<String> = r.get(5)?;
                let name: Option<String> = r.get(6)?;
                let (snippet, marks) = snippet(r.get_ref(7)?.as_str().unwrap_or_default());
                Ok(FoundSession {
                    session: session.clone(),
                    title: r.get(0)?,
                    workspace: r.get(1)?,
                    at: as_u64(r.get(2)?),
                    said: Some(FoundSaid {
                        agent: AgentId(r.get(3)?),
                        item: ItemId(r.get(4)?),
                        by: by.unwrap_or_else(|| name.unwrap_or_else(|| "Agent".into())),
                        snippet,
                        marks,
                    }),
                })
            })?;
            found.hits.push(hit);
            seen.insert(session);
        }
        Ok(())
    }

    /// All sessions, not only as many as a client has of them.
    fn called(&self, words: &[String], limit: usize, found: &mut Searched) -> Result<()> {
        let mut q = self.db.prepare_cached(
            "select id, title, workspace, updated from session order by updated desc",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let title = r.get_ref(1)?.as_str().unwrap_or_default();
            let workspace = r.get_ref(2)?.as_str().unwrap_or_default();
            let folder = workspace.rsplit(['/', '\\']).find(|f| !f.is_empty()).unwrap_or_default();
            if !holds(&format!("{title} {folder}"), words) {
                continue;
            }
            if found.hits.len() == limit {
                found.more = true;
                break;
            }
            found.hits.push(FoundSession {
                session: SessionId(r.get(0)?),
                title: title.to_owned(),
                workspace: r.get(2)?,
                at: as_u64(r.get(3)?),
                said: None,
            });
        }
        Ok(())
    }
}
