//! What goes on in the host, for the computer to be kept awake for.

use super::*;
use crate::awake::Work;

/// Agents that have waited this long for their person do nothing until they come.
const WAITED: u64 = 10 * 60 * 1000;

pub(super) struct Working(pub Arc<State>);

/// Whether any session has a run whose agent does not only wait. `asks`: whose questions are open, and
/// since when.
fn working(live: &[SessionId], asks: &[(SessionId, AgentId, u64)], now: u64) -> bool {
    let mut left: HashMap<&SessionId, usize> = HashMap::new();
    for s in live {
        *left.entry(s).or_default() += 1;
    }
    let mut waits: Vec<(&SessionId, &AgentId)> = asks
        .iter()
        .filter(|(_, _, at)| now.saturating_sub(*at) >= WAITED)
        .map(|(s, a, _)| (s, a))
        .collect();
    waits.sort();
    waits.dedup();
    for (s, _) in waits {
        // An agent is in one run.
        if let Some(n) = left.get_mut(s) {
            *n = n.saturating_sub(1);
        }
    }
    left.values().any(|n| *n > 0)
}

impl Work for Working {
    fn on(&self) -> bool {
        let live: Vec<SessionId> = self.0.runs().live.values().map(|(s, _)| s.clone()).collect();
        if live.is_empty() {
            return false;
        }
        let asks: Vec<_> = self
            .0
            .waiting
            .list()
            .into_iter()
            .filter(|w| w.need == Need::Asks)
            .map(|w| (w.session, w.agent, w.at))
            .collect();
        working(&live, &asks, now_ms())
    }

    async fn changed(&self) {
        self.0.changed.notified().await;
    }

    async fn record(&self, what: String) -> Result<(), String> {
        let st = &self.0;
        // Under the first of those it is for: a person turned it on, for all of them.
        let session = st.runs().live.values().map(|(s, _)| s.clone()).min();
        let Some(session) = session else { return Ok(()) };
        person(st, &session, "", "awake", what).await.map_err(|e| e.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_only_waits_keeps_nothing_awake() {
        let s = |s: &str| SessionId(s.into());
        let ask = |of: &str, a: &str, at| (s(of), AgentId(a.into()), at);
        let now = WAITED + 100;
        assert!(!working(&[], &[], now));
        assert!(working(&[s("s")], &[], now));
        assert!(working(&[s("s")], &[ask("s", "a", 101)], now), "not for long");
        assert!(!working(&[s("s")], &[ask("s", "a", 100)], now));
        assert!(!working(&[s("s")], &[ask("s", "a", 1), ask("s", "a", 2)], now));
        // Another of its session works, or another session.
        assert!(working(&[s("s"), s("s")], &[ask("s", "a", 1), ask("s", "a", 2)], now));
        assert!(working(&[s("s"), s("t")], &[ask("s", "a", 1)], now));
        assert!(!working(&[s("s"), s("t")], &[ask("s", "a", 1), ask("t", "b", 1)], now));
    }
}
