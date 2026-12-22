//! The pull request of the branch that is out (decision 0040): one is opened, and what GitHub has of
//! it is looked at, when a person presses for it. By the person's own `gh`, with fixed arguments, on
//! the one spawn path. Axiom sees no token, and asks nothing by itself.

use std::{sync::Arc, time::Duration};

use axiom_harness::find;
use axiom_policy::{PersonsOwn, Unsandboxed};
use axiom_proto::{
    Call, CheckState, Pull, PullCheck, PullComment, PullLook, PullOpened, PullState, SessionId,
    WireError, limits as wire,
};
use axiom_spawn::{Contain, Job, spawn};
use axiom_tools::text;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{
    agents::{bad, real},
    changes::{self, Sent},
    server::{State, person, to_its_end, value, workspace},
};

/// Of what `gh` answers.
const ANSWER: u64 = 1024 * 1024;
const TIME: Duration = Duration::from_secs(60);
/// Of what is shown.
const CHECKS: usize = 100;
const COMMENTS: usize = 50;
const BODY: usize = 4 * 1024;
/// GitHub gives at most as many at once.
const PAGE: usize = 100;

pub async fn handle(st: &Arc<State>, call: Call) -> Result<Value, WireError> {
    match call {
        Call::PullLook { session, repository } => value(look(st, session, repository).await?),
        Call::PullOpen { session, repository, title, body, base, draft } => {
            let new = New { title, body, base, draft };
            to_its_end(st, |st| async move { value(open(&st, session, repository, new).await?) })
                .await
        }
        _ => Err(bad("that is about no pull request")),
    }
}

/// `owner/name` on github.com of a remote's address. Nothing else of the address is kept: there may
/// be a password in it.
fn on_github(url: &str) -> Option<String> {
    let path = if let Some(rest) = url.strip_prefix("https://").or(url.strip_prefix("ssh://")) {
        let (host, path) = rest.split_once('/')?;
        let host = host.rsplit('@').next()?;
        let host = host.split_once(':').map_or(host, |(h, _)| h);
        host.eq_ignore_ascii_case("github.com").then_some(path)?
    } else {
        let (host, path) = url.split_once(':')?;
        let host = host.rsplit('@').next()?;
        host.eq_ignore_ascii_case("github.com").then_some(path)?
    };
    let path = path.trim_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    let plain = |s: &str, more: &str, most: usize| {
        !s.is_empty()
            && s.len() <= most
            && !s.starts_with('-')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c))
    };
    (plain(owner, "-_", 39) && plain(name, "-_.", 100) && !matches!(name, "." | ".."))
        .then(|| format!("{owner}/{name}"))
}

/// The branch that is out, and where it is on GitHub.
async fn there(
    st: &Arc<State>,
    session: &SessionId,
    folder: &str,
    repository: Option<String>,
) -> Result<(Sent, String), WireError> {
    let sent = changes::sent(&st.agents, session, folder.to_owned(), repository).await?;
    let on =
        on_github(&sent.url).ok_or_else(|| bad(format!("{} is not on github.com", sent.remote)))?;
    Ok((sent, on))
}

async fn look(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
) -> Result<PullLook, WireError> {
    let folder = workspace(st, &session).await?;
    let (sent, on) = there(st, &session, &folder, repository).await?;
    person(
        st,
        &session,
        &folder,
        "pull request",
        format!("gh asks github.com about {} of {on}", sent.to),
    )
    .await?;
    let repo = format!("--repo=github.com/{on}");
    let said = gh(
        st,
        &[
            "pr",
            "list",
            &repo,
            &format!("--head={}", sent.to),
            "--state=all",
            "--limit=20",
            "--json=number,state,isCrossRepository",
        ],
        None,
    )
    .await?;
    // A branch of the same name in somebody's fork is not this one. The latest first; one that is
    // open before any that was.
    let mut all: Vec<Listed> = read(&said)?;
    all.retain(|p| !p.is_cross_repository);
    let found = all.iter().find(|p| p.state == "OPEN").or(all.first());
    let Some(number) = found.map(|p| p.number) else {
        return Ok(PullLook { on, branch: sent.to, pull: None });
    };
    let n = number.to_string();
    let fields = "--json=title,state,isDraft,baseRefName,headRefOid,mergeable,statusCheckRollup,comments,reviews";
    let whole: Whole = read(&gh(st, &["pr", "view", &n, &repo, fields], None).await?)?;
    // What is said about lines is in none of those.
    let at = format!("repos/{on}/pulls/{n}/comments?per_page={PAGE}&sort=created&direction=desc");
    let args = ["api", "--hostname=github.com", "--method=GET", &at];
    let lines: Vec<OnLine> = read(&gh(st, &args, None).await?)?;
    Ok(PullLook { pull: Some(pull(&on, number, whole, lines)), on, branch: sent.to })
}

/// What is to be opened.
struct New {
    title: String,
    body: String,
    base: String,
    draft: bool,
}

async fn open(
    st: &Arc<State>,
    session: SessionId,
    repository: Option<String>,
    new: New,
) -> Result<PullOpened, WireError> {
    let New { title, body, base, draft } = new;
    let title = title.trim();
    if title.is_empty()
        || wire::text_len(title) > wire::TITLE
        || title.chars().any(char::is_control)
    {
        return Err(bad("its title is one line of at most 500 bytes"));
    }
    if wire::text_len(&body) > wire::LONG {
        return Err(bad("what is said of it is longer than 64 KiB"));
    }
    changes::branch_name(&base)?;
    let folder = workspace(st, &session).await?;
    let (sent, on) = there(st, &session, &folder, repository).await?;
    match sent.ahead {
        Some(0) => {}
        Some(n) => {
            return Err(bad(format!("{n} of its commits are not on {}: push first", sent.remote)));
        }
        None => return Err(bad(format!("{} is not on {}: push first", sent.on, sent.remote))),
    }
    if sent.to == base {
        return Err(bad(format!(
            "{} is sent to {base} itself: a branch of its own is needed",
            sent.on
        )));
    }
    let what = if draft { "a draft of a pull request" } else { "a pull request" };
    person(
        st,
        &session,
        &folder,
        "pull request",
        format!("gh opens {what} on github.com/{on}, {} into {base}: {title}", sent.to),
    )
    .await?;
    let mut args = vec![
        "pr".to_owned(),
        "create".into(),
        format!("--repo=github.com/{on}"),
        format!("--head={}", sent.to),
        format!("--base={base}"),
        format!("--title={title}"),
        "--body-file=-".into(),
    ];
    if draft {
        args.push("--draft".into());
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let said = gh(st, &args, Some(body)).await?;
    let said = text::plain(&said);
    let number = said
        .split_whitespace()
        .rev()
        .find_map(|w| w.strip_prefix("https://github.com/")?.split_once("/pull/")?.1.parse().ok())
        .ok_or_else(|| bad("gh did not say which it opened: look at it again"))?;
    Ok(PullOpened { number, url: address(&on, number) })
}

fn address(on: &str, number: u64) -> String {
    format!("https://github.com/{on}/pull/{number}")
}

/// Runs the person's own `gh` in Axiom's own folder: no repository is there, and no agent can make
/// one, whose configuration `gh` or its git would read.
async fn gh(st: &Arc<State>, args: &[&str], input: Option<String>) -> Result<Vec<u8>, WireError> {
    let w = st.agents.editors(st.agents.written(&st.store).await?)?;
    let program = find::find("gh", &w.path, &w.written)
        .map_err(|e| bad(format!("GitHub's own program gh is needed for it: {e}")))?;
    let mut env = w.env()?;
    for (k, v) in [
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_PAGER", "cat"),
        ("NO_COLOR", "1"),
    ] {
        env.set(k, v).map_err(|e| bad(e.to_string()))?;
    }
    let cwd = real(&st.cfg.paths.data)?;
    let job = Job {
        program: program.place().clone(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        cwd,
        env,
        stdin: input.is_some(),
        contain: Contain::None(Unsandboxed::persons(PersonsOwn::GitHub)),
    };
    let mut p = spawn(job).map_err(|e| bad(format!("gh cannot be run: {e}")))?;
    let (Some(out), Some(err)) = (p.stdout.take(), p.stderr.take()) else {
        return Err(bad("gh cannot be run"));
    };
    let stdin = p.stdin.take();
    let (mut said, mut words) = (Vec::new(), Vec::new());
    let (mut out, mut err) = (out.take(ANSWER + 1), err.take(16 * 1024));
    let talk = async {
        let tell = async {
            if let (Some(mut to), Some(text)) = (stdin, input) {
                // One that does not listen says why by itself.
                let _ = to.write_all(text.as_bytes()).await;
                let _ = to.shutdown().await;
            }
        };
        let hear = async {
            let _ = err.read_to_end(&mut words).await;
            // What more it complains of is not kept, and it is not held up by that.
            let _ = tokio::io::copy(err.get_mut(), &mut tokio::io::sink()).await;
        };
        let answer = async {
            let _ = out.read_to_end(&mut said).await;
            said.len() as u64 > ANSWER
        };
        let all = async { tokio::join!(tell, hear) };
        tokio::pin!(answer, all);
        // More than is read: nobody waits for the rest of it.
        let much = tokio::select! {
            much = &mut answer => { if !much { all.await; } much }
            _ = &mut all => answer.await,
        };
        if much {
            p.kill();
        }
        p.wait().await
    };
    let ended = tokio::time::timeout(TIME, talk).await;
    let Ok(ended) = ended else {
        p.kill();
        let _ = p.wait().await;
        return Err(bad("gh did not answer within a minute"));
    };
    let ended = ended.map_err(|e| bad(e.to_string()))?;
    if said.len() as u64 > ANSWER {
        return Err(bad("GitHub has more to say of it than is read here"));
    }
    if ended.code == Some(0) {
        return Ok(said);
    }
    // How gh itself says that nobody is signed in.
    if ended.code == Some(4) {
        return Err(bad("gh is not signed in to github.com: run gh auth login in a terminal"));
    }
    let words = text::plain(&words);
    let words = wire::head(words.trim(), 1000);
    Err(bad(format!(
        "gh: {}",
        if words.is_empty() { "it failed and did not say why" } else { words }
    )))
}

fn read<T: for<'a> Deserialize<'a>>(said: &[u8]) -> Result<T, WireError> {
    serde_json::from_slice(said)
        .map_err(|e| bad(format!("gh answered what is not understood here: {e}")))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    number: u64,
    state: String,
    #[serde(default)]
    is_cross_repository: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Whole {
    title: String,
    state: String,
    is_draft: bool,
    base_ref_name: String,
    head_ref_oid: String,
    mergeable: String,
    status_check_rollup: Option<Vec<Rolled>>,
    comments: Option<Vec<Said>>,
    reviews: Option<Vec<Said>>,
}

/// A check of an application, or the state another service has set: GitHub gives both in one list.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Rolled {
    name: Option<String>,
    workflow_name: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    details_url: Option<String>,
    context: Option<String>,
    state: Option<String>,
    target_url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Login {
    login: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Said {
    id: String,
    author: Option<Login>,
    body: String,
    created_at: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct OnLine {
    id: u64,
    user: Option<Login>,
    path: String,
    line: Option<u32>,
    body: String,
    created_at: String,
}

fn check(c: Rolled) -> PullCheck {
    let said = c.state.or(c.conclusion.filter(|s| !s.is_empty())).or(c.status).unwrap_or_default();
    let state = match said.as_str() {
        "SUCCESS" | "NEUTRAL" => CheckState::Passed,
        "SKIPPED" => CheckState::Skipped,
        "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        | "STALE" => CheckState::Failed,
        "QUEUED" | "IN_PROGRESS" | "PENDING" | "EXPECTED" | "WAITING" | "REQUESTED" => {
            CheckState::Running
        }
        _ => CheckState::Unknown,
    };
    let name = c.name.or(c.context).unwrap_or_default();
    let name = match c.workflow_name.filter(|w| !w.is_empty()) {
        Some(w) => format!("{w} / {name}"),
        None => name,
    };
    let url = c.details_url.or(c.target_url);
    let url = url.filter(|u| u.starts_with("https://") && u.len() <= 2048);
    PullCheck { name: wire::head(&name, wire::TITLE).to_owned(), state, url }
}

fn pull(on: &str, number: u64, w: Whole, lines: Vec<OnLine>) -> Pull {
    let mut cut = lines.len() >= PAGE;
    let mut checks: Vec<_> =
        w.status_check_rollup.unwrap_or_default().into_iter().map(check).collect();
    // What went wrong is never what there was no room for.
    checks.sort_by_key(|c| match c.state {
        CheckState::Failed => 0,
        CheckState::Running => 1,
        CheckState::Unknown => 2,
        CheckState::Passed => 3,
        CheckState::Skipped => 4,
    });
    cut |= checks.len() > CHECKS;
    checks.truncate(CHECKS);
    let by = |l: Option<Login>| l.map_or_else(|| "ghost".into(), |l| l.login);
    let mut comments: Vec<PullComment> = w
        .comments
        .unwrap_or_default()
        .into_iter()
        .chain(w.reviews.unwrap_or_default())
        .map(|c| PullComment {
            id: c.id,
            author: by(c.author),
            at: c.created_at.or(c.submitted_at).unwrap_or_default(),
            path: None,
            line: None,
            body: c.body,
        })
        .chain(lines.into_iter().map(|c| PullComment {
            id: c.id.to_string(),
            author: by(c.user),
            at: c.created_at,
            path: Some(c.path).filter(|p| !p.is_empty()),
            line: c.line,
            body: c.body,
        }))
        // A review whose words are all about lines has none of its own.
        .filter(|c| !c.body.trim().is_empty())
        .collect();
    comments.sort_by(|a, b| b.at.cmp(&a.at));
    cut |= comments.len() > COMMENTS;
    comments.truncate(COMMENTS);
    for c in &mut comments {
        let body = wire::head(&c.body, BODY).to_owned();
        cut |= body.len() < c.body.len();
        c.body = body;
        for s in [&mut c.author, &mut c.at, &mut c.id] {
            *s = wire::head(s, wire::TITLE).to_owned();
        }
        c.path = c.path.take().map(|p| wire::head(&p, wire::WORKSPACE).to_owned());
    }
    Pull {
        number,
        url: address(on, number),
        title: wire::head(&w.title, wire::TITLE).to_owned(),
        state: match w.state.as_str() {
            "OPEN" => PullState::Open,
            "MERGED" => PullState::Merged,
            "CLOSED" => PullState::Closed,
            _ => PullState::Unknown,
        },
        draft: w.is_draft,
        base: wire::head(&w.base_ref_name, wire::TITLE).to_owned(),
        head: wire::head(&w.head_ref_oid, 64).to_owned(),
        conflicts: w.mergeable == "CONFLICTING",
        checks,
        comments,
        cut,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_a_repository_of_github_and_nothing_else_of_its_address() {
        for (url, is) in [
            ("https://github.com/acme/app.git", "acme/app"),
            ("https://GitHub.com/acme/app/", "acme/app"),
            ("https://ada:s3cret@github.com/acme/a.b", "acme/a.b"),
            ("git@github.com:acme/app.git", "acme/app"),
            ("ssh://git@github.com:22/acme/app.git", "acme/app"),
        ] {
            assert_eq!(on_github(url).as_deref(), Some(is), "{url}");
        }
        for no in [
            "",
            "/srv/app.git",
            "https://gitlab.com/acme/app",
            "https://github.com.evil.example/acme/app",
            "https://github.com@evil.example/acme/app",
            "https://github.com/acme",
            "https://github.com/acme/app/more",
            "https://github.com/-x/app",
            "https://github.com/acme/--web",
            "https://github.com/acme/..",
            "https://github.com/acme/app?x",
            "git@github.com.evil:acme/app",
            "http://github.com/acme/app",
        ] {
            assert_eq!(on_github(no), None, "{no}");
        }
    }

    #[test]
    fn what_failed_is_first_and_all_is_bounded() {
        let mut rolled: Vec<_> = (0..200)
            .map(|i| Rolled {
                name: Some(format!("c{i}")),
                conclusion: Some("SUCCESS".into()),
                ..Rolled::default()
            })
            .collect();
        rolled.push(Rolled {
            context: Some("ci/x".into()),
            state: Some("ERROR".into()),
            target_url: Some("javascript:x".into()),
            ..Rolled::default()
        });
        rolled.push(Rolled {
            name: Some("slow".into()),
            conclusion: Some(String::new()),
            status: Some("IN_PROGRESS".into()),
            ..Rolled::default()
        });
        let lines = (0..80)
            .map(|i| OnLine {
                id: i,
                body: "é".repeat(5000),
                created_at: format!("{i:03}"),
                ..OnLine::default()
            })
            .collect();
        let whole = Whole { status_check_rollup: Some(rolled), ..Whole::default() };
        let p = pull("a/b", 7, whole, lines);
        assert_eq!((p.checks[0].name.as_str(), p.checks[0].state), ("ci/x", CheckState::Failed));
        assert_eq!(p.checks[0].url, None);
        assert_eq!(p.checks[1].state, CheckState::Running);
        assert_eq!((p.checks.len(), p.comments.len(), p.cut), (CHECKS, COMMENTS, true));
        assert_eq!((p.comments[0].at.as_str(), p.comments[0].author.as_str()), ("079", "ghost"));
        assert!(p.comments.iter().all(|c| c.body.len() <= BODY));
    }
}
