//! Keeps the computer awake while agents work, if its person wants that: by the system's own program for
//! it, held as long as it is wanted and gone with the host. It holds off only the sleep that comes of
//! nobody touching the computer.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_policy::{PersonsOwn, Place, Unsandboxed};
use axiom_proto::{Awake, Held, StayAwake, WireError};
use axiom_spawn::{Contain, Env, Job, Running, spawn};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncReadExt, sync::Notify};

use crate::{
    connections::{bad, internal},
    paths::private_file,
};

/// How it is done here.
#[derive(Debug, Clone)]
pub struct How {
    /// The system's own program; `None`: there is none that is known.
    pub program: Option<PathBuf>,
    /// Where Linux says what the computer runs on.
    pub power: PathBuf,
    /// Held this long after the last work: the next often follows at once.
    pub after: Duration,
    /// How often it is looked at, also when nothing happens.
    pub every: Duration,
}

impl Default for How {
    fn default() -> Self {
        let program = if cfg!(target_os = "macos") {
            Some("/usr/bin/caffeinate")
        } else if cfg!(target_os = "linux") {
            Some("/usr/bin/systemd-inhibit")
        } else {
            None
        };
        Self {
            program: program.map(PathBuf::from),
            power: "/sys/class/power_supply".into(),
            after: Duration::from_secs(30),
            every: Duration::from_secs(30),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    stay: StayAwake,
}

pub struct Keeper {
    file: PathBuf,
    pub how: How,
    now: Mutex<Awake>,
    pub changed: Notify,
}

const UNKNOWN: &str = "Axiom does not know how on this system";

/// Before anything is held: where nothing could be, that is known.
fn at_rest(how: &How, stay: StayAwake) -> Awake {
    match how.program {
        Some(_) => Awake { stay, held: Held::No, why: None },
        None => Awake { stay, held: Held::Unavailable, why: Some(UNKNOWN.into()) },
    }
}

impl Keeper {
    /// As it was kept. A file that cannot be read is an error: nothing is written over it.
    pub fn open(file: &Path, how: How) -> io::Result<Self> {
        let stay = match std::fs::read_to_string(file) {
            Ok(t) => {
                let k: Kept = serde_json::from_str(&t)
                    .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?;
                k.stay
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => StayAwake::Never,
            Err(e) => return Err(e),
        };
        let now = Mutex::new(at_rest(&how, stay));
        Ok(Self { file: file.into(), how, now, changed: Notify::new() })
    }

    fn lock(&self) -> MutexGuard<'_, Awake> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn now(&self) -> Awake {
        self.lock().clone()
    }

    pub fn set(&self, stay: StayAwake) -> Result<(), WireError> {
        if stay == StayAwake::Unknown {
            return Err(bad("it is never, working or plugged"));
        }
        let mut now = self.lock();
        let text = serde_json::to_string(&Kept { stay }).map_err(internal)?;
        private_file(&self.file, &text).map_err(internal)?;
        // It is tried again.
        *now = at_rest(&self.how, stay);
        drop(now);
        self.changed.notify_waiters();
        Ok(())
    }

    fn is(&self, held: Held, why: Option<String>) {
        let mut now = self.lock();
        (now.held, now.why) = (held, why);
    }
}

/// Fixed, and the host's own. `caffeinate` says of `-s` itself that it holds only while the computer is
/// not on its battery.
fn arguments(stay: StayAwake, mac: bool) -> Vec<String> {
    let me = std::process::id().to_string();
    let all: &[&str] = match (mac, stay) {
        (true, StayAwake::Plugged) => &["-s", "-w", &me],
        (true, _) => &["-i", "-w", &me],
        (false, _) => &[
            "--what=idle:sleep",
            "--who=Axiom",
            "--why=Agents are working",
            "--mode=block",
            "sleep",
            "infinity",
        ],
    };
    all.iter().map(|a| (*a).to_owned()).collect()
}

/// Whether the computer runs on something else than its battery. One that says nothing of a battery has
/// none.
fn plugged(power: &Path) -> bool {
    let word = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_owned();
    let Ok(all) = std::fs::read_dir(power) else { return true };
    let (mut battery, mut line) = (false, false);
    for e in all.flatten().take(64) {
        match word(e.path().join("type")).as_str() {
            // A mouse's, say, is not the computer's.
            "Battery" => battery |= word(e.path().join("scope")) != "Device",
            "Mains" | "USB" => line |= word(e.path().join("online")) == "1",
            _ => {}
        }
    }
    line || !battery
}

/// What holds it, and what it was started for.
struct Holder {
    p: Running,
    stay: StayAwake,
    /// What it has said, of which no more than this is kept.
    said: Vec<u8>,
}
const SAID: usize = 4096;

impl Holder {
    fn start(program: &Path, stay: StayAwake, home: &Path) -> Result<Self, String> {
        if !program.is_file() {
            return Err(format!("{} is not there", program.display()));
        }
        let place = |p: &Path| Place::new(p).map_err(|e| e.to_string());
        let root = place(Path::new("/"))?;
        let path = [place(Path::new("/usr/bin"))?, place(Path::new("/bin"))?];
        let job = Job {
            program: place(program)?,
            args: arguments(stay, cfg!(target_os = "macos")),
            cwd: root.clone(),
            env: Env::new(&path, &place(home).unwrap_or(root.clone()), &root),
            stdin: false,
            contain: Contain::None(Unsandboxed::persons(PersonsOwn::Awake)),
        };
        let p = spawn(job).map_err(|e| e.to_string())?;
        Ok(Self { p, stay, said: Vec::new() })
    }

    /// Until it ends by itself, and what it said then. It may be waited for in parts: what was read
    /// is kept.
    async fn ended(&mut self) -> String {
        // It says nothing while it holds; one that says too much is not listened to for ever.
        while self.said.len() < SAID {
            let Some(e) = self.p.stderr.as_mut() else { break };
            let mut some = [0; 512];
            match e.read(&mut some).await {
                Ok(n) if n > 0 => self.said.extend_from_slice(&some[..n]),
                _ => break,
            }
        }
        self.p.stderr = None;
        let end = self.p.wait().await;
        let words = String::from_utf8_lossy(&self.said).trim().to_owned();
        match (words.is_empty(), end) {
            (false, _) => words,
            (true, Ok(e)) => format!("it ended by itself ({:?})", e.code.or(e.signal)),
            (true, Err(e)) => e.to_string(),
        }
    }
}

/// What the host tells of its work.
pub trait Work: Sync {
    /// Whether anything goes on that does not only wait for a person.
    fn on(&self) -> bool;
    /// Resolves when that may have changed.
    fn changed(&self) -> impl Future<Output = ()> + Send;
    /// Puts on record that it is held, before it is.
    fn record(&self, what: String) -> impl Future<Output = Result<(), String>> + Send;
}

/// For as long as the host serves.
pub async fn keep(k: &Keeper, work: &impl Work, home: &Path) {
    let mut held: Option<Holder> = None;
    let mut last: Option<tokio::time::Instant> = None;
    // It did not work: not tried again until its person chooses anew, or other work begins.
    let mut gave_up = false;
    loop {
        let (moved, set) = (work.changed(), k.changed.notified());
        tokio::pin!(moved, set);
        set.as_mut().enable();
        let stay = k.now().stay;
        let on = work.on();
        if on {
            last = Some(tokio::time::Instant::now());
        } else if last.is_some_and(|l| l.elapsed() >= k.how.after) {
            (last, gave_up) = (None, false);
        }
        let may = match stay {
            StayAwake::Working => true,
            StayAwake::Plugged => cfg!(target_os = "macos") || plugged(&k.how.power),
            _ => false,
        };
        let want = may && last.is_some();
        if held.as_ref().is_some_and(|h| !want || h.stay != stay) {
            held = None;
            k.is(Held::No, None);
        }
        if want && held.is_none() && !gave_up {
            let r = match &k.how.program {
                Some(p) => match work.record(p.display().to_string()).await {
                    Ok(()) => Holder::start(p, stay, home),
                    Err(e) => Err(format!("it cannot be put on record: {e}")),
                },
                None => Err(UNKNOWN.into()),
            };
            match r {
                Ok(h) => {
                    held = Some(h);
                    k.is(Held::Yes, None);
                }
                Err(e) => {
                    gave_up = true;
                    k.is(Held::Unavailable, Some(e));
                }
            }
        }
        let rest = last.map(|l| k.how.after.saturating_sub(l.elapsed()));
        // As soon as it is to be let go of, and not at once again while there is work.
        let nap = rest.filter(|_| !on).unwrap_or(k.how.every).min(k.how.every);
        tokio::select! {
            () = &mut moved => {}
            () = &mut set => gave_up = false,
            () = tokio::time::sleep(nap.max(Duration::from_millis(1))) => {}
            words = until(&mut held) => {
                (held, gave_up) = (None, true);
                k.is(Held::Unavailable, Some(words));
            }
        }
    }
}

async fn until(held: &mut Option<Holder>) -> String {
    match held {
        Some(h) => h.ended().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_a_computer_runs_on() {
        let d = tempfile::tempdir().unwrap();
        let put = |name: &str, all: &[(&str, &str)]| {
            let at = d.path().join(name);
            std::fs::create_dir_all(&at).unwrap();
            for (f, t) in all {
                std::fs::write(at.join(f), format!("{t}\n")).unwrap();
            }
        };
        assert!(plugged(&d.path().join("nothing")), "it does not say");
        assert!(plugged(d.path()), "it has no battery");
        put("mouse", &[("type", "Battery"), ("scope", "Device")]);
        assert!(plugged(d.path()), "a mouse has one");
        put("BAT0", &[("type", "Battery")]);
        assert!(!plugged(d.path()));
        put("AC", &[("type", "Mains"), ("online", "0")]);
        assert!(!plugged(d.path()));
        put("AC", &[("type", "Mains"), ("online", "1")]);
        assert!(plugged(d.path()));
    }

    #[test]
    fn it_is_told_nothing_but_what_is_fixed() {
        let me = std::process::id().to_string();
        assert_eq!(arguments(StayAwake::Working, true), ["-i", "-w", &me]);
        assert_eq!(arguments(StayAwake::Plugged, true), ["-s", "-w", &me]);
        let linux = arguments(StayAwake::Plugged, false);
        assert_eq!(linux, arguments(StayAwake::Working, false));
        assert_eq!(&linux[..2], ["--what=idle:sleep", "--who=Axiom"]);
    }
}
