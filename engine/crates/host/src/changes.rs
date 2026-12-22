//! What has been changed in a session's folder since its last commit, as git has it. Git runs in the
//! sandbox, reading only and without a network, whatever a repository's configuration would have it
//! run (SI-6, SI-22); what is not tracked is read by handle.

use std::time::Duration;

use axiom_policy::{Caps, Place, Profile};
use axiom_proto::{
    AgentId, Author, Changed, Changes, CommitInfo, CommitShown, Committed, CopySeen, NotSent,
    SessionId, WireError,
    git::{Branch, Switched},
};
use axiom_spawn::{Contain, Env, Job, spawn};
use axiom_tools::{Site, fs, text};
use tokio::io::AsyncReadExt;

use crate::agents::{Agents, bad};

/// Of what git says, at most.
const MOST: usize = 2 * 1024 * 1024;
/// Of the names of what it tracks.
const TRACKED: usize = 32 * 1024 * 1024;
/// Of a file that is not tracked.
const FILE: u64 = 256 * 1024;
/// Files that are shown.
const FILES: usize = 1000;
const LONGEST: Duration = Duration::from_secs(20);
/// What a repository without a commit is compared with.
const NOTHING: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// Where git is, if it is a program of the system's.
fn git(site: &Site) -> Option<Place> {
    site.path
        .iter()
        .filter(|d| !d.as_path().starts_with(site.keep.home().as_path()))
        .filter_map(|d| d.join("git").ok())
        .find(|p| p.as_path().is_file())
}

struct Git {
    program: Place,
    site: Site,
}

/// What a git that a person had run may write (decision 0018).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Writes {
    /// The repository's own `.git`, but for what is kept in it.
    Git,
    /// That, and the folder: a fast-forward.
    Folder,
}

/// What git said when it was done: whether it did it, and in its own words why not.
struct Said {
    ok: bool,
    err: String,
}

impl Git {
    /// The repository's own `.git`, if it is a folder: a worktree's or a submodule's is a file
    /// that leads elsewhere, which is not written here.
    fn git_dir(&self) -> Result<Place, WireError> {
        let d = self.site.workspace.join(".git").map_err(|e| bad(e.to_string()))?;
        match std::fs::symlink_metadata(d.as_path()) {
            Ok(m) if m.is_dir() => Ok(d),
            _ => Err(bad(
                "this repository keeps its history elsewhere (a worktree or a submodule): commit in a terminal",
            )),
        }
    }

    /// Runs git as a person's own act, writing what `writes` says, with `input` on its standard
    /// input. Its output is not kept; its complaint is.
    async fn act(
        &self,
        args: &[&str],
        writes: Writes,
        input: Option<&[u8]>,
    ) -> Result<Said, WireError> {
        let s = &self.site;
        let caps = Caps { run: true, ..s.caps.clone() };
        let profile = Profile::persons_git(
            &caps,
            &s.keep,
            &s.system,
            &s.scratch,
            &self.git_dir()?,
            writes == Writes::Folder,
        )
        .map_err(|e| bad(e.to_string()))?;
        let first = [
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "diff.external=",
            "-c",
            "protocol.allow=never",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.editor=false",
        ];
        let mut env = Env::new(&s.path, &s.scratch, &s.scratch);
        env.set("GIT_CONFIG_NOSYSTEM", "1").map_err(|e| bad(e.to_string()))?;
        let job = Job {
            program: self.program.clone(),
            args: first.iter().chain(args).map(|a| (*a).to_owned()).collect(),
            cwd: s.workspace.clone(),
            env,
            stdin: input.is_some(),
            contain: Contain::Sandbox(profile),
        };
        let mut p = spawn(job).map_err(|e| bad(format!("git cannot be run: {e}")))?;
        if let (Some(mut i), Some(text)) = (p.stdin.take(), input) {
            use tokio::io::AsyncWriteExt;
            let _ = i.write_all(text).await;
        }
        let (Some(mut out), Some(err)) = (p.stdout.take(), p.stderr.take()) else {
            return Err(bad("git cannot be run"));
        };
        let mut words = Vec::new();
        let mut err = err.take(16 * 1024);
        let read = async {
            let mut sink = [0; 4096];
            let quiet = async { while out.read(&mut sink).await.is_ok_and(|n| n > 0) {} };
            let _ = tokio::join!(quiet, err.read_to_end(&mut words));
        };
        if tokio::time::timeout(LONGEST * 3, read).await.is_err() {
            p.kill();
        }
        let ended = p.wait().await.map_err(|e| bad(e.to_string()))?;
        // Where a sandbox can only say afterwards that a protected name was made (Linux), that it
        // was is a failure, and its person is told what.
        if let Some(m) = ended.made.first() {
            return Ok(Said {
                ok: false,
                err: format!(
                    "git made {}, which other programs take orders from: look at it first",
                    m.display()
                ),
            });
        }
        Ok(Said { ok: ended.code == Some(0), err: text::plain(&words).trim().to_owned() })
    }

    /// What it says, and whether that was all.
    async fn run(&self, args: &[&str]) -> Result<Option<(Vec<u8>, bool)>, WireError> {
        self.run_to(args, MOST).await
    }

    async fn run_to(
        &self,
        args: &[&str],
        most: usize,
    ) -> Result<Option<(Vec<u8>, bool)>, WireError> {
        let s = &self.site;
        let caps = Caps { run: true, ..s.caps.clone() };
        let profile = Profile::read_only(&caps, &s.keep, &s.system, &s.scratch)
            .map_err(|e| bad(e.to_string()))?;
        // Nothing of a configuration that starts something, for where the sandbox would stop it only
        // with an error; and no file of it but the repository's.
        let first = [
            "--no-optional-locks",
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "diff.external=",
            "-c",
            "protocol.allow=never",
        ];
        let mut env = Env::new(&s.path, &s.scratch, &s.scratch);
        env.set("GIT_CONFIG_NOSYSTEM", "1").map_err(|e| bad(e.to_string()))?;
        let job = Job {
            program: self.program.clone(),
            args: first.iter().chain(args).map(|a| (*a).to_owned()).collect(),
            cwd: s.workspace.clone(),
            env,
            stdin: false,
            contain: Contain::Sandbox(profile),
        };
        let mut p = spawn(job).map_err(|e| bad(format!("git cannot be run: {e}")))?;
        let (Some(out), Some(mut err)) = (p.stdout.take(), p.stderr.take()) else {
            return Err(bad("git cannot be run"));
        };
        let mut said = Vec::new();
        let mut first = out.take(most as u64 + 1);
        let mut words = [0; 4096];
        let (cut, mut cut_seen) = tokio::sync::watch::channel(false);
        let read = async {
            // What it complains of is not kept, and does not hold it up: nor once it has said more
            // than is kept, when it is stopped.
            let quiet = async { while err.read(&mut words).await.is_ok_and(|n| n > 0) {} };
            let all = async {
                let r = first.read_to_end(&mut said).await;
                let _ = cut.send(said.len() > most);
                r
            };
            let (r, ()) = tokio::join!(all, async {
                tokio::select! {
                    () = quiet => {},
                    () = tokio::time::sleep(LONGEST) => {},
                    _ = cut_seen.wait_for(|c| *c) => {},
                }
            });
            r
        };
        let done = tokio::time::timeout(LONGEST, read).await;
        let whole = said.len() <= most && done.is_ok_and(|r| r.is_ok());
        if !whole {
            p.kill();
        }
        let ended = p.wait().await.map_err(|e| bad(e.to_string()))?;
        said.truncate(most);
        Ok((ended.code == Some(0) || !whole).then_some((said, whole)))
    }
}

/// Folders that are never looked into for repositories: what is built or fetched.
const NOT_IN: &[&str] = &["node_modules", "target", "build", "dist", "vendor", ".venv", "venv"];
/// Repositories found in one folder, at most.
const REPOSITORIES: usize = 32;

/// The repositories of a folder: its own (`""`), and those at most two levels down, never in a
/// hidden or built folder, and never through a link.
pub fn repositories(root: &Place) -> Vec<String> {
    let mut out = Vec::new();
    let is_repo = |p: &std::path::Path| std::fs::symlink_metadata(p.join(".git")).is_ok();
    if is_repo(root.as_path()) {
        out.push(String::new());
    }
    let mut todo = vec![(root.as_path().to_path_buf(), String::new(), 0)];
    while let Some((dir, rel, depth)) = todo.pop() {
        if depth >= 2 {
            continue;
        }
        let Ok(all) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = all
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|n| !n.starts_with('.') && !NOT_IN.contains(&n.as_str()))
            .collect();
        names.sort();
        for n in names.into_iter().rev().take(1000) {
            let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
            let p = dir.join(&n);
            if is_repo(&p) {
                out.push(r.clone());
            }
            todo.push((p, r, depth + 1));
        }
        if out.len() >= REPOSITORIES {
            break;
        }
    }
    out.sort();
    out.truncate(REPOSITORIES);
    out
}

/// A branch or a commit as a person names it: never something git would take for an option.
pub fn revision(r: &str) -> Result<&str, WireError> {
    let ok = !r.is_empty()
        && r.len() <= 200
        && !r.starts_with('-')
        && !r.contains("..")
        && r.chars().all(|c| c.is_ascii_alphanumeric() || "._/@^~-{}".contains(c));
    if ok { Ok(r) } else { Err(bad("that is no name of a branch or a commit")) }
}

/// Which repository of a folder is meant, as [`repositories`] names it: the one that is named, or the
/// folder's own, or else the first it holds. `None`: it holds none.
fn which(top: &Place, named: Option<&str>) -> Result<Option<String>, WireError> {
    let own = || std::fs::symlink_metadata(top.as_path().join(".git")).is_ok();
    match named {
        Some("") => Ok(own().then(String::new)),
        Some(r) if repositories(top).iter().any(|k| k == r) => Ok(Some(r.to_owned())),
        Some(_) => Err(bad("no such repository in the folder")),
        None if own() => Ok(Some(String::new())),
        None => Ok(repositories(top).into_iter().next()),
    }
}

/// Git, as a person looks at a repository of a session's folder.
async fn looking_at(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
) -> Result<Option<Git>, WireError> {
    let a = agents.clone();
    // Its scratch is nobody's but this session's.
    let id = AgentId(format!("git_{}", session.0));
    let site = tokio::task::spawn_blocking(move || {
        let top = a.looking(&workspace, &id)?;
        match which(&top.workspace, repository.as_deref())? {
            None => Ok(None),
            Some(r) if r.is_empty() => Ok(Some(top)),
            Some(r) => a.looking(&format!("{workspace}/{r}"), &id).map(Some),
        }
    })
    .await
    .map_err(|e| bad(e.to_string()))??;
    let Some(site) = site.filter(|s| s.workspace.as_path().join(".git").exists()) else {
        return Ok(None);
    };
    let Some(program) = git(&site) else { return Err(bad("git was not found")) };
    Ok(Some(Git { program, site }))
}

/// Which repository is meant, and where it is.
pub async fn place(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
) -> Result<(String, Place), WireError> {
    let a = agents.clone();
    let id = AgentId(format!("git_{}", session.0));
    tokio::task::spawn_blocking(move || {
        let top = a.looking(&workspace, &id)?.workspace;
        let r = which(&top, repository.as_deref())?;
        let r = r.ok_or_else(|| bad("the folder is not a git repository"))?;
        let at = if r.is_empty() { top } else { top.join(&r).map_err(|e| bad(e.to_string()))? };
        Ok((r, at))
    })
    .await
    .map_err(|e| bad(e.to_string()))?
}

/// The branch that is out.
pub async fn branch_out(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: &str,
    repository: &Option<String>,
) -> Result<Option<String>, WireError> {
    match looking_at(agents, session, workspace.to_owned(), repository.clone()).await? {
        Some(git) => Ok(out(&git).await?.branch),
        None => Ok(None),
    }
}

/// What there is to say of the folder; `repository` is false if git has nothing to do with it.
pub async fn changes(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    against: Option<(String, bool)>,
) -> Result<Changes, WireError> {
    let top = Place::new(&workspace).map_err(|e| bad(e.to_string()))?;
    let (found, shown) = tokio::task::spawn_blocking(move || {
        Ok::<_, WireError>((repositories(&top), which(&top, repository.as_deref())?))
    })
    .await
    .map_err(|e| bad(e.to_string()))??;
    let none = Changes { repositories: found, ..Changes::default() };
    let repository = shown.clone();
    // A repository inside the folder is held to the folder's rules as well as to its own.
    let holds = {
        let (a, w, id) = (agents.clone(), workspace.clone(), AgentId(format!("git_{}", session.0)));
        let site = tokio::task::spawn_blocking(move || a.looking(&w, &id));
        site.await.map_err(|e| bad(e.to_string()))??
    };
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Ok(none);
    };
    let Some((head, _)) = git
        .run(&[
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=all",
        ])
        .await?
    else {
        return Ok(none);
    };
    let (branch, mut files, untracked) = status(&head);
    let mut whole = files.len() < FILES;
    files.truncate(FILES);
    let head =
        |h: Option<(Vec<u8>, bool)>| h.map(|(h, _)| String::from_utf8_lossy(&h).trim().to_owned());
    let since = match &against {
        None => head(git.run(&["rev-parse", "--quiet", "--verify", "HEAD"]).await?)
            .unwrap_or_else(|| NOTHING.into()),
        Some((r, base)) => {
            let r = revision(r)?;
            let found = if *base {
                git.run(&["merge-base", "HEAD", "--end-of-options", r]).await?
            } else {
                git.run(&[
                    "rev-parse",
                    "--quiet",
                    "--verify",
                    "--end-of-options",
                    &format!("{r}^{{commit}}"),
                ])
                .await?
            };
            head(found).ok_or_else(|| bad(format!("{r} is not known to this repository")))?
        }
    };
    let remote = remote_of(&git, branch.as_deref()).await?;
    let (upstream, ahead, behind) =
        upstream(&git, branch.as_deref(), remote.as_ref().map(|r| r.0.as_str())).await?;
    let diff = git
        .run(&[
            "diff",
            &since,
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=all",
            "--src-prefix=",
            "--dst-prefix=",
            "--",
        ])
        .await?;
    let (diff, all) = diff.unwrap_or_default();
    whole &= all;
    let mut diff = String::from_utf8_lossy(&diff).into_owned();
    let default_branch = default_branch(&git).await?;
    let hooks = has_hooks(&git.site.workspace);
    // What each is now, so that a commit takes it as it was shown.
    let (root, paths) =
        (git.site.workspace.clone(), files.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
    let site = git.site;
    let (digests, site) = tokio::task::spawn_blocking(move || {
        let of = |p: &String| {
            // One that cannot be judged is kept.
            let kept = match site.workspace.join(p) {
                Ok(at) => {
                    not_sent(&site, p, &at).or_else(|| (!holds.reads(&at)).then(|| KEPT.to_owned()))
                }
                Err(e) => Some(e.to_string()),
            };
            (digest_now(&root, p).ok().flatten(), kept)
        };
        let all = paths.iter().map(of).collect::<Vec<_>>();
        (all, site)
    })
    .await
    .map_err(|e| bad(e.to_string()))?;
    for (f, (d, kept)) in files.iter_mut().zip(digests) {
        f.digest = d;
        f.kept = kept;
    }
    let (remote, remote_url) = match remote {
        Some((r, u)) => (Some(r), u),
        None => (None, None),
    };
    let (more, rest) = tokio::task::spawn_blocking(move || new_files(&site, untracked))
        .await
        .map_err(|e| bad(e.to_string()))?;
    diff.push_str(&more);
    whole &= rest;
    Ok(Changes {
        repository: true,
        branch,
        files,
        diff,
        whole,
        repositories: none.repositories,
        shown,
        upstream,
        ahead,
        behind,
        against: against.map(|(r, base)| if base { format!("where {r} parted") } else { r }),
        default_branch,
        hooks,
        remote,
        remote_url,
    })
}

/// The branch the one that is out follows, and how far apart they are, as of the last fetch. One
/// that was made here and sent has none in the configuration, which Axiom does not write: it follows
/// the branch it was sent to, once there is one.
async fn upstream(
    git: &Git,
    branch: Option<&str>,
    remote: Option<&str>,
) -> Result<(Option<String>, Option<u32>, Option<u32>), WireError> {
    let name =
        git.run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"]).await?;
    let mut name = name.map(|(n, _)| String::from_utf8_lossy(&n).trim().to_owned());
    let mut full = "@{upstream}".to_owned();
    if name.is_none()
        && let (Some(b), Some(r)) = (branch, remote)
    {
        let to = sent_to(git, b).await?;
        let sent = format!("refs/remotes/{r}/{to}");
        if git.run(&["show-ref", "--verify", "--quiet", &sent]).await?.is_some() {
            (name, full) = (Some(format!("{r}/{to}")), sent);
        }
    }
    let Some(name) = name else { return Ok((None, None, None)) };
    let range = format!("HEAD...{full}");
    let counts = git.run(&["rev-list", "--left-right", "--count", &range, "--"]).await?;
    let counts = counts.map(|(c, _)| String::from_utf8_lossy(&c).into_owned()).unwrap_or_default();
    let mut n = counts.split_whitespace().filter_map(|x| x.parse().ok());
    Ok((Some(name), n.next(), n.next()))
}

/// The branch of the remote's that a branch is sent to: the one it follows, or its own name.
async fn sent_to(git: &Git, on: &str) -> Result<String, WireError> {
    let merge = git.run(&["config", "--get", &format!("branch.{on}.merge")]).await?;
    Ok(merge
        .map(|(m, _)| {
            String::from_utf8_lossy(&m).trim().trim_start_matches("refs/heads/").to_owned()
        })
        .filter(|b| revision(b).is_ok())
        .unwrap_or_else(|| on.to_owned()))
}

/// The unit separators git is asked to put between fields and commits.
const FIELD: char = '\u{1f}';
const ONE: char = '\u{1e}';
const FORMAT: &str = "--format=%H%x1f%an%x1f%at%x1f%s%x1e";

fn commits(said: &[u8]) -> Vec<CommitInfo> {
    String::from_utf8_lossy(said)
        .split(ONE)
        .filter_map(|c| {
            let mut f = c.trim_start_matches('\n').split(FIELD);
            Some(CommitInfo {
                id: f.next()?.to_owned(),
                author: f.next()?.to_owned(),
                at: f.next()?.parse().ok()?,
                subject: f.next()?.to_owned(),
            })
        })
        .filter(|c| c.id.len() >= 40)
        .collect()
}

/// The last commits, newest first.
pub async fn log(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    from: Option<String>,
    most: u32,
) -> Result<Vec<CommitInfo>, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let n = format!("-n{}", most.clamp(1, 500));
    let mut args = vec!["log", "--no-color", FORMAT, &n];
    let from = from.as_deref().map(revision).transpose()?;
    if let Some(r) = from {
        args.extend(["--end-of-options", r]);
    }
    let said = git.run(&args).await?;
    Ok(said.map(|(s, _)| commits(&s)).unwrap_or_default())
}

/// One commit, with what it changed.
pub async fn show(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    commit: &str,
) -> Result<CommitShown, WireError> {
    let commit = revision(commit)?;
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let c = format!("{commit}^{{commit}}");
    let head = git.run(&["log", "-n1", "--no-color", FORMAT, "--end-of-options", &c]).await?;
    let info = head.map(|(h, _)| commits(&h)).unwrap_or_default().into_iter().next();
    let info = info.ok_or_else(|| bad(format!("{commit} is not known to this repository")))?;
    let message =
        git.run(&["log", "-n1", "--no-color", "--format=%B", "--end-of-options", &c]).await?;
    let message =
        message.map(|(m, _)| String::from_utf8_lossy(&m).trim_end().to_owned()).unwrap_or_default();
    let diff = git
        .run(&[
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=all",
            "--src-prefix=",
            "--dst-prefix=",
            "--end-of-options",
            &c,
        ])
        .await?;
    let (diff, whole) = diff.unwrap_or_default();
    Ok(CommitShown {
        commit: info,
        message,
        diff: String::from_utf8_lossy(&diff).into_owned(),
        whole,
    })
}

/// Branches, its own first and then the remotes', each the latest first.
pub async fn branches(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
) -> Result<Vec<Branch>, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Ok(Vec::new());
    };
    let mut all = Vec::new();
    for (place, remote) in [("refs/heads", false), ("refs/remotes", true)] {
        let said = git
            .run(&[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname)%1f%(HEAD)%1f%(upstream)%1f%(committerdate:unix)%1f%(symref)",
                BRANCHES,
                place,
            ])
            .await?;
        let said = said.map(|(s, _)| String::from_utf8_lossy(&s).into_owned()).unwrap_or_default();
        all.extend(said.lines().filter_map(|l| branch(l, place, remote)));
    }
    Ok(all)
}

/// Of each kind, at most.
const BRANCHES: &str = "--count=500";

fn branch(line: &str, place: &str, remote: bool) -> Option<Branch> {
    let short = |r: &str| {
        let r = r.strip_prefix("refs/heads/").or_else(|| r.strip_prefix("refs/remotes/"))?;
        (!r.is_empty()).then(|| r.to_owned())
    };
    let mut f = line.split(FIELD);
    let name = f.next()?.strip_prefix(place)?.strip_prefix('/')?.to_owned();
    let (head, upstream, at, points) = (f.next()?, f.next()?, f.next()?, f.next()?);
    // A remote's `HEAD` is another name of one of them.
    if remote && !points.is_empty() {
        return None;
    }
    Some(Branch {
        name,
        remote,
        current: head == "*",
        upstream: short(upstream),
        at: at.parse().unwrap_or(0),
    })
}

/// What git tracks in a folder, whatever it would ignore now. Nothing, where git has no say.
pub async fn tracked(site: &Site) -> Result<Vec<String>, WireError> {
    if !site.workspace.as_path().join(".git").is_dir() {
        return Ok(Vec::new());
    }
    let Some(program) = git(site) else { return Ok(Vec::new()) };
    let git = Git { program, site: site.clone() };
    let Some((all, whole)) = git.run_to(&["ls-files", "-z"], TRACKED).await? else {
        return Ok(Vec::new());
    };
    if !whole {
        return Err(bad("git did not say in time what it tracks, or it is too much"));
    }
    let names = all.split(|b| *b == 0).filter(|n| !n.is_empty());
    Ok(names.filter_map(|n| String::from_utf8(n.to_vec()).ok()).collect())
}

/// What git's status says: the branch, what has changed, and what of it is not tracked.
fn status(s: &[u8]) -> (Option<String>, Vec<Changed>, Vec<String>) {
    let (mut branch, mut files, mut untracked) = (None, Vec::new(), Vec::new());
    for e in s.split(|b| *b == 0).filter(|e| e.len() > 3) {
        let (xy, path) = e.split_at(3);
        let path = String::from_utf8_lossy(path).into_owned();
        if xy == b"## " {
            let name = path.split("...").next().unwrap_or_default();
            branch = Some(name.trim_start_matches("No commits yet on ").to_owned());
            continue;
        }
        let what = match (xy[0], xy[1]) {
            (b'?', _) => "new",
            (b'!', _) => continue,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => "conflict",
            (b'D', _) | (_, b'D') => "removed",
            (b'A', _) => "new",
            _ => "changed",
        };
        if xy[0] == b'?' {
            untracked.push(path.clone());
        }
        files.push(Changed { path, what: what.into(), digest: None, kept: None });
    }
    (branch, files, untracked)
}

/// What is not tracked, as new. A link, or what is kept from agents, is named and not shown.
fn new_files(site: &Site, all: Vec<String>) -> (String, bool) {
    let mut out = String::new();
    let mut whole = all.len() <= FILES;
    for path in all.into_iter().take(FILES) {
        if out.len() > MOST {
            return (out, false);
        }
        let Ok(place) = site.workspace.join(&path) else { continue };
        if site.keep.hides(&place) {
            continue;
        }
        let spot = fs::find(std::slice::from_ref(&site.workspace), &place);
        // Not what a link leads to: that is another file.
        let Ok(spot) = spot.map_err(drop).and_then(|s| (s.place == place).then_some(s).ok_or(()))
        else {
            continue;
        };
        match spot.read(FILE) {
            Ok(c) => match String::from_utf8(c.bytes) {
                Ok(t) if !t.contains('\0') => out.push_str(&text::diff(&path, None, Some(&t))),
                _ => {}
            },
            Err(fs::FsError::Large(..)) => whole = false,
            Err(_) => {}
        }
    }
    (out, whole)
}

/// The branch that is the repository's own: what its remote calls `HEAD`, or `main` or `master`.
async fn default_branch(git: &Git) -> Result<Option<String>, WireError> {
    let remote =
        git.run(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]).await?;
    if let Some((r, _)) = remote {
        let r = String::from_utf8_lossy(&r).trim().to_owned();
        if let Some(b) = r.strip_prefix("origin/") {
            return Ok(Some(b.to_owned()));
        }
    }
    for b in ["main", "master"] {
        let r = format!("refs/heads/{b}");
        if git.run(&["show-ref", "--verify", "--quiet", &r]).await?.is_some() {
            return Ok(Some(b.into()));
        }
    }
    Ok(None)
}

/// Whether the repository has hooks of its own, which Axiom does not run.
fn has_hooks(root: &Place) -> bool {
    let r = root.as_path();
    let own = std::fs::read_dir(r.join(".git/hooks"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| !e.file_name().to_string_lossy().ends_with(".sample"));
    let config = std::fs::read_to_string(r.join(".git/config")).unwrap_or_default();
    own || r.join(".husky").exists()
        || r.join(".pre-commit-config.yaml").exists()
        || config.to_lowercase().contains("hookspath")
}

/// What the person's `~/.gitconfig` says of them: name, address, and whether commits are signed.
/// Only its own lines: what it includes is not followed.
pub fn identity(home: &std::path::Path) -> (Option<Author>, bool) {
    let Ok(text) = std::fs::read_to_string(home.join(".gitconfig")) else { return (None, false) };
    let (mut section, mut name, mut email, mut sign) = (String::new(), None, None, false);
    for l in text.lines().take(10_000) {
        let l = l.trim();
        if l.starts_with('[') {
            section = l.trim_matches(['[', ']']).trim().to_lowercase();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim().to_lowercase(), v.trim().trim_matches('"').to_owned());
        match (section.as_str(), k.as_str()) {
            ("user", "name") => name = Some(v),
            ("user", "email") => email = Some(v),
            ("commit", "gpgsign") => sign = v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    (name.zip(email).map(|(name, email)| Author { name, email }), sign)
}

fn plain_line(s: &str, what: &str) -> Result<(), WireError> {
    if s.trim().is_empty() || s.len() > 200 || s.chars().any(char::is_control) {
        return Err(bad(format!("{what} must be a line of at most 200 bytes")));
    }
    Ok(())
}

/// A file as it is now, by the same digest as copies have: absent if there is none.
fn digest_now(root: &Place, path: &str) -> Result<Option<String>, WireError> {
    let at = crate::files::below(root, path)?;
    let spot = match fs::find(std::slice::from_ref(root), &at) {
        Ok(s) => s,
        // Its folder has gone with it.
        Err(fs::FsError::Missing(_)) => return Ok(None),
        Err(e) => return Err(bad(e.to_string())),
    };
    if spot.place != at {
        return Err(bad(format!("{path} leads elsewhere")));
    }
    match spot.read(64 * 1024 * 1024) {
        Ok(c) => Ok(Some(c.digest)),
        Err(fs::FsError::Missing(_)) => Ok(None),
        Err(e) => Err(bad(e.to_string())),
    }
}

/// What is out: a branch, if one is, and the commit, if there is one yet.
struct Out {
    branch: Option<String>,
    commit: Option<String>,
}

async fn out(git: &Git) -> Result<Out, WireError> {
    let one = |r: Option<(Vec<u8>, bool)>| {
        r.map(|(b, _)| String::from_utf8_lossy(&b).trim().to_owned()).filter(|b| !b.is_empty())
    };
    let branch = one(git.run(&["symbolic-ref", "--quiet", "--short", "HEAD"]).await?);
    let commit = one(git.run(&["rev-parse", "--quiet", "--verify", "HEAD"]).await?);
    Ok(Out { branch, commit })
}

/// The name of a branch that is to be made.
pub fn branch_name(b: &str) -> Result<(), WireError> {
    revision(b)?;
    if b == "HEAD" || b.contains(['^', '~', '{', '}', '@']) {
        return Err(bad("that is no name of a branch"));
    }
    Ok(())
}

/// Goes back to what was out before the new branch `b` was made, which has nothing of its own: only
/// what `HEAD` names changes, no file and nothing that is staged. False if it could not.
async fn undo_branch(git: &Git, was: &Out, b: &str) -> bool {
    let full = was.branch.as_ref().map(|on| format!("refs/heads/{on}"));
    let back = match (&full, &was.commit) {
        (Some(on), _) => vec!["symbolic-ref", "HEAD", on],
        (None, Some(c)) => vec!["update-ref", "--no-deref", "HEAD", c],
        (None, None) => return false,
    };
    if !git.act(&back, Writes::Git, None).await.is_ok_and(|s| s.ok) {
        return false;
    }
    // Only as long as it is where it was made.
    if let Some(c) = &was.commit {
        let new = format!("refs/heads/{b}");
        let _ = git.act(&["update-ref", "-d", &new, c], Writes::Git, None).await;
    }
    true
}

/// A person's commit (decision 0018): the files they chose, as they saw them.
#[allow(clippy::too_many_arguments)]
pub async fn commit(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    files: Vec<CopySeen>,
    message: String,
    branch: Option<String>,
    onto_default: bool,
    author: Option<Author>,
    home: Option<std::path::PathBuf>,
) -> Result<Committed, WireError> {
    if files.is_empty() || files.len() > FILES {
        return Err(bad(format!("choose between 1 and {FILES} files")));
    }
    if message.trim().is_empty() || message.len() > 64 * 1024 || message.contains('\0') {
        return Err(bad("a commit needs a message, of at most 64 KiB"));
    }
    let (theirs, signs) = home.as_deref().map(identity).unwrap_or((None, false));
    let who = author
        .or(theirs)
        .ok_or_else(|| bad("say who commits: git has no name and address for you"))?;
    plain_line(&who.name, "a name")?;
    plain_line(&who.email, "an address")?;
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    git.git_dir()?;
    let root = git.site.workspace.clone();
    // Each as it was shown, or nothing.
    let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    let (r, seen) = (root.clone(), files.clone());
    let now = tokio::task::spawn_blocking(move || {
        seen.iter().map(|f| digest_now(&r, &f.path)).collect::<Result<Vec<_>, _>>()
    })
    .await
    .map_err(|e| bad(e.to_string()))??;
    for (f, d) in files.iter().zip(&now) {
        if f.digest != *d {
            return Err(bad(format!("{} has changed since you saw it: look again", f.path)));
        }
    }
    let on = out(&git).await?;
    if let Some(b) = &branch {
        branch_name(b)?;
        let made = git.act(&["switch", "-q", "-c", b], Writes::Git, None).await?;
        if !made.ok {
            return Err(bad(format!("the branch was not made: {}", made.err)));
        }
    } else if let Some(on) = &on.branch
        && !onto_default
        && default_branch(&git).await?.as_ref() == Some(on)
    {
        return Err(bad(format!("{on} is the repository's own branch: say so, or name a new one")));
    }
    // What git does not know yet is told to it first. What is gone, and is not known any more
    // (`git rm`), needs no telling.
    let tracked: std::collections::HashSet<String> =
        tracked(&git.site).await?.into_iter().collect();
    let fresh: Vec<&str> = files
        .iter()
        .filter(|f| f.digest.is_some() && !tracked.contains(&f.path))
        .map(|f| f.path.as_str())
        .collect();
    // What fails leaves nothing behind: neither what was staged for it nor the new branch.
    let failed = async |staged: bool, words: String| {
        if staged {
            let mut args = vec!["--literal-pathspecs", "rm", "--cached", "-q", "-f", "--"];
            args.extend(fresh.iter().copied());
            let _ = git.act(&args, Writes::Git, None).await;
        }
        match &branch {
            Some(b) if !undo_branch(&git, &on, b).await => {
                bad(format!("{words}. The new branch {b} was made and is out"))
            }
            _ => bad(words),
        }
    };
    if !fresh.is_empty() {
        // Names as they are, never patterns of git's.
        let mut args = vec!["--literal-pathspecs", "add", "--"];
        args.extend(fresh.iter().copied());
        let added = git.act(&args, Writes::Git, None).await?;
        if !added.ok {
            return Err(failed(false, format!("git did not take them: {}", added.err)).await);
        }
    }
    let (n, e) = (format!("user.name={}", who.name), format!("user.email={}", who.email));
    let mut args = vec!["--literal-pathspecs", "-c", &n, "-c", &e, "commit", "--only"];
    args.extend(["--no-verify", "-q", "-F", "-", "--"]);
    args.extend(paths.iter().map(String::as_str));
    let done = git.act(&args, Writes::Git, Some(message.as_bytes())).await?;
    if !done.ok {
        // What it has to say of that is on the output that is not kept.
        let why = if done.err.is_empty() { "none of it has changed" } else { &done.err };
        return Err(failed(!fresh.is_empty(), format!("nothing was committed: {why}")).await);
    }
    let head = git.run(&["log", "-n1", "--no-color", FORMAT]).await?;
    let commit =
        head.map(|(h, _)| commits(&h)).unwrap_or_default().into_iter().next().unwrap_or_default();
    let (r, seen) = (root.clone(), files.clone());
    let after = tokio::task::spawn_blocking(move || {
        seen.iter().map(|f| digest_now(&r, &f.path).ok().flatten()).collect::<Vec<_>>()
    })
    .await
    .map_err(|e| bad(e.to_string()))?;
    let changed = files
        .iter()
        .zip(after)
        .filter(|(f, d)| f.digest != *d)
        .map(|(f, _)| f.path.clone())
        .collect();
    Ok(Committed { commit, branch, hooks: has_hooks(&root), unsigned: signs, changed })
}

/// What is sent to the model for short texts for a commit message (W-43).
pub struct ForMessage {
    /// Of the files that may be sent, cut at the limit.
    pub diff: String,
    pub whole: bool,
    pub sent: Vec<String>,
    pub left: Vec<NotSent>,
    /// The last subjects of the branch that is out, newest first.
    pub subjects: Vec<String>,
}

const KEPT: &str = "Axiom or the folder's rules keep it from agents";

/// Why a file of the folder is not sent to a model: what Axiom or the folder's rules keep from
/// agents, or what is protected (SI-11), which can hold what signs someone in. `None`: it may be.
pub fn not_sent(site: &Site, path: &str, at: &Place) -> Option<String> {
    // Of its names below the folder: what the folder is in is not the person's choice here.
    let protected = path.split(['/', '\\']).find_map(axiom_policy::paths::protected_name);
    if let Some(why) = protected {
        return Some(format!("it is protected: {why}"));
    }
    (!site.reads(at)).then(|| KEPT.to_owned())
}

/// The diff of the files a person chose, each as they saw it, and the last subjects, for a model
/// to write a commit message from. Nothing is written.
pub async fn for_message(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    files: Vec<CopySeen>,
) -> Result<ForMessage, WireError> {
    if files.is_empty() || files.len() > FILES {
        return Err(bad(format!("choose between 1 and {FILES} files")));
    }
    // A repository inside the folder is held to the folder's rules as well as to its own.
    let top = {
        let (a, w) = (agents.clone(), workspace.clone());
        let id = AgentId(format!("git_{}", session.0));
        let site = tokio::task::spawn_blocking(move || a.looking(&w, &id));
        site.await.map_err(|e| bad(e.to_string()))??
    };
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let root = git.site.workspace.clone();
    let (r, seen) = (root.clone(), files.clone());
    let now = tokio::task::spawn_blocking(move || {
        seen.iter().map(|f| digest_now(&r, &f.path)).collect::<Result<Vec<_>, _>>()
    })
    .await
    .map_err(|e| bad(e.to_string()))??;
    let (mut sent, mut left) = (Vec::new(), Vec::new());
    for (f, d) in files.iter().zip(&now) {
        if f.digest != *d {
            return Err(bad(format!("{} has changed since you saw it: look again", f.path)));
        }
        let at = crate::files::below(&root, &f.path)?;
        let kept = || (!top.reads(&at)).then(|| KEPT.to_owned());
        match not_sent(&git.site, &f.path, &at).or_else(kept) {
            Some(why) => left.push(NotSent { path: f.path.clone(), why }),
            None => sent.push(f.path.clone()),
        }
    }
    if sent.is_empty() {
        return Err(bad("none of the files you chose may be sent to a model"));
    }
    let head = git.run(&["rev-parse", "--quiet", "--verify", "HEAD"]).await?;
    let since = head
        .map(|(h, _)| String::from_utf8_lossy(&h).trim().to_owned())
        .unwrap_or_else(|| NOTHING.into());
    // Names as they are, never patterns of git's.
    let mut args = vec![
        "--literal-pathspecs",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--no-renames",
        "--ignore-submodules=all",
        "--",
    ];
    args.extend(sent.iter().map(String::as_str));
    let status_said = git.run(&args).await?.map(|(s, _)| s).unwrap_or_default();
    let (_, _, mut untracked) = status(&status_said);
    // Only what was chosen: a chosen file that has become a folder since does not bring in what is
    // in it.
    untracked.retain(|p| sent.contains(p));
    let mut args = vec![
        // Names as they are in its headers, but for what it must still write in quotes.
        "-c",
        "core.quotePath=false",
        "--literal-pathspecs",
        "diff",
        &since,
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--ignore-submodules=all",
        "--src-prefix=",
        "--dst-prefix=",
        "--",
    ];
    args.extend(sent.iter().map(String::as_str));
    let (diff, mut whole) = git.run_to(&args, crate::limits::TEXT_DIFF).await?.unwrap_or_default();
    // A path also names what is below it, as where a folder was there is a file now.
    let (diff, exact) = only(&diff, &sent);
    let mut diff = String::from_utf8_lossy(&diff).into_owned();
    whole &= exact;
    let site = git.site.clone();
    let (more, all) = tokio::task::spawn_blocking(move || new_files(&site, untracked))
        .await
        .map_err(|e| bad(e.to_string()))?;
    diff.push_str(&more);
    whole &= all;
    if diff.len() > crate::limits::TEXT_DIFF {
        let mut end = crate::limits::TEXT_DIFF;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
        whole = false;
    }
    if diff.trim().is_empty() {
        return Err(bad("nothing of what you chose has changed"));
    }
    let n = format!("-n{}", crate::limits::TEXT_SUBJECTS);
    let log = git.run(&["log", "--no-color", FORMAT, &n]).await?;
    let subjects = log
        .map(|(l, _)| commits(&l))
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            let mut s: String = c.subject.chars().filter(|c| !c.is_control()).collect();
            let mut end = s.len().min(crate::limits::TEXT_SUBJECT);
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            s.truncate(end);
            s
        })
        .collect();
    Ok(ForMessage { diff, whole, sent, left, subjects })
}

/// Of a diff without prefixes, the parts of exactly these files; and whether there was nothing else.
/// By its bytes: a name that is not UTF-8 is not taken for another that is.
fn only(diff: &[u8], files: &[String]) -> (Vec<u8>, bool) {
    let (mut out, mut keep, mut exact) = (Vec::new(), false, true);
    for line in diff.split_inclusive(|b| *b == b'\n') {
        if let Some(header) = line.strip_prefix(b"diff --git ") {
            let header = header.strip_suffix(b"\n").unwrap_or(header);
            // A name in quotes is spelled otherwise than chosen: it is not sent.
            keep = !header.starts_with(b"\"")
                && files.iter().any(|p| header == format!("{p} {p}").as_bytes());
            exact &= keep;
        }
        if keep {
            out.extend_from_slice(line);
        }
    }
    (out, exact)
}

/// The remote a branch talks to, with its address: its own, or `origin`, or the only one there is.
async fn remote_of(
    git: &Git,
    branch: Option<&str>,
) -> Result<Option<(String, Option<String>)>, WireError> {
    let named = match branch {
        Some(b) if revision(b).is_ok() => {
            let k = format!("branch.{b}.remote");
            git.run(&["config", "--get", &k])
                .await?
                .map(|(r, _)| String::from_utf8_lossy(&r).trim().to_owned())
        }
        _ => None,
    };
    let remote = match named {
        Some(r) => r,
        None => {
            let all = git.run(&["remote"]).await?.map(|(r, _)| r).unwrap_or_default();
            let all = String::from_utf8_lossy(&all).into_owned();
            let mut names = all.lines();
            match (names.next(), names.next()) {
                (Some(only), None) => only.to_owned(),
                _ => "origin".into(),
            }
        }
    };
    if revision(&remote).is_err() {
        return Ok(None);
    }
    let k = format!("remote.{remote}.url");
    let Some((url, _)) = git.run(&["config", "--get", &k]).await? else { return Ok(None) };
    Ok(Some((remote, Some(String::from_utf8_lossy(&url).trim().to_owned()))))
}

/// Keys a repository's own configuration may hold for Axiom to talk to its remote outside the
/// sandbox: names of remotes and branches, the layout, the person's name. Anything else might name
/// a program to run there (decision 0018).
fn key_may(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    let (section, rest) = k.split_once('.').unwrap_or((&k, ""));
    let last = rest.rsplit('.').next().unwrap_or(rest);
    let sub = rest.contains('.');
    match section {
        "remote" => {
            sub && matches!(last, "url" | "pushurl" | "fetch" | "push" | "tagopt" | "prune")
        }
        "branch" => sub && matches!(last, "remote" | "merge" | "rebase" | "pushremote"),
        "core" => {
            !sub && matches!(
                last,
                "repositoryformatversion"
                    | "filemode"
                    | "bare"
                    | "logallrefupdates"
                    | "ignorecase"
                    | "precomposeunicode"
                    | "symlinks"
                    | "autocrlf"
                    | "eol"
                    | "safecrlf"
                    | "sparsecheckout"
            )
        }
        "extensions" => true,
        "user" => !sub && matches!(last, "name" | "email"),
        "pull" => !sub && matches!(last, "rebase" | "ff"),
        "push" => !sub && matches!(last, "default" | "autosetupremote"),
        "fetch" => !sub && matches!(last, "prune" | "prunetags"),
        "init" => !sub && last == "defaultbranch",
        "gc" => !sub && matches!(last, "auto" | "autopacklimit" | "reflogexpire" | "pruneexpire"),
        "lfs" => sub && matches!(last, "access" | "locksverify"),
        "submodule" => sub && matches!(last, "url" | "active"),
        _ => false,
    }
}

/// The repository's own configuration, as git reads it without the person's or the system's:
/// the first key that may not be there, if there is one.
async fn config_refused(git: &Git) -> Result<Option<String>, WireError> {
    // What cannot be read is not taken for nothing: a git before 2.26 does not know `--show-scope`.
    let Some((all, whole)) = git.run(&["config", "--list", "--show-scope", "-z"]).await? else {
        return Err(bad(
            "the repository's own configuration could not be read (git 2.26 or later is needed): push or pull in a terminal",
        ));
    };
    if !whole {
        return Ok(Some("(more than can be read)".into()));
    }
    let parts: Vec<&[u8]> = all.split(|b| *b == 0).collect();
    for pair in parts.chunks(2) {
        let [scope, entry] = pair else { continue };
        let scope = String::from_utf8_lossy(scope);
        if !matches!(scope.as_ref(), "local" | "worktree") {
            continue;
        }
        let entry = String::from_utf8_lossy(entry);
        let key = entry.split('\n').next().unwrap_or_default();
        if !key_may(key) {
            return Ok(Some(key.to_owned()));
        }
        if key.to_ascii_lowercase().ends_with("url") {
            let value = entry.split_once('\n').map_or("", |v| v.1);
            if value.starts_with("ext::")
                || value.contains("::")
                || value.trim_start().starts_with('-')
            {
                return Ok(Some(key.to_owned()));
            }
        }
    }
    Ok(None)
}

/// What git that talks to a remote is started with.
pub struct Outside {
    pub env: Env,
    /// Remotes that are folders of this computer are talked to. Only tests say so.
    pub file: bool,
}

/// Whether git would talk to it over https or ssh, as git itself tells an address from a folder.
fn far(url: &str) -> bool {
    let host = |h: &str| !h.is_empty() && !h.starts_with('-') && !h.contains(char::is_whitespace);
    if url.contains("::") || url.chars().any(char::is_control) {
        return false;
    }
    for s in ["https://", "ssh://"] {
        if let Some(rest) = url.strip_prefix(s) {
            return host(rest.split('/').next().unwrap_or_default());
        }
    }
    // `[user@]host:path`: a colon before any slash. A letter alone would be a drive.
    match url.split_once(':') {
        Some((h, path)) if !h.contains(['/', '\\']) && !path.starts_with("//") => {
            let name = h.rsplit('@').next().unwrap_or_default();
            host(h) && host(name) && name.len() > 1
        }
        _ => false,
    }
}

impl Git {
    /// Runs git outside the sandbox as the person's own act, to talk to a remote with their own
    /// credentials (decision 0018): no hooks, no programs of the repository's, asks nobody.
    async fn outside(&self, args: &[&str], out: Outside) -> Result<Said, WireError> {
        // Said of each, so that the person's own configuration does not let in another either. A
        // folder as a remote would have git run that repository's own hooks here (SI-6).
        let file =
            if out.file { "protocol.file.allow=always" } else { "protocol.file.allow=never" };
        let first = [
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.git.allow=never",
            "-c",
            "protocol.http.allow=never",
            "-c",
            file,
            "-c",
            "submodule.recurse=false",
            "-c",
            "core.askPass=",
        ];
        let job = Job {
            program: self.program.clone(),
            args: first.iter().chain(args).map(|a| (*a).to_owned()).collect(),
            cwd: self.site.workspace.clone(),
            env: out.env,
            stdin: false,
            contain: Contain::None(axiom_policy::Unsandboxed::persons(
                axiom_policy::PersonsOwn::Remote,
            )),
        };
        let mut p = spawn(job).map_err(|e| bad(format!("git cannot be run: {e}")))?;
        let (Some(mut out), Some(err)) = (p.stdout.take(), p.stderr.take()) else {
            return Err(bad("git cannot be run"));
        };
        let mut words = Vec::new();
        let mut err = err.take(16 * 1024);
        let read = async {
            let mut sink = [0; 4096];
            let quiet = async { while out.read(&mut sink).await.is_ok_and(|n| n > 0) {} };
            let _ = tokio::join!(quiet, err.read_to_end(&mut words));
        };
        if tokio::time::timeout(Duration::from_secs(300), read).await.is_err() {
            p.kill();
        }
        let ended = p.wait().await.map_err(|e| bad(e.to_string()))?;
        // Where a sandbox can only say afterwards that a protected name was made (Linux), that it
        // was is a failure, and its person is told what.
        if let Some(m) = ended.made.first() {
            return Ok(Said {
                ok: false,
                err: format!(
                    "git made {}, which other programs take orders from: look at it first",
                    m.display()
                ),
            });
        }
        Ok(Said { ok: ended.code == Some(0), err: text::plain(&words).trim().to_owned() })
    }
}

/// Where a push or a pull goes: the remote, its address, the branch that is out and the one it
/// is sent to or taken from. Refused if the repository's configuration holds what may run.
async fn talking(git: &Git, file: bool) -> Result<(String, String, String, String), WireError> {
    let on = out(git).await?.branch;
    let on = on.filter(|b| revision(b).is_ok()).ok_or_else(|| bad("no branch is out"))?;
    let (remote, url) = remote_for(git, Some(&on), file).await?;
    let to = sent_to(git, &on).await?;
    Ok((remote, url, on, to))
}

/// The remote that is talked to, with its address. Refused if the repository's configuration holds
/// what may run, or an address that is not far away.
async fn remote_for(
    git: &Git,
    on: Option<&str>,
    file: bool,
) -> Result<(String, String), WireError> {
    if let Some(k) = config_refused(git).await? {
        return Err(bad(format!(
            "the repository's own configuration says {k}, which Axiom does not run with your credentials: push or pull in a terminal"
        )));
    }
    let (remote, url) =
        remote_of(git, on).await?.ok_or_else(|| bad("the repository has no remote"))?;
    let url = url.unwrap_or_default();
    if !file {
        for k in ["url", "pushurl"] {
            let k = format!("remote.{remote}.{k}");
            let Some((all, _)) = git.run(&["config", "--get-all", "-z", &k]).await? else {
                continue;
            };
            for u in all.split(|b| *b == 0).filter(|u| !u.is_empty()) {
                let u = String::from_utf8_lossy(u);
                if !far(&u) {
                    return Err(bad(format!(
                        "{remote} is at {u}, and Axiom talks to a remote over https or ssh only: push or pull in a terminal"
                    )));
                }
            }
        }
    }
    Ok((remote, url))
}

/// What a person's push or pull is told to do, for the record before it is done.
pub async fn remote_words(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    out: &Outside,
) -> Result<String, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let (remote, url, on, to) = talking(&git, out.file).await?;
    Ok(format!("{on} to {to} of {remote} ({url})"))
}

/// The branch that is out, and how it stands at its remote.
pub struct Sent {
    pub on: String,
    /// The branch of the remote's it is sent to.
    pub to: String,
    pub remote: String,
    pub url: String,
    /// So many of its commits are not there, as far as is known here; none if it is not there.
    pub ahead: Option<u32>,
}

/// Nothing is asked of the remote for it.
pub async fn sent(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
) -> Result<Sent, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let on = out(&git).await?.branch;
    let on = on.filter(|b| revision(b).is_ok()).ok_or_else(|| bad("no branch is out"))?;
    let (remote, url) =
        remote_of(&git, Some(&on)).await?.ok_or_else(|| bad("the repository has no remote"))?;
    let to = sent_to(&git, &on).await?;
    let (_, ahead, _) = upstream(&git, Some(&on), Some(&remote)).await?;
    Ok(Sent { on, to, remote, url: url.unwrap_or_default(), ahead })
}

/// Sends the branch that is out, as a fast-forward only.
pub async fn push(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    out: Outside,
) -> Result<String, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let (remote, _, on, to) = talking(&git, out.file).await?;
    let spec = format!("refs/heads/{on}:refs/heads/{to}");
    let said = git
        .outside(&["push", "--no-recurse-submodules", "--porcelain", "--", &remote, &spec], out)
        .await?;
    if !said.ok {
        return Err(bad(format!("it was not pushed: {}", said.err)));
    }
    Ok(format!("{on} is on {remote} as {to}"))
}

/// Refused if what is out and `to` differ in a protected name: the sandbox would stop git half done.
/// What cannot be compared is refused too.
async fn leaves_protected(git: &Git, to: &str, act: &str) -> Result<(), WireError> {
    let from = out(git).await?.commit.unwrap_or_else(|| NOTHING.into());
    let args = ["diff", "--name-only", "-z", "--no-renames", "--end-of-options", &from, to, "--"];
    let names = match git.run_to(&args, TRACKED).await? {
        Some((names, true)) => names,
        _ => return Err(bad(format!("git did not say what would change: {act} in a terminal"))),
    };
    for n in names.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let n = String::from_utf8_lossy(n);
        if n.split('/').any(|c| axiom_policy::paths::protected_name(c).is_some()) {
            return Err(bad(format!(
                "it would change {n}, which Axiom does not write: {act} in a terminal"
            )));
        }
    }
    Ok(())
}

/// Which remote a person's fetch asks, for the record before it is done.
pub async fn fetch_words(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    out: &Outside,
) -> Result<String, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let on = self::out(&git).await?.branch;
    let (remote, url) = remote_for(&git, on.as_deref(), out.file).await?;
    Ok(format!("{remote} ({url})"))
}

/// Asks the remote of the branch that is out what it has. Only what is known of its branches changes.
pub async fn fetch(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    out: Outside,
) -> Result<String, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let on = self::out(&git).await?.branch;
    let (remote, _) = remote_for(&git, on.as_deref(), out.file).await?;
    let spec = format!("+refs/heads/*:refs/remotes/{remote}/*");
    let said = git
        .outside(&["fetch", "--no-recurse-submodules", "--no-tags", "--", &remote, &spec], out)
        .await?;
    if !said.ok {
        return Err(bad(format!("nothing was fetched: {}", said.err)));
    }
    Ok(format!("{remote} was asked, and what it has is known"))
}

/// Which branch a person wants out.
pub struct Switch {
    pub branch: String,
    /// It is a new one.
    pub create: bool,
    /// Of a new one: from what. From what is out otherwise.
    pub from: Option<String>,
}

impl Switch {
    /// Its names are names: never what git would take for an option.
    pub fn check(&self) -> Result<(), WireError> {
        if self.create {
            branch_name(&self.branch)?;
            return self.from.as_deref().map(revision).transpose().map(drop);
        }
        let b = &self.branch;
        // It must be there already, by exactly this name, which can hold more than one made here.
        if b.is_empty() || b.len() > 200 || b.starts_with('-') || b.chars().any(char::is_control) {
            return Err(bad("that is no name of a branch"));
        }
        if self.from.is_some() {
            return Err(bad("only a new branch is made from something"));
        }
        Ok(())
    }
}

/// Has another branch out (decision 0018): never with force, and never over what is not committed.
pub async fn switch(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    to: Switch,
) -> Result<Switched, WireError> {
    to.check()?;
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let there = async |r: &str| {
        Ok::<_, WireError>(git.run(&["show-ref", "--verify", "--quiet", r]).await?.is_some())
    };
    let b = to.branch.as_str();
    let Switch { create, from, .. } = &to;
    // What is made, from what; and what is said of it.
    let (name, new, said) = if *create {
        if there(&format!("refs/heads/{b}")).await? {
            return Err(bad(format!("there is a branch {b} already")));
        }
        let from = from.as_deref();
        let said = from.map_or_else(|| "what was out".to_owned(), str::to_owned);
        (b.to_owned(), Some(from.unwrap_or("HEAD").to_owned()), format!("{b} is new, from {said}"))
    } else if there(&format!("refs/heads/{b}")).await? {
        (b.to_owned(), None, format!("{b} is out"))
    } else if there(&format!("refs/remotes/{b}")).await? {
        let remotes = git.run(&["remote"]).await?.map(|(r, _)| r).unwrap_or_default();
        let remotes = String::from_utf8_lossy(&remotes).into_owned();
        let own = remotes
            .lines()
            .filter_map(|r| b.strip_prefix(r)?.strip_prefix('/'))
            .min_by_key(|n| n.len())
            .filter(|n| !n.is_empty() && !n.starts_with('-') && *n != "HEAD")
            .ok_or_else(|| bad(format!("{b} is of no remote that is here")))?
            .to_owned();
        if there(&format!("refs/heads/{own}")).await? {
            let said = format!("{own} was here already, and is out");
            (own, None, said)
        } else {
            let said = format!("{own} is new, from {b}");
            (own, Some(format!("refs/remotes/{b}")), said)
        }
    } else {
        return Err(bad(format!("there is no branch {b}")));
    };
    let target = new.clone().unwrap_or_else(|| format!("refs/heads/{name}"));
    let commit = format!("{target}^{{commit}}");
    // A repository without a commit has nothing to differ from.
    let known = ["rev-parse", "--quiet", "--verify", "--end-of-options", &commit];
    match git.run(&known).await? {
        Some(_) => leaves_protected(&git, &target, "switch").await?,
        None if new.as_deref() == Some("HEAD") => {}
        None => return Err(bad(format!("{target} is not known to this repository"))),
    }
    // Nothing of `.git/config` can be written here, so what it follows is not: see `upstream`.
    let mut args = vec!["switch", "--no-guess", "-q"];
    match &new {
        Some(from) if from == "HEAD" => args.extend(["--no-track", "-c", &name]),
        Some(from) => args.extend(["--no-track", "-c", &name, from]),
        None => args.extend(["--", &name]),
    }
    let done = git.act(&args, Writes::Folder, None).await?;
    if !done.ok {
        return Err(bad(match lost(&done.err) {
            Some(files) => format!(
                "what is not committed in {files} would be lost: commit it first, on a new branch if it does not belong here"
            ),
            None => format!("{name} is not out: {}", done.err),
        }));
    }
    Ok(Switched { branch: name, said })
}

/// The files git names when it will not write over what is not committed.
fn lost(err: &str) -> Option<String> {
    if !err.contains("would be overwritten") && !err.contains("would be removed") {
        return None;
    }
    let all: Vec<&str> = err.lines().filter_map(|l| l.strip_prefix('\t')).collect();
    let more = if all.len() > 5 { format!(" and {} more", all.len() - 5) } else { String::new() };
    let named: Vec<&str> = all.iter().take(5).copied().collect();
    (!named.is_empty()).then(|| named.join(", ") + &more)
}

/// Asks the remote for the branch that is followed. Nothing of the folder changes yet.
pub async fn ask_for(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
    out: Outside,
) -> Result<(), WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let (remote, _, _, to) = talking(&git, out.file).await?;
    let spec = format!("refs/heads/{to}:refs/remotes/{remote}/{to}");
    let said = git
        .outside(&["fetch", "--no-recurse-submodules", "--no-tags", "--", &remote, &spec], out)
        .await?;
    if !said.ok {
        return Err(bad(format!("nothing was fetched: {}", said.err)));
    }
    Ok(())
}

/// Goes on to what [`ask_for`] brought, as a fast-forward only. What would change a protected name is
/// refused before anything changes.
pub async fn pull(
    agents: &std::sync::Arc<Agents>,
    session: &SessionId,
    workspace: String,
    repository: Option<String>,
) -> Result<String, WireError> {
    let Some(git) = looking_at(agents, session, workspace, repository).await? else {
        return Err(bad("the folder is not a git repository"));
    };
    let on = out(&git).await?.branch.ok_or_else(|| bad("no branch is out"))?;
    let (remote, _) =
        remote_of(&git, Some(&on)).await?.ok_or_else(|| bad("the repository has no remote"))?;
    let to = sent_to(&git, &on).await?;
    let theirs = format!("refs/remotes/{remote}/{to}");
    leaves_protected(&git, &theirs, "pull").await?;
    let merged =
        git.act(&["merge", "--ff-only", "--no-edit", "-q", &theirs], Writes::Folder, None).await?;
    if !merged.ok {
        return Err(bad(format!("it is not a fast-forward, or it did not apply: {}", merged.err)));
    }
    Ok(format!("{on} is where {remote}'s {to} is"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git before 2.26 knows no `--show-scope`. That is no leave to run what a repository says.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_configuration_that_cannot_be_read_refuses() {
        use axiom_policy::{Access, Keep, Policy, Reach};
        let d = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).expect("a folder");
        let root = std::fs::canonicalize(d.path()).expect("a folder");
        let place = |p: &std::path::Path| Place::new(p).expect("a place");
        let (work, scratch) = (root.join("w"), root.join("s"));
        for d in [&work, &scratch] {
            std::fs::create_dir(d).expect("made");
        }
        let old = work.join("git");
        let script = "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = --show-scope ] && { echo \"error: unknown option\" >&2; exit 129; }; done\necho ok\n";
        std::fs::write(&old, script).expect("written");
        std::fs::set_permissions(&old, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("runs");
        let home = place(&root.join("home"));
        let (path, system) = axiom_tools::system(&home);
        let caps =
            Caps { read: Reach::of([place(&work), place(&scratch)]), run: true, ..Caps::default() };
        let site = Site {
            workspace: place(&work),
            caps,
            keep: Keep::new(home, vec![]),
            access: Access::Read,
            policy: Policy::default(),
            system,
            scratch: place(&scratch),
            path,
            chain: vec![],
        };
        let git = Git { program: place(&old), site };
        assert!(git.run(&["status"]).await.expect("it runs").is_some(), "the stand-in runs");
        let e = config_refused(&git).await.expect_err("not known is not nothing");
        assert!(e.message.contains("could not be read"), "{e:?}");
        assert!(talking(&git, false).await.is_err());
    }

    /// Only the parts of exactly the chosen files, by the names git writes without quotes.
    #[test]
    fn only_what_was_chosen_of_a_diff() {
        let part = |h: &str| format!("diff --git {h}\n--- a\n+++ b\n+{h}\n").into_bytes();
        let diff = [part("x x"), part("x/in x/in"), part(r#""q\"x" "q\"x""#), part("é é")].concat();
        let chosen = |all: &[&str]| all.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        assert_eq!(only(&diff, &chosen(&["x", "é"])), ([part("x x"), part("é é")].concat(), false));
        // What git spells in quotes is never taken for what was chosen, however that is spelled.
        let (kept, exact) = only(&diff, &chosen(&[r#""q\"x""#, "q\"x"]));
        assert_eq!((kept.as_slice(), exact), (&b""[..], false));
        assert_eq!(only(&part("é é"), &chosen(&["é"])), (part("é é"), true));
        // A byte that is no UTF-8 is not the character that stands for it when it is read.
        let odd = b"diff --git a\xff a\xff\n+secret\n".to_vec();
        assert_eq!(only(&odd, &chosen(&["a\u{fffd}"])), (Vec::new(), false));
    }

    #[test]
    fn what_git_will_not_write_over() {
        let e = "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt\n\tb c\nPlease commit your changes or stash them before you switch branches.\nAborting";
        assert_eq!(lost(e).as_deref(), Some("a.txt, b c"));
        assert_eq!(lost("fatal: a.txt"), None);
    }

    #[test]
    fn a_line_of_a_branch() {
        let l = "refs/heads/a/b\u{1f}*\u{1f}refs/remotes/origin/a/b\u{1f}17\u{1f}";
        let b = branch(l, "refs/heads", false).expect("one");
        assert_eq!((b.name.as_str(), b.upstream.as_deref()), ("a/b", Some("origin/a/b")));
        assert!(b.current && !b.remote && b.at == 17);
        let head = "refs/remotes/origin/HEAD\u{1f} \u{1f}\u{1f}17\u{1f}refs/remotes/origin/main";
        assert_eq!(branch(head, "refs/remotes", true), None);
    }

    #[test]
    fn a_status_is_read() {
        let s = b"## main...origin/main [ahead 1]\0 M a.txt\0A  new.rs\0D  gone\0?? un tracked\0UU both\0!! ignored\0";
        let (branch, files, untracked) = status(s);
        assert_eq!(branch.as_deref(), Some("main"));
        let all: Vec<(&str, &str)> =
            files.iter().map(|f| (f.path.as_str(), f.what.as_str())).collect();
        assert_eq!(
            all,
            [
                ("a.txt", "changed"),
                ("new.rs", "new"),
                ("gone", "removed"),
                ("un tracked", "new"),
                ("both", "conflict")
            ]
        );
        assert_eq!(untracked, ["un tracked"]);
        assert_eq!(status(b"## No commits yet on trunk\0").0.as_deref(), Some("trunk"));
        assert_eq!(status(b"").1, []);
    }

    #[test]
    fn a_revision_is_never_an_option() {
        for ok in ["main", "origin/main", "HEAD~2", "v1.2", "a@{u}", "c0ffee"] {
            assert!(revision(ok).is_ok(), "{ok}");
        }
        for no in ["-p", "--output=x", "a..b", "a b", "", "x;y", "$(x)", &"a".repeat(201)] {
            assert!(revision(no).is_err(), "{no}");
        }
    }

    #[test]
    fn a_remote_is_far_away_or_not_talked_to() {
        for ok in [
            "https://example.com/a.git",
            "https://me@example.com:8443/a",
            "ssh://git@example.com:22/a.git",
            "git@example.com:a/b.git",
            "example.com:/srv/a.git",
        ] {
            assert!(far(ok), "{ok}");
        }
        for no in [
            "",
            "./evil.git",
            "../evil.git",
            "/srv/a.git",
            "evil.git",
            "./a:b",
            "a/b:c",
            "C:\\a",
            "C:/a",
            "file:///srv/a.git",
            "http://example.com/a",
            "git://example.com/a",
            "HTTPS://example.com/a",
            "https:///a",
            "ssh://-oProxyCommand=x/a",
            "-oProxyCommand=x:a",
            "me@-oProxyCommand=x:a",
            "ext::sh -c x",
            "https://a\n/b",
        ] {
            assert!(!far(no), "{no}");
        }
    }

    #[test]
    fn what_a_repository_may_configure_for_a_push() {
        for ok in [
            "remote.origin.url",
            "remote.a.b.fetch",
            "branch.main.merge",
            "core.bare",
            "user.email",
            "extensions.objectformat",
            "Remote.Origin.URL",
        ] {
            assert!(key_may(ok), "{ok}");
        }
        for no in [
            "core.sshcommand",
            "core.gitproxy",
            "credential.helper",
            "credential.https://x.helper",
            "remote.origin.uploadpack",
            "remote.origin.receivepack",
            "remote.origin.proxy",
            "url.https://x.insteadof",
            "include.path",
            "includeif.gitdir:/x.path",
            "http.proxy",
            "core.hookspath",
            "core.fsmonitor",
            "filter.lfs.clean",
            "remote.url",
            "alias.x",
            "submodule.x.update",
        ] {
            assert!(!key_may(no), "{no}");
        }
    }
}
