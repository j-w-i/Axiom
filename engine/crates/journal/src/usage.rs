//! What was used and what it cost, to be added up (decision 0037). It is made from the events, in
//! the savepoint of each, and can be made from them again. The figures stay when their session goes:
//! they say nothing of what was said.
//!
//! What a program tells is mostly a running total of its session. What counts is by how much it has
//! risen; one that has fallen began anew.

use axiom_proto::{
    AgentId, Body, Cost, Covers, Event, ModelTotal, Provenance, RunId, SessionId, USAGE_COSTS,
    USAGE_ROWS, Usage, UsageBy, UsageCost, UsageRow, UsageSum, UsedOn,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{RUN, Result, as_i64, as_u64, decode};

/// `usage`: what was added. `usage_run`: every run, and whether anybody said what it took and cost.
/// `usage_total`: how a running total stood last. `usage_brought`: what of a session was said
/// elsewhere.
pub(crate) const TABLES: &str = "create table usage(
       n integer primary key, session text references session(id) on delete set null,
       agent text not null, at integer not null,
       harness text, lane text not null, connection text, model text,
       input integer, cache_read integer, cache_write integer, output integer, reasoning integer,
       provenance integer not null, cost real, currency text, cost_provenance text);
     create index usage_at on usage(at);
     create index usage_session on usage(session);
     create table usage_run(
       n integer primary key, session text references session(id) on delete set null,
       run text not null, agent text not null, at integer not null,
       harness text, connection text, model text,
       tokens integer not null default 0, cost integer not null default 0);
     create index usage_run_at on usage_run(at);
     create unique index usage_run_session on usage_run(session, run);
     create table usage_total(
       session text not null references session(id) on delete cascade,
       agent text not null, model text not null,
       input integer, cache_read integer, cache_write integer, output integer, reasoning integer,
       cost real, connection text,
       primary key(session, agent, model)) without rowid;
     create table usage_brought(
       session text not null primary key references session(id) on delete cascade,
       until integer not null) without rowid;";

/// More than anything takes at once. What a program says is not believed beyond it, so that no sum
/// runs over.
const MOST: i64 = 1 << 40;
const MOST_COST: f64 = 1e9;
/// Less than this a cost has not fallen: it was only added up in another order.
const NEAR: f64 = 1e-9;
/// This harness counts what came from the cache among what was read; the others beside it.
const COUNTS_CACHED: &str = "codex";

const DAY: i64 = 86_400_000;
/// No place on earth is further from UTC.
const OFFSET: i32 = 24 * 60;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Figures {
    /// Read, from the cache, into the cache, written, thought.
    tokens: [Option<i64>; 5],
    cost: Option<f64>,
}

impl Figures {
    fn of(u: &Usage, cost: Option<&Cost>) -> Self {
        let n = |v: Option<u64>| v.map(as_i64);
        let [read, wrote] = [n(u.cache_read), n(u.cache_write)];
        // Where only the whole prompt is told.
        let input = n(u.input).or_else(|| {
            let cached = read.unwrap_or(0).saturating_add(wrote.unwrap_or(0));
            n(u.prompt).map(|p| p.saturating_sub(cached).max(0))
        });
        Self {
            tokens: [input, read, wrote, n(u.output), n(u.reasoning)],
            cost: cost.map(|c| c.amount).filter(|a| a.is_finite() && *a >= 0.0),
        }
    }
    /// How much more this is than what was told before, and what is to be remembered of it.
    fn since(self, last: Self) -> (Self, Self) {
        let mut pairs = self.tokens.iter().zip(&last.tokens);
        let fell = pairs.any(|(n, l)| n.zip(*l).is_some_and(|(n, l)| n < l))
            || self.cost.zip(last.cost).is_some_and(|(n, l)| n < l - NEAR);
        let last = if fell { Self::default() } else { last };
        let (mut more, mut now) = (self, self);
        for ((more, now), last) in more.tokens.iter_mut().zip(&mut now.tokens).zip(last.tokens) {
            *more = more.map(|n| n - last.unwrap_or(0));
            *now = now.or(last);
        }
        more.cost = self.cost.map(|c| (c - last.cost.unwrap_or(0.0)).max(0.0));
        now.cost = self.cost.or(last.cost);
        (more, now)
    }
    fn told(&self) -> bool {
        self.tokens.iter().any(Option::is_some)
    }
    fn nothing(&self) -> bool {
        self.tokens.iter().all(|n| n.unwrap_or(0) == 0) && self.cost.unwrap_or(0.0) == 0.0
    }
}

/// Keeps what an event says of what was used.
pub(crate) fn note(db: &Connection, id: &SessionId, e: &Event) -> Result<()> {
    match &e.body {
        // What was said elsewhere was used elsewhere.
        Body::SessionBrought(b) => {
            db.prepare_cached("insert or replace into usage_brought(session, until) values(?,?)")?
                .execute(params![id.0, as_i64(b.until)])?;
            db.prepare_cached("delete from usage_run where session=?")?.execute([&id.0])?;
        }
        Body::RunStarted { run, agent, .. } => {
            if brought(db, id)?.is_none_or(|until| e.seq > until) {
                db.prepare_cached(
                    "insert or ignore into usage_run(session, run, agent, at) values(?,?,?,?)",
                )?
                .execute(params![id.0, run.0, agent.0, as_i64(e.at)])?;
            }
        }
        Body::Usage { agent, usage, provenance, of, run, on, cost, totals, .. } => {
            let on = on.as_deref().cloned().unwrap_or_default();
            let to = To { db, id, agent, at: e.at, on: &on, provenance: *provenance };
            to.used(usage, *of, run.as_ref(), cost.as_deref(), totals)?;
        }
        _ => {}
    }
    Ok(())
}

fn brought(db: &Connection, id: &SessionId) -> Result<Option<u64>> {
    let mut q = db.prepare_cached("select until from usage_brought where session=?")?;
    Ok(q.query_row([&id.0], |r| r.get(0).map(as_u64)).optional()?)
}

/// What one event's figures are of.
struct To<'a> {
    db: &'a Connection,
    id: &'a SessionId,
    agent: &'a AgentId,
    at: u64,
    on: &'a UsedOn,
    provenance: Provenance,
}

impl To<'_> {
    fn used(
        &self,
        usage: &Usage,
        of: Covers,
        run: Option<&RunId>,
        cost: Option<&Cost>,
        totals: &[ModelTotal],
    ) -> Result<()> {
        // A session that began elsewhere: its first total has what was used there. What this turn
        // took is known, and what it cost is not.
        let first = brought(self.db, self.id)?.is_some() && !self.counted()?;
        // On another account its program began anew, whatever it says now.
        self.db
            .prepare_cached(
                "delete from usage_total where session=? and agent=? and connection is not ?",
            )?
            .execute(params![self.id.0, self.agent.0, self.on.connection])?;
        let adds = |c: Covers| matches!(c, Covers::Answer | Covers::Turn);
        let whole;
        let totals = match totals {
            [] if of == Covers::Session => {
                whole = [ModelTotal { model: None, usage: usage.clone(), cost: None }];
                &whole[..]
            }
            t => t,
        };
        let mut all: Vec<(Option<&str>, Figures, Option<&Cost>)> = Vec::new();
        for t in totals {
            let now = Figures::of(&t.usage, t.cost.as_ref());
            let more = self.risen(t.model.as_deref().unwrap_or(""), now)?;
            all.push((t.model.as_deref(), more, t.cost.as_ref()));
        }
        // How much of the context is in use, or what `usage` covers if that is not said, adds up to
        // nothing.
        if totals.is_empty() && adds(of) {
            all.push((None, Figures::of(usage, None), None));
        }
        let by_model = totals.iter().any(|t| t.cost.is_some());
        if let Some(c) = cost {
            let mut more = Figures::of(&Usage::default(), cost);
            if c.of == Covers::Session {
                // Under a name of its own: codex's tokens are under none.
                more = self.risen("\u{0}cost", more)?;
            }
            if !by_model && (adds(c.of) || c.of == Covers::Session) {
                all.push((None, more, cost));
            }
        }
        if first && !totals.is_empty() {
            all.clear();
            if adds(of) {
                all.push((None, Figures::of(usage, None), None));
            }
        } else if first {
            all.retain(|(.., c)| c.is_none_or(|c| c.of != Covers::Session));
        }
        for (model, more, cost) in &all {
            self.put(*model, *more, *cost)?;
        }
        if let Some(run) = run {
            let tokens = all.iter().any(|(_, f, _)| f.told());
            let cost = all.iter().any(|(_, f, _)| f.cost.is_some());
            self.db
                .prepare_cached(
                    "update usage_run set harness=?, connection=?, model=?,
                       tokens=max(tokens, ?), cost=max(cost, ?) where session=? and run=?",
                )?
                .execute(params![
                    some(&self.on.harness),
                    self.on.connection,
                    self.model(),
                    tokens,
                    cost,
                    self.id.0,
                    run.0
                ])?;
        }
        Ok(())
    }

    fn model(&self) -> Option<&str> {
        self.on.answered.as_deref().or(self.on.model.as_deref())
    }

    /// Whether this agent has told a total before.
    fn counted(&self) -> Result<bool> {
        let mut q = self
            .db
            .prepare_cached("select 1 from usage_total where session=? and agent=? limit 1")?;
        Ok(q.exists(params![self.id.0, self.agent.0])?)
    }

    /// By how much a running total has risen.
    fn risen(&self, model: &str, now: Figures) -> Result<Figures> {
        let last = self
            .db
            .prepare_cached(
                "select input, cache_read, cache_write, output, reasoning, cost from usage_total
                 where session=? and agent=? and model=?",
            )?
            .query_row(params![self.id.0, self.agent.0, model], |r| {
                let n = |i| r.get(i);
                Ok(Figures { tokens: [n(0)?, n(1)?, n(2)?, n(3)?, n(4)?], cost: r.get(5)? })
            })
            .optional()?
            .unwrap_or_default();
        let (more, now) = now.since(last);
        let [a, b, c, d, e] = now.tokens;
        self.db
            .prepare_cached("insert or replace into usage_total values(?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
            self.id.0,
            self.agent.0,
            model,
            a,
            b,
            c,
            d,
            e,
            now.cost,
            self.on.connection
        ])?;
        Ok(more)
    }

    fn put(&self, model: Option<&str>, more: Figures, cost: Option<&Cost>) -> Result<()> {
        if more.nothing() {
            return Ok(());
        }
        let [mut input, read, wrote, out, thought] = more.tokens;
        if self.on.harness == COUNTS_CACHED {
            input = input.map(|n| (n - read.unwrap_or(0)).max(0));
        }
        let n = |v: Option<i64>| v.map(|v| v.min(MOST));
        let paid = cost.zip(more.cost);
        self.db
            .prepare_cached(
                "insert into usage(session, agent, at, harness, lane, connection, model, input,
                   cache_read, cache_write, output, reasoning, provenance, cost, currency,
                   cost_provenance) values(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            )?
            .execute(params![
                self.id.0,
                self.agent.0,
                as_i64(self.at),
                some(&self.on.harness),
                word(self.on.lane),
                self.on.connection,
                model.or(self.model()),
                n(input),
                n(read),
                n(wrote),
                n(out),
                n(thought),
                certain(self.provenance),
                paid.map(|(_, a)| a.min(MOST_COST)),
                paid.map(|(c, _)| &c.currency),
                paid.map(|(c, _)| word(c.provenance)),
            ])?;
        Ok(())
    }
}

/// The more, the less certain.
fn certain(p: Provenance) -> i64 {
    match p {
        Provenance::Reported => 0,
        Provenance::Measured => 1,
        Provenance::Estimated => 2,
        Provenance::Unknown => 3,
    }
}
fn from_certain(n: i64) -> Provenance {
    match n {
        0 => Provenance::Reported,
        1 => Provenance::Measured,
        2 => Provenance::Estimated,
        _ => Provenance::Unknown,
    }
}

fn some(s: &str) -> Option<&str> {
    Some(s).filter(|s| !s.is_empty())
}
/// As it is on the wire.
fn word(v: impl Serialize) -> String {
    match serde_json::to_value(v) {
        Ok(Value::String(s)) => s,
        _ => "unknown".into(),
    }
}
fn from_word<T: DeserializeOwned>(s: String) -> Option<T> {
    serde_json::from_value(Value::String(s)).ok()
}

/// The events that say something of it.
const SAYING: &str = r#"select session, seq, at, body from event where delta_of is null and
     (body glob '{"type":"usage"*' or body glob '{"type":"run.started"*'
      or body glob '{"type":"session.brought"*') order by session, seq"#;

/// Whether a journal of before can be read as far as the figures are made from it. One that is
/// damaged there opens without them: what can be read of it is worth more than they are.
pub(crate) fn readable(db: &Connection, schema: i64) -> bool {
    let all = || -> Result<()> {
        let mut q = db.prepare(SAYING)?;
        let mut rows = q.query([])?;
        while rows.next()?.is_some() {}
        Ok(())
    };
    // What passes is said by whoever fills it.
    schema == 0 || all().map_or_else(|e| e.transient(), |()| true)
}

/// All of it again, from the events.
pub(crate) fn fill(tx: &Transaction<'_>) -> Result<()> {
    let mut q = tx.prepare(SAYING)?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        // A damaged one says nothing here; reading it later is what reports it.
        if let Some(body) = decode(r.get_ref(3)?.as_str().unwrap_or_default()) {
            let e = Event { seq: as_u64(r.get(1)?), at: as_u64(r.get(2)?), body };
            note(tx, &SessionId(r.get(0)?), &e)?;
        }
    }
    Ok(())
}

/// What was used from `from` on and before `to`, milliseconds; `offset`: minutes from UTC to where
/// its person is, for whom a day begins at midnight.
pub(crate) fn sum(
    db: &Connection,
    from: u64,
    to: u64,
    by: UsageBy,
    offset: i32,
) -> Result<UsageSum> {
    let (from, to) = (as_i64(from), as_i64(to));
    let offset = i64::from(offset.clamp(-OFFSET, OFFSET)) * 60_000;
    let key = match by {
        UsageBy::Day => format!("(at + {offset}) / {DAY}, null"),
        UsageBy::Model => "model, null".into(),
        UsageBy::Account => "connection, harness".into(),
        UsageBy::Session => "session, null".into(),
    };
    // One look at it: nothing is added between the two.
    let tx = db.unchecked_transaction()?;
    let mut all = Groups::default();
    {
        // The greatest costs first, should there be too many kinds.
        let mut q = tx.prepare_cached(&format!(
            "select {key}, sum(input), sum(cache_read), sum(cache_write), sum(output),
               sum(reasoning), max(case when input is null and cache_read is null and
                 cache_write is null and output is null and reasoning is null then null
                 else provenance end), sum(cost), currency, lane, cost_provenance
             from usage where at>=? and at<? group by 1, 2, 10, 11, 12 order by 9 desc"
        ))?;
        let mut rows = q.query([from, to])?;
        while let Some(r) = rows.next()? {
            let n = |i: usize| r.get::<_, Option<i64>>(i).map(|n| n.map(as_u64));
            let (tokens, sure) = ([n(2)?, n(3)?, n(4)?, n(5)?, n(6)?], r.get(7)?);
            let cost = match r.get::<_, Option<f64>>(8)? {
                Some(amount) => Some(UsageCost {
                    amount,
                    currency: r.get(9)?,
                    lane: from_word(r.get(10)?).unwrap_or_default(),
                    provenance: from_word(r.get(11)?).unwrap_or(Provenance::Unknown),
                }),
                None => None,
            };
            all.each(r, |row| {
                tokens_to(row, tokens, sure);
                if let Some(c) = &cost {
                    cost_to(row, c);
                }
            })?;
        }
        // Of what still runs, more may be said.
        let mut q = tx.prepare_cached(&format!(
            "select {key}, count(*), sum(not tokens), sum(not cost) from usage_run u
             where at>=? and at<? and not exists(
               select 1 from open o where o.session=u.session and o.kind={RUN} and o.id=u.run)
             group by 1, 2"
        ))?;
        let mut rows = q.query([from, to])?;
        while let Some(r) = rows.next()? {
            let n = |i: usize| r.get(i).map(as_u64);
            let (runs, untold, unpriced) = (n(2)?, n(3)?, n(4)?);
            all.each(r, |row| {
                row.runs += runs;
                row.untold += untold;
                row.unpriced += unpriced;
            })?;
        }
    }
    let Groups { all, rows } = all;
    let mut rows: Vec<UsageRow> = rows.into_values().collect();
    if by == UsageBy::Day {
        // The last ones, should there be too many.
        rows.reverse();
    } else {
        rows.sort_by_key(|r| std::cmp::Reverse((tokens(r), r.runs)));
    }
    let more = rows.len().saturating_sub(USAGE_ROWS) as u64;
    rows.truncate(USAGE_ROWS);
    if by == UsageBy::Day {
        rows.reverse();
        let mut q = tx.prepare_cached("select date(? * 86400, 'unixepoch')")?;
        for r in &mut rows {
            let day: Option<i64> = r.key.as_deref().and_then(|k| k.parse().ok());
            r.key = q.query_row([day], |r| r.get(0))?;
        }
    }
    if by == UsageBy::Session {
        let mut q = tx.prepare_cached("select title from session where id=?")?;
        for r in &mut rows {
            r.name = q.query_row([&r.key], |r| r.get(0)).optional()?;
        }
    }
    Ok(UsageSum { all, rows, more })
}

/// All but what was thought, which is part of what was written.
fn tokens(r: &UsageRow) -> u64 {
    [r.input, r.cache_read, r.cache_write, r.output].into_iter().flatten().sum()
}

#[derive(Default)]
struct Groups {
    all: UsageRow,
    /// By their keys; a day by its number, all of which are as long.
    rows: std::collections::BTreeMap<(Option<String>, Option<String>), UsageRow>,
}

impl Groups {
    /// Adds to the row that `r` is of, and to all.
    fn each(&mut self, r: &Row<'_>, f: impl Fn(&mut UsageRow)) -> Result<()> {
        use rusqlite::types::ValueRef;
        let key = match r.get_ref(0)? {
            ValueRef::Integer(n) => Some(format!("{n:08}")),
            ValueRef::Text(_) => Some(r.get(0)?),
            _ => None,
        };
        let harness: Option<String> = r.get(1)?;
        let row = self.rows.entry((key.clone(), harness.clone())).or_default();
        (row.key, row.harness) = (key, harness);
        f(row);
        f(&mut self.all);
        Ok(())
    }
}

fn tokens_to(row: &mut UsageRow, n: [Option<u64>; 5], sure: Option<i64>) {
    let all = [
        &mut row.input,
        &mut row.cache_read,
        &mut row.cache_write,
        &mut row.output,
        &mut row.reasoning,
    ];
    for (to, n) in all.into_iter().zip(n) {
        if let Some(n) = n {
            *to = Some(to.unwrap_or(0).saturating_add(n));
        }
    }
    if let Some(s) = sure {
        row.provenance = Some(from_certain(s.max(row.provenance.map_or(0, certain))));
    }
}

fn cost_to(row: &mut UsageRow, c: &UsageCost) {
    let same = |o: &&mut UsageCost| {
        (&o.currency, o.lane, o.provenance) == (&c.currency, c.lane, c.provenance)
    };
    let full = row.costs.len() >= USAGE_COSTS;
    match row.costs.iter_mut().find(same) {
        Some(o) => o.amount += c.amount,
        None if full => {}
        None => row.costs.push(c.clone()),
    }
}
