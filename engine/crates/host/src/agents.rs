//! Agents of this host: how they are set up, what they run on, where they work, and who is asked.

use std::{
    collections::{HashMap, HashSet, VecDeque, hash_map},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};

use axiom_policy::{
    Access, Budget, Caps, Keep, Net, NotAnswered, Place, Policy, Reach, Tools,
    audit::{Containment, Entry},
    rules::Source,
};
use axiom_proto::{
    AgentId, AgentState, Body, ErrorCode, Execution, HarnessInfo, Hears, ItemId, LimitStop,
    Outcome, RunId, SessionId, Why, WireError, limits, now_ms,
};
use axiom_tools::{Output, Site, browse};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

use crate::{
    catalogue::Catalogue,
    connections::{self, Connections},
    copies::Copies,
    delegated,
    desk::Desk,
    mcp,
    paths::{Paths, private_dir, private_file},
    programs::{How, Programs, Said},
    questions::Questions,
    quota::Quota,
    said::{Deed, Ended, Refused, Say, Word},
    session::{self, Session},
    standing::Standing,
    store::Store,
};

/// How an agent is set up, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub name: String,
    pub execution: Execution,
    pub access: axiom_proto::Access,
    /// The folder it works in: real, without links.
    pub workspace: String,
    /// Of an agent of Axiom's own loop: what of the workspace's words for agents a person had read
    /// and wanted followed (T6). Kept as it was, so that a session of before is read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<Value>,
    /// Of a delegated agent: the folder's own settings for its program may take effect.
    #[serde(default)]
    pub trust: bool,
    /// Of a delegated agent: what to go on with.
    #[serde(default)]
    pub resume: Option<String>,
    /// Of a delegated agent: its program has run.
    #[serde(default)]
    pub began: bool,
    /// Of one that was brought in (decision 0026), until it is gone on with here: what it was read
    /// from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brought: Option<Earlier>,
    /// It works in a copy of the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<Apart>,
    /// Of an agent of Axiom's own loop: its conversation began as another's (decision 0015, which
    /// 0023 reversed). Kept as it was, so that a session of before is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Origin>,
    /// Of an agent of Axiom's own loop: it only read, and handed in a plan; the last it handed in.
    /// Kept as they were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<ItemId>,
    /// The agent of this session that started it; none where a person added it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<AgentId>,
}

/// Whose conversation, and how many turns of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub agent: AgentId,
    pub turns: u64,
}

/// The program's own file of a conversation, below the folder it keeps them in, and how it stood when
/// it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Earlier {
    pub file: String,
    pub size: u64,
    /// Milliseconds.
    pub changed: u64,
}

/// Of which folder, and whether there is one yet: then that is its workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Apart {
    pub folder: String,
    pub made: bool,
}

/// Of why a person said no.
const WORDS: usize = 4096;
/// Agents of one session.
pub const MOST: usize = 64;
/// What may wait for an agent that is at work.
pub const INBOX: usize = 32;
/// How long what an agent began may take to end.
const STILL: Duration = Duration::from_secs(15);
/// Sessions whose agents are remembered beyond what the journal has.
const PARTIES: usize = 1000;
/// Sessions whose folders programs are not taken from.
const WORKSPACES: u32 = 10_000;

#[derive(Default)]
struct Party {
    desk: Desk,
    /// What its agents want to know. Another desk: nothing is allowed there.
    questions: Questions,
    agents: HashMap<AgentId, Arc<Slot>>,
    /// Counts who has joined: those that can reach the others are told (`peers::news`).
    roster: watch::Sender<u64>,
}

/// An agent while the host runs.
#[derive(Default)]
pub struct Slot {
    browser: browse::Slot,
    /// The run it is in, and how to speak to it.
    live: Arc<tokio::sync::Mutex<Live>>,
    keys: Mutex<VecDeque<(String, Value)>>,
    /// What its last runs came to.
    pub last: watch::Sender<Option<Arc<Finished>>>,
    /// Who began its run, from the session's own agent down, and itself.
    pub chain: Mutex<Vec<AgentId>>,
    /// Runs of others it has told something, whose end it has not been told. As the journal has them,
    /// once it has been in a run.
    pub owed: Mutex<HashMap<RunId, Debt>>,
    /// How often it was stopped, under the lock of `owed`.
    stops: AtomicU32,
    /// The journal has been asked.
    owes: tokio::sync::OnceCell<()>,
    /// Runs of it that others' ends began, since a person spoke to it.
    pub wakes: AtomicU32,
    /// Who it waits for now.
    pub waits: Mutex<Vec<AgentId>>,
    /// Held while it is decided what of what waits is told it: nothing is taken back meanwhile.
    pub telling: tokio::sync::Mutex<()>,
    /// Held from when something is in the journal until it is kept that it waits: before that nobody
    /// can tell it from something that was lost. Taken after `telling`, if both are.
    pub saying: tokio::sync::Mutex<()>,
    /// What waits until the turn that is on is over. Only while the host runs: over a restart all
    /// that waits goes with what is said next.
    later: Mutex<HashSet<ItemId>>,
    /// What its program does with what is said while it works, as the journal has it from this host.
    pub hears: Mutex<Option<Hears>>,
    /// What its session was last told of it.
    pub standing: Standing,
    /// What others wait for a person for, that it was told of: each once.
    pub heard_of: Mutex<HashSet<String>>,
    /// Of a delegated agent: what it said last in this run.
    pub said: Mutex<String>,
    /// Of a delegated agent: its program, if it runs.
    pub attempt: tokio::sync::Mutex<Option<mpsc::Sender<delegated::Turn>>>,
    /// Programs of its that have not ended, also those nobody speaks to any more.
    pub stays: watch::Sender<usize>,
    /// Its program that was started last: what it runs, as `job.list` shows it.
    program: Mutex<Option<Program>>,
    /// What Axiom has to tell it before the next thing it is told; the last of it.
    note: Mutex<Option<String>>,
}

/// A program, as it was started.
struct Program {
    name: String,
    began: std::time::Instant,
    processes: axiom_harness::Processes,
}

/// What an agent's program runs now, for its person to see.
pub struct Running {
    pub session: SessionId,
    pub agent: AgentId,
    /// The program's.
    pub name: String,
    /// Seconds since it began.
    pub age: u64,
    /// Its processes, the first one first.
    pub processes: Vec<u32>,
}

/// Something an agent is owed.
#[derive(Debug, Clone)]
pub struct Debt {
    pub child: AgentId,
    /// The telling began the run: it is stopped with who told it (SI-24). One that was on, begun by
    /// a person or by another agent, is theirs. Not in the journal: no run outlives its host.
    pub began: bool,
    /// What it was told in a run that was on, and how that begins: until it is heard, it can be
    /// taken back.
    pub said: Vec<(ItemId, String)>,
    /// What it came to, if that is known from the journal.
    pub ended: Option<Arc<Finished>>,
}

/// Runs that followed one another, and what they came to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finished {
    pub runs: Vec<RunId>,
    pub outcome: Outcome,
    pub error: Option<String>,
    /// It failed because what it runs on is spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitStop>,
    /// What it said last.
    pub text: String,
}

/// Who holds a key, which opens the tool `agent`.
#[derive(Debug, Clone)]
pub struct Holder {
    pub session: SessionId,
    pub agent: AgentId,
}

/// A key that is good until this is dropped.
pub struct Grant {
    agents: Arc<Agents>,
    key: String,
    pub file: PathBuf,
}
impl Drop for Grant {
    fn drop(&mut self) {
        let mut all = self.agents.grants.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.key);
        let _ = std::fs::remove_file(&self.file);
    }
}

/// How an agent reaches the others of its session. Given by the host once it runs.
pub trait Switch: Send + Sync {
    fn tell(
        self: Arc<Self>,
        session: SessionId,
        agent: AgentId,
        told: Told,
    ) -> Pin<Box<dyn Future<Output = Result<Took, WireError>> + Send>>;
    fn stop(&self, run: &RunId);
    /// Whether it is on.
    fn on(&self, run: &RunId) -> bool;
    /// Says something to an agent as its person does. Under the same `key` it is said once.
    fn say(
        self: Arc<Self>,
        session: SessionId,
        agent: AgentId,
        text: String,
        key: String,
    ) -> Pin<Box<dyn Future<Output = Result<(), WireError>> + Send>>;
    /// An agent's program works by itself: a run for it, that can be stopped as any, or why not.
    fn goes_on(
        self: Arc<Self>,
        session: SessionId,
        agent: AgentId,
    ) -> Pin<Box<dyn Future<Output = Result<RunId, WireError>> + Send>>;
    /// Adds an agent to the session, as a person would.
    fn add(
        self: Arc<Self>,
        session: SessionId,
        new: New,
    ) -> Pin<Box<dyn Future<Output = Result<AgentId, WireError>> + Send>>;
}

/// An agent to be added to a session: by a person, or by another agent of it (`parent`).
pub struct New {
    pub name: String,
    pub execution: Execution,
    pub access: axiom_proto::Access,
    pub trust: bool,
    pub apart: bool,
    pub parent: Option<AgentId>,
}

/// Where what one agent said to another went.
pub struct Took {
    pub run: RunId,
    /// In a run that was on: where it waits to be heard. Otherwise it began the run.
    pub item: Option<ItemId>,
}

/// What one agent says to another.
#[derive(Debug, Clone)]
pub struct Told {
    pub by: String,
    pub text: String,
    /// The agents from the session's own to the one that says it.
    pub chain: Vec<AgentId>,
}

impl Setup {
    /// The folder its work is for, wherever it works.
    pub fn folder(&self) -> &str {
        self.apart.as_ref().map_or(&self.workspace, |a| &a.folder)
    }

    /// It ran in Axiom's own loop, which decision 0023 removed: its session is read, and it cannot
    /// be spoken to.
    pub fn of_the_loop(&self) -> bool {
        self.execution.harness == LOOP
    }
}

/// The harness of Axiom's own loop, in sessions of before.
pub const LOOP: &str = "axiom";
/// Why an agent of it is not spoken to.
pub const NO_LOOP: &str = "this agent ran in Axiom's own loop, which is no more (decision 0023): what it did can be read, and it cannot be spoken to; add another agent";

impl Slot {
    pub fn later(&self) -> MutexGuard<'_, HashSet<ItemId>> {
        self.later.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it asks of its browser (decision 0021), by its program, through Axiom's MCP server.
    pub async fn browse(&self, act: browse::Act) -> Output {
        self.browser.act(act).await
    }

    /// The processes of its program that runs now, whose servers are its own.
    pub fn runs_in(&self, name: &str, p: axiom_harness::Processes) {
        let began = std::time::Instant::now();
        *self.program.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Program { name: name.to_owned(), began, processes: p.clone() });
        self.browser.theirs(std::sync::Arc::new(move || p.now()));
    }

    /// What Axiom has to tell it, or that it has been told.
    pub fn note(&self, text: Option<String>) -> Option<String> {
        std::mem::replace(&mut *self.note.lock().unwrap_or_else(PoisonError::into_inner), text)
    }

    /// Whether it is in a run, or one is about to begin.
    pub fn working(&self) -> bool {
        self.live.try_lock().map_or(true, |l| l.as_ref().is_some_and(|n| !n.tx.is_closed()))
    }

    /// Nobody uses it, or is about to, and nothing runs in it.
    fn idle(self: &Arc<Self>) -> bool {
        Arc::strong_count(self) == 1
            && self.live.try_lock().is_ok_and(|l| l.is_none())
            && !self.browser.open()
            && self.owed.lock().is_ok_and(|o| o.is_empty())
            && self.note.lock().is_ok_and(|n| n.is_none())
            && self.attempt.try_lock().is_ok_and(|a| a.as_ref().is_none_or(|a| a.is_closed()))
    }
}

/// Forgetting costs no more than asking, and reading, once more.
fn forget_idle(all: &mut HashMap<SessionId, Party>) {
    all.retain(|_, p| !p.questions.none() || !p.agents.values().all(Slot::idle));
}

type Live = Option<Now>;

/// The run an agent is in.
struct Now {
    run: RunId,
    tx: mpsc::Sender<Word>,
    cancel: watch::Receiver<bool>,
    /// Something was said after a person stopped it: that begins another.
    late: bool,
}

/// Prompts whose names are remembered.
const KEYS: usize = 64;

pub struct Agents {
    pub connections: Arc<Connections>,
    parties: Mutex<HashMap<SessionId, Party>>,
    audit: tokio::sync::Mutex<Option<Entry>>,
    pub switch: OnceLock<Weak<dyn Switch>>,
    /// Runs the end of the host stops, and no person: they are cut short.
    pub cut: OnceLock<HashSet<RunId>>,
    /// What opens the tool `agent` for an installed program, while its attempt lives.
    grants: Mutex<HashMap<String, Holder>>,
    data: PathBuf,
    /// The program that gives installed programs the tool `agent`: the host's own.
    bridge: Option<Place>,
    home: Option<PathBuf>,
    own: Vec<PathBuf>,
    scratch: PathBuf,
    pub programs: Programs,
    pub catalogue: Catalogue,
    /// How much of each account's plan is used.
    pub quota: Arc<Quota>,
    rules: PathBuf,
    pub copies: Copies,
    /// Repositories a person has git at work in (decision 0018).
    pub repositories: crate::repos::Locks,
}

pub fn bad(words: impl Into<String>) -> WireError {
    WireError::new(ErrorCode::BadRequest, words)
}
fn internal(words: impl std::fmt::Display) -> WireError {
    WireError::new(ErrorCode::Internal, words.to_string())
}

impl Agents {
    pub fn new(
        connections: Arc<Connections>,
        paths: &Paths,
        home: Option<PathBuf>,
        scratch: PathBuf,
        programs: Programs,
        bridge: Option<PathBuf>,
        endpoint: &str,
    ) -> Self {
        let mut own = vec![paths.data.clone()];
        // Its socket may be elsewhere, where names are shorter.
        own.extend(Path::new(endpoint).parent().map(Path::to_path_buf));
        Self {
            connections,
            parties: Mutex::default(),
            audit: tokio::sync::Mutex::default(),
            switch: OnceLock::new(),
            cut: OnceLock::new(),
            grants: Mutex::default(),
            data: paths.data.clone(),
            bridge: bridge.and_then(|b| real_file(&b)),
            copies: Copies::new(&paths.data, home.as_deref()),
            home,
            own,
            scratch,
            programs,
            catalogue: Catalogue::open(&paths.data.join("models.json")),
            quota: Arc::new(Quota::open(&paths.data.join("quota.json"))),
            rules: paths.data.join("policy.toml"),
            repositories: Default::default(),
        }
    }

    fn parties(&self) -> MutexGuard<'_, HashMap<SessionId, Party>> {
        self.parties.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn party<T>(&self, s: &SessionId, f: impl FnOnce(&mut Party) -> T) -> T {
        let mut all = self.parties();
        if all.len() >= PARTIES && !all.contains_key(s) {
            forget_idle(&mut all);
        }
        f(all.entry(s.clone()).or_default())
    }

    /// Whether the end of the host stops this run, and nobody asked for that.
    pub fn cut_short(&self, run: &RunId) -> bool {
        self.cut.get().is_some_and(|all| all.contains(run))
    }

    /// Somebody joined the session.
    pub fn joined(&self, s: &SessionId) {
        self.party(s, |p| p.roster.send_modify(|n| *n += 1));
    }

    /// Whenever somebody joins the session.
    pub fn roster(&self, s: &SessionId) -> watch::Receiver<u64> {
        self.party(s, |p| p.roster.subscribe())
    }

    pub fn desk(&self, s: &SessionId) -> Desk {
        self.party(s, |p| p.desk.clone())
    }

    /// Whether an agent of any session waits to know something.
    pub fn wonder(&self) -> bool {
        self.parties().values().any(|p| !p.questions.none())
    }

    pub fn questions(&self, s: &SessionId) -> Questions {
        self.party(s, |p| p.questions.clone())
    }

    pub fn slot(&self, s: &SessionId, a: &AgentId) -> Arc<Slot> {
        let slot = self.party(s, |p| p.agents.entry(a.clone()).or_default().clone());
        // Its browser's profile is Axiom's own, one for each agent of each session (decision 0021).
        let dir = self.data.join("browsers").join(plain(&s.0)).join(plain(&a.0));
        if let Ok(profile) = Place::new(plain_verbatim(dir)) {
            let usual = ["/usr/bin", "/bin"].iter().filter_map(|p| Place::new(p).ok()).collect();
            let home = self.home.as_deref().and_then(|h| real(h).ok());
            slot.browser.place(browse::Where { profile, path: usual, home });
        }
        slot
    }

    /// The agents this host has had to do with, in every session.
    pub fn known(&self) -> Vec<(SessionId, AgentId, Arc<Slot>)> {
        let all = self.parties();
        let of = |(s, p): (&SessionId, &Party)| {
            let s = s.clone();
            let one = |(a, slot): (&AgentId, &Arc<Slot>)| (s.clone(), a.clone(), slot.clone());
            p.agents.iter().map(one).collect::<Vec<_>>()
        };
        all.iter().flat_map(of).collect()
    }

    /// The browsers agents have open, in every session this host has open.
    pub async fn browsers(&self) -> Vec<axiom_proto::BrowserInfo> {
        let all = self.known();
        #[cfg(unix)]
        {
            let mut out = Vec::new();
            for (session, agent, slot) in all {
                if let Some(b) = slot.browser.current().await {
                    let v = b.view().borrow().clone();
                    let (url, title, person) = (v.url, v.title, v.person);
                    out.push(axiom_proto::BrowserInfo { session, agent, url, title, person });
                }
            }
            out
        }
        #[cfg(not(unix))]
        {
            drop(all);
            Vec::new()
        }
    }

    /// An agent's browser; started, if `start`, when there is none.
    #[cfg(unix)]
    pub async fn browser(
        &self,
        s: &SessionId,
        a: &AgentId,
        start: bool,
    ) -> Result<Arc<axiom_browser::Browser>, WireError> {
        let none = || WireError::new(ErrorCode::NotFound, "that agent has no browser open");
        let slot = self.parties().get(s).and_then(|p| p.agents.get(a).cloned()).ok_or_else(none)?;
        if !start {
            return slot.browser.current().await.ok_or_else(none);
        }
        let slot = self.slot(s, a);
        slot.browser.get().await.map_err(bad)
    }

    /// An agent's browser ends.
    pub async fn close_browser(&self, s: &SessionId, a: &AgentId) {
        let slot = self.parties().get(s).and_then(|p| p.agents.get(a).cloned());
        if let Some(slot) = slot {
            slot.browser.end().await;
        }
    }

    pub fn answer(
        &self,
        s: &SessionId,
        r: &axiom_proto::RequestId,
        a: axiom_proto::Answer,
        digest: &str,
        words: Option<String>,
    ) -> Result<(), WireError> {
        let gone = |e: NotAnswered| {
            let code =
                if e == NotAnswered::Gone { ErrorCode::NotFound } else { ErrorCode::BadRequest };
            WireError::new(code, e.to_string())
        };
        if let Some(words) = words {
            if a != axiom_proto::Answer::Deny {
                return Err(bad("a reason goes with a no"));
            }
            if limits::text_len(&words) > WORDS {
                return Err(bad("a reason has at most 4096 bytes"));
            }
            return self.desk(s).deny(r, words).map_err(gone);
        }
        let a = match a {
            axiom_proto::Answer::Once => axiom_policy::Answer::Once,
            axiom_proto::Answer::Session => axiom_policy::Answer::Session,
            axiom_proto::Answer::Deny => axiom_policy::Answer::Deny,
        };
        self.desk(s).answer(r, a, digest).map_err(gone)
    }

    /// Checks what an agent is to be, and says it as it will be kept.
    pub fn setup(&self, s: Setup, written: &Reach) -> Result<Setup, WireError> {
        let Setup { name, mut execution, access, workspace, instructions, trust, .. } = s;
        // No harness said: a model of an account runs in the one chosen for that (decision 0023),
        // and is kept as that: who runs it is never hidden (PR-12).
        if execution.harness.is_empty() && execution.connection.is_some() {
            execution.harness = self.programs.chosen();
        }
        if execution.harness.is_empty() || execution.harness == LOOP {
            return Err(bad(
                "Axiom runs no model itself any more: an account's model runs in the harness \
                 chosen in Settings, and a program's in that program",
            ));
        }
        let (resume, began, apart, from, parent) = (s.resume, s.began, s.apart, s.from, s.parent);
        let (plan, planned) = (s.plan, s.planned.filter(|_| s.plan));
        if name.trim().is_empty() || limits::text_len(&name) > 200 {
            return Err(bad("an agent's name has between 1 and 200 bytes"));
        }
        let known = self
            .programs
            .known_as(&execution.harness)
            .ok_or_else(|| bad("this host does not know the harness"))?;
        // A program's own models are of no provider of Axiom's; an account's are.
        let mut provider = None;
        match (&execution.connection, known.runs) {
            // A model of an account of Axiom's, which it runs (decision 0023).
            (Some(c), Some(runs)) => {
                let m = execution.model.as_deref().ok_or_else(|| bad("say which model"))?;
                let a = self.connections.given(c, m)?;
                if !runs.runs(&a.route) {
                    return Err(bad(format!("{} cannot run this provider's models", known.name)));
                }
                provider =
                    self.connections.list().into_iter().find(|k| &k.id == c).map(|k| k.provider);
            }
            (Some(c), None) => {
                if connections::provider_of(&execution.harness).is_none() {
                    return Err(bad("this harness has one account: its own sign-in"));
                }
                self.connections.account(c, &execution.harness)?;
            }
            (None, _) => {}
        }
        if execution.environment.is_some() {
            // One that was set up to work with Axiom's tools in place of its own (decision 0017)
            // is not started with its own instead: it would be held back by something else.
            return Err(bad("a program works with its own tools only; add another agent"));
        }
        let workspace = real(Path::new(&workspace))?.to_string();
        let execution = Execution { provider, ..execution };
        let setup = Setup {
            name,
            execution,
            access,
            workspace,
            instructions,
            trust,
            resume,
            began,
            brought: s.brought,
            apart,
            from,
            plan,
            planned,
            parent,
        };
        let site = self.site(&setup, &AgentId("check".into()), false)?;
        // What no sandbox would let anybody work in, no program works in either.
        works_in(&site)?;
        let path = self.looked_in(&site.path)?;
        let how = self.how(&setup)?;
        known
            .check(&setup, &how, site.access, site.workspace.clone(), &path, written)
            .map_err(bad)?;
        Ok(setup)
    }

    /// For the host's own look at a folder: as an agent that only looks.
    pub fn looking(&self, workspace: &str, who: &AgentId) -> Result<Site, WireError> {
        let s = Setup {
            name: String::new(),
            execution: Execution::default(),
            access: axiom_proto::Access::Read,
            workspace: real(Path::new(workspace))?.to_string(),
            instructions: vec![],
            trust: false,
            resume: None,
            began: false,
            brought: None,
            apart: None,
            from: None,
            plan: false,
            planned: None,
            parent: None,
        };
        self.site(&s, who, true)
    }

    /// Where a program keeps what is its own, of one account of it: where it says it does if nobody
    /// tells it otherwise, which Axiom never does for the person's first (decision 0026). None: it is
    /// not there.
    pub fn keeps(&self, harness: &str, account: Option<&str>) -> Result<Option<Place>, WireError> {
        let at = match (account, harness) {
            (Some(a), _) => self.connections.account(a, harness)?,
            (None, "claude" | "codex") => {
                let home = self.home.as_deref().ok_or_else(|| bad("there is no home folder"))?;
                home.join(format!(".{harness}"))
            }
            (None, _) => return Ok(None),
        };
        if !at.is_dir() {
            return Ok(None);
        }
        real(&at).map(Some)
    }

    /// What agents' programs run now, in every session this host has open (W-38).
    pub fn running(&self) -> Vec<Running> {
        let all = self.parties();
        let mut out = Vec::new();
        for (session, p) in all.iter() {
            for (agent, slot) in &p.agents {
                let program = slot.program.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(program) = program.as_ref() else { continue };
                let processes = program.processes.now();
                if !processes.is_empty() {
                    out.push(Running {
                        session: session.clone(),
                        agent: agent.clone(),
                        name: program.name.clone(),
                        age: program.began.elapsed().as_secs(),
                        processes,
                    });
                }
            }
        }
        out
    }

    /// Where a person's own editors are looked for (decision 0019).
    pub fn editors(&self, written: Reach) -> Result<crate::editor::Where, WireError> {
        let home = self.home.as_deref().ok_or_else(|| bad("there is no home folder"))?;
        let home = real(home)?;
        let path = self.looked_in(&axiom_tools::system(&home).0)?;
        let tmp =
            Place::new(plain_verbatim(std::env::temp_dir())).map_err(|e| bad(e.to_string()))?;
        let apps = vec![PathBuf::from("/Applications"), home.as_path().join("Applications")];
        Ok(crate::editor::Where { path, home, written, tmp, apps })
    }

    /// Nothing is kept of a session that is no more, but for what is on the drive.
    pub fn forget(&self, s: &SessionId) {
        self.parties().remove(s);
    }

    /// Removes what agents of a deleted session had: copies, what is known of them, browsers'
    /// profiles and their own folders. It may have been begun before, and be gone in part.
    pub async fn erase(self: &Arc<Self>, s: &SessionId, of: Vec<AgentId>) -> Result<(), WireError> {
        self.copies.erase(s, of.clone()).await?;
        let browsers = self.data.join("browsers").join(plain(&s.0));
        // No name for a folder would be the folder of all of them.
        let names = || of.iter().map(|a| plain(&a.0)).filter(|a| !a.is_empty());
        let mut all: Vec<_> = names().map(|a| browsers.join(a)).collect();
        all.extend(names().map(|a| self.scratch.join(a)));
        tokio::task::spawn_blocking(move || {
            for d in all {
                removed(std::fs::remove_dir_all(d))?;
            }
            // Only if it is empty.
            let _ = std::fs::remove_dir(browsers);
            Ok(())
        })
        .await
        .map_err(internal)?
    }

    /// Programs of delegated agents end.
    pub async fn end(&self) {
        let slots: Vec<Arc<Slot>> = {
            let all = self.parties();
            // Those that are still open hold their session.
            all.values().for_each(|p| p.questions.end());
            all.values().flat_map(|p| p.agents.values().cloned()).collect()
        };
        for s in slots {
            *s.attempt.lock().await = None;
            s.browser.end().await;
        }
    }

    /// Where programs of the person's own are looked for.
    fn looked_in(&self, usual: &[Place]) -> Result<Vec<Place>, WireError> {
        match &self.programs.looked_in {
            Some(p) => p.iter().map(|p| real(p)).collect(),
            None => Ok(usual.to_vec()),
        }
    }

    /// Everything agents may write to: every session's folder, and their own.
    pub async fn written(&self, store: &Store) -> Result<Reach, WireError> {
        let all = store.sessions(WORKSPACES, 0).await.map_err(internal)?;
        // Not those where no agent works: nothing of an agent writes there.
        let keep = self.keep().ok();
        let worked = |w: &Place| keep.as_ref().is_none_or(|k| k.refuses(w).is_none());
        let folders = all
            .into_iter()
            .filter_map(|s| s.workspace)
            .filter_map(|w| Place::new(w).ok())
            .filter(worked);
        let own = Place::new(plain_verbatim(self.scratch.clone())).ok();
        let copies = self.copies.root().and_then(|r| real(&r).ok());
        Ok(Reach::of(folders.chain(own).chain(copies)))
    }

    pub fn harnesses(&self, written: &Reach) -> Result<Vec<HarnessInfo>, WireError> {
        let home = self.home.as_deref().ok_or_else(|| bad("there is no home folder"))?;
        let path = self.looked_in(&axiom_tools::system(&real(home)?).0)?;
        let chosen = self.programs.chosen();
        let one = |k: delegated::Known| {
            let mut i = k.info(&self.programs.how(&k.id, None)?, &path, written);
            i.chosen = !i.runs.is_empty() && i.id == chosen;
            Ok(i)
        };
        self.programs.known().into_iter().map(one).collect()
    }

    /// What a person says of how a program is started.
    pub fn program(&self, s: Said, written: &Reach) -> Result<String, WireError> {
        if let (Some(a), Some(h)) = (&s.account, &s.harness) {
            self.connections.account(a, h)?;
        }
        self.programs.set(s, written)
    }

    /// How an agent's program is started.
    fn how(&self, s: &Setup) -> Result<How, WireError> {
        self.programs.how(&s.execution.harness, s.execution.connection.as_deref())
    }

    /// What is kept from every agent (SI-12).
    fn keep(&self) -> Result<Keep, WireError> {
        let home = self.home.as_deref().ok_or_else(|| bad("there is no home folder"))?;
        let own = self.own.iter().filter_map(|o| real(o).ok()).collect();
        Ok(Keep::new(real(home)?, own))
    }

    /// An agent's scratch folder. `make`: it is there.
    pub fn scratch_of(&self, agent: &AgentId, make: bool) -> Result<Place, WireError> {
        // By its long name, on a system where folders have two.
        private_dir(&self.scratch).map_err(internal)?;
        let scratch =
            real(&self.scratch)?.join(&plain(&agent.0)).map_err(|e| bad(e.to_string()))?;
        if make {
            private_dir(scratch.as_path()).map_err(internal)?;
            // The agent writes there, and could have put a link in its place: what it may write
            // would be what that leads to.
            if real(scratch.as_path())? != scratch {
                return Err(bad("the agent's own folder leads elsewhere"));
            }
        }
        Ok(scratch)
    }

    /// Where an agent works and what it may. `make`: with its scratch folder.
    fn site(&self, s: &Setup, agent: &AgentId, make: bool) -> Result<Site, WireError> {
        let access = match s.access {
            axiom_proto::Access::Read => Access::Read,
            axiom_proto::Access::Ask => Access::Ask,
            axiom_proto::Access::Work => Access::Work,
            axiom_proto::Access::Unknown => return Err(bad("the access is not known")),
        };
        let keep = self.keep()?;
        let home = keep.home().clone();
        let workspace = real(Path::new(&s.workspace))?;
        if workspace.as_str() != s.workspace {
            return Err(bad("the workspace leads elsewhere now"));
        }
        let scratch = self.scratch_of(agent, make)?;
        let (path, system) = axiom_tools::system(&home);
        let write =
            if access == Access::Read { Reach::none() } else { Reach::of([workspace.clone()]) };
        // The rules are the folder's, also where one works in a copy of it.
        let policy = self.policy(&real(Path::new(s.folder()))?)?;
        Ok(Site {
            caps: Caps {
                read: Reach::of([workspace.clone(), scratch.clone()]),
                write,
                net: Net::none(),
                web: true,
                run: true,
                tools: Tools::All,
                budget: Budget::default(),
            },
            workspace,
            keep,
            access,
            policy,
            system,
            scratch,
            path,
            chain: vec![agent.clone()],
        })
    }

    /// What a harness is started with to run an account's model, its files written: its state in a
    /// folder of Axiom's own for that harness, out of every workspace (decision 0023).
    fn give(
        &self,
        runs: axiom_harness::given::Runs,
        harness: &str,
        account: &axiom_harness::given::Account,
        access: Access,
        agent: &AgentId,
    ) -> Result<axiom_harness::given::Given, WireError> {
        let dir = self.data.join("harnesses");
        private_dir(&dir).map_err(internal)?;
        let home = dir.join(plain(harness));
        private_dir(&home).map_err(internal)?;
        let home = real(&home)?;
        let g = runs.give(account, access, &home, &plain(&agent.0)).map_err(bad)?;
        for (at, text) in &g.files {
            // Below the home, which is private already.
            let mut parent = at.as_path().to_path_buf();
            parent.pop();
            std::fs::create_dir_all(&parent).map_err(internal)?;
            private_dir(&parent).map_err(internal)?;
            private_file(at.as_path(), text).map_err(internal)?;
        }
        Ok(g)
    }

    /// In the agent's own folder, where it is shown the folder's side of a clash.
    pub fn beside(&self, agent: &AgentId) -> Result<Place, WireError> {
        private_dir(&self.scratch).map_err(internal)?;
        let mut at = real(&self.scratch)?;
        for n in [plain(&agent.0).as_str(), "project"] {
            at = at.join(n).map_err(|e| bad(e.to_string()))?;
            private_dir(at.as_path()).map_err(internal)?;
            if real(at.as_path())? != at {
                return Err(bad("the agent's own folder leads elsewhere"));
            }
        }
        // What was there the last time is not this time's.
        std::fs::remove_dir_all(at.as_path()).map_err(internal)?;
        private_dir(at.as_path()).map_err(internal)?;
        Ok(at)
    }

    /// The person's rules and the workspace's, which only narrow them (SI-5). Rules that cannot be
    /// understood stop everything: one of them might have been the one that denies.
    fn policy(&self, workspace: &Place) -> Result<Policy, WireError> {
        let read = |p: &Path| match std::fs::read_to_string(p) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(bad(format!("{}: {e}", p.display()))),
        };
        let mut policy = Policy::default();
        if let Some(t) = read(&self.rules)? {
            policy = policy.and(
                Policy::parse(&t, Source::Person).map_err(|e| bad(format!("policy.toml: {e}")))?,
            );
        }
        let place = workspace.join(".axiom/policy.toml").map_err(|e| bad(e.to_string()))?;
        match axiom_tools::fs::find(std::slice::from_ref(workspace), &place) {
            Ok(spot) if spot.kind == axiom_tools::fs::Kind::Missing => {}
            Ok(spot) => {
                let c = spot.read(256 * 1024).map_err(|e| bad(e.to_string()))?;
                let t = String::from_utf8(c.bytes)
                    .map_err(|_| bad("the workspace's rules are not text"))?;
                let p = Policy::parse(&t, Source::Workspace)
                    .map_err(|e| bad(format!("the workspace's .axiom/policy.toml: {e}")))?;
                policy = policy.and(p);
            }
            Err(axiom_tools::fs::FsError::Missing(_)) => {}
            Err(e) => return Err(bad(e.to_string())),
        }
        Ok(policy)
    }

    /// A key for one agent's program, and the file that holds it. Both go with what is returned.
    pub fn grant(
        self: &Arc<Self>,
        s: &SessionId,
        a: &AgentId,
        scratch: &Place,
    ) -> Result<Grant, String> {
        let mut b = [0u8; 32];
        axiom_proto::random(&mut b)?;
        let key: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let file = scratch.as_path().join(format!("peer-{}.json", &key[..12]));
        let way = mcp::Way { data: self.data.clone(), grant: key.clone() };
        let text = serde_json::to_string(&way).map_err(|e| e.to_string())?;
        private_file(&file, &text).map_err(|e| e.to_string())?;
        self.grants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone(), Holder { session: s.clone(), agent: a.clone() });
        Ok(Grant { agents: self.clone(), key, file })
    }

    /// Whose key it is.
    pub fn granted(&self, key: &str) -> Option<Holder> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner).get(key).cloned()
    }

    /// Adds to the audit record (SI-23).
    pub async fn record(
        &self,
        store: &Store,
        session: &SessionId,
        d: Deed,
        containment: Containment,
    ) -> axiom_journal::Result<()> {
        let mut last = self.audit.lock().await;
        if last.is_none()
            && let Some(t) = store.last_audit().await?
        {
            *last = Some(serde_json::from_str(&t)?);
        }
        let mut subject = d.subject;
        limits::clip(&mut subject, limits::VALUE);
        let e = Entry {
            seq: 0,
            at: now_ms(),
            session: session.clone(),
            workspace: d.workspace,
            chain: d.chain,
            tool: d.tool,
            subject,
            decision: d.decision,
            rules: d.rules,
            answered: d.answered,
            containment,
            before: String::new(),
            digest: String::new(),
        }
        .after(last.as_ref());
        let text = serde_json::to_string(&e)?;
        match store.put_audit(e.seq, text).await {
            Ok(()) => {
                *last = Some(e);
                Ok(())
            }
            Err(err) => {
                // Whether it was written is not known: looked up before the next.
                *last = None;
                Err(err)
            }
        }
    }
}

/// What is not there need not be removed.
pub fn removed(r: std::io::Result<()>) -> Result<(), WireError> {
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(internal(e)),
        _ => Ok(()),
    }
}

/// A name for a folder, from an id that may be anybody's.
pub fn plain(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(64).collect()
}

pub fn real(p: &Path) -> Result<Place, WireError> {
    if !p.is_absolute() {
        return Err(bad(format!("{} is not an absolute path", p.display())));
    }
    let c = std::fs::canonicalize(p).map_err(|e| bad(format!("{}: {e}", p.display())))?;
    let c = plain_verbatim(c);
    if !c.is_dir() {
        return Err(bad(format!("{} is not a folder", p.display())));
    }
    Place::new(&c).map_err(|e| bad(format!("{}: {e}", p.display())))
}

fn real_file(p: &Path) -> Option<Place> {
    let c = plain_verbatim(std::fs::canonicalize(p).ok()?);
    c.is_file().then(|| Place::new(c).ok()).flatten()
}

/// Windows says what it found in a form that is not used here.
fn plain_verbatim(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if s.as_bytes().get(1) == Some(&b':') => PathBuf::from(s),
        _ => p,
    }
}

/// What an agent says goes to its session.
#[derive(Clone)]
pub struct Floor {
    pub agents: Arc<Agents>,
    pub store: Store,
    pub session: Session,
    pub agent: AgentId,
}

fn refused(r: session::Refused) -> Refused {
    match r {
        session::Refused::Closed(_) => Refused::Closed,
        session::Refused::TooLong(e) => Refused::This(e.to_string()),
    }
}

impl Floor {
    /// All of it is taken, or none.
    pub async fn say(&self, all: Vec<Say>) -> Result<(), Refused> {
        self.session.say(all).await.map_err(refused)
    }
    /// Resolves once everything said before is in the journal.
    pub async fn sync(&self) -> Result<(), Refused> {
        self.session.sync().await.map(drop).map_err(|_| Refused::Closed)
    }
    /// Resolves when nothing is taken any more.
    pub async fn closed(&self) {
        self.session.closed().await;
    }
}

impl Floor {
    /// Of what Axiom does not contain itself.
    pub async fn record(&self, deed: Deed, c: Containment) -> Result<(), Refused> {
        self.agents
            .record(&self.store, &self.session.id, deed, c)
            .await
            .map_err(|e| Refused::This(format!("it cannot be put on record: {e}")))
    }
    /// How this agent is set up.
    pub async fn setup(&self) -> Option<Setup> {
        let all = self.store.agents(self.session.id.clone()).await.ok()?;
        let (_, text) = all.into_iter().find(|(a, _)| *a == self.agent)?;
        serde_json::from_str(&text).ok()
    }
    /// Where this agent works.
    pub async fn workspace(&self) -> Option<String> {
        self.setup().await.map(|s| s.workspace)
    }
    /// What was said waits until it is heard.
    pub async fn wait(&self, item: &ItemId, text: &str) -> Result<(), Refused> {
        let (s, a) = (self.session.id.clone(), self.agent.clone());
        self.store
            .put_pending(s, a, item.clone(), text.to_owned())
            .await
            .map_err(|e| Refused::This(e.to_string()))
    }
    /// Those that still waited, each with its place. Whoever reads along knows it before the agent is
    /// told: what the journal has no word of was not heard.
    pub async fn heard(&self, items: Vec<ItemId>) -> Result<Vec<(u64, ItemId)>, Refused> {
        let (s, a) = (self.session.id.clone(), self.agent.clone());
        let waited =
            self.store.heard(s, a, items).await.map_err(|e| Refused::This(e.to_string()))?;
        if !waited.is_empty() {
            let items = waited.iter().map(|(_, i)| i.clone()).collect();
            let agent = self.agent.clone();
            self.say(vec![Say::Event(Body::PromptHeard { agent, items })]).await?;
            self.sync().await?;
        }
        Ok(waited)
    }
    /// It did not take them: they wait again, where they stood.
    pub async fn unheard(&self, items: Vec<(u64, ItemId, String)>) -> Result<(), Refused> {
        let (s, a) = (self.session.id.clone(), self.agent.clone());
        let again = items.iter().map(|(_, i, _)| waiting(&self.agent, i, false)).collect();
        self.store.unheard(s, a, items).await.map_err(|e| Refused::This(e.to_string()))?;
        self.say(again).await
    }
    /// Keeps what a delegated agent is to be gone on with. If that fails it begins anew, some day.
    pub async fn resume(&self, with: Option<String>) {
        self.keep(|s| {
            s.resume = with;
            // From here on it is written to from here.
            s.brought = None;
        })
        .await;
    }
    pub async fn began(&self) {
        self.keep(|s| s.began = true).await;
    }
    pub async fn keep(&self, f: impl FnOnce(&mut Setup)) {
        let Ok(all) = self.store.agents(self.session.id.clone()).await else { return };
        let Some((_, text)) = all.into_iter().find(|(a, _)| *a == self.agent) else { return };
        let Ok(mut s) = serde_json::from_str::<Setup>(&text) else { return };
        let was = s.clone();
        f(&mut s);
        if s == was {
            return;
        }
        if let Ok(text) = serde_json::to_string(&s) {
            let _ = self.store.put_agent(self.session.id.clone(), self.agent.clone(), text).await;
        }
    }
}

pub fn waiting(agent: &AgentId, item: &ItemId, after: bool) -> Say {
    Say::Event(Body::PromptWaits { agent: agent.clone(), item: item.clone(), after })
}

/// An agent ready to run: its program, as it is to be started.
pub struct Worker(Box<delegated::Worker>);

impl Worker {
    pub async fn load(
        agents: &Arc<Agents>,
        store: &Store,
        session: Session,
        agent: &AgentId,
        setup: &Setup,
        inbox: mpsc::Receiver<Word>,
    ) -> Result<Self, WireError> {
        if setup.of_the_loop() {
            return Err(bad(NO_LOOP));
        }
        let floor = Floor {
            agents: agents.clone(),
            store: store.clone(),
            session: session.clone(),
            agent: agent.clone(),
        };
        let waits = store.pending(session.id.clone(), agent.clone()).await.map_err(internal)?;
        let written = agents.written(store).await?;
        let (a, s, ag) = (agents.clone(), setup.clone(), agent.clone());
        let (known, how, site, access, workspace) = tokio::task::spawn_blocking(move || {
            let known = a.programs.known_as(&s.execution.harness).ok_or_else(|| {
                bad("this host does not know the agent's harness: its program was removed")
            })?;
            if s.execution.environment.is_some() {
                return Err(bad("a program works with its own tools only; add another agent"));
            }
            let site = a.site(&s, &ag, true)?;
            works_in(&site)?;
            let mut path = a.looked_in(&site.path)?;
            let how = a.how(&s)?;
            let access = site.access;
            let program = known
                .check(&s, &how, access, site.workspace.clone(), &path, &written)
                .map_err(bad)?;
            if let Some(p) = &how.path {
                // What it starts itself often lies beside it.
                let beside =
                    axiom_harness::find::beside(p, &written).map_err(|e| bad(e.to_string()))?;
                path.retain(|p| *p != beside);
                path.insert(0, beside);
            }
            let vars = a.programs.vars(&how)?;
            let (mut config, mut given) = (None, axiom_harness::given::Given::default());
            match (&s.execution.connection, known.runs) {
                (Some(c), Some(runs)) => {
                    let m = s.execution.model.as_deref().ok_or_else(|| bad("say which model"))?;
                    let account = a.connections.given(c, m)?;
                    given = a.give(runs, &known.id, &account, access, &ag)?;
                }
                (Some(c), None) => {
                    config = Some(real(&a.connections.account(c, &s.execution.harness)?)?);
                }
                (None, _) => {}
            }
            let site_of = axiom_harness::Site {
                program,
                config,
                vars,
                given,
                path,
                home: site.keep.home().clone(),
                user: user()?,
                tmp: site.scratch.clone(),
                written,
                limits: crate::limits::program(),
            };
            Ok::<_, WireError>((known, how, site_of, access, site.workspace))
        })
        .await
        .map_err(internal)??;
        Ok(Self(Box::new(delegated::Worker {
            floor,
            desk: agents.desk(&session.id),
            slot: agents.slot(&session.id, agent),
            setup: setup.clone(),
            known,
            how,
            site,
            access,
            workspace,
            bridge: agents.bridge.clone(),
            inbox,
            waits,
            adopts: false,
        })))
    }

    pub async fn begin(
        &mut self,
        run: &RunId,
        why: Option<Why>,
        before: Vec<Say>,
        prompt: Option<Word>,
    ) -> Result<(), Refused> {
        self.0.begin(run, why, before, prompt).await
    }

    /// Runs, and gives back what is still to be heard, how it ended and what it said last.
    pub async fn run(
        self,
        run: RunId,
        cancel: watch::Receiver<bool>,
    ) -> (mpsc::Receiver<Word>, Ended, String) {
        let mut w = self.0;
        let e = w.run(run, cancel).await;
        let last = std::mem::take(&mut *w.slot.said.lock().unwrap_or_else(PoisonError::into_inner));
        (w.inbox, e, last)
    }
}

/// Whether an agent may work where it is set up to: never in what is too wide, Axiom's own, or what
/// signs a person in, also if it only reads, or is held back by nothing of Axiom's.
fn works_in(site: &Site) -> Result<(), WireError> {
    match site.keep.refuses(&site.workspace) {
        Some(e) => Err(bad(format!("an agent cannot work there: {e}"))),
        None => Ok(()),
    }
}

/// The person's name on this computer.
fn user() -> Result<String, WireError> {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .ok_or_else(|| bad("this computer does not say who uses it"))
}

/// What came of saying something to an agent.
pub enum Spoken {
    /// To be heard by the run that is on.
    Heard(Box<Ear>),
    /// A run is to be started, and speaks for itself through this.
    Start(Box<Turnstile>),
}

/// Room for one more thing to be said to a run. The run does not end while this is held.
pub struct Ear {
    pub run: RunId,
    permit: mpsc::OwnedPermit<Word>,
    slot: tokio::sync::OwnedMutexGuard<Live>,
}

impl Ear {
    pub fn tell(
        mut self,
        text: String,
        item: ItemId,
        chain: Option<Vec<AgentId>>,
        after: bool,
    ) -> RunId {
        // Only what is said counts as said: whoever merely looks for room says nothing.
        if let Some(now) = self.slot.as_mut() {
            now.late |= *now.cancel.borrow();
        }
        // It is in the journal, with what came with it.
        let (item, with) = (Some(item), Vec::new());
        self.permit.send(Word { text, item, shown: None, chain, key: None, after, with });
        self.run
    }
}

/// Holds an agent's place until its run begins or cannot.
pub struct Turnstile {
    slot: tokio::sync::OwnedMutexGuard<Live>,
}

impl Slot {
    /// What was answered to a prompt of this name.
    pub fn answered(&self, key: &str) -> Option<Value> {
        let keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }
    pub fn remember(&self, key: String, answer: Value) {
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.push_back((key, answer));
        while keys.len() > KEYS {
            keys.pop_front();
        }
    }

    /// What was said under this name came to nothing.
    pub fn forget(&self, key: &str) {
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.retain(|(k, _)| k != key);
    }

    /// Nothing is said, and nothing begins, while this is held.
    pub async fn hold(&self) -> Result<impl Sized + use<>, WireError> {
        let live = self.live.clone().lock_owned().await;
        if live.as_ref().is_some_and(|n| !n.tx.is_closed()) {
            return Err(WireError::new(ErrorCode::Busy, "the agent is at work"));
        }
        Ok(live)
    }

    /// A place in the run that is on, or the place for a new one.
    pub async fn speak(&self) -> Result<Spoken, WireError> {
        let live = self.live.clone().lock_owned().await;
        if let Some(now) = live.as_ref()
            && !now.tx.is_closed()
        {
            let busy = |words: &str| WireError::new(ErrorCode::Busy, words);
            let (run, reserved) = (now.run.clone(), now.tx.clone().try_reserve_owned());
            return match reserved {
                Ok(permit) => Ok(Spoken::Heard(Box::new(Ear { run, permit, slot: live }))),
                Err(mpsc::error::TrySendError::Full(_)) => {
                    Err(busy("the agent has as much to hear as it may"))
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    Err(busy("the agent is ending a run; say it again"))
                }
            };
        }
        Ok(Spoken::Start(Box::new(Turnstile { slot: live })))
    }

    /// It was stopped, and is owed nothing any more: what it was.
    pub fn forgive(&self) -> Vec<(RunId, Debt)> {
        let mut owed = self.owed();
        self.stops.fetch_add(1, Relaxed);
        owed.drain().collect()
    }

    /// How often it has been stopped.
    pub fn stops(&self) -> u32 {
        self.stops.load(Relaxed)
    }

    /// It is owed the end of a run, once however often it speaks to it; or not, if it has been
    /// stopped more than `stops` times.
    pub fn owe(&self, run: RunId, debt: Debt, stops: u32) -> Result<(), Debt> {
        let mut owed = self.owed();
        if self.stops() != stops {
            return Err(debt);
        }
        match owed.entry(run) {
            hash_map::Entry::Occupied(mut o) => o.get_mut().said.extend(debt.said),
            hash_map::Entry::Vacant(v) => drop(v.insert(debt)),
        }
        Ok(())
    }

    pub fn owed(&self) -> MutexGuard<'_, HashMap<RunId, Debt>> {
        self.owed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the journal has of what it is owed, once. `live`: whether a run is on in this host. One
    /// that is not and has no end was cut short with the host before.
    pub async fn load_owed(
        &self,
        store: &Store,
        session: &SessionId,
        agent: &AgentId,
        live: impl Fn(&RunId) -> bool,
    ) -> Result<(), WireError> {
        self.owes
            .get_or_try_init(|| async {
                let rows = store.owed(session.clone(), agent.clone()).await.map_err(internal)?;
                for (run, child, ended) in rows {
                    let ended = match ended {
                        Some(t) => Some(serde_json::from_str(&t).map_err(internal)?),
                        None if live(&run) => None,
                        None => Some(Finished {
                            runs: vec![run.clone()],
                            outcome: Outcome::Interrupted,
                            error: Some("the host ended meanwhile".into()),
                            limit: None,
                            text: String::new(),
                        }),
                    };
                    self.owed().entry(run).or_insert(Debt {
                        child,
                        began: false,
                        said: Vec::new(),
                        ended: ended.map(Arc::new),
                    });
                }
                Ok(())
            })
            .await
            .map(drop)
    }

    /// Of a delegated agent: its program runs.
    pub async fn has_program(&self) -> bool {
        self.attempt.lock().await.as_ref().is_some_and(|a| !a.is_closed())
    }

    /// The run it is in.
    pub async fn run(&self) -> Option<RunId> {
        self.live.lock().await.as_ref().filter(|n| !n.tx.is_closed()).map(|n| n.run.clone())
    }

    /// Whether it is in a run.
    pub async fn busy(&self) -> bool {
        self.live.lock().await.as_ref().is_some_and(|n| !n.tx.is_closed())
    }

    /// Its runs have ended: whoever waits for that is told.
    pub fn finish(&self, f: Finished) {
        self.last.send_replace(Some(Arc::new(f)));
    }

    /// What it has running began as what it was.
    pub async fn changed(&self) {
        self.browser.end().await;
        // Its program ends; what it was told is kept by the program, and gone on with.
        *self.attempt.lock().await = None;
    }

    /// The same, and nothing of it runs any more.
    pub async fn still(&self) -> Result<(), WireError> {
        self.changed().await;
        let mut stays = self.stays.subscribe();
        let ended = async {
            let _ = stays.wait_for(|n| *n == 0).await;
        };
        tokio::time::timeout(STILL, ended).await.map_err(|_| {
            WireError::new(ErrorCode::Busy, "something the agent began still runs; try again")
        })
    }

    /// After a run: whether something was said too late for it that is to begin another. If not,
    /// the place is free. `waits`: whether anything waits still; it may have been taken back.
    pub async fn after(
        &self,
        rx: &mut mpsc::Receiver<Word>,
        stopped: bool,
        waits: impl Future<Output = bool>,
    ) -> bool {
        let mut live = self.live.lock().await;
        let mut left = 0;
        while rx.try_recv().is_ok() {
            left += 1;
        }
        let late = live.as_ref().is_some_and(|n| n.late);
        // Stopped by a person: what they had said before waits for the next time they speak.
        if left == 0 || (stopped && !late) || !waits.await {
            rx.close();
            *live = None;
            return false;
        }
        true
    }

    pub async fn renamed(&self, run: &RunId, cancel: &watch::Receiver<bool>) {
        if let Some(n) = self.live.lock().await.as_mut() {
            n.run = run.clone();
            n.cancel = cancel.clone();
            n.late = false;
        }
    }

    pub async fn leave(&self) {
        *self.live.lock().await = None;
    }
}

impl Turnstile {
    /// A way to speak to the run that now takes the place.
    pub fn enter(mut self, run: &RunId, cancel: &watch::Receiver<bool>) -> mpsc::Receiver<Word> {
        let (tx, rx) = mpsc::channel(INBOX);
        *self.slot = Some(Now { run: run.clone(), tx, cancel: cancel.clone(), late: false });
        rx
    }
}

/// The events that make an agent known.
pub fn added(agent: &AgentId, s: &Setup) -> Vec<Say> {
    vec![
        Say::Event(Body::AgentAdded {
            agent: agent.clone(),
            name: s.name.clone(),
            execution: Box::new(s.execution.clone()),
            parent: s.parent.clone(),
            access: Some(s.access),
            apart: s.apart.is_some(),
            from: None,
            plan: s.plan,
        }),
        Say::Event(Body::AgentState { agent: agent.clone(), state: AgentState::Waiting }),
    ]
}
pub fn changed(agent: &AgentId, s: &Setup) -> Vec<Say> {
    vec![Say::Event(Body::AgentChanged {
        agent: agent.clone(),
        execution: Box::new(s.execution.clone()),
        access: Some(s.access),
        plan: s.plan,
    })]
}

pub fn full(n: usize) -> bool {
    n >= MOST
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// What waited when a person stopped it waits until they speak, and not until something looks for
    /// room.
    #[tokio::test]
    async fn looking_for_room_is_not_speaking() {
        for (speaks, goes_on) in [(false, false), (true, true)] {
            let slot = Slot::default();
            let (tx, mut rx) = mpsc::channel(4);
            let (_stop, cancel) = watch::channel(true);
            let before = Word {
                text: "before".into(),
                item: None,
                shown: None,
                chain: None,
                key: None,
                after: false,
                with: Vec::new(),
            };
            tx.send(before).await.unwrap();
            *slot.live.lock().await = Some(Now { run: RunId::new(), tx, cancel, late: false });
            match slot.speak().await {
                Ok(Spoken::Heard(ear)) if speaks => {
                    drop(ear.tell("x".into(), ItemId::new(), None, false))
                }
                Ok(Spoken::Heard(ear)) => drop(ear),
                _ => unreachable!(),
            }
            assert_eq!(slot.after(&mut rx, true, async { true }).await, goes_on);
        }
    }

    /// Two slots of one agent would be two runs of it.
    #[tokio::test]
    async fn who_is_at_work_is_not_forgotten() {
        let mut all: HashMap<SessionId, Party> = HashMap::new();
        let mut add = |n: &str| {
            let slot = Arc::new(Slot::default());
            let mut p = Party::default();
            p.agents.insert(AgentId(n.into()), slot.clone());
            p.agents.insert(AgentId("another".into()), Arc::default());
            all.insert(SessionId(n.into()), p);
            slot
        };
        let (works, _) = (add("works"), add("idle"));
        let wanted = add("wanted");
        let spoken_to = add("spoken to");
        let (_tx, cancel) = watch::channel(false);
        let (tx, _rx) = mpsc::channel(1);
        *works.live.lock().await = Some(Now { run: RunId::new(), tx, cancel, late: false });
        drop(works);
        let live = spoken_to.live.clone();
        drop(spoken_to);
        let _held = live.lock().await;
        forget_idle(&mut all);
        let mut left: Vec<&str> = all.keys().map(|s| s.0.as_str()).collect();
        left.sort();
        assert_eq!(left, ["spoken to", "wanted", "works"]);
        drop(wanted);
        forget_idle(&mut all);
        assert_eq!(all.len(), 2);
        // What one wants to know waits for its answer, also after its run.
        let mut asks = Party::default();
        asks.agents.insert(AgentId("asks".into()), Arc::default());
        let ask = axiom_proto::Ask {
            id: "1".into(),
            text: "?".into(),
            own: true,
            ..axiom_proto::Ask::default()
        };
        let open = asks.questions.open(&AgentId("asks".into()), vec![ask]).unwrap();
        all.insert(SessionId("asks".into()), asks);
        forget_idle(&mut all);
        assert_eq!(all.len(), 3);
        drop(open);
        forget_idle(&mut all);
        assert_eq!(all.len(), 2);
    }
}
