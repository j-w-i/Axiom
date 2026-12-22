//! Schedules (decision 0027): what a person wants begun at a time. Kept in Axiom's own folder, said
//! only by a client with the token. Each time it comes it is a session of its own, asked about as if
//! its person had begun it that moment; nothing is allowed ahead.

use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_proto::{
    AgentId, Call, Came, ErrorCode, Outcome, Schedule, ScheduleInfo, SessionId, Turn, When,
    WireError, limits, now_ms,
};
use jiff::{
    Timestamp, ToSpan,
    civil::Date,
    tz::{AmbiguousOffset, TimeZone},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};

use crate::{
    connections::{bad, internal},
    folders::{identity, plain},
    log,
    paths::private_file,
};

pub const MOST: usize = 32;
/// The last times of one that are kept.
pub const PAST: usize = 10;
/// Later than this it is not started any more.
pub const LATE: Duration = Duration::from_secs(6 * 3600);
/// Minutes between two of one that comes every so many.
const OFTEN: u32 = 15;
const SELDOM: u32 = 30 * 24 * 60;
const NAME: usize = 100;
/// As encoded in JSON: all of them are one answer.
const TEXT: usize = 64 * 1024;
/// Of what went wrong.
const WORDS: usize = 500;
/// Failures in a row that turn it off.
const FAILURES: u8 = 3;
const MINUTE: u64 = 60 * 1000;
/// Minutes.
const OF_DAY: u16 = 24 * 60;
const DAY: u64 = 24 * 60 * MINUTE;
/// How far back times that went by are counted.
const COUNTED: u64 = 366 * DAY;

/// What time it is, and where.
pub trait Clock: Send + Sync {
    /// Milliseconds since 1970.
    fn now(&self) -> u64;
    /// Asked for each time: the computer may be somewhere else by now.
    fn zone(&self) -> TimeZone;
}

pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> u64 {
        now_ms()
    }
    fn zone(&self) -> TimeZone {
        TimeZone::system()
    }
}

/// When it is `minute` of `day`: the first time if that comes twice, and the first minute there is
/// after it if it does not come.
fn moment(zone: &TimeZone, day: Date, minute: u16) -> Option<u64> {
    if minute >= OF_DAY {
        return None;
    }
    let (h, m) = (i8::try_from(minute / 60).ok()?, i8::try_from(minute % 60).ok()?);
    let a = zone.to_ambiguous_timestamp(day.at(h, m, 0, 0));
    let gap = matches!(a.offset(), AmbiguousOffset::Gap { .. });
    let mut t = a.compatible().ok()?;
    if gap && let Some(x) = zone.preceding(t.checked_add(1.second()).ok()?).next() {
        t = x.timestamp();
    }
    u64::try_from(t.as_millisecond()).ok()
}

fn day_of(zone: &TimeZone, at: u64) -> Option<Date> {
    let t = Timestamp::from_millisecond(i64::try_from(at).ok()?).ok()?;
    Some(zone.to_datetime(t).date())
}

/// The first time it comes after `after`.
fn next(when: &When, zone: &TimeZone, anchor: u64, after: u64) -> Option<u64> {
    match when {
        When::Once { day, minute } => {
            moment(zone, day.parse().ok()?, *minute).filter(|t| *t > after)
        }
        When::Daily { minute, days } => {
            let mut day = day_of(zone, after)?.yesterday().ok()?;
            // A week, and a day at each end.
            for _ in 0..10 {
                let on = days.is_empty()
                    || days
                        .iter()
                        .any(|d| i8::try_from(*d) == Ok(day.weekday().to_monday_one_offset()));
                if on && let Some(t) = moment(zone, day, *minute).filter(|t| *t > after) {
                    return Some(t);
                }
                day = day.tomorrow().ok()?;
            }
            None
        }
        When::Every { minutes } => {
            let step = u64::from(*minutes).max(1) * MINUTE;
            let gone = after.saturating_sub(anchor) / step;
            anchor.checked_add((gone + 1).checked_mul(step)?)
        }
        When::Unknown => None,
    }
}

/// The last time it came after `after` and until `now`, and how many times it did before that.
fn last(when: &When, zone: &TimeZone, anchor: u64, after: u64, now: u64) -> Option<(u64, u32)> {
    let from = match when {
        When::Once { .. } => after,
        _ => after.max(now.saturating_sub(COUNTED)),
    };
    let mut at = next(when, zone, anchor, from)?;
    if at > now {
        return None;
    }
    if let When::Every { minutes } = when {
        let step = u64::from(*minutes).max(1) * MINUTE;
        let n = (now - at) / step;
        return Some((at + n * step, u32::try_from(n).unwrap_or(u32::MAX)));
    }
    let mut n = 0;
    while let Some(t) = next(when, zone, anchor, at).filter(|t| *t <= now) {
        at = t;
        n += 1;
    }
    Some((at, n))
}

fn checked(when: &mut When) -> Result<(), WireError> {
    let of_day = |m: u16| match m {
        0..OF_DAY => Ok(()),
        _ => Err(bad("a minute of the day is 0 to 1439")),
    };
    match when {
        When::Once { day, minute } => {
            of_day(*minute)?;
            let d: Date = day.parse().map_err(|_| bad("a day is written as 2026-12-24"))?;
            *day = d.to_string();
            Ok(())
        }
        When::Daily { minute, days } => {
            of_day(*minute)?;
            days.sort_unstable();
            days.dedup();
            if days.iter().any(|d| !(1..=7).contains(d)) {
                return Err(bad("a day of the week is 1, Monday, to 7, Sunday"));
            }
            if days.len() == 7 {
                days.clear();
            }
            Ok(())
        }
        When::Every { minutes } if (OFTEN..=SELDOM).contains(minutes) => Ok(()),
        When::Every { .. } => {
            Err(bad(format!("between two starts are {OFTEN} minutes at least and 30 days at most")))
        }
        When::Unknown => Err(bad("this host does not know when that is")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// Its `next` is not kept: it depends on where the computer is.
    #[serde(flatten)]
    info: ScheduleInfo,
    /// What the system said the folder is when it was set.
    dev: u64,
    ino: u64,
    /// All its times until then have been dealt with.
    after: u64,
    /// What `every` is counted from.
    anchor: u64,
    #[serde(default)]
    failed: u8,
}
impl Kept {
    fn at_work(&self) -> bool {
        self.info.past.iter().any(open)
    }

    fn turned(&mut self, t: Turn) {
        let past = &mut self.info.past;
        match past.first_mut() {
            // One line for a night of them, and what is at work stays in sight.
            Some(l) if l.came == Came::Skipped && t.came == Came::Skipped => {
                *l = Turn { before: l.before.saturating_add(t.before).saturating_add(1), ..t };
            }
            _ => past.insert(0, t),
        }
        // What is at work is not among those that go: it would be started again beside itself.
        while past.len() > PAST {
            past.remove(past.iter().rposition(|t| !open(t)).unwrap_or(PAST));
        }
    }

    /// What comes after this is to be dealt with. One for a single time is off once that has come,
    /// so while it is on it has not, also if it is earlier now than it was when it was set: the
    /// computer went east.
    fn since(&self) -> u64 {
        match self.info.what.when {
            When::Once { .. } => 0,
            _ => self.after,
        }
    }

    /// From now on.
    fn anew(&mut self, now: u64) {
        (self.info.on, self.info.stopped) = (true, None);
        (self.after, self.anchor, self.failed) = (now, now, 0);
    }

    fn stop(&mut self, why: String) {
        if self.info.on {
            (self.info.on, self.info.stopped) = (false, Some(why));
        }
    }

    fn went_wrong(&mut self) {
        self.failed = self.failed.saturating_add(1);
        if self.failed >= FAILURES {
            self.stop(format!("It failed {FAILURES} times in a row."));
        }
    }
}

/// Whether what it started is at work, or waits.
fn open(t: &Turn) -> bool {
    t.came == Came::Started && t.outcome.is_none()
}

/// One that is to be started now, and has been written down as such.
#[derive(Debug)]
pub struct Due {
    id: String,
    at: u64,
    what: Schedule,
    is: (u64, u64),
}

pub struct Schedules {
    file: PathBuf,
    clock: Arc<dyn Clock>,
    all: Mutex<Vec<Kept>>,
    /// Whether any is on.
    on: watch::Sender<bool>,
    changed: Notify,
}

impl Schedules {
    /// As they were kept. A file that cannot be read is an error: nothing is written over it.
    pub fn open(file: &Path, clock: Arc<dyn Clock>) -> io::Result<Self> {
        let mut all: Vec<Kept> = match std::fs::read_to_string(file) {
            Ok(t) => serde_json::from_str(&t)
                .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        // What was at work ended with the host that ran it.
        for t in all.iter_mut().flat_map(|k| &mut k.info.past) {
            if open(t) {
                t.outcome = Some(Outcome::Interrupted);
            }
        }
        let on = watch::Sender::new(all.iter().any(|k| k.info.on));
        Ok(Self { file: file.into(), clock, all: Mutex::new(all), on, changed: Notify::new() })
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Kept>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Told when the first is turned on, or the last off.
    pub fn on(&self) -> watch::Receiver<bool> {
        self.on.subscribe()
    }

    /// Nothing is changed that is not on the drive.
    fn change<T>(
        &self,
        f: impl FnOnce(&mut Vec<Kept>) -> Result<T, WireError>,
    ) -> Result<T, WireError> {
        let mut all = self.lock();
        let mut then = all.clone();
        let r = f(&mut then)?;
        self.write(&then)?;
        *all = then;
        self.told(all);
        Ok(r)
    }

    fn write(&self, all: &[Kept]) -> Result<(), WireError> {
        let text = serde_json::to_string_pretty(all).map_err(internal)?;
        private_file(&self.file, &text).map_err(internal)
    }

    fn told(&self, all: MutexGuard<'_, Vec<Kept>>) {
        let on = all.iter().any(|k| k.info.on);
        drop(all);
        self.on.send_if_modified(|was| std::mem::replace(was, on) != on);
        self.changed.notify_one();
    }

    fn one<'a>(all: &'a mut [Kept], id: &str) -> Result<&'a mut Kept, WireError> {
        let none = || WireError::new(ErrorCode::NotFound, "no such schedule");
        all.iter_mut().find(|k| k.info.id == id).ok_or_else(none)
    }

    fn shown(&self, k: &Kept, zone: &TimeZone) -> ScheduleInfo {
        let at = || next(&k.info.what.when, zone, k.anchor, k.since());
        ScheduleInfo { next: if k.info.on { at() } else { None }, ..k.info.clone() }
    }

    pub fn list(&self) -> Vec<ScheduleInfo> {
        let zone = self.clock.zone();
        self.lock().iter().map(|k| self.shown(k, &zone)).collect()
    }

    /// All of it said anew. `what` has been checked as an agent is.
    pub fn set(
        &self,
        id: Option<String>,
        mut what: Schedule,
        on: bool,
    ) -> Result<ScheduleInfo, WireError> {
        plain(&what.name, NAME, "a schedule's name")?;
        what.name = what.name.trim().to_owned();
        if what.text.trim().is_empty() || limits::text_len(&what.text) > TEXT {
            return Err(bad("what is said has between 1 byte and 64 KiB"));
        }
        checked(&mut what.when)?;
        let (dev, ino) = identity(Path::new(&what.workspace))
            .map_err(|e| bad(format!("{}: {e}", what.workspace)))?;
        let (now, zone) = (self.clock.now(), self.clock.zone());
        if on && next(&what.when, &zone, now, now).is_none() {
            return Err(bad("that time has passed"));
        }
        self.change(|all| {
            let k = match &id {
                Some(id) => Self::one(all, id)?,
                None => {
                    if all.len() >= MOST {
                        return Err(bad(format!("at most {MOST} schedules are kept")));
                    }
                    let mut b = [0u8; 4];
                    axiom_proto::random(&mut b).map_err(internal)?;
                    let id = format!("k_{:011x}{:08x}", now_ms(), u32::from_le_bytes(b));
                    let info = ScheduleInfo {
                        id,
                        what: what.clone(),
                        on,
                        stopped: None,
                        next: None,
                        past: Vec::new(),
                    };
                    all.push(Kept { info, dev, ino, after: now, anchor: now, failed: 0 });
                    all.last_mut().ok_or_else(|| internal("it is not there"))?
                }
            };
            k.info.what = what;
            (k.dev, k.ino) = (dev, ino);
            k.anew(now);
            k.info.on = on;
            Ok(self.shown(k, &zone))
        })
    }

    pub fn turn(&self, id: &str, on: bool) -> Result<ScheduleInfo, WireError> {
        let (now, zone) = (self.clock.now(), self.clock.zone());
        self.change(|all| {
            let k = Self::one(all, id)?;
            if !on {
                k.info.on = false;
            } else if !k.info.on {
                // Its person says so again: whatever is there now is what they mean only if it is
                // what was there.
                if !identity(Path::new(&k.info.what.workspace)).is_ok_and(|i| i == (k.dev, k.ino)) {
                    return Err(bad(format!("{MOVED} Edit it to say which folder it is for.")));
                }
                if next(&k.info.what.when, &zone, now, now).is_none() {
                    return Err(bad("that time has passed"));
                }
                k.anew(now);
            }
            Ok(self.shown(k, &zone))
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), WireError> {
        self.change(|all| {
            Self::one(all, id)?;
            all.retain(|k| k.info.id != id);
            Ok(())
        })
    }

    /// Its person wants it started now.
    pub fn now(&self, id: &str) -> Result<Due, WireError> {
        let now = self.clock.now();
        self.change(|all| {
            let k = Self::one(all, id)?;
            if k.at_work() {
                let words = "what it started before is still at work, or waits for you";
                return Err(WireError::new(ErrorCode::Busy, words));
            }
            Ok(Self::begins(k, now, now, 0))
        })
    }

    fn begins(k: &mut Kept, at: u64, now: u64, before: u32) -> Due {
        k.turned(turn(at, now, Came::Started, before));
        Due { id: k.info.id.clone(), at, what: k.info.what.clone(), is: (k.dev, k.ino) }
    }

    /// What has come by now. That it did is on the drive before any of it is begun: a host that dies
    /// then does not begin it twice.
    pub fn due(&self) -> Result<Vec<Due>, WireError> {
        let (now, zone) = (self.clock.now(), self.clock.zone());
        let came = |k: &Kept| last(&k.info.what.when, &zone, k.anchor, k.since(), now);
        // The clock was wrong when it was set or came last.
        let wrong = |k: &Kept| k.after > now + DAY;
        if !self.lock().iter().any(|k| k.info.on && (wrong(k) || came(k).is_some())) {
            return Ok(Vec::new());
        }
        self.change(|all| {
            let mut due = Vec::new();
            for k in all.iter_mut().filter(|k| k.info.on) {
                if wrong(k) {
                    (k.after, k.anchor) = (now, now);
                }
                let Some((at, before)) = came(k) else { continue };
                k.after = at;
                if matches!(k.info.what.when, When::Once { .. }) {
                    k.info.on = false;
                }
                if u128::from(now - at) > LATE.as_millis() {
                    k.turned(turn(at, now, Came::Missed, before));
                } else if k.at_work() {
                    k.turned(turn(at, now, Came::Skipped, before));
                } else {
                    due.push(Self::begins(k, at, now, before));
                }
            }
            Ok(due)
        })
    }

    /// How long until the next comes.
    fn wait(&self) -> Option<Duration> {
        let (now, zone) = (self.clock.now(), self.clock.zone());
        let all = self.lock();
        let on = all.iter().filter(|k| k.info.on);
        on.filter_map(|k| next(&k.info.what.when, &zone, k.anchor, k.since()))
            .map(|t| Duration::from_millis(t.saturating_sub(now)))
            .min()
    }

    /// Notes what has come of one. It may have been removed meanwhile. It has happened, so it holds
    /// also if it cannot be written down now: it is, with the next change.
    fn note(&self, d: &Due, f: impl FnOnce(&mut Kept)) {
        let mut all = self.lock();
        let Ok(k) = Self::one(&mut all, &d.id) else { return };
        f(k);
        if let Err(e) = self.write(&all) {
            log::note(format!("schedules: {}", e.message));
        }
        self.told(all);
    }

    /// The turn of `d` in what is kept of it.
    fn turn_of<'a>(k: &'a mut Kept, d: &Due) -> Option<&'a mut Turn> {
        k.info.past.iter_mut().find(|t| t.at == d.at && t.came == Came::Started)
    }
}

const MOVED: &str = "Another folder is at its path now, or none.";

fn turn(at: u64, began: u64, came: Came, before: u32) -> Turn {
    Turn { at, began, came, session: None, agent: None, outcome: None, words: None, before }
}

fn cut(mut words: String) -> String {
    limits::clip(&mut words, WORDS);
    words
}

pub type Later<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What was begun, and what comes of it; nothing if the host ended first.
pub struct Begun {
    pub session: SessionId,
    pub agent: AgentId,
    pub end: Later<Option<(Outcome, Option<String>)>>,
}

/// Why nothing was begun, and what there is of it already.
pub struct Unbegun {
    pub session: Option<SessionId>,
    pub why: WireError,
}
impl From<WireError> for Unbegun {
    fn from(why: WireError) -> Self {
        Self { session: None, why }
    }
}

/// Who begins a session, as a person would.
pub trait Begins: Send + Sync + 'static {
    /// Whether its agent could be set up so now; as it will be kept.
    fn check(self: Arc<Self>, what: Schedule) -> Later<Result<Schedule, WireError>>;
    /// `why` is for the record.
    fn begin(
        self: Arc<Self>,
        what: Schedule,
        title: String,
        why: String,
    ) -> Later<Result<Begun, Unbegun>>;
    /// Nothing is begun any more.
    fn closing(&self) -> bool;
}

/// Begins what has been written down as begun, and says there what comes of it.
async fn begin(all: Arc<Schedules>, b: Arc<dyn Begins>, d: Due) -> Result<SessionId, WireError> {
    let refused = |Unbegun { session, why: e }: Unbegun, stop: bool| {
        // It will be said to have been cut short.
        if !b.closing() {
            all.note(&d, |k| {
                if let Some(t) = Schedules::turn_of(k, &d) {
                    (t.came, t.words) = (Came::Refused, Some(cut(e.message.clone())));
                    t.session = session;
                }
                k.went_wrong();
                if stop {
                    k.stop(e.message.clone());
                }
            });
        }
        e
    };
    if !identity(Path::new(&d.what.workspace)).is_ok_and(|i| i == d.is) {
        return Err(refused(bad(MOVED).into(), true));
    }
    let zone = all.clock.zone();
    let time = i64::try_from(d.at).ok().and_then(|t| Timestamp::from_millisecond(t).ok());
    let time = time.map(|t| zone.to_datetime(t)).unwrap_or_default();
    let title = format!("{}, {}", d.what.name, time.strftime("%-d %b %H:%M"));
    let why = format!(
        "the schedule {:?} ({}) begins a session for {}",
        d.what.name,
        d.id,
        time.strftime("%Y-%m-%d %H:%M")
    );
    let begun = b.clone().begin(d.what.clone(), title, why).await;
    let Begun { session, agent, end } = begun.map_err(|e| refused(e, false))?;
    all.note(&d, |k| {
        if let Some(t) = Schedules::turn_of(k, &d) {
            (t.session, t.agent) = (Some(session.clone()), Some(agent));
        }
    });
    tokio::spawn(async move {
        let Some((outcome, error)) = end.await else { return };
        all.note(&d, |k| {
            if let Some(t) = Schedules::turn_of(k, &d) {
                (t.outcome, t.words) = (Some(outcome), error.map(cut));
            }
            match outcome {
                Outcome::Failed => k.went_wrong(),
                Outcome::Interrupted => {}
                _ => k.failed = 0,
            }
        });
    });
    Ok(session)
}

/// Starts what comes, as long as the host runs. Looks at least `every` so often: a computer that
/// sleeps does not wait, and its clock may be set.
pub async fn keep(all: Arc<Schedules>, b: Arc<dyn Begins>, every: Duration) {
    let mut troubled = false;
    loop {
        match all.due() {
            Ok(due) => {
                troubled = false;
                for d in due {
                    tokio::spawn(begin(all.clone(), b.clone(), d));
                }
            }
            // A full disk: nothing is begun that is not written down first. Said once.
            Err(e) => {
                if !std::mem::replace(&mut troubled, true) {
                    log::note(format!("schedules: {}", e.message));
                }
            }
        }
        let wait = match all.wait() {
            // Not at once: it could not be written down a moment ago.
            Some(_) if troubled => every,
            Some(w) => w.min(every),
            // Until one is on.
            None => Duration::MAX,
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = all.changed.notified() => {}
        }
    }
}

pub async fn handle(
    all: &Arc<Schedules>,
    b: Arc<dyn Begins>,
    call: Call,
) -> Result<Value, WireError> {
    let value = |v| serde_json::to_value(v).map_err(internal);
    match call {
        Call::Schedules {} => serde_json::to_value(all.list()).map_err(internal),
        Call::ScheduleSet { id, what, on } => {
            if !Path::new(&what.workspace).is_absolute()
                || limits::text_len(&what.workspace) > limits::WORKSPACE
            {
                return Err(bad("a folder is named by its whole path"));
            }
            value(all.set(id, b.check(what).await?, on)?)
        }
        Call::ScheduleTurn { id, on } => value(all.turn(&id, on)?),
        Call::ScheduleRun { id } => {
            let d = all.now(&id)?;
            // To its end, also when who asked is gone.
            let begun = tokio::spawn(begin(all.clone(), b, d));
            let session = begun.await.map_err(internal)??;
            Ok(json!({ "session": session }))
        }
        Call::ScheduleRemove { id } => {
            all.remove(&id)?;
            Ok(json!({}))
        }
        _ => Err(internal("not about schedules")),
    }
}

#[cfg(test)]
#[path = "schedules_tests.rs"]
mod tests;
