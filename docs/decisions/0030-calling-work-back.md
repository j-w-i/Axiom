# 0030 Who gives work sees it and can call it back
**Decision** (2026-12-22, on 0024). Axiom's tool `agent` has `stop {name}`: it ends the run its caller began by telling or starting that agent, and by the existing path what that one began (SI-24). `list` says of each agent whether it is at work, waits for a person, waits for agents it gave work, has finished, was stopped, failed and why, or was never spoken to, and since when. `wait` returns when one of those waited for has waited five seconds for a person.

**Nobody is asked about a stop.** It takes away what the caller was allowed to give, and allows nothing (SI-1, SI-2). It is on the audit record before it is done, with who asked (SI-23), and the stopped agent's transcript says who stopped it.

**Only what the caller began.** Each debt says whether the telling began the run. A run a person or another agent began, in which the caller only said something, is refused in words; so is one that has ended, and a grandchild. No report comes of what was called back: the debt is gone from the journal before the run is stopped, so a restart in between tells nobody.

**Allowed, it is done to its end.** A tell or a start takes as long as the other's copy of the folder; a program that gives up on the call meanwhile does not leave it half done. If the caller is stopped meanwhile, the other is stopped as soon as it begins.

**Who waits hears that a person is waited for, and not for what.** "It asks to start Helper", "it wants to know something", once for each: never the command, the question or a way to answer. A person who is there answers most things within the five seconds, and then nobody needs to be told.

**Alternatives.** T3 Code gives a parent its child's question to answer: one agent would speak as the person. A person's yes for each stop: the agent would wait to end what it no longer wants, on that person's account. Telling at once: every start of a program is asked about, and each `wait` would return for it.

**Risk.** An agent may stop work a person would have wanted ended by themselves only; what was done stays, and the agent can be told again. **Look again** with budgets (M6).
