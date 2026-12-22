//! How a person has arranged their sessions. It is no event, and moves neither a session's last
//! number nor when it was last worked in. A row is there once something was said of its session, and
//! stays: its number is how a change that came between two others is seen, and `kept` when its person
//! last had it in hand, so that no rule puts away what they have just brought back.

use axiom_proto::{Arrange, Arranged, Before, MOST_PINNED, SessionId, limits};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{Durability, Error, Journal, Result, as_i64, as_u64};

pub(crate) const TABLE: &str = "create table arranged(
       session text not null primary key references session(id) on delete cascade,
       pinned integer not null default 0, place text,
       aside integer, aside_why text, snoozed_at integer, snoozed_until integer,
       titled_by text, revision integer not null default 0,
       kept integer not null default 0) without rowid;
     create index arranged_pinned on arranged(place) where pinned;";

/// Its columns, for a query that has joined them.
pub(crate) const COLUMNS: &str =
    "coalesce(a.pinned, 0), a.place, a.aside, a.aside_why, a.snoozed_at,
    a.snoozed_until, a.titled_by";
/// Of what set a session aside.
const WHY: usize = 100;
/// A longer place is a sign that the places are to be given out anew.
const PLACE: usize = 64;

/// Reads [`COLUMNS`] that begin at `n`.
pub(crate) fn from_row(r: &Row<'_>, n: usize) -> rusqlite::Result<Arranged> {
    let time = |i: usize| r.get::<_, Option<i64>>(n + i).map(|t| t.map(as_u64));
    let mut a = Arranged {
        pinned: r.get(n)?,
        place: r.get(n + 1)?,
        aside: time(2)?,
        aside_why: r.get(n + 3)?,
        snoozed_at: time(4)?,
        snoozed_until: time(5)?,
        titled_by: r.get(n + 6)?,
    };
    if let Some(w) = &mut a.aside_why {
        limits::clip(w, WHY);
    }
    Ok(a)
}

/// `NoSession` if there is none. With the number of its last change, 0 if there was none.
fn one(db: &Connection, id: &SessionId) -> Result<(Arranged, u64)> {
    let mut q = db.prepare_cached(&format!(
        "select {COLUMNS}, coalesce(a.revision, 0) from session s
         left join arranged a on a.session=s.id where s.id=?"
    ))?;
    q.query_row([&id.0], |r| Ok((from_row(r, 0)?, r.get(7).map(as_u64)?)))
        .optional()?
        .ok_or_else(|| Error::NoSession(id.clone()))
}

fn put(db: &Connection, id: &SessionId, a: &Arranged, revision: u64, at: u64) -> Result<()> {
    db.prepare_cached(
        "insert or replace into arranged(session, pinned, place, aside, aside_why, snoozed_at,
           snoozed_until, titled_by, revision, kept) values(?,?,?,?,?,?,?,?,?,?)",
    )?
    .execute(params![
        id.0,
        a.pinned,
        a.place,
        a.aside.map(as_i64),
        a.aside_why,
        a.snoozed_at.map(as_i64),
        a.snoozed_until.map(as_i64),
        a.titled_by,
        as_i64(revision),
        as_i64(at)
    ])?;
    Ok(())
}

/// Who named a session. It goes with the title's event, and is no change of how it is arranged.
pub(crate) fn titled(db: &Connection, id: &SessionId, by: Option<&str>, at: u64) -> Result<()> {
    db.prepare_cached(
        "insert into arranged(session, titled_by, kept) values(?1, ?2, ?3)
         on conflict(session) do update set titled_by=?2, kept=max(kept, ?3)",
    )?
    .execute(params![id.0, by, as_i64(if by.is_some() { at } else { 0 })])?;
    Ok(())
}

/// The pinned, in order, without `but`.
fn pinned(db: &Connection, but: &SessionId) -> Result<Vec<(SessionId, String)>> {
    let mut q = db.prepare_cached(
        "select session, coalesce(place, '') from arranged indexed by arranged_pinned
         where pinned and session<>? order by place, session",
    )?;
    let rows = q.query_map([&but.0], |r| Ok((SessionId(r.get(0)?), r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A place behind the first `n` of the pinned. If there is no short one left, all of them have new
/// ones first, in the order they are in.
fn place(db: &Connection, id: &SessionId, n: usize) -> Result<String> {
    let mut all = pinned(db, id)?;
    let of = |all: &[(SessionId, String)]| {
        let before = n.checked_sub(1).and_then(|i| all.get(i)).map_or("", |p| &p.1);
        between(before, all.get(n).map(|p| p.1.as_str()))
    };
    if let Some(p) = of(&all).filter(|p| p.len() <= PLACE) {
        return Ok(p);
    }
    for (i, (id, place)) in all.iter_mut().enumerate() {
        // Two figures, evenly: room before the first, after the last and between any two.
        let at = (i + 1) * DIGITS.len() * DIGITS.len() / (MOST_PINNED + 2);
        *place =
            [at / DIGITS.len(), at % DIGITS.len()].map(|d| char::from(DIGITS[d])).iter().collect();
        if place.ends_with('0') {
            place.pop();
        }
        db.prepare_cached("update arranged set place=?, revision=revision+1 where session=?")?
            .execute([&*place, id.0.as_str()])?;
    }
    of(&all).ok_or_else(|| Error::Damaged("the pinned sessions have no order".into()))
}

const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// A text that sorts after `a` and before `b`; without `b`, only after `a`. None if there is none, or
/// they are no places.
fn between(a: &str, b: Option<&str>) -> Option<String> {
    if b.is_some_and(|b| b <= a) {
        return None;
    }
    let digit = |s: &str, i: usize| match s.as_bytes().get(i) {
        None => Some(0),
        Some(c) => DIGITS.iter().position(|d| d == c),
    };
    let (mut out, mut b) = (String::new(), b);
    for i in 0.. {
        let low = digit(a, i)?;
        let high = match b {
            Some(b) if i >= b.len() => return None,
            Some(b) => digit(b, i)?,
            None => DIGITS.len(),
        };
        let mid = (low + high) / 2;
        if mid > low {
            out.push(char::from(DIGITS[mid]));
            break;
        }
        out.push(char::from(DIGITS[low]));
        if low < high {
            // Below `b` from here on, whatever follows.
            b = None;
        }
    }
    Some(out)
}

impl Journal {
    /// Arranges these sessions, all or none. Says how each was before.
    pub fn arrange(&mut self, ids: &[SessionId], act: &Arrange, at: u64) -> Result<Vec<Before>> {
        // On the drive: it is what a person did.
        self.commit(Durability::Intent, |j| {
            let db = &j.db;
            if let Arrange::Restore { before } = act {
                return before.iter().map(|b| restore(db, b, at)).collect();
            }
            ids.iter().map(|id| arrange(db, id, act, None, at)).collect()
        })
    }

    /// Sets them aside, all or none, and keeps what did it.
    pub fn aside_by(&mut self, ids: &[SessionId], why: &str, at: u64) -> Result<Vec<Before>> {
        self.commit(Durability::Stream, |j| {
            let act = Arrange::Aside {};
            ids.iter().map(|id| arrange(&j.db, id, &act, Some(why), at)).collect()
        })
    }
}

fn arrange(
    db: &Connection,
    id: &SessionId,
    act: &Arrange,
    why: Option<&str>,
    at: u64,
) -> Result<Before> {
    let (was, revision) = one(db, id)?;
    let mut now = was.clone();
    let back = |a: &mut Arranged| {
        (a.aside, a.aside_why, a.snoozed_at, a.snoozed_until) = (None, None, None, None);
    };
    match act {
        Arrange::Pin {} => {
            if !was.pinned {
                let n = pinned(db, id)?.len();
                if n >= MOST_PINNED {
                    return Err(Error::Refused(format!(
                        "{MOST_PINNED} sessions are pinned already"
                    )));
                }
                (now.pinned, now.place) = (true, Some(place(db, id, n)?));
            }
            back(&mut now);
        }
        Arrange::Unpin {} => (now.pinned, now.place) = (false, None),
        Arrange::Place { after } => {
            let all = pinned(db, id)?;
            let n = match after {
                None => Some(0),
                Some(a) => all.iter().position(|p| p.0 == *a).map(|i| i + 1),
            };
            let Some(n) = n.filter(|_| was.pinned) else {
                return Err(Error::Refused("only a pinned session has a place of its own".into()));
            };
            now.place = Some(place(db, id, n)?);
        }
        Arrange::Aside {} => {
            back(&mut now);
            (now.aside, now.aside_why) = (Some(was.aside.unwrap_or(at)), why.map(Into::into));
        }
        Arrange::Snooze { until } => {
            back(&mut now);
            (now.snoozed_at, now.snoozed_until) = (Some(at), *until);
        }
        Arrange::Back {} | Arrange::Wake {} => back(&mut now),
        Arrange::Restore { .. } => {}
    }
    // The same again is no change that somebody else would have to know of.
    let revision = if now == was { revision } else { revision + 1 };
    if now != was {
        put(db, id, &now, revision, at)?;
    }
    Ok(Before { session: id.clone(), revision, was })
}

fn restore(db: &Connection, b: &Before, at: u64) -> Result<Before> {
    let (was, revision) = one(db, &b.session)?;
    if revision != b.revision {
        return Err(Error::Refused("it has been arranged otherwise since".into()));
    }
    if b.was.pinned && !was.pinned && pinned(db, &b.session)?.len() >= MOST_PINNED {
        return Err(Error::Refused(format!("{MOST_PINNED} sessions are pinned already")));
    }
    // What it is called is not undone with where it was.
    let now = Arranged { titled_by: was.titled_by.clone(), ..b.was.clone() };
    put(db, &b.session, &now, revision + 1, at)?;
    Ok(Before { session: b.session.clone(), revision: revision + 1, was })
}

/// What is out of sight now: set aside or snoozed.
pub(crate) fn away(db: &Connection) -> Result<Vec<(SessionId, Arranged)>> {
    let mut q = db.prepare_cached(&format!(
        "select {COLUMNS}, a.session from arranged a
         where a.aside is not null or a.snoozed_at is not null"
    ))?;
    let rows = q.query_map([], |r| Ok((SessionId(r.get(7)?), from_row(r, 0)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Sessions nobody has worked in or had in hand since then, the oldest first: not one that is pinned
/// or away already, and none in which something runs, asks, waits to be heard or was not seen.
pub(crate) fn old(db: &Connection, since: u64) -> Result<Vec<SessionId>> {
    let mut q = db.prepare_cached(
        "select s.id from session s left join arranged a on a.session=s.id
         where s.updated<?1 and coalesce(a.kept, 0)<?1 and not coalesce(a.pinned, 0)
           and a.aside is null and a.snoozed_at is null
           and not exists(select 1 from open where session=s.id)
           and not exists(select 1 from unseen where session=s.id)
           and not exists(select 1 from pending where session=s.id)
           and not exists(select 1 from owed where session=s.id)
         order by s.updated, s.id",
    )?;
    let rows = q.query_map([as_i64(since)], |r| r.get(0).map(SessionId))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_between_two_is_always_found() {
        for (a, b) in [("", None), ("i", None), ("z", None), ("zz", None), ("", Some("1"))] {
            let p = between(a, b).unwrap();
            assert!(p.as_str() > a && b.is_none_or(|b| p.as_str() < b), "{a:?} {p:?} {b:?}");
        }
        assert_eq!(between("b", Some("a")), None);
        assert_eq!(between("a", Some("a")), None);
        assert_eq!(between("a", Some("a0")), None, "nothing is between these");
        assert_eq!(between("Ä", None), None);
        // Always at the same place: it becomes longer, and stays in order.
        let (mut low, mut high) = (String::new(), None::<String>);
        for i in 0..400 {
            let p = between(&low, high.as_deref()).unwrap();
            assert!(p > low && high.as_ref().is_none_or(|h| p < *h), "{low:?} {p:?} {high:?}");
            assert!(!p.ends_with('0'));
            if i % 3 == 0 { low = p } else { high = Some(p) }
        }
    }
}
