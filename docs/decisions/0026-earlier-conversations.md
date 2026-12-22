# 0026 Earlier conversations are brought in, and only those a person chooses
**Decision** (W-31, D-4: yes, after the person chooses, never by scanning first). A person names a folder and a program (Claude Code or Codex, and which account of it) and presses "Look". Only then does the host read that program's own files, and it lists the conversations that were held in that folder. The person ticks some; only those are read whole. Each becomes a session of the folder with one agent of that program, which goes on with the conversation by the program's own way of resuming it.

**What is kept.** What the person and the agent said, and one line for each tool call: its name, and whether it is said to have failed. No tool output, arguments, thinking, pictures or attachments, and nothing the program itself put between them. The first message and the last 200, with at most 8 MiB of text; what was left out is counted and said.

**Labelled (SI-17).** The session has one event of its own kind, `session.brought`: from which program and which conversation, when, and up to which event everything before it is from elsewhere. It stands in the journal in the same commit as what it labels. Nothing brought in is usage, a request or an approval, and nothing of it is told to a model by Axiom: the program has its own copy.

**Once.** The session's id comes from the program, the account and the conversation's own id, so a second time finds the first. A program also writes down what Axiom itself started it for: a conversation an agent here goes on with is that session, and is not brought in beside it. A conversation is written in one commit: a host that is killed leaves all of it or nothing.

**The files.** Read by handle below the program's own folder, never through a link that leads out, plain files only (SI-9). A folder's encoded name is only where to look: whose conversation it is, is what the file says itself (`cwd`). Limits: 5000 files and 20 s for a list, 1 MiB of each file for that (its first line whole, which can hold a picture), 8 MiB for a line, 512 MiB for a conversation, 20 at once.

**How far the formats are documented** (read 2026-12-22). *Claude Code* documents where its transcripts are (`~/.claude/projects/<folder>/<session>.jsonl`, code.claude.com/docs/en/sessions) and that each line is a JSON object; it says that the entries are internal and change between versions. *Codex* documents neither place nor form; its source has them (`codex-rs/protocol`: `RolloutItem`, `SessionMeta`). So both are read defensively: a line that is not understood is passed over, never guessed at; a file without an id or a folder is not listed. What Codex has compressed (`.jsonl.zst`) is counted and not read.

**Secrets.** People paste keys into conversations, so the list says so before anything is chosen. What the program was given as secret by its person is taken out, as from anything it says, and so is what has the shape of a well-known key or a private key block. That finds the usual ones, not all. The file with the program's sign-in is never opened.

**On record (SI-23).** Which folder was looked for, and each conversation that is brought in, before it is read.

**Going on with it.** Resuming appends to the program's own file. Two programs that write one conversation lose messages (Claude Code's documentation says so), so if the file has changed since it was brought in, that is said before the first message and in the run. If the program no longer has the conversation, that is said, and the next message begins anew.

**Alternatives.** Codex's `thread/list` and `thread/read`, which are documented: they need the program started, which is asked about each time (SI-26), before there is a session to ask in; reading files starts nothing. To look again if Codex moves its files into a database. Scanning everything at the first start, as T3 Code does: D-4 says no. Copying what tools gave: most of the size, most of the secrets, and the program has it. A dependency for zstd: only for old conversations.

**Risks.** A new version writes another form: then conversations are missing or short, never wrong. A prompt that was taken back in Claude Code is shown beside what replaced it: the file does not say plainly which was. **Look again** when either program documents its files.
