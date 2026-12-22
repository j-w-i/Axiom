# 0036 A session can be deleted, for good
**Decision** (W-35, D-2). A person can delete a session: what was said in it, what its agents were told and their programs' last messages, the words it is found by, its agents' copies of the folder with what is known of them, their browsers' profiles and own folders. There is no undo and no bin: it is the only way to be rid of something that should not have been pasted, and what can be brought back is not gone. Setting aside (0035) is the way out of sight, and stays the one that is offered first.

**What stays**, and the dialogue says so: the audit record, which says that the session was deleted and when, and what had been allowed in it, not what it was called or what was said (SI-23 forbids taking it away); what the agents' programs keep of their own (Claude Code and Codex have their own transcripts, which are not Axiom's to delete); backups.

**All or nothing.** The journal lets the session go in one durable commit, which also writes a row in `gone` with its agents' names. Before that commit nothing is removed; after it the session is gone, whatever happens. Copies, profiles and the rest are removed after it, and the row last. A host that ends in between, or cannot remove something, leaves the row, and the next one goes on from it. A list of steps to resume was the first plan; there is nothing to be in the middle of if the commit is the only step that counts.

**Nothing legible in the files.** SQLite writes over what is deleted (`secure_delete`, for all that the journal ever deletes, so also for what waited and for texts as they came), the index does the same, and the file beside the journal is emptied. What an Axiom of before this had deleted may still stand in pages that nothing has written to since.

**What is asked first.** The call names the session by its title too, so that a window that shows something old cannot delete another. Agents at work are stopped only if that is said (`stop`); what is only in a copy is lost only if that is said (`lose`), and how much it is, is said first, for each agent. Both are asked at once, before anything is stopped. While it is deleted nothing begins in it.

**Who may.** A client with the token. No agent.

**Alternatives.** Hiding it, and removing it after some days: a bin for something that must not be there. Deleting single messages: a history with holes, whose agent has heard them all the same.

**Risk.** It is pressed by mistake: the dialogue names the session, the keyboard is on Cancel, and what is only in a copy is asked again. **Look again** if people ask for single messages to go.

**With 0038** (2026-12-22). What a person attached knows the sessions it was said in, and goes with the last of them, the agents' copies too; if the host ends on the way, the next one does it. What was used stays as figures without the session's name (0037).
