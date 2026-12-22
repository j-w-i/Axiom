//! Words for whoever reads stderr. Nobody may be there, or may not read: neither holds the host up.
//! The last of them are kept in memory, for `host.report`, and in a file beside the journal, for when
//! there is no host any more to be asked.

use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
};

use axiom_proto::{Logged, limits, now_ms};

use crate::paths::private_options;

/// Most lines that are kept, and bytes of each.
pub const KEPT: usize = 200;
const LINE: usize = 1024;
/// Lines that wait to be written.
const WAITING: usize = 64;
/// Of the file; when it is full it is put aside, in place of the one before it.
const FILE: u64 = 1024 * 1024;
static LAST: Mutex<VecDeque<Logged>> = Mutex::new(VecDeque::new());

enum Said {
    Line(Logged),
    Keep(PathBuf),
}

/// The last lines, the first of them first.
pub fn last() -> Vec<Logged> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
}

pub fn note(mut words: String) {
    limits::clip(&mut words, LINE);
    // One line each, whatever is in it.
    let line = Logged { at: now_ms(), words: words.replace(char::is_control, " ") };
    {
        let mut all = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() == KEPT {
            all.pop_front();
        }
        all.push_back(line.clone());
    }
    say(Said::Line(line));
}

/// From now on it is written to this file too, with what was said before. For the program that is
/// the host, once it holds the data folder.
pub fn keep(file: &Path) {
    say(Said::Keep(file.into()));
}

fn say(what: Said) {
    static TO: OnceLock<Option<SyncSender<Said>>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (tx, rx) = sync_channel::<Said>(WAITING);
        let write = move || {
            let (mut to, mut before) = (None, VecDeque::new());
            for said in rx {
                match said {
                    Said::Keep(file) => {
                        for l in before.drain(..) {
                            let _ = put(&file, &l, FILE);
                        }
                        to = Some(file);
                    }
                    Said::Line(l) => {
                        // First, because stderr may hold this up for good.
                        if let Some(file) = &to {
                            let _ = put(file, &l, FILE);
                        }
                        let _ = writeln!(io::stderr(), "axiom-host: {}", l.words);
                        if to.is_none() {
                            if before.len() == WAITING {
                                before.pop_front();
                            }
                            before.push_back(l);
                        }
                    }
                }
            }
        };
        thread::Builder::new().name("log".into()).spawn(write).ok().map(|_| tx)
    });
    if let Some(to) = to {
        // Full, nobody reads: what is lost here is in `host.status`.
        let _ = to.try_send(what);
    }
}

fn put(path: &Path, l: &Logged, most: u64) -> io::Result<()> {
    let line = format!("{} {}\n", stamp(l.at), l.words);
    if std::fs::metadata(path).is_ok_and(|m| m.len() + line.len() as u64 > most) {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    let mut f: File = private_options().append(true).create(true).open(path)?;
    f.write_all(line.as_bytes())
}

/// As `2026-12-22T04:00:00Z`.
pub fn stamp(at: u64) -> String {
    let t = i64::try_from(at).ok().and_then(|t| jiff::Timestamp::from_millisecond(t).ok());
    t.map_or_else(|| at.to_string(), |t| format!("{t:.0}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_and_the_one_before_it_are_bounded() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("host.log");
        for n in 0..50 {
            put(&p, &Logged { at: 1000, words: format!("line {n}") }, 200).unwrap();
        }
        let old = std::fs::read_to_string(d.path().join("host.log.1")).unwrap();
        let new = std::fs::read_to_string(&p).unwrap();
        assert!(old.len() <= 200 && new.len() <= 200, "{old}{new}");
        assert!(new.ends_with("1970-01-01T00:00:01Z line 49\n"), "{new}");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}
