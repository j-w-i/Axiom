# 0032 What a program does by itself is a run
**Decision.** Claude Code, Codex, Pi and agents of ACP 2 begin turns nobody asked for, most often when a command or a subagent they left in the background has ended. Such a turn gets a run of its own: `run.started` with `why: itself`. It is shown, journalled and stopped as any other. This reverses what `delegated.rs` did until now, which was to interrupt every such turn because there was no run a person could stop it in (SI-24). The remedy for that is a run, not a silence: what had come of the background work was lost, and nothing said so.

**Where it is refused.** The turn is interrupted as before, and one notice says so in the run before it:
- After a person stopped the agent. Whoever is stopped stays so until somebody speaks to them.
- After eight runs in a row with nobody speaking to it (`WAKES`, the bound that runs begun by other agents' ends have, and the same count).
- Where no run may begin: the host is ending, or 128 are on.

**What it may do.** What its last run could: the same chain (SI-23), access and account. Its program runs already, so nothing is started and nothing is asked about (SI-26); what it asks for goes to a person as ever. What it says before it has its run waits in the program's bounded queue.

**A person who speaks in that moment.** Their run is the one the turn is followed in. They are heard in it if the program can hear while it works, and right after it if not. While a refused turn is being stopped, what is said to the agent waits for the end of that turn: a program that is being stopped takes nothing, and until now that failed the person's run and ended the program.

**What was cut short by the end of the host** is another matter: that goes on only when a person says so (`agent.continue`). The program then has to be started, which is asked about, and nobody knows how far its effects got.

**Alternatives.** Interrupting with a notice: honest, and still loses the result. A run without a bound, as T3 Code has it: an agent that polls in the background would work through a night and a plan. Asking a person each time: what it does is what it was told to do.

**Risk.** An agent can spend up to eight turns after its person thinks it is done. They see it working, and are told when it has finished. That the real programs begin such turns as their adapters read them is known from their documentation and was tested with scripted programs only. **Look again** when a real one has been seen to do it, and when budgets come (K49).
