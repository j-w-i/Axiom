# Architecture

```
┌────────────────────────┐        local socket            ┌──────────────────────────────────────┐
│ axiom (Flutter)        │   peer identity + launch token  │ axiom-host (Rust)                    │
│ design system, stores, │ ◀────── JSON lines ───────────▶ │ journal · sessions · policy          │
│ transcript, deck       │                                 │ harness adapters · MCP · copies      │
└────────────────────────┘                                 └──┬──────────┬──────────┬─────────────┘
┌────────────────────────┐                                    │ spawn    │ MCP      │ HTTPS
│ axiom (CLI)            │ ◀──────────── same wire ──────────┤          │          │
└────────────────────────┘                              harnesses,   axiom       providers'
                                                        git, browser --mcp       model lists
```

Two kinds of process. The **client** draws and takes input: it opens no network connection, touches no workspace file, and
starts nothing but the host (SI-14). The **host** owns everything else and outlives the window.
Why two processes, why Rust, why this wire: decisions 0002–0004, measured in `prototypes/`.

## Five things, never one

| Thing | Is | Example | Is not |
|-------|----|---------|--------|
| **Provider** | who serves inference, and its wire codec + quirk profile | Anthropic, OpenRouter, the LM Studio on this Mac | a login |
| **Model** | a capability set at a provider | `claude-opus-5-5` | a provider |
| **Connection** | one account or key, with a lane (key, server on this computer, a program's own sign-in), identity and limits; any number per provider | "Claude Max, personal" | a provider setting |
| **Harness** | who runs the loop: always a program (decision 0023) | DeepSeek Harness, OpenCode, Pi, Codex, Claude Code | a model |
| **Environment** | where effects happen: folder, copy of it, sandbox, network policy | its own copy, no network | a permission mode |

An **agent** is one choice of each, plus effort, tools, access and a parent. Illegal combinations are
computed from declared capabilities and explained in the menu, never silently repaired.

## Domain

`Workspace > Session > Agent > Run > Item`, plus `Request` and `Task`.

- **Session**: a piece of work, project-bound or global. **Agent**: a participant (above).
- **Run**: one activation of an agent, from prompt to idle; a retry is a new *attempt* in the same run.
- **Item**: prose, reasoning, tool call, output, diff, plan, notice. Addressed by id; updates are upserts,
  after ACP v2, so steering mid-run, background work and resumption need no special cases.
- **Request**: something a person must answer. Carries `live | message | not_resumable`, so a restart
  never leaves a dialog whose answer goes nowhere.
- **Task**: a node of the session's plan, with dependencies and a gate.

State changes are **events** in an append-only journal, committed in one transaction with the
projections they change (decision 0004): the session's row and what is open in it. Anything shown can be
rebuilt by replay. Before an effect its intent is on the drive: what a person said and allowed, and its
entry in the audit record (a chain: each entry holds the digest of the one before). The conversation as the
model has it is each harness's own, and so is never doing a call twice after a crash (decision 0023); the
journal keeps what was said to an agent and what its harness told, and what was said and not yet heard.
Sessions of Axiom's own loop, which kept the conversation turn by turn and could be branched (0015), stay
readable, and their agents cannot be spoken to. There is no outbox: nothing is ordered that has not been
begun.

## Crates (engine/)

| Crate | Owns | May depend on |
|-------|------|---------------|
| `axiom-proto` | wire types, framing, versions; fixtures for Dart | – |
| `axiom-journal` | SQLite event store, projections, recovery | proto |
| `axiom-policy` | capabilities, rules, grants, audit | proto |
| `axiom-spawn` | the only way to start a process; sandbox profiles, process trees | policy |
| `axiom-model` | codecs, transports, quirk profiles, usage | – |
| `axiom-browser` | an agent's browser (decision 0021): Chromium over the DevTools pipe, and the proxy that decides and makes its every request | spawn, policy |
| `axiom-tools` | what the host does in a folder: finding, reading, walking and searching files, copies for agents that work apart, an agent's browser | spawn, policy, proto, browser |
| `axiom-harness` | adapter contract, ACP client, adapters of the programs it drives | spawn, policy, proto |
| `axiom-orchestra` | delegation, tasks, worktrees (M5) | harness |
| `axiom-host` | sockets, subscriptions, lifecycle; agents and their programs, asking a person (`desk`), what a run says (`said`), what begins at a time (`schedules`, decision 0027), Axiom's MCP server; keeping the computer awake | all |
| `axiom-cli` | command line | proto, host (its client and paths) |

A crate is created when its first real code is written. Edges not in this table need a decision.
`axiom-engine`, Axiom's own loop, was removed with decision 0023; what of it the harness path uses (asking a
person, how a run's words are said) moved into the host, which was its only user. `axiom-model` stays for the
model lists of accounts and, later, a client for short texts without tools.

## The stream to the screen

Source → item delta in memory → coalesced (per item, ≤ 33 ms) → journal batch → subscribers.
Each subscriber has a byte budget (8 MiB); one that falls behind is told to resynchronise: it follows again
from the last event it has, and reads the journal at its own pace. Nothing is buffered without limit.
There are no snapshots: a new client reads the history, in which ended items' deltas are folded into
their text.
In the client one isolate reads and decodes, the UI isolate applies a batch per frame, and the
transcript lays out only visible blocks (decision 0010).

## Failure

| Event | Behaviour |
|-------|-----------|
| Client dies | Host continues; next client reads the history, then the tail |
| Host dies | Journal is the truth; running attempts become `interrupted`, their process trees are killed by job object / process group / parent-death watch; nothing re-runs by itself. Each that nobody had asked to stop waits for its person, who can have it go on (`agent.continue`); what is stopped is written down before it is told |
| Machine loses power | WAL recovery. What a person did and what comes before an effect (session created or titled, prompt, tool call, run start, request and answer) is flushed to the drive before it is answered or acted on, and is never lost. Everything else (deltas, an item's or a run's ending, usage) is safe from a crash of the host, but what followed the last such flush may be lost; recovery then ends it as interrupted |
| The journal cannot be read or written | While another process locks it, writing waits: 10 s for all together, then every session that wants to write stops with a fault in words, in the client and in `host.status`. Other errors are tried a few times and cost only the session they meet. The next use opens a session again from the journal |
| The host's files are removed | It looks every 3 s and puts its socket, token, endpoint and locks back; if another host has them or the journal has gone, it stops in order |
| Harness dies or speaks nonsense | Attempt fails with the raw frames kept; the agent is resumable if the adapter said so |

## Alternatives considered

A all-Dart (engine in isolates or a Dart process), B Rust in-process by FFI, C TypeScript host
reusing Pi/AI SDK code, D Rust host over a socket (chosen). See decision 0002 for the measurements.
