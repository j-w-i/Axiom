//! Claude Code, by its streamed JSON (`-p` with `stream-json` in and out).
//!
//! Its documentation describes the messages, the flags and that a client may drive the control
//! protocol directly; the shape of three control requests (`initialize`, `interrupt`,
//! `can_use_tool`) is from the source of the vendor's own published SDK, as research notes have it.
//! **How a program other than that SDK becomes the one that is asked is not documented**: the flag
//! for it is documented for an MCP tool only. So asking is off unless the caller turns it on
//! ([`Prompts::Stdio`]), and without it there is no `Ask`.
//!
//! Left out: plan mode and its hand-over to another mode, remembered permissions (they would be
//! written into the workspace), hooks, SDK servers, rewinding, and what replaces an earlier message
//! (`supersedes`).
//!
//! What it wants to know (`AskUserQuestion`) comes the way its other questions do and is answered
//! with its own input and the `answers` beside it: code.claude.com/docs/en/agent-sdk/user-input, read
//! 2026-12-22. Where nobody can be asked (`--permission-prompts none`), and in `dontAsk`, it is
//! refused without a word to the client (agent-sdk/permissions, the same day), so there it is taken
//! away. Axiom's own tool `ask` is there in every mode.

use std::collections::{BTreeMap, BTreeSet};

use axiom_policy::{Access, audit::Containment};
use axiom_proto::{
    Ask, AskOption, Cost, Covers, ModelTotal, Outcome, Provenance, Usage, WindowKind, limits,
    questions,
};
use serde_json::{Value, json};

use crate::{
    Start, Trust,
    event::*,
    talk::{Keep, Out, Talk, Word, has, id, list, loose, owned, text},
    tasks::Tasks,
    vars::only,
};

/// Who answers when Claude Code asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Prompts {
    /// Nobody: what would need an answer is refused by Claude Code itself (`--permission-prompts
    /// none`, documented).
    #[default]
    Refused,
    /// A person, through Axiom: `--permission-prompt-tool stdio`, which the vendor's published SDK
    /// passes and the documentation does not describe.
    Stdio,
}

pub(crate) const PROTOCOL: &str = "claude stream-json";

/// Its tool for what it wants to know from its person.
const WONDERS: &str = "AskUserQuestion";

/// What it is told beside its flags. `contained`: commands run in its own sandbox or not at all; what
/// runs there is not asked about.
fn settings(contained: bool, s: &Start) -> Result<Option<String>, Error> {
    let mut all = serde_json::Map::new();
    if contained {
        let sandbox =
            json!({"enabled": true, "failIfUnavailable": true, "allowUnsandboxedCommands": false});
        all.insert("sandbox".into(), sandbox);
    }
    match s.speed.as_deref() {
        None => {}
        Some("fast") => {
            all.insert("fastMode".into(), json!(true));
        }
        Some(other) => return Err(Error::BadValue("a speed", other.to_owned())),
    }
    Ok((!all.is_empty()).then(|| Value::Object(all).to_string()))
}

/// Its modes by the names its answers use.
fn mode(a: Access) -> &'static str {
    match a {
        Access::Read => "dontAsk",
        Access::Ask => "default",
        Access::Work => "acceptEdits",
    }
}

pub(crate) fn launch(p: Prompts, s: &Start) -> Result<Launch, Error> {
    if s.access == Access::Ask && p == Prompts::Refused {
        return Err(Error::NoMode(s.access));
    }
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-mode",
        mode(s.access),
    ]
    .map(String::from)
    .into();
    let mut add = |all: &[&str]| args.extend(all.iter().map(|a| (*a).to_owned()));
    match p {
        Prompts::Refused => add(&["--permission-prompts", "none"]),
        Prompts::Stdio => add(&["--permission-prompt-tool", "stdio"]),
    }
    let mut containment = Containment::None;
    match s.access {
        // Nothing that changes anything: no commands, no edits, no servers but Axiom's. Telling
        // another agent asks a person first (SI-23), and the browser reaches only what the agent
        // itself serves, which one that only looks has not started.
        Access::Read => {
            add(&["--tools", "Read,Glob,Grep", "--disallowedTools", WONDERS]);
            add(&["--strict-mcp-config"]);
        }
        Access::Ask => {}
        Access::Work => containment = Containment::Harness,
    }
    if s.access != Access::Read && p == Prompts::Refused {
        add(&["--disallowedTools", WONDERS]);
    }
    if let Some(all) = settings(s.access == Access::Work, s)? {
        add(&["--settings", &all]);
    }
    // In every mode: an agent that cannot reach the others cannot be one of several.
    if let Some(t) = &s.tools {
        let server = json!({"mcpServers": {t.name.as_str():
            {"type": "stdio", "command": t.command.as_str(), "args": t.args}}});
        add(&["--mcp-config", &server.to_string()]);
        let allowed: Vec<String> =
            t.tools.iter().map(|n| format!("mcp__{}__{n}", t.name)).collect();
        add(&["--allowedTools", &allowed.join(",")]);
    }
    if s.trust == Trust::Withheld {
        // It shows no trust dialog in this mode, and runs what a project's settings and `.mcp.json`
        // name. So it reads neither.
        add(&["--setting-sources", "user"]);
    }
    chosen(&mut args, s)?;
    Ok(Launch { args, containment })
}

/// code.claude.com/docs/en/cli-reference, read 2026-11-26: none of these changes what it may do.
pub(crate) fn passes(extra: &[String]) -> Result<(), Error> {
    let flags = ["--fallback-model", "--max-turns", "--max-budget-usd", "--betas"];
    only(extra, &flags, |_, _| true).map_err(Error::NotPassed)
}

/// What a person chose, and the session to go on with.
fn chosen(args: &mut Vec<String>, s: &Start) -> Result<(), Error> {
    let mut add = |all: &[&str]| args.extend(all.iter().map(|a| (*a).to_owned()));
    if let Some(m) = &s.model {
        add(&["--model", m]);
    }
    if let Some(e) = &s.effort {
        add(&["--effort", e]);
    }
    match &s.resume {
        Some(r) => add(&["--resume", r]),
        None => {
            let fresh = uuid().map_err(|e| Error::BadValue("a session", e))?;
            add(&["--session-id", &fresh]);
        }
    }
    Ok(())
}

pub(crate) fn caps(p: Prompts) -> Caps {
    let mut access = vec![Access::Read, Access::Work];
    if p == Prompts::Stdio {
        access.insert(1, Access::Ask);
    }
    Caps {
        resume: true,
        steer: Steer::Yes,
        interrupt: true,
        approvals: p == Prompts::Stdio,
        usage: true,
        quota: true,
        plan: true,
        access,
        models: Names::Any,
        efforts: Names::Any,
    }
}

/// Of what `--version` says: its first word, if it is one.
pub(crate) fn version(s: &str) -> Option<String> {
    let w = s.split_whitespace().next()?;
    let parts: Vec<&str> = w.split('.').collect();
    let number = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    (parts.len() == 3 && w.len() <= 32 && parts.iter().all(number)).then(|| w.to_owned())
}

/// A random one, version 4.
fn uuid() -> Result<String, String> {
    let mut b = [0u8; 16];
    axiom_proto::random(&mut b)?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok([&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-"))
}

#[derive(Debug)]
enum Want {
    Initialize,
    Other,
}

#[derive(Debug)]
struct Asked {
    request: String,
    /// Given back unchanged when it is allowed.
    input: Value,
}

/// What it wants to know, as it asked.
#[derive(Debug)]
struct Wonder {
    request: String,
    /// Given back unchanged with the answers.
    questions: Value,
    asks: Vec<Ask>,
}

#[derive(Debug)]
pub(crate) struct Claude {
    prompts: Prompts,
    mode: &'static str,
    model: Option<String>,
    session: String,
    caps: Caps,
    ready: bool,
    made: u64,
    wants: BTreeMap<String, Want>,
    asks: BTreeMap<String, Asked>,
    wonders: BTreeMap<String, Wonder>,
    busy: bool,
    /// Prompts whose result has not come, by the id they were sent with.
    unanswered: BTreeSet<String>,
    interrupted: bool,
    cancels_queued: bool,
    /// The message that is being streamed.
    streaming: Option<String>,
    /// How many of a message's blocks have come whole: they come in order, several messages with the
    /// same id.
    blocks: BTreeMap<String, u64>,
    error: Option<String>,
    tasks: Tasks,
    /// The windows of its plan that let nothing through when they were last told of: name and reset,
    /// by id.
    rejected: BTreeMap<String, (String, Option<u64>)>,
    /// Tokens in the context at its last answer, and the model that gave it.
    filled: Option<(u64, String)>,
    /// How large each model's context is: told with a turn's result.
    contexts: BTreeMap<String, u64>,
    /// What was told of the context last.
    told: Option<Filled>,
}

const MESSAGES: usize = 64;

impl Claude {
    pub(crate) fn new(prompts: Prompts, s: Start, l: &Launch) -> Self {
        let made = l.args.iter().position(|a| a == "--session-id");
        let made = made.and_then(|i| l.args.get(i + 1)).cloned();
        Self {
            prompts,
            mode: mode(s.access),
            model: s.model,
            session: s.resume.or(made).unwrap_or_default(),
            caps: caps(prompts),
            ready: false,
            made: 0,
            wants: BTreeMap::new(),
            asks: BTreeMap::new(),
            wonders: BTreeMap::new(),
            busy: false,
            unanswered: BTreeSet::new(),
            interrupted: false,
            cancels_queued: false,
            streaming: None,
            blocks: BTreeMap::new(),
            error: None,
            tasks: Tasks::default(),
            rejected: BTreeMap::new(),
            filled: None,
            contexts: BTreeMap::new(),
            told: None,
        }
    }

    fn control(&mut self, request: Value, want: Want, o: &mut Out) {
        self.made += 1;
        let id = format!("axiom-{}", self.made);
        o.send.push(json!({"type": "control_request", "request_id": id, "request": request}));
        if self.wants.len() >= 64 {
            return o.end(Why::Deaf, "it does not answer what it is asked");
        }
        self.wants.insert(id, want);
    }
}

impl Talk for Claude {
    fn open(&mut self, o: &mut Out) {
        self.control(json!({"subtype": "initialize", "hooks": null}), Want::Initialize, o);
    }

    fn heard(&mut self, v: Value, o: &mut Out) {
        match text(&v, "/type") {
            Some("control_response") => self.replied(&v, o),
            Some("control_request") => self.asked(&v, o),
            Some("control_cancel_request") => {
                let r = text(&v, "/request_id");
                let id = self.asks.iter().find(|a| Some(a.1.request.as_str()) == r);
                if let Some(id) = id.map(|a| a.0.clone()) {
                    self.asks.remove(&id);
                    o.event(Event::AskClosed { id, how: Settled::Withdrawn });
                }
                let id = self.wonders.iter().find(|a| Some(a.1.request.as_str()) == r);
                if let Some(id) = id.map(|a| a.0.clone()) {
                    self.wonders.remove(&id);
                    o.event(Event::WonderClosed { id, how: Settled::Withdrawn });
                }
            }
            Some("system") => self.system(&v, o),
            Some("stream_event") => self.streamed(&v, o),
            Some("assistant") => self.assistant(&v, o),
            Some("user") => self.results(&v, o),
            Some("result") => self.result(&v, o),
            Some("rate_limit_event") => self.limit(&v, o),
            Some("tool_progress" | "tool_use_summary" | "keep_alive" | "auth_status") => {}
            Some(t) => o.unknown(t, &v),
            None => o.bad = true,
        }
    }

    fn prompt(&mut self, text: &str, by: By, o: &mut Out) -> Result<Took, Refused> {
        if !self.ready {
            return Err(Refused::NotReady);
        }
        let mut m = json!({
            "type": "user",
            "session_id": self.session,
            "parent_tool_use_id": null,
            "message": {"role": "user", "content": text},
            // Delivered as it is: no files are pulled in, no command of its own is run.
            "client_composed": true,
        });
        match by {
            By::Person => m["origin"] = json!({"kind": "human"}),
            By::Agent => m["isSynthetic"] = json!(true),
        }
        let took = if self.busy { Took::Steered } else { Took::Began };
        if self.busy {
            m["priority"] = json!("next");
        } else {
            (self.busy, self.error) = (true, None);
            o.event(Event::Began { by_agent: false });
        }
        // Without an id it is one that its result does not name.
        if let Ok(id) = uuid()
            && self.unanswered.len() < 64
        {
            m["uuid"] = json!(id);
            self.unanswered.insert(id);
        }
        o.send.push(m);
        Ok(took)
    }

    fn answer(&mut self, id: &str, a: &Answer, o: &mut Out) -> Result<(), Refused> {
        if !self.asks.contains_key(id) {
            return Err(Refused::NotAsked);
        }
        let allow = match a {
            Answer::Choose(c) if c == "allow" => true,
            Answer::Choose(c) if c == "deny" => false,
            Answer::Choose(_) => return Err(Refused::NoSuchOption),
            Answer::Refuse => false,
        };
        let Some(q) = self.asks.remove(id) else { return Err(Refused::NotAsked) };
        let answer = match allow {
            true => json!({"behavior": "allow", "updatedInput": q.input}),
            false => json!({"behavior": "deny", "message": "This was not allowed."}),
        };
        respond(&q.request, json!({"subtype": "success", "response": answer}), o);
        Ok(())
    }

    fn reply(&mut self, id: &str, r: &Reply, o: &mut Out) -> Result<(), Refused> {
        let q = self.wonders.remove(id).ok_or(Refused::NotAsked)?;
        let deny = |why: &str| json!({"behavior": "deny", "message": why});
        let answer = match r {
            Reply::Said(picks) => {
                let mut answers = serde_json::Map::new();
                for a in &q.asks {
                    let Some(p) = picks.iter().find(|p| p.id == a.id) else { continue };
                    let mut said = questions::labels(a, p);
                    let said = match (a.many, said.pop()) {
                        (false, Some(one)) => json!(one),
                        (_, last) => json!(said.into_iter().chain(last).collect::<Vec<_>>()),
                    };
                    answers.insert(a.text.clone(), said);
                }
                let input = json!({"questions": q.questions, "answers": answers});
                json!({"behavior": "allow", "updatedInput": input})
            }
            Reply::Dismissed => deny(UNANSWERED),
            Reply::Refused(why) => deny(&format!("It was not asked: {why}.")),
        };
        respond(&q.request, json!({"subtype": "success", "response": answer}), o);
        Ok(())
    }

    fn interrupt(&mut self, o: &mut Out) -> bool {
        self.interrupted = true;
        let mut r = json!({"subtype": "interrupt"});
        if self.cancels_queued {
            r["cancel_queued"] = json!(true);
        }
        self.control(r, Want::Other, o);
        true
    }

    /// The end of its input is the end of the session.
    fn close(&mut self, _: &mut Out) {}
}

fn respond(request: &str, mut response: Value, o: &mut Out) {
    response["request_id"] = json!(request);
    o.send.push(json!({"type": "control_response", "response": response}));
}

impl Claude {
    fn replied(&mut self, v: &Value, o: &mut Out) {
        let Some(want) = text(v, "/response/request_id").and_then(|r| self.wants.remove(r)) else {
            return o.unknown("a reply to nothing", v);
        };
        match (want, text(v, "/response/subtype")) {
            (Want::Initialize, Some("success")) => {
                self.models(v);
                self.ready = true;
                o.event(Event::Ready(Box::new(Ready {
                    session: self.session.clone(),
                    protocol: PROTOCOL.into(),
                    version: owned(v, "/response/response/claude_code_version"),
                    model: self.model.clone(),
                    caps: self.caps.clone(),
                })));
            }
            (Want::Initialize, _) => {
                let words = text(v, "/response/error").unwrap_or("it did not say why");
                o.end(Why::Refused, format!("it would not begin: {words}"));
            }
            (Want::Other, _) => {}
        }
    }

    fn models(&mut self, v: &Value) {
        let mut all = vec![];
        let mut every: Vec<Name> = vec![];
        // It does not say which effort it begins with; its page does.
        for m in list(v, "/response/response/models").iter().take(200) {
            let Some(id) = id(m, "/value") else { continue };
            let efforts: Vec<String> = list(m, "/supportedEffortLevels")
                .iter()
                .filter_map(|e| e.as_str().map(str::to_owned))
                .take(16)
                .collect();
            for e in &efforts {
                if !every.iter().any(|x| x.id == *e) {
                    every.push(Name { id: e.clone(), ..Name::default() });
                }
            }
            let fast = m.pointer("/supportsFastMode") == Some(&json!(true));
            let default_effort = default_effort(&id, &efforts);
            all.push(Name { id, label: owned(m, "/displayName"), efforts, default_effort, fast });
        }
        if !all.is_empty() {
            (self.caps.models, self.caps.efforts) = (Names::Of(all), Names::Of(every));
        }
    }

    fn system(&mut self, v: &Value, o: &mut Out) {
        match text(v, "/subtype") {
            Some("init") => {
                if let Some(s) = id(v, "/session_id").filter(|s| *s != self.session) {
                    self.session.clone_from(&s);
                    o.event(Event::Session(s));
                }
                self.cancels_queued = list(v, "/capabilities")
                    .iter()
                    .any(|c| c.as_str() == Some("interrupt_cancel_queued_v1"));
                let mode = text(v, "/permissionMode").unwrap_or("none it names");
                if !self.keeps_to(mode) {
                    o.end(
                        Why::Boundary,
                        format!("it runs in the mode {mode}, which is not what it was told"),
                    );
                }
            }
            Some("status") => {
                // It may have been changed: by a plan's approval, by its own settings.
                if let Some(m) = text(v, "/permissionMode")
                    && !self.keeps_to(m)
                {
                    if loose(m) {
                        o.end(
                            Why::Boundary,
                            format!("it switched to a mode in which it does not ask: {m}"),
                        );
                    } else {
                        o.notice(Level::Warning, format!("Claude Code switched to its mode {m}"));
                    }
                }
            }
            Some("compact_boundary") => {
                // How much is left of it, its next answer says.
                self.filled = None;
                self.context(o);
                o.notice(Level::Info, "The agent shortened its context");
            }
            Some("informational") => {
                let level = match text(v, "/level") {
                    Some("warning") => Level::Warning,
                    _ => Level::Info,
                };
                o.notice(level, text(v, "/content").unwrap_or_default());
            }
            Some("api_retry") => {
                let n = v.pointer("/attempt").and_then(Value::as_u64).unwrap_or(0);
                let e = text(v, "/error").unwrap_or("unknown");
                o.notice(Level::Warning, format!("It tries again (attempt {n}): {e}"));
            }
            Some("permission_denied") => {
                let tool = text(v, "/tool_name").unwrap_or("a tool");
                let why = text(v, "/decision_reason").or(text(v, "/message")).unwrap_or_default();
                o.notice(Level::Warning, format!("Claude Code did not allow {tool}: {why}"));
            }
            Some("model_refusal_fallback") => {
                let to = text(v, "/fallback_model").unwrap_or("another model");
                o.notice(Level::Warning, format!("Another model answers: {to}"));
            }
            Some(s) if QUIET.contains(&s) => {}
            s => o.unknown(&format!("system {}", s.unwrap_or_default()), v),
        }
    }

    /// `manual` is another name for `default`.
    fn keeps_to(&self, mode: &str) -> bool {
        mode == self.mode || (mode == "manual" && self.mode == "default")
    }

    /// What the agent does without having been told anything is a turn of its own.
    fn at_work(&mut self, v: &Value, o: &mut Out) {
        if !self.busy && !has(v, "/parent_tool_use_id") {
            (self.busy, self.error) = (true, None);
            o.event(Event::Began { by_agent: true });
        }
    }

    fn streamed(&mut self, v: &Value, o: &mut Out) {
        // Of sub-agents only whole messages come.
        if has(v, "/parent_tool_use_id") {
            return;
        }
        self.at_work(v, o);
        match text(v, "/event/type") {
            Some("message_start") => self.streaming = id(v, "/event/message/id"),
            Some("content_block_delta") => {
                let (kind, t) = match text(v, "/event/delta/type") {
                    Some("text_delta") => (Kind::Prose, text(v, "/event/delta/text")),
                    Some("thinking_delta") => (Kind::Reasoning, text(v, "/event/delta/thinking")),
                    _ => return,
                };
                let index = v.pointer("/event/index").and_then(Value::as_u64);
                if let (Some(m), Some(i), Some(t)) = (&self.streaming, index, t) {
                    let (id, text) = (format!("{m}:{i}"), t.to_owned());
                    o.event(Event::Say(Say { id, kind, text, whole: false, parent: None }));
                }
            }
            Some("message_stop") => self.streaming = None,
            _ => {}
        }
    }

    fn assistant(&mut self, v: &Value, o: &mut Out) {
        self.at_work(v, o);
        let parent = id(v, "/parent_tool_use_id");
        if let Some(e) = text(v, "/error") {
            o.notice(Level::Error, format!("The model's answer failed: {e}"));
            if parent.is_none() {
                self.error = Some(e.to_owned());
            }
        }
        if parent.is_none() {
            // It tried again, and an answer came: what fails after that is something else.
            if !has(v, "/error") {
                self.error = None;
            }
            self.answered(v, o);
        }
        let Some(m) = id(v, "/message/id") else { return o.unknown("a message without an id", v) };
        for b in list(v, "/message/content") {
            if self.blocks.len() >= MESSAGES && !self.blocks.contains_key(&m) {
                // Of those, only the last can go on.
                self.blocks.clear();
            }
            let n = self.blocks.entry(m.clone()).or_default();
            let id = format!("{m}:{n}");
            *n += 1;
            let said = match text(b, "/type") {
                Some("text") => Some((Kind::Prose, text(b, "/text"))),
                Some("thinking") => Some((Kind::Reasoning, text(b, "/thinking"))),
                Some("tool_use" | "server_tool_use" | "mcp_tool_use") => {
                    self.tool(b, &parent, o);
                    None
                }
                Some("redacted_thinking") => None,
                // Results of what the provider itself did belong to its calls.
                Some(t) if t.ends_with("_tool_result") => {
                    self.ended(b, &Value::Null, o);
                    None
                }
                t => {
                    o.unknown(&format!("block {}", t.unwrap_or_default()), b);
                    None
                }
            };
            if let Some((kind, Some(t))) = said {
                let (text, parent) = (t.to_owned(), parent.clone());
                o.event(Event::Say(Say { id: id.clone(), kind, text, whole: true, parent }));
                o.event(Event::Said { id });
            }
        }
    }

    fn tool(&mut self, b: &Value, parent: &Option<String>, o: &mut Out) {
        let Some(id) = id(b, "/id") else { return o.unknown("a tool call without an id", b) };
        // What its own agents mean to do is theirs.
        if parent.is_none() {
            self.tasks.called(&id, text(b, "/name").unwrap_or_default(), b.pointer("/input"));
        }
        o.event(Event::ToolStarted(Box::new(Tool {
            id,
            name: owned(b, "/name").unwrap_or_default(),
            args: b.pointer("/input").cloned(),
            parent: parent.clone(),
            ..Tool::default()
        })));
    }

    fn results(&mut self, v: &Value, o: &mut Out) {
        // Told again; or only text, which is on record.
        if v.pointer("/isReplay") == Some(&json!(true)) {
            return;
        }
        let structured = v.pointer("/tool_use_result").unwrap_or(&Value::Null);
        for b in list(v, "/message/content") {
            if text(b, "/type") == Some("tool_result") {
                self.ended(b, structured, o);
            }
        }
    }

    fn ended(&mut self, b: &Value, structured: &Value, o: &mut Out) {
        let Some(id) = id(b, "/tool_use_id") else {
            return o.unknown("a result without its call", b);
        };
        let output = match b.pointer("/content") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Array(a)) => Some(a.iter().filter_map(|x| text(x, "/text")).collect()),
            _ => None,
        };
        let failed = b.pointer("/is_error") == Some(&json!(true));
        let outcome = if failed { Outcome::Failed } else { Outcome::Completed };
        let diffs = patch(structured).into_iter().collect();
        let plan = self.tasks.ended(&id, !failed, structured);
        let end = ToolEnd { id, outcome, output, output_cut: 0, diffs, error: None };
        o.event(Event::ToolEnded(Box::new(end)));
        if let Some(p) = plan {
            o.event(Event::Plan(p));
        }
    }

    /// What was in the context for this answer: all that was sent, from a cache or not, and the
    /// answer.
    fn answered(&mut self, v: &Value, o: &mut Out) {
        let n = |k: &str| v.pointer(&format!("/message/usage/{k}")).and_then(Value::as_u64);
        let parts = [
            n("input_tokens"),
            n("cache_read_input_tokens"),
            n("cache_creation_input_tokens"),
            n("output_tokens"),
        ];
        let all = parts.iter().flatten().fold(0u64, |a, n| a.saturating_add(*n));
        // One that failed has all of them as nothing.
        if all > 0 {
            self.filled = Some((all, owned(v, "/message/model").unwrap_or_default()));
            self.context(o);
        }
    }

    /// Of the model `m`, which its result may name with what it was chosen by: `opus[1m]`.
    fn window(&self, m: &str) -> Option<u64> {
        if let Some(n) = self.contexts.get(m) {
            return Some(*n);
        }
        let mut same = self.contexts.iter().filter(|(k, _)| k.split('[').next() == Some(m));
        match (same.next(), same.next()) {
            (Some((_, n)), None) => Some(*n),
            _ => None,
        }
    }

    fn context(&mut self, o: &mut Out) {
        let used = self.filled.as_ref().map(|f| f.0);
        let window = self.filled.as_ref().and_then(|f| self.window(&f.1));
        let now = Filled { used, window, provenance: Provenance::Reported };
        // One that was never known is not told to be unknown.
        if self.told != Some(now) && (used.is_some() || self.told.is_some()) {
            self.told = Some(now);
            o.event(Event::Context(now));
        }
    }

    /// Seen in its stream: `five_hour`, `seven_day` and others that begin so (research note of
    /// 2026-11-26). Without a type it is one window all the same.
    fn limit(&mut self, v: &Value, o: &mut Out) {
        let Some(status) = text(v, "/rate_limit_info/status") else {
            return o.unknown("limit", v);
        };
        let kind = id(v, "/rate_limit_info/rateLimitType");
        let (id, name, kind, minutes) = match kind.as_deref() {
            None => ("plan".to_owned(), "plan".to_owned(), WindowKind::Other, None),
            Some("five_hour") => {
                ("five_hour".into(), "5 hours".into(), WindowKind::Session, Some(300))
            }
            Some("seven_day") => {
                ("seven_day".into(), "week".into(), WindowKind::Week, Some(10_080))
            }
            Some(k) => match k.strip_prefix("seven_day_") {
                Some(of) => {
                    let name = format!("week, {}", of.replace('_', " "));
                    (k.to_owned(), name, WindowKind::Week, Some(10_080))
                }
                None => (k.to_owned(), k.replace('_', " "), WindowKind::Other, None),
            },
        };
        let resets_at = v.pointer("/rate_limit_info/resetsAt").and_then(Value::as_u64);
        let reached = status == "rejected";
        if !reached {
            self.rejected.remove(&id);
        } else if self.rejected.len() < 16 || self.rejected.contains_key(&id) {
            self.rejected.insert(id.clone(), (name.clone(), resets_at));
        }
        o.event(Event::Limit(Limit {
            id,
            name,
            kind,
            used: v.pointer("/rate_limit_info/utilization").and_then(Value::as_f64),
            resets_at,
            minutes,
            reached: Some(reached),
        }));
    }

    /// Why a turn failed, by the kinds of error its messages name.
    fn why(&self) -> Stopped {
        match self.error.as_deref() {
            Some("billing_error") => Stopped::Billing,
            Some("authentication_failed") => Stopped::SignedOut,
            // Requests that come too fast are called the same. It is the plan's only where the plan
            // said so; of several, the last to reset is what it waits for.
            Some("rate_limit") => match self.rejected.values().max_by_key(|r| r.1) {
                Some((name, resets_at)) => {
                    Stopped::Limit { window: Some(name.clone()), resets_at: *resets_at }
                }
                None => Stopped::Other,
            },
            _ => Stopped::Other,
        }
    }

    fn result(&mut self, v: &Value, o: &mut Out) {
        usage(v, o);
        let models = v.pointer("/modelUsage").and_then(Value::as_object);
        for (m, of) in models.into_iter().flatten().take(limits::TOTALS) {
            let n = of.get("contextWindow").and_then(Value::as_u64).filter(|n| *n > 0);
            if let Some(n) = n.filter(|_| m.len() <= 256 && self.contexts.len() < 64) {
                self.contexts.insert(m.clone(), n);
            }
        }
        self.context(o);
        if let Some(s) = id(v, "/session_id").filter(|s| *s != self.session) {
            self.session.clone_from(&s);
            o.event(Event::Session(s));
        }
        let denied = list(v, "/permission_denials").len();
        if denied > 0 {
            o.notice(
                Level::Warning,
                format!("Claude Code did not allow {denied} tool calls of this turn"),
            );
        }
        // Which prompts it answers. Without their names: all, unless it is of a turn that was not for
        // any, such as one for a task in the background that has ended.
        let mut named: Vec<&str> =
            list(v, "/user_message_uuids").iter().filter_map(Value::as_str).collect();
        named.extend(text(v, "/user_message_uuid"));
        for u in &named {
            self.unanswered.remove(*u);
        }
        let other = text(v, "/origin/kind") == Some("task-notification");
        if self.interrupted || (named.is_empty() && !other) {
            self.unanswered.clear();
        }
        let subtype = text(v, "/subtype").unwrap_or_default();
        let failed = subtype != "success" || v.pointer("/is_error") == Some(&json!(true));
        let why = failed.then(|| self.why());
        let error = failed.then(|| {
            let all: Vec<&str> = list(v, "/errors").iter().filter_map(Value::as_str).collect();
            match (all.is_empty(), text(v, "/result"), self.error.take()) {
                (false, ..) => all.join("; "),
                (_, Some(r), _) if !r.is_empty() => r.to_owned(),
                (.., Some(e)) => e,
                _ => format!("it failed: {subtype}"),
            }
        });
        if !self.busy {
            return;
        }
        if !self.unanswered.is_empty() {
            // What was said meanwhile begins the next turn at once: for who listens it is one.
            if let Some(e) = error {
                o.notice(Level::Error, e);
            }
            return;
        }
        (self.busy, self.streaming) = (false, None);
        self.blocks.clear();
        let (outcome, error, why) = match error {
            _ if std::mem::take(&mut self.interrupted) => (Outcome::Cancelled, None, None),
            Some(e) => (Outcome::Failed, Some(e), why),
            None => (Outcome::Completed, None, None),
        };
        let stop = text(v, "/terminal_reason").unwrap_or(subtype).to_owned();
        o.say.push(Word::Done(Done { outcome, stop, error, why }, Keep::Nothing));
    }

    fn asked(&mut self, v: &Value, o: &mut Out) {
        let Some(request) = id(v, "/request_id") else {
            return o.unknown("a question without an id", v);
        };
        if text(v, "/request/subtype") != Some("can_use_tool") {
            let error = "not offered";
            respond(&request, json!({"subtype": "error", "error": error}), o);
            return o.unknown("control_request", v);
        }
        // Told again after a gap: the one that is open stands.
        if self.asks.values().any(|a| a.request == request)
            || self.wonders.values().any(|a| a.request == request)
        {
            return;
        }
        let name = text(v, "/request/tool_name").unwrap_or("a tool").to_owned();
        let input = v.pointer("/request/input").cloned().unwrap_or_default();
        if self.prompts == Prompts::Refused {
            let deny = json!({"behavior": "deny", "message": "Nobody can be asked."});
            respond(&request, json!({"subtype": "success", "response": deny}), o);
            return o.notice(Level::Warning, format!("Not allowed, nobody can be asked: {name}"));
        }
        self.made += 1;
        let qid = format!("q{}", self.made);
        if name == WONDERS {
            let (asks, questions) = (wonders(&input), input["questions"].clone());
            // The answers are named by the questions' texts.
            let mut texts: Vec<&str> = asks.iter().map(|a| a.text.as_str()).collect();
            texts.sort_unstable();
            let twice = texts.windows(2).any(|w| w[0] == w[1]);
            self.wonders.insert(qid.clone(), Wonder { request, questions, asks: asks.clone() });
            if twice {
                let why = Reply::Refused("two of the questions have the same text".into());
                let _ = self.reply(&qid, &why, o);
                return;
            }
            return o.event(Event::Wondered(Box::new(Inquiry { id: qid, asks })));
        }
        let choice = |id: &str, name: &str, kind| Choice { id: id.into(), name: name.into(), kind };
        let q = Question {
            id: qid.clone(),
            tool: id(v, "/request/tool_use_id"),
            title: text(v, "/request/title").unwrap_or(&name).to_owned(),
            detail: owned(v, "/request/decision_reason").or(owned(v, "/request/description")),
            subject: json!({"tool": name, "input": input, "blocked": v.pointer("/request/blocked_path")}),
            options: vec![
                choice("allow", "Allow once", ChoiceKind::AllowOnce),
                choice("deny", "Do not allow", ChoiceKind::RejectOnce),
            ],
            by: id(v, "/request/agent_id"),
        };
        self.asks.insert(qid, Asked { request, input });
        o.event(Event::Asked(Box::new(q)));
    }
}

/// The questions of `AskUserQuestion`. Its page has a client offer an answer in own words to each.
fn wonders(input: &Value) -> Vec<Ask> {
    let option = |(n, o): (usize, &Value)| AskOption {
        id: n.to_string(),
        label: owned(o, "/label").unwrap_or_default(),
        detail: owned(o, "/description").unwrap_or_default(),
    };
    let ask = |(n, q): (usize, &Value)| Ask {
        id: n.to_string(),
        head: owned(q, "/header").unwrap_or_default(),
        text: owned(q, "/question").unwrap_or_default(),
        options: (1..).zip(list(q, "/options")).map(option).collect(),
        many: q.pointer("/multiSelect") == Some(&json!(true)),
        own: true,
    };
    (1..).zip(list(input, "/questions")).map(ask).collect()
}

/// Documented, and nothing for a transcript.
const QUIET: &[&str] = &[
    "hook_started",
    "hook_progress",
    "hook_response",
    "plugin_install",
    "task_started",
    "task_progress",
    "task_updated",
    "task_notification",
    "background_tasks_changed",
    "thinking_tokens",
    "session_state_changed",
    "worker_shutting_down",
    "commands_changed",
    "notification",
    "files_persisted",
    "memory_recall",
    "control_request_progress",
    "model_refusal_no_fallback",
    "elicitation_complete",
    "mirror_error",
    "conversation_reset",
];

/// What an edit changed, as its structured output tells it.
fn patch(r: &Value) -> Option<Diff> {
    let path = owned(r, "/filePath")?;
    let mut patch = String::new();
    for h in list(r, "/structuredPatch").iter().take(1024) {
        let n = |at: &str| h.pointer(at).and_then(Value::as_u64).unwrap_or(0);
        let (a, b, c, d) = (n("/oldStart"), n("/oldLines"), n("/newStart"), n("/newLines"));
        patch += &format!("@@ -{a},{b} +{c},{d} @@\n");
        for l in list(h, "/lines").iter().filter_map(Value::as_str) {
            patch += l;
            patch.push('\n');
        }
    }
    if !patch.is_empty() {
        return Some(Diff { path, patch: Some(patch), ..Diff::default() });
    }
    // A file that was not there has no patch.
    let new = owned(r, "/content").filter(|_| text(r, "/type") == Some("create"));
    Some(Diff { path, new, ..Diff::default() })
}

/// `usage` is of this turn, and of the main loop only; the rest is of the whole session so far, what it
/// was resumed with included (agent-sdk/cost-tracking, read 2026-11-26).
fn usage(v: &Value, o: &mut Out) {
    let n = |k: &str| v.pointer(&format!("/usage/{k}")).and_then(Value::as_u64);
    let cost = v.pointer("/total_cost_usd").and_then(dollars);
    let totals: Vec<ModelTotal> = v
        .pointer("/modelUsage")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .take(limits::TOTALS)
        .map(|(model, m)| {
            let n = |k: &str| m.get(k).and_then(Value::as_u64);
            ModelTotal {
                model: Some(model.clone()),
                usage: Usage {
                    input: n("inputTokens"),
                    cache_read: n("cacheReadInputTokens"),
                    cache_write: n("cacheCreationInputTokens"),
                    output: n("outputTokens"),
                    ..Usage::default()
                },
                cost: m.get("costUSD").and_then(dollars),
            }
        })
        .collect();
    if !has(v, "/usage") && cost.is_none() && totals.is_empty() {
        return;
    }
    o.event(Event::Usage(Spent {
        usage: Usage {
            input: n("input_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
            output: n("output_tokens"),
            reasoning: n("output_tokens_details/thinking_tokens"),
            cache_write_long: n("cache_creation/ephemeral_1h_input_tokens"),
            ..Usage::default()
        },
        context: None,
        of: Covers::Turn,
        cost,
        totals,
        provenance: Some(Provenance::Reported),
    }));
}

/// Its documentation: an estimate, not a bill.
fn dollars(v: &Value) -> Option<Cost> {
    let amount = v.as_f64().filter(|a| *a >= 0.0)?;
    Some(Cost {
        amount,
        currency: "USD".into(),
        provenance: Provenance::Estimated,
        of: Covers::Session,
    })
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;

/// The effort Claude Code uses for a model when it is told none (code.claude.com/docs/en/model-config,
/// "Adjust effort level", read 2026-11-26): `medium` for Fable 5.2, Opus 5.5, Sonnet 5.5 and Haiku
/// 5.5, which its names `fable`, `opus`, `sonnet` and `haiku` stand for now; `xhigh` for Opus 4.7;
/// `high` for the others that take an effort. One it does not say it takes is no default.
pub fn default_effort(model: &str, efforts: &[String]) -> Option<String> {
    let current = ["fable", "opus", "sonnet", "haiku"];
    let medium = ["claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];
    let named =
        |all: &[&str]| all.iter().any(|m| model == *m || model.starts_with(&format!("{m}[")));
    let e = if named(&current) || named(&medium) {
        "medium"
    } else if model.starts_with("claude-opus-4-7") {
        "xhigh"
    } else {
        "high"
    };
    efforts.iter().any(|x| x == e).then(|| e.to_owned())
}
