//! Words for whoever reads stderr. Nobody may be there, or may not read: neither holds the host up.
//! The last of them are kept in memory, for `host.report`.

use std::{
    collections::VecDeque,
    io::Write,
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
};

use axiom_proto::{Logged, limits, now_ms};

/// Most lines that are kept, and bytes of each.
pub const KEPT: usize = 200;
const LINE: usize = 1024;
static LAST: Mutex<VecDeque<Logged>> = Mutex::new(VecDeque::new());

/// The last lines, the first of them first.
pub fn last() -> Vec<Logged> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
}

pub fn note(words: String) {
    {
        let mut words = words.clone();
        limits::clip(&mut words, LINE);
        let mut all = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() == KEPT {
            all.pop_front();
        }
        all.push_back(Logged { at: now_ms(), words });
    }
    static TO: OnceLock<Option<SyncSender<String>>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (tx, rx) = sync_channel::<String>(64);
        let write = move || {
            for line in rx {
                // One line each, whatever is in it.
                let line = line.replace(char::is_control, " ");
                let _ = writeln!(std::io::stderr(), "axiom-host: {line}");
            }
        };
        thread::Builder::new().name("log".into()).spawn(write).ok().map(|_| tx)
    });
    if let Some(to) = to {
        // Full, nobody reads: what is lost here is in `host.status`.
        let _ = to.try_send(words);
    }
}
