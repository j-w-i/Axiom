# T3 Code's multi-agent orchestrator, read from source

Source: `pingdotgg/t3code` at `c16ad0ce179d46c0ae335e6547e81d1cc3522fda` (shallow clone, commit dated 2026-11-30), MIT. I only read files. Nothing was installed, built or run. Paths are relative to the repo root. `o2/` is short for `apps/server/src/orchestration-v2/` and `mcp/` for `apps/server/src/mcp/`.

The earlier note (`docs/research/t3code-comparison.md`, read at `7dc7b29`) named three files that had not been read: `Orchestrator.ts`, `mcp/toolkits/orchestrator/tools.ts` and `o2/QueuedRunOrder.ts`. All three are read below. `o2/Orchestrator.ts` has 18,183 lines, so I read the delegation paths in it, not the whole file.

## Architecture in one paragraph

Every thread is an event-sourced projection kept in SQLite (`o2/ProjectionStore.ts`, plus migrations such as `persistence/Migrations/075_SubagentDeliveryState.ts`). T3 does not run its own agent loop. It drives provider harnesses (Claude Code via the Agent SDK, Codex app-server, OpenCode, Pi, ACP agents and others). Each harness session gets an in-process HTTP MCP server, authenticated by a bearer token issued per thread and per provider session (`mcp/McpSessionRegistry.ts:122-160`). Agents orchestrate only through that MCP server's tools. A delegated child is an ordinary T3 thread with `lineage.relationshipToParent = "subagent"`, `forkedFrom = {type:"node", nodeId: <task node>}` (`packages/provider-core/src/server/subagentProjection.ts`, `makeSubagentChildThread`). In the parent, the task is recorded as an `OrchestrationV2Subagent` row with `origin:"app_owned"`, plus an execution node and a `subagent` turn item. Provider-native subagents (Claude `Agent`, Codex `spawn_agent`) are projected into the same shape with `origin:"provider_native"` and `creationSource:"provider"`. They are read-only (`packages/contracts/src/orchestrationV2.ts`, `isProviderNativeSubagentThread`).

---

## 1. Orchestration tools: names, parameters, descriptions, who gets them

### Core delegation tools (`apps/server/src/mcp/toolkits/orchestrator/tools.ts`)

Each description below is quoted exactly as the model sees it.

| Tool | Line | Description (verbatim) |
|---|---|---|
| `orchestrator_capabilities` | 78-90 | "List providers, models, options, and runtime modes for `delegate_task`. Short list. `search` finds others. Any catalog model works." |
| `delegate_task` | 92-104 | "Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`." |
| `task_status` | 106-119 | "Read one delegated task you started. Do not call it on a running task before its completion wakes you. `workState`: working, waiting_for_children, result_available. A finished turn with live child work is not done. `summary`: final result. Reading it marks it delivered." |
| `task_cancel` | 121-132 | "Stop one delegated task by `taskId`. Stops its running and queued turns, its delegates, and its PR watches, including later runs in its child thread. A finished task keeps its result." |
| `t3_background_wait` | 149-171 | "Keep this thread in Working while background work runs. Pass its task ID once started. Not for work left running (dev server, watcher). `waiting=false` clears. Doesn't stop tasks." (1-20 `taskIds`) |
| `t3_workflow_stop` | 134-147 | "Stop a running Claude workflow in a thread. `subagentId`: coordinator from `t3_thread_read` 'activity'. Stops only the workflow, not the thread." |
| `create_threads` | 227-239 | "Create new top-level threads in this checkout. Not delegation. One thread or its own worktree: `t3_thread_launch`. Project, branch, and worktree inherit." (1-20 threads) |
| `t3_thread_list` | 241-253 | "List threads newest first, in one project or with `allProjects`. Page with `cursor`." |
| `t3_thread_read` | 255-268 | "Read any thread by id. View `messages` (default) or `activity` (all items). Newest first; older: `beforePosition=earlierPosition`; from the start: `afterPosition=-1`, then `nextPosition`. Cut-off text: `itemId`, `textOffset=nextTextOffset`. Reading a child's final result marks it delivered. In your reply, name it as its `link` verbatim." |
| `t3_thread_update` | 270-285 | rename / regenerate title |
| `t3_thread_send` | 287-298 | "Send a message to any thread. The target cannot run with broader modes than yours. `mode:'auto'` starts an idle thread, steers a running turn, or queues. `queue`: new turn. `steer`: mid-turn update. `restart`: interrupt and restart. A send to a finished child thread starts a fresh task and returns its `taskId`. In your reply, name it as its `link` verbatim." |
| `t3_thread_wait` | 300-312 | "Wait for a thread's run to finish. No `runId`: latest. Idle: at once. On timeout, with `next` end your turn; without, call again." |
| `t3_thread_interrupt` | 314-324 | "Interrupt a top-level thread's running turn. No `runId`: newest running turn. No effect when idle. For a delegate, use `task_cancel`." |
| `t3_thread_handoff`, `t3_environment_links`, `t3_environment_link`, `t3_environment_unlink` | 326-380 | move a thread to, or delegate to, a linked machine (beta) |
| `schedule_task`, `list_scheduled_tasks`, `delete_scheduled_task`, `request_secret` | 173-225 | not orchestration as such |

### Related tools in other toolkits

- `t3_thread_launch` (`mcp/toolkits/project/tools.ts:135-175`): "Create a top-level thread in its workspace before starting. Task in `message`. Omit `projectId`, model and modes to inherit yours (outside a thread, pass `projectId` or `scratch`); modes cannot exceed yours. On error or lost reply, reuse `clientRequestId`. Follow it with `t3_thread_read` or `t3_thread_wait`. Mention it with its `link`." It takes `workspaceStrategy` (worktree/existing_worktree/root), `modelSelection`, `runtimeMode`, `interactionMode`, `message`, `attachments` (at most 8) and `outputSchema`.
- `t3_pending_request` (`mcp/toolkits/thread/tools.ts:130-154`): "Pending user questions in a thread. Omit `threadId` for this thread. list: their ids; approvals are not listed. read: one by `requestId`. respond: answer one with `answers`; this cannot approve a permission request."
- `t3_queue` (`thread/tools.ts:85-111`) lists, reads, edits, cancels, reorders or `promote_to_steer`s another thread's queued messages.
- `t3_submit_output` (`thread/tools.ts:246-257`): "Return this turn's result as data, when the message asked for one. …" This pairs with `outputSchema` on `t3_thread_send`, `t3_thread_launch` and `t3_thread_wait.untilOutput`.
- `t3_thread_configure`, `t3_thread_transfer` (fork / merge_back context), `t3_thread_search`, `t3_thread_organize` (`thread/tools.ts`).
- `t3_workflow` (`mcp/toolkits/workflow/tools.ts:18-77`) is **hidden from threads** (`hiddenFromThreads`). Only the CLI and outside clients drive workflows.

### `delegate_task` parameters (`packages/contracts/src/orchestratorMcp.ts:172-203`)

- `task`: string, at most 120,000 chars.
- `target?`: `{providerInstanceId?, driverKind?, model?, options?, environmentId?, projectId?}` (`:99-129`). `options` is described as "Ids vary by provider; see `orchestrator_capabilities`. Given values override inherited. [] or {} clears."
- `title?`: at most 512 chars.
- `role?`: `implementation | research | review | design | test | general`.
- `isolation?`: `'shared'` (default) or `'worktree'`. Described as "'shared' (default): parent checkout. 'worktree': new prepared checkout from the parent commit, for a separate checkout or PR per child. Uncommitted edits stay out."
- `mode?`: `'async'` (default) or `'wait'`. Described as "'wait' only if this turn needs the result. A question or approval ends the wait."
- `timeoutMs?`: "Mode 'wait' only. At most 45 s. A timeout does not cancel the child."
- `clientRequestId?`: "Reuse it to retry the same call. A new call gets a new key."
- `runtimeMode?`: "Omit unless the user asks for a supervised child. Narrow modes pause for human approval, not read-only. Above yours is rejected."
- `interactionMode?`: `inherit | plan | default`.

The result (`:218-258`) contains `taskId, childThreadId, link, childRunId, status (queued|starting|running|waiting|completed|failed|cancelled|interrupted), workState, hasPendingChildRuns, latestTerminal*, providerInstanceId, model, executedModel, options, summary, hasPendingQuestion, pendingApproval, waitTimedOut, next`. `next` is a fixed string, `ORCHESTRATOR_MCP_RUNNING_TASK_NEXT` (`:207-208`): "Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left."

### Instructions sent with the tools (`packages/provider-core/src/server/orchestrationInstructions.ts:5-31`)

The same block goes to every thread that has the T3 MCP server. For Claude it is appended to the system prompt (`o2/Adapters/ClaudeAdapterV2.ts:2755-2772`). Codex gets it as developer instructions (`provider/CodexDeveloperInstructions.ts:51`). OpenCode and Pi get it as a system prompt or extension. For ACP agents it is prepended to the prompt (`t3AcpPromptWithInstructions`). Key lines:

- "Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. … Background agent: `delegate_task`, never a background `Agent`." (`:10-13`)
- "Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. … Never switch unasked or fall back to native tools, Workflow or CLIs." (`:15`)
- "Every new delegate review or re-check is a new `delegate_task` …, never a `t3_thread_send`. … When told to proceed without a delegate, or to run fewer, `task_cancel` the extras." (`:16`)
- "Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `t3_thread_interrupt` on a `childThreadId`." (`:17`)
- "**As a subagent or child, do the work yourself. Start no subagents unless your task says to.**" (`:18`)
- "`t3_thread_launch` and `create_threads` make new top-level threads, only when the user asks for a new thread. 'Subagent', 'delegate', and 'parallel' never mean one." (`:19`)

### Which agents get the tools

- **Every T3 thread, children included.** Each credential gets the capabilities `orchestration, worktree, pull-requests, issues` (+preview/device/background-wait) (`mcp/McpSessionRegistry.ts:127-142`). Credentials record `subagent: true` when the thread's lineage is `subagent` (`o2/ProviderSessionManager.ts:717-761`).
- The only tools hidden from subagents are **`watch_pull_request` and `unwatch_pull_request`** (`mcp/toolkits/pullRequests/tools.ts:419,433`, which use `hiddenFromSubagents` in `mcp/McpInvocationContext.ts:202-206`). No other use of the subagent flag gates a tool. A child can therefore call `delegate_task`, `t3_thread_send`, `t3_thread_launch` and the rest.
- `delegate_task`, `task_status`, `task_cancel`, `create_threads` and `t3_submit_output` are hidden from *outside* MCP clients that have no calling thread (`hiddenFromOutsideClients`, `McpInvocationContext.ts:213-217`).
- For clients that defer MCP tools, only `orchestrator_capabilities`, `delegate_task`, `task_status` and `tool_search` are listed directly. Everything else is found through search (`mcp/McpToolExposure.ts:9-14`).

## 2. How a child is started

The flow runs `delegateTask` (`mcp/OrchestratorMcpService.ts:2970-3160`), then the command `delegated_task.request`, then `dispatchDelegatedTaskRequest` (`o2/Orchestrator.ts:10246-10511`).

1. **The caller must hold an active run.** It needs the latest active run, or the background-subagent run, owned by this provider session (`OrchestratorMcpService.ts:2999-3011`). Otherwise the call fails with `parent_not_active`. The orchestrator checks again that the parent run is active and not stopping (`Orchestrator.ts:10262-10278`).
2. **Choosing provider and model** happens in `resolveTarget` (`OrchestratorMcpService.ts:1745-1889`):
   - Start from `providerInstanceId`, or the first healthy, project-enabled instance of `driverKind` (the parent's own instance preferred), or else the parent's instance.
   - The model is the one requested (it must be advertised: `requireAdvertisedModel`). Failing that, the parent's model if the instance is the same, or else the provider's first model.
   - Options are inherited only when the provider and model are the same. Requested options override them, and `[]` clears them.
   - On `provider_unavailable` or `model_unavailable` the provider is refreshed once and the resolution retried (`:1714-1743`).
   - Picking an option that sets the agent's own session mode is refused unless the caller is in full access (`mcp/delegatedTaskModes.ts:107-127`).
3. **Modes** come from `resolveRuntimeMode` and `resolveInteractionMode` (`delegatedTaskModes.ts:39-91`). The child inherits the parent's mode unless told otherwise. A mode broader than the parent's fails (`runtime_mode_escalation_denied`, `interaction_mode_escalation_denied`). If the target provider does not offer the inherited mode, the child steps down to the broadest offered mode at or below it. An explicitly requested mode the provider does not offer is refused.
4. **Workspace:**
   - `isolation:'shared'` (the default): the child thread copies the parent's thread fields, including `worktreePath` and `branch` (`makeSubagentChildThread` spreads `...inherited`). It therefore works **in the same checkout as the parent**.
   - `isolation:'worktree'`: a new worktree from the parent checkout's `HEAD` commit. The parent's branch name is used as `baseRef` if it still points at that commit; `startFromOrigin:false` (`OrchestratorMcpService.ts:3037-3088`). The message is dispatched with `defer_start` and the run is prepared by `threadLaunch.prepareRun` (`:3144-3154`). Uncommitted edits are not carried over.
5. **Background or foreground:** `mode:'async'` (the default) sets `completionWake:"always"`. `mode:'wait'` sets `"settled_only"` and blocks in `awaitTask` for at most 45 s (`:3112-3116`, `:2160-2215`, constants at `:150-151`). If the wait ends without a terminal result (timeout or a cancelled call), the wake policy is upgraded to `"always"` so the result still reaches the parent (`:2172-2212`). Nothing runs in the foreground in the sense of sharing the parent's context. The child is always its own thread and provider session.
6. **What the child's prompt contains:**
   - The text is `taskPrompt(input)`: the `task` alone, or `Act as the <role> sub-agent for this task.\n\n<task>` when a role is given (`delegatedTaskModes.ts:151-156`). It is dispatched into the child thread as the first user message, with `senderThreadId = parentThreadId` (`Orchestrator.ts:10447-10463`).
   - At turn start the text goes through `withMessageSenderNote` (`packages/contracts/src/orchestrationV2.ts:705-729`, called at `o2/ProviderTurnStartService.ts:1324`), so the provider actually receives: `[T3 Code: the agent in T3 thread "<parentThreadId>" sent this message, not the user.]\n\n<task>`.
   - There is **no parent history** ("No parent history", by design). The system or developer instructions are the same block every thread gets, including "As a subagent or child, do the work yourself. Start no subagents unless your task says to."
   - I found **no child-specific system prompt**. Nothing tells the child structurally who its parent is beyond the thread id in the sender note, what its budget is, or what it may do. Its permissions are enforced instead (section 5).
   - A `subagent_spawn` context-transfer record is written for lineage only. It is marked "consumed" and carries no context (`Orchestrator.ts:10474-10509`).
7. Idempotency: `clientRequestId` gives a stable command id, and receipts (`hasReceipt`) make a retry replay the accepted delegation instead of starting a second one (`OrchestratorMcpService.ts:3013-3027`). The dispatch is uninterruptible so that a caller who goes away cannot orphan a half-prepared child (`:3090-3092`).
8. Remote children: `target.environmentId` runs the task as an ordinary thread on a linked machine through `peer/RemoteDelegation.ts`. The parent keeps the task row and `childThreadId` is null (`OrchestratorMcpService.ts:2972-2988`).

## 3. How results get back to the parent

**Automatic, durable, batched, steered when possible.**

- **When the child settles:** `finalizeAppOwnedSubagentTask` (`Orchestrator.ts:15801-16060+`) builds the result text from the child's final assistant output (`subagentResultForRun`). It does not finalize while the child still awaits its own background work or nested delegates (`delegatedTaskAwaitsWork`, `:15888-15896`), or while a restart continuation is pending (`:15897-15905`). It writes a `subagent_result` context transfer, once per child run, which is the dedup guard at `:15984-15997`. It then calls `planDelegatedCompletionDelivery`.
- **Delivery state machine** (`orchestrationV2.ts:787-819`):
  - Each task has `completionDelivery.state ∈ pending | claimed | delivered | acknowledged | disposed`.
  - The parent *run* that spawned the tasks has a cohort, `delegatedCompletion = {disposition: open|stopped|disposed, nextGeneration, delivery: {generation, messageId, taskIds} | null}`.
  - `planDelegatedCompletionDelivery` (`Orchestrator.ts:15524-15703`) works as follows:
    - A task already delivered, acknowledged or disposed is left alone.
    - If the parent is archived or deleted, or the cohort is not open, the task is marked `disposed` (no wake).
    - A `settled_only` task whose spawning run is still live waits, because the blocking tool call delivers it.
    - If a wake message for this cohort is already queued, the task is **added to that same wake** and its text rewritten. If a wake is in flight, the task stays `pending` and the acceptance listener reserves the next generation for it (`acceptDelegatedCompletionDelivery`, `:2278-2373`).
    - Otherwise a new wake is reserved (a new generation and message id) and offered.
- **The wake message:**
  - `ProviderContinuationService` dispatches a `message.dispatch` with `createdBy:"agent", creationSource:"server", dispatchMode: queue_after_active, delegatedCompletion:{parentRunId, generation, taskIds}` (`o2/ProviderContinuationService.ts:163-192`).
  - The orchestrator replaces the text with `delegatedCompletionWakeDetail` (`Orchestrator.ts:8090-8095`, defined at `:995-1019`): `Delegated task <id> (<title>) in child thread <tid> [<status>]:\n<result>` for each task.
  - Results are **inlined up to 16,000 bytes in total** (`DELEGATED_RESULT_INLINE_BYTES`). Past that it says "Use task_status with taskId … to read the result."
- **Mid-turn or between turns:**
  - The wake is **steered into the parent's running turn** when all its tasks are `completionWake:"always"`, the parent has a running provider turn, and the provider session supports active steering without interrupting tools (`Orchestrator.ts:8034-8081`). Otherwise it is queued after the active run and starts a new turn when the parent is idle.
  - Steering never interrupts or restarts a turn ("Never interrupt/restart a turn for one", `:8034-8036`).
- **Ordering** (`o2/QueuedRunOrder.ts:13-51`): queued completion wakes and queued ordinary messages each keep their own queue order. The two kinds are **interleaved by request time**, "so neither kind can hold the other back while more of it keeps arriving."
- **Polling:** discouraged. `next` says "Do not wait on it or poll it", and the instructions forbid `task_status`, sleep or Monitor polling. `task_status` and `t3_thread_read` of a child's final result **acknowledge** delivery (`OrchestratorMcpService.ts:2119-2152`). Acknowledging a result whose wake is still queued rewrites that wake, then cancels it (test name at `o2/DelegatedCompletionDelivery.test.ts:1198`).
- **Exactly-once:** delivery is at-least-once with dedup, and the code says so. `NotificationMailbox.ts:22`: "Acceptance and receipts cannot commit atomically; reuse message ids for at-least-once delivery." Dedup works through stable message ids per generation, the generation check in `currentDelegatedCompletionDelivery` (`ProviderContinuationService.ts:29-51`), the dispatch-time check in `Orchestrator.ts:7953-7972`, and the one-`subagent_result`-per-run guard.
- **Persistence across restarts:** all state is in the event-sourced projection. The test suite "delegated tasks across a server restart" (`DelegatedCompletionDelivery.test.ts:4934+`) covers held children, restart-cancelled children, and children cut off by a restart (reported as interrupted, not completed). After a restart or provider exit, the next turn carries a note: "Note: the T3 server restarted, and this background work was cancelled before it finished. It will not report back on its own, …" (`o2/RestartBackgroundNote.ts:148`). Parent-task syncing is retried with exponential backoff capped at 30 s for up to 1 h, after which startup recovery settles it (`Orchestrator.ts:1021-1027`).
- **When the parent is…**
  - *Busy*: the wake steers in or queues, as above.
  - *Stopped*: Stop disposes owed results, setting cohort disposition `stopped` and tasks `disposed`. The next turn gets "Note: Stop on this thread also stopped these delegated tasks before they finished. They will not report back on their own, so check them with task_status and start again what you still need: …" (`RestartBackgroundNote.ts:212-231`). A follow-up started after a Stop reopens the cohort (`Orchestrator.ts:10681-10706`).
  - *Waiting on a question or approval*: in the steer path I found no check for a pending runtime request on the parent (`:8062-8080` checks only for a running provider turn). The behaviour therefore depends on whether the provider accepts the steer. I did not verify what Claude does with a steer while an approval is pending.
  - *Gone (archived or deleted)*: the task is disposed with no wake (`:15549-15568`), and continuation requests for archived threads are dropped (`ProviderContinuationService.ts:146-161`). Archiving a parent with running delegated tasks is **refused**: "has running delegated tasks. Wait for them or cancel them before archiving." (`Orchestrator.ts:4717`).
  - *Usage-limited*: the queue holds (`usageLimitHoldsQueue`, `Orchestrator.ts:1132-1157`, applied at `:2672-2680`).
  - *Provider instance disabled*: wakes are disposed (`ProviderContinuationService.ts:194-235`).
- Finished delegates release their per-thread provider process (`releaseFinishedDelegateSessions`, `Orchestrator.ts:15705-15749`).

## 4. Roster awareness

- **No roster broadcast.** I found no notification of the kind "a new agent or thread joined". The notification source kinds are `background_task, command, delegated_task, monitor, subagent, system` (`packages/contracts/src/orchestrationV2.ts:1503-1572`). None of them announces a new thread to the agents already running.
- What agents get instead:
  - the parent receives `taskId`, `childThreadId` and `link` from the tool result;
  - the child learns only its parent's thread id, from the sender note;
  - `t3_thread_list` (with `includeSubagents`, status filters, `parentThreadId` and `relationshipToParent` per item, `orchestratorMcp.ts:361-435`), `t3_thread_search` (skips subagent threads) and `t3_thread_read` can be called on demand.
- Agents can therefore **list** others but are never **told**. Discovery is pull-only.

## 5. Nesting, limits, cancellation, permissions

- **Children can start children.** They have `delegate_task`, and the only brake is the instruction "Start no subagents unless your task says to." Settling accounts for nesting: a task stays `waiting_for_children` until its own delegates settle (`task_status` description; test "holds a follow-up open while the child's own subagent still runs", `DelegatedCompletionDelivery.test.ts:3296`).
- **Depth, fan-out and budget limits: none found.** Delegation depth is computed only for analytics, capped at `MAX_REPORTED_DEPTH` (`mcp/McpHttpServer.ts:1125-1140`). I found no cap on concurrent children, no token or cost budget, and no depth limit. The numeric caps are per call: 20 threads per `create_threads`, 20 ids for `t3_background_wait`, a 45 s wait, 120 k chars per task.
- **Cancellation cascades.**
  - `task_cancel` first checks the whole subtree: every descendant thread must still be within the caller's modes (`OrchestratorMcpService.ts:3185-3208`). It then stops the child, its descendants (`stopDelegatedTasks`) and its queued turns, including the parent's follow-ups (`:3235-3290`).
  - Parent Stop, and `t3_thread_interrupt {stop:true}`, call `stopDelegatedTasks` recursively (`o2/ThreadManagementService.ts:1815-1905`). That walks app-owned children, stops each and recurses, and remote tasks are completed as interrupted with "Stopped with its parent." A cancelled parent gets no wake for that task (`Orchestrator.ts:16016-16022`).
- **A child can never do more than its parent.**
  - Runtime and interaction modes are capped at the parent's (`delegatedTaskModes.ts:39-91`).
  - Agent-mode options can be picked only by a full-access caller (`:107-127`).
  - The same cap applies to `t3_thread_send`, `t3_thread_interrupt` and `task_cancel` on any target thread (`assertTargetWithinLimits`, `mcp/threadAccess.ts:178-193`). The failure text says: "This call does not create an approval request. Have the user act directly in the target thread …".
  - Tool calls need a live run in an unarchived thread (`assertLiveCaller`, `threadAccess.ts:195-222`).
- **Who answers the child's prompts:**
  - **Approvals (permissions): only the human.** `t3_pending_request` "cannot approve a permission request" (`thread/tools.ts:133`), and `pendingApproval` "Grants no approval rights" (`orchestratorMcp.ts:249-253`). In the UI the child's approvals surface **in the parent's conversation**, with the child's name, through `ChildThreadApprovals` (`apps/web/src/components/chat/ChildThreadApprovals.tsx:21-112`, `packages/client-runtime/src/state/threadRequests.ts:621-664`). They are flagged up the whole subagent chain (`packages/client-runtime/src/state/threadShell.ts:188-226`). User doc: "Subagent approval requests appear in the parent conversation with the subagent's name" (`docs/user/permission-modes.md:14`).
  - **Questions (`user_input`): the parent agent first.** `DelegatedTaskQuestionReactor` (`o2/DelegatedTaskQuestionReactor.ts:35-62`) wakes the parent with: "Delegated task <id> is blocked on a question and cannot continue until it is answered. Read it with t3_pending_request action read, threadId <child>, and requestId <id>. Answer it with action respond when the answer follows from the task or the user's instructions; otherwise ask the user, then answer it. If it is no longer pending, it was answered or dismissed." It uses a deterministic message id per request, so the wake is not duplicated. The queued wake is cancelled once the question is answered or the task settles (`:64-93`, `:137-187`). A blocking `mode:'wait'` delivers the question itself instead (`:206-217`). The client-side roll-up skips questions because "The coordinator answers child questions; approvals and user-only cards need the user" (`threadShell.ts:198-199`).

## 6. Agent-to-agent messaging beyond parent and child

- `t3_thread_send` reaches **any thread** the caller can see, within its modes (`OrchestratorMcpService.ts:3819-3873`). It has four modes: `auto` (start an idle thread, steer a running turn, or queue), `queue`, `steer` and `restart` (interrupt and restart). There are also `freshContext` (a new provider session, like `/clear`) and `outputSchema` (a structured result read back via `t3_thread_wait {untilOutput}` and written by `t3_submit_output`).
- Every agent-sent message carries the sender note "[T3 Code: the agent in T3 thread "X" sent this message, not the user.]", or the linked-environment variant (`orchestrationV2.ts:705-729`).
- **Sending to a finished child creates a follow-up task** owned by the parent's current run, which wakes the parent again (`recordSubagentFollowup`, `Orchestrator.ts:10513-10738`). This holds only when the sender is the parent, a user, or a client acting for the user. A send from a third thread does *not* create a tracked task (`:10536-10546`, and `mayStartSubagentFollowup` at `:901-916`). A user typing into a child's composer therefore also becomes a tracked follow-up whose result wakes the parent.
- Interrupting: `t3_thread_interrupt` for top-level threads (or `stop:true`, which also stops their delegates and holds their queue); `task_cancel` for delegates. Instructions forbid interrupting a `childThreadId` directly.
- `t3_thread_wait` blocks for at most 45 s on another thread's run, optionally `untilDelegatedWorkSettled` (`:3874-3933`).
- `t3_queue` can edit, reorder, cancel or promote another thread's queued messages. `t3_thread_transfer` can fork a thread's context or merge it back into a related thread.

## 7. UI

- **In the parent's timeline:** a grouped subagent card, "Kicked off N subagents" / "Ran N subagents", with a status summary "N working · N done · N failed · …" (`packages/client-runtime/src/state/subagentDisplay.ts:15-67`, used by `apps/web/src/components/chat/TimelineV2EventRow.tsx:105-109`). There is also a pill showing "live/total" or "N done" (`client-runtime/src/state/threadSubagents.ts:95-131`).
- **Opening a child:** clicking a card, or the thread's **Agents** / "Related threads" panel, opens the child's timeline. That panel has a "Stop subagent" button per row (`apps/web/src/components/chat/ThreadRelationshipsControl.tsx:138, 530, 1079-1086`). By default a child opens as a right-panel tab beside the parent; Cmd/Ctrl-click opens it in the main view (`docs/user/subagents.md`, `docs/user/thread-sidebar.md:80-87`).
- **Composer:**
  - delegated children have their own composer, so the person can talk to them;
  - provider-native children show a read-only bar ("Runs on its own", "Open parent", `apps/web/src/components/chat/ProviderSubagentBar.tsx`);
  - the person can type `@opus` or `@opus:opencode` to name a delegation model without changing the thread's model (`docs/user/composer.md:158`).
- **Sidebar:** child threads are hidden from the sidebar lists. Their needs roll up to the parent as "Subagent needs approval/input/you" (`threadShell.ts:237-258`). Threads waiting on subagents collapse into a "Working" section (`docs/user/thread-sidebar.md:34`).
- **Approvals:** see section 5. Child approvals are inline in the parent's composer area (`ChatView.tsx:3871`).
- **Team, preset or template: none.** There is no saved group of agents. The nearest things are **Workflows (Labs)**: durable TypeScript scripts in `~/.t3/workflows/` with `agent` steps, concurrency pools, `ask` approvals and checkpoints (`docs/user/workflows.md`). Agents reach them only through the CLI. **Scheduled tasks** are the other.

## 8. Notably well designed or weak

**Well designed (ideas worth taking):**

1. A child's modes are capped at the parent's, the same cap applies to every cross-thread write (send, interrupt, cancel), and cancel checks the whole subtree before stopping anything. The refusal text tells the agent that no approval request was created.
2. Results come back automatically, from durable state, with generations and stable message ids. Sibling completions are **batched into one wake**. The wake is steered into the live turn where that is safe and queued otherwise. It never interrupts.
3. Queue fairness: completions and human messages interleave by request time (`QueuedRunOrder.ts`).
4. Every agent-sent message says in-band who sent it and that it was not the user.
5. Results are inlined in the wake up to a byte budget, with a pointer for the rest. Reading a result acknowledges it, and acknowledging cancels a queued wake.
6. Questions go to the parent agent and approvals only to the human, surfaced in the parent's view up the chain.
7. Stop cascades down the tree. A Stop or restart leaves the agent an explicit note on its next turn instead of a silent loss.
8. The anti-polling `next` field, plus instructions, keep agents from burning turns on status checks.
9. Idempotent tool calls via `clientRequestId`, stable command ids and receipts. Delegation dispatch is uninterruptible.
10. Finished delegates release their provider process.

**Weak or risky:**

1. **No depth, fan-out or budget limits.** Recursion is held back only by one sentence of prompt ("Start no subagents unless your task says to").
2. **The default `isolation:'shared'`** puts parallel children in the parent's checkout with no locking. Concurrent edits can collide.
3. **The child is barely told it is a child.** It gets the same system block as everyone else, plus a sender note with the parent's thread id. Nothing states its scope, budget, or that its final message is the report.
4. **No roster awareness.** Peers are never told about new threads, and discovery is pull-only.
5. **The parent agent answers the child's questions on the user's behalf.** The prompt says "otherwise ask the user", but nothing enforces it.
6. **Complexity.** `Orchestrator.ts` is 18 k lines. `DelegatedCompletionDelivery.test.ts` has more than 6,000 lines of repair, race and restart cases, and comments at several points describe races closed after the fact (for example `:15629`, "keep racing siblings pending to avoid competing deliveries"). The delivery protocol (cohort, generation, claimed, delivered, acknowledged, disposed) is correct-looking but hard to reason about.
7. **Delivery is at-least-once, by the code's own admission** (`NotificationMailbox.ts:22`). Exactly-once rests on dedup by id and generation checks, not on atomic commits.
8. Two parallel concepts, provider-native subagents and T3-delegated tasks, have different capabilities (native ones are read-only). The prompt has to steer the model between them with fairly intricate rules.
9. I could not confirm what happens when a completion is steered into a parent whose turn is blocked on a pending approval.

## Not found or not verified

- Any depth, fan-out, concurrency or budget limit for delegation.
- Any roster or "agent joined" notification.
- Any team, preset or template for a saved group of agents (only Workflows and scheduled tasks).
- A child-specific system prompt.
- What a steer does while the parent has a pending approval.
- The earlier note's "wait 2 s" before announcing "finished" (`ThreadNotificationCoordinator`): I did not find the delay in `apps/web/src/components/ThreadNotificationCoordinator*` with a quick search, and did not look further.
