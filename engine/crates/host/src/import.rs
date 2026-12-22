//! Earlier conversations of the person's own programs, brought in when they ask for it (decision
//! 0026): never before, and nothing beside what they chose. What is read is on record before it is
//! read (SI-23), and labelled as from elsewhere in the commit that brings it (SI-17).

use std::{collections::HashMap, sync::Arc};

use axiom_harness::vars::Hide;
use axiom_policy::{Decision, Place, audit::Containment};
use axiom_proto::{
    Access, AgentId, Body, Brought, BroughtIn, Conversation, Event, Execution, ItemId, ItemKind,
    Looked, Original, OriginalState, Outcome, RunId, SessionId, WireError, now_ms,
};

use crate::{
    agents::{Agents, Earlier, Setup, added, bad, real},
    said::{Deed, Say},
    store::Store,
    transcripts::{self, Folder, Form, Told, What},
};

/// Brought in at once.
pub const AT_ONCE: usize = 20;

/// Whose conversations are meant.
#[derive(Debug, Clone)]
pub struct Of {
    pub folder: String,
    pub program: String,
    pub account: Option<String>,
}

fn internal(e: impl std::fmt::Display) -> WireError {
    crate::connections::internal(e)
}

async fn off<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, WireError> + Send + 'static,
) -> Result<T, WireError> {
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

/// One conversation is one session, whoever asks and however often.
fn session_of(of: &Of, id: &str) -> SessionId {
    let of = format!("{}\0{}\0{id}", of.program, of.account.as_deref().unwrap_or_default());
    SessionId(format!("s_b{}", &axiom_tools::fs::digest(of.as_bytes())[..32]))
}

/// The conversations of this program that agents go on with here, whoever began them: Axiom's own
/// agents of it write to the same files. Beside one of them another session would be a second that
/// writes to it.
async fn held(store: &Store, of: &Of) -> Result<HashMap<String, SessionId>, WireError> {
    let of = of.clone();
    let pick = move |text: &str| {
        let s: Setup = serde_json::from_str(text).ok()?;
        let e = &s.execution;
        s.resume.filter(|_| e.harness == of.program && e.connection == of.account)
    };
    Ok(store.setups(pick).await.map_err(internal)?.into_iter().collect())
}

/// The session a conversation is here as.
async fn here(
    store: &Store,
    held: &HashMap<String, SessionId>,
    of: &Of,
    id: &str,
) -> Result<Option<SessionId>, WireError> {
    if let Some(s) = held.get(id) {
        return Ok(Some(s.clone()));
    }
    let s = session_of(of, id);
    Ok(store.session(s.clone()).await.map_err(internal)?.map(|_| s))
}

async fn put_on_record(
    agents: &Agents,
    store: &Store,
    session: &SessionId,
    folder: &str,
    subject: String,
) -> Result<(), WireError> {
    let deed = Deed {
        chain: vec![],
        workspace: folder.to_owned(),
        tool: "import".into(),
        subject,
        decision: Decision::Allow,
        rules: vec!["a person".into()],
        answered: None,
    };
    agents.record(store, session, deed, Containment::None).await.map_err(internal)
}

/// Where it is looked, and with what.
struct There {
    form: Form,
    name: String,
    folder: Folder,
    /// None: the program was never used.
    root: Option<Place>,
    hide: Hide,
}

fn there(agents: &Agents, of: &Of) -> Result<There, WireError> {
    let form = Form::of(&of.program)
        .ok_or_else(|| bad("only conversations of Claude Code and Codex can be brought in"))?;
    let known = agents.programs.known_as(&of.program);
    let name = known.map_or_else(|| of.program.clone(), |k| k.name);
    let folder = Folder { real: real(of.folder.as_ref())?.to_string(), said: of.folder.clone() };
    let root = agents.keeps(&of.program, of.account.as_deref())?;
    let how = agents.programs.how(&of.program, of.account.as_deref())?;
    // Without what is secret nothing is read: it could not be taken out.
    let vars = agents.programs.vars(&how)?;
    Ok(There { form, name, folder, root, hide: Hide::of(&vars) })
}

/// What a program has of a folder.
pub async fn look(agents: &Arc<Agents>, store: &Store, of: Of) -> Result<Looked, WireError> {
    let (a, o) = (agents.clone(), of.clone());
    let t = off(move || there(&a, &o)).await?;
    let subject = format!("look for {}'s conversations of {}", t.name, t.folder.real);
    // Of no session: there may never be one.
    put_on_record(agents, store, &SessionId(String::new()), &t.folder.real, subject).await?;
    let Some(root) = t.root else { return Ok(Looked { whole: true, ..Looked::default() }) };
    let found =
        off(move || transcripts::look(&root, t.form, &t.folder, &t.hide).map_err(bad)).await?;
    let held = held(store, &of).await?;
    let mut conversations = Vec::with_capacity(found.all.len());
    for s in found.all {
        let session = here(store, &held, &of, &s.id).await?;
        conversations.push(Conversation {
            id: s.id,
            title: s.title,
            at: s.at,
            bytes: s.bytes,
            session,
        });
    }
    let mut looked = Looked { conversations, whole: found.whole, packed: found.packed };
    // What an answer holds, and a list anybody reads.
    if looked.conversations.len() > LISTED {
        looked.conversations.truncate(LISTED);
        looked.whole = false;
    }
    Ok(looked)
}

/// Told of at most, the last.
const LISTED: usize = 1000;

/// Brings some in, each by itself: what is wrong with one is said of that one.
pub async fn bring(
    agents: &Arc<Agents>,
    store: &Store,
    of: Of,
    ids: Vec<String>,
    access: Access,
    trust: bool,
) -> Result<Vec<Brought>, WireError> {
    if ids.is_empty() || ids.len() > AT_ONCE {
        return Err(bad(format!("between 1 and {AT_ONCE} conversations are brought in at once")));
    }
    let written = agents.written(store).await?;
    let (a, o) = (agents.clone(), of.clone());
    let (t, setup) = off(move || {
        let t = there(&a, &o)?;
        // As for any agent, before anything is read: whether it could go on with one.
        let setup = a.setup(
            Setup {
                name: "Lead".into(),
                execution: Execution {
                    harness: o.program.clone(),
                    connection: o.account.clone(),
                    ..Execution::default()
                },
                access,
                workspace: t.folder.real.clone(),
                instructions: Vec::new(),
                trust,
                resume: None,
                began: true,
                brought: None,
                apart: None,
                from: None,
                plan: false,
                planned: None,
                parent: None,
            },
            &written,
        )?;
        Ok((Arc::new(t), setup))
    })
    .await?;
    let held = held(store, &of).await?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(session) = here(store, &held, &of, &id).await? {
            out.push(Brought { id, session: Some(session), before: true, why: None });
            continue;
        }
        let session = session_of(&of, &id);
        let one = one(agents, store, &t, &of, &setup, &session, &id).await;
        out.push(match one {
            Ok(new) => Brought { id, session: Some(session), before: !new, why: None },
            Err(e) => Brought { id, session: None, before: false, why: Some(e.message) },
        });
    }
    Ok(out)
}

/// False: it came in from somewhere else meanwhile.
async fn one(
    agents: &Arc<Agents>,
    store: &Store,
    t: &Arc<There>,
    of: &Of,
    setup: &Setup,
    session: &SessionId,
    id: &str,
) -> Result<bool, WireError> {
    if !transcripts::is_id(id) {
        return Err(bad("that is no conversation's name"));
    }
    let subject = format!("bring in {}'s conversation {id}", t.name);
    put_on_record(agents, store, session, &t.folder.real, subject).await?;
    let (th, i) = (t.clone(), id.to_owned());
    let told = off(move || {
        let root = th.root.as_ref().ok_or_else(|| bad("it is not there any more"))?;
        transcripts::read(root, th.form, &th.folder, &i, &th.hide).map_err(bad)
    })
    .await?;
    let agent = AgentId::new();
    let setup = Setup {
        resume: Some(id.to_owned()),
        brought: Some(Earlier {
            file: told.file.clone(),
            size: told.stand.size,
            changed: told.stand.changed,
        }),
        ..setup.clone()
    };
    let from = BroughtIn {
        agent: agent.clone(),
        program: of.program.clone(),
        id: id.to_owned(),
        at: now_ms(),
        until: 0,
        left: told.left.clone(),
    };
    let events = events(told, &setup, from, &t.name);
    let text = serde_json::to_string(&setup).map_err(internal)?;
    store.bring(session.clone(), events, agent, text).await.map_err(internal)
}

/// The session as it is written: what it is, whose, where it is from, and then what was said, a run
/// for each thing the person said.
fn events(told: Told, setup: &Setup, mut from: BroughtIn, program: &str) -> Vec<Event> {
    let Told { title, pieces, left, stand, .. } = told;
    let agent = from.agent.clone();
    let begin = pieces.iter().map(|p| p.at).find(|at| *at > 0).unwrap_or(stand.changed);
    let title = if title.is_empty() { format!("A conversation of {program}") } else { title };
    let mut all =
        vec![(begin, Body::SessionCreated { title, workspace: Some(setup.workspace.clone()) })];
    all.extend(added(&agent, setup).into_iter().filter_map(|s| match s {
        Say::Event(b) => Some((begin, b)),
        _ => None,
    }));
    let label = all.len();
    let (mut run, mut at): (Option<RunId>, u64) = (None, begin);
    let ended = |run| Body::RunEnded { run, outcome: Outcome::Completed, error: None, limit: None };
    let mut between = Some(left.messages).filter(|n| *n > 0);
    for p in pieces {
        // Never back: a file written by several can go back a little.
        at = at.max(p.at);
        let mine = matches!(p.what, What::Person(_));
        if mine && let Some(r) = run.take() {
            all.push((at, ended(r)));
        }
        let r = run.get_or_insert_with(|| {
            let r = RunId::new();
            all.push((at, Body::RunStarted { run: r.clone(), agent: agent.clone(), why: None }));
            r
        });
        let (kind, name, text, outcome) = match p.what {
            What::Person(t) => (ItemKind::Prompt, String::new(), t, Outcome::Completed),
            What::Agent(t) => (ItemKind::Prose, String::new(), t, Outcome::Completed),
            What::Tool(n, false) => (ItemKind::Tool, n, String::new(), Outcome::Completed),
            What::Tool(n, true) => (ItemKind::Tool, n, String::new(), Outcome::Failed),
        };
        let r = r.clone();
        let mut say = |kind, name, text, outcome| {
            let item = ItemId::new();
            all.push((
                at,
                Body::ItemStarted {
                    item: item.clone(),
                    run: r.clone(),
                    agent: agent.clone(),
                    kind,
                    name,
                    args: None,
                    args_cut: 0,
                    key: None,
                    with: Vec::new(),
                },
            ));
            all.push((at, Body::ItemEnded { item, outcome, text, result: None, result_cut: 0 }));
        };
        say(kind, name, text, outcome);
        // It stands where they are missing: behind the first.
        if let Some(n) = between.take() {
            let words = match n {
                1 => format!("1 message that followed is not kept here. {program} has it."),
                n => format!("{n} messages that followed are not kept here. {program} has them."),
            };
            say(ItemKind::Notice, String::new(), words, Outcome::Completed);
        }
    }
    if let Some(r) = run {
        all.push((at, ended(r)));
    }
    from.until = all.len() as u64 + 1;
    all.insert(label, (begin, Body::SessionBrought(Box::new(from))));
    let number = |(seq, (at, mut body)): (u64, (u64, Body))| {
        body.fit();
        Event { seq, at, body }
    };
    (1..).zip(all).map(number).collect()
}

/// How the program's own file of what an agent goes on with stands, if it was brought in and has not
/// been gone on with. Nothing if there is none.
pub fn stands(agents: &Agents, s: &Setup) -> Option<OriginalState> {
    let was = s.brought.as_ref()?;
    let root = agents.keeps(&s.execution.harness, s.execution.connection.as_deref());
    // What cannot be looked at now is not said to have changed.
    let Ok(root) = root else { return Some(OriginalState::Unknown) };
    let now = root.and_then(|r| transcripts::stands(&r, &was.file));
    Some(match now {
        None => OriginalState::Gone,
        Some(n) if (n.size, n.changed) == (was.size, was.changed) => OriginalState::Same,
        Some(_) => OriginalState::Changed,
    })
}

/// The same, of a session.
pub async fn original(
    agents: &Arc<Agents>,
    store: &Store,
    session: SessionId,
) -> Result<Option<Original>, WireError> {
    let all = store.agents(session).await.map_err(internal)?;
    let agents = agents.clone();
    off(move || {
        for (agent, text) in all {
            let s: Setup = serde_json::from_str(&text).map_err(internal)?;
            if let Some(state) = stands(&agents, &s) {
                return Ok(Some(Original { agent, program: s.execution.harness, state }));
            }
        }
        Ok(None)
    })
    .await
}

/// What a person reads in the run that goes on with one that has changed.
pub fn moved_on(program: &str) -> String {
    format!(
        "This conversation went on in {program} after it was brought in. {program} goes on with all \
         of it; what was said there since is not shown here."
    )
}

/// Whether what a program said on its way out means that it does not have the conversation:
/// Claude Code's words are documented (code.claude.com/docs/en/sessions), Codex's are in its source
/// (`app-server`, `thread/resume`), read 2026-12-22.
pub fn lost(said: &str) -> bool {
    said.contains("No conversation found") || said.contains("no rollout found for thread")
}
