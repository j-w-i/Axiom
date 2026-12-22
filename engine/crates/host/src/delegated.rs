//! Agents that are programs of the person's own (decision 0006). A program runs outside Axiom's
//! sandbox, so each start of one is asked about by itself, and put on record with who contains it
//! (SI-23, SI-26). Once started it stays, between runs, until its agent is changed, the session ends
//! or the host does. What it tells is its word and is shown as that.

use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{Arc, PoisonError},
    time::Duration,
};

use axiom_harness::{
    Answer, By, Caps, ChoiceKind, Diff, Done, Error, Event, Events, Frame, Frames, Gone, Handle,
    Harness, KNOWN, Kind, Level, Lost, Name, Names, NotFound, Program, Progress, Prompts, Question,
    Ready, Server, Settled, Site, Start, Took, Trust, Why, find, find::take,
};
use axiom_journal::HOST_ENDED;
use axiom_policy::{
    Access, Approval, Ask, Place, Reach, Unsandboxed, audit::Containment, rules::Decision,
};
use axiom_proto::{
    AgentState, Answerable, Body, HarnessInfo, ItemId, ItemKind, Lane, ModelInfo, Outcome,
    Provenance, RequestId, RunId, Todo, TodoState, Usage, UsedOn, Why as Because, limits,
};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::{AbortHandle, JoinSet},
};

use crate::{
    agents::{Floor, Grant, Setup, Slot},
    copies,
    desk::Desk,
    programs::How,
    said::{Deed, Ended, FROM_AGENT, FROM_AXIOM, Refused, Say, Word, said},
};

/// A program that has nothing to do for this long is ended; it goes on where it was when it is
/// spoken to.
pub const IDLE: Duration = Duration::from_secs(60 * 60);

/// A harness this host can drive.
#[derive(Debug, Clone)]
pub struct Known {
    pub id: String,
    pub name: String,
    /// What it is looked for by. One of the person's own is where they say.
    pub program: String,
    pub harness: Harness,
    /// The person added it.
    pub own: bool,
    /// It runs the models of accounts of Axiom's (decision 0023).
    pub runs: Option<axiom_harness::given::Runs>,
    /// What its own documentation has a person type to install it, at the version named here.
    pub install: Option<&'static str>,
}

/// Read 2026-11-27 (`research/harnesses-for-accounts.md`): the versions whose configuration was read.
fn install(program: &str) -> Option<&'static str> {
    match program {
        "dsh" => Some("npm install -g @deepseek-ai/dsh@0.2.2-rc.5"),
        "opencode" => Some("npm install -g opencode-ai@1.19.6"),
        "pi" => Some("npm install -g @earendil-works/pi-coding-agent@1.6.1"),
        _ => None,
    }
}

pub fn known() -> Vec<Known> {
    let mut all = vec![
        Known {
            id: "claude".into(),
            name: "Claude Code".into(),
            program: "claude".into(),
            harness: Harness::Claude(Prompts::Refused),
            own: false,
            runs: None,
            install: None,
        },
        Known {
            id: "codex".into(),
            name: "Codex".into(),
            program: "codex".into(),
            harness: Harness::Codex,
            own: false,
            runs: None,
            install: None,
        },
    ];
    all.extend(KNOWN.iter().map(|k| Known {
        id: k.program.into(),
        name: k.name.into(),
        program: k.program.into(),
        harness: Harness::Acp(k.acp()),
        own: false,
        runs: k.runs,
        install: install(k.program),
    }));
    all.push(Known {
        id: "pi".into(),
        name: "Pi".into(),
        program: "pi".into(),
        harness: Harness::Pi,
        own: false,
        runs: Some(axiom_harness::given::Runs::Pi),
        install: install("pi"),
    });
    all
}

/// Axiom's own, as it is named to a program.
fn server(command: Place, args: Vec<String>) -> Server {
    Server { name: SERVER.into(), tools: crate::server::tool_names(), command, args }
}
const SERVER: &str = "axiom";

impl Known {
    fn start(&self, workspace: Place, access: Access, trust: bool) -> Start {
        Start {
            workspace,
            model: None,
            effort: None,
            access,
            resume: None,
            trust: if trust { Trust::Given } else { Trust::Withheld },
            by: By::Person,
            tools: None,
            speed: None,
            extra: Vec::new(),
            configured: false,
        }
    }

    /// Where it is: where its person says, or where programs are looked for.
    fn find(&self, how: &How, path: &[Place], written: &Reach) -> Result<Program, NotFound> {
        match &how.path {
            Some(p) => take(p, written),
            None => find(&self.program, path, written),
        }
    }

    /// What it is and may be, found without running it.
    pub fn info(&self, how: &How, path: &[Place], written: &Reach) -> HarnessInfo {
        let program = self.find(how, path, written);
        let missing = matches!(program, Err(NotFound::Missing(_)));
        let here = path.first().cloned();
        let access = |trust, configured| {
            [
                (Access::Read, axiom_proto::Access::Read),
                (Access::Ask, axiom_proto::Access::Ask),
                (Access::Work, axiom_proto::Access::Work),
            ]
            .into_iter()
            .filter(|(a, _)| {
                here.clone().is_some_and(|w| {
                    let start = Start { configured, ..self.start(w, *a, trust) };
                    self.harness.launch(&start).is_ok()
                })
            })
            .map(|(_, a)| a)
            .collect::<Vec<_>>()
        };
        let (trusted, not) = (access(true, false), access(false, false));
        HarnessInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            own: self.own,
            program: program.as_ref().ok().map(|p| p.place().to_string()),
            problem: program.err().map(|e| e.to_string()),
            needs_trust: not.is_empty(),
            // As it runs an account's model, set up by Axiom.
            accounts_need_trust: self.runs.is_some() && access(false, true).is_empty(),
            effort: self.harness.takes_effort(),
            accounts: crate::connections::provider_of(&self.id).map(str::to_owned),
            // Those that run accounts' models run them as Axiom sets them up for that.
            access: if self.runs.is_some() { access(true, true) } else { trusted },
            runs: self.runs.map(|r| r.providers()).unwrap_or_default(),
            chosen: false,
            install: self.install.filter(|_| missing).map(str::to_owned),
        }
    }

    /// Whether it can be started so, and how, in words.
    pub fn check(
        &self,
        s: &Setup,
        how: &How,
        access: Access,
        workspace: Place,
        path: &[Place],
        written: &Reach,
    ) -> Result<Program, String> {
        let program = self.find(how, path, written).map_err(|e| e.to_string())?;
        let configured = self.runs.is_some() && s.execution.connection.is_some();
        let start = Start {
            extra: how.args.clone(),
            speed: s.execution.speed.clone(),
            // What Axiom wrote for it says the model (decision 0023).
            model: s.execution.model.clone().filter(|_| !configured),
            configured,
            effort: s.execution.effort.clone(),
            ..self.start(workspace, access, s.trust)
        };
        match self.harness.launch(&start) {
            Ok(_) => Ok(program),
            Err(Error::Untrusted) => Err(format!(
                "{} cannot be told to ignore the folder's own settings for it; say that they may take effect",
                self.name
            )),
            Err(Error::NoMode(_)) => Err(format!("{} has no mode for this access", self.name)),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// What is needed to run one agent's program.
pub struct Worker {
    pub floor: Floor,
    pub desk: Desk,
    pub slot: Arc<Slot>,
    pub setup: Setup,
    pub known: Known,
    pub how: How,
    pub site: Site,
    pub access: Access,
    pub workspace: Place,
    /// This program, for the tools it is given.
    pub bridge: Option<Place>,
    pub inbox: mpsc::Receiver<Word>,
    /// Said and not yet told it.
    pub waits: Vec<(ItemId, String)>,
    /// Its program is at work already, by itself: the run is for that.
    pub adopts: bool,
}

/// Why a run stops.
enum Halt {
    Cancelled,
    Failed(String),
    Gone,
}
impl From<Refused> for Halt {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Closed => Halt::Gone,
            Refused::This(why) => Halt::Failed(why),
        }
    }
}

impl Worker {
    /// Says that a run begins, and what it was begun with; if that cannot be, that it failed. What a
    /// person said is in the journal before anything is done of it.
    pub async fn begin(
        &mut self,
        run: &RunId,
        why: Option<Because>,
        before: Vec<Say>,
        prompt: Option<Word>,
    ) -> Result<(), Refused> {
        self.adopts = why == Some(Because::Itself);
        self.floor.say(begun(&self.floor, run, why)).await?;
        let Err(r) = self.opening(run, before, prompt).await else { return Ok(()) };
        let error = Some(r.to_string());
        let _ = self.floor.say(ended(&self.floor, run, Outcome::Failed, error)).await;
        Err(r)
    }

    async fn opening(
        &mut self,
        run: &RunId,
        before: Vec<Say>,
        prompt: Option<Word>,
    ) -> Result<(), Refused> {
        if !before.is_empty() {
            self.floor.say(before).await?;
        }
        if let Some(Word { text, shown, .. }) = prompt {
            let item = ItemId::new();
            let (by, show) = match &shown {
                Some((by, show)) => (by.as_str(), show),
                None => ("", &text),
            };
            self.floor.say(said(&item, run, &self.floor.agent, show, by)).await?;
            self.floor.sync().await?;
            self.floor.wait(&item, &text).await?;
            self.waits.push((item, text));
        }
        self.floor.sync().await
    }

    /// Runs until the program has no more to do, or cannot go on.
    pub async fn run(&mut self, run: RunId, mut cancel: watch::Receiver<bool>) -> Ended {
        let (outcome, error) = match self.go(&run, &mut cancel).await {
            Ok(e) => return e,
            Err(Halt::Cancelled) => cut_short(&self.floor, &run, Outcome::Cancelled, None),
            Err(Halt::Failed(why)) => (Outcome::Failed, Some(why)),
            Err(Halt::Gone) => return Ended { outcome: Outcome::Interrupted, error: None },
        };
        if self.floor.say(ended(&self.floor, &run, outcome, error.clone())).await.is_ok() {
            let _ = self.floor.sync().await;
        }
        Ended { outcome, error }
    }

    async fn go(&mut self, run: &RunId, cancel: &mut watch::Receiver<bool>) -> Result<Ended, Halt> {
        loop {
            let there = self.slot.attempt.lock().await.clone().filter(|a| !a.is_closed());
            let tx = match there {
                Some(tx) => tx,
                // What it went on with has ended with it. It is not started for that.
                None if self.adopts => {
                    return Err(Halt::Failed(format!("{} ended meanwhile", self.known.name)));
                }
                None => self.start(run, cancel).await?,
            };
            let (done, ended) = oneshot::channel();
            let closed = mpsc::channel(1).1;
            let turn = Turn {
                run: run.clone(),
                inbox: std::mem::replace(&mut self.inbox, closed),
                words: std::mem::take(&mut self.waits),
                cancel: cancel.clone(),
                done,
            };
            match tx.send(turn).await {
                Ok(()) => {
                    let (e, inbox) = ended.await.map_err(|_| Halt::Gone)?;
                    self.inbox = inbox;
                    return Ok(e);
                }
                // It ended this moment.
                Err(mpsc::error::SendError(t)) => {
                    (self.inbox, self.waits) = (t.inbox, t.words);
                }
            }
        }
    }

    /// Asks a person, puts it on record, starts it.
    async fn start(
        &mut self,
        run: &RunId,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<mpsc::Sender<Turn>, Halt> {
        let configured = self.known.runs.is_some() && self.setup.execution.connection.is_some();
        let mut start = Start {
            workspace: self.workspace.clone(),
            model: self.setup.execution.model.clone().filter(|_| !configured),
            configured,
            effort: self.setup.execution.effort.clone(),
            access: self.access,
            resume: self.setup.resume.clone(),
            trust: if self.setup.trust { Trust::Given } else { Trust::Withheld },
            by: By::Person,
            tools: None,
            speed: self.setup.execution.speed.clone(),
            extra: self.how.args.iter().chain(&self.site.given.args).cloned().collect(),
        };
        // A key for it alone, gone with its attempt. Without one it works all the same.
        let grant = match &self.bridge {
            Some(_) if self.known.harness.takes_tools(&self.site.given) => {
                let f = &self.floor;
                f.agents.grant(&f.session.id, &f.agent, &self.site.tmp).ok()
            }
            _ => None,
        };
        if let (Some(g), Some(command)) = (&grant, &self.bridge) {
            let args = vec![crate::mcp::ARG.into(), g.file.display().to_string()];
            start.tools = Some(server(command.clone(), args));
        }
        let failed = |e: Error| Halt::Failed(e.to_string());
        let launch = self.known.harness.launch(&start).map_err(failed)?;
        // Where it reads what it is given from a file of its folder: what this start is given, not
        // what one before was.
        if let (Some(at), Some(text)) =
            (&self.site.given.tools, self.known.harness.tools_file(start.tools.as_ref()))
        {
            let write = || {
                if let Some(d) = at.as_path().parent() {
                    std::fs::create_dir_all(d)?;
                    crate::paths::private_dir(d)?;
                }
                crate::paths::private_file(at.as_path(), &text)
            };
            write()
                .map_err(|e| Halt::Failed(format!("what it is given could not be written: {e}")))?;
        }
        let given = self.how.shown();
        let subject = command(&given, self.site.program.place(), &launch.args);
        let ask = Ask {
            chain: crate::peers::chain(&self.floor, &self.slot),
            workspace: self.workspace.to_string(),
            tool: format!("harness/{}", self.known.id),
            schema: String::new(),
            subject,
            scope: scope(
                &self.known,
                launch.containment,
                self.setup.trust,
                self.site.config.as_ref(),
                &given,
            ),
            unsandboxed: true,
        };
        let what = format!("asks to start {}", self.known.name);
        let (id, token) = self.ask(&ask, &what, cancel).await?;
        self.floor
            .record(
                Deed {
                    chain: ask.chain.clone(),
                    workspace: ask.workspace.clone(),
                    tool: ask.tool.clone(),
                    subject: ask.subject.clone(),
                    decision: Decision::Ask,
                    rules: vec![],
                    answered: Some((id, ask.digest())),
                },
                launch.containment,
            )
            .await?;
        self.floor.sync().await?;
        let frames = Record(self.floor.clone());
        let live = self.known.harness.start(&self.site, start, token, frames).map_err(failed)?;
        self.slot.runs_in(&self.known.name, live.handle.processes());
        let (tx, rx) = mpsc::channel(1);
        let attempt = Attempt {
            floor: self.floor.clone(),
            desk: self.desk.clone(),
            name: self.known.name.clone(),
            id: self.known.id.clone(),
            workspace: self.workspace.to_string(),
            handle: live.handle,
            events: live.events,
            containment: launch.containment,
            unmet: grant.is_some(),
            roster: grant.is_some().then(|| self.floor.agents.roster(&self.floor.session.id)),
            met: HashSet::new(),
            unheard: false,
            _grant: grant,
            ready: false,
            resumes: false,
            untold: self.setup.apart.is_some(),
            resume: self.setup.resume.clone(),
            run: None,
            items: HashMap::new(),
            asked: JoinSet::new(),
            questions: HashMap::new(),
            slot: self.slot.clone(),
            model: self.setup.execution.model.clone(),
            runs_on: None,
            connection: self.setup.execution.connection.clone(),
            plan: None,
            limit: None,
            ends: Ends::default(),
            own: false,
            before: None,
            stopped: false,
            told_off: false,
        };
        if self.setup.began && self.setup.resume.is_none() {
            let words = format!(
                "{} cannot go on with what was said before: it begins anew.",
                self.known.name
            );
            self.floor.notice(run, &words).await?;
        }
        self.setup.began = true;
        self.floor.began().await;
        let slot = self.slot.clone();
        slot.stays.send_modify(|n| *n += 1);
        tokio::spawn(async move {
            attempt.stay(rx).await;
            slot.stays.send_modify(|n| *n -= 1);
        });
        *self.slot.attempt.lock().await = Some(tx.clone());
        Ok(tx)
    }

    async fn ask(
        &self,
        ask: &Ask,
        what: &str,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(RequestId, Unsandboxed), Halt> {
        let mut open = self.desk.open(ask).map_err(|e| Halt::Failed(e.to_string()))?;
        let id = open.id.clone();
        self.floor.say(opened(&self.floor, &id, ask, what)).await?;
        self.floor.sync().await?;
        let answer = tokio::select! {
            biased;
            () = stopped(cancel) => None,
            () = self.floor.closed() => return Err(Halt::Gone),
            a = open.wait() => Some(a),
        };
        let token = answer.flatten().and_then(|a| a.unsandboxed(ask));
        let words = match &token {
            Some(_) => "allowed",
            None if *cancel.borrow() => "expired",
            None => "denied",
        };
        self.floor
            .say(vec![
                Say::Event(Body::RequestClosed { request: id.clone(), answer: words.into() }),
                state(&self.floor, AgentState::Running),
            ])
            .await?;
        match token {
            Some(t) => Ok((id, t)),
            None if *cancel.borrow() => Err(Halt::Cancelled),
            None => {
                Err(Halt::Failed(format!("a person did not allow starting {}", self.known.name)))
            }
        }
    }
}

/// Frames go to the journal before anything is made of them.
struct Record(Floor);
impl Frames for Record {
    async fn keep(&self, f: Frame) -> Result<(), Lost> {
        let way = if f.way == axiom_harness::Way::In { "in" } else { "out" };
        let body = json!({"way": way, "bytes": f.bytes, "text": f.text}).to_string();
        let (s, a) = (self.0.session.id.clone(), self.0.agent.clone());
        self.0.store.put_frames(s, a, vec![(f.at, body)]).await.map_err(|_| Lost)
    }
}

/// What a run hands to its program.
pub struct Turn {
    run: RunId,
    inbox: mpsc::Receiver<Word>,
    words: Vec<(ItemId, String)>,
    cancel: watch::Receiver<bool>,
    done: oneshot::Sender<(Ended, mpsc::Receiver<Word>)>,
}

/// A program that runs, and what it says.
struct Attempt {
    floor: Floor,
    desk: Desk,
    name: String,
    id: String,
    workspace: String,
    handle: Handle,
    events: Events,
    containment: Containment,
    _grant: Option<Grant>,
    ready: bool,
    resumes: bool,
    /// It works in a copy and has not been told so: what it goes on with was not told it, or there
    /// is nothing to go on with.
    untold: bool,
    /// It can reach the other agents and has not been told of them since it was started. Told again
    /// when it goes on with a session: who is here may have changed.
    unmet: bool,
    /// Whenever somebody joins, where it can reach the others; and whom it was told of.
    roster: Option<watch::Receiver<u64>>,
    met: HashSet<axiom_proto::AgentId>,
    /// Somebody joined, and it did not take being told so: it is told with what it is given next.
    unheard: bool,
    /// What it was asked to go on with.
    resume: Option<String>,
    run: Option<RunId>,
    /// By the program's own names.
    items: HashMap<String, Open>,
    asked: JoinSet<(String, RequestId, Ask, Option<Approval>)>,
    questions: HashMap<String, (AbortHandle, RequestId, Option<String>)>,
    slot: Arc<Slot>,
    model: Option<String>,
    /// As it says.
    runs_on: Option<String>,
    connection: Option<String>,
    plan: Option<axiom_harness::Plan>,
    limit: Option<String>,
    ends: Ends,
    /// It is in a turn that it began by itself, and that no run follows yet.
    own: bool,
    /// The run it was in last, and whether that was stopped.
    before: Option<RunId>,
    stopped: bool,
    /// That it was not let go on has been said, since it was spoken to.
    told_off: bool,
}

/// Which end is that of the turn that is followed. What a program says is read later than it was said:
/// when it takes something as the beginning of a turn, the ends of turns before may still be to come,
/// also of ones that it began by itself and nobody has seen yet.
#[derive(Default)]
struct Ends {
    /// Turns it has begun at our word, less those whose beginning has been read.
    unread: i32,
    /// One that ended while it was told something.
    early: Option<Done>,
}

impl Ends {
    /// It is about to be told something.
    fn asked(&mut self) {
        self.unread = self.unread.max(0);
    }
    /// It took that.
    fn took(&mut self, took: Took) {
        if took == Took::Began {
            self.unread += 1;
            if self.unread > 0 {
                self.early = None;
            }
        }
    }
    /// The beginning of a turn at our word has been read.
    fn began(&mut self) {
        self.unread -= 1;
        self.early = None;
    }
    /// The end that was read, if it is not of a turn before.
    fn of(&self, d: Done) -> Option<Done> {
        (self.unread <= 0).then_some(d)
    }
}

/// An item that is open on the transcript.
struct Open {
    item: ItemId,
    text: String,
    /// Text of it is not kept twice beyond this.
    long: bool,
    prose: bool,
    diffs: Vec<Diff>,
}

/// Of one item's text, held to tell what is new when all of it is said again.
const HELD: usize = 256 * 1024;

impl Attempt {
    /// What it is told now by another agent, it does at that one's asking from now on (SI-23).
    fn asked_by(&self, chain: Option<Vec<axiom_proto::AgentId>>) {
        if let Some(c) = chain {
            *self.slot.chain.lock().unwrap_or_else(PoisonError::into_inner) = c;
        }
    }

    /// Until nothing more is wanted of it.
    async fn stay(mut self, mut turns: mpsc::Receiver<Turn>) {
        let mut gone = false;
        // A run that is asked for, for what it began by itself.
        let mut place: Option<Asking> = None;
        // It was told to stop that, and has not yet: until then it takes nothing.
        let mut stopping = false;
        while !gone {
            tokio::select! {
                t = turns.recv(), if !stopping => match t {
                    Some(t) => {
                        place = None;
                        gone = self.turn(t).await;
                    }
                    None => break,
                },
                r = asked(&mut place) => {
                    place = None;
                    if let Err(e) = r {
                        stopping = true;
                        self.not_on(&e.message).await;
                    }
                }
                // What it says of its own turn waits until there is a run to say it in.
                e = self.events.next(), if !self.own || stopping => match e {
                    Some(Event::Closed(_)) | None => gone = true,
                    Some(Event::Began { by_agent: true }) if !stopping => {
                        self.own = true;
                        if self.stopped {
                            stopping = true;
                            self.not_on("it was stopped").await;
                        } else {
                            place = self.goes_on();
                            if place.is_none() {
                                stopping = true;
                                self.not_on("the host is ending").await;
                            }
                        }
                    }
                    Some(Event::Done(_)) => (self.own, stopping) = (false, false),
                    Some(e) => gone = self.tell(e).await.is_err(),
                },
                () = tokio::time::sleep(IDLE) => break,
                () = self.floor.closed() => {
                    let _ = self.handle.cancel().await;
                    break;
                }
            }
        }
        // Whoever comes too late finds nobody, and starts it anew.
        turns.close();
        let _ = self.handle.shut().await;
        // It ends, and all it runs; if it does not, the driver ends it.
        while let Some(e) = self.events.next().await {
            if matches!(e, Event::Closed(_)) {
                break;
            }
        }
    }

    /// Asks the host for a run for what it does by itself.
    fn goes_on(&self) -> Option<Asking> {
        let host = self.floor.agents.switch.get().and_then(std::sync::Weak::upgrade)?;
        Some(host.goes_on(self.floor.session.id.clone(), self.floor.agent.clone()))
    }

    /// There is no run a person could stop it in: it does not go on. That is said once.
    async fn not_on(&mut self, why: &str) {
        let _ = self.handle.interrupt().await;
        if let Some(run) = self.before.clone().filter(|_| !self.told_off) {
            self.told_off = true;
            let words = format!("{} went on by itself and was stopped: {why}.", self.name);
            let _ = self.floor.notice(&run, &words).await;
        }
    }

    /// One run. Whether the program is gone after it.
    async fn turn(&mut self, t: Turn) -> bool {
        let Turn { run, mut inbox, words, mut cancel, done } = t;
        self.run = Some(run.clone());
        self.before = Some(run.clone());
        self.told_off &= words.is_empty();
        self.slot.said.lock().unwrap_or_else(PoisonError::into_inner).clear();
        let r = self.work(&mut inbox, words, &mut cancel).await;
        self.asked.abort_all();
        while self.asked.join_next().await.is_some() {}
        let (outcome, error, gone) = match r {
            Ok(d) => (d.outcome, d.error, false),
            // Whether it still works on it is not known: it is ended.
            Err(Stop::Failed(why)) => (Outcome::Failed, Some(why), true),
            Err(Stop::Closed) => {
                let _ = done.send((Ended { outcome: Outcome::Interrupted, error: None }, inbox));
                let _ = self.handle.cancel().await;
                return true;
            }
            Err(Stop::Gone(g)) => {
                let stopped = *cancel.borrow();
                let outcome = match g.why {
                    _ if stopped => Outcome::Cancelled,
                    Why::Asked => Outcome::Interrupted,
                    _ => Outcome::Failed,
                };
                (outcome, if stopped { None } else { g.words.clone() }, true)
            }
        };
        // Stopped by a person is stopped, whatever it calls it.
        let outcome = match outcome {
            Outcome::Completed | Outcome::Failed if *cancel.borrow() => Outcome::Cancelled,
            Outcome::Unknown => Outcome::Failed,
            o => o,
        };
        let error = error.filter(|_| outcome == Outcome::Failed).or_else(|| {
            (outcome == Outcome::Failed)
                .then(|| format!("{} stopped and did not say why", self.name))
        });
        let (outcome, error) = cut_short(&self.floor, &run, outcome, error);
        let mut say = self.close(outcome);
        say.extend(ended(&self.floor, &run, outcome, error.clone()));
        if self.floor.say(say).await.is_ok() {
            let _ = self.floor.sync().await;
        }
        self.run = None;
        self.stopped = *cancel.borrow();
        let _ = done.send((Ended { outcome, error }, inbox));
        gone
    }

    async fn work(
        &mut self,
        inbox: &mut mpsc::Receiver<Word>,
        mut words: Vec<(ItemId, String)>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Done, Stop> {
        let mut noted: HashSet<ItemId> = words.iter().map(|w| w.0.clone()).collect();
        self.opened(cancel).await?;
        let mut done = Done { outcome: Outcome::Completed, stop: String::new(), error: None };
        if std::mem::take(&mut self.own) {
            // It is at work already. What is said to it is told it now, if it can hear it, or else
            // when it has come to the end of that.
            if !words.is_empty() {
                self.give(&mut words).await?;
            }
            done = self.until_done(inbox, &mut words, &mut noted, cancel).await?;
            if !words.is_empty() {
                // However that came out, what was said to it is another matter.
                done.outcome = Outcome::Completed;
            }
        }
        while !words.is_empty() && done.outcome == Outcome::Completed && !*cancel.borrow() {
            while let Ok(w) = inbox.try_recv() {
                if let Some(item) = w.item
                    && noted.insert(item.clone())
                {
                    self.asked_by(w.chain);
                    words.push((item, w.text));
                }
            }
            match self.give(&mut words).await? {
                Given::Taken => {}
                // All of it was taken back: there is nothing to wait for.
                Given::Nothing => continue,
                Given::NotNow => {
                    return Err(Stop::Failed(format!("{} takes nothing now", self.name)));
                }
            }
            done = self.until_done(inbox, &mut words, &mut noted, cancel).await?;
        }
        Ok(done)
    }

    /// Until its session is there.
    async fn opened(&mut self, cancel: &mut watch::Receiver<bool>) -> Result<(), Stop> {
        while !self.ready {
            let e = tokio::select! {
                biased;
                () = stopped(cancel) => {
                    let _ = self.handle.cancel().await;
                    return Err(Stop::Failed("it was stopped before it was ready".into()));
                }
                () = self.floor.closed() => return Err(Stop::Closed),
                e = self.events.next() => e,
            };
            match e {
                None => return Err(Stop::Failed(format!("{} ended", self.name))),
                Some(Event::Closed(g)) => return Err(Stop::Gone(g)),
                Some(e) => self.tell(e).await?,
            }
        }
        Ok(())
    }

    /// Tells it what waits. What it is told waits no longer before it is told: a person sees that it
    /// was not answered, and nothing is done twice.
    async fn give(&mut self, words: &mut Vec<(ItemId, String)>) -> Result<Given, Stop> {
        let items: Vec<ItemId> = words.iter().map(|w| w.0.clone()).collect();
        // What has been taken back meanwhile is not told.
        let waited = self.floor.heard(items).await?;
        words.retain(|w| waited.contains(&w.0));
        if words.is_empty() {
            return Ok(Given::Nothing);
        }
        let mut text: Vec<&str> = words.iter().map(|w| w.1.as_str()).collect();
        // Before anything else, where it works: Axiom's word, not a person's.
        let apart = format!("{FROM_AXIOM} {})", copies::WORDS);
        if std::mem::take(&mut self.untold) {
            text.insert(0, &apart);
        }
        let others = self.others(false).await;
        if let Some((others, _)) = &others {
            text.insert(0, others);
        }
        let text = text.join("\n\n");
        // Whatever another agent has a part in is not a person's own words.
        let by =
            if words.iter().any(|w| w.1.starts_with(FROM_AGENT)) { By::Agent } else { By::Person };
        match self.say(&text, by).await? {
            Ok(_) => {
                words.clear();
                if let Some((_, met)) = others {
                    self.met(met);
                }
                Ok(Given::Taken)
            }
            Err(e) => {
                for (item, text) in words.iter() {
                    self.floor.wait(item, text).await?;
                }
                match e {
                    axiom_harness::Refused::Busy | axiom_harness::Refused::NotReady => {
                        Ok(Given::NotNow)
                    }
                    e => Err(Stop::Failed(format!("{} did not take it: {e}", self.name))),
                }
            }
        }
    }

    /// Says `text` to it. What it says while it takes it is told meanwhile, or it would wait for us
    /// and we for it.
    async fn say(
        &mut self,
        text: &str,
        by: By,
    ) -> Result<Result<Took, axiom_harness::Refused>, Stop> {
        let handle = self.handle.clone();
        self.ends.asked();
        let prompt = handle.prompt(text, by);
        tokio::pin!(prompt);
        loop {
            tokio::select! {
                biased;
                r = &mut prompt => {
                    if let Ok(took) = &r {
                        self.ends.took(*took);
                    }
                    return Ok(r);
                }
                e = self.events.next() => match e {
                    None => return Err(Stop::Failed(format!("{} ended", self.name))),
                    Some(Event::Closed(g)) => return Err(Stop::Gone(g)),
                    Some(Event::Done(d)) => self.ends.early = self.ends.of(d),
                    Some(e) => self.tell(e).await?,
                },
            }
        }
    }

    /// What it is told of the other agents, where it can reach them: all of them first, then who
    /// has joined since; with whom that tells of, for `met` once it has taken it. `moved`:
    /// somebody has joined, and that has been seen.
    async fn others(&mut self, moved: bool) -> Option<(String, HashSet<axiom_proto::AgentId>)> {
        let roster = self.roster.as_mut()?;
        self.unheard |= moved || roster.has_changed().unwrap_or(false);
        if !self.unmet && !self.unheard {
            return None;
        }
        // Before they are read: who joins after that is told the next time.
        roster.borrow_and_update();
        match self.unmet {
            true => crate::peers::introduction(&self.floor).await,
            false => crate::peers::news(&self.floor, &self.met).await,
        }
    }

    /// It has taken what `others` said.
    fn met(&mut self, met: HashSet<axiom_proto::AgentId>) {
        (self.met, self.unmet, self.unheard) = (met, false, false);
    }

    /// Follows a turn to its end.
    async fn until_done(
        &mut self,
        inbox: &mut mpsc::Receiver<Word>,
        words: &mut Vec<(ItemId, String)>,
        noted: &mut HashSet<ItemId>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Done, Stop> {
        let mut stopping = false;
        loop {
            if let Some(d) = self.ends.early.take() {
                return Ok(d);
            }
            tokio::select! {
                biased;
                () = stopped(cancel), if !stopping => {
                    stopping = true;
                    // If it does not end its turn in time, it is ended whole.
                    let _ = self.handle.interrupt().await;
                }
                () = self.floor.closed() => return Err(Stop::Closed),
                e = self.events.next() => match e {
                    None => return Err(Stop::Failed(format!("{} ended", self.name))),
                    Some(Event::Closed(g)) => return Err(Stop::Gone(g)),
                    Some(Event::Done(d)) => {
                        if let Some(d) = self.ends.of(d) {
                            return Ok(d);
                        }
                    }
                    Some(e) => self.tell(e).await?,
                },
                Some(w) = inbox.recv(), if !stopping && words.is_empty() => {
                    let Some(item) = w.item else { continue };
                    if !noted.insert(item.clone()) {
                        continue;
                    }
                    self.asked_by(w.chain);
                    words.push((item, w.text));
                    // What it cannot hear now it is told after this turn.
                    self.give(words).await?;
                }
                // Who joins while it works is told it now, as Axiom's word.
                () = joined(&mut self.roster), if !stopping && words.is_empty() => {
                    let Some((text, met)) = self.others(true).await else { continue };
                    // One that takes one thing at a time is told with what it is given next.
                    if self.say(&text, By::Person).await?.is_ok() {
                        self.met(met);
                    }
                }
                Some(a) = self.asked.join_next(), if !self.asked.is_empty() => {
                    if let Ok((q, id, ask, approval)) = a {
                        self.answer(q, id, &ask, approval).await?;
                    }
                }
            }
        }
    }

    /// A person's answer goes to who asked.
    async fn answer(
        &mut self,
        q: String,
        id: RequestId,
        ask: &Ask,
        approval: Option<Approval>,
    ) -> Result<(), Stop> {
        let Some((_, _, yes)) = self.questions.remove(&q) else { return Ok(()) };
        let allowed = approval.and_then(|a| a.unsandboxed(ask)).is_some();
        let (a, words) = match yes.filter(|_| allowed) {
            Some(option) => (Answer::Choose(option), "allowed"),
            None => (Answer::Refuse, "denied"),
        };
        if allowed {
            let deed = Deed {
                chain: ask.chain.clone(),
                workspace: ask.workspace.clone(),
                tool: ask.tool.clone(),
                subject: ask.subject.clone(),
                decision: Decision::Ask,
                rules: vec![],
                answered: Some((id.clone(), ask.digest())),
            };
            self.floor.record(deed, self.containment).await?;
        }
        // It may have stopped waiting this moment.
        let heard = self.handle.answer(&q, a).await.is_ok();
        let words = if heard { words } else { "expired" };
        let mut say = vec![Say::Event(Body::RequestClosed { request: id, answer: words.into() })];
        if self.questions.is_empty() {
            say.push(state(&self.floor, AgentState::Running));
        }
        Ok(self.floor.say(say).await?)
    }

    /// Tells the session what the program said.
    async fn tell(&mut self, e: Event) -> Result<(), Stop> {
        match e {
            Event::Ready(r) => self.is_ready(*r).await?,
            Event::Session(s) if self.resumes => self.floor.resume(Some(s)).await,
            Event::Say(s) => {
                let kind = match s.kind {
                    Kind::Prose => ItemKind::Prose,
                    Kind::Reasoning => ItemKind::Reasoning,
                };
                self.text(&s.id, kind, &s.text, s.whole).await?;
            }
            Event::Said { id } => {
                if let Some(o) = self.items.remove(&id) {
                    if o.prose && !o.text.is_empty() {
                        let mut said =
                            self.slot.said.lock().unwrap_or_else(PoisonError::into_inner);
                        said.clone_from(&o.text);
                    }
                    self.floor.say(vec![Say::End(o.item, Outcome::Completed, None)]).await?;
                }
            }
            Event::ToolStarted(t) => {
                let t = *t;
                let name = [t.title.as_deref().unwrap_or_default(), &t.name];
                let name = name.into_iter().find(|n| !n.is_empty()).unwrap_or("tool");
                let mut name = if t.name.is_empty() { name.to_owned() } else { t.name.clone() };
                limits::clip(&mut name, 200);
                let args = t.args.or_else(|| t.title.as_ref().map(|t| json!({ "title": t })));
                let item = ItemId::new();
                self.begin_item(&item, ItemKind::Tool, name, args, t.args_cut).await?;
                let o =
                    Open { item, text: String::new(), long: false, prose: false, diffs: t.diffs };
                if let Some(old) = self.items.insert(t.id, o) {
                    let end = Say::End(old.item, Outcome::Interrupted, None);
                    self.floor.say(vec![end]).await?;
                }
            }
            Event::ToolUpdated(t) => {
                if let Some(o) = self.items.get_mut(&t.id)
                    && !t.diffs.is_empty()
                {
                    o.diffs = t.diffs;
                }
            }
            Event::ToolOutput { id, text, whole, cut } => {
                let text = if cut > 0 { format!("{text}\n[{cut} bytes more]") } else { text };
                if self.items.contains_key(&id) {
                    self.text(&id, ItemKind::Tool, &text, whole).await?;
                }
            }
            Event::ToolEnded(t) => {
                if let Some(text) = t.output.as_deref().filter(|_| self.items.contains_key(&t.id)) {
                    self.text(&t.id, ItemKind::Tool, text, true).await?;
                }
                if let Some(o) = self.items.remove(&t.id) {
                    let diffs = if t.diffs.is_empty() { o.diffs } else { t.diffs };
                    let result = result(&diffs, t.error.as_deref());
                    self.floor.say(vec![Say::End(o.item, t.outcome, result)]).await?;
                }
            }
            Event::Asked(q) => self.question(*q).await?,
            Event::AskClosed { id, how } => {
                if how != Settled::Answered
                    && let Some((task, request, _)) = self.questions.remove(&id)
                {
                    task.abort();
                    let answer = if how == Settled::TimedOut { "denied" } else { "expired" };
                    let mut say =
                        vec![Say::Event(Body::RequestClosed { request, answer: answer.into() })];
                    if self.questions.is_empty() && self.run.is_some() {
                        say.push(state(&self.floor, AgentState::Running));
                    }
                    self.floor.say(say).await?;
                }
            }
            Event::Usage(s) => {
                let share = s
                    .context
                    .and_then(|(n, of)| (of > 0).then(|| (n as f64 / of as f64).clamp(0.0, 1.0)));
                let usage = Usage { context: share.or(s.usage.context), ..s.usage };
                let provenance = s.provenance.unwrap_or(Provenance::Reported);
                let on = UsedOn {
                    harness: self.id.clone(),
                    lane: Lane::Program,
                    provider: None,
                    connection: self.connection.clone(),
                    model: self.model.clone(),
                    answered: self.runs_on.clone(),
                    speed: None,
                };
                let body = Body::Usage {
                    agent: self.floor.agent.clone(),
                    usage,
                    provenance,
                    of: s.of,
                    run: self.run.clone(),
                    on: Some(Box::new(on)),
                    cost: s.cost.map(Box::new),
                    totals: s.totals,
                    cut: false,
                    aside: false,
                };
                self.floor.say(vec![Say::Event(body)]).await?;
            }
            Event::Plan(p) => {
                // Told again as it was, it is not said again.
                if self.plan.as_ref() == Some(&p) {
                    return Ok(());
                }
                // One that is gone takes nothing with it but itself.
                let gone = p.steps.is_empty() && p.text.as_ref().is_none_or(String::is_empty);
                if gone && self.plan.as_ref().is_none_or(|q| q.id != p.id) {
                    return Ok(());
                }
                let state = |s| match s {
                    Progress::Todo => TodoState::Todo,
                    Progress::Doing => TodoState::Doing,
                    Progress::Done => TodoState::Done,
                    Progress::Unknown => TodoState::Unknown,
                };
                let steps = p.steps.iter().take(limits::STEPS);
                let body = Body::Todo {
                    agent: self.floor.agent.clone(),
                    run: self.run.clone(),
                    steps: steps.map(|(t, s)| Todo { text: t.clone(), state: state(*s) }).collect(),
                    text: p.text.clone().filter(|t| !t.is_empty()),
                };
                self.plan = Some(p);
                self.floor.say(vec![Say::Event(body)]).await?;
            }
            Event::Notice { level, text } if level != Level::Info => self.notice(&text).await?,
            Event::NotHeard { why } => {
                self.notice(&format!("What was said was not taken: {why}")).await?;
            }
            Event::Limit(l) => {
                let Some(used) = l.used.filter(|u| *u >= 0.9) else { return Ok(()) };
                let words = format!("{}: {:.0} % of {} is used.", self.name, used * 100.0, l.name);
                if self.limit.as_ref() != Some(&words) {
                    self.notice(&words).await?;
                    self.limit = Some(words);
                }
            }
            Event::Began { by_agent: false } => self.ends.began(),
            Event::Began { .. }
            | Event::Session(_)
            | Event::Notice { .. }
            | Event::Unknown { .. }
            | Event::Done(_)
            | Event::Closed(_) => {}
        }
        Ok(())
    }

    async fn is_ready(&mut self, r: Ready) -> Result<(), Stop> {
        self.ready = true;
        self.resumes = r.caps.resume;
        // What it goes on with was told it.
        if self.resume.as_deref() == Some(r.session.as_str()) {
            self.untold = false;
        }
        // Otherwise it begins anew when its program has ended, and says so.
        self.floor.resume(r.caps.resume.then_some(r.session)).await;
        self.runs_on.clone_from(&r.model);
        if let Some(models) = offered(&r.caps) {
            let (agents, id) = (self.floor.agents.clone(), self.id.clone());
            let account = self.connection.clone();
            let put = move || agents.catalogue.put(&id, account.as_deref(), models);
            let _ = tokio::task::spawn_blocking(put).await;
        }
        if let (Some(is), Some(asked)) = (&r.model, &self.model)
            && is != asked
        {
            self.notice(&format!("{} says it runs on {is}, not {asked}.", self.name)).await?;
        }
        Ok(())
    }

    async fn begin_item(
        &mut self,
        item: &ItemId,
        kind: ItemKind,
        name: String,
        args: Option<Value>,
        args_cut: u64,
    ) -> Result<(), Stop> {
        // Outside a run nothing is shown: there is nothing it would be part of.
        let Some(run) = self.run.clone() else { return Ok(()) };
        let (item, agent) = (item.clone(), self.floor.agent.clone());
        let body = Body::ItemStarted { item, run, agent, kind, name, args, args_cut };
        Ok(self.floor.say(vec![Say::Event(body)]).await?)
    }

    /// More of an item's text, or all of it anew: then only what is new is said, and if it is another
    /// text altogether, in another item.
    async fn text(
        &mut self,
        id: &str,
        kind: ItemKind,
        text: &str,
        whole: bool,
    ) -> Result<(), Stop> {
        if self.run.is_none() {
            return Ok(());
        }
        let mut new = text;
        if let Some(o) = self.items.get(id).filter(|_| whole) {
            match text.strip_prefix(o.text.as_str()).filter(|_| !o.long) {
                Some(rest) => new = rest,
                // A tool's item cannot begin again; what it said stays, and what it says now is added.
                None if kind == ItemKind::Tool => {
                    if o.long {
                        return Ok(());
                    }
                    let item = o.item.clone();
                    let line = Say::Text(item, "\n---\n".into());
                    self.floor.say(vec![line]).await?;
                }
                None => {
                    let end = Say::End(o.item.clone(), Outcome::Completed, None);
                    self.items.remove(id);
                    self.floor.say(vec![end]).await?;
                }
            }
        }
        if !self.items.contains_key(id) {
            let item = ItemId::new();
            self.begin_item(&item, kind, String::new(), None, 0).await?;
            let prose = kind == ItemKind::Prose;
            let o = Open { item, text: String::new(), long: false, prose, diffs: vec![] };
            self.items.insert(id.to_owned(), o);
        }
        let Some(o) = self.items.get_mut(id) else { return Ok(()) };
        if whole {
            o.text.clear();
            o.text.push_str(text);
        } else {
            o.text.push_str(text);
        }
        if o.text.len() > HELD {
            o.long = true;
            o.text = String::new();
        }
        if !new.is_empty() {
            let say = Say::Text(o.item.clone(), new.to_owned());
            self.floor.say(vec![say]).await?;
        }
        Ok(())
    }

    async fn notice(&mut self, text: &str) -> Result<(), Stop> {
        let item = ItemId::new();
        if self.run.is_none() {
            return Ok(());
        }
        self.begin_item(&item, ItemKind::Notice, String::new(), None, 0).await?;
        Ok(self.floor.say(noted(item, text)).await?)
    }

    /// What it asks goes to a person, whole, and once: what "always" would be is the program's own.
    async fn question(&mut self, q: Question) -> Result<(), Stop> {
        let yes = q.options.iter().find(|o| o.kind == ChoiceKind::AllowOnce).map(|o| o.id.clone());
        let (Some(yes), true) = (yes, self.run.is_some()) else {
            let _ = self.handle.answer(&q.id, Answer::Refuse).await;
            let words = format!("Not allowed, it cannot be allowed once: {}", q.title);
            return self.notice(&words).await;
        };
        let mut subject = q.title.clone();
        for part in [q.detail.as_deref().unwrap_or_default(), &pretty(&q.subject)] {
            if !part.is_empty() {
                subject.push('\n');
                subject.push_str(part);
            }
        }
        let ask = Ask {
            chain: crate::peers::chain(&self.floor, &self.slot),
            workspace: self.workspace.clone(),
            tool: format!("{}/{}", self.id, q.tool.as_deref().unwrap_or("tool")),
            schema: String::new(),
            subject,
            scope: format!(
                "done by {}, outside Axiom's sandbox{}",
                self.name,
                q.by.as_ref().map(|b| format!("; asked by its agent {b}")).unwrap_or_default()
            ),
            unsandboxed: true,
        };
        let refuse = |why: String| format!("Not allowed, {why}: {}", q.title);
        let mut open = match self.desk.open(&ask) {
            Ok(o) => o,
            Err(e) => {
                let _ = self.handle.answer(&q.id, Answer::Refuse).await;
                return self.notice(&refuse(e.to_string())).await;
            }
        };
        let id = open.id.clone();
        let what = match q.tool.as_deref() {
            Some(t) if t.len() <= 80 => format!("({}) asks to use {t}", self.name),
            _ => format!("({}) asks", self.name),
        };
        match self.floor.say(opened(&self.floor, &id, &ask, &what)).await {
            Ok(()) => {}
            Err(Refused::Closed) => return Err(Stop::Closed),
            Err(Refused::This(why)) => {
                let _ = self.handle.answer(&q.id, Answer::Refuse).await;
                return self.notice(&refuse(why)).await;
            }
        }
        let (name, request) = (q.id.clone(), id.clone());
        let task = self.asked.spawn(async move {
            let a = open.wait().await;
            (name, request, ask, a)
        });
        self.questions.insert(q.id, (task, id, Some(yes)));
        Ok(())
    }

    /// Ends what is open on the transcript.
    fn close(&mut self, outcome: Outcome) -> Vec<Say> {
        let outcome = if outcome == Outcome::Completed { Outcome::Interrupted } else { outcome };
        let mut say: Vec<Say> =
            self.items.drain().map(|(_, o)| Say::End(o.item, outcome, None)).collect();
        for (_, (task, request, _)) in self.questions.drain() {
            task.abort();
            say.push(Say::Event(Body::RequestClosed { request, answer: "expired".into() }));
        }
        say
    }
}

/// What came of telling a program what waits.
/// Until somebody joins; never, where nobody is told.
async fn joined(roster: &mut Option<watch::Receiver<u64>>) {
    if let Some(r) = roster
        && r.changed().await.is_ok()
    {
        return;
    }
    std::future::pending::<()>().await;
}

enum Given {
    Taken,
    NotNow,
    /// Nothing waited any more.
    Nothing,
}

/// Why a turn is not followed to its end.
enum Stop {
    Failed(String),
    /// Its session is closed.
    Closed,
    Gone(Box<Gone>),
}
impl From<Refused> for Stop {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Closed => Stop::Closed,
            Refused::This(why) => Stop::Failed(why),
        }
    }
}

fn noted(item: ItemId, text: &str) -> Vec<Say> {
    vec![Say::Text(item.clone(), text.to_owned()), Say::End(item, Outcome::Completed, None)]
}

impl Floor {
    async fn notice(&self, run: &RunId, text: &str) -> Result<(), Refused> {
        let item = ItemId::new();
        let body = Body::ItemStarted {
            item: item.clone(),
            run: run.clone(),
            agent: self.agent.clone(),
            kind: ItemKind::Notice,
            name: String::new(),
            args: None,
            args_cut: 0,
        };
        let mut say = vec![Say::Event(body)];
        say.extend(noted(item, text));
        self.say(say).await
    }
}

/// The host's answer to a program that goes on by itself.
type Asking = Pin<Box<dyn Future<Output = Result<RunId, axiom_proto::WireError>> + Send>>;

/// Resolves when it has come; never, where nothing was asked.
async fn asked(place: &mut Option<Asking>) -> Result<RunId, axiom_proto::WireError> {
    match place {
        Some(p) => p.await,
        None => std::future::pending().await,
    }
}

async fn stopped(c: &mut watch::Receiver<bool>) {
    if c.wait_for(|c| *c).await.is_err() {
        // Nobody can stop it any more.
        std::future::pending::<()>().await;
    }
}

fn state(f: &Floor, state: AgentState) -> Say {
    Say::Event(Body::AgentState { agent: f.agent.clone(), state })
}

/// One that the end of the host stopped was cut short, and is not said to be stopped.
fn cut_short(
    f: &Floor,
    run: &RunId,
    outcome: Outcome,
    error: Option<String>,
) -> (Outcome, Option<String>) {
    match outcome == Outcome::Cancelled && f.agents.cut_short(run) {
        true => (Outcome::Interrupted, Some(HOST_ENDED.into())),
        false => (outcome, error),
    }
}

fn begun(f: &Floor, run: &RunId, why: Option<Because>) -> Vec<Say> {
    vec![
        Say::Event(Body::RunStarted { run: run.clone(), agent: f.agent.clone(), why }),
        state(f, AgentState::Running),
    ]
}

fn ended(f: &Floor, run: &RunId, outcome: Outcome, error: Option<String>) -> Vec<Say> {
    let now = match outcome {
        Outcome::Completed => AgentState::Done,
        Outcome::Failed => AgentState::Failed,
        _ => AgentState::Paused,
    };
    vec![Say::Event(Body::RunEnded { run: run.clone(), outcome, error }), state(f, now)]
}

fn opened(f: &Floor, id: &RequestId, ask: &Ask, what: &str) -> Vec<Say> {
    vec![
        Say::Event(Body::RequestOpened {
            request: id.clone(),
            agent: f.agent.clone(),
            what: what.into(),
            subject: ask.subject.clone(),
            scope: ask.scope.clone(),
            answerable: Answerable::Live,
            digest: ask.digest(),
            item: None,
            session: false,
        }),
        state(f, AgentState::Asking),
    ]
}

/// The models it says it has, if it says which.
fn offered(c: &Caps) -> Option<Vec<ModelInfo>> {
    let Names::Of(all) = &c.models else { return None };
    let every: Vec<String> = match &c.efforts {
        Names::Of(e) => e.iter().map(|e| e.id.clone()).collect(),
        _ => Vec::new(),
    };
    // Where they depend on the model, one that names none has none.
    let depends = all.iter().any(|m| !m.efforts.is_empty());
    let one = |m: &Name| {
        let efforts = if depends { m.efforts.clone() } else { every.clone() };
        ModelInfo {
            id: m.id.clone(),
            name: m.label.clone(),
            effort: !efforts.is_empty(),
            default_effort: m.default_effort.clone().filter(|e| efforts.contains(e)),
            efforts,
            speeds: if m.fast { vec!["fast".into()] } else { Vec::new() },
            ..ModelInfo::default()
        }
    };
    Some(all.iter().map(one).collect())
}

/// As a person would write it in a shell.
fn command(given: &[(String, Option<String>)], program: &Place, args: &[String]) -> String {
    let quoted = |a: &str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_=./,:@%+".contains(c);
        if !a.is_empty() && a.chars().all(plain) {
            a.to_owned()
        } else {
            format!("'{}'", a.replace('\'', "'\\''"))
        }
    };
    let given = given.iter().map(|(n, v)| match v {
        Some(v) => format!("{n}={}", quoted(v)),
        None => format!("{n}=(secret)"),
    });
    let words = std::iter::once(program.as_str()).chain(args.iter().map(String::as_str));
    given.chain(words.map(quoted)).collect::<Vec<_>>().join(" ")
}

fn scope(
    k: &Known,
    c: Containment,
    trust: bool,
    account: Option<&Place>,
    given: &[(String, Option<String>)],
) -> String {
    let held = match c {
        Containment::Harness => format!("{} says its own sandbox holds it back", k.name),
        _ => "nothing holds it back: it can do whatever you can".into(),
    };
    let folder = if trust {
        "The folder's own settings for it take effect."
    } else {
        "The folder's own settings for it are ignored."
    };
    let account = account.map(|a| format!(" Its account is kept in {a}.")).unwrap_or_default();
    let secrets: Vec<&str> = given.iter().filter(|g| g.1.is_none()).map(|g| g.0.as_str()).collect();
    let secrets = match secrets.as_slice() {
        [] => String::new(),
        all => format!(" It is given what you keep as {}.", all.join(", ")),
    };
    let sign_in = if k.own { "It" } else { "It signs in by itself, and" };
    format!(
        "Outside Axiom's sandbox; {held}. {sign_in} reaches the network. {folder}{account}{secrets}"
    )
}

fn pretty(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => serde_json::to_string_pretty(v).unwrap_or_default(),
    }
}

/// What a tool did, for a person: reported, not proven.
fn result(diffs: &[Diff], error: Option<&str>) -> Option<Value> {
    let mut out = serde_json::Map::new();
    if let Some(e) = error {
        out.insert("error".into(), json!(e));
    }
    let mut text = String::new();
    for d in diffs {
        match (&d.patch, &d.old, &d.new) {
            (Some(p), ..) => {
                text.push_str(p);
                if !text.ends_with('\n') {
                    text.push('\n');
                }
            }
            (None, None, None) => text.push_str(&format!("changed {}\n", d.path)),
            (None, old, new) => {
                text.push_str(&axiom_tools::text::diff(&d.path, old.as_deref(), new.as_deref()));
            }
        }
        if d.cut > 0 {
            text.push_str(&format!("[{} bytes more]\n", d.cut));
        }
    }
    if !text.is_empty() {
        out.insert("diff".into(), json!(text));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(stop: &str) -> Done {
        Done { outcome: Outcome::Completed, stop: stop.into(), error: None }
    }
    /// What is read of a program, in order.
    enum Read {
        /// It takes something, and says how.
        Takes(Took),
        /// A turn at our word begins.
        Began,
        Ends(&'static str),
    }
    use Read::{Began, Ends as Over, Takes};

    #[test]
    fn the_end_that_counts_is_that_of_the_turn_that_was_asked_for() {
        let told = |all: Vec<Read>| {
            let mut e = Ends::default();
            all.into_iter().find_map(|r| {
                match r {
                    Takes(t) => {
                        e.asked();
                        e.took(t);
                    }
                    Began => e.began(),
                    Over(s) => return e.of(end(s)).map(|d| d.stop),
                }
                None
            })
        };
        let mine = Some("mine".to_owned());
        assert_eq!(told(vec![Takes(Took::Began), Began, Over("mine")]), mine);
        // One that it began by itself had come and gone, and nobody had read of it.
        assert_eq!(told(vec![Takes(Took::Began), Over("own"), Began, Over("mine")]), mine);
        let two = vec![Takes(Took::Began), Over("one"), Over("two"), Began, Over("mine")];
        assert_eq!(told(two), mine);
        // Told more, after a turn whose beginning has not been read either.
        let more =
            vec![Takes(Took::Began), Takes(Took::Began), Began, Over("first"), Began, Over("mine")];
        assert_eq!(told(more), mine);
        // It hears what is said in the turn it is in.
        assert_eq!(told(vec![Takes(Took::Steered), Over("mine")]), mine);
        // One that decides for itself says that it begins, and not that this was why.
        let left = vec![Takes(Took::Left), Began, Takes(Took::Began), Over("own"), Began];
        assert_eq!(told(left), None);
    }

    #[test]
    fn what_ends_while_it_is_told_something() {
        // The turn before: what was said began another.
        let mut e = Ends::default();
        e.asked();
        e.early = e.of(end("own"));
        e.took(Took::Began);
        assert!(e.early.is_none());
        // The one that was asked for, before it was known to have been taken.
        let mut e = Ends::default();
        e.asked();
        e.early = e.of(end("own"));
        e.began();
        e.early = e.of(end("mine"));
        e.took(Took::Began);
        assert_eq!(e.early.map(|d| d.stop).as_deref(), Some("mine"));
        // The one it heard it in.
        let mut e = Ends::default();
        e.asked();
        e.early = e.of(end("mine"));
        e.took(Took::Steered);
        assert_eq!(e.early.map(|d| d.stop).as_deref(), Some("mine"));
    }
}
