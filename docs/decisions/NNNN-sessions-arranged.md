# NNNN Sessions are arranged in the host, and not in their history
**Decision** (rows 12, W-7, W-33). A session can be named, pinned, set aside and snoozed. What a person says of it is one row of a table of its own (`arranged`, schema 6) beside the journal's events, not an event: it is their desk and not what happened in the session. It moves neither `last_seq` nor `updated`, so arranging never makes an old session look worked in. A title is an event, as it was, because whoever has the session open is to see it; a batch of nothing but titles does not move `updated` either.

**Two ways out of sight, not three.** *Set aside*: done with, until somebody speaks in it. *Snoozed*: not now, until a time or until it is woken. A session is one or the other. T3 Code has a third, archived, which refuses messages: more to keep up, for nothing a person asked for.

**What comes back by itself.** Both: a person's word in it, and a question asked after it was put away. Snoozed only: its time, and a failure after it. What had been asked before stays put off, because that is what was put off; it stays in `host.waiting`, marked, so that it is not lost. A run that ends well wakes nothing. Nothing is stopped for being set aside: while something runs or asks, it is refused in words.

**The host keeps the time**, with one timer for the earliest, and looks at the wall clock at least once a minute while something is snoozed: a timer does not run while the machine sleeps. What came due while there was no host is back when there is one.

**By rule** (W-33): off until a person chooses 7, 14 or 30 days. It looks when the host starts, once an hour and when the rule is said, a hundred sessions in one write. It never takes what is pinned, runs, asks, is owed or waits to be heard, was not seen, or has an agent that worked in a copy of its folder, because what is in the copy may be nowhere else. What a person has just had in hand counts as new, or what they bring back would be gone again within the hour. The row says what set it aside.

**Undo** is the client giving back the rows it was answered with. Each row counts its changes, and one that was changed since is not put back: nobody undoes what another window did.

**Order.** Only the pinned have an order of a person's own, at most 50 of them, by a text between two others that the host computes, so that two windows cannot disagree. Everything else stays in the order it was made (rule 9 of the design system).

**Who may.** A client with the token. No agent: arranging is not among the tools of `peer.call`.

**Telling.** `{"sessions":N}`, at most every 250 ms for each client, in place of asking every 20 s; a client asks again once a minute in case it missed one.

**Alternatives.** Events: exact history of the desk, but every client would replay it and `last_seq` would move. A file beside `folders.json`: no transaction with the title, and rows left over when a session goes. The client's own preferences: another window, or another computer, would not know.

**Risk.** A session that is snoozed and forgotten: the folded group says how many there are, and shows the lamp of what asks in them. What one session holds in copies is not looked into when a person sets it aside themselves: it is not deleted, and is there when they come back. **Look again** if people look for sessions they did not know were set aside.
