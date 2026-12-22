//! What agents want to know from their person: which way to go, never whether they may. It is kept
//! apart from the desk where approvals are asked for (SI-2): another desk, other names, nothing on
//! the audit record. An answer allows nothing. A question is always the person's, also of an agent
//! that another one started: never that one's.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axiom_harness::{Reply, UNANSWERED};
use axiom_proto::{
    AgentId, Ask, AskOption, Body, ErrorCode, Pick, QuestionId, RunId, WireError,
    questions::{self as wire, Closed, OPEN},
};
use axiom_tools::{Output, Spec};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::{
    agents::{Floor, Slot, bad},
    peers::NO_TURN,
    said::Say,
};

/// How long an agent waits in the tool. The question stays open after that, and its answer comes as
/// a message.
pub const PATIENCE: Duration = Duration::from_secs(10 * 60);
/// After that long an answer that could not be given to a busy agent is tried again.
const AGAIN: Duration = Duration::from_secs(2);

/// One for each session.
#[derive(Clone, Default)]
pub struct Questions(Arc<Mutex<HashMap<QuestionId, One>>>);

struct One {
    agent: AgentId,
    asks: Arc<Vec<Ask>>,
    digest: String,
    tx: oneshot::Sender<Reply>,
}

/// A question that is open until it is answered, put away, or this is dropped.
pub struct Open {
    all: Questions,
    pub id: QuestionId,
    pub asks: Arc<Vec<Ask>>,
    digest: String,
    rx: oneshot::Receiver<Reply>,
}

impl Questions {
    fn lock(&self) -> MutexGuard<'_, HashMap<QuestionId, One>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Or why it is not asked, for the agent to read.
    pub fn open(&self, agent: &AgentId, asks: Vec<Ask>) -> Result<Open, String> {
        wire::check(&asks).map_err(|e| e.to_string())?;
        let mut all = self.lock();
        if all.values().filter(|o| o.agent == *agent).count() >= OPEN {
            return Err(format!("{OPEN} of your questions wait for an answer already"));
        }
        let id = QuestionId::new();
        let digest = axiom_tools::fs::digest(json!([id, agent, asks]).to_string().as_bytes());
        let (tx, rx) = oneshot::channel();
        let asks = Arc::new(asks);
        let one = One { agent: agent.clone(), asks: asks.clone(), digest: digest.clone(), tx };
        all.insert(id.clone(), one);
        Ok(Open { all: self.clone(), id, asks, digest, rx })
    }

    /// What a person says to it. `shown` is the digest of what they saw. What does not fit is
    /// refused in words, and the question stays open.
    pub fn answer(&self, id: &QuestionId, shown: &str, picks: Vec<Pick>) -> Result<(), WireError> {
        let mut all = self.lock();
        let one = all.get(id).ok_or_else(gone)?;
        if one.digest != shown {
            return Err(bad("what was shown is not what is asked"));
        }
        let picks = wire::answers(&one.asks, picks).map_err(|e| bad(e.to_string()))?;
        let one = all.remove(id).ok_or_else(gone)?;
        one.tx.send(Reply::Said(picks)).map_err(|_| gone())
    }

    pub fn dismiss(&self, id: &QuestionId) -> Result<(), WireError> {
        let one = self.lock().remove(id).ok_or_else(gone)?;
        one.tx.send(Reply::Dismissed).map_err(|_| gone())
    }

    /// Nobody waits for what this agent asked any more: a person stopped it.
    pub fn forget(&self, agent: &AgentId) {
        self.lock().retain(|_, o| o.agent != *agent);
    }

    /// The host is ending.
    pub fn end(&self) {
        self.lock().clear();
    }

    pub fn none(&self) -> bool {
        self.lock().is_empty()
    }
}

fn gone() -> WireError {
    WireError::new(ErrorCode::NotFound, "this question is not open any more")
}

impl Open {
    pub fn opened(&self, f: &Floor, run: Option<RunId>) -> Say {
        Say::Event(Body::QuestionOpened {
            question: self.id.clone(),
            agent: f.agent.clone(),
            run,
            asks: self.asks.to_vec(),
            digest: self.digest.clone(),
        })
    }

    /// Nothing: nobody will answer.
    pub async fn wait(&mut self) -> Option<Reply> {
        (&mut self.rx).await.ok()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.all.lock().remove(&self.id);
    }
}

/// What became of it, for its session. `heard`: who asked has what was said. If not, that stays on
/// record all the same: a person's words are not lost.
pub fn closed(question: QuestionId, r: Option<&Reply>, heard: bool) -> Say {
    let (how, said) = match r {
        Some(Reply::Said(picks)) if heard => (Closed::Answered, picks.clone()),
        Some(Reply::Dismissed) if heard => (Closed::Dismissed, vec![]),
        Some(Reply::Said(picks)) => (Closed::Expired, picks.clone()),
        _ => (Closed::Expired, vec![]),
    };
    Say::Event(Body::QuestionClosed { question, how, said })
}

pub const TOOL: &str = "ask";
/// What it waits for, as who gave it work is told: never what it asks.
pub const WANTS: &str = "it wants to know something";

pub fn specs() -> Vec<Spec> {
    vec![Spec {
        name: TOOL,
        description: "Asks your person something you need to know to go on: which of several ways, what they meant, what they prefer. Ask when a wrong guess would cost them more than the question; what you can find out yourself, find out. One to four questions at once, each with options to choose from, or room for their own words, or both. It waits for the answer up to ten minutes; after that the question stays open, and the answer reaches you as a message. This is not how you ask to be allowed something: an answer allows nothing.",
        schema: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array", "minItems": 1, "maxItems": wire::ASKS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "head": {"type": "string", "description": "A word or two that name it."},
                            "text": {"type": "string", "description": "The question."},
                            "options": {
                                "type": "array", "maxItems": wire::OPTIONS,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {"type": "string", "description": "A few words. The one you would take first."},
                                        "detail": {"type": "string", "description": "What it would mean, in a sentence."},
                                    },
                                    "required": ["label"],
                                    "additionalProperties": false,
                                },
                            },
                            "many": {"type": "boolean", "description": "Several may be chosen."},
                            "own": {"type": "boolean", "description": "Whether they may answer in their own words (true)."},
                        },
                        "required": ["text"],
                        "additionalProperties": false,
                    },
                },
            },
            "required": ["questions"],
            "additionalProperties": false,
        }),
    }]
}

fn understand(args: &Value) -> Result<Vec<Ask>, String> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let is = |v: &Value, k: &str, not_said| v.get(k).and_then(Value::as_bool).unwrap_or(not_said);
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let all = args.get("questions").and_then(Value::as_array).ok_or("say what: questions")?;
    let option = |(n, o): (usize, Value)| AskOption {
        id: n.to_string(),
        label: s(&o, "label"),
        detail: s(&o, "detail"),
    };
    let ask = |(n, q): (usize, &Value)| Ask {
        id: n.to_string(),
        head: s(q, "head"),
        text: s(q, "text"),
        options: (1..).zip(list(q, "options")).map(option).collect(),
        many: is(q, "many", false),
        own: is(q, "own", true),
    };
    Ok((1..).zip(all).map(ask).collect())
}

/// What was answered, for the agent.
fn told(asks: &[Ask], picks: &[Pick]) -> String {
    let mut out = String::new();
    for a in asks {
        let Some(p) = picks.iter().find(|p| p.id == a.id) else { continue };
        out.push_str(&format!("{}\n", a.text.trim()));
        for o in a.options.iter().filter(|o| p.options.contains(&o.id)) {
            out.push_str(&format!("- {}\n", o.label));
        }
        if let Some(w) = &p.words {
            out.push_str(&format!("- in their own words: {w}\n"));
        }
    }
    out
}

const ALLOWS: &str = "(This answers what you asked, and allows nothing.)";

/// A question that is shown. Whoever asked may wait no longer than their program lets them, and a
/// person is not to find it gone while they think: it stays open then, and is answered as a message.
/// With an agent that is stopped it ends ([`Questions::forget`]).
struct Shown<'a> {
    f: &'a Floor,
    slot: &'a Arc<Slot>,
    open: Option<Open>,
}
impl Shown<'_> {
    async fn wait(&mut self) -> Option<Reply> {
        self.open.as_mut()?.wait().await
    }
}
impl Drop for Shown<'_> {
    fn drop(&mut self) {
        if let Some(open) = self.open.take() {
            let (f, slot) = (self.f.clone(), self.slot.clone());
            tokio::spawn(async move {
                let _ = slot.standing.goes_on(&f, &open.id.0, vec![]).await;
                later(f, open).await;
            });
        }
    }
}

/// A call of the tool, from an agent's program through Axiom's MCP server.
pub async fn call(f: &Floor, all: &Questions, args: &Value, patience: Duration) -> Output {
    let out = |ok, text: String| Output { ok, text, rest: None, detail: Value::Null };
    let no = |why: &dyn std::fmt::Display| out(false, format!("Not asked: {why}."));
    let asks = match understand(args) {
        Ok(a) => a,
        Err(why) => return no(&why),
    };
    let open = match all.open(&f.agent, asks) {
        Ok(o) => o,
        Err(why) => return no(&why),
    };
    let slot = f.agents.slot(&f.session.id, &f.agent);
    let (id, asks, run) = (open.id.clone(), open.asks.clone(), slot.run().await);
    match slot.standing.waits(f, &id.0, WANTS, vec![open.opened(f, run)]).await {
        Ok(true) => {}
        Ok(false) => return out(false, NO_TURN.into()),
        Err(e) => return no(&e),
    }
    let mut shown = Shown { f, slot: &slot, open: Some(open) };
    if let Err(e) = f.sync().await {
        return no(&e);
    }
    let r = tokio::select! {
        biased;
        () = f.closed() => return no(&"the session is closed"),
        r = shown.wait() => Some(r),
        () = tokio::time::sleep(patience) => None,
    };
    let Some(r) = r else {
        // It goes on without; the question does too.
        drop(shown);
        return out(
            true,
            "They have not answered yet. The question stays open, and the answer will come to you \
             as a message: go on with what does not depend on it, or end your turn."
                .into(),
        );
    };
    // Answered, or nobody will. That is said also if whoever asked goes this moment.
    shown.open = None;
    let (its, slot, say) = (f.clone(), slot.clone(), vec![closed(id.clone(), r.as_ref(), true)]);
    let said = tokio::spawn(async move { slot.standing.goes_on(&its, &id.0, say).await });
    if let Ok(Err(e)) = said.await {
        return no(&e);
    }
    match r {
        Some(Reply::Said(picks)) => {
            out(true, format!("They answered.\n{}{ALLOWS}\n", told(&asks, &picks)))
        }
        _ => out(true, UNANSWERED.into()),
    }
}

/// Waits on for an answer its agent does not wait for any more, and says it to that one then. Once:
/// whoever takes the answer has taken the question away. It is called answered when the agent has it:
/// a host that ends in between does not leave an answer that only looks given.
async fn later(f: Floor, mut open: Open) {
    let r = tokio::select! {
        biased;
        () = f.closed() => return,
        r = open.wait() => r,
    };
    let heard = match &r {
        Some(Reply::Said(picks)) => {
            let picks = told(&open.asks, picks);
            deliver(&f, &open.id, format!("My answer to what you asked:\n\n{picks}\n{ALLOWS}"))
                .await
        }
        // It went on without already.
        _ => true,
    };
    let _ = f.say(vec![closed(open.id.clone(), r.as_ref(), heard)]).await;
}

/// Whether it was said to who asked.
async fn deliver(f: &Floor, id: &QuestionId, text: String) -> bool {
    loop {
        let Some(switch) = f.agents.switch.get().and_then(std::sync::Weak::upgrade) else {
            return false;
        };
        // Named by the question: said again, it is heard once.
        let key = id.0.clone();
        match switch.say(f.session.id.clone(), f.agent.clone(), text.clone(), key).await {
            // It has as much to hear as it may, or its run is just ending.
            Err(e) if e.code == ErrorCode::Busy => {
                tokio::select! {
                    () = f.closed() => return false,
                    () = tokio::time::sleep(AGAIN) => {}
                }
            }
            r => return r.is_ok(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn asks() -> Vec<Ask> {
        understand(&json!({"questions": [
            {"head": "Store", "text": "Which one?", "own": false,
             "options": [{"label": "SQLite", "detail": "One file"}, {"label": "Postgres"}]},
            {"text": "What is it called?"}
        ]}))
        .unwrap()
    }
    fn pick(id: &str, option: Option<&str>, words: Option<&str>) -> Pick {
        let options = option.into_iter().map(str::to_owned).collect();
        Pick { id: id.into(), options, words: words.map(str::to_owned) }
    }

    #[tokio::test]
    async fn an_answer_reaches_who_asked_once() {
        let all = Questions::default();
        let a = AgentId("a".into());
        let mut open = all.open(&a, asks()).unwrap();
        let good = vec![pick("2", None, Some("Axiom")), pick("1", Some("2"), None)];
        // Not what was shown; not all of it; not an option: it stays open.
        assert_eq!(
            all.answer(&open.id, "x", good.clone()).unwrap_err().code,
            ErrorCode::BadRequest
        );
        let digest = open.digest.clone();
        for picks in
            [vec![pick("1", Some("2"), None)], vec![pick("1", Some("3"), None), good[0].clone()]]
        {
            let e = all.answer(&open.id, &digest, picks).unwrap_err();
            assert_eq!(e.code, ErrorCode::BadRequest, "{e}");
        }
        all.answer(&open.id, &digest, good.clone()).unwrap();
        assert_eq!(all.answer(&open.id, &digest, good).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(all.dismiss(&open.id).unwrap_err().code, ErrorCode::NotFound);
        let Some(Reply::Said(picks)) = open.wait().await else { unreachable!() };
        assert_eq!(
            told(&open.asks, &picks),
            "Which one?\n- Postgres\nWhat is it called?\n- in their own words: Axiom\n"
        );
    }

    #[tokio::test]
    async fn three_are_open_at_most_and_each_goes_with_who_asked() {
        let all = Questions::default();
        let (a, b) = (AgentId("a".into()), AgentId("b".into()));
        let mut mine: Vec<Open> = (0..OPEN).map(|_| all.open(&a, asks()).unwrap()).collect();
        assert!(all.open(&a, asks()).is_err_and(|e| e.contains("3 of your questions")));
        let mut other = all.open(&b, asks()).unwrap();
        drop(mine.pop());
        mine.push(all.open(&a, asks()).unwrap());
        all.forget(&a);
        for o in &mut mine {
            assert!(o.wait().await.is_none());
        }
        all.dismiss(&other.id).unwrap();
        assert_eq!(other.wait().await, Some(Reply::Dismissed));
        assert!(all.none());
    }
}
