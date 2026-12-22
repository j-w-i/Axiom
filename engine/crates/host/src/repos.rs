//! What a person has git do in a repository of a session's folder (decision 0018): one thing at a
//! time, on record first, and never under an agent that is at work there.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axiom_policy::Place;
use axiom_proto::{Author, CopySeen, ErrorCode, SessionId, WireError};
use serde_json::{Value, json};
use tokio::sync::{OwnedMutexGuard, watch};

use crate::{
    agents::{Setup, bad},
    changes,
    said::FROM_AXIOM,
    server::{State, person, remote_env, value, workspace},
};

/// How long one waits for another that is at the same repository. A push may take minutes.
const WAITS: Duration = Duration::from_secs(10);
/// Agents that are named in a refusal.
const NAMED: usize = 3;

/// One lock for each repository something is done in.
#[derive(Default)]
pub struct Locks(Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>, watch::Sender<Vec<PathBuf>>);

/// What is out in a repository changes, until this is dropped: no run begins in it meanwhile.
struct Moving<'a>(&'a Locks, PathBuf);

impl Drop for Moving<'_> {
    fn drop(&mut self) {
        self.0.1.send_modify(|all| all.retain(|p| *p != self.1));
    }
}

impl Locks {
    async fn hold(&self, root: &Place, wait: Duration) -> Result<OwnedMutexGuard<()>, WireError> {
        let one = {
            let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            // Those nobody holds or waits for are not kept.
            all.retain(|_, l| Arc::strong_count(l) > 1);
            all.entry(root.as_path().to_path_buf()).or_default().clone()
        };
        tokio::time::timeout(wait, one.lock_owned())
            .await
            .map_err(|_| WireError::new(ErrorCode::Busy, "git is still at work in this repository"))
    }

    fn moving(&self, root: &Place) -> Moving<'_> {
        let root = root.as_path().to_path_buf();
        self.1.send_modify(|all| all.push(root.clone()));
        Moving(self, root)
    }

    /// Once nothing changes any more under who works in `folder`; refused if that takes too long. Who
    /// is about to begin a run counts as at work already: either this waits, or the change is
    /// refused.
    pub async fn settled(&self, folder: &Path) -> Result<(), WireError> {
        self.settled_in(folder, WAITS).await
    }

    async fn settled_in(&self, folder: &Path, wait: Duration) -> Result<(), WireError> {
        let mut all = self.1.subscribe();
        let quiet = all.wait_for(|all| !all.iter().any(|p| meet(p, folder)));
        let quiet = tokio::time::timeout(wait, quiet).await;
        quiet.map(drop).map_err(|_| {
            WireError::new(ErrorCode::Busy, "git is still changing what is out in this folder")
        })
    }
}

/// One of the two is in the other: what is done in one is seen in the other.
fn meet(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// A repository somebody has asked for something in, held while it is done.
struct Here {
    session: SessionId,
    /// The session's folder, and which of its repositories.
    folder: String,
    repository: Option<String>,
    root: Place,
    _held: OwnedMutexGuard<()>,
}

impl Here {
    async fn hold(
        st: &Arc<State>,
        session: SessionId,
        repository: Option<String>,
    ) -> Result<Self, WireError> {
        let folder = workspace(st, &session).await?;
        let (repository, root) =
            changes::place(&st.agents, &session, folder.clone(), repository).await?;
        let _held = st.agents.repositories.hold(&root, WAITS).await?;
        Ok(Self { session, folder, repository: Some(repository), root, _held })
    }

    /// From now on no run begins here, and none is on.
    async fn moves<'a>(&self, st: &'a Arc<State>) -> Result<Moving<'a>, WireError> {
        let moving = st.agents.repositories.moving(&self.root);
        self.nobody_at_work(st).await?;
        Ok(moving)
    }

    /// Refused while an agent of any session is at work in these files; one in a copy of its own is
    /// not in them.
    async fn nobody_at_work(&self, st: &Arc<State>) -> Result<(), WireError> {
        let mut names = Vec::new();
        for (session, agent, slot) in st.agents.known() {
            if !slot.working() {
                continue;
            }
            let Some(s) = setup(st, &session, &agent).await? else { continue };
            if meet(Path::new(&s.workspace), self.root.as_path()) {
                let elsewhere = if session == self.session { "" } else { " (in another session)" };
                names.push(format!("{}{elsewhere}", s.name));
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        let more = names.len().saturating_sub(NAMED);
        names.truncate(NAMED);
        let mut who = names.join(", ");
        if more > 0 {
            who += &format!(" and {more} more");
        }
        Err(WireError::new(
            ErrorCode::Busy,
            format!("{who} at work in this folder: wait until the work is done, or stop it first"),
        ))
    }

    /// Whoever has worked here, and has no copy of its own, hears it before the next thing it is told.
    async fn tell_agents(&self, st: &Arc<State>) -> Result<(), WireError> {
        let branch = changes::branch_out(&st.agents, &self.session, &self.folder, &self.repository)
            .await?
            .map_or_else(|| "no branch is".to_owned(), |b| format!("the branch {b} is"));
        let text = format!(
            "{FROM_AXIOM} a person has changed what git has out in {}: {branch} out now. Files can \
             differ from what you read: look at them again before you rely on them.)",
            self.root
        );
        let mut all = st.agents.known();
        // Also those of this session that nobody has spoken to since the host began.
        let stored = st.store.agents(self.session.clone()).await;
        for (agent, _) in stored.map_err(|e| bad(e.to_string()))? {
            if !all.iter().any(|(s, a, _)| *s == self.session && *a == agent) {
                let slot = st.agents.slot(&self.session, &agent);
                all.push((self.session.clone(), agent, slot));
            }
        }
        for (session, agent, slot) in all {
            let Some(s) = setup(st, &session, &agent).await? else { continue };
            if s.began && s.apart.is_none() && meet(Path::new(&s.workspace), self.root.as_path()) {
                slot.note(Some(text.clone()));
            }
        }
        Ok(())
    }

    /// On record before it is done (SI-23).
    async fn record(&self, st: &Arc<State>, what: String) -> Result<(), WireError> {
        person(st, &self.session, &self.folder, "git", format!("{what} in {}", self.root)).await
    }
}

async fn setup(
    st: &Arc<State>,
    session: &SessionId,
    agent: &axiom_proto::AgentId,
) -> Result<Option<Setup>, WireError> {
    let all = st.store.agents(session.clone()).await.map_err(|e| bad(e.to_string()))?;
    let one = all.into_iter().find(|(a, _)| a == agent);
    // One that has been removed is nowhere.
    one.map(|(_, t)| serde_json::from_str(&t).map_err(|e| bad(e.to_string()))).transpose()
}

/// What a person has seen and says of a commit.
pub struct Commit {
    pub files: Vec<CopySeen>,
    pub message: String,
    pub branch: Option<String>,
    pub onto_default: bool,
    pub author: Option<Author>,
}

pub async fn commit(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
    c: Commit,
) -> Result<Value, WireError> {
    let here = Here::hold(st, session, repository).await?;
    // Nothing of the files changes; the branch under them does.
    let moving = match c.branch {
        Some(_) => Some(here.moves(st).await?),
        None => None,
    };
    let names: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
    let on = c.branch.as_deref().map_or_else(String::new, |b| format!(" on a new branch {b}"));
    here.record(st, format!("commit{on}: {}", names.join(", "))).await?;
    let done = changes::commit(
        &st.agents,
        &here.session,
        here.folder.clone(),
        here.repository.clone(),
        c.files,
        c.message,
        c.branch,
        c.onto_default,
        c.author,
        st.cfg.home.clone(),
    )
    .await?;
    if moving.is_some() {
        here.tell_agents(st).await?;
    }
    value(done)
}

pub async fn push(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
) -> Result<Value, WireError> {
    let here = Here::hold(st, session, repository).await?;
    let out = remote_env(st).await?;
    let (f, r) = (here.folder.clone(), here.repository.clone());
    let what = changes::remote_words(&st.agents, &here.session, f.clone(), r.clone(), &out).await?;
    here.record(st, format!("push {what}")).await?;
    let said = changes::push(&st.agents, &here.session, f, r, out).await?;
    Ok(json!({ "said": said }))
}

pub async fn pull(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
) -> Result<Value, WireError> {
    let here = Here::hold(st, session, repository).await?;
    here.nobody_at_work(st).await?;
    let out = remote_env(st).await?;
    let (f, r) = (here.folder.clone(), here.repository.clone());
    let what = changes::remote_words(&st.agents, &here.session, f.clone(), r.clone(), &out).await?;
    here.record(st, format!("pull {what}")).await?;
    changes::ask_for(&st.agents, &here.session, f.clone(), r.clone(), out).await?;
    // Asking may have taken minutes: only now does anything change, and who began meanwhile counts.
    let _moving = here.moves(st).await?;
    let said = changes::pull(&st.agents, &here.session, f, r).await?;
    here.tell_agents(st).await?;
    Ok(json!({ "said": said }))
}

pub async fn fetch(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
) -> Result<Value, WireError> {
    let here = Here::hold(st, session, repository).await?;
    let out = remote_env(st).await?;
    let (f, r) = (here.folder.clone(), here.repository.clone());
    let what = changes::fetch_words(&st.agents, &here.session, f.clone(), r.clone(), &out).await?;
    here.record(st, format!("fetch {what}")).await?;
    let said = changes::fetch(&st.agents, &here.session, f, r, out).await?;
    Ok(json!({ "said": said }))
}

pub async fn switch(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
    to: changes::Switch,
) -> Result<Value, WireError> {
    let here = Here::hold(st, session, repository).await?;
    to.check()?;
    let _moving = here.moves(st).await?;
    let made = if to.create { "a new branch " } else { "" };
    let from = to.from.as_deref().map_or_else(String::new, |f| format!(" from {f}"));
    here.record(st, format!("switch to {made}{}{from}", to.branch)).await?;
    let (f, r) = (here.folder.clone(), here.repository.clone());
    let done = changes::switch(&st.agents, &here.session, f, r, to).await?;
    here.tell_agents(st).await?;
    value(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_that_meet() {
        let m = |a: &str, b: &str| meet(Path::new(a), Path::new(b));
        assert!(m("/w", "/w") && m("/w", "/w/api") && m("/w/api/src", "/w/api"));
        assert!(!m("/w", "/w2") && !m("/w/api", "/w/web"));
    }

    #[tokio::test]
    async fn a_run_waits_for_what_moves_under_it() {
        let locks = Locks::default();
        let root = Place::new(if cfg!(windows) { "C:\\w" } else { "/w" }).expect("a place");
        let moving = locks.moving(&root);
        let (inside, other) = (root.as_path().join("sub"), root.as_path().with_file_name("x"));
        let soon = Duration::from_millis(20);
        assert!(tokio::time::timeout(soon, locks.settled(&other)).await.is_ok(), "elsewhere");
        assert!(tokio::time::timeout(soon, locks.settled(&inside)).await.is_err(), "it moves");
        // However long that takes, none begins over it.
        let no = locks.settled_in(&inside, soon).await.expect_err("it moves still");
        assert_eq!(no.code, ErrorCode::Busy);
        drop(moving);
        assert!(tokio::time::timeout(soon, locks.settled(&inside)).await.is_ok(), "it is done");
    }

    #[tokio::test]
    async fn one_at_a_time_and_none_is_kept() {
        let locks = Locks::default();
        let soon = Duration::from_millis(20);
        let (a, b) = if cfg!(windows) { ("C:\\a", "C:\\b") } else { ("/a", "/b") };
        let (a, b) = (Place::new(a).expect("a place"), Place::new(b).expect("a place"));
        let one = locks.hold(&a, soon).await.expect("free");
        let other = locks.hold(&b, soon).await.expect("another is free");
        let no = locks.hold(&a, soon).await.expect_err("held");
        assert_eq!(no.code, ErrorCode::Busy);
        drop((one, other));
        drop(locks.hold(&a, soon).await.expect("free again"));
        drop(locks.hold(&b, soon).await.expect("free"));
        assert_eq!(locks.0.lock().expect("whole").len(), 1);
    }
}
