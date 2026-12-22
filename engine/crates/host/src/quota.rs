//! How much of each account's plan is used, as the programs that ran on it said. A limit is the
//! account's and not a conversation's: it is kept here, beside the journal, by the harness and the
//! account, and told to every window. Nothing is asked for that a program does not tell while it runs
//! for its person, no sign-in is read, and nothing is moved from one account to another (decision
//! 0007).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_harness::Limit;
use axiom_proto::{AccountLimits, LimitStop, Message, PlanWindow, Provenance, limits};
use tokio::sync::watch;

use crate::{log, outbox::Outbox, paths::private_file};

/// Accounts whose limits are kept, and windows of each. One more takes the place of the one that was
/// told of the longest ago.
pub const ACCOUNTS: usize = 64;
pub const WINDOWS: usize = 16;
/// Bytes of a window's name and of its id.
const NAME: usize = 80;
/// It is written down no more often than this.
const EVERY: Duration = Duration::from_secs(60);
/// The same figure said again is told again after this: how old it is, is shown.
const AGAIN: u64 = 60_000;
/// A reset further away than this is not taken for one. The longest window there is, is a month.
const FURTHEST: u64 = 400 * 24 * 3600 * 1000;

type Key = (String, Option<String>);

pub struct Quota {
    file: PathBuf,
    all: Mutex<BTreeMap<Key, Vec<PlanWindow>>>,
    /// Held while the file is written: by one at a time, and the last with the last word.
    writes: Mutex<()>,
    changed: watch::Sender<u64>,
}

/// One line, and not a long one: these are a program's words (T11).
fn plain(s: &str) -> String {
    let mut s: String = s.chars().filter(|c| !c.is_control()).collect();
    limits::clip(&mut s, NAME);
    s.replace('\n', " ")
}

/// What was used of a window that has been reset since is not what is used of it now.
fn settled(w: &PlanWindow, now: u64) -> PlanWindow {
    match w.resets_at {
        Some(at) if at <= now => PlanWindow { used: None, reached: false, ..w.clone() },
        _ => w.clone(),
    }
}

/// The milliseconds of a program's seconds, if they are a time a window can reset at.
fn reset(seconds: Option<u64>, now: u64) -> Option<u64> {
    let ms = seconds?.checked_mul(1000)?;
    (ms > 0 && ms < now.saturating_add(FURTHEST)).then_some(ms)
}

impl Quota {
    /// As it was kept. What cannot be read is none: it is said anew.
    pub fn open(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let kept: Vec<AccountLimits> = match serde_json::from_str(&text) {
            Ok(all) => all,
            Err(_) if text.is_empty() => Vec::new(),
            Err(e) => {
                log::note(format!("how much of plans is used, as it was kept: {e}"));
                Vec::new()
            }
        };
        let kept = kept.into_iter().take(ACCOUNTS);
        let all = kept.map(|a| {
            let windows = a.windows.into_iter().take(WINDOWS);
            ((a.harness, a.connection), windows.collect())
        });
        Self {
            file: file.into(),
            all: Mutex::new(all.collect()),
            writes: Mutex::new(()),
            changed: watch::Sender::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<Key, Vec<PlanWindow>>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a program said of its account, added to what is known: what it leaves out stands. What is
    /// known of the window now.
    pub fn put(&self, harness: &str, connection: Option<&str>, l: &Limit, now: u64) -> PlanWindow {
        let id = plain(&l.id);
        let mut all = self.lock();
        let key = (harness.to_owned(), connection.map(str::to_owned));
        if !all.contains_key(&key) && all.len() >= ACCOUNTS {
            let last = |w: &Vec<PlanWindow>| w.iter().map(|w| w.at).max();
            let oldest = all.iter().min_by_key(|(_, w)| last(w)).map(|(k, _)| k.clone());
            oldest.map(|k| all.remove(&k));
        }
        let windows = all.entry(key).or_default();
        let at = windows.iter().position(|w| w.id == id);
        let was = at.map(|i| settled(&windows[i], now));
        // What is said now is of the window that has begun since, whose reset was not said yet.
        let says = l.used.is_some() || l.reached == Some(true);
        let was_at = was.as_ref().and_then(|w| w.resets_at).filter(|at| !says || *at > now);
        let new = PlanWindow {
            id,
            name: plain(&l.name),
            kind: l.kind,
            used: l
                .used
                .filter(|u| u.is_finite())
                .map(|u| u.clamp(0.0, 1.0))
                .or(was.as_ref().and_then(|w| w.used)),
            resets_at: reset(l.resets_at, now).or(was_at),
            minutes: l
                .minutes
                .and_then(|m| u32::try_from(m).ok())
                .filter(|m| *m > 0)
                .or(was.as_ref().and_then(|w| w.minutes)),
            reached: l.reached.unwrap_or_else(|| was.as_ref().is_some_and(|w| w.reached)),
            provenance: Provenance::Reported,
            at: now,
        };
        // It may have said a time that has passed.
        let new = settled(&new, now);
        let same = was
            .as_ref()
            .is_some_and(|w| PlanWindow { at: now, ..w.clone() } == new && now < w.at + AGAIN);
        match at {
            // Its age stays that of what was told, or a window would show an older one for ever.
            Some(_) if same => return new,
            Some(i) => windows[i] = new.clone(),
            None => {
                if windows.len() >= WINDOWS {
                    let oldest = (0..windows.len()).min_by_key(|i| windows[*i].at);
                    oldest.map(|i| windows.remove(i));
                }
                windows.push(new.clone());
            }
        }
        drop(all);
        self.changed.send_modify(|n| *n += 1);
        new
    }

    /// An account that is gone has no limits, on the drive either.
    pub fn forget(&self, connection: &str) {
        let mut all = self.lock();
        let n = all.len();
        all.retain(|k, _| k.1.as_deref() != Some(connection));
        let gone = all.len() != n;
        drop(all);
        if gone {
            self.write();
            self.changed.send_modify(|n| *n += 1);
        }
    }

    pub fn list(&self, now: u64) -> Vec<AccountLimits> {
        let one = |((harness, connection), windows): (&Key, &Vec<PlanWindow>)| AccountLimits {
            harness: harness.clone(),
            connection: connection.clone(),
            windows: windows.iter().map(|w| settled(w, now)).collect(),
        };
        self.lock().iter().map(one).collect()
    }

    /// What a run ended at, by what its program named and, where it named no window or not when it
    /// resets, by what is known of its account. A reset that has passed is told as none, and a window
    /// that reset a while ago is not what stopped it.
    pub fn stop(
        &self,
        harness: &str,
        connection: Option<&str>,
        window: Option<String>,
        resets_at: Option<u64>,
        now: u64,
    ) -> LimitStop {
        let resets_at = reset(resets_at, now);
        let window = window.filter(|_| resets_at.is_none_or(|at| at.saturating_add(SAME) > now));
        let all = self.lock();
        let key = (harness.to_owned(), connection.map(str::to_owned));
        let mut known = all.get(&key).into_iter().flatten().map(|w| settled(w, now));
        let (window, resets_at) = match window {
            Some(w) => {
                let w = plain(&w);
                let of = || known.find(|k| k.name == w).and_then(|k| k.resets_at);
                let resets_at = resets_at.or_else(of);
                (Some(w), resets_at)
            }
            None => {
                let last = known.filter(|w| w.reached).max_by_key(|w| w.resets_at);
                (last.as_ref().map(|w| w.name.clone()), last.and_then(|w| w.resets_at))
            }
        };
        let resets_at = resets_at.filter(|at| *at > now);
        LimitStop { window, resets_at, billing: false }
    }

    pub fn watch(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub fn write(&self) {
        if let Err(e) = self.put_down() {
            log::note(format!("how much of plans is used could not be kept: {e}"));
        }
    }

    fn put_down(&self) -> std::io::Result<()> {
        let _one = self.writes.lock().unwrap_or_else(PoisonError::into_inner);
        let text = serde_json::to_string_pretty(&self.list(0))?;
        private_file(&self.file, &text)
    }

    /// Writes it down as it changes, until this is dropped. What came after the last time is for
    /// whoever ends the host to write.
    pub async fn keep(quota: impl AsRef<Quota> + Clone + Send + 'static) {
        let mut changed = quota.as_ref().watch();
        while changed.changed().await.is_ok() {
            changed.borrow_and_update();
            let q = quota.clone();
            let _ = tokio::task::spawn_blocking(move || q.as_ref().write()).await;
            tokio::time::sleep(EVERY).await;
        }
    }
}

/// Tells a client that something else is known now: as soon as there is room, the last word of it.
pub async fn tells(mut changed: watch::Receiver<u64>, out: Arc<Outbox>) {
    loop {
        tokio::select! {
            c = changed.changed() => if c.is_err() || !out.room().await {
                return;
            },
            () = out.closed() => return,
        }
        let limits = *changed.borrow_and_update();
        if !out.tell(&Message::Limits { limits }) {
            return;
        }
    }
}

/// How long until then, for a person: "2 h 10 min".
pub fn until(at: u64, now: u64) -> String {
    let minutes = at.saturating_sub(now).div_ceil(60_000).max(1);
    let (d, h, m) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let parts: &[(u64, &str)] = if d > 0 { &[(d, "d"), (h, "h")] } else { &[(h, "h"), (m, "min")] };
    let parts: Vec<String> =
        parts.iter().filter(|p| p.0 > 0).map(|(n, of)| format!("{n} {of}")).collect();
    parts.join(" ")
}

/// Windows a person was told of in this conversation: at 90 %, and when nothing is left, each once
/// until the window resets.
#[derive(Debug, Default)]
pub struct Told(BTreeMap<(String, bool), Option<u64>>);

const NEARLY: f64 = 0.9;
/// Resets are said a little differently from one time to the next.
const SAME: u64 = 5 * 60_000;

impl Told {
    /// What is to be said of it, if there is something that was not said.
    pub fn of(&mut self, program: &str, w: &PlanWindow, now: u64) -> Option<String> {
        let share = w.used.filter(|u| *u >= NEARLY);
        if !w.reached && share.is_none() {
            return None;
        }
        let same = match (self.0.get(&(w.id.clone(), w.reached)), w.resets_at) {
            (None, _) => false,
            (Some(Some(was)), Some(at)) => was.abs_diff(at) < SAME,
            (Some(_), None) | (Some(None), Some(_)) => true,
        };
        if same && w.resets_at.is_some() {
            // Which window it was told of may only be known now, and moves a little.
            self.0.insert((w.id.clone(), w.reached), w.resets_at);
        }
        if same || (self.0.len() >= 2 * WINDOWS && !self.0.contains_key(&(w.id.clone(), w.reached)))
        {
            return None;
        }
        self.0.insert((w.id.clone(), w.reached), w.resets_at);
        let of = if w.name == "plan" { String::new() } else { format!(" ({})", w.name) };
        let reset = w.resets_at.map(|at| format!(" It resets in {}.", until(at, now)));
        let reset = reset.unwrap_or_default();
        Some(match share.filter(|_| !w.reached) {
            Some(u) => {
                // 99.6 % is not all of it.
                format!("{program}: {:.0} % of its plan is used{of}.{reset}", (u * 100.0).floor())
            }
            None => format!("{program}: the limit of its plan is reached{of}.{reset}"),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use axiom_proto::WindowKind;

    const HOUR: u64 = 3_600_000;
    const NOW: u64 = 1_795_600_000_000;

    fn limit(id: &str, used: Option<f64>, resets_at: Option<u64>) -> Limit {
        Limit {
            id: id.into(),
            name: format!("the {id}"),
            kind: WindowKind::Session,
            used,
            resets_at: resets_at.map(|ms| ms / 1000),
            minutes: Some(300),
            reached: None,
        }
    }
    fn open() -> (tempfile::TempDir, Quota) {
        let d = tempfile::tempdir().unwrap();
        let q = Quota::open(&d.path().join("quota.json"));
        (d, q)
    }

    #[test]
    fn what_is_left_out_stands_and_accounts_do_not_mix() {
        let (d, q) = open();
        let mut told = q.watch();
        q.put("codex", None, &limit("a", Some(0.2), Some(NOW + HOUR)), NOW);
        q.put("codex", None, &limit("b", Some(0.5), Some(NOW + 9 * HOUR)), NOW);
        q.put("codex", Some("c_1"), &limit("a", Some(0.9), None), NOW);
        q.put("claude", None, &limit("a", None, None), NOW);
        assert_eq!(*told.borrow_and_update(), 4);
        // Sparse: a share without a reset, a reset without a share.
        let bare = Limit { minutes: None, ..limit("a", Some(0.3), None) };
        let w = q.put("codex", None, &bare, NOW + 1);
        assert_eq!((w.used, w.resets_at, w.minutes), (Some(0.3), Some(NOW + HOUR), Some(300)));
        let w = q.put("codex", None, &limit("a", None, Some(NOW + 2 * HOUR)), NOW + 2);
        assert_eq!((w.used, w.resets_at), (Some(0.3), Some(NOW + 2 * HOUR)));
        let all = q.list(NOW + 3);
        let shares: Vec<_> = all
            .iter()
            .map(|a| {
                let w: Vec<_> = a.windows.iter().map(|w| (w.id.as_str(), w.used)).collect();
                (a.harness.as_str(), a.connection.as_deref(), w)
            })
            .collect();
        assert_eq!(
            shares,
            [
                ("claude", None, vec![("a", None)]),
                ("codex", None, vec![("a", Some(0.3)), ("b", Some(0.5))]),
                ("codex", Some("c_1"), vec![("a", Some(0.9))]),
            ]
        );
        // The same again is not told again, until its age would be wrong.
        told.borrow_and_update();
        q.put("codex", None, &limit("a", Some(0.3), None), NOW + 3);
        assert!(!told.has_changed().unwrap());
        q.put("codex", None, &limit("a", Some(0.3), None), NOW + 2 * AGAIN);
        assert!(told.has_changed().unwrap());
        // As it was, after a restart, with its age.
        q.write();
        let again = Quota::open(&d.path().join("quota.json"));
        assert_eq!(again.list(NOW), q.list(NOW));
        q.forget("c_1");
        assert_eq!(q.list(NOW).len(), 2);
        assert_eq!(Quota::open(&d.path().join("quota.json")).list(NOW).len(), 2, "at once");
    }

    #[test]
    fn a_reset_that_has_passed_leaves_nothing_known_but_when() {
        let (_d, q) = open();
        let full = Limit { reached: Some(true), ..limit("a", Some(1.0), Some(NOW + HOUR)) };
        q.put("codex", None, &full, NOW);
        assert!(q.list(NOW)[0].windows[0].reached);
        let w = q.list(NOW + 2 * HOUR)[0].windows[0].clone();
        assert_eq!((w.used, w.reached, w.resets_at), (None, false, Some(NOW + HOUR)));
        // Nor does it come back with the next reset.
        let w = q.put("codex", None, &limit("a", None, Some(NOW + 6 * HOUR)), NOW + 2 * HOUR);
        assert_eq!((w.used, w.reached, w.resets_at), (None, false, Some(NOW + 6 * HOUR)));
        // A time no window can have is none.
        for ms in [u64::MAX, 0, NOW + 2 * FURTHEST] {
            assert_eq!(q.put("codex", None, &limit("z", None, Some(ms)), NOW).resets_at, None);
        }
    }

    #[test]
    fn a_programs_words_are_bounded_and_so_is_how_many() {
        let (_d, q) = open();
        let long = Limit {
            name: format!("a\u{1b}[31m\nb{}", "x".repeat(1000)),
            used: Some(f64::NAN),
            ..limit("a", None, None)
        };
        let w = q.put("codex", None, &long, NOW);
        assert!(w.name.starts_with("a[31mbx") && w.name.len() <= NAME, "{:?}", w.name);
        assert!(!w.name.contains(char::is_control));
        assert_eq!(w.used, None);
        assert_eq!(q.put("codex", None, &limit("a", Some(7.0), None), NOW).used, Some(1.0));
        for n in 0..100u64 {
            q.put("codex", None, &limit(&format!("w{n}"), None, None), NOW + n);
            q.put("claude", Some(&format!("c{n}")), &limit("w", None, None), NOW + n);
        }
        let all = q.list(NOW);
        assert_eq!(all.len(), ACCOUNTS);
        let codex = all.iter().find(|a| a.harness == "codex").unwrap();
        assert_eq!(codex.windows.len(), WINDOWS);
        assert_eq!(codex.windows.last().unwrap().id, "w99", "the oldest gave way");
    }

    #[test]
    fn a_file_that_makes_no_sense_is_none() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("quota.json");
        std::fs::write(&file, "{").unwrap();
        assert_eq!(Quota::open(&file).list(0), []);
    }

    #[tokio::test]
    async fn it_is_written_down_as_it_changes_and_not_with_every_word() {
        let (d, q) = open();
        let (file, q) = (d.path().join("quota.json"), Arc::new(q));
        let task = tokio::spawn(Quota::keep(q.clone()));
        tokio::task::yield_now().await;
        q.put("codex", None, &limit("a", Some(0.2), None), NOW);
        let used = || Quota::open(&file).list(NOW).first().map(|a| a.windows[0].used);
        for _ in 0..500 {
            if file.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(used(), Some(Some(0.2)));
        q.put("codex", None, &limit("a", Some(0.3), None), NOW);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(used(), Some(Some(0.2)), "at most once a minute");
        // Whoever ends the host writes the last of it.
        task.abort();
        q.write();
        assert_eq!(used(), Some(Some(0.3)));
    }

    /// What is said now is known now, also where the reset that is known is the one before.
    #[test]
    fn a_share_said_after_the_reset_is_of_the_new_window() {
        let (_d, q) = open();
        q.put("codex", None, &limit("a", Some(0.95), Some(NOW + HOUR)), NOW);
        let w = q.put("codex", None, &limit("a", Some(0.02), None), NOW + 2 * HOUR);
        assert_eq!((w.used, w.resets_at), (Some(0.02), None));
        assert_eq!(q.list(NOW + 2 * HOUR)[0].windows[0].used, Some(0.02));
        q.put("codex", None, &limit("b", Some(0.95), Some(NOW + HOUR)), NOW);
        let full = Limit { reached: Some(true), ..limit("b", None, None) };
        let w = q.put("codex", None, &full, NOW + 2 * HOUR);
        assert_eq!((w.used, w.reached, w.resets_at), (None, true, None));
        assert!(Told::default().of("Codex", &w, NOW + 2 * HOUR).is_some());
    }

    #[test]
    fn a_window_that_ran_out_says_what_is_known_of_its_reset() {
        let (_d, q) = open();
        q.put("claude", None, &limit("a", Some(0.95), Some(NOW + HOUR)), NOW);
        q.put("claude", None, &Limit { reached: Some(true), ..limit("a", None, None) }, NOW);
        let named = Some("the a".to_owned());
        let s = q.stop("claude", None, named.clone(), None, NOW);
        assert_eq!((s.window, s.resets_at), (named.clone(), Some(NOW + HOUR)));
        // One that reset long ago is not what stops it now.
        let s = q.stop("claude", None, named, Some((NOW + HOUR) / 1000), NOW + 3 * HOUR);
        assert_eq!((s.window, s.resets_at), (None, None));
    }

    #[test]
    fn two_that_write_at_once_leave_the_last_word() {
        let (d, q) = open();
        let file = d.path().join("quota.json");
        std::thread::scope(|s| {
            for t in 0..4 {
                let q = &q;
                s.spawn(move || {
                    for n in 0..40u64 {
                        let used = Some((n * 4 + t) as f64 / 1000.0);
                        q.put("codex", None, &limit(&format!("w{t}"), used, None), NOW);
                        q.put_down().unwrap();
                    }
                });
            }
        });
        assert_eq!(Quota::open(&file).list(NOW), q.list(NOW));
    }

    #[test]
    fn a_reset_that_is_known_later_does_not_silence_the_next_window() {
        let (_d, q) = open();
        let mut told = Told::default();
        let mut say = |used: f64, at: Option<u64>, now: u64| {
            let w = q.put("codex", None, &limit("a", Some(used), at), now);
            told.of("Codex", &w, now)
        };
        assert!(say(0.91, None, NOW).is_some());
        assert_eq!(say(0.92, Some(NOW + HOUR), NOW), None);
        assert!(say(0.93, Some(NOW + 6 * HOUR), NOW + 2 * HOUR).is_some());
    }

    #[test]
    fn what_a_run_ended_at() {
        let (_d, q) = open();
        let full =
            |id: &str, at| Limit { reached: Some(true), ..limit(id, Some(1.0), Some(NOW + at)) };
        q.put("codex", None, &full("a", HOUR), NOW);
        q.put("codex", None, &full("b", 2 * HOUR), NOW);
        let stop = |w: Option<&str>, at: Option<u64>, now| {
            let s = q.stop("codex", None, w.map(str::to_owned), at, now);
            (s.window, s.resets_at)
        };
        let named = Some("5 hours".to_owned());
        assert_eq!(
            stop(Some("5 hours"), Some(NOW / 1000 + 9), NOW),
            (named.clone(), Some(NOW + 9000))
        );
        // One that has passed when the run ends says nothing of when it goes on.
        assert_eq!(stop(Some("5 hours"), Some(NOW / 1000 - 9), NOW), (named, None));
        assert_eq!(stop(None, None, NOW), (Some("the b".into()), Some(NOW + 2 * HOUR)));
        assert_eq!(stop(None, None, NOW + 3 * HOUR), (None, None));
        assert_eq!(q.stop("claude", None, None, None, NOW), LimitStop::default());
    }

    #[test]
    fn each_window_is_told_of_once_until_it_resets() {
        let (_d, q) = open();
        let mut told = Told::default();
        let mut say = |id: &str, used: Option<f64>, at: u64, reached: bool| {
            let l = Limit { reached: Some(reached), ..limit(id, used, Some(NOW + at)) };
            told.of("Codex", &q.put("codex", None, &l, NOW), NOW)
        };
        assert_eq!(say("a", Some(0.89), HOUR, false), None);
        assert_eq!(
            say("a", Some(0.91), HOUR, false).unwrap(),
            "Codex: 91 % of its plan is used (the a). It resets in 1 h."
        );
        // Neither by another percent nor by the other window's turn.
        assert_eq!(
            say("b", Some(0.996), 50 * HOUR, false).unwrap(),
            "Codex: 99 % of its plan is used (the b). It resets in 2 d 2 h."
        );
        assert_eq!(say("a", Some(0.92), HOUR + 1000, false), None);
        assert_eq!(say("b", Some(0.97), 50 * HOUR, false), None);
        // Reached without a share is reached.
        assert_eq!(
            say("c", None, HOUR / 2, true).unwrap(),
            "Codex: the limit of its plan is reached (the c). It resets in 30 min."
        );
        assert!(say("a", Some(1.0), HOUR, true).is_some());
        assert_eq!(say("a", Some(1.0), HOUR, true), None);
        assert!(say("a", Some(0.95), 6 * HOUR, false).is_some(), "another window has begun");
    }
}
