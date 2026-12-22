//! What Claude Code and Codex have written down of conversations, read from their own files
//! (decision 0026). Neither documents what is in a line: what is not understood is passed over, never
//! guessed at. Nothing here changes a file, starts a program or follows a link out of the folder it
//! was given.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    time::{Duration, Instant},
};

use axiom_harness::vars::Hide;
use axiom_policy::Place;
use axiom_proto::{LeftOut, limits};
use axiom_tools::fs::{FsError, Kind, Spot, Stand, find};
use serde_json::Value;

/// Files a list is made of.
pub const FILES: usize = 5000;
/// Read of each for the list, from its beginning.
const LOOK: u64 = 1024 * 1024;
/// And from its end, where Claude Code writes what a conversation is called.
const TAIL: u64 = 64 * 1024;
pub const LOOKING: Duration = Duration::from_secs(20);
/// Read of one that is brought in; a longer line is passed over.
pub const FILE: u64 = 512 * 1024 * 1024;
const LINE: usize = 8 * 1024 * 1024;
/// Kept of one, beside the first: messages, their text, and those with the lines of tools.
pub const MESSAGES: usize = 200;
pub const TEXT: usize = 8 * 1024 * 1024;
const PIECES: usize = 2000;
const TITLE: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Claude,
    Codex,
}

impl Form {
    pub fn of(program: &str) -> Option<Self> {
        match program {
            "claude" => Some(Form::Claude),
            "codex" => Some(Form::Codex),
            _ => None,
        }
    }
}

/// The folder conversations are looked for of: as it really is, and as its person names it.
#[derive(Debug, Clone)]
pub struct Folder {
    pub real: String,
    pub said: String,
}

impl Folder {
    /// Whether a program that says it worked in `cwd` worked here. A path out of a file is looked up
    /// only if it is called the same, and never on another computer.
    fn is(&self, cwd: &str) -> bool {
        if cwd == self.real || cwd == self.said {
            return true;
        }
        let name = |s: &str| {
            s.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or_default().to_lowercase()
        };
        !cwd.starts_with("\\\\")
            && !cwd.starts_with("//")
            && name(cwd) == name(&self.real)
            && crate::agents::real(cwd.as_ref()).is_ok_and(|p| p.as_str() == self.real)
    }
}

/// One that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub id: String,
    pub title: String,
    pub at: u64,
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct Found {
    pub all: Vec<Seen>,
    pub whole: bool,
    pub packed: u64,
}

/// One, as it is brought in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub title: String,
    pub pieces: Vec<Piece>,
    pub left: LeftOut,
    /// Below the program's folder, and how it stood before it was read.
    pub file: String,
    pub stand: Stand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub at: u64,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Person(String),
    Agent(String),
    /// Its name, and whether it is said to have failed.
    Tool(String, bool),
}

/// Why there is nothing, in words.
pub type Why = String;

fn words(e: FsError) -> Why {
    match e {
        FsError::Missing(_) => "it is not there any more".into(),
        FsError::Outside(_) => "it leads out of the program's own folder, and is not read".into(),
        e => e.to_string(),
    }
}

fn at(root: &Place, below: &str) -> Result<Spot, FsError> {
    let place = root.join(below).map_err(|_| FsError::Outside(below.into()))?;
    find(std::slice::from_ref(root), &place)
}

/// The conversations of `folder` below `root`, the last first.
pub fn look(root: &Place, form: Form, folder: &Folder, hide: &Hide) -> Result<Found, Why> {
    look_within(root, form, folder, hide, Instant::now() + LOOKING, FILES)
}

fn look_within(
    root: &Place,
    form: Form,
    folder: &Folder,
    hide: &Hide,
    until: Instant,
    most: usize,
) -> Result<Found, Why> {
    let (files, whole, packed) = files(root, form, folder, most)?;
    let names = if form == Form::Codex { called(root) } else { HashMap::new() };
    let mut out = Found { all: Vec::new(), whole, packed };
    for file in files {
        if Instant::now() > until {
            out.whole = false;
            break;
        }
        let Ok((mut f, stand)) = at(root, &file).and_then(|s| s.reader()) else { continue };
        let mut head = match head(&mut f, form, folder) {
            Whose::Ours(h) => h,
            Whose::Others => continue,
            Whose::Unsaid => {
                out.whole = false;
                continue;
            }
        };
        end_of(&mut f, form, stand.size, &mut head);
        if form == Form::Claude {
            stem(&file).clone_into(&mut head.id);
        } else if let Some(name) = names.get(&head.id) {
            head.called = Some(name.clone());
        }
        let title = head.called.or(head.first).unwrap_or_default();
        let (title, _) = without_secrets(&title, hide);
        out.all.push(Seen {
            id: head.id,
            title: line_of(&title),
            at: head.last.unwrap_or(stand.changed).min(axiom_proto::now_ms()),
            bytes: stand.size,
        });
    }
    out.all.sort_by_key(|s| std::cmp::Reverse(s.at));
    // Codex goes on with one that was taken back in another file of the same conversation.
    let mut had = HashSet::new();
    out.all.retain(|s| had.insert(s.id.clone()));
    Ok(out)
}

/// The files conversations of the folder can be in, the newest first where their names say so;
/// whether these are all; and how many are compressed.
fn files(
    root: &Place,
    form: Form,
    folder: &Folder,
    most: usize,
) -> Result<(Vec<String>, bool, u64), Why> {
    // What there is none of, nobody has used yet.
    let names = |below: &str| match at(root, below) {
        Ok(s) if s.kind == Kind::Folder => {
            let (mut all, whole) = s.names(4 * FILES).map_err(words)?;
            all.sort_by(|a, b| b.name.cmp(&a.name));
            Ok((all, whole))
        }
        Ok(_) | Err(FsError::Missing(_)) => Ok((Vec::new(), true)),
        Err(e) => Err(words(e)),
    };
    let (mut out, mut whole, mut packed) = (Vec::new(), true, 0);
    match form {
        Form::Claude => {
            let mut dirs: Vec<String> = Vec::new();
            for name in [encoded(&folder.real), encoded(&folder.said)] {
                if name.len() <= ENCODED {
                    dirs.push(name);
                    continue;
                }
                // A long one is cut, and has a number behind it that is not documented.
                let (all, w) = names("projects")?;
                whole &= w;
                let long =
                    all.into_iter().filter(|n| n.folder && n.name.starts_with(&name[..ENCODED]));
                dirs.extend(long.map(|n| n.name));
            }
            dirs.sort();
            dirs.dedup();
            for d in dirs {
                let (all, w) = names(&format!("projects/{d}"))?;
                whole &= w;
                out.extend(
                    all.iter()
                        .filter(|n| !n.folder)
                        .filter(|n| n.name.strip_suffix(".jsonl").is_some_and(is_id))
                        .map(|n| format!("projects/{d}/{}", n.name)),
                );
            }
        }
        Form::Codex => {
            // sessions/YYYY/MM/DD/rollout-….jsonl
            let (years, w) = names("sessions")?;
            whole &= w;
            let below = |d: &str, whole: &mut bool| -> Result<Vec<String>, Why> {
                let (all, w) = names(d)?;
                *whole &= w;
                Ok(all
                    .into_iter()
                    .filter(|n| n.folder)
                    .map(|n| format!("{d}/{}", n.name))
                    .collect())
            };
            'all: for y in years.into_iter().filter(|n| n.folder) {
                for m in below(&format!("sessions/{}", y.name), &mut whole)? {
                    for d in below(&m, &mut whole)? {
                        let (all, w) = names(&d)?;
                        whole &= w;
                        for n in all.iter().filter(|n| !n.folder && n.name.starts_with("rollout-"))
                        {
                            if n.name.ends_with(".jsonl.zst") {
                                packed += 1;
                            } else if n.name.ends_with(".jsonl") {
                                out.push(format!("{d}/{}", n.name));
                            }
                        }
                        if out.len() > most {
                            break 'all;
                        }
                    }
                }
            }
        }
    }
    if out.len() > most {
        out.truncate(most);
        whole = false;
    }
    Ok((out, whole, packed))
}

/// Longer names of folders are cut by Claude Code.
const ENCODED: usize = 200;

/// As Claude Code names the folder it keeps a folder's conversations in. Different folders can come
/// to the same.
fn encoded(folder: &str) -> String {
    let dash = |u: u16| match u8::try_from(u) {
        Ok(b) if b.is_ascii_alphanumeric() => char::from(b),
        _ => '-',
    };
    folder.encode_utf16().map(dash).collect()
}

/// What a program calls a conversation: nothing that could be a path, or an option.
pub fn is_id(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !s.starts_with("agent-")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn stem(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.strip_suffix(".jsonl").unwrap_or(name)
}

/// What the beginning of a file says of it.
#[derive(Debug, Default)]
struct Head {
    id: String,
    called: Option<String>,
    first: Option<String>,
    last: Option<u64>,
}

enum Whose {
    Ours(Head),
    /// Of another folder, of a helper of an agent, or nobody said anything in it.
    Others,
    /// What was read of it does not say.
    Unsaid,
}

fn head(f: &mut std::fs::File, form: Form, folder: &Folder) -> Whose {
    match head_of(f, form, folder, LOOK) {
        // It begins with something long, as a picture is: that line is read to its end.
        Whose::Unsaid if f.seek(SeekFrom::Start(0)).is_ok() => {
            head_of(f, form, folder, LOOK + LINE as u64)
        }
        w => w,
    }
}

fn head_of(f: &mut std::fs::File, form: Form, folder: &Folder, most: u64) -> Whose {
    let mut lines = Lines::new(f, most, LINE);
    let (mut h, mut here) = (Head::default(), false);
    while let Some(v) = lines.next() {
        match form {
            Form::Claude => {
                if flag(&v, "isSidechain") {
                    return Whose::Others;
                }
                if !here && let Some(cwd) = v["cwd"].as_str() {
                    here = folder.is(cwd);
                    if !here {
                        return Whose::Others;
                    }
                }
                claude_called(&v, &mut h.called);
            }
            Form::Codex => {
                if !here && v["type"] == "session_meta" {
                    let p = &v["payload"];
                    if of_a_helper(p) || !p["cwd"].as_str().is_some_and(|c| folder.is(c)) {
                        return Whose::Others;
                    }
                    let Some(id) = p["id"].as_str().filter(|i| is_id(i)) else {
                        return Whose::Others;
                    };
                    h.id = id.to_owned();
                    here = true;
                }
            }
        }
        h.last = when(&v).or(h.last);
        if h.first.is_none() {
            h.first = match form {
                Form::Claude => claude(&v),
                Form::Codex => codex(&v).map(|(_, w)| vec![w]).unwrap_or_default(),
            }
            .into_iter()
            .find_map(|w| match w {
                Raw::Said(true, t) => Some(t),
                _ => None,
            });
        }
        if here && h.first.is_some() {
            break;
        }
    }
    match here {
        // Something was said in it, or its beginning is too long to tell.
        true if h.first.is_some() || lines.short => Whose::Ours(h),
        false if lines.short => Whose::Unsaid,
        _ => Whose::Others,
    }
}

/// What the end of one says: when something was last said, and what Claude Code calls it.
fn end_of(f: &mut std::fs::File, form: Form, size: u64, h: &mut Head) {
    let from = size.saturating_sub(TAIL);
    if f.seek(SeekFrom::Start(from)).is_err() {
        return;
    }
    let mut lines = Lines::new(f, TAIL, LINE);
    let mut last = None;
    // The first is only the end of one, and no JSON.
    while let Some(v) = lines.next() {
        if form == Form::Claude {
            claude_called(&v, &mut h.called);
        }
        last = when(&v).or(last);
    }
    // What the beginning says is not when it was last: rather when the file was written to.
    h.last = last;
}

/// What its person called it counts before what Claude Code did, and the last of each.
fn claude_called(v: &Value, now: &mut Option<String>) {
    let text =
        |k: &str| v[k].as_str().map(str::trim).filter(|t| !t.is_empty() && !t.starts_with('<'));
    if let Some(t) = text("customTitle") {
        *now = Some(format!("\u{0}{t}"));
    } else if let Some(t) = text("aiTitle")
        && !now.as_ref().is_some_and(|n| n.starts_with('\u{0}'))
    {
        *now = Some(t.to_owned());
    }
}

/// What people have called Codex's conversations, by id: the last counts.
fn called(root: &Place) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok((mut f, how)) = at(root, "session_index.jsonl").and_then(|s| s.reader()) else {
        return out;
    };
    if f.seek(SeekFrom::Start(how.size.saturating_sub(LOOK))).is_err() {
        return out;
    }
    let mut lines = Lines::new(&mut f, LOOK, LINE);
    while let Some(v) = lines.next() {
        if let (Some(id), Some(name)) = (v["id"].as_str(), v["thread_name"].as_str())
            && !name.trim().is_empty()
        {
            out.insert(id.to_owned(), name.trim().to_owned());
        }
    }
    out
}

/// One of the folder's, whole.
pub fn read(root: &Place, form: Form, folder: &Folder, id: &str, hide: &Hide) -> Result<Told, Why> {
    if !is_id(id) {
        return Err("that is no conversation's name".into());
    }
    let (files, ..) = files(root, form, folder, usize::MAX)?;
    let mut mine: Vec<(Stand, String)> = files
        .into_iter()
        .filter(|f| match form {
            Form::Claude => stem(f) == id,
            Form::Codex => stem(f).contains(id),
        })
        .filter_map(|f| Some((at(root, &f).ok()?.reader().ok()?.1, f)))
        .collect();
    mine.sort_by_key(|(s, _)| std::cmp::Reverse(s.changed));
    let mut why = "it is not there any more".to_owned();
    for (_, file) in mine {
        let (mut f, stand) = at(root, &file).and_then(|s| s.reader()).map_err(words)?;
        match head(&mut f, form, folder) {
            Whose::Ours(h) if form == Form::Claude || h.id == id => {}
            Whose::Ours(_) => continue,
            Whose::Others | Whose::Unsaid => {
                why = "it was not held in this folder, or nobody said anything in it".into();
                continue;
            }
        }
        f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let mut told = whole(&mut f, form, hide)?;
        if form == Form::Codex
            && let Some(name) = called(root).remove(id)
        {
            told.title = name;
        }
        told.title = line_of(&without_secrets(&told.title, hide).0);
        (told.file, told.stand) = (file, stand);
        return Ok(told);
    }
    Err(why)
}

/// How the file stands now; nothing if it is gone.
pub fn stands(root: &Place, file: &str) -> Option<Stand> {
    Some(at(root, file).ok()?.reader().ok()?.1)
}

fn whole(f: &mut std::fs::File, form: Form, hide: &Hide) -> Result<Told, Why> {
    let mut lines = Lines::new(f, FILE, LINE);
    let mut kept = Kept::default();
    let (mut title, mut last, mut beginning) = (None, 0, false);
    // Codex writes what was said in two forms, not always both.
    let mut events = false;
    let mut answers = Twins::default();
    let mut waiting = Vec::new();
    while let Some(v) = lines.next() {
        last = when(&v).unwrap_or(last).max(last);
        match form {
            Form::Claude => {
                claude_called(&v, &mut title);
                claude_failed(&v).iter().for_each(|call| kept.failed(call));
                claude(&v).into_iter().for_each(|w| kept.add(last, w));
            }
            Form::Codex => {
                if v["type"] == "session_meta" {
                    beginning |= v["payload"]["history_base"].is_object();
                }
                match codex(&v) {
                    // As its person wrote it: what was sent to the model may have more in it.
                    Some((true, w @ Raw::Said(true, _))) => {
                        events = true;
                        waiting.clear();
                        answers.0.clear();
                        kept.add(last, w);
                    }
                    Some((false, w @ Raw::Said(true, _))) if !events => {
                        waiting.push((last, w));
                        // Nobody says so much before an answer.
                        if waiting.len() > TWINS {
                            waiting.drain(..).for_each(|(at, w)| kept.add(at, w));
                        }
                    }
                    Some((false, Raw::Said(true, _))) | None => {}
                    Some((event, w)) => {
                        if !waiting.is_empty() {
                            answers.0.clear();
                            waiting.drain(..).for_each(|(at, w)| kept.add(at, w));
                        }
                        // What comes next may be written in the other form.
                        events = false;
                        if let Raw::Said(false, t) = &w
                            && answers.again(event, t)
                        {
                            continue;
                        }
                        kept.add(last, w);
                    }
                }
            }
        }
    }
    waiting.drain(..).for_each(|(at, w)| kept.add(at, w));
    if let Some(e) = lines.failed {
        return Err(e);
    }
    let (long, end, messages) = (lines.long, lines.short, kept.gone);
    let title = title.or(kept.title.take()).unwrap_or_default();
    let (pieces, secrets) = kept.done(hide);
    let left = LeftOut { messages, lines: long, secrets, beginning, end };
    if !pieces.iter().any(|p| matches!(p.what, What::Person(_))) {
        return Err("nobody said anything in it".into());
    }
    Ok(Told { title, pieces, left, file: String::new(), stand: Stand { size: 0, changed: 0 } })
}

/// What a line says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Raw {
    /// By the person, or by the agent.
    Said(bool, String),
    /// The call's id, and the tool's name.
    Tool(String, String),
}

/// The last answers of a turn of Codex's, by their digest, with the form each was in: the same in
/// the other form is the same answer.
#[derive(Default)]
struct Twins(VecDeque<(bool, String)>);

/// Two that belong together stand close to each other.
const TWINS: usize = 32;

impl Twins {
    fn again(&mut self, event: bool, t: &str) -> bool {
        let t = axiom_tools::fs::digest(t.as_bytes());
        if let Some(i) = self.0.iter().position(|(e, x)| *e != event && *x == t) {
            self.0.remove(i);
            return true;
        }
        self.0.push_back((event, t));
        if self.0.len() > TWINS {
            self.0.pop_front();
        }
        false
    }
}

/// Longer than any program names a call.
const CALL: usize = 200;

/// The first that the person said, and the last of all.
#[derive(Default)]
struct Kept {
    first: Option<Piece>,
    all: VecDeque<(Piece, String)>,
    messages: usize,
    text: usize,
    gone: u64,
    title: Option<String>,
}

impl Kept {
    fn add(&mut self, at: u64, w: Raw) {
        let (what, call) = match w {
            Raw::Said(true, t) => (What::Person(t), String::new()),
            Raw::Said(false, t) => (What::Agent(t), String::new()),
            Raw::Tool(call, name) => {
                let call = if call.len() > CALL { String::new() } else { call };
                (What::Tool(line_of(&name), false), call)
            }
        };
        let p = Piece { at, what };
        if let What::Person(t) = &p.what
            && self.first.is_none()
        {
            self.title = Some(t.clone());
            self.first = Some(p.clone());
        }
        let n = size(&p);
        (self.messages, self.text) =
            (self.messages + usize::from(n.is_some()), self.text + n.unwrap_or(0));
        self.all.push_back((p, call));
        while self.messages > MESSAGES || self.text > TEXT || self.all.len() > PIECES {
            let Some((p, _)) = self.all.pop_front() else { break };
            if let Some(n) = size(&p) {
                (self.messages, self.text) = (self.messages - 1, self.text - n);
                self.gone += u64::from(self.first.as_ref() != Some(&p));
            }
        }
    }

    /// It is said of a call that it failed: soon after it.
    fn failed(&mut self, call: &str) {
        let same = |(_, c): &&mut (Piece, String)| !call.is_empty() && c == call;
        if let Some((p, _)) = self.all.iter_mut().rev().find(same)
            && let What::Tool(_, bad) = &mut p.what
        {
            *bad = true;
        }
    }

    /// All that is kept, and how many secrets were taken out of it.
    fn done(self, hide: &Hide) -> (Vec<Piece>, u64) {
        let mut secrets = 0;
        let first = self.first.filter(|f| !self.all.iter().any(|(p, _)| p == f));
        let rest = self.all.into_iter().map(|(p, _)| p);
        let clean = |mut p: Piece| {
            if let What::Person(t) | What::Agent(t) = &mut p.what {
                let n;
                (*t, n) = without_secrets(t, hide);
                secrets += n;
                limits::clip(t, limits::TEXT);
            }
            p
        };
        (first.into_iter().chain(rest).map(clean).collect(), secrets)
    }
}

/// Of a message.
fn size(p: &Piece) -> Option<usize> {
    match &p.what {
        What::Person(t) | What::Agent(t) => Some(t.len()),
        What::Tool(..) => None,
    }
}

fn flag(v: &Value, k: &str) -> bool {
    v[k].as_bool() == Some(true)
}

/// Texts of blocks, or the text itself.
fn texts(content: &Value) -> String {
    let one = |b: &Value| {
        let text = matches!(b["type"].as_str(), Some("text" | "input_text" | "output_text"));
        b["text"].as_str().filter(|_| text).map(str::to_owned)
    };
    match content {
        Value::String(s) => s.clone(),
        Value::Array(all) => all.iter().filter_map(one).collect::<Vec<_>>().join("\n\n"),
        _ => String::new(),
    }
}

/// What a line of Claude Code's says, in its order.
fn claude(v: &Value) -> Vec<Raw> {
    if ["isSidechain", "isMeta", "isCompactSummary"].iter().any(|k| flag(v, k)) {
        return Vec::new();
    }
    let person = |content: &Value| {
        let t = as_typed(&texts(content));
        if t.is_empty() { Vec::new() } else { vec![Raw::Said(true, t)] }
    };
    match v["type"].as_str() {
        Some("user") => person(&v["message"]["content"]),
        // Said while it worked.
        Some("attachment")
            if v["attachment"]["type"] == "queued_command"
                && v["attachment"]["commandMode"] == "prompt"
                && !flag(&v["attachment"], "isMeta") =>
        {
            person(&v["attachment"]["prompt"])
        }
        // What it says itself, in a model's place.
        Some("assistant") if v["message"]["model"] == "<synthetic>" => Vec::new(),
        Some("assistant") => match &v["message"]["content"] {
            Value::Array(all) => all
                .iter()
                .filter_map(|b| match b["type"].as_str()? {
                    "text" => said(b["text"].as_str()?),
                    "tool_use" => Some(tool(&b["id"], b["name"].as_str()?)),
                    _ => None,
                })
                .collect(),
            Value::String(s) => said(s).into_iter().collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn said(t: &str) -> Option<Raw> {
    let t = t.trim();
    (!t.is_empty()).then(|| Raw::Said(false, t.to_owned()))
}
fn tool(id: &Value, name: &str) -> Raw {
    Raw::Tool(id.as_str().unwrap_or_default().to_owned(), name.to_owned())
}

/// Calls a line says the failure of.
fn claude_failed(v: &Value) -> Vec<String> {
    let all = v["message"]["content"].as_array().filter(|_| v["type"] == "user");
    let bad = |b: &&Value| b["type"] == "tool_result" && flag(b, "is_error");
    let id = |b: &Value| b["tool_use_id"].as_str().map(str::to_owned);
    all.into_iter().flatten().filter(bad).filter_map(id).collect()
}

/// What its person typed, of what Claude Code has as theirs: it puts its own words, what commands
/// said and notes for the model there too. Empty: nothing.
fn as_typed(text: &str) -> String {
    let mut t = text.trim();
    // Notes that stand before it.
    while let Some(rest) = ["system-reminder", "ide_opened_file", "ide_selection"]
        .iter()
        .find_map(|n| t.strip_prefix(&format!("<{n}>"))?.split_once(&format!("</{n}>")))
    {
        t = rest.1.trim_start();
    }
    let inner = |n: &str| {
        let (_, rest) = t.split_once(&format!("<{n}>"))?;
        Some(rest.split_once(&format!("</{n}>"))?.0.trim())
    };
    let its_own = [
        "<local-command-",
        "<bash-stdout>",
        "<bash-stderr>",
        "<task-notification>",
        "[Request interrupted by user",
    ];
    if its_own.iter().any(|p| t.starts_with(p)) {
        return String::new();
    }
    if t.starts_with("<command-name>") || t.starts_with("<command-message>") {
        let name = inner("command-name").or(inner("command-message")).unwrap_or_default();
        let args = inner("command-args").unwrap_or_default();
        return format!("{name} {args}").trim().to_owned();
    }
    if t.starts_with("<bash-input>") {
        return inner("bash-input").map(|c| format!("!{c}")).unwrap_or_default();
    }
    t.to_owned()
}

/// Whether Codex wrote it for an agent another agent started.
fn of_a_helper(meta: &Value) -> bool {
    let s = &meta["source"];
    s.get("subagent").is_some()
        || s.get("internal").is_some()
        || meta["thread_source"] == "subagent"
        || meta["parent_thread_id"].is_string()
}

/// What a line of Codex's says, and whether it is in the form for people.
fn codex(v: &Value) -> Option<(bool, Raw)> {
    let p = &v["payload"];
    match (v["type"].as_str()?, p["type"].as_str()?) {
        ("event_msg", "user_message") => {
            let t = p["message"].as_str()?.trim();
            (!t.is_empty()).then(|| (true, Raw::Said(true, t.to_owned())))
        }
        ("event_msg", "agent_message") => Some((true, said(p["message"].as_str()?)?)),
        ("response_item", "message") => {
            let t = texts(&p["content"]);
            match p["role"].as_str()? {
                "assistant" => Some((false, said(&t)?)),
                "user" => {
                    let t = t.trim();
                    // What it tells the model of the folder and its rules stands there as the
                    // person's too.
                    let its_own = t.is_empty()
                        || t.starts_with("# AGENTS.md instructions")
                        || t.starts_with('<') && its_own_tag(t);
                    (!its_own).then(|| (false, Raw::Said(true, t.to_owned())))
                }
                _ => None,
            }
        }
        ("response_item", "function_call" | "custom_tool_call") => {
            Some((false, tool(&p["call_id"], p["name"].as_str()?)))
        }
        ("response_item", "local_shell_call") => Some((false, tool(&p["call_id"], "shell"))),
        ("response_item", "web_search_call") => Some((false, tool(&p["id"], "web_search"))),
        _ => None,
    }
}

fn its_own_tag(t: &str) -> bool {
    let tag: String =
        t[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    [
        "environment_context",
        "user_instructions",
        "INSTRUCTIONS",
        "recommended_plugins",
        "user_shell_command",
        "turn_aborted",
        "user_action",
        "skill",
        "subagent_notification",
    ]
    .contains(&tag.as_str())
}

/// The time a line says, milliseconds since 1970. No later than now: a clock that was wrong would
/// keep it above everything else for good.
fn when(v: &Value) -> Option<u64> {
    Some(millis(v["timestamp"].as_str()?)?.min(axiom_proto::now_ms()))
}

/// `2026-12-01T10:11:12.345Z`, or with a distance from UTC.
fn millis(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    let n = |from: usize, to: usize| -> Option<i64> {
        let d = b.get(from..to)?;
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| d.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0')))
    };
    let sep = |at: usize, c: &[u8]| b.get(at).is_some_and(|x| c.contains(x));
    if !(sep(4, b"-") && sep(7, b"-") && sep(10, b"Tt ") && sep(13, b":") && sep(16, b":")) {
        return None;
    }
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, min, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || sec > 60 {
        return None;
    }
    let mut at = 19;
    let mut ms = 0;
    if sep(at, b".") {
        let digits = b[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        for i in 0..3 {
            let d = if i < digits { i64::from(b[at + 1 + i] - b'0') } else { 0 };
            ms = ms * 10 + d;
        }
        at += 1 + digits;
    }
    let away = match b.get(at) {
        Some(b'Z' | b'z') => 0,
        Some(c @ (b'+' | b'-')) => {
            let m = n(at + 1, at + 3)? * 60 + n(at + 4, at + 6)?;
            if *c == b'+' { m } else { -m }
        }
        _ => return None,
    };
    // Days since 1970, with years that begin in March.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    let secs = days * 86400 + h * 3600 + (min - away) * 60 + sec;
    u64::try_from(secs * 1000 + ms).ok()
}

/// The first line of it that has something, short, without what a screen would do with it.
fn line_of(t: &str) -> String {
    let t = t.trim_start_matches('\u{0}');
    let l = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    l.chars().filter(|c| !c.is_control()).take(TITLE).collect::<String>().trim().to_owned()
}

/// Beginnings of keys whose makers mark them so, and how many characters follow at least.
const KEYS: &[(&str, usize)] = &[
    ("sk-", 20),
    ("sk_live_", 16),
    ("rk_live_", 16),
    ("github_pat_", 20),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("glpat-", 16),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxa-", 16),
    ("xapp-", 16),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("npm_", 30),
    ("pypi-", 40),
    ("hf_", 30),
    ("dop_v1_", 40),
    ("eyJ", 60),
];

/// Characters looked at to tell whether something is a key: a text of nothing but beginnings of keys
/// is not to take longer than another.
const SHAPE: usize = 200;

/// Takes out what the program was given as secret, and what has the shape of a key, and says how
/// many.
fn without_secrets(t: &str, hide: &Hide) -> (String, u64) {
    let there = |t: &str| t.matches("(secret)").count() as u64;
    let (t, given) = match hide.out_of(t.as_bytes()) {
        std::borrow::Cow::Borrowed(_) => (t.to_owned(), 0),
        std::borrow::Cow::Owned(b) => {
            let out = String::from_utf8_lossy(&b).into_owned();
            let n = there(&out).saturating_sub(there(t));
            (out, n)
        }
    };
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let (mut out, mut n) = (String::with_capacity(t.len()), given);
    let (mut rest, mut before) = (t.as_str(), None);
    while let Some(c) = rest.chars().next() {
        let mut gone = 0;
        if rest.starts_with("-----BEGIN ")
            && let line = rest.char_indices().nth(SHAPE).map_or(rest, |(i, _)| &rest[..i])
            && let line = line.lines().next().unwrap_or_default()
            && (line.contains("PRIVATE KEY-----") || line.contains("PRIVATE KEY BLOCK-----"))
        {
            let end = rest.find("-----END ").map(|e| e + 9);
            let end = end.and_then(|e| Some(e + rest[e..].find("-----")? + 5));
            gone = end.unwrap_or(rest.len());
        } else if !before.is_some_and(word)
            && let Some((k, least)) = KEYS.iter().find(|(k, _)| rest.starts_with(k))
        {
            // A token of three parts has dots.
            let in_it = |c: char| word(c) || (*k == "eyJ" && c == '.');
            let shape = rest.bytes().take(SHAPE).take_while(|b| in_it(char::from(*b)));
            let (len, digit) = shape.fold((0, false), |(n, d), b| (n + 1, d || b.is_ascii_digit()));
            if len >= k.len() + least && digit {
                gone = rest.find(|c| !in_it(c)).unwrap_or(rest.len());
            }
        }
        if gone > 0 {
            out.push_str("(secret)");
            (rest, before, n) = (&rest[gone..], Some(')'), n + 1);
        } else {
            out.push(c);
            (rest, before) = (&rest[c.len_utf8()..], Some(c));
        }
    }
    (out, n)
}

/// JSON, line by line, of at most so many bytes. A line that is none is passed over.
struct Lines<'a> {
    r: BufReader<std::io::Take<&'a mut std::fs::File>>,
    most: usize,
    /// Lines that were too long.
    long: u64,
    /// There was more than was to be read.
    short: bool,
    failed: Option<Why>,
    buf: Vec<u8>,
}

impl<'a> Lines<'a> {
    fn new(f: &'a mut std::fs::File, bytes: u64, most: usize) -> Self {
        let r = BufReader::with_capacity(32 * 1024, f.take(bytes));
        Self { r, most, long: 0, short: false, failed: None, buf: Vec::new() }
    }

    fn next(&mut self) -> Option<Value> {
        loop {
            self.buf.clear();
            let mut long = false;
            loop {
                let have = match self.r.fill_buf() {
                    Ok(b) => b,
                    Err(e) => {
                        self.failed = Some(e.to_string());
                        return None;
                    }
                };
                if have.is_empty() {
                    if self.r.get_ref().limit() == 0 {
                        // Exactly as long as may be read, or longer.
                        let mut one = [0];
                        let f = self.r.get_mut().get_mut();
                        self.short = f.read(&mut one).is_ok_and(|n| n > 0);
                    }
                    self.long += u64::from(long);
                    // The last may be one that is being written.
                    return serde_json::from_slice(&self.buf).ok().filter(|_| !long);
                }
                let end = have.iter().position(|b| *b == b'\n');
                let part = &have[..end.unwrap_or(have.len())];
                if self.buf.len() + part.len() > self.most {
                    long = true;
                    self.buf.clear();
                }
                if !long {
                    self.buf.extend_from_slice(part);
                }
                let n = part.len() + usize::from(end.is_some());
                self.r.consume(n);
                if end.is_some() {
                    break;
                }
            }
            if long {
                self.long += 1;
            } else if let Ok(v) = serde_json::from_slice(&self.buf) {
                return Some(v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use axiom_harness::Var;
    use serde_json::json;

    use super::*;

    fn said(v: &[Value], form: Form) -> (Vec<String>, LeftOut, String) {
        let hide =
            Hide::of(&[Var { name: "A_KEY".into(), value: "hunter2hunter2".into(), secret: true }]);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        std::fs::write(&p, v.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
        let t = whole(&mut std::fs::File::open(p).unwrap(), form, &hide).unwrap();
        let words = |p: Piece| match p.what {
            What::Person(t) => format!("> {t}"),
            What::Agent(t) => format!("< {t}"),
            What::Tool(n, bad) => format!("* {n}{}", if bad { " failed" } else { "" }),
        };
        (t.pieces.into_iter().map(words).collect(), t.left, line_of(&t.title))
    }
    fn user(t: &str) -> Value {
        json!({"type": "user", "message": {"role": "user", "content": t}})
    }

    #[test]
    fn of_claude_code_only_what_was_said_is_kept() {
        let agent =
            |b: Value| json!({"type": "assistant", "message": {"model": "m", "content": [b]}});
        let (all, left, title) = said(
            &[
                json!({"type": "file-history-snapshot", "snapshot": {}}),
                user("<system-reminder>be brief</system-reminder>\nMend the parser"),
                agent(json!({"type": "thinking", "thinking": "hm"})),
                agent(json!({"type": "text", "text": "I look."})),
                agent(
                    json!({"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls -la"}}),
                ),
                json!({"type": "user", "message": {"content": [
                    {"type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": "no such thing"}]}}),
                json!({"type": "user", "isMeta": true, "message": {"content": "Caveat"}}),
                json!({"type": "user", "isCompactSummary": true, "message": {"content": "Summary"}}),
                json!({"type": "user", "isSidechain": true, "message": {"content": "to a helper"}}),
                json!({"type": "attachment", "attachment": {"type": "queued_command",
                    "commandMode": "prompt", "prompt": "and be quick"}}),
                user(
                    "<command-name>/review</command-name>\n<command-args>all of it</command-args>",
                ),
                user("<local-command-stdout>x</local-command-stdout>"),
                user("<bash-input>git status</bash-input>"),
                user("<bash-stdout>clean</bash-stdout><bash-stderr></bash-stderr>"),
                user("[Request interrupted by user]"),
                json!({"type": "user", "message": {"content": [{"type": "image", "source": {}},
                    {"type": "text", "text": "what is this?"}]}}),
                json!({"type": "assistant", "message": {"model": "<synthetic>", "content": [
                    {"type": "text", "text": "Invalid API key"}]}}),
                json!({"type": "ai-title", "aiTitle": "Parser work"}),
                json!({"type": "of tomorrow", "message": {"content": "?"}}),
                json!(["not", "one"]),
            ],
            Form::Claude,
        );
        assert_eq!(
            all,
            [
                "> Mend the parser",
                "< I look.",
                "* Bash failed",
                "> and be quick",
                "> /review all of it",
                "> !git status",
                "> what is this?"
            ]
        );
        assert_eq!((left, title.as_str()), (LeftOut::default(), "Parser work"));
    }

    #[test]
    fn of_codex_what_is_written_twice_is_said_once() {
        let event =
            |t: &str, m: &str| json!({"type": "event_msg", "payload": {"type": t, "message": m}});
        let item = |role: &str, m: &str| {
            json!({"type": "response_item", "payload": {"type": "message", "role": role,
                "content": [{"type": if role == "user" { "input_text" } else { "output_text" }, "text": m}]}})
        };
        let (all, left, title) = said(
            &[
                json!({"type": "session_meta", "payload": {"id": "x", "history_base": {"thread_id": "y"}}}),
                item("developer", "rules"),
                item("user", "# AGENTS.md instructions for /w\n\nbe good"),
                item("user", "<environment_context>\n<cwd>/w</cwd></environment_context>"),
                item("user", "Mend it, and more for the model"),
                event("user_message", "Mend it"),
                json!({"type": "event_msg", "payload": {"type": "agent_reasoning", "text": "hm"}}),
                event("agent_message", "I look."),
                item("assistant", "I look."),
                json!({"type": "response_item", "payload": {"type": "function_call", "name": "exec_command",
                    "arguments": "{\"cmd\":\"ls\"}", "call_id": "c"}}),
                json!({"type": "response_item", "payload": {"type": "function_call_output", "output": "a"}}),
                item("assistant", "Done."),
                event("agent_message", "Done."),
                // A turn in one form only, as other versions write it.
                item("user", "Again"),
                item("assistant", "Done."),
                event("user_message", "And in the other"),
                event("agent_message", "Yes."),
            ],
            Form::Codex,
        );
        assert_eq!(
            all,
            [
                "> Mend it",
                "< I look.",
                "* exec_command",
                "< Done.",
                "> Again",
                "< Done.",
                "> And in the other",
                "< Yes."
            ]
        );
        assert!(left.beginning);
        assert_eq!(title, "Mend it");
    }

    #[test]
    fn the_first_and_the_last_are_kept_and_the_rest_counted() {
        let mut all = vec![user("first")];
        all.extend((0..500).map(|n| user(&format!("m{n}"))));
        let (got, left, title) = said(&all, Form::Claude);
        assert_eq!(got.len(), MESSAGES + 1);
        assert_eq!((got[0].as_str(), got[1].as_str()), ("> first", "> m300"));
        assert_eq!(got.last().unwrap(), "> m499");
        assert_eq!((left.messages, title.as_str()), (300, "first"));
        // By their text too.
        let long = "x".repeat(3 << 20);
        let (got, left, _) =
            said(&[user("first"), user(&long), user(&long), user(&long)], Form::Claude);
        assert_eq!((got.len(), left.messages), (3, 1));
        assert!(got[1].len() < limits::TEXT + 10 && got[1].ends_with("bytes were not kept]"));
        // A line that is too long is told of, and what follows it is read.
        let huge = "y".repeat(LINE + 1);
        let (got, left, _) = said(&[user("a"), user(&huge), user("b")], Form::Claude);
        assert_eq!((got.len(), left.lines), (2, 1));
    }

    /// What is found of `/w`, of files below a program's folder.
    fn listed(form: Form, files: &[(&str, &[Value])]) -> Found {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        for (name, lines) in files {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, lines.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
        }
        let f = Folder { real: "/w".into(), said: "/w".into() };
        look(&Place::new(&root).unwrap(), form, &f, &Hide::default()).unwrap()
    }
    const DAY: u64 = 1_793_577_600_000;

    #[test]
    fn the_time_in_the_list_is_that_of_the_last_word() {
        let said = |at: &str, m: &str| {
            json!({"type": "event_msg", "timestamp": at,
                "payload": {"type": "user_message", "message": m}})
        };
        let meta = |id: &str| {
            json!({"type": "session_meta", "timestamp": "2026-11-02T00:00:00Z",
                "payload": {"id": id, "cwd": "/w"}})
        };
        let l = listed(
            Form::Codex,
            &[
                (
                    "sessions/2026/11/02/rollout-a.jsonl",
                    &[
                        meta("a"),
                        said("2026-11-02T00:00:01Z", "x"),
                        said("2026-11-05T00:00:00Z", "y"),
                    ],
                ),
                (
                    "sessions/2026/11/03/rollout-b.jsonl",
                    &[meta("b"), said("2026-11-03T00:00:00Z", "z")],
                ),
            ],
        );
        let got: Vec<_> =
            l.all.iter().map(|s| (s.id.as_str(), (s.at - DAY) / 86_400_000)).collect();
        assert_eq!(got, [("a", 3), ("b", 1)]);
        // The last line is longer than what is read of the end: when the file was written to, then.
        let line = |at: &str, m: &str| json!({"type": "user", "cwd": "/w", "timestamp": at, "message": {"content": m}});
        let l = listed(
            Form::Claude,
            &[(
                "projects/-w/a.jsonl",
                &[
                    line("2026-11-02T00:00:00Z", "x"),
                    line("2026-11-05T00:00:00Z", &"y".repeat(100_000)),
                ],
            )],
        );
        assert!(l.all[0].at > DAY + 86_400_000 * 3, "{l:?}");
    }

    /// The first thing said is a picture: its line is longer than what is read of a file for a list.
    #[test]
    fn one_that_begins_with_a_picture_is_found() {
        let l = listed(
            Form::Claude,
            &[(
                "projects/-w/a.jsonl",
                &[json!({"type": "user", "message": {"content": [
                    {"type": "image", "source": {"data": "A".repeat(3 << 20)}},
                    {"type": "text", "text": "what is this?"}]}, "zz": 1, "cwd": "/w"})],
            )],
        );
        assert_eq!((l.all.len(), l.whole), (1, true));
        assert_eq!(l.all[0].title, "what is this?");
    }

    /// A file that is made to hold up whoever reads it, or to fill the memory.
    #[test]
    fn a_hostile_file_takes_no_more_than_its_size() {
        let hide = Hide::default();
        let began = Instant::now();
        for t in ["-----BEGIN ".repeat(1 << 16), "eyJ.".repeat(1 << 16)] {
            assert_eq!(without_secrets(&t, &hide), (t.clone(), 0));
        }
        // By its square it is minutes; a computer that is busy with other things is no failure.
        assert!(began.elapsed() < Duration::from_secs(60), "{:?}", began.elapsed());
        let mut twins = Twins::default();
        for n in 0..10_000 {
            assert!(!twins.again(true, &format!("m{n}")));
        }
        assert!(twins.0.len() <= TWINS && twins.again(false, "m9999"));
        let mut k = Kept::default();
        k.add(0, Raw::Tool("i".repeat(1 << 20), "Bash".into()));
        k.add(0, Raw::Tool("t2".into(), "Bash".into()));
        assert!(k.all.iter().all(|(_, call)| call.len() < 1000));
        k.failed("t2");
        assert_eq!(k.all[1].0.what, What::Tool("Bash".into(), true));
        assert_eq!(k.all[0].0.what, What::Tool("Bash".into(), false));
    }

    /// A clock that was wrong would keep it at the top of every list for good.
    #[test]
    fn nothing_was_said_in_the_future() {
        let line = json!({"type": "user", "cwd": "/w", "timestamp": "9999-01-01T00:00:00Z",
            "message": {"content": "x"}});
        let l = listed(Form::Claude, &[("projects/-w/a.jsonl", &[line])]);
        assert!(l.all[0].at <= axiom_proto::now_ms(), "{l:?}");
    }

    #[test]
    fn keys_are_taken_out() {
        let hide =
            Hide::of(&[Var { name: "A_KEY".into(), value: "hunter2hunter2".into(), secret: true }]);
        for (t, want, n) in [
            ("is hunter2hunter2 it", "is (secret) it", 1),
            ("(secret), hunter2hunter2 and hunter2hunter2", "(secret), (secret) and (secret)", 2),
            (&format!("use sk-ant-{}, please", "a1-B_".repeat(6)), "use (secret), please", 1),
            ("KEY=ghp_0123456789abcdefABCDEF0123456789abcd", "KEY=(secret)", 1),
            ("AKIAIOSFODNN7EXAMPLE", "(secret)", 1),
            (
                "a\n-----BEGIN RSA PRIVATE KEY-----\nMII\n-----END RSA PRIVATE KEY-----\nb",
                "a\n(secret)\nb",
                1,
            ),
            ("-----BEGIN PRIVATE KEY-----\nMII", "(secret)", 1),
            (
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\nlQ\n-----END PGP PRIVATE KEY BLOCK-----.",
                "(secret).",
                1,
            ),
            // What only looks a little like one.
            ("task-123456789012345678901234", "task-123456789012345678901234", 0),
            ("sk-learn is a library", "sk-learn is a library", 0),
            ("-----BEGIN CERTIFICATE-----\nMII", "-----BEGIN CERTIFICATE-----\nMII", 0),
            ("schön é", "schön é", 0),
        ] {
            assert_eq!(without_secrets(t, &hide), (want.to_owned(), n), "{t}");
        }
    }

    #[test]
    fn times_are_read_as_they_are_written() {
        for (s, want) in [
            ("1970-01-01T00:00:00Z", Some(0)),
            ("2026-12-22T02:03:19.5Z", Some(1_797_904_999_500)),
            ("2024-02-29T23:59:59.123456Z", Some(1_709_251_199_123)),
            ("2026-01-01T01:00:00+01:00", Some(1_767_225_600_000)),
            ("2026-13-01T01:00:00Z", None),
            ("2026-01-01", None),
            ("yesterday", None),
            ("", None),
        ] {
            assert_eq!(millis(s), want, "{s}");
        }
    }

    #[test]
    fn names_of_folders_and_conversations() {
        assert_eq!(encoded("/Users/a b/x.y_z"), "-Users-a-b-x-y-z");
        assert_eq!(encoded("/ü😀"), "----");
        assert!(is_id("0b1f3c1e-1111-4222-8333-944455556666"));
        for bad in ["", "-x", "..", "a/b", "a b", "agent-12", "x.orphaned-1", &"a".repeat(101)] {
            assert!(!is_id(bad), "{bad}");
        }
        let f = Folder { real: "/private/w/x".into(), said: "/w/x".into() };
        assert!(f.is("/private/w/x") && f.is("/w/x") && !f.is("/w/x/y") && !f.is("\\\\srv\\x"));
    }

    #[test]
    fn a_look_has_an_end() {
        let d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(d.path()).unwrap();
        let dir = root.join("projects/-w");
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..5 {
            let l = json!({"type": "user", "cwd": "/w", "message": {"content": "hi"}});
            std::fs::write(dir.join(format!("c{n}.jsonl")), l.to_string()).unwrap();
        }
        let root = Place::new(&root).unwrap();
        let f = Folder { real: "/w".into(), said: "/w".into() };
        let look = |until, most| {
            let hide = Hide::default();
            let r = look_within(&root, Form::Claude, &f, &hide, until, most).unwrap();
            (r.all.len(), r.whole)
        };
        let later = Instant::now() + LOOKING;
        assert_eq!(look(later, 100), (5, true));
        assert_eq!(look(later, 3), (3, false));
        assert_eq!(look(Instant::now().checked_sub(LOOKING).unwrap(), 100), (0, false));
    }
}
