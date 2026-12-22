#![allow(clippy::unwrap_used)]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use axiom_proto::{Access, Execution};

use super::*;

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}
/// When it is so in UTC.
fn utc(at: &str) -> u64 {
    let t: Timestamp = format!("{at}:00Z").parse().unwrap();
    t.as_millisecond().try_into().unwrap()
}
fn daily(h: u16, m: u16, days: &[u8]) -> When {
    When::Daily { minute: h * 60 + m, days: days.into() }
}
fn once(day: &str, h: u16, m: u16) -> When {
    When::Once { day: day.into(), minute: h * 60 + m }
}
/// The next `n` times after `from`, in UTC.
fn times(when: &When, z: &TimeZone, from: &str, n: usize) -> Vec<String> {
    let mut at = utc(from);
    let mut all = Vec::new();
    for _ in 0..n {
        let Some(t) = next(when, z, utc(from), at) else { break };
        let shown = Timestamp::from_millisecond(t.try_into().unwrap()).unwrap();
        all.push(shown.strftime("%d %H:%M").to_string());
        at = t;
    }
    all
}

#[test]
fn a_time_of_day_is_that_of_the_place() {
    let paris = zone("Europe/Paris");
    // From summer time to winter time on 25 October 2026.
    let nine = daily(9, 0, &[]);
    assert_eq!(times(&nine, &paris, "2026-10-23T12:00", 3), ["24 07:00", "25 08:00", "26 08:00"]);
    // At its time it has come: the next is another day's.
    assert_eq!(times(&nine, &paris, "2026-10-24T07:00", 1), ["25 08:00"]);
    assert_eq!(times(&nine, &paris, "2026-10-24T06:59", 1), ["24 07:00"]);
    // Where the day is another one than in UTC.
    let auckland = zone("Pacific/Auckland");
    assert_eq!(
        times(&daily(0, 30, &[]), &auckland, "2026-12-22T10:00", 2),
        ["22 11:30", "23 11:30"]
    );
    // 22 December 2026 is a Tuesday.
    let work = daily(9, 0, &[1, 5]);
    assert_eq!(
        times(&work, &TimeZone::UTC, "2026-12-22T00:00", 3),
        ["25 09:00", "28 09:00", "01 09:00"]
    );
    assert_eq!(times(&daily(9, 0, &[2]), &TimeZone::UTC, "2026-12-22T09:00", 1), ["29 09:00"]);
}

#[test]
fn an_hour_that_does_not_come_and_one_that_comes_twice() {
    let paris = zone("Europe/Paris");
    // 29 March 2026: two o'clock is three o'clock. Half past two starts at three, once.
    let half = daily(2, 30, &[]);
    assert_eq!(times(&half, &paris, "2026-03-27T12:00", 3), ["28 01:30", "29 01:00", "30 00:30"]);
    assert_eq!(times(&daily(2, 0, &[]), &paris, "2026-03-28T12:00", 2), ["29 01:00", "30 00:00"]);
    // 25 October: half past two comes at 00:30 and at 01:30. The first is taken, and no second.
    assert_eq!(times(&half, &paris, "2026-10-24T12:00", 2), ["25 00:30", "26 01:30"]);
    assert_eq!(times(&once("2026-03-29", 2, 30), &paris, "2026-03-01T00:00", 3), ["29 01:00"]);
    // A zone that moves by half an hour.
    let howe = zone("Australia/Lord_Howe");
    assert_eq!(times(&daily(2, 15, &[]), &howe, "2026-10-03T12:00", 1), ["03 15:30"]);
}

#[test]
fn what_went_by_is_counted_and_comes_once() {
    let z = TimeZone::UTC;
    let at = |when: &When, after: &str, now: &str| {
        last(when, &z, utc("2026-12-01T00:00"), utc(after), utc(now))
    };
    let nine = daily(9, 0, &[]);
    assert_eq!(at(&nine, "2026-12-20T09:00", "2026-12-21T08:59"), None);
    assert_eq!(
        at(&nine, "2026-12-20T09:00", "2026-12-21T09:00"),
        Some((utc("2026-12-21T09:00"), 0))
    );
    assert_eq!(
        at(&nine, "2026-12-10T09:00", "2026-12-22T10:00"),
        Some((utc("2026-12-22T09:00"), 11))
    );
    let often = When::Every { minutes: 15 };
    assert_eq!(at(&often, "2026-12-01T00:00", "2026-12-01T00:14"), None);
    assert_eq!(
        at(&often, "2026-12-01T00:15", "2026-12-01T01:01"),
        Some((utc("2026-12-01T01:00"), 2))
    );
    // Years away cost nothing.
    assert!(at(&often, "2026-12-01T00:15", "2036-12-01T01:01").is_some());
    assert!(at(&nine, "2026-12-01T00:15", "2036-12-01T01:01").is_some());
    assert_eq!(at(&once("2026-12-24", 9, 0), "2026-12-24T09:00", "2027-01-01T00:00"), None);
}

struct Set(AtomicU64, Mutex<TimeZone>);
impl Set {
    fn to(&self, at: &str) {
        self.0.store(utc(at), Relaxed);
    }
}
impl Clock for Set {
    fn now(&self) -> u64 {
        self.0.load(Relaxed)
    }
    fn zone(&self) -> TimeZone {
        self.1.lock().unwrap().clone()
    }
}
struct T {
    dir: tempfile::TempDir,
    clock: Arc<Set>,
    all: Schedules,
}
impl T {
    fn new(at: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("w")).unwrap();
        let clock = Arc::new(Set(AtomicU64::new(utc(at)), Mutex::new(TimeZone::UTC)));
        let all = Schedules::open(&dir.path().join("schedules.json"), clock.clone()).unwrap();
        Self { dir, clock, all }
    }
    fn again(&mut self) {
        let file = self.dir.path().join("schedules.json");
        self.all = Schedules::open(&file, self.clock.clone()).unwrap();
    }
    fn what(&self, when: When) -> Schedule {
        Schedule {
            name: " Review ".into(),
            workspace: self.dir.path().join("w").to_str().unwrap().into(),
            execution: Execution { harness: "goose".into(), ..Execution::default() },
            access: Access::Read,
            trust: false,
            apart: false,
            text: "look".into(),
            when,
        }
    }
    fn set(&self, when: When) -> ScheduleInfo {
        self.all.set(None, self.what(when), true).unwrap()
    }
    fn end(&self, d: &Due, o: Outcome) {
        self.all.note(d, |k| {
            Schedules::turn_of(k, d).unwrap().outcome = Some(o);
            if o == Outcome::Failed { k.went_wrong() } else { k.failed = 0 }
        });
    }
    fn past(&self) -> Vec<(Came, Option<Outcome>, u32)> {
        self.all.list()[0].past.iter().map(|t| (t.came, t.outcome, t.before)).collect()
    }
}

#[test]
fn each_time_once_and_kept() {
    let mut t = T::new("2026-12-22T08:00");
    let k = t.set(daily(9, 0, &[]));
    assert_eq!(
        (k.what.name.as_str(), k.on, k.next),
        ("Review", true, Some(utc("2026-12-22T09:00")))
    );
    assert!(t.all.due().unwrap().is_empty());
    assert_eq!(t.all.wait(), Some(Duration::from_secs(3600)));
    t.clock.to("2026-12-22T09:01");
    let due = t.all.due().unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].at, utc("2026-12-22T09:00"));
    assert!(t.all.due().unwrap().is_empty());
    // The host died there: it is not begun again, and is said to have been cut short.
    t.again();
    assert!(t.all.due().unwrap().is_empty());
    assert_eq!(t.past(), [(Came::Started, Some(Outcome::Interrupted), 0)]);
    // The clock is put back: nothing comes again.
    t.clock.to("2026-12-22T08:30");
    assert_eq!(t.all.list()[0].next, Some(utc("2026-12-23T09:00")));
    t.clock.to("2026-12-22T09:05");
    assert!(t.all.due().unwrap().is_empty());
    // It was years ahead and is right again.
    t.clock.to("2030-01-01T09:00");
    assert_eq!(t.all.due().unwrap().len(), 1);
    t.clock.to("2026-12-22T09:06");
    assert!(t.all.due().unwrap().is_empty());
    assert_eq!(t.all.list()[0].next, Some(utc("2026-12-23T09:00")));
}

#[test]
fn what_was_missed_is_started_once_or_said() {
    let t = T::new("2026-12-01T08:00");
    t.set(daily(9, 0, &[]));
    // Eleven hours too late: four days, one line.
    t.clock.to("2026-12-04T20:00");
    assert!(t.all.due().unwrap().is_empty());
    assert_eq!(t.past(), [(Came::Missed, None, 3)]);
    t.clock.to("2026-12-06T14:59");
    let due = t.all.due().unwrap();
    assert_eq!((due.len(), due[0].at), (1, utc("2026-12-06T09:00")));
    assert_eq!(t.past()[0], (Came::Started, None, 1));
    // For one time only: missed, it is over.
    let o = t.set(once("2026-12-07", 9, 0));
    t.end(&due[0], Outcome::Completed);
    t.clock.to("2026-12-08T03:00");
    t.all.due().unwrap();
    let o = t.all.list().into_iter().find(|k| k.id == o.id).unwrap();
    assert_eq!((o.on, o.next, o.past[0].came), (false, None, Came::Missed));
    assert_eq!(t.all.turn(&o.id, true).unwrap_err().message, "that time has passed");
}

#[test]
fn one_at_a_time() {
    let t = T::new("2026-12-01T00:00");
    let k = t.set(When::Every { minutes: 15 });
    t.clock.to("2026-12-01T00:15");
    let first = t.all.due().unwrap().remove(0);
    for i in 1..30 {
        t.clock.0.store(utc("2026-12-01T00:15") + i * 15 * MINUTE, Relaxed);
        assert!(t.all.due().unwrap().is_empty());
    }
    assert_eq!(t.past(), [(Came::Skipped, None, 28), (Came::Started, None, 0)]);
    assert_eq!(t.all.now(&k.id).unwrap_err().code, ErrorCode::Busy);
    t.end(&first, Outcome::Completed);
    // Off, its person can start it all the same, and its times stay as they are.
    t.all.turn(&k.id, false).unwrap();
    assert!(!*t.all.on().borrow());
    let by_hand = t.all.now(&k.id).unwrap();
    t.end(&by_hand, Outcome::Completed);
    assert_eq!((t.all.list()[0].on, t.all.list()[0].next, t.past().len()), (false, None, 3));
    t.all.turn(&k.id, true).unwrap();
    assert!(*t.all.on().borrow());
    assert_eq!(
        t.all.list()[0].next,
        Some(t.clock.now() + 15 * MINUTE),
        "from when it is turned on"
    );
}

#[test]
fn it_stops_after_failures_in_a_row() {
    let t = T::new("2026-12-01T00:00");
    t.set(When::Every { minutes: 60 });
    let mut hour = 0;
    let mut come = |o| {
        hour += 1;
        t.clock.to(&format!("2026-12-01T{hour:02}:00"));
        let d = t.all.due().unwrap().remove(0);
        t.end(&d, o);
    };
    come(Outcome::Failed);
    come(Outcome::Failed);
    come(Outcome::Completed);
    come(Outcome::Failed);
    come(Outcome::Failed);
    assert!(t.all.list()[0].on);
    come(Outcome::Failed);
    let k = t.all.list().remove(0);
    assert_eq!((k.on, k.stopped.as_deref()), (false, Some("It failed 3 times in a row.")));
    let k = t.all.turn(&k.id, true).unwrap();
    assert_eq!((k.on, k.stopped), (true, None));
    // Two more are not five.
    t.clock.to("2026-12-01T07:00");
    let d = t.all.due().unwrap().remove(0);
    t.end(&d, Outcome::Failed);
    assert!(t.all.list()[0].on);
}

#[test]
fn what_is_refused_and_how_many_there_are() {
    let t = T::new("2026-12-22T08:00");
    let set = |s: Schedule| t.all.set(None, s, true);
    let nine = || t.what(daily(9, 0, &[]));
    for bad in [
        Schedule { name: "a\nb".into(), ..nine() },
        Schedule { text: " ".into(), ..nine() },
        Schedule { text: "x".repeat(TEXT + 1), ..nine() },
        Schedule { workspace: "/nowhere/at/all".into(), ..nine() },
        t.what(daily(24, 0, &[])),
        t.what(daily(9, 0, &[0])),
        t.what(daily(9, 0, &[8])),
        t.what(once("2026-12-22", 7, 59)),
        t.what(once("2026-02-30", 9, 0)),
        t.what(once("tomorrow", 9, 0)),
        t.what(When::Every { minutes: 14 }),
        t.what(When::Every { minutes: SELDOM + 1 }),
        t.what(When::Unknown),
    ] {
        let shown = format!("{bad:.100?}");
        assert!(set(bad).is_err(), "{shown}");
    }
    assert!(t.all.list().is_empty());
    let k = set(t.what(daily(9, 0, &[7, 1, 2, 3, 4, 5, 6, 1]))).unwrap();
    assert_eq!(k.what.when, daily(9, 0, &[]));
    for _ in 1..MOST {
        set(nine()).unwrap();
    }
    assert!(set(nine()).unwrap_err().message.contains("at most 32"));
    // Said again, it is the same one.
    let one = t.all.set(Some(k.id.clone()), t.what(daily(10, 0, &[])), false).unwrap();
    assert_eq!((&one.id, one.on, one.next), (&k.id, false, None));
    assert_eq!(t.all.list().len(), MOST);
    t.all.remove(&k.id).unwrap();
    assert_eq!(t.all.remove(&k.id).unwrap_err().code, ErrorCode::NotFound);
    std::fs::write(t.dir.path().join("broken.json"), "{").unwrap();
    assert!(Schedules::open(&t.dir.path().join("broken.json"), t.clock.clone()).is_err());
}

#[test]
fn it_goes_where_the_computer_goes() {
    let t = T::new("2026-12-22T00:00");
    t.set(daily(9, 0, &[]));
    *t.clock.1.lock().unwrap() = zone("America/New_York");
    assert_eq!(t.all.list()[0].next, Some(utc("2026-12-22T14:00")));
}

/// Nothing of what is not on the drive is begun.
#[cfg(unix)]
#[test]
fn what_cannot_be_written_down_is_not_begun() {
    let t = T::new("2026-12-22T08:00");
    t.set(daily(9, 0, &[]));
    t.clock.to("2026-12-22T09:00");
    // A folder is where it is written first.
    let new = t.dir.path().join("schedules.new");
    std::fs::create_dir(&new).unwrap();
    assert!(t.all.due().is_err());
    std::fs::remove_dir(&new).unwrap();
    assert_eq!(t.all.due().unwrap().len(), 1, "it is still to come");
}

/// A computer that is shut every day leaves a line for each: what waits is not pushed out by them.
#[test]
fn what_is_at_work_is_not_forgotten() {
    let t = T::new("2026-12-01T08:00");
    let k = t.set(daily(9, 0, &[]));
    t.clock.to("2026-12-01T09:00");
    let first = t.all.due().unwrap().remove(0);
    for day in 2..20 {
        t.clock.to(&format!("2026-12-{day:02}T20:00"));
        assert!(t.all.due().unwrap().is_empty());
    }
    t.clock.to("2026-12-20T09:00");
    assert!(t.all.due().unwrap().is_empty(), "not beside itself");
    assert_eq!(t.all.now(&k.id).unwrap_err().code, ErrorCode::Busy);
    let past = t.past();
    assert_eq!((past.len(), past[PAST - 1]), (PAST, (Came::Started, None, 0)));
    // It is at its place still for what comes of it.
    t.end(&first, Outcome::Completed);
    assert_eq!(t.all.now(&k.id).unwrap().at, utc("2026-12-20T09:00"));
}

/// One for a single time comes, or is said to be missed, wherever the computer went and however long
/// it was away: it does not stay on for ever, and the host with it.
#[test]
fn a_single_time_is_not_lost() {
    let t = T::new("2026-12-23T22:30");
    t.set(once("2026-12-24", 9, 0));
    // Where it is nine already, for half an hour.
    *t.clock.1.lock().unwrap() = zone("Australia/Sydney");
    assert_eq!(t.all.list()[0].next, Some(utc("2026-12-23T22:00")));
    let due = t.all.due().unwrap();
    assert_eq!((due.len(), due[0].at), (1, utc("2026-12-23T22:00")));
    assert!(!t.all.list()[0].on && t.all.due().unwrap().is_empty());

    let t = T::new("2026-12-23T22:30");
    t.set(once("2026-12-24", 9, 0));
    t.clock.to("2028-12-24T09:00");
    assert!(t.all.due().unwrap().is_empty());
    assert_eq!((t.past(), t.all.list()[0].on), (vec![(Came::Missed, None, 0)], false));
}

/// The end of one is known also when it cannot be written down: it is not at work for ever.
#[cfg(unix)]
#[test]
fn an_end_that_cannot_be_written_down_is_an_end() {
    let mut t = T::new("2026-12-22T08:00");
    let k = t.set(daily(9, 0, &[]));
    let d = t.all.now(&k.id).unwrap();
    let new = t.dir.path().join("schedules.new");
    std::fs::create_dir(&new).unwrap();
    t.end(&d, Outcome::Completed);
    std::fs::remove_dir(&new).unwrap();
    assert_eq!(t.past(), [(Came::Started, Some(Outcome::Completed), 0)]);
    // With the next thing that is, it is on the drive.
    t.all.turn(&k.id, false).unwrap();
    t.again();
    assert_eq!(t.past(), [(Came::Started, Some(Outcome::Completed), 0)]);
}

/// All of them fit in one answer, whatever is in them.
#[test]
fn the_list_is_an_answer() {
    let t = T::new("2026-12-22T08:00");
    let what = |n| Schedule { text: "\u{1b}".repeat(n), ..t.what(daily(9, 0, &[])) };
    assert!(t.all.set(None, what(TEXT), true).is_err());
    for _ in 0..MOST {
        t.all.set(None, what(TEXT / 6), true).unwrap();
    }
    assert!(serde_json::to_string(&t.all.list()).unwrap().len() < axiom_proto::MAX_LINE / 2);
}

/// A file that somebody else wrote.
#[test]
fn a_time_there_is_not_never_comes() {
    let mut t = T::new("2026-12-22T08:00");
    t.set(daily(9, 0, &[]));
    let file = t.dir.path().join("schedules.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("\"minute\": 540", "\"minute\": 1500")).unwrap();
    t.again();
    assert_eq!(t.all.list()[0].next, None);
    assert!(t.all.due().unwrap().is_empty());
}

/// What is said in it is its person's: nobody else on the computer reads it.
#[cfg(unix)]
#[test]
fn the_file_is_its_persons_alone() {
    use std::os::unix::fs::PermissionsExt;
    let t = T::new("2026-12-22T08:00");
    let k = t.set(daily(9, 0, &[]));
    t.end(&t.all.now(&k.id).unwrap(), Outcome::Completed);
    let of = std::fs::metadata(t.dir.path().join("schedules.json")).unwrap();
    assert_eq!(of.permissions().mode() & 0o777, 0o600);
}
